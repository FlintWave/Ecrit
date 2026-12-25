// SPDX-License-Identifier: GPL-3.0-or-later
//! A draft that is closed and opened again after every few edits, through the keeper and the database,
//! with a full copy every 5 edits and packs of 3, beside a session of the core that is never closed. After
//! each round everything is the same: script, every undo and redo down to the first edit, labels,
//! selections, and the steps that were set aside.
//!
//! `ECRIT_TIMES=100` is a million rounds. `ECRIT_PART=3` takes other random numbers, so that several
//! can run beside each other.
mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::core::{Random, Writer, plain, small_script};
use common::{Scratch, times};
use ecrit_core::{Command, DraftId, Origin, Past, Record, Refusal, Selection, Session, Step};
use ecrit_store::history::folder::Folder;
use ecrit_store::history::keeper::{self, Keeper, Pace, Resumed};

const LONG: Duration = Duration::from_secs(60);
/// So many rounds, then a new history is begun, or the walks to the first edit would take for ever.
const LIFE: u64 = 16;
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
type Seen = (
    Vec<Command>,
    Vec<Command>,
    Selection,
    Selection,
    &'static str,
    bool,
);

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
    }
}

/// One draft: the writer's session, which is closed again and again, and the one that stays open.
struct Draft {
    id: DraftId,
    writer: Writer,
    open: Session,
    /// The last edit, to tell whether the next one goes on with its step.
    last: Option<Arc<Record>>,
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
}

impl Draft {
    /// Hands over what the writer's session has made since `from`, and does the same in the open one.
    fn follow(&mut self, kept: &keeper::Session, from: usize, tally: &mut Tally) {
        for record in &self.writer.session.records()[from..] {
            kept.hand_over(record).unwrap();
            tally.edits += 1;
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
                    let commands = record.commands.clone();
                    self.open
                        .run(commands, origin, now, record.before, record.after)
                }
            };
            done.unwrap();
            self.last = Some(Arc::clone(record));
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
        assert_eq!(self.writer.session.document(), self.open.document());
        match one {
            Ok(_) => {
                for record in
                    &self.writer.session.records()[self.writer.session.records().len() - 1..]
                {
                    kept.hand_over(record).unwrap();
                    self.last = Some(Arc::clone(record));
                    tally.edits += 1;
                }
                Ok(())
            }
            Err(refusal) => {
                assert_eq!(refusal, Refusal::Nothing);
                Err(refusal)
            }
        }
    }

    /// Down to the first edit, up to the last step that can be redone, and back to where it was.
    fn walk(&mut self, kept: &keeper::Session, tally: &mut Tally) {
        self.writer.session.end_step();
        self.open.end_step();
        let mut down = 0;
        while self.replay(kept, true, tally).is_ok() {
            down += 1;
        }
        tally.undone += down;
        tally.deepest = tally.deepest.max(down);
        // All steps have been read now.
        self.assert_same();
        assert_eq!(
            self.writer.session.document().paragraphs().len(),
            small_script().len()
        );
        assert_eq!(
            plain(self.writer.session.document().paragraphs()),
            small_script()
        );
        for _ in 0..down {
            self.replay(kept, false, tally).unwrap();
        }
        let mut up = 0;
        while self.replay(kept, false, tally).is_ok() {
            up += 1;
        }
        for _ in 0..up {
            self.replay(kept, true, tally).unwrap();
        }
        self.assert_same();
    }

    fn assert_same(&self) {
        let (one, two) = (&self.writer.session, &self.open);
        assert_eq!(one.document(), two.document());
        assert_eq!(one.version(), two.version());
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
    let open = || Keeper::open(&folder, "cafe", "0.1.0", pace(), || {}).unwrap();
    let mut keeper = open();
    let mut drafts: Vec<Draft> = (0..2)
        .map(|_| {
            let writer = Writer::new(small_script());
            let copy = writer.session.document().clone();
            let kept = keeper.begin(&writer.session).unwrap();
            // A session without an edit that is closed at once may not be written down at all.
            keeper.flush(LONG).unwrap();
            drop(kept);
            Draft {
                id: writer.session.draft(),
                open: Session::resume(Past::new(copy, true)),
                writer,
                last: None,
            }
        })
        .collect();
    for _ in 0..LIFE {
        if random.one_in(5) {
            keeper.close(LONG).unwrap();
            keeper = open();
            assert!(!keeper.found().has_crashed);
            assert_eq!(keeper.found().findings, Default::default());
            tally.reopened += 1;
        }
        let n = random.below(drafts.len());
        let draft = &mut drafts[n];
        let Resumed {
            session,
            kept,
            is_older,
        } = keeper.resume(draft.id, LONG).unwrap().unwrap();
        assert!(!is_older);
        draft.writer.mirror.0 = plain(session.document().paragraphs());
        draft.writer.session = session;
        draft.open.end_step();
        assert_eq!(draft.writer.session.document(), draft.open.document());
        assert_eq!(draft.writer.session.version(), draft.open.version());
        assert_eq!(draft.writer.session.labels().redo, draft.open.labels().redo);
        // Wherever the writer was, the place may be gone.
        let last = draft.writer.session.document().paragraphs().last().unwrap();
        draft.writer.selection = Selection::cursor(ecrit_core::Place {
            para: last.id,
            at: last.text.chars().count(),
        });
        draft.read_older(&kept, tally);
        draft.walk(&kept, tally);
        tally.set_aside += draft
            .open
            .steps()
            .iter()
            .filter(|step| step.is_set_aside())
            .count() as u64;
        for _ in 0..random.below(6) {
            let from = draft.writer.session.records().len();
            let _ = match random.below(9) {
                0 | 1 => draft.writer.undo(),
                2 => draft.writer.redo(),
                _ => draft.writer.anything(&mut random),
            };
            // Everything was read above, so nothing more is wanted.
            assert!(!draft.writer.session.wants_older());
            draft.follow(&kept, from, tally);
            draft.assert_same();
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
    } = tally;
    println!(
        "{rounds} rounds, {edits} edits, {undone} steps undone to the first edit (up to {deepest} at once), \
         {older_reads} reads of older steps, {set_aside} steps set aside seen, {reopened} times the history \
         closed, {packed} edits packed, {:.0?}",
        start.elapsed()
    );
    // Or this would not test what it says.
    assert!(older_reads > rounds / 4 && set_aside > 0 && packed > 0 && reopened > 0);
}
