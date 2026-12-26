// SPDX-License-Identifier: GPL-3.0-or-later
//! The thread that writes. It is the only one that uses the database, and does everything with it: first
//! what was handed over, then what somebody waits for, and then whatever is good for the history.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::Ordering;
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};

use ecrit_core::{PartId, SessionId};

use super::check::Check;
use super::claim::Claim;
use super::erase::Erased;
use super::folder::{Folder, Reach, Step, now_ms};
use super::format::Stored;
use super::held::AllHeld;
use super::open::{Beginning, Findings, History};
use super::point::{Point, Versions};
use super::rows::{KnownFile, PointRow};
use super::stretch::Stretch;
use super::waiting::{
    At, Chore, Erase, Fetched, Job, Life, Line, Older, Request, Shared, State, What, rest_of, wait,
};
use super::{Fault, said, without_panic};

/// So many edits come over from an earlier file at a time, or are fetched for undo. It takes some
/// milliseconds, and then the edits that were handed over meanwhile come first.
const PORTION: u64 = 1_000;
/// So many bytes of the file are looked through at a time.
const BYTES: usize = 1 << 20;
/// When the work that nobody waits for causes trouble, it rests, twice as long each time, up to so many
/// times the usual wait. Otherwise it might cause the next.
const LONGEST_REST: u32 = 100;

/// When somebody deletes the files again right after they were written, they are written once more at once, but
/// only so often in a row.
const AT_ONCE: u32 = 3;

pub(super) struct Writer {
    shared: Arc<Shared>,
    folder: Folder,
    /// The ID of the project, or nothing if there is none yet.
    project: String,
    /// Nothing while there is trouble.
    history: Option<History>,
    /// The files that were given up, until everything in them has come over. Somebody may delete them.
    held: AllHeld,
    /// When the file in use was begun because of trouble.
    begun: Option<Instant>,
    /// How often in a row the files were gone soon after that.
    gone_again: u32,
    retry_at: Instant,
    /// How long it is waited when nobody is there any more who could ask for another attempt.
    rest_at_end: Rest,
    look_at: Instant,
    last_write: Instant,
    rest: Rest,
    /// The second copy is another file, so nothing else has to wait when it cannot be made.
    second_copy_rest: Rest,
    /// The project after the last edit for which it was needed, and the number of that edit. The next point goes on from
    /// here, however many edits are waiting in memory.
    line: Option<(u64, Line)>,
    /// The number of what it is doing.
    work: u64,
    /// What is being fetched for undo in the session with this place in the list.
    reading: Option<(usize, Stretch)>,
    /// How often something could not be taken over, whatever the disk does, since that was last done.
    dead_ends: u32,
    packs: bool,
    check: Option<Check>,
    checks_structure: bool,
    copies: bool,
    /// The last of all, so that whatever goes wrong the files are closed before somebody else has the folder.
    claim: Option<Claim>,
}

/// Until when some work rests, and how often it has failed in a row.
struct Rest {
    until: Instant,
    failures: u32,
}

impl Rest {
    fn new(now: Instant) -> Self {
        Self {
            until: now,
            failures: 0,
        }
    }

    fn begins(&mut self, retry: Duration) {
        let times = 1u32.checked_shl(self.failures).unwrap_or(LONGEST_REST);
        self.until = Instant::now() + retry * times.min(LONGEST_REST);
        self.failures += 1;
    }
}

/// What the thread does next.
enum Next {
    Write(Job),
    Trouble(Fault),
    /// Somebody wants to know whether the files are there that were given up.
    LookAtHeld,
    /// What somebody has deleted is written once more, while a new file is used.
    Save,
    Begin,
    Answer(Request),
    Erase(Erase),
    Look,
    TakeOver,
    /// Writes down what the whole project is now.
    Point,
    Fetch,
    /// Looks for older steps for the session with this place in the list.
    FindOlder(usize),
    Pack,
    Check,
    CheckStructure,
    SecondCopy,
    Close(Instant),
    End,
}

impl Writer {
    pub fn new(shared: Arc<Shared>, history: History, claim: Claim) -> Result<Self, Fault> {
        let now = Instant::now();
        let database = history.database();
        let folder = history.folder().clone();
        let mut held = AllHeld::default();
        if database.takes_over()?.is_some() {
            held.add_older(&folder, database.number());
        }
        let writer = Self {
            folder,
            project: database.project()?,
            held,
            begun: None,
            gone_again: 0,
            retry_at: now,
            rest_at_end: Rest::new(now),
            look_at: now + shared.pace.look,
            last_write: now,
            rest: Rest::new(now),
            second_copy_rest: Rest::new(now),
            line: None,
            work: 0,
            reading: None,
            dead_ends: 0,
            packs: true,
            check: Some(database.start_check()),
            checks_structure: true,
            copies: false,
            history: Some(history),
            shared,
            claim: Some(claim),
        };
        writer.use_file(|_| {})?;
        Ok(writer)
    }

    pub fn run(mut self) {
        while let Err(panic) = catch_unwind(AssertUnwindSafe(|| self.work())) {
            self.trouble(Fault::Panicked(said(&*panic)));
        }
    }

    fn work(&mut self) {
        loop {
            let next = self.next();
            let done = match next {
                Next::End => match self.end() {
                    Ok(()) => return,
                    gone => gone,
                },
                Next::Close(by) => match self.close(by) {
                    Ok(()) => return,
                    gone => gone,
                },
                Next::Trouble(fault) => Err(fault),
                Next::LookAtHeld => {
                    self.look_at_held();
                    Ok(())
                }
                Next::Begin => {
                    self.begin_again();
                    Ok(())
                }
                Next::Save => {
                    self.save();
                    Ok(())
                }
                Next::Write(job) => self.write(job),
                Next::Erase(erase) => self.erase(erase),
                Next::Answer(request) => {
                    self.answer(request);
                    Ok(())
                }
                chore => self.do_chore(chore),
            };
            if let Err(fault) = done {
                self.trouble(fault);
            }
        }
    }

    /// Waits until there is something to do, and says what comes first.
    fn next(&mut self) -> Next {
        let shared = Arc::clone(&self.shared);
        let mut state = shared.lock();
        loop {
            let now = Instant::now();
            self.work = state.begins();
            if let Some(found) = state.fault.take()
                && found.epoch == state.epoch
            {
                self.work = found.work;
                return Next::Trouble(found.fault);
            }
            let until = if self.history.is_some() {
                match self.next_with_file(&mut state, now) {
                    Ok(next) => return next,
                    Err(until) => until,
                }
            } else if !state.is_gone && !state.is_seen() {
                return Next::LookAtHeld;
            } else if matches!(state.life, Life::Closing(_)) && !state.is_gone {
                return Next::End;
            } else if state.is_urgent || self.retry_at <= now {
                self.tries(&mut state);
                return Next::Begin;
            } else if state.life == Life::Dropped && !state.is_gone && state.is_on_disk() {
                return Next::End;
            } else {
                // Whoever asks for something from the file learns that there is none.
                let requests = std::mem::take(&mut state.requests);
                let erase = state.erase.take();
                if !requests.is_empty() || erase.is_some() {
                    drop(state);
                    drop((requests, erase));
                    state = shared.lock();
                    continue;
                }
                self.retry_at
            };
            state.writer_sleeps = true;
            state = wait(
                &shared.work,
                state,
                Some(until.saturating_duration_since(now)),
            );
            state.writer_sleeps = false;
        }
    }

    /// An attempt begins that somebody may be waiting for.
    fn tries(&self, state: &mut State) {
        state.is_urgent = false;
        state.tried = self.work;
    }

    /// What it is doing was refused, and is not tried again at once.
    fn is_refused(&self, state: &mut State) {
        state.refused = state.refused.max(self.work);
    }

    /// What comes first while there is a file to write to, or until when nothing does.
    fn next_with_file(&mut self, state: &mut State, now: Instant) -> Result<Next, Instant> {
        // Also when much is waiting, so that no stretch between two points gets long.
        // Whatever else may rest, this has to be done: without it the project would take ever longer to open.
        if state.is_point_due(&self.shared.pace) {
            return Ok(Next::Point);
        }
        match state.next_job() {
            Job::Nothing => {}
            job => return Ok(Next::Write(job)),
        }
        if state.unsaved.is_some() {
            return self.next_while_unsaved(state, now);
        }
        if let Life::Closing(by) = state.life {
            return Ok(Next::Close(by));
        }
        if state.life == Life::Dropped {
            return Ok(Next::End);
        }
        // Until everything has come over the answers would be wrong. If that fails, they are as good as they
        // can be.
        if (!state.takes_over || state.takes_over_later)
            && let Some(request) = state.requests.pop_front()
        {
            return Ok(Next::Answer(request));
        }
        if !state.takes_over
            && let Some(erase) = state.erase.take()
        {
            state.is_erasing = true;
            return Ok(Next::Erase(erase));
        }
        if self.look_at <= now {
            return Ok(Next::Look);
        }
        if now < self.rest.until {
            return Err(self.look_at.min(self.rest.until));
        }
        if let Some(chore) = self.next_chore(state) {
            return Ok(chore);
        }
        let calm = self.last_write + self.shared.pace.quiet;
        let copies = self.copies && self.second_copy_rest.until <= now;
        if self.check.is_none() && !self.checks_structure && !copies {
            return Err(self.look_at);
        }
        if now < calm {
            return Err(self.look_at.min(calm));
        }
        // From here on every edit that is handed over sets this again.
        self.shared.hurry.store(false, Ordering::Relaxed);
        Ok(if self.check.is_some() {
            Next::Check
        } else if self.checks_structure {
            Next::CheckStructure
        } else {
            Next::SecondCopy
        })
    }

    /// An old file is only in the hands of this thread. So this must not end, and nothing can come over yet. Whoever
    /// asks for something gets what the new file says.
    fn next_while_unsaved(&mut self, state: &mut State, now: Instant) -> Result<Next, Instant> {
        if let Some(request) = state.requests.pop_front() {
            return Ok(Next::Answer(request));
        }
        if state.is_urgent || self.retry_at <= now {
            self.tries(state);
            return Ok(Next::Save);
        }
        if self.look_at <= now {
            return Ok(Next::Look);
        }
        Err(self.look_at.min(self.retry_at))
    }

    /// The next small piece of work that nobody waits for.
    fn next_chore(&mut self, state: &mut State) -> Option<Next> {
        if state.takes_over {
            return Some(Next::TakeOver);
        }
        if self.reading.is_some() {
            return Some(Next::Fetch);
        }
        for (n, own) in state.sessions.iter_mut().enumerate() {
            if let Older::Asked { is_repaired } = own.older {
                own.older = Older::Reading { is_repaired };
                return Some(Next::FindOlder(n));
            }
        }
        self.packs.then_some(Next::Pack)
    }

    /// Does something with the file, while it can be seen how long that takes.
    fn on_disk<T>(
        &mut self,
        work: impl FnOnce(&mut History) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        let history = self.history.as_mut();
        let history = history.ok_or(Fault::Misuse("There is no file."))?;
        self.shared.asks_the_disk();
        let done = work(history);
        self.shared.lock().writing = None;
        done
    }

    /// Writes some of what was handed over.
    fn write(&mut self, job: Job) -> Result<(), Fault> {
        let mut at = self.shared.lock().committed;
        match job {
            Job::Nothing => return Ok(()),
            Job::Edits(mut edits) => {
                edits.truncate(few_enough(&edits, self.shared.pace.copy_every));
                let before = at.edit;
                at.edit += edits.len() as u64;
                let is_of_several = edits.last().is_some_and(is_of_several);
                let point = match is_of_several.then(|| self.line_at(at.edit)).transpose()? {
                    Some(Some(line)) => {
                        let last = self.on_disk(|history| history.database().last_point(before))?;
                        let known = last.map(|(_, known)| known).unwrap_or_default();
                        Some(line.point(at.edit, Some(&known))?)
                    }
                    _ => None,
                };
                self.on_disk(|history| write_edits(history, &edits, point.as_ref()))?;
                let mut state = self.shared.lock();
                state.count_written(&edits);
                if point.is_some() {
                    state.is_copied();
                }
            }
            Job::Note(note) => {
                at.notes += 1;
                self.write_note(note.what)?;
            }
        }
        self.last_write = Instant::now();
        self.is_written(at);
        Ok(())
    }

    fn is_written(&self, at: At) {
        let Some(history) = &self.history else {
            return;
        };
        let mut state = self.shared.lock();
        state.committed = at;
        state.reach = history.database().reach();
        drop(state);
        self.shared.flush.notify_one();
    }

    fn write_note(&mut self, what: What) -> Result<(), Fault> {
        match what {
            What::Opened(session) => self.write_opened(session),
            What::Closed(session) => {
                let sitting = self.shared.lock().sessions[session].sitting.clone();
                let at_ms = sitting.closed_ms.unwrap_or_else(now_ms);
                (self.packs, self.copies) = (true, true);
                self.on_disk(|history| {
                    about_to_write(history)?;
                    let closed = history.database().close_session(sitting.session, at_ms);
                    closed.map(|_| ())
                })
            }
            What::File(number, file) => self.on_disk(|history| {
                about_to_write(history)?;
                history.database_mut().put_file(number, &file)
            }),
            What::Found => {
                let found = self.shared.lock().found.findings.clone();
                self.on_disk(|history| {
                    about_to_write(history)?;
                    history.database_mut().set_found(&found)
                })
            }
        }
    }

    /// Writes that a session has begun, and what the project was then. If the history begins anew there, everything that was
    /// found is written with it: from then on nobody can see any more that a part is older than it was.
    fn write_opened(&mut self, session: usize) -> Result<(), Fault> {
        let (sitting, starts, found) = {
            let state = self.shared.lock();
            let own = &state.sessions[session];
            let found = state.found.findings.clone();
            (own.sitting.clone(), own.starts, own.starts.then_some(found))
        };
        let here = self.point_begins();
        let last = self.on_disk(|history| history.database().last_point(here))?;
        let line = self.line_at(here)?;
        let (mut same, mut point) = (None, None);
        if let Some(line) = &line {
            let documents = line.project.documents().count();
            match last {
                // If nothing was written since the last point, that one stays. It may say that the history begins
                // there. Only the draft that is open may be another one.
                Some((row, known)) if !starts && row.after == here && known.len() == documents => {
                    let open = line.open;
                    same = (row.open != open).then_some(PointRow { open, ..row });
                }
                last => {
                    // A copy may be missing at a point that no edit leads to.
                    let was_start =
                        matches!(&last, Some((row, _)) if row.starts && row.after == here);
                    let known = last.map(|(_, known)| known).unwrap_or_default();
                    let known = (!starts && !was_start).then_some(&known);
                    point = Some(line.point(here, known)?);
                }
            }
        }
        let project = line.map(|line| line.project.part().to_string());
        let project = project.filter(|project| *project != self.project);
        self.on_disk(|history| {
            about_to_write(history)?;
            history.database_mut().at_once(|database| {
                database.open_session(&sitting)?;
                if let Some(found) = &found {
                    database.set_found(found)?;
                }
                if let Some(project) = &project {
                    database.set_project(project)?;
                }
                if let Some(row) = &same {
                    database.put_row(row)?;
                }
                point.map_or(Ok(()), |point| database.put(&point))
            })
        })?;
        self.project = project.unwrap_or_else(|| std::mem::take(&mut self.project));
        Ok(())
    }

    /// The last edit that is written, where a point is to come. Whatever becomes of that, the next one is due only some
    /// time after it.
    fn point_begins(&self) -> u64 {
        let mut state = self.shared.lock();
        state.is_copied();
        state.committed.edit
    }

    /// What the project is after an edit. `None` if no session was open then, or none is known any more because all of it
    /// is on the disk.
    fn line_at(&mut self, edit: u64) -> Result<Option<Line>, Fault> {
        let scripts = self.shared.scripts();
        let before = self.shared.lock().before;
        let Some(first) = scripts.of(edit) else {
            return Ok(None);
        };
        // The one from the last time is as good if it is of the same session, and all edits since are still here.
        let known = self.line.take().filter(|(at, line)| {
            line.session == first.session && (before.max(first.from)..=edit).contains(at)
        });
        let (from, mut line) = known.unwrap_or_else(|| (before, first.clone()));
        let edits = self.shared.edits_between(&scripts, from, edit);
        drop(scripts);
        edits.iter().for_each(|stored| line.apply(stored));
        self.line = Some((edit, line.clone()));
        Ok(Some(line))
    }

    fn answer(&mut self, request: Request) {
        // What somebody else does with the history is no reason to give up the file.
        let answered = catch_unwind(AssertUnwindSafe(|| {
            self.on_disk(|history| {
                request(history);
                Ok(())
            })
        }));
        if answered.is_err() {
            self.shared.lock().writing = None;
        }
    }

    /// Erases for good. What is handed over meanwhile is written between the portions.
    fn erase(&mut self, erase: Erase) -> Result<(), Fault> {
        let Erase {
            by,
            until,
            forget,
            answer,
        } = erase;
        let mut written = Ok(());
        let erased = self.erase_until(until, &forget, by, &mut written);
        // Then nobody knows which file counts, or something in this one has to be repaired first.
        if let Err(fault @ (Fault::Disk(_) | Fault::Damaged(_) | Fault::Gone)) = &erased {
            written = written.and(Err(fault.clone()));
        }
        let mut state = self.shared.lock();
        state.is_erasing = false;
        state.erasures += 1;
        drop(state);
        // Nobody may be waiting any more.
        let _ = answer.send(erased);
        written
    }

    /// `written` says whether anything went wrong with the file that is in use.
    fn erase_until(
        &mut self,
        until: u64,
        forget: &[PartId],
        by: Instant,
        written: &mut Result<(), Fault>,
    ) -> Result<Erased, Fault> {
        let mut erasure =
            self.on_disk(|history| history.start_erasing_by(until, forget, Some(by)))?;
        // What comes later than now is brought over at the end. Someone who writes fast does not hold it up.
        let mut left = self.shared.lock().committed.edit.saturating_sub(until) / PORTION;
        let brought = loop {
            match self.on_disk(|history| history.erase_some(&mut erasure, PORTION)) {
                Ok(true) if left > 0 => left -= 1,
                Ok(_) => break Ok(()),
                Err(fault) => break Err(fault),
            }
            let job = self.shared.lock().next_job();
            *written = self.write(job);
            if written.is_err() {
                break written.clone();
            }
        };
        if let Err(fault) = brought {
            self.on_disk(|history| {
                history.stop_erasing(erasure);
                Ok(())
            })?;
            return Err(fault);
        }
        self.take_back_file();
        // It is looked for again, whether this works or not.
        (self.reading, self.line) = (None, None);
        let open = self.open_sessions();
        let erased = self.on_disk(|history| history.finish_erasing(erasure, &open));
        self.use_file(|_| {})?;
        let erased = erased?;
        // What was read for undo holds the words too. Nobody will ask for it any more.
        self.copies = true;
        let at = {
            let mut state = self.shared.lock();
            state.stretches.clear();
            for own in &mut state.sessions {
                own.older = Older::Unasked;
            }
            state.found.findings.left = erased.left.clone();
            state.news += 1;
            state.committed.edit
        };
        // All of it is on the disk now, so nothing of before stays in memory either.
        self.shared.let_go(at);
        {
            let mut state = self.shared.lock();
            state.flushed.edit = at;
            state.was_flushed = None;
        }
        self.shared.wake_all();
        Ok(erased)
    }

    fn do_chore(&mut self, chore: Next) -> Result<(), Fault> {
        let is_second_copy = matches!(chore, Next::SecondCopy);
        let retry = self.shared.pace.retry;
        let done = match chore {
            Next::Look => return self.look(),
            Next::TakeOver => self.take_over(),
            Next::Point => self.put_point(),
            Next::FindOlder(session) => self.find_older(session),
            Next::Fetch => self.fetch(),
            Next::Pack => self.pack(),
            Next::Check => self.look_through(),
            Next::CheckStructure => {
                let hurry = Arc::clone(&self.shared.hurry);
                self.on_disk(|history| history.database_mut().check_structure(&hurry))
                    .map(|()| self.checks_structure = false)
            }
            Next::SecondCopy => self.second_copy(),
            _ => Ok(()),
        };
        match done {
            Ok(()) if is_second_copy => {
                self.second_copy_rest.failures = 0;
                Ok(())
            }
            Ok(()) => {
                // Much may come over well before the same fails once more.
                if !self.shared.lock().takes_over {
                    self.rest.failures = 0;
                }
                Ok(())
            }
            Err(Fault::Interrupted) => {
                self.last_write = Instant::now();
                Ok(())
            }
            // Beginning a new file has not helped the last time.
            Err(Fault::Damaged(_)) if is_second_copy && self.second_copy_rest.failures > 0 => {
                self.second_copy_rest.begins(retry);
                Ok(())
            }
            // That was another file. This one is as good as before.
            Err(Fault::Full | Fault::Disk(_) | Fault::Gone) if is_second_copy => {
                self.second_copy_rest.begins(retry);
                Ok(())
            }
            // The new file will be good, and somebody may be waiting for what comes over into it.
            Err(fault @ Fault::Damaged(_)) => {
                if is_second_copy {
                    self.second_copy_rest.begins(retry);
                }
                Err(fault)
            }
            Err(fault) => {
                self.rest.begins(retry);
                Err(fault)
            }
        }
    }

    fn look(&mut self) -> Result<(), Fault> {
        self.look_at = Instant::now() + self.shared.pace.look;
        let is_in_place = self.on_disk(|history| Ok(history.is_in_place()))?;
        is_in_place.then_some(()).ok_or(Fault::Gone)
    }

    fn take_over(&mut self) -> Result<(), Fault> {
        let taken = self.open_old_files().and_then(|()| {
            self.on_disk(|history| without_panic(|| history.take_over_some(PORTION)))
        });
        let taken = match taken {
            Err(fault) if fault.comes_again() => {
                self.dead_ends += 1;
                match self.dead_ends {
                    // It may have to do with the new file. Whatever fails after that would begin one after another.
                    1 => Err(fault),
                    more => {
                        let most = PORTION << more.min(32);
                        self.on_disk(|history| history.pass_over(most)).map(Some)
                    }
                }
            }
            Ok(None) => {
                self.held.clear();
                self.dead_ends = 0;
                Ok(None)
            }
            taken => {
                self.dead_ends = self.dead_ends.min(1);
                taken
            }
        };
        let mut state = self.shared.lock();
        state.takes_over_later = taken.is_err();
        state.takes_over = !matches!(taken, Ok(None));
        if let Ok(Some(taken)) = &taken {
            if *taken != Findings::default() {
                state.found.findings.add(taken.clone());
                state.news += 1;
            }
        } else if taken.is_ok() && state.found.findings.unfinished.take().is_some() {
            state.news += 1;
        }
        state.is_known_to_be_lost();
        drop(state);
        self.shared.wake_all();
        taken.map(|_| ())
    }

    fn open_old_files(&mut self) -> Result<(), Fault> {
        let history = self.history.as_ref();
        if history.is_some_and(|history| history.taking_over.is_some()) {
            return Ok(());
        }
        self.on_disk(History::open_old_files)?;
        // One that somebody has deleted before that would count as lost.
        let are_open = self.held.are_in(&self.folder);
        are_open.then_some(()).ok_or(Fault::Gone)
    }

    /// Writes down what the whole project is now, with full copies of what has changed since the last time.
    fn put_point(&mut self) -> Result<(), Fault> {
        let here = self.point_begins();
        let Some(line) = self.line_at(here)? else {
            return Ok(());
        };
        let last = self.on_disk(|history| history.database().last_point(here))?;
        if last.as_ref().is_some_and(|(row, _)| row.after == here) {
            return Ok(());
        }
        let known = last.map(|(_, known)| known).unwrap_or_default();
        let point = line.point(here, Some(&known))?;
        self.on_disk(|history| history.database_mut().put(&point))
    }

    fn pack(&mut self) -> Result<(), Fault> {
        let open = self.open_sessions();
        let most = self.shared.pace.pack;
        self.packs = self.on_disk(|history| history.database_mut().pack_some(&open, most))?;
        Ok(())
    }

    fn open_sessions(&self) -> Vec<SessionId> {
        let state = self.shared.lock();
        let open = state.sessions.iter().map(|own| &own.sitting);
        let open = open.filter(|sitting| sitting.closed_ms.is_none());
        open.map(|sitting| sitting.session).collect()
    }

    fn look_through(&mut self) -> Result<(), Fault> {
        let Some(mut check) = self.check.take() else {
            return Ok(());
        };
        if self.on_disk(|history| history.database().check_some(&mut check, BYTES))? {
            self.check = Some(check);
        }
        Ok(())
    }

    fn second_copy(&mut self) -> Result<(), Fault> {
        let hurry = Arc::clone(&self.shared.hurry);
        self.on_disk(|history| history.second_copy(&hurry))?;
        self.copies = false;
        Ok(())
    }

    /// Finds the stretch before the one that a session knows.
    fn find_older(&mut self, session: usize) -> Result<(), Fault> {
        let (start, first) = {
            let own = &self.shared.lock().sessions[session];
            (own.start, own.first.clone())
        };
        let found = self.on_disk(|history| history.database().older(start, &first));
        let epoch = self.shared.lock().epoch;
        match found {
            Ok(Some(stretch)) => self.reading = Some((session, stretch)),
            Ok(None) => {
                let gone = Fault::Damaged("The edits before are gone.".to_owned());
                self.shared.cannot_read(session, epoch, gone);
            }
            Err(fault @ (Fault::Damaged(_) | Fault::Newer(_))) => {
                self.shared.cannot_read(session, epoch, fault);
            }
            Err(fault) => return Err(fault),
        }
        Ok(())
    }

    /// Takes the next portion of a stretch out of the file. Going through it is the work of another thread.
    fn fetch(&mut self) -> Result<(), Fault> {
        let Some((session, mut stretch)) = self.reading.take() else {
            return Ok(());
        };
        if self.on_disk(|history| history.database().fetch(&mut stretch, PORTION))? {
            self.reading = Some((session, stretch));
            return Ok(());
        }
        let mut state = self.shared.lock();
        let epoch = state.epoch;
        state.stretches.push_back(Fetched {
            session,
            stretch,
            epoch,
        });
        drop(state);
        self.shared.watch.notify_one();
        Ok(())
    }

    /// Gives the file to the thread that flushes. What changes with that has to change under the same lock, or
    /// a flush counts for what the file does not have.
    fn use_file(&self, change: impl FnOnce(&mut State)) -> Result<(), Fault> {
        let Some(history) = &self.history else {
            return Ok(());
        };
        let flusher = history.flusher()?;
        let takes_over = history.database().takes_over()?.is_some();
        let mut state = self.shared.lock();
        let old = state.take_flusher();
        state.flusher = Some(flusher);
        state.takes_over = takes_over;
        state.reach = history.database().reach();
        change(&mut state);
        drop(state);
        self.shared.flush.notify_one();
        drop(old);
        Ok(())
    }

    /// Takes it back, which can last as long as the disk is busy with it.
    fn take_back_file(&self) {
        let mut state = self.shared.lock();
        let old = state.take_flusher();
        while state.is_flusher_out {
            state = wait(&self.shared.done, state, None);
        }
        drop(state);
        drop(old);
    }

    /// Gives up the file. A new one is begun at once, unless that was done just now.
    fn trouble(&mut self, fault: Fault) {
        let now = Instant::now();
        let retry = self.shared.pace.retry;
        let is_soon = self.begun.is_some_and(|begun| now < begun + retry);
        if !is_soon {
            self.gone_again = 0;
        }
        // A mistake that is made while a file is begun would be made again and again.
        let is_mistake = self.history.is_none() && matches!(fault, Fault::Panicked(_));
        let is_soon = is_mistake || (is_soon && !self.is_tried_at_once(&fault));
        self.retry_at = if is_soon { now + retry } else { now };
        self.reading = None;
        self.check = None;
        self.checks_structure = false;
        self.shared.asks_the_disk();
        if let Some(history) = self.history.take() {
            // Whatever has gone wrong with it, somebody may have deleted it, or do that before its edits have
            // come over.
            self.held.add(history.database().number(), history.hold());
            self.held.add_second_copy(&self.folder);
            // After a panic it may not even let itself be closed.
            let _ = catch_unwind(AssertUnwindSafe(|| history.abandon()));
        }
        let is_gone = !self.held.are_found(&self.folder);
        let mut state = self.shared.lock();
        let flusher = state.take_flusher();
        state.writing = None;
        state.is_erasing = false;
        state.is_gone = is_gone;
        state.unsaved = None;
        if is_gone && state.is_closed() {
            // What was done already was done in that file.
            state.undone = Chore::ALL.to_vec();
        }
        if state.trouble.is_none() && !is_soon {
            state.troubles += 1;
        }
        if is_soon {
            self.is_refused(&mut state);
            // That can be from before a question. Then whoever waits has to ask for another file.
            state.tried = 0;
        }
        state.has_trouble(&fault);
        state.trouble = Some(fault.clone());
        // The next file is begun with this, so it is told even if the app is killed before it is shown.
        state.has_found_damage(&fault);
        drop(state);
        self.shared.wake_all();
        drop(flusher);
    }

    fn look_at_held(&mut self) {
        let begun = Instant::now();
        self.shared.asks_the_disk();
        let are_found = self.held.are_found(&self.folder);
        let mut state = self.shared.lock();
        state.writing = None;
        state.is_gone = !are_found;
        if are_found {
            state.seen = Some(begun);
        }
        drop(state);
        self.shared.wake_all();
    }

    /// That somebody has deleted the files does not mean that the disk refuses anything.
    fn is_tried_at_once(&mut self, fault: &Fault) -> bool {
        self.gone_again += u32::from(*fault == Fault::Gone);
        *fault == Fault::Gone && self.gone_again <= AT_ONCE
    }

    fn begin_again(&mut self) {
        self.shared.asks_the_disk();
        // First of all what somebody has deleted, so that the next opening finds it if this gets no further. If
        // there is no room for that, there may still be enough for a new file, which is small.
        let saved = self.write_missing();
        // If somebody has just deleted it again, that is no lack of room.
        let is_gone_again = saved == Err(Fault::Gone) && self.gone_again < AT_ONCE;
        let begun = match is_gone_again {
            true => Err(Fault::Gone),
            false => self.held.clear_the_way(&self.folder),
        };
        let is_saved = saved.is_ok() && begun.is_ok();
        let begun = begun.and_then(|()| self.begin_from_memory());
        self.shared.lock().writing = None;
        let begun = begun.and_then(|(history, at, files)| {
            self.history = Some(history);
            // Somebody may have put another history there just before the old one was set aside. Nothing may come over
            // from that.
            if saved.is_ok() && !self.held.are_in(&self.folder) {
                return Err(Fault::Gone);
            }
            self.go_on(at, &files, saved.err())
        });
        if let Err(fault) = begun {
            if self.history.is_some() {
                // The new file is there and has taken the place of the others.
                return self.trouble(fault);
            }
            let is_gone = !self.held.are_found(&self.folder);
            // It was all there a moment ago.
            let is_gone_again = is_saved && is_gone;
            let fault = if is_gone_again { Fault::Gone } else { fault };
            let is_at_once = self.is_tried_at_once(&fault);
            self.retry_at = Instant::now();
            if !is_at_once {
                self.is_tried_later();
            }
            let mut state = self.shared.lock();
            state.is_gone = is_gone;
            if !is_at_once {
                self.is_refused(&mut state);
            }
            state.has_trouble(&fault);
            state.trouble = Some(fault);
        }
        self.shared.wake_all();
    }

    /// Writes once more what somebody has deleted, after a new file was begun without it.
    fn save(&mut self) {
        self.shared.asks_the_disk();
        let saved = self.write_missing();
        let saved = saved.and_then(|()| self.held.set_others_aside(&self.folder));
        let saved = saved.and_then(|()| self.held.remove_left_wals(&self.folder));
        let is_gone = !self.held.are_in(&self.folder);
        let is_at_once = matches!(&saved, Err(fault) if self.is_tried_at_once(fault));
        if saved.is_err() && !is_at_once {
            self.is_tried_later();
        }
        let mut state = self.shared.lock();
        state.writing = None;
        state.is_gone = is_gone;
        if saved.is_err() && !is_at_once {
            self.is_refused(&mut state);
        }
        state.unsaved = saved.err();
        state.takes_over_later = state.unsaved.is_some();
        if let Some(fault) = state.unsaved.clone() {
            state.has_trouble(&fault);
        }
        drop(state);
        self.shared.wake_all();
    }

    fn write_missing(&mut self) -> Result<(), Fault> {
        self.held.part_from_others(&self.folder)?;
        let saved = self.held.write_missing(&self.folder);
        if let Some(fault) = self.held.given_up() {
            self.shared.lock().given_up = Some(fault);
        }
        saved
    }

    /// If nobody is there any more who waits for it, it rests longer each time.
    fn is_tried_later(&mut self) {
        let retry = self.shared.pace.retry;
        self.retry_at = Instant::now() + retry;
        if self.shared.lock().life != Life::Going {
            self.rest_at_end.begins(retry);
            self.retry_at = self.rest_at_end.until;
        }
    }

    /// Begins a new file from the projects and from all edits that are in memory. Also says how far that goes,
    /// and what is known about script files that is still to be written.
    fn begin_from_memory(&self) -> Result<(History, At, Files), Fault> {
        let scripts = self.shared.scripts();
        let (at, before, sittings, starts, files, next_file, found) = {
            let state = self.shared.lock();
            let sittings: Vec<_> = state.sessions.iter().map(|s| s.sitting.clone()).collect();
            let starts: Vec<bool> = state.sessions.iter().map(|s| s.starts).collect();
            let files: Files = state.notes.iter().filter_map(file_in).collect();
            let found = state.found.findings.clone();
            let next_file = state.next_file;
            (
                state.handed,
                state.before,
                sittings,
                starts,
                files,
                next_file,
                found,
            )
        };
        let waiting = self.shared.edits_between(&scripts, before, at.edit);
        let lines = scripts.0.clone();
        drop(scripts);
        let project = lines.last().map(|line| line.project.part().to_string());
        let project = project.unwrap_or_else(|| self.project.clone());
        let points = points_in(lines, before, &waiting, &starts)?;
        let first_file = files.iter().map(|(number, _)| *number).min();
        let own = self.held.numbers();
        let beginning = Beginning {
            project: &project,
            points: &points,
            waiting: &waiting,
            sittings: &sittings,
            reach: Reach {
                edit: at.edit,
                file: first_file.unwrap_or(next_file) - 1,
            },
            above: self.held.highest(),
            own: Some(&own),
            found,
        };
        let history = History::begin_again(&self.folder, &beginning)?;
        Ok((history, at, files))
    }

    /// The new file is there, with everything up to a point. What was known about script files comes next. Only
    /// when that is in it too, the file goes to the thread that flushes: whatever that puts on the disk is
    /// called safe. `unsaved` says why an old file is not in the folder.
    fn go_on(&mut self, at: At, files: &Files, unsaved: Option<Fault>) -> Result<(), Fault> {
        if unsaved.is_some() {
            self.is_tried_later();
        }
        let now = Instant::now();
        (self.begun, self.look_at) = (Some(now), now + self.shared.pace.look);
        self.packs = true;
        self.on_disk(|history| {
            let database = history.database_mut();
            let mut files = files.iter();
            files.try_for_each(|(number, file)| database.put_file(*number, file))
        })?;
        self.use_file(|state| {
            state.committed = at;
            state.trouble = None;
            state.is_gone = unsaved.is_some();
            state.takes_over_later = unsaved.is_some();
            if let Some(fault) = &unsaved {
                self.is_refused(state);
                state.has_trouble(fault);
            }
            state.unsaved = unsaved;
            state.flushed.edit = at.edit;
            if files.is_empty() {
                let done = (at.notes - state.flushed.notes) as usize;
                state.notes.drain(..done);
                state.flushed.notes = at.notes;
            }
            state.is_copied();
        })?;
        self.shared.let_go(at.edit);
        Ok(())
    }

    /// Nobody can hand over anything any more, and everything is written.
    fn end(&mut self) -> Result<(), Fault> {
        // Nobody can be told any more that something is not on the disk, so it is tried until it is.
        if let Some(fault) = self.close_file(true)?
            && !self.shared.lock().is_on_disk()
        {
            return Err(fault);
        }
        self.is_over();
        Ok(())
    }

    /// Closes the file, or gives it up if it is not good, and says why closing it was refused.
    ///
    /// [`Fault::Gone`] says that the next opening would not find everything. Then nothing is over yet.
    fn close_file(&mut self, is_good: bool) -> Result<Option<Fault>, Fault> {
        self.take_back_file();
        let history = self.history.as_ref();
        // Closing removes the `-wal` file by its name, whoever has put that there.
        if history.is_some_and(|history| !history.is_in_place()) {
            return Err(Fault::Gone);
        }
        let mut refused = None;
        if let Some(history) = self.history.take() {
            // Somebody may delete it while it is being closed.
            self.held.add(history.database().number(), history.hold());
            if is_good {
                refused = history.close().err();
            } else {
                history.abandon();
            }
        }
        let are_found = self.held.are_found(&self.folder);
        are_found.then_some(refused).ok_or(Fault::Gone)
    }

    /// The edits are safe. What is good for the next time is done as far as there is time for it.
    fn close(&mut self, by: Instant) -> Result<(), Fault> {
        // Saving what somebody has deleted comes before everything that takes long.
        self.look()?;
        let is_done = |chore, writer: &Self| {
            writer
                .shared
                .lock()
                .undone
                .retain(|undone| *undone != chore);
        };
        is_done(Chore::EndSessions, self);
        self.packs = true;
        let mut packed = Ok(());
        while packed.is_ok() && Instant::now() < by {
            // Without the rest of an earlier file there is no second copy.
            let takes_over = self.shared.lock().takes_over;
            packed = match (takes_over, self.packs) {
                (true, _) => self.take_over(),
                (false, true) => self.pack(),
                (false, false) => break,
            };
        }
        if !self.packs {
            is_done(Chore::Pack, self);
        }
        let mut copied = Ok(());
        if packed.is_ok() && self.has_time(by) {
            copied = self.second_copy();
            if copied.is_ok() {
                is_done(Chore::SecondCopy, self);
            }
        }
        // All of the file is looked through for that. The next opening repairs what was found.
        if let Some(fault @ Fault::Damaged(_)) = packed.clone().and(copied).err() {
            let found = {
                let mut state = self.shared.lock();
                state.troubles += 1;
                state.has_found_damage(&fault);
                state.last_trouble = Some(fault);
                state.found.findings.clone()
            };
            // An app that is closing may not show it any more. If it cannot be written either, the next opening
            // has to find it by itself.
            let _ = self.on_disk(|history| history.database_mut().set_found(&found));
        }
        // After a fault the file is left as it is. All edits are on the disk already. So it is when the time is over: to
        // bring the `-wal` file into the database can take a slow disk as long as all of the rest, and whoever wants to
        // open the history again would wait for it. The next opening does it.
        let is_good = packed.is_ok() && Instant::now() < by;
        if self.close_file(is_good)?.is_none() && is_good {
            is_done(Chore::CloseFile, self);
        }
        self.is_over();
        Ok(())
    }

    /// Whether long work can still begin. It ends when whoever waits runs out of time.
    fn has_time(&self, by: Instant) -> bool {
        let _state: MutexGuard<'_, State> = self.shared.lock();
        self.shared.hurry.store(false, Ordering::Relaxed);
        Instant::now() < by
    }

    fn is_over(&mut self) {
        // From here on the same history can be opened again. All of its files have to be closed before that.
        self.held.clear();
        self.claim = None;
        let mut state = self.shared.lock();
        state.life = Life::Over;
        let requests = std::mem::take(&mut state.requests);
        let erase = state.erase.take();
        drop(state);
        drop((requests, erase));
        self.shared.wake_all();
    }
}

type Files = Vec<(u64, Arc<KnownFile>)>;

fn file_in(note: &super::waiting::Note) -> Option<(u64, Arc<KnownFile>)> {
    match &note.what {
        What::File(number, file) => Some((*number, Arc::clone(file))),
        _ => None,
    }
}

/// The points of a new file: one before the first edit in memory, one after the last, one after every edit of several
/// parts, and one wherever a session went on with something else than what the edits before lead to. `starts` says that
/// of each session.
///
/// Nothing in the new file leads to the first one. What is in the old file may, and that is found out when it has come
/// over.
fn points_in(
    lines: Vec<Line>,
    before: u64,
    waiting: &[Stored],
    starts: &[bool],
) -> Result<Vec<Point>, Fault> {
    let mut points: Vec<Point> = vec![];
    let mut known = Versions::new();
    let last = waiting.last().map_or(before, |last| last.id);
    // All edits before the last one that begins there are in it.
    let passed = lines.iter().rposition(|line| line.from <= before);
    let mut lines = lines.into_iter().skip(passed.unwrap_or(0)).peekable();
    while let Some(mut line) = lines.next() {
        let from = line.from.max(before);
        if points.is_empty() || starts[line.session] {
            points.pop_if(|last| last.row.after == from);
            points.push(line.point(from, None)?);
            known = line.project.versions();
        } else if let Some(last) = points.last_mut().filter(|last| last.row.after == from) {
            // The project is the same, and only the draft that is open may be another one.
            last.row.open = line.open;
        }
        let until = lines.peek().map_or(last, |next| next.from);
        let own = waiting
            .iter()
            .filter(|own| (from + 1..=until).contains(&own.id));
        for stored in own {
            line.apply(stored);
            let is_end = is_of_several(stored) && rest_of(stored) == 0;
            if is_end || stored.id == last {
                points.push(line.point(stored.id, Some(&known))?);
                known = line.project.versions();
            }
        }
    }
    Ok(points)
}

/// Whether a record belongs to an edit that has changed several parts. Such an edit gets a point of its own, in the same
/// transaction. What it has moved is in the copies of those parts then, and is not gone when a line of it is damaged.
fn is_of_several(stored: &Stored) -> bool {
    !stored.parts.is_empty()
}

/// How many of the edits are written at once, without tearing one apart. Some of them can be as large as a novel, and
/// then a point is due after a few. One of several parts is the last.
fn few_enough(edits: &[Stored], copy_every: u64) -> usize {
    let mut weight = 0;
    let fit = edits.iter().take_while(|stored| {
        let is_early = weight < copy_every;
        weight += stored.record.weight() as u64;
        is_early
    });
    let count = fit.count();
    let count = edits[..count]
        .iter()
        .position(is_of_several)
        .map_or(count, |at| at + 1);
    count + edits[..count].last().map_or(0, rest_of)
}

fn write_edits(
    history: &mut History,
    edits: &[Stored],
    point: Option<&Point>,
) -> Result<(), Fault> {
    about_to_write(history)?;
    let database = history.database_mut();
    match edits {
        [edit] => database.append(edit),
        // Several have piled up. Written as one they are all there sooner than one by one.
        _ => database.at_once(|database| {
            edits.iter().try_for_each(|e| database.append(e))?;
            point.map_or(Ok(()), |point| database.put(point))
        }),
    }
}

fn about_to_write(history: &History) -> Result<(), Fault> {
    let path = || Step::Commit(history.database().path().to_owned());
    Ok(history.folder().about_to(path)?)
}
