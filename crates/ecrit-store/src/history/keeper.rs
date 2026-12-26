// SPDX-License-Identifier: GPL-3.0-or-later
//! Keeps the history of a project while someone writes. Whoever hands over an edit never waits: it is in
//! memory then, and stays there until it is on the disk.
//!
//! Three threads do the rest. One writes and is the only one that uses the [`History`]. One flushes. One
//! never touches the disk, and tells the app when the other two get stuck. When something goes wrong with
//! the file, a new one is begun from memory, again and again until it works.
//!
//! In this order: [`Keeper::open`], then [`Keeper::resume`], or [`Keeper::begin`] for a new project,
//! [`Session::hand_over`] after every edit, and [`Keeper::close`]. One session at a time holds the whole project.

use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::sync::{Arc, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use ecrit_core::{PartId, Past, Project, Record};

use super::Fault;
use super::claim::{Claim, Sign};
use super::erase::Erased;
use super::findings::SPOILED;
use super::folder::{Folder, Said, now_ms};
use super::numbers::HIGHEST;
use super::open::{Beginning, Findings, History, Recalled};
use super::rows::{FileState, KnownFile, Sitting};
use super::waiting::{At, CLOSED, Erase, HALF, Life, Line, Older, Own, Shared, State, What, wait};
pub use super::waiting::{Chore, Found, Pace};
use super::writer::Writer;
use super::{flushing, watch};

/// So long after a try the next one follows, while another process is closing the history.
const AGAIN: Duration = Duration::from_millis(50);

/// Whether the history is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Keeping {
    Kept,
    /// The disk works, but edits have been waiting for it for more than a second.
    Behind,
    /// Edits are only in memory, and this is why. It goes on by itself as soon as that is possible.
    NotKept(Fault),
}

/// How things stand at a moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub keeping: Keeping,
    /// The number of the last edit that was handed over, that a crash of the app does not lose any more, and
    /// that a power cut does not lose either. After a crash, the last one lags behind until all that was left
    /// is flushed.
    pub handed_over: u64,
    pub committed: u64,
    pub flushed: u64,
    /// How often there was trouble, also when it is over by now, and what it was the last time.
    pub troubles: u64,
    pub last_trouble: Option<Fault>,
    /// The first mistake of Écrit's own since the history was opened. The keeper goes on in a new file after one, as
    /// after any other trouble, and still somebody has to hear of it.
    pub mistake: Option<Fault>,
    /// Something is still to come over from an earlier file, also when that has failed and is tried again. Until it
    /// is over, nobody knows whether something was lost with that file.
    pub is_reading_older: bool,
}

/// The history of a project, kept by threads of its own.
///
/// When this and every session are dropped, the threads write what they have and end. Nobody waits for that.
#[derive(Clone)]
pub struct Keeper(Arc<Handle>);

struct Handle {
    shared: Arc<Shared>,
    app: String,
    sign: Sign,
}

/// A session that is kept. It is over when this is dropped.
pub struct Session {
    keeper: Keeper,
    /// Its place in the list.
    number: usize,
}

/// A project that goes on where its history ends.
pub struct Resumed {
    pub session: ecrit_core::Session,
    pub kept: Session,
    /// Not everything could be read, so the project is not what it was in the end. [`Findings::older`] and
    /// [`Findings::missing`] name the parts, as far as that is known.
    pub is_older: bool,
}

impl std::fmt::Debug for Keeper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Keeper").field(&self.standing()).finish()
    }
}

impl Keeper {
    /// Opens the history in a folder, or begins one. `app` is the version of Écrit. This reads from the
    /// disk, and after damage it can take seconds.
    ///
    /// `look_again` is called whenever [`Keeper::standing`], [`Keeper::found`] or [`Session::take_older`]
    /// have something new, from a thread of the keeper.
    ///
    /// [`Fault::InUse`] says that somebody else may write in the history, in this program or in another one. If it is only
    /// being closed there, this waits for that, but not longer than [`Pace::closing`]. Then it is [`Fault::StillClosing`].
    pub fn open(
        folder: &Folder,
        app: &str,
        pace: Pace,
        look_again: impl Fn() + Send + 'static,
    ) -> Result<Self, Fault> {
        let by = Instant::now() + pace.closing;
        let claim = Claim::of(folder.path(), pace.closing)?;
        let marked = match folder.read_mark() {
            Ok(Said::Flushed(_, reach)) => reach.edit,
            _ => 0,
        };
        let opened = open_after_others(folder, by)?;
        let is_new = opened.is_none();
        let (history, findings) = match opened {
            Some(opened) => opened,
            None => {
                let history = History::begin(folder, &Beginning::default())?;
                (history, Findings::default())
            }
        };
        let sign = Sign::put_up(folder, &claim);
        let (history, findings, (has_crashed, has_project)) = first_look(history, findings)?;
        let found = Found {
            is_new,
            has_crashed,
            findings,
        };
        let newest = history.database().reach();
        // The disk may have been full, or some of this came to light after it was written down.
        let is_written =
            matches!(history.database().found(), Ok(known) if known.is_all_of(&found.findings));
        let mut state = State::new(newest, found);
        state.has_project = has_project;
        if !is_written {
            state.add_note(What::Found);
        }
        if !is_new {
            // Of what is still in an earlier file nobody knows.
            let is_all_here = state.found.findings.unfinished.is_none();
            let marked = if is_all_here { marked } else { 0 };
            state.was_flushed = Some(marked.min(newest.edit));
        }
        let shared = Arc::new(Shared::new(state, pace));
        let writer = Writer::new(Arc::clone(&shared), history, claim)?;
        // If one of them cannot be had, this is dropped, and with it the others end.
        let keeper = Self(Arc::new(Handle {
            shared: Arc::clone(&shared),
            app: app.to_owned(),
            sign,
        }));
        let thread = |name: &str| thread::Builder::new().name(name.to_owned());
        thread("history writer").spawn(move || writer.run())?;
        let own = Arc::clone(&shared);
        thread("history flusher").spawn(move || flushing::run(&own))?;
        thread("history watcher").spawn(move || watch::run(&shared, &look_again))?;
        Ok(keeper)
    }

    fn shared(&self) -> &Shared {
        &self.0.shared
    }

    /// Keeps a session from now on whose project is new. Everything in it is kept, whatever there is by now. Never waits
    /// for the disk.
    ///
    /// A history has one project. If there is one already, this is refused, unless [`Keeper::resume`] has found that
    /// nothing of it can be read any more.
    pub fn begin(&self, session: &ecrit_core::Session) -> Result<Session, Fault> {
        let first = session.project().clone();
        let kept = self.keep(session, Some(Findings::default()), (0, first), None)?;
        kept.ok_or(Fault::Interrupted)
    }

    /// Goes on with the project where its history ends. `open` is the draft to go on with, and without it that is the
    /// one that was open last, as far as that is on the disk. `None` if there is no project, or no such draft in it.
    ///
    /// If something on the way is damaged, the history is repaired first. That can take seconds. What cannot be read
    /// even then never keeps the rest back: see [`Resumed::is_older`].
    pub fn resume(&self, open: Option<PartId>, limit: Duration) -> Result<Option<Resumed>, Fault> {
        let by = Instant::now() + limit;
        loop {
            let erasures = {
                let state = self.shared().lock();
                state.is_free()?;
                state.erasures
            };
            let Some(recalled) = self.recall(open, by)? else {
                return Ok(None);
            };
            let is_older = recalled.is_older();
            let found = is_older.then(|| Findings {
                older: recalled.older.iter().copied().collect(),
                missing: recalled.missing.iter().copied().collect(),
                ..Findings::default()
            });
            let known = (recalled.start, recalled.first);
            let session = ecrit_core::Session::resume(recalled.past);
            // If something was erased meanwhile, this session still knows it. So it is read once more, after
            // that.
            if let Some(kept) = self.keep(&session, found, known, Some(erasures))? {
                return Ok(Some(Resumed {
                    session,
                    kept,
                    is_older,
                }));
            }
        }
    }

    fn recall(&self, open: Option<PartId>, by: Instant) -> Result<Option<Recalled>, Fault> {
        // An earlier session may still have edits in memory.
        self.flush_until(by, |state, goal| Ok(state.flushed.reaches(goal)))?;
        let least = self.shared().pace.known;
        let question = move |history: &History| {
            let goes_on = || Instant::now() < by;
            let recalled = history.recall_while(open, least, &goes_on)?;
            if recalled.is_some() {
                return Ok((recalled, true));
            }
            // Nobody knows yet what there is.
            if history.database().takes_over()?.is_some() {
                return Err(Fault::Interrupted);
            }
            let has_project = open.is_some() && history.recall_while(None, 0, &goes_on)?.is_some();
            Ok((None, has_project))
        };
        let mut recalled = self.ask_again_until(by, question)?;
        let is_whole = match &recalled {
            Ok((Some(recalled), _)) => recalled.bad.is_none() && !recalled.is_damaged,
            Ok((None, _)) => true,
            Err(fault) => !matches!(fault, Fault::Damaged(_)),
        };
        if !is_whole {
            // It may be large, and the next one is as large again.
            drop(recalled);
            self.repair(by)?;
            recalled = self.ask_again_until(by, question)?;
        }
        let (recalled, has_project) = recalled?;
        let mut state = self.shared().lock();
        // Only a session that has begun since could have brought one.
        if state.sessions.iter().all(|own| !own.is_open()) {
            state.has_project = has_project;
        }
        Ok(recalled)
    }

    /// Has the writer begin a new file and take over what can be read. Waits until the file is there.
    fn repair(&self, by: Instant) -> Result<(), Fault> {
        let mut state = self.shared().lock();
        let epoch = state.epoch;
        state.add_fault(epoch, Fault::Damaged(SPOILED.to_owned()));
        self.wait_for_file(state, Some(epoch), by)
    }

    /// Waits until there is a file again, and another one than that of an epoch. As a flush, this makes the
    /// keeper try at once, and waits for one attempt.
    fn wait_for_file(
        &self,
        mut state: MutexGuard<'_, State>,
        old: Option<u64>,
        by: Instant,
    ) -> Result<(), Fault> {
        let shared = self.shared();
        // Attempts count from when the old file has been given up.
        let mut failures = None;
        loop {
            let is_given_up = Some(state.epoch) != old;
            if is_given_up && state.trouble.is_none() {
                return Ok(());
            }
            if state.is_closed() {
                return Err(CLOSED);
            }
            if let Some(fault) = state.trouble.clone().filter(|_| is_given_up)
                && state.failures > *failures.get_or_insert(state.failures)
            {
                return Err(fault);
            }
            state.is_urgent = true;
            shared.work.notify_one();
            let Some(left) = by.checked_duration_since(Instant::now()) else {
                return Err(state.why_not().unwrap_or(Fault::NoAnswer));
            };
            state = wait(&shared.done, state, Some(left));
        }
    }

    /// As [`Keeper::ask_until`]. If there is trouble just now, it is asked again when that is over.
    fn ask_again_until<T: Send + 'static>(
        &self,
        by: Instant,
        question: impl FnOnce(&History) -> T + Send + Copy + 'static,
    ) -> Result<T, Fault> {
        loop {
            let epoch = self.shared().lock().epoch;
            let asked = self.ask_until(by, question);
            let state = self.shared().lock();
            let is_trouble = state.trouble.is_some() || state.epoch != epoch;
            if asked.is_ok() || !is_trouble || Instant::now() >= by {
                return asked;
            }
            self.wait_for_file(state, None, by)?;
        }
    }

    /// `found` says that nothing before leads to the project with which the session begins, and what is wrong with it.
    /// That is written with the first point, which says from then on that this is the project.
    ///
    /// `None` if something was erased, or is being erased, since there were so many `erasures`.
    fn keep(
        &self,
        session: &ecrit_core::Session,
        found: Option<Findings>,
        (start, first): (u64, Project),
        erasures: Option<u64>,
    ) -> Result<Option<Session>, Fault> {
        let shared = self.shared();
        shared.check_process()?;
        let mut scripts = shared.scripts();
        let mut state = shared.lock();
        if state.life != Life::Going {
            return Err(CLOSED);
        }
        state.is_free()?;
        if erasures.is_none() && state.has_project {
            return Err(Fault::Misuse("There is a project in this history already."));
        }
        let is_erasing = state.is_erasing || state.erase.is_some();
        if erasures.is_some_and(|erasures| is_erasing || state.erasures != erasures) {
            return Ok(None);
        }
        let number = state.sessions.len();
        state.sessions.push(Own {
            sitting: Sitting {
                session: session.id(),
                app: self.0.app.clone(),
                opened_ms: now_ms(),
                closed_ms: None,
            },
            versions: session.project().versions(),
            next: session.records().last().map_or(0, |last| last.seq + 1),
            pieces: vec![],
            starts: found.is_some(),
            written: 0,
            copied: 0,
            work: 0,
            copied_work: 0,
            older: Older::Unasked,
            start,
            first,
        });
        if let Some(found) = found.filter(|found| *found != Findings::default()) {
            state.found.findings.add(found);
            state.news += 1;
            shared.watch.notify_one();
        }
        state.has_project = true;
        let from = state.handed.edit;
        state.add_note(What::Opened(number));
        scripts.0.push(Line {
            session: number,
            from,
            project: session.project().clone(),
            open: session.draft(),
        });
        shared.wake_writer(state);
        Ok(Some(Session {
            keeper: self.clone(),
            number,
        }))
    }

    pub fn standing(&self) -> Standing {
        if let Err(fault) = self.shared().check_process() {
            return Standing {
                keeping: Keeping::NotKept(fault.clone()),
                handed_over: 0,
                committed: 0,
                flushed: 0,
                troubles: 1,
                last_trouble: Some(fault.clone()),
                mistake: Some(fault),
                is_reading_older: true, // Nobody can know it here.
            };
        }
        let state = self.shared().lock();
        let keeping = match state.why_not() {
            Some(fault) => Keeping::NotKept(fault),
            None if state.is_closed() => Keeping::NotKept(CLOSED),
            None if state.is_behind => Keeping::Behind,
            None => Keeping::Kept,
        };
        Standing {
            keeping,
            handed_over: state.handed.edit,
            committed: state.committed.edit,
            flushed: state.was_flushed.unwrap_or(state.flushed.edit),
            troubles: state.troubles,
            last_trouble: state.last_trouble.clone(),
            mistake: state.mistake.clone(),
            is_reading_older: state.takes_over || state.unsaved.is_some(),
        }
    }

    pub fn found(&self) -> Found {
        self.shared().lock().found.clone()
    }

    /// Says that the app has shown this to the writer, so it is not told again at the next opening. What came
    /// to light since is. Never waits for the disk, and like an edit it is safe when a later
    /// [`Keeper::flush`] says so.
    ///
    /// The program calls this when the message is on the screen.
    pub fn acknowledge(&self, shown: &Findings) -> Result<(), Fault> {
        self.shared().check_process()?;
        let mut state = self.shared().lock();
        if state.is_closed() {
            return Err(CLOSED);
        }
        let found = std::mem::take(&mut state.found.findings);
        state.found.findings = found.without(shown);
        state.is_known_to_be_lost();
        state.add_note(What::Found);
        self.shared().wake_writer(state);
        Ok(())
    }

    /// Remembers something that happened to a script file, and gives the number of that. It is safe when a
    /// later [`Keeper::flush`] says so. Never waits for the disk. The frame has to come along.
    pub fn add_file(&self, file: KnownFile) -> Result<u64, Fault> {
        if file.part.is_none() || file.frame.is_none() {
            return Err(Fault::Misuse("A file comes with its draft and its frame."));
        }
        self.shared().check_process()?;
        let mut state = self.shared().lock();
        let number = state.next_file;
        if number > HIGHEST {
            let what = "There is no number left for another script file.";
            return Err(Fault::Damaged(what.to_owned()));
        }
        state.next_file += 1;
        state.add_note(What::File(number, Arc::new(file)));
        self.shared().wake_writer(state);
        Ok(number)
    }

    /// Says that a save is finished that was added under this number as [`FileState::Started`].
    pub fn finish_file(&self, number: u64, file: KnownFile) -> Result<(), Fault> {
        self.shared().check_process()?;
        let mut state = self.shared().lock();
        if number >= state.next_file || file.frame.is_none() {
            return Err(Fault::Misuse("There is no such file."));
        }
        let state_now = FileState::Finished;
        let file = KnownFile {
            state: state_now,
            ..file
        };
        state.add_note(What::File(number, Arc::new(file)));
        self.shared().wake_writer(state);
        Ok(())
    }

    /// Puts everything on the disk that was handed over before, and returns the number of the last edit. When
    /// this is `Ok`, a power cut loses none of it, and nothing of what was there when the history was opened.
    ///
    /// Otherwise the fault says why not, and all of it is still in memory. While there is trouble, this
    /// makes the keeper try again at once, but only waits for one attempt.
    ///
    /// While the last record of an edit of several parts is still missing, this is refused: nothing of the edit is
    /// kept until then. An edit that was refused is in no memory of the keeper. After one, this is never `Ok` again: not once
    /// the history is closed, and not when a session has left out an edit. When edits were in a file that somebody has
    /// deleted, and that cannot even be read any more, this says to everyone why it could not, until the app has shown which
    /// ones are gone: see [`Keeper::found`] and [`Keeper::acknowledge`]. All others are on the disk then.
    pub fn flush(&self, limit: Duration) -> Result<u64, Fault> {
        self.shared().check_process()?;
        let state = self.shared().lock();
        if let Some(refused) = state.refuses() {
            return Err(refused);
        }
        if state.has_half_an_edit() {
            return Err(HALF);
        }
        drop(state);
        self.flush_until(Instant::now() + limit, State::is_safe)
    }

    /// Has everything flushed that was handed over, until that is so.
    fn flush_until(
        &self,
        by: Instant,
        is_so: impl Fn(&State, At) -> Result<bool, Fault>,
    ) -> Result<u64, Fault> {
        let shared = self.shared();
        shared.check_process()?;
        let mut state = shared.lock();
        let (goal, failures) = (state.handed, state.failures);
        state.wanted.edit = state.wanted.edit.max(goal.edit);
        state.wanted.notes = state.wanted.notes.max(goal.notes);
        state.is_urgent = state.is_tried_again().is_some();
        shared.wake_all();
        while !is_so(&state, goal)? {
            if state.life == Life::Over {
                return Err(CLOSED);
            }
            if let Some(fault) = state.is_tried_again().filter(|_| state.failures > failures) {
                return Err(fault);
            }
            let Some(left) = by.checked_duration_since(Instant::now()) else {
                return Err(state.why_not().unwrap_or(Fault::NoAnswer));
            };
            state = wait(&shared.done, state, Some(left));
        }
        Ok(goal.edit)
    }

    /// Reads something from the history, on the thread that has it, after everything that was handed over
    /// before. Others wait meanwhile, but never the writer. It is not for changing anything.
    ///
    /// While there is trouble there is nothing to read from, and the fault says so.
    pub fn ask<T: Send + 'static>(
        &self,
        limit: Duration,
        question: impl FnOnce(&History) -> T + Send + 'static,
    ) -> Result<T, Fault> {
        self.ask_until(Instant::now() + limit, question)
    }

    fn ask_until<T: Send + 'static>(
        &self,
        by: Instant,
        question: impl FnOnce(&History) -> T + Send + 'static,
    ) -> Result<T, Fault> {
        let shared = self.shared();
        shared.check_process()?;
        let (answer, answered) = mpsc::sync_channel(1);
        let mut state = shared.lock();
        if state.is_closed() {
            return Err(CLOSED);
        }
        state.requests.push_back(Box::new(move |history| {
            // Nobody may be waiting any more.
            let _ = answer.send(question(history));
        }));
        shared.hurry.store(true, Ordering::Relaxed);
        shared.wake_writer(state);
        self.wait_for(&answered, by)
    }

    fn wait_for<T>(&self, answered: &mpsc::Receiver<T>, by: Instant) -> Result<T, Fault> {
        let left = by.saturating_duration_since(Instant::now());
        match answered.recv_timeout(left) {
            Ok(answer) => Ok(answer),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                Err(self.shared().lock().why_not().unwrap_or(Fault::NoAnswer))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let state = self.shared().lock();
                let stopped = || Fault::Panicked("A question was not answered.".to_owned());
                let why_not = state.why_not().or(state.is_closed().then_some(CLOSED));
                Err(why_not.unwrap_or_else(stopped))
            }
        }
    }

    /// Erases every edit up to one with this number for good, as [`History::start_erasing`] says. The edits
    /// that are made meanwhile are kept. This can take a second after years of writing.
    ///
    /// If a session is open, it has to [`forget_before_point`](ecrit_core::Session::forget_before_point) with the
    /// versions that come back, and must not undo anything before that, or it would write the words once more. The
    /// drafts in `forget` can only be left out while no session is open. After a fault nothing is erased, or it is
    /// not known whether it is, and it can be tried again.
    pub fn erase(&self, until: u64, forget: &[PartId], limit: Duration) -> Result<Erased, Fault> {
        let by = Instant::now() + limit;
        // None of those edits may be in memory any more. If there is trouble, they would come back.
        self.flush_until(by, |state, goal| Ok(state.flushed.reaches(goal)))?;
        let (answer, answered) = mpsc::sync_channel(1);
        let shared = self.shared();
        let mut state = shared.lock();
        if state.life != Life::Going || state.erase.is_some() || state.is_erasing {
            return Err(Fault::Misuse("Nothing can be erased now."));
        }
        if !forget.is_empty() && state.sessions.iter().any(Own::is_open) {
            // The session would still have it, and what is written in it next would follow from nothing.
            let open = "A draft can only be left out while the project is closed.";
            return Err(Fault::Misuse(open));
        }
        state.erase = Some(Erase {
            by,
            until,
            forget: forget.to_vec(),
            answer,
        });
        shared.hurry.store(true, Ordering::Relaxed);
        shared.wake_writer(state);
        self.wait_for(&answered, by)?
    }

    /// Closes the history. Every edit is put on the disk first, and it is looked whether the files are still
    /// there. If someone has deleted them, they are written again. If any of that does not work in time, the
    /// fault says why, nothing is closed, and the keeper goes on. That is so too when edits are gone that
    /// nobody has told the writer about, as [`Keeper::flush`] says.
    ///
    /// Then the sessions are ended, edits are packed, the second copy is made and everything is brought into one file, as
    /// far as there is time. What is left of that comes back. None of it is needed: the next opening makes up for it. When
    /// the time is over, nothing of that is begun any more, so that the history can soon be opened again.
    ///
    /// If the files are deleted only then and cannot be written again, there is a fault too. Nothing can be
    /// handed over any more in that case, but the keeper goes on trying, and this can be called again.
    pub fn close(&self, limit: Duration) -> Result<Vec<Chore>, Fault> {
        let by = Instant::now() + limit;
        let shared = self.shared();
        shared.check_process()?;
        let is_ready = |state: &State, goal| Ok(state.is_safe(goal)? && state.is_seen());
        let mut state = shared.lock();
        if state.has_half_an_edit() {
            return Err(HALF);
        }
        state.sought = Some(Instant::now());
        // Someone may go on writing meanwhile.
        while state.life == Life::Going && !is_ready(&state, state.handed)? {
            let is_safe = state.is_safe(state.handed)?;
            drop(state);
            // A look takes no time, so there is always enough for that.
            let by = if is_safe {
                by.max(Instant::now() + shared.pace.last_look)
            } else {
                by
            };
            let flushed = self.flush_until(by, is_ready);
            state = shared.lock();
            // That nothing new can be kept is no fault any more when all of it is safe. It only has to be
            // looked whether it is there.
            let is_safe = state.is_safe(state.handed)?;
            if !(is_safe && (state.is_seen() || Instant::now() < by)) {
                flushed?;
            }
        }
        if state.life == Life::Going {
            (0..state.sessions.len()).for_each(|n| state.end_session(n));
            state.undone = Chore::ALL.to_vec();
            state.life = Life::Closing(by);
            shared.hurry.store(true, Ordering::Relaxed);
            shared.work.notify_one();
            drop(state);
            self.0.sign.take_down();
            state = shared.lock();
        } else if state.is_gone && state.life != Life::Over {
            state.life = Life::Closing(by);
            state.is_urgent = true;
            shared.work.notify_one();
        }
        let failures = state.failures;
        while state.life != Life::Over {
            let left = by.checked_duration_since(Instant::now());
            // After [`Keeper::leave`] nobody has seen to it that every edit is safe.
            let is_unsure = state.is_gone || state.life == Life::Dropped;
            if is_unsure && (left.is_none() || state.failures > failures) {
                let unknown = if state.is_gone {
                    Fault::Gone
                } else {
                    Fault::NoAnswer
                };
                return Err(state.why_not().unwrap_or(unknown));
            }
            let Some(left) = left else {
                // What takes long ends now, and the rest is done without anybody waiting for it.
                shared.hurry.store(true, Ordering::Relaxed);
                break;
            };
            state = wait(&shared.done, state, Some(left));
        }
        Ok(state.undone.clone())
    }

    /// The app goes away without closing the history, because the disk does not take everything. The threads go on trying
    /// as long as the process is there, as when nobody has the keeper any more, and whoever opens the history next waits for
    /// that. Nothing is to be handed over after this. [`Keeper::close`] can still be called, and says whether everything
    /// has become safe.
    pub fn leave(&self) {
        self.0.leave();
    }
}

/// Opens the files. If another process is only closing them, it is tried again until then.
fn open_after_others(folder: &Folder, by: Instant) -> Result<Option<(History, Findings)>, Fault> {
    loop {
        let opened = History::open(folder);
        let is_closing = || Sign::is_up(folder) == Some(false);
        if !matches!(opened, Err(Fault::InUse)) || !is_closing() {
            return opened;
        }
        if Instant::now() >= by {
            return Err(Fault::StillClosing);
        }
        // SQLite has tried for a moment by itself.
        thread::sleep(AGAIN);
    }
}

/// Whether the last session has crashed, and whether there may be a project.
type FirstLook = (bool, bool);

/// What the threads have to know before they begin. More rows are looked at for it than on opening, so there
/// may be damage that was not seen then. It is repaired like any other, and no reason to refuse the history.
fn first_look(
    history: History,
    findings: Findings,
) -> Result<(History, Findings, FirstLook), Fault> {
    let look = |history: &History| {
        let database = history.database();
        // The writer asks for its ID.
        database.project()?;
        let has_project = database.has_anything()? || database.takes_over()?.is_some();
        Ok((database.ended_in_crash()?, has_project))
    };
    match look(&history) {
        Err(Fault::Damaged(_)) => {
            let (history, later) = history.repair()?;
            let looked = look(&history)?;
            Ok((history, findings.and(later), looked))
        }
        looked => Ok((history, findings, looked?)),
    }
}

impl Handle {
    fn leave(&self) {
        // Where there are no threads, nobody can be told, and the lock may be held for good.
        if self.shared.check_process().is_err() {
            return;
        }
        let mut state = self.shared.lock();
        if state.life == Life::Going {
            state.life = Life::Dropped;
            state.is_urgent = true;
            self.shared.hurry.store(true, Ordering::Relaxed);
        }
        drop(state);
        self.sign.take_down();
        self.shared.wake_all();
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.leave();
    }
}

impl Session {
    /// Keeps one more edit of this session, and gives its number. It takes some microseconds, whatever the
    /// disk does.
    ///
    /// Every edit has to be handed over, in order. One that does not follow from the one before is refused. An edit
    /// of several parts is several records, and is kept when the last of them is there. Until then the number is the
    /// one that it will have.
    pub fn hand_over(&self, record: &Arc<Record>) -> Result<u64, Fault> {
        self.keeper.shared().hand_over(self.number, record)
    }

    pub fn keeper(&self) -> &Keeper {
        &self.keeper
    }

    /// Has older steps read, for a session that [`wants_older`](ecrit_core::Session::wants_older). Never
    /// waits. Asking again does no harm.
    pub fn want_older(&self) {
        let shared = self.keeper.shared();
        if shared.check_process().is_err() {
            return;
        }
        let mut state = shared.lock();
        let older = &mut state.sessions[self.number].older;
        if matches!(older, Older::Unasked) {
            *older = Older::Asked { is_repaired: false };
            shared.wake_writer(state);
        }
    }

    /// The older steps, if they have arrived, for [`add_older`](ecrit_core::Session::add_older). After a
    /// fault there are no more, and undo ends with the steps that are known.
    pub fn take_older(&self) -> Option<Result<Past, Fault>> {
        let shared = self.keeper.shared();
        shared.check_process().ok()?;
        let mut state = shared.lock();
        let older = &mut state.sessions[self.number].older;
        match std::mem::take(older) {
            Older::Arrived(past) => Some(*past),
            other => {
                *older = other;
                None
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let shared = self.keeper.shared();
        if shared.check_process().is_err() {
            return;
        }
        let mut state = shared.lock();
        if state.life == Life::Going {
            state.end_session(self.number);
            shared.wake_writer(state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ecrit_core::Origin;

    const LONG: Duration = Duration::from_secs(60);

    /// Somebody erases something just after a project was read back and before its session is known. The
    /// session would still have the words.
    #[test]
    fn a_project_that_was_read_before_erasing_is_read_again() {
        let path = std::env::temp_dir().join(format!("ecrit-resume-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        let keeper = Keeper::open(&Folder::new(&path), "", Pace::default(), || {}).unwrap();
        let mut session = ecrit_core::Session::new(vec![]);
        let kept = keeper.begin(&session).unwrap();
        let draft = session.draft();
        for _ in 0..3 {
            let para = session.document().paragraphs()[0].id;
            let start = ecrit_core::Place { para, at: 0 };
            let put = session.replace_range(start, start, "word", Origin::Paste, 0);
            put.unwrap();
            session.end_step();
            let records = session.records();
            kept.hand_over(&records[records.len() - 1]).unwrap();
        }
        // No draft of an open project can be left out. What is written in it next would follow from nothing.
        let refused = keeper.erase(3, &[draft], LONG).err();
        assert!(matches!(refused, Some(Fault::Misuse(_))), "{refused:?}");
        drop(kept);

        let erasures = keeper.shared().lock().erasures;
        let read = keeper.recall(None, Instant::now() + LONG).unwrap();
        let read = read.unwrap();
        let start = (read.start, read.first);
        let old = ecrit_core::Session::resume(read.past);
        keeper.erase(3, &[], LONG).unwrap();
        let kept = keeper.keep(&old, None, start.clone(), Some(erasures));
        let kept = kept.unwrap();
        assert!(kept.is_none(), "it still knows what was erased");
        // While it is going on, nobody knows yet.
        let mut state = keeper.shared().lock();
        let erasures = state.erasures;
        state.is_erasing = true;
        drop(state);
        let kept = keeper.keep(&old, None, start, Some(erasures));
        assert!(kept.unwrap().is_none());
        keeper.shared().lock().is_erasing = false;

        let resumed = keeper.resume(Some(draft), LONG).unwrap().unwrap();
        assert_eq!(resumed.session.project(), session.project());
        assert!(resumed.session.steps().is_empty());
        keeper.close(LONG).unwrap();
        std::fs::remove_dir_all(&path).unwrap();
    }
}
