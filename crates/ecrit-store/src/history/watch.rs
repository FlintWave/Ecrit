// SPDX-License-Identifier: GPL-3.0-or-later
//! The thread that watches the other two. It never touches the disk, so it is there when they are not: it
//! sees when the disk does not answer, tells the app that something has changed, and goes through what was
//! read for undo.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use super::Fault;
use super::findings::SPOILED;
use super::format::Unreadable;
use super::open::is_same_project;
use super::stretch::{Reading, Room};
use super::waiting::{At, Fetched, Life, Older, Shared, State, wait};
use super::writer::said;

/// While something is going on, it looks so many times in the time that the disk has.
const LOOKS: u32 = 4;
/// When there are too many edits in memory, this part of them makes room at once.
const ROOM: usize = 20;

/// How long the other threads have been at the same thing, by the looks of this one. A clock would go on
/// while the computer sleeps, and then every disk seems to hang when it wakes up.
#[derive(Default)]
struct Ages {
    writing: (Option<u64>, Duration),
    flushing: (Option<u64>, Duration),
    /// What was handed over at some look, and how long it has not been written since.
    waiting: (At, Duration),
}

/// Lets something be older, or begins anew if it is something else.
fn grow(age: &mut (Option<u64>, Duration), now: Option<u64>, by: Duration) -> Duration {
    let is_same = age.0 == now && now.is_some();
    *age = (now, if is_same { age.1 + by } else { Duration::ZERO });
    age.1
}

/// What the app was told last.
#[derive(Clone, Default, PartialEq)]
struct Told {
    trouble: Option<Fault>,
    is_behind: bool,
    troubles: u64,
    news: u64,
}

/// `look_again` is only ever called from here, without any lock. It may take its time: nothing but this
/// thread waits for it.
pub(super) fn run(shared: &Shared, look_again: &(dyn Fn() + Send)) {
    let (mut told, mut going) = (Told::default(), None);
    let mut work = || work(shared, look_again, &mut told, &mut going);
    // Whatever goes wrong in here or in the app, the disk still has to be watched.
    while catch_unwind(AssertUnwindSafe(&mut work)).is_err() {}
}

fn work(
    shared: &Shared,
    look_again: &(dyn Fn() + Send),
    told: &mut Told,
    going: &mut Option<Going>,
) {
    let mut ages = Ages::default();
    let mut last = Instant::now();
    let tick = shared.pace.slow / LOOKS;
    loop {
        let mut state = shared.lock();
        let passed = counted(last.elapsed(), tick);
        last = Instant::now();
        judge(&mut state, &mut ages, passed, shared.pace.slow);
        let now = Told {
            trouble: state.why_not(),
            is_behind: state.is_behind,
            troubles: state.troubles,
            news: state.news,
        };
        match state.life {
            Life::Over => return,
            // Nobody is there any more who could look.
            Life::Dropped => *told = now.clone(),
            _ => {}
        }
        if now != *told {
            drop(state);
            *told = now;
            look_again();
            continue;
        }
        if state.edits.len() > shared.pace.most {
            let last = state.before + (state.edits.len() / ROOM).max(1) as u64;
            drop(state);
            shared.let_go(last);
            continue;
        }
        if let Some(mut now) = going.take() {
            // It is of no use for another file.
            let is_current = now.epoch == state.epoch;
            drop(state);
            let until = last + tick;
            if is_current && now.go_on(&|| Instant::now() < until) {
                *going = Some(now);
            } else if is_current {
                hand_on(shared, now);
            }
            continue;
        }
        if let Some(fetched) = state.stretches.pop_front() {
            drop(state);
            *going = Some(Going::begin(fetched));
            continue;
        }
        let is_busy = state.writing.is_some() || state.flushing.is_some();
        let is_calm = !is_busy && state.is_all_written();
        state.watcher_sleeps = is_calm;
        drop(wait(&shared.watch, state, (!is_calm).then_some(tick)));
    }
}

/// How much of the time since the last look counts. While the computer slept, or while nothing was going on
/// and nobody looked, the disk was not asked for anything.
fn counted(elapsed: Duration, tick: Duration) -> Duration {
    elapsed.min(tick * 2)
}

/// Finds out whether the disk still answers.
fn judge(state: &mut State, ages: &mut Ages, passed: Duration, slow: Duration) {
    let writing = grow(&mut ages.writing, state.writing, passed);
    let flushing = grow(&mut ages.flushing, state.flushing, passed);
    if state.committed.reaches(ages.waiting.0) {
        ages.waiting = (state.handed, Duration::ZERO);
    } else {
        ages.waiting.1 += passed;
    }
    state.is_behind = ages.waiting.1 >= slow;
    // Long work that nobody waits for is no trouble.
    let does_not_answer = flushing >= slow || (writing >= slow && state.is_behind);
    if does_not_answer && !state.does_not_answer && state.trouble.is_none() {
        state.troubles += 1;
        state.last_trouble = Some(Fault::NoAnswer);
    }
    state.does_not_answer = does_not_answer;
}

/// A stretch that was fetched and is gone through, a portion at every look.
struct Going {
    session: usize,
    epoch: u64,
    start: u64,
    is_damaged: bool,
    room: Room,
    reading: Result<Reading, Fault>,
}

impl Going {
    fn begin(fetched: Fetched) -> Self {
        let Fetched {
            session,
            stretch,
            epoch,
        } = fetched;
        let mut room = Room::default();
        Self {
            session,
            epoch,
            start: stretch.start(),
            is_damaged: stretch.is_damaged(),
            reading: caught(|| stretch.begin(&mut room)),
            room,
        }
    }

    /// Goes through some of it, and says whether there is more.
    fn go_on(&mut self, goes_on: &dyn Fn() -> bool) -> bool {
        let Ok(reading) = &mut self.reading else {
            return false;
        };
        match caught(|| reading.go_on(&mut self.room, goes_on)) {
            Ok(is_more) => is_more,
            Err(fault) => {
                self.reading = Err(fault);
                false
            }
        }
    }
}

/// Somebody waits for what comes of it, also when it fails.
fn caught<T>(work: impl FnOnce() -> Result<T, Unreadable>) -> Result<T, Fault> {
    match catch_unwind(AssertUnwindSafe(work)) {
        Ok(done) => Ok(done?),
        Err(panic) => Err(Fault::Panicked(said(&*panic))),
    }
}

/// Hands on the older steps, if they lead to what the session knows.
fn hand_on(shared: &Shared, going: Going) {
    let Going {
        session,
        epoch,
        start,
        is_damaged,
        ..
    } = going;
    let read = going.reading.map(|reading| {
        let first = reading.first().clone();
        let (past, bad) = reading.end();
        (past, first, bad)
    });
    let known = shared.lock().sessions[session].first.clone();
    let read = read.and_then(|(past, first, bad)| {
        // If nothing changed any more behind an edit that is missing, nothing is.
        if is_same_project(past.project(), &known) {
            return Ok((past, first));
        }
        Err(Fault::Damaged(match bad {
            Some(bad) => format!("Edit {} is not good.", bad.id),
            None => "Edits are missing before the ones that are known.".to_owned(),
        }))
    });
    match read {
        Ok((past, first)) => {
            let mut state = shared.lock();
            // What was wished for is read again from the file that is used now. This one may hold words that
            // have been erased since, so nothing of it is handed on, under the same lock.
            if state.epoch != epoch {
                return;
            }
            let own = &mut state.sessions[session];
            (own.start, own.first) = (start, first);
            own.older = Older::Arrived(Box::new(Ok(past)));
            state.news += 1;
        }
        Err(fault) => return shared.cannot_read(session, epoch, fault),
    }
    if is_damaged {
        shared
            .lock()
            .add_fault(epoch, Fault::Damaged(SPOILED.to_owned()));
        shared.work.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use ecrit_core::Project;

    use super::*;
    use crate::history::folder::Reach;
    use crate::history::point::Point;
    use crate::history::rows::Sitting;
    use crate::history::stretch::Stretch;
    use crate::history::waiting::{Found, Own, Pace};

    const SLOW: Duration = Duration::from_secs(1);
    const TICK: Duration = Duration::from_millis(250);

    /// Something was asked of the disk, an edit is waiting, and this much time passes from look to look.
    fn looks(passed: &[Duration]) -> bool {
        let mut state = State::new(Reach::default(), Found::default());
        state.handed.edit = 1;
        state.writing = Some(1);
        let mut ages = Ages::default();
        for passed in passed {
            judge(&mut state, &mut ages, counted(*passed, TICK), SLOW);
        }
        state.does_not_answer
    }

    /// The point where a project begins, as it is fetched for undo.
    fn fetched(project: &Project, epoch: u64) -> Fetched {
        let open = project.documents().next().unwrap().part();
        let point = Point::of(project, open, 0, 0, None).unwrap();
        let overview = point.row.overview().unwrap();
        Fetched {
            session: 0,
            stretch: Stretch::new(point.row, overview, point.copies, vec![]),
            epoch,
        }
    }

    /// A session whose older steps are being read.
    fn own(session: &ecrit_core::Session) -> Own {
        Own {
            sitting: Sitting {
                session: session.id(),
                app: String::new(),
                opened_ms: 0,
                closed_ms: None,
            },
            versions: session.project().versions(),
            next: 0,
            pieces: vec![],
            starts: false,
            written: 0,
            copied: 0,
            work: 0,
            copied_work: 0,
            older: Older::Reading { is_repaired: false },
            start: 5,
            first: session.project().clone(),
        }
    }

    fn read(shared: &Shared, fetched: Fetched) {
        let mut going = Going::begin(fetched);
        while going.go_on(&|| true) {}
        hand_on(shared, going);
    }

    /// What was fetched before something was erased is gone through afterwards. It may hold the words.
    #[test]
    fn nothing_is_handed_on_that_is_of_another_file() {
        for (epoch, is_handed_on) in [(3, true), (2, false)] {
            let shared = Shared::new(
                State::new(Reach::default(), Found::default()),
                Pace::default(),
            );
            let session = ecrit_core::Session::new(vec![]);
            {
                let mut state = shared.lock();
                state.epoch = 3;
                state.sessions.push(own(&session));
            }
            read(&shared, fetched(session.project(), epoch));
            let mut state = shared.lock();
            let older = std::mem::take(&mut state.sessions[0].older);
            assert_eq!(matches!(older, Older::Arrived(_)), is_handed_on);
            assert_eq!(state.sessions[0].start, if is_handed_on { 0 } else { 5 });
            // What cannot be read there is no trouble here either.
            state.sessions[0].older = Older::Reading { is_repaired: false };
            drop(state);
            shared.cannot_read(0, epoch, Fault::Damaged(String::new()));
            assert_eq!(shared.lock().fault.is_some(), is_handed_on);
        }
    }

    /// Undo in another project would put words into it that were never there.
    #[test]
    fn what_does_not_lead_to_the_session_is_not_handed_on() {
        let shared = Shared::new(
            State::new(Reach::default(), Found::default()),
            Pace::default(),
        );
        let session = ecrit_core::Session::new(vec![]);
        shared.lock().sessions.push(own(&session));
        let other = ecrit_core::Session::new(vec![]);
        let epoch = shared.lock().epoch;
        read(&shared, fetched(other.project(), epoch));
        let state = shared.lock();
        assert!(!matches!(state.sessions[0].older, Older::Arrived(_)));
        assert_eq!(state.sessions[0].start, 5);
        assert!(matches!(state.fault, Some((_, Fault::Damaged(_)))));
    }

    /// A failed flush means that edits may be missing on the disk. Damage in what was read before must not
    /// hide that, and least of all damage in another file.
    #[test]
    fn what_was_found_first_is_not_hidden_by_a_damaged_stretch() {
        let failed = |epoch| Some((epoch, Fault::Disk(String::new())));
        let damaged = Some((3, Fault::Damaged(SPOILED.to_owned())));
        for (of, before, after) in [
            (2, failed(3), failed(3)),
            (3, failed(3), failed(3)),
            (3, failed(2), damaged.clone()),
            (3, None, damaged),
            (2, None, None),
        ] {
            let shared = Shared::new(
                State::new(Reach::default(), Found::default()),
                Pace::default(),
            );
            {
                let mut state = shared.lock();
                (state.epoch, state.fault) = (3, before);
            }
            let session = ecrit_core::Session::new(vec![]);
            shared.lock().sessions.push(own(&session));
            let mut old = fetched(session.project(), of);
            // One copy on the way was damaged.
            old.stretch = old.stretch.leading_to(0, true);
            read(&shared, old);
            assert_eq!(shared.lock().fault, after);
        }
    }

    /// The disk answers every time, and still an edit has been waiting for more than a second.
    #[test]
    fn a_disk_that_does_not_keep_up_is_told_from_one_that_hangs() {
        let mut state = State::new(Reach::default(), Found::default());
        let mut ages = Ages::default();
        for n in 1..=8 {
            state.handed.edit = 1_000 + n;
            state.writing = Some(n);
            state.committed.edit = n;
            judge(&mut state, &mut ages, TICK, SLOW);
            assert_eq!((state.is_behind, state.does_not_answer), (n >= 5, false));
        }
        state.committed.edit = state.handed.edit;
        judge(&mut state, &mut ages, TICK, SLOW);
        assert!(!state.is_behind);
    }

    /// The computer sleeps for an hour in the middle of a write that then takes no time.
    #[test]
    fn a_disk_is_not_called_slow_after_a_sleep() {
        assert!(!looks(&[TICK, Duration::from_secs(3_600)]));
        assert!(!looks(&[TICK, TICK, Duration::from_secs(3_600)]));
        assert!(looks(&[TICK; 6]));
    }
}
