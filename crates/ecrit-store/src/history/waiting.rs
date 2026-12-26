// SPDX-License-Identifier: GPL-3.0-or-later
//! What the threads of the [`Keeper`](super::keeper::Keeper) share: the edits that are not on the disk yet,
//! and how things stand.
//!
//! There are two locks. That of [`State`] is only ever held for a few moves in memory. So the thread that
//! the writer types on can take it, whatever the disk does. That of [`Scripts`] is held a little longer, and
//! the thread of the writer takes it only when a session begins. Whoever needs both takes that one first.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use ecrit_core::{Command, Document, PartId, Past, Project, Record};

use super::Fault;
use super::erase::Erased;
use super::folder::{Reach, now_ms};
use super::format::Stored;
use super::numbers::HIGHEST;
use super::open::{Findings, Flusher, History};
use super::point::{Point, Versions};
use super::rows::{KnownFile, Sitting};
use super::stretch::{Stretch, WORK};

/// Nothing is taken any more.
pub(super) const CLOSED: Fault = Fault::Misuse("The history is closed.");

/// Nobody can make anything of a part of an edit, so it is not kept.
pub(super) const HALF: Fault = Fault::Misuse("Only a part of an edit was handed over.");

/// So many edits are looked at while the lock is held. It takes a few microseconds.
const HANDFUL: usize = 200;
/// However much work the edits are, there are never more than so many times as many points as usual. Otherwise the
/// full copies of a very large script would fill the disk.
const EARLIEST: u64 = 20;

/// How long things take and how much there may be of them. Tests use other values than the app.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    /// What is written is flushed at most this often, unless someone asks.
    pub flush: Duration,
    /// Longer than this the disk must not take for anything.
    pub slow: Duration,
    /// After trouble that does not go away it is tried again this often.
    pub retry: Duration,
    /// How often to look whether the file is still where it was.
    pub look: Duration,
    /// So long closing waits for a last look at that, however short its own limit is.
    pub last_look: Duration,
    /// So long opening waits for a keeper that is only closing the same history.
    pub closing: Duration,
    /// Long work that nobody waits for begins after nothing was written for so long.
    pub quiet: Duration,
    /// There is a new point after so many edits, with full copies of what has changed.
    pub copy_every: u64,
    /// Or earlier, when going through them again would take so much [`Document::work`].
    pub copy_work: u64,
    /// So many edits go into one pack.
    pub pack: u64,
    /// So many can be undone at once when a project is opened. The others are read when undo comes close.
    pub known: usize,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            flush: Duration::from_millis(500),
            slow: Duration::from_secs(1),
            retry: Duration::from_secs(3),
            look: Duration::from_secs(3),
            last_look: Duration::from_millis(50),
            closing: Duration::from_secs(10),
            quiet: Duration::from_secs(3),
            copy_every: 10_000,
            copy_work: WORK,
            pack: 1_000,
            known: 10_000,
        }
    }
}

/// How far something has come: the number of the last edit, and how many notes there were.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct At {
    pub edit: u64,
    pub notes: u64,
}

impl At {
    pub fn reaches(self, goal: Self) -> bool {
        self.edit >= goal.edit && self.notes >= goal.notes
    }
}

/// Something that is to be written besides the edits.
#[derive(Clone, Debug)]
pub(super) enum What {
    /// A session has begun, the one with this place in the list.
    Opened(usize),
    Closed(usize),
    /// Something happened to a script file, which has this number.
    File(u64, Arc<KnownFile>),
    /// What the app has not shown yet is not what the file says any more.
    Found,
}

#[derive(Clone, Debug)]
pub(super) struct Note {
    /// It comes right after the edit with this number.
    pub after: u64,
    pub what: What,
}

/// What the writing thread does next for what was handed over.
#[derive(Debug)]
pub(super) enum Job {
    Edits(Vec<Stored>),
    Note(Note),
    Nothing,
}

/// Where the older steps of a session are.
#[derive(Debug, Default)]
pub(super) enum Older {
    #[default]
    Unasked,
    Asked {
        /// The history was repaired for this already.
        is_repaired: bool,
    },
    Reading {
        is_repaired: bool,
    },
    Arrived(Box<Result<Past, Fault>>),
}

/// A session that is kept.
#[derive(Debug)]
pub(super) struct Own {
    pub sitting: Sitting,
    /// The version of every part that its next edit is made to.
    pub versions: Versions,
    /// The number of its next record. By that it is seen when the first record of an edit of several parts is left out,
    /// because the others fit without it.
    pub next: u64,
    /// The records of an edit of several parts whose last one has not been handed over yet.
    pub pieces: Vec<Arc<Record>>,
    /// Nothing before it leads to the project that it began with.
    pub starts: bool,
    /// How many of its edits are written, and how many were at the last point. Large ones count for several.
    pub written: u64,
    pub copied: u64,
    /// What it took to go through those that are flushed, and how much of that was before the last point.
    pub work: u64,
    pub copied_work: u64,
    pub older: Older,
    /// The last edit before the known part of the history, and the project after it.
    pub start: u64,
    pub first: Project,
}

impl Own {
    pub fn is_open(&self) -> bool {
        self.sitting.closed_ms.is_none()
    }

    /// Whether a record is the next one, by itself and with those of its edit that are here already.
    fn is_followed_by(&self, record: &Record) -> bool {
        let Some(part) = record.part() else {
            return false;
        };
        let is_new = matches!(record.commands[0], Command::AddPart { .. });
        let fits = match self.versions.get(&part) {
            Some(version) => !is_new && record.base == *version,
            None => is_new && record.base == 0,
        };
        let is_piece = self.pieces.last().is_none_or(|last| {
            last.rest - 1 == record.rest
                && self.pieces.iter().all(|piece| piece.part() != Some(part))
        });
        fits && is_piece
            && record.seq == self.next
            && record.session == self.sitting.session
            && record.commands.iter().all(|command| command.part() == part)
    }
}

/// A stretch that has been taken out of the file and is still to be gone through, because undo in a session is getting
/// close to what is known.
#[derive(Debug)]
pub(super) struct Fetched {
    /// The place of the session in the list.
    pub session: usize,
    pub stretch: Stretch,
    /// Of which file it is.
    pub epoch: u64,
}

pub(super) type Request = Box<dyn FnOnce(&mut History) + Send>;

/// Somebody wants everything up to an edit erased, and some drafts altogether.
#[derive(Debug)]
pub(super) struct Erase {
    /// Nobody waits any more after that.
    pub by: Instant,
    pub until: u64,
    pub forget: Vec<PartId>,
    pub answer: SyncSender<Result<Erased, Fault>>,
}

/// What still has to be done when a history is closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chore {
    /// Writing down that the sessions have ended. If this is missing it looks like a crash.
    EndSessions,
    Pack,
    SecondCopy,
    /// Putting everything into one file.
    CloseFile,
}

impl Chore {
    pub(super) const ALL: [Self; 4] = [
        Self::EndSessions,
        Self::Pack,
        Self::SecondCopy,
        Self::CloseFile,
    ];
}

/// Why the file of an epoch has to be given up, and the number of what was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FileFault {
    pub epoch: u64,
    pub work: u64,
    pub fault: Fault,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Life {
    Going,
    /// All edits are safe. The rest has until then.
    Closing(Instant),
    /// Nobody is there any more who could hand something over.
    Dropped,
    Over,
}

/// What was found when the history was opened, and what came to light since.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// There was no history before.
    pub is_new: bool,
    /// The app has not closed the history the last time.
    pub has_crashed: bool,
    pub findings: Findings,
}

pub(super) struct State {
    /// The edits that are not known to be on the disk, without a gap. Not only those that are not written:
    /// after a failed flush nobody knows what became of the last ones that were. They wait for as long as it takes. The
    /// open session has the same records for undo, so one that waits takes no more than its place in this list.
    pub edits: VecDeque<Stored>,
    /// The number of the edit before the first of them.
    pub before: u64,
    /// The notes that are not known to be on the disk.
    pub notes: VecDeque<Note>,
    pub handed: At,
    pub committed: At,
    pub flushed: At,
    /// How far the file was flushed before it was opened, until all that was in it then is flushed too. A
    /// killed app leaves edits that only the system has, and a power cut would lose them.
    pub was_flushed: Option<u64>,
    /// What the file has said about itself after the last commit.
    pub reach: Reach,
    pub sessions: Vec<Own>,
    pub next_file: u64,
    pub requests: VecDeque<Request>,
    pub erase: Option<Erase>,
    /// The thread that writes is erasing something, and how often that was done.
    pub is_erasing: bool,
    pub erasures: u64,

    pub flusher: Option<Flusher>,
    /// The thread that flushes has one in its hands, of this file or of an earlier one.
    pub is_flusher_out: bool,
    /// Goes up whenever another file is used, or none.
    pub epoch: u64,
    /// Somebody waits until this is flushed.
    pub wanted: At,
    /// What another thread has found out about the file of an epoch. See [`State::add_fault`].
    pub fault: Option<FileFault>,

    /// Something is being asked of the disk right now. Every time gets another number.
    pub writing: Option<u64>,
    pub flushing: Option<u64>,
    /// The last number that was given to something. See [`State::begins`].
    pub asked: u64,

    /// The next opening would not find everything that was flushed, because someone has deleted or replaced
    /// the files. The thread that writes still has it.
    pub is_gone: bool,
    /// When somebody has last asked whether the files are there, and when the last look at them was begun that
    /// has found them.
    pub sought: Option<Instant>,
    pub seen: Option<Instant>,

    /// Why nothing is kept at the moment.
    pub trouble: Option<Fault>,
    /// Why an old file that somebody has deleted could not be written once more. Until it is, only the thread that
    /// writes has it. What is new is written as usual.
    pub unsaved: Option<Fault>,
    /// Why an old file that somebody has deleted could not even be read any more, and is gone for good. As soon as
    /// everything else has come over, this only stays if something is lost that was not shown yet.
    pub given_up: Option<Fault>,
    pub last_trouble: Option<Fault>,
    pub troubles: u64,
    /// The first mistake of Écrit's own, also when all has gone on since.
    pub mistake: Option<Fault>,
    /// The number of the last attempt that was refused, and of the last one to begin again or to save something, until
    /// what it has begun is given up. Whoever waits compares them with the one from when they asked: see
    /// [`Shared::refused_since`].
    pub refused: u64,
    pub tried: u64,
    /// A session has left out an edit, so none that it makes can be kept. That is a mistake in the app. Or there is no
    /// number left for one.
    pub out_of_step: Option<Fault>,
    /// Somebody waits, so it is tried again at once.
    pub is_urgent: bool,
    pub does_not_answer: bool,
    pub is_behind: bool,
    /// Something is still to come over from an earlier file, and whether that has just failed.
    pub takes_over: bool,
    pub takes_over_later: bool,

    pub stretches: VecDeque<Fetched>,
    /// There is a project in the history, or was. Another one cannot begin then.
    pub has_project: bool,
    pub found: Found,
    /// Goes up with everything that the app may want to look at.
    pub news: u64,
    pub life: Life,
    pub undone: Vec<Chore>,
    pub writer_sleeps: bool,
    pub watcher_sleeps: bool,
}

impl State {
    pub fn new(newest: Reach, found: Found) -> Self {
        let at = At {
            edit: newest.edit,
            notes: 0,
        };
        Self {
            edits: VecDeque::new(),
            before: newest.edit,
            notes: VecDeque::new(),
            handed: at,
            committed: at,
            flushed: at,
            was_flushed: None,
            reach: newest,
            sessions: vec![],
            next_file: newest.file + 1,
            requests: VecDeque::new(),
            erase: None,
            is_erasing: false,
            erasures: 0,
            flusher: None,
            is_flusher_out: false,
            epoch: 0,
            wanted: At::default(),
            fault: None,
            writing: None,
            flushing: None,
            asked: 0,
            is_gone: false,
            sought: None,
            seen: None,
            trouble: None,
            unsaved: None,
            given_up: None,
            last_trouble: None,
            troubles: 0,
            mistake: None,
            refused: 0,
            tried: 0,
            out_of_step: None,
            is_urgent: false,
            does_not_answer: false,
            is_behind: false,
            takes_over: false,
            takes_over_later: false,
            stretches: VecDeque::new(),
            has_project: false,
            found,
            news: 0,
            life: Life::Going,
            undone: vec![],
            writer_sleeps: false,
            watcher_sleeps: false,
        }
    }

    pub fn is_all_written(&self) -> bool {
        self.committed.reaches(self.handed)
    }

    /// Whether everything up to a point is on the disk, with all that was in the file before. The fault says
    /// that some of it is gone, or that nobody can tell now.
    pub fn is_safe(&self, goal: At) -> Result<bool, Fault> {
        if self.is_gone || !self.flushed.reaches(goal) {
            return Ok(false);
        }
        if let Some(fault) = &self.given_up {
            // What is lost with it is only known at the end.
            let is_known = !self.takes_over || self.takes_over_later;
            return if is_known {
                Err(fault.clone())
            } else {
                Ok(false)
            };
        }
        Ok(self.was_flushed.is_none())
    }

    /// Whether the files were there after somebody has last asked for that.
    pub fn is_seen(&self) -> bool {
        self.seen >= self.sought
    }

    /// Everything has come over that could be read. If nothing is lost, or the writer knows it, there is no reason
    /// any more to say that a file was given up.
    pub fn is_known_to_be_lost(&mut self) {
        if !self.takes_over && !self.found.findings.is_missing_something() {
            self.given_up = None;
        }
    }

    /// Damage has to be told until the app has shown it. Any other fault is over when it is over.
    pub fn has_found_damage(&mut self, fault: &Fault) {
        if let Fault::Damaged(what) = fault {
            self.found.findings.add(Findings {
                damaged: Some(what.clone()),
                ..Findings::default()
            });
            self.news += 1;
        }
    }

    /// Takes note of trouble. A mistake of Écrit's own is put right in a new file like any other trouble, and nobody
    /// would ever hear of it. So the first one is remembered.
    pub fn has_trouble(&mut self, fault: &Fault) {
        self.last_trouble = Some(fault.clone());
        if self.mistake.is_none() && matches!(fault, Fault::Misuse(_) | Fault::Panicked(_)) {
            self.mistake = Some(fault.clone());
            self.news += 1;
        }
    }

    /// Why nothing is kept at the moment, if so.
    pub fn why_not(&self) -> Option<Fault> {
        let no_answer = self.does_not_answer.then_some(Fault::NoAnswer);
        let trouble = self.is_tried_again().or(no_answer);
        trouble.or_else(|| self.out_of_step.clone())
    }

    /// Why something is not kept that is tried again and again.
    pub fn is_tried_again(&self) -> Option<Fault> {
        self.trouble.clone().or_else(|| self.unsaved.clone())
    }

    /// Whether everything that was handed over would be there after a power cut.
    pub fn is_on_disk(&self) -> bool {
        self.flushed.reaches(self.handed)
    }

    /// Nothing can be handed over any more, and nothing asked for.
    pub fn is_closed(&self) -> bool {
        matches!(self.life, Life::Closing(_) | Life::Over)
    }

    /// An edit of several parts is handed over in several records, and the last of them is still missing. Nothing of
    /// it is kept until then.
    pub fn has_half_an_edit(&self) -> bool {
        self.sessions.iter().any(|own| !own.pieces.is_empty())
    }

    /// Whether another session can begin. The one that is open holds the whole project.
    pub fn is_free(&self) -> Result<(), Fault> {
        let is_open = self.sessions.iter().any(Own::is_open);
        let open = Fault::Misuse("The project is open already.");
        (!is_open).then_some(()).ok_or(open)
    }

    /// Why an edit was refused, or would be. Such an edit is nowhere in here.
    pub fn refuses(&self) -> Option<Fault> {
        let closed = self.is_closed().then_some(CLOSED);
        closed.or_else(|| self.out_of_step.clone())
    }

    /// What was handed over is written in the same order, and all records of an edit at once.
    pub fn next_job(&self) -> Job {
        let from = self.committed.edit;
        let done = (self.committed.notes - self.flushed.notes) as usize;
        let note = self.notes.get(done);
        let until = note.map_or(self.handed.edit, |note| note.after);
        if until <= from {
            return note.map_or(Job::Nothing, |note| Job::Note(note.clone()));
        }
        let first = (from - self.before) as usize;
        let count = HANDFUL.min((until - from) as usize);
        let count = count + rest_of(&self.edits[first + count - 1]);
        let edits = self.edits.range(first..first + count);
        Job::Edits(edits.cloned().collect())
    }

    pub fn add_note(&mut self, what: What) {
        let after = self.handed.edit;
        self.notes.push_back(Note { after, what });
        self.handed.notes += 1;
    }

    /// Takes one more record of a session, and gives the number that it has or will have. An edit of several parts is
    /// taken in with its last record.
    pub fn add(&mut self, session: usize, at_ms: i64, record: &Arc<Record>) -> Result<u64, Fault> {
        if self.is_closed() {
            return Err(CLOSED);
        }
        let own = &mut self.sessions[session];
        if !own.is_followed_by(record) {
            let fault = Fault::Misuse("An edit does not follow the one before.");
            self.has_trouble(&fault);
            self.out_of_step = Some(fault.clone());
            return Err(fault);
        }
        let (part, version) = (
            record.commands[0].part(),
            record.base + record.commands.len() as u64,
        );
        let last = self.handed.edit + own.pieces.len() as u64 + 1 + u64::from(record.rest);
        if last.max(version) > HIGHEST {
            // Only a file that somebody has made up can say that so many were used.
            let fault = Fault::Damaged("There is no number left for another edit.".to_owned());
            self.has_trouble(&fault);
            self.out_of_step = Some(fault.clone());
            return Err(fault);
        }
        own.versions.insert(part, version);
        own.next += 1;
        if record.rest == 0 && own.pieces.is_empty() {
            self.handed.edit += 1;
            self.edits.push_back(Stored {
                id: self.handed.edit,
                at_ms,
                parts: vec![],
                record: Arc::clone(record),
            });
            return Ok(self.handed.edit);
        }
        own.pieces.push(Arc::clone(record));
        let number = self.handed.edit + own.pieces.len() as u64;
        if record.rest == 0 {
            let edit = std::mem::take(&mut own.pieces);
            let stored = Stored::of_edit(self.handed.edit + 1, at_ms, &edit);
            self.edits.extend(stored);
            self.handed.edit = number;
        }
        Ok(number)
    }

    /// Ends a session, unless it has ended.
    pub fn end_session(&mut self, session: usize) {
        let own = &mut self.sessions[session];
        if !own.is_open() {
            return;
        }
        own.sitting.closed_ms = Some(now_ms());
        if !std::mem::take(&mut own.pieces).is_empty() {
            self.has_trouble(&HALF);
            self.out_of_step = Some(HALF);
        }
        self.add_note(What::Closed(session));
    }

    pub fn count_written(&mut self, edits: &[Stored]) {
        for stored in edits {
            let session = stored.record.session;
            let own = self.sessions.iter_mut().rev();
            let mut own = own.filter(|own| own.sitting.session == session);
            let weight = stored.record.weight() as u64;
            own.next().iter_mut().for_each(|own| own.written += weight);
        }
    }

    /// Whether the project needs a new point, so that it is read back quickly.
    pub fn is_point_due(&self, pace: &Pace) -> bool {
        self.sessions.iter().any(|own| {
            let written = own.written - own.copied;
            let is_much_work = own.work - own.copied_work >= pace.copy_work;
            written >= pace.copy_every
                || (is_much_work && written >= (pace.copy_every / EARLIEST).max(1))
        })
    }

    /// There is a point after the last written edit.
    pub fn is_copied(&mut self) {
        for own in &mut self.sessions {
            (own.copied, own.copied_work) = (own.written, own.work);
        }
    }

    /// Another file is used from now on, or none. The thread that flushes may still have the old one in its
    /// hands. What is being read for undo from the old one does not count any more, and is wanted again.
    pub fn take_flusher(&mut self) -> Option<Flusher> {
        self.epoch += 1;
        for own in &mut self.sessions {
            if let Older::Reading { is_repaired } = own.older {
                own.older = Older::Asked { is_repaired };
            }
        }
        self.flusher.take()
    }

    /// Another thread has found out something about the file of an epoch, and the writer has to give it up.
    /// What was found first stays, or damage could hide that a flush has failed. Only that the file is gone
    /// counts for more, because then something has to be saved from it.
    ///
    /// `work` is the number of what was refused.
    pub fn add_fault(&mut self, epoch: u64, work: u64, fault: Fault) {
        let known = self.fault.as_ref();
        let is_known = known.is_some_and(|known| known.epoch == self.epoch);
        if epoch == self.epoch && (!is_known || fault == Fault::Gone) {
            self.fault = Some(FileFault { epoch, work, fault });
        }
    }

    /// Somebody has come across damage in the file of an epoch. Then the attempt in which that file was begun has come to
    /// nothing.
    pub fn add_damage(&mut self, epoch: u64, fault: Fault) {
        self.add_fault(epoch, self.tried, fault);
    }

    /// One of the threads begins something, and gets a number for it that is higher than any before. So whoever has
    /// noted the last one can tell later whether something began after that.
    pub fn begins(&mut self) -> u64 {
        self.asked += 1;
        self.asked
    }

    /// Notes that the disk is asked for something, for the thread that watches.
    pub fn ask(&mut self) -> Option<u64> {
        Some(self.begins())
    }
}

/// How many records of the same edit come after this one.
pub(super) fn rest_of(stored: &Stored) -> usize {
    stored.record.rest as usize
}

/// The project of a session as it was before the first edit in memory, or when the session began if that was later.
/// Points are made from this and from the edits, and never from the session: that belongs to the writer.
#[derive(Clone, Debug)]
pub(super) struct Line {
    /// The place of the session in the list.
    pub session: usize,
    /// The last edit before the session began.
    pub from: u64,
    pub project: Project,
    /// The draft that was open then.
    pub open: PartId,
}

impl Line {
    /// Applies an edit of this session or of a later one.
    pub fn apply(&mut self, stored: &Stored) {
        let record = &stored.record;
        let version = self.project.version_of(record.commands[0].part());
        if stored.id > self.from && version.unwrap_or_default() == record.base {
            // It was applied to the same project before, so it cannot be refused.
            let _ = self.project.apply_all(&record.commands);
            self.open = record.open;
        }
    }

    /// The point after an edit, for the project as it is then. See [`Point::of`].
    pub fn point(&self, after: u64, known: Option<&Versions>) -> Result<Point, Fault> {
        Point::of(&self.project, self.open, after, now_ms(), known)
    }
}

/// The project of the open session, and of earlier ones that may still be needed.
#[derive(Debug, Default)]
pub(super) struct Scripts(pub Vec<Line>);

impl Scripts {
    /// The one that says what the project was after an edit that is still in memory, or after the last one that is not.
    pub fn of(&self, edit: u64) -> Option<&Line> {
        self.0.iter().rev().find(|line| line.from <= edit)
    }
}

pub(super) struct Shared {
    state: Mutex<State>,
    scripts: Mutex<Scripts>,
    /// Wakes the thread that writes.
    pub work: Condvar,
    /// Wakes the thread that flushes.
    pub flush: Condvar,
    /// Wakes the thread that watches the other two.
    pub watch: Condvar,
    /// Wakes everyone who waits for something to be done.
    pub done: Condvar,
    /// Long work in the database ends when this is set.
    pub hurry: Arc<AtomicBool>,
    pub pace: Pace,
    process: u32,
}

impl Shared {
    pub fn new(state: State, pace: Pace) -> Self {
        Self {
            state: Mutex::new(state),
            scripts: Mutex::default(),
            work: Condvar::new(),
            flush: Condvar::new(),
            watch: Condvar::new(),
            done: Condvar::new(),
            hurry: Arc::default(),
            pace,
            process: std::process::id(),
        }
    }

    /// Nothing under this lock can be left half done by a panic, so one does no harm.
    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn scripts(&self) -> MutexGuard<'_, Scripts> {
        self.scripts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A process that was forked off has none of the threads, and the locks may be held for good there.
    pub fn check_process(&self) -> Result<(), Fault> {
        if self.process == std::process::id() {
            Ok(())
        } else {
            Err(Fault::Misuse(
                "This is a copy of the app without its threads.",
            ))
        }
    }

    pub fn wake_writer(&self, mut state: MutexGuard<'_, State>) {
        let sleeps = std::mem::take(&mut state.writer_sleeps);
        drop(state);
        if sleeps {
            self.work.notify_one();
        }
    }

    /// Wakes everyone, after something has changed that several may wait for.
    pub fn wake_all(&self) {
        for condvar in [&self.work, &self.flush, &self.watch, &self.done] {
            condvar.notify_all();
        }
    }

    /// The answer for somebody who waits until something is kept again, and who came when [`State::asked`] was `since`: why
    /// that was refused later. What had begun before says nothing about the disk as it is now, also when the thread that writes
    /// takes note of it only later. If there is still trouble and nothing was begun again since, that is done at once.
    pub fn refused_since(&self, state: &mut State, since: u64) -> Option<Fault> {
        let fault = state.is_tried_again()?;
        if state.refused > since {
            return Some(fault);
        }
        if state.tried <= since {
            state.is_urgent = true;
            self.work.notify_one();
        }
        None
    }

    /// The thread that writes is about to ask the disk for something.
    pub fn asks_the_disk(&self) {
        let mut state = self.lock();
        state.writing = state.ask();
        self.wake_watcher(state);
    }

    pub fn wake_watcher(&self, mut state: MutexGuard<'_, State>) {
        let sleeps = std::mem::take(&mut state.watcher_sleeps);
        drop(state);
        if sleeps {
            self.watch.notify_one();
        }
    }

    /// The older steps of a session cannot be read from the file of an epoch. If they are damaged, that is
    /// repaired first, which may bring them back. Otherwise undo ends there.
    pub fn cannot_read(&self, session: usize, epoch: u64, fault: Fault) {
        let mut state = self.lock();
        if state.epoch != epoch {
            // It is looked for again in the file that is used now.
            return;
        }
        let older = &mut state.sessions[session].older;
        let is_repaired = !matches!(older, Older::Reading { is_repaired: false });
        if matches!(fault, Fault::Damaged(_)) && !is_repaired {
            *older = Older::Asked { is_repaired: true };
            // Under the same lock, or they would be looked for in the same file again.
            state.add_damage(epoch, fault);
            return self.wake_writer(state);
        }
        *older = Older::Arrived(Box::new(Err(fault)));
        state.news += 1;
        drop(state);
        self.watch.notify_one();
    }

    pub fn hand_over(&self, session: usize, record: &Arc<Record>) -> Result<u64, Fault> {
        self.check_process()?;
        let at_ms = now_ms();
        let mut state = self.lock();
        let number = match state.add(session, at_ms, record) {
            Ok(number) => number,
            Err(fault) => {
                drop(state);
                // Nobody looks at what this returns, so the app has to be told.
                self.watch.notify_one();
                return Err(fault);
            }
        };
        if record.rest > 0 {
            return Ok(number);
        }
        self.hurry.store(true, Ordering::Relaxed);
        self.wake_writer(state);
        Ok(number)
    }

    /// The edits in memory after one with a number, up to another. The lock of the scripts says that none of them goes
    /// away meanwhile.
    pub fn edits_between(&self, _: &MutexGuard<'_, Scripts>, from: u64, last: u64) -> Vec<Stored> {
        let mut edits: Vec<Stored> = vec![];
        loop {
            let state = self.lock();
            let left = (last - from) as usize - edits.len();
            let first = (from - state.before) as usize + edits.len();
            let next = state.edits.range(first..).take(left.min(HANDFUL));
            let before = edits.len();
            // Room for all of them is made without the lock.
            if edits.capacity() < before + left {
                drop(state);
                edits.reserve_exact(left);
                continue;
            }
            edits.extend(next.cloned());
            if left <= HANDFUL {
                return edits;
            }
        }
    }

    /// Lets go of the edits up to one with this number, because they are on the disk. The projects take them in. No edit is
    /// left with only some of its records.
    pub fn let_go(&self, last: u64) {
        let mut scripts = self.scripts();
        let last = {
            let state = self.lock();
            let count = last.saturating_sub(state.before) as usize;
            let at_last = count.checked_sub(1).and_then(|at| state.edits.get(at));
            last + at_last.map_or(0, rest_of) as u64
        };
        loop {
            let mut state = self.lock();
            let count = HANDFUL.min(last.saturating_sub(state.before) as usize);
            let edits: Vec<Stored> = state.edits.drain(..count).collect();
            state.before += count as u64;
            if count == 0 {
                for line in &scripts.0 {
                    let documents = line.project.documents();
                    state.sessions[line.session].work = documents.map(Document::work).sum();
                }
                if state.is_point_due(&self.pace) {
                    self.work.notify_one();
                }
                // The project of a session that has ended is needed until all of it is safe, or until a later one
                // has taken its place.
                let next = scripts.of(state.before).map(|line| line.session);
                let is_over = |line: &Line| !state.sessions[line.session].is_open();
                let is_needed = |line: &Line| Some(line.session) >= next && !state.is_on_disk();
                scripts.0.retain(|line| !is_over(line) || is_needed(line));
                return;
            }
            drop(state);
            for line in &mut scripts.0 {
                edits.iter().for_each(|stored| line.apply(stored));
            }
        }
    }
}

/// Waits, for some time or until someone calls.
pub(super) fn wait<'a>(
    condvar: &Condvar,
    state: MutexGuard<'a, State>,
    most: Option<Duration>,
) -> MutexGuard<'a, State> {
    match most {
        Some(most) => {
            let waited = condvar.wait_timeout(state, most);
            waited.unwrap_or_else(PoisonError::into_inner).0
        }
        None => condvar.wait(state).unwrap_or_else(PoisonError::into_inner),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ecrit_core::{Command, Origin, Selection, Session};

    /// What the threads share when one session is open.
    fn with_one_session(older: Older) -> (Shared, Session) {
        let shared = Shared::new(
            State::new(Reach::default(), Found::default()),
            Pace::default(),
        );
        let session = Session::new(vec![]);
        shared.lock().sessions.push(Own {
            sitting: Sitting {
                session: session.id(),
                app: String::new(),
                opened_ms: 0,
                closed_ms: None,
            },
            versions: session.project().versions(),
            next: 0,
            pieces: vec![],
            starts: true,
            written: 0,
            copied: 0,
            work: 0,
            copied_work: 0,
            older,
            start: 0,
            first: session.project().clone(),
        });
        (shared, session)
    }

    /// Full copies of a large script are large, and what many edits of a small one cost is not much.
    #[test]
    fn a_point_is_due_after_many_edits_or_much_work() {
        let (shared, _session) = with_one_session(Older::Unasked);
        let mut state = shared.lock();
        let pace = Pace::default();
        (state.sessions[0].written, state.sessions[0].work) = (100_000, 90 * WORK);
        state.is_copied();
        for (written, work, is_due) in [
            (0, 0, false),
            (9_999, WORK - 1, false),
            (10_000, 0, true),
            (499, 50 * WORK, false),
            (500, WORK, true),
        ] {
            let own = &mut state.sessions[0];
            (own.written, own.work) = (own.copied + written, own.copied_work + work);
            assert_eq!(state.is_point_due(&pace), is_due, "{written} edits, {work}");
        }
    }

    /// So many are written at once, and one more when the edit goes on there.
    #[test]
    fn no_edit_is_torn_apart_between_two_jobs() {
        let (shared, mut session) = with_one_session(Older::Unasked);
        let (draft, project) = (session.draft(), session.project().part());
        let at = ecrit_core::Place {
            para: session.document().paragraphs()[0].id,
            at: 0,
        };
        let spot = Selection::cursor(at).within(draft);
        let types = Command::InsertText {
            part: draft,
            at,
            text: "a".to_owned(),
        };
        let names = Command::SetField {
            part: project,
            name: "Genre".to_owned(),
            change: ecrit_core::FieldChange::Add {
                text: "Drama".to_owned(),
                after: None,
            },
        };
        for n in 1..=HANDFUL {
            let mut edit = vec![types.clone()];
            edit.extend((n == HANDFUL).then(|| names.clone()));
            session.run(edit, Origin::Menu, 0, spot, spot).unwrap();
        }
        for record in session.records() {
            shared.hand_over(0, record).unwrap();
        }
        let Job::Edits(edits) = shared.lock().next_job() else {
            panic!("there is something to write");
        };
        assert_eq!(edits.len(), HANDFUL + 1);
    }

    /// Nothing comes any more from the file that was read. Undo would wait for it for ever.
    #[test]
    fn what_was_being_read_is_wished_for_again_when_the_file_changes() {
        for is_repaired in [false, true] {
            let (shared, _session) = with_one_session(Older::Reading { is_repaired });
            let mut state = shared.lock();
            let epoch = state.epoch;
            state.take_flusher();
            assert_eq!(state.epoch, epoch + 1);
            let older = &state.sessions[0].older;
            assert!(matches!(older, Older::Asked { is_repaired: now } if *now == is_repaired));
        }
    }

    /// What is in a file that was deleted can only be saved as long as it is open.
    #[test]
    fn that_the_file_is_gone_counts_more_than_damage() {
        let damaged = || Fault::Damaged(String::new());
        for [first, second] in [[damaged(), Fault::Gone], [Fault::Gone, damaged()]] {
            let mut state = State::new(Reach::default(), Found::default());
            state.add_damage(0, first);
            state.add_damage(0, second);
            assert_eq!(state.fault.unwrap().fault, Fault::Gone);
        }
    }

    /// The only sign for work inside SQLite that something more urgent has come up.
    #[test]
    fn an_edit_ends_long_work() {
        let (shared, mut session) = with_one_session(Older::Unasked);
        let place = ecrit_core::Place {
            para: session.document().paragraphs()[0].id,
            at: 0,
        };
        let Selection { anchor, cursor } = Selection::cursor(place);
        session
            .replace_range(anchor, cursor, "a", Origin::Typing, 0)
            .unwrap();
        assert!(!shared.hurry.load(Ordering::Relaxed));
        assert_eq!(shared.hand_over(0, &session.records()[0]), Ok(1));
        assert!(shared.hurry.load(Ordering::Relaxed));
    }
}
