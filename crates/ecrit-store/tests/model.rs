// SPDX-License-Identifier: GPL-3.0-or-later
//! A project that is closed and opened again after every few edits, through the keeper and the database,
//! with a point every 5 edits and packs of 3, beside a session of the core that is never closed. After
//! each round everything is the same: all parts, every undo and redo in every draft down to the first edit,
//! labels, selections, and the steps that were set aside. One project in two has several drafts, a plan and
//! fields of its own, and edits that change several parts at once.
//!
//! `ECRIT_TIMES=100` is a million rounds. `ECRIT_PART=3` takes other random numbers, so that several
//! can run beside each other.
mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::core::{Mirror, Random, Writer, small_script};
use common::{Scratch, Undoing, before_all, does_something, drafts_of, film, times, without_own};
use ecrit_core::{
    Command, Origin, PartId, Project, Record, Refusal, Selection, Session, Spot, Step,
};
use ecrit_store::history::folder::Folder;
use ecrit_store::history::keeper::{self, Keeper, Pace, Resumed};

const LONG: Duration = Duration::from_secs(60);
/// So many rounds, then a new history is begun, or the walks to the first edit would take for ever.
const LIFE: u64 = 10;
const ROUNDS: u64 = 10_000;

fn pace() -> Pace {
    Pace {
        flush: Duration::from_millis(1),
        slow: LONG,
        retry: Duration::from_millis(5),
        look: LONG,
        quiet: Duration::from_millis(1),
        copy_every: 5,
        pack: 3,
        known: 4,
        ..Pace::default()
    }
}

/// Everything that can be seen of a step, apart from the IDs, which the two sessions do not share.
type Seen = (Vec<Command>, Vec<Command>, Spot, Spot, &'static str, bool);

fn seen(step: &Step) -> Seen {
    (
        step.commands().cloned().collect(),
        step.way_back().cloned().collect(),
        step.before(),
        step.after(),
        step.label(),
        step.is_set_aside(),
    )
}

impl Tally {
    fn add(&mut self, other: Self) {
        self.rounds += other.rounds;
        self.edits += other.edits;
        self.undone += other.undone;
        self.deepest = self.deepest.max(other.deepest);
        self.older_reads += other.older_reads;
        self.set_aside += other.set_aside;
        self.reopened += other.reopened;
        self.packed += other.packed;
        self.several += other.several;
    }
}

/// One project: the writer's session, which is closed again and again, and the one that stays open.
struct Work {
    /// As it began.
    first: Project,
    added: Vec<Command>,
    writer: Writer,
    open: Session,
    /// The last edit, to tell whether the next one goes on with its step.
    last: Option<Arc<Record>>,
    /// The draft that was open last, as far as the disk can know it.
    draft: PartId,
}

#[derive(Default)]
struct Tally {
    rounds: u64,
    edits: u64,
    undone: u64,
    deepest: u64,
    older_reads: u64,
    set_aside: u64,
    reopened: u64,
    packed: u64,
    /// Edits of several parts.
    several: u64,
}

impl Work {
    fn new(seed: u64) -> Self {
        // Each of the tests below takes every eighth number.
        let writer = match (seed / SHARES).is_multiple_of(2) {
            true => Writer::new(small_script()),
            false => {
                let film = film(seed, 3);
                let open = drafts_of(&film)[0];
                Writer::of(Session::of_project(film, open).unwrap())
            }
        };
        let (first, draft) = (writer.session.project().clone(), writer.session.draft());
        Self {
            open: Session::of_project(first.clone(), draft).unwrap(),
            first,
            added: vec![],
            writer,
            last: None,
            draft,
        }
    }

    /// Hands an edit over, all records of it.
    fn hand_over(&mut self, kept: &keeper::Session, edit: &[Arc<Record>], tally: &mut Tally) {
        for record in edit {
            kept.hand_over(record).unwrap();
            let is_part = |command: &&Command| matches!(command, Command::AddPart { .. });
            self.added
                .extend(record.commands.iter().filter(is_part).cloned());
        }
        tally.edits += 1;
        tally.several += u64::from(edit.len() > 1);
        self.last = edit.last().cloned();
        self.draft = edit[0].open;
    }

    /// Hands over what the writer's session has made since `from`, and does the same in the open one.
    fn follow(&mut self, kept: &keeper::Session, from: usize, tally: &mut Tally) {
        let mut records = &self.writer.session.records().to_vec()[from..];
        while let [record, ..] = records {
            let (edit, others) = records.split_at(record.rest as usize + 1);
            records = others;
            if self.open.draft() != record.open {
                self.open.open_draft(record.open).unwrap();
            }
            let now = record.now_ms;
            let done = match record.origin {
                Origin::Undo => self.open.undo(now),
                Origin::Redo => self.open.redo(now),
                origin => {
                    let is_replay = |r: &Record| matches!(r.origin, Origin::Undo | Origin::Redo);
                    let joins = self
                        .last
                        .as_ref()
                        .is_some_and(|last| last.step == record.step && !is_replay(last));
                    if !joins {
                        self.open.end_step();
                    }
                    let commands = edit.iter().flat_map(|own| own.commands.clone()).collect();
                    self.open
                        .run(commands, origin, now, record.before, record.after)
                }
            };
            done.unwrap();
            self.hand_over(kept, edit, tally);
        }
        // The writer may have gone to another draft since.
        self.opens(self.writer.session.draft());
    }

    /// Opens a draft in both, if it is not open.
    fn opens(&mut self, draft: PartId) {
        for session in [&mut self.writer.session, &mut self.open] {
            if session.draft() != draft {
                session.open_draft(draft).unwrap();
            }
        }
    }

    /// Takes in older steps as long as the session asks for them, as the binding does after each edit. In a
    /// history as short as these that is all of them.
    fn read_older(&mut self, kept: &keeper::Session, tally: &mut Tally) {
        let session = &mut self.writer.session;
        while session.wants_older() {
            tally.older_reads += 1;
            kept.want_older();
            let start = Instant::now();
            let older = loop {
                if let Some(older) = kept.take_older() {
                    break older.unwrap();
                }
                assert!(start.elapsed() < LONG, "older steps do not arrive");
                std::thread::yield_now();
            };
            session.add_older(older).unwrap();
        }
    }

    /// Undoes or redoes once in both.
    fn replay(
        &mut self,
        kept: &keeper::Session,
        undo: bool,
        tally: &mut Tally,
    ) -> Result<(), Refusal> {
        let now = self.writer.now;
        let session = &mut self.writer.session;
        let from = session.records().len();
        let one = if undo {
            session.undo(now)
        } else {
            session.redo(now)
        };
        let two = if undo {
            self.open.undo(now)
        } else {
            self.open.redo(now)
        };
        assert_eq!(one, two);
        assert_eq!(self.writer.session.project(), self.open.project());
        one?;
        let edit = self.writer.session.records()[from..].to_vec();
        self.hand_over(kept, &edit, tally);
        Ok(())
    }

    /// Undoes or redoes as far as it goes, in every draft. Returns in which one each step was.
    fn goes_all_the_way(
        &mut self,
        kept: &keeper::Session,
        undo: bool,
        tally: &mut Tally,
    ) -> Vec<PartId> {
        let (mut steps, mut undoing) = (vec![], Undoing::of(&self.writer.session));
        loop {
            // Another draft may have older steps.
            self.read_older(kept, tally);
            match self.replay(kept, undo, tally) {
                Ok(()) => steps.push(self.writer.session.draft()),
                Err(refusal) => {
                    if !undoing.goes_on(&mut self.writer.session, refusal) {
                        return steps;
                    }
                    self.opens(self.writer.session.draft());
                }
            }
        }
    }

    /// Takes those steps back, the last one first.
    fn goes_back(
        &mut self,
        kept: &keeper::Session,
        undo: bool,
        steps: &[PartId],
        tally: &mut Tally,
    ) {
        for draft in steps.iter().rev() {
            self.opens(*draft);
            self.replay(kept, undo, tally).unwrap();
        }
    }

    /// Down to the first edit, up to the last step that can be redone, and back to where it was.
    fn walk(&mut self, kept: &keeper::Session, tally: &mut Tally) {
        self.writer.session.end_step();
        self.open.end_step();
        let (project, draft) = (self.open.project().clone(), self.open.draft());
        let down = self.goes_all_the_way(kept, true, tally);
        tally.undone += down.len() as u64;
        tally.deepest = tally.deepest.max(down.len() as u64);
        // All steps have been read now.
        self.assert_same();
        let start = without_own(self.writer.session.project());
        let expected = before_all(&self.first, self.added.iter());
        assert_eq!(start, without_own(&expected));
        self.goes_back(kept, false, &down, tally);
        assert_eq!(self.writer.session.project(), &project);
        let up = self.goes_all_the_way(kept, false, tally);
        self.goes_back(kept, true, &up, tally);
        assert_eq!(self.writer.session.project(), &project);
        self.opens(draft);
        self.assert_same();
    }

    fn assert_same(&self) {
        let (one, two) = (&self.writer.session, &self.open);
        assert_eq!(one.project(), two.project());
        assert_eq!(one.project().versions(), two.project().versions());
        assert_eq!(one.draft(), two.draft());
        assert_eq!(one.labels(), two.labels());
        let (one, two) = (one.steps(), two.steps());
        assert_eq!(one.len(), two.len());
        for (one, two) in one.iter().zip(&two) {
            assert_eq!(seen(one), seen(two));
        }
    }
}

/// One history, from its first edit through `LIFE` rounds.
fn life(seed: u64, tally: &mut Tally) {
    let mut random = Random(seed);
    let scratch = Scratch::new("model");
    let folder = Folder::new(scratch.path());
    let open = || Keeper::open(&folder, "0.1.0", pace(), || {}).unwrap();
    let mut keeper = open();
    let mut work = Work::new(seed);
    let kept = keeper.begin(&work.writer.session).unwrap();
    // A session without an edit that is closed at once may not be written down at all.
    keeper.flush(LONG).unwrap();
    drop(kept);
    for _ in 0..LIFE {
        // Whatever goes wrong is put right in a new file, and nothing but this would show it here.
        let standing = keeper.standing();
        assert_eq!((standing.troubles, standing.last_trouble), (0, None));
        if random.one_in(5) {
            keeper.close(LONG).unwrap();
            keeper = open();
            assert!(!keeper.found().has_crashed);
            assert_eq!(keeper.found().findings, Default::default());
            tally.reopened += 1;
        }
        // Any draft can be asked for, or the one that was open.
        let drafts = drafts_of(work.writer.session.project());
        let wanted = (!random.one_in(3)).then(|| *random.pick(&drafts));
        let expected = wanted.unwrap_or(work.draft);
        let Resumed {
            session,
            kept,
            is_older,
        } = keeper.resume(wanted, LONG).unwrap().unwrap();
        assert!(!is_older);
        assert_eq!(session.draft(), expected);
        work.draft = expected;
        work.writer.mirror = Mirror::of(session.document());
        work.writer.session = session;
        work.opens(expected);
        work.open.end_step();
        let (one, two) = (&work.writer.session, &work.open);
        assert_eq!(one.project(), two.project());
        assert_eq!(one.project().versions(), two.project().versions());
        assert!(one.wants_older() || one.labels() == two.labels());
        // Wherever the writer was, the place may be gone.
        let last = work.writer.session.document().paragraphs().last().unwrap();
        work.writer.selection = Selection::cursor(ecrit_core::Place {
            para: last.id,
            at: last.text.chars().count(),
        });
        work.read_older(&kept, tally);
        work.walk(&kept, tally);
        tally.set_aside += work
            .open
            .steps()
            .iter()
            .filter(|step| step.is_set_aside())
            .count() as u64;
        for _ in 0..random.below(6) {
            let from = work.writer.session.records().len();
            does_something(&mut work.writer, &mut random);
            // Everything was read above, so nothing more is wanted.
            assert!(!work.writer.session.wants_older());
            work.follow(&kept, from, tally);
            work.assert_same();
        }
        tally.rounds += 1;
    }
    let packed = keeper.ask(LONG, |history| history.database().packed());
    tally.packed += packed.unwrap().unwrap();
    keeper.close(LONG).unwrap();
}

/// Tests run at the same time, so several of them share the rounds. Each has histories of its own.
macro_rules! shares {
    ($($name:ident: $share:literal),+) => {
        pub const SHARES: u64 = [$($share),+].len() as u64;
        $(
            #[test]
            fn $name() {
                super::is_as_one_that_never_was($share);
            }
        )+
    };
}

mod a_session_that_is_closed_again_and_again {
    shares!(one: 0, two: 1, three: 2, four: 3, five: 4, six: 5, seven: 6, eight: 7);
}
use a_session_that_is_closed_again_and_again::SHARES;

fn is_as_one_that_never_was(share: u64) {
    let part: u64 = std::env::var("ECRIT_PART")
        .ok()
        .and_then(|part| part.parse().ok())
        .unwrap_or(0);
    let lives = (ROUNDS * times()).div_ceil(LIFE);
    let start = Instant::now();
    // Most of the time goes into waiting for flushes, so a few run beside each other.
    let beside = std::thread::available_parallelism().map_or(1, |n| n.get().min(4)) as u64;
    let mut tally = Tally::default();
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..beside)
            .map(|first| {
                scope.spawn(move || {
                    let mut tally = Tally::default();
                    let mine = (share + SHARES * first..lives).step_by((SHARES * beside) as usize);
                    for n in mine {
                        life(part << 40 | n, &mut tally);
                    }
                    tally
                })
            })
            .collect();
        for thread in threads {
            tally.add(thread.join().unwrap());
        }
    });
    let Tally {
        rounds,
        edits,
        undone,
        deepest,
        older_reads,
        set_aside,
        reopened,
        packed,
        several,
    } = tally;
    println!(
        "{rounds} rounds, {edits} edits, {several} of them in several parts, {undone} steps undone to the first edit (up to {deepest} at once), \
         {older_reads} reads of older steps, {set_aside} steps set aside seen, {reopened} times the history \
         closed, {packed} edits packed, {:.0?}",
        start.elapsed()
    );
    // Or this would not test what it says.
    assert!(older_reads > rounds / 4 && set_aside > 0 && packed > 0 && reopened > 0);
    assert!(several > rounds / 10);
}
