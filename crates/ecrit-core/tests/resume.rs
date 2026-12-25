// SPDX-License-Identifier: GPL-3.0-or-later
//! A session that goes on where a history ends has to do exactly what one does that was never closed.
mod common;

use std::sync::Arc;

use common::*;
use ecrit_core::ParaKind::*;
use ecrit_core::{
    Command, Document, DocumentKind, Misfit, NEAR_THE_OLDEST, Origin, Paragraph, PartId, Past,
    Record, Refusal, Selection, Session, Spot, Step, StepId,
};

/// A writer with everything ever written, and a full copy after each edit.
struct Kept {
    writer: Writer,
    records: Vec<Record>,
    copies: Vec<Document>,
}

impl Kept {
    fn new(paras: Vec<Paragraph>) -> Self {
        let writer = Writer::new(paras);
        let copies = vec![writer.session.document().clone()];
        Self {
            writer,
            records: vec![],
            copies,
        }
    }

    /// Keeps what was written since the last time.
    fn keep(&mut self) {
        let start = self.copies[0].version();
        for record in self.writer.session.records() {
            let next = self.copies[self.copies.len() - 1].version();
            if record.base >= next.max(start) {
                let mut document = self.copies[self.copies.len() - 1].clone();
                document.apply_all(&record.commands).unwrap();
                self.records.push(Record::clone(record));
                self.copies.push(document);
            }
        }
        assert_eq!(self.copies.last(), Some(self.writer.session.document()));
    }

    fn does(&mut self, work: impl FnOnce(&mut Writer)) {
        work(&mut self.writer);
        self.keep();
    }

    /// The stretch from after one edit to after another.
    fn stretch(&self, from: usize, to: usize) -> Past {
        let records = self.records[from..to].iter().cloned();
        Past::read(self.copies[from].clone(), from == 0, records).unwrap()
    }

    /// All of the history, read back in stretches that start after the given edits.
    fn in_stretches(&self, cuts: &[usize]) -> Past {
        let mut end = self.records.len();
        let mut past: Option<Past> = None;
        for &from in cuts.iter().rev() {
            let older = self.stretch(from, end);
            match &mut past {
                None => past = Some(older),
                Some(past) => past.put_before(older).unwrap(),
            }
            end = from;
        }
        past.unwrap()
    }
}

type Seen = (Vec<Command>, Vec<Command>, Spot, Spot, &'static str, bool);

/// Everything that can be seen of a step. Its ID is left out where sessions differ.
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

fn assert_same(one: &Session, other: &Session) {
    assert_eq!(one.document(), other.document());
    assert_eq!(one.version(), other.version());
    assert_eq!(one.labels(), other.labels());
    let (one, other) = (one.steps(), other.steps());
    assert_eq!(one.len(), other.len());
    for (one, other) in one.iter().zip(&other) {
        assert_eq!(seen(one), seen(other));
    }
}

/// Undoes and redoes everything in both, comparing at every step.
fn assert_same_to_the_ends(one: &mut Session, other: &mut Session) {
    for undo in [false, true, false] {
        loop {
            let step = |session: &mut Session| {
                if undo {
                    session.undo(0)
                } else {
                    session.redo(0)
                }
            };
            let (a, b) = (step(one), step(other));
            assert_eq!(a, b);
            assert_eq!(one.document(), other.document());
            assert_eq!(one.labels(), other.labels());
            if a.is_err() {
                assert_eq!(a, Err(Refusal::Nothing));
                break;
            }
        }
    }
}

fn kept_at_random(seed: u64, edits: usize) -> (Kept, Random) {
    let mut random = Random(seed);
    let mut kept = Kept::new(small_script());
    while kept.records.len() < edits {
        kept.does(|writer| {
            let _ = match random.below(9) {
                0 | 1 => writer.undo(),
                2 => writer.redo(),
                _ => writer.anything(&mut random),
            };
        });
    }
    (kept, random)
}

#[test]
fn a_history_read_in_one_go_gives_the_same_session() {
    for seed in 0..10 * times() {
        let (mut kept, _) = kept_at_random(seed, 300);
        let mut resumed = Session::resume(kept.stretch(0, kept.records.len()));
        assert!(!resumed.wants_older());
        assert_ne!(resumed.id(), kept.writer.session.id());
        assert_same(&kept.writer.session, &resumed);
        assert_same_to_the_ends(&mut kept.writer.session, &mut resumed);
    }
}

#[test]
fn a_history_read_in_stretches_from_the_newest_back_gives_the_same_session() {
    for seed in 0..60 * times() {
        let (mut kept, mut random) = kept_at_random(100 + seed, 200);
        let most = [4, 12, 60][seed as usize % 3];
        let mut cuts = vec![0];
        while cuts[cuts.len() - 1] + 1 < kept.records.len() {
            cuts.push(cuts[cuts.len() - 1] + 1 + random.below(most));
        }
        cuts.retain(|cut| *cut <= kept.records.len());
        let past = kept.in_stretches(&cuts);
        assert!(past.is_settled());
        let mut resumed = Session::resume(past);
        assert_same(&kept.writer.session, &resumed);
        assert_same_to_the_ends(&mut kept.writer.session, &mut resumed);
    }
}

/// The stretches may also be put together in the middle first.
#[test]
fn the_order_of_putting_stretches_together_makes_no_difference() {
    for seed in 0..40 {
        let (mut kept, mut random) = kept_at_random(200 + seed, 60);
        let end = kept.records.len();
        let a = random.below(end);
        let b = a + random.below(end - a + 1);
        let mut middle = kept.stretch(a, b);
        middle.put_before(kept.stretch(0, a)).unwrap();
        let mut past = kept.stretch(b, end);
        past.put_before(middle).unwrap();
        let mut resumed = Session::resume(past);
        assert_same(&kept.writer.session, &resumed);
        assert_same_to_the_ends(&mut kept.writer.session, &mut resumed);
    }
}

/// Closes and opens again and again, and does the same in a session that stays open.
#[test]
fn a_session_closed_many_times_does_what_one_does_that_stayed_open() {
    for seed in 0..30 * times() {
        let mut random = Random(300 + seed);
        let mut kept = Kept::new(small_script());
        let mut open = Session::resume(Past::new(kept.copies[0].clone(), true));
        for _ in 0..25 {
            for _ in 0..random.below(12) {
                let before = kept.records.len();
                kept.does(|writer| {
                    let _ = match random.below(6) {
                        0 | 1 => writer.undo(),
                        2 => writer.redo(),
                        _ => writer.anything(&mut random),
                    };
                });
                for record in &kept.records[before..] {
                    let now = record.now_ms;
                    match record.origin {
                        Origin::Undo => open.undo(now),
                        Origin::Redo => open.redo(now),
                        origin => {
                            // The writer went elsewhere if this did not go on with the last step.
                            let known = open.records().last().and_then(|last| last.step);
                            let joins = known.is_some() && is_joined(&kept, record);
                            if !joins {
                                open.end_step();
                            }
                            let commands = record.commands.clone();
                            open.run(commands, origin, now, record.before, record.after)
                        }
                    }
                    .unwrap();
                }
                assert_same(&open, &kept.writer.session);
            }
            // Closed, and read back from a full copy somewhere on the way.
            open.end_step();
            let end = kept.records.len();
            let mut cuts = vec![0, random.below(end + 1), random.below(end + 1)];
            cuts.sort_unstable();
            kept.writer.session = Session::resume(kept.in_stretches(&cuts));
            assert_same(&open, &kept.writer.session);
        }
        assert_same_to_the_ends(&mut open, &mut kept.writer.session);
    }
}

fn is_joined(kept: &Kept, record: &Record) -> bool {
    let place = kept.records.iter().position(|r| r == record).unwrap();
    place > 0 && {
        let last = &kept.records[place - 1];
        last.step == record.step && !matches!(last.origin, Origin::Undo | Origin::Redo)
    }
}

/// Puts several copies between the letters of one word.
#[test]
fn a_step_that_goes_on_across_full_copies_is_one_step() {
    let mut kept = Kept::new(vec![para(1, Action, "")]);
    kept.does(|writer| {
        writer.types("lighthouse");
        writer.erases(2);
        writer.undo().unwrap();
        writer.redo().unwrap();
    });
    let past = kept.in_stretches(&[0, 3, 5, 9, 12]);
    let mut resumed = Session::resume(past);
    assert_eq!(resumed.labels().undo, Some("Typing"));
    assert_eq!(selection_of(&resumed.undo(0).unwrap()), cursor(1, 0));
    assert_eq!(resumed.document().paragraphs()[0].text, "");
    assert_eq!(resumed.undo(0), Err(Refusal::Nothing));
}

#[test]
fn a_new_session_starts_a_new_step() {
    let mut kept = Kept::new(vec![para(1, Action, "")]);
    kept.does(|writer| writer.types("one"));
    let mut resumed = Session::resume(kept.stretch(0, 3));
    let at = place(1, 3);
    resumed
        .replace_range(at, at, "x", Origin::Typing, 0)
        .unwrap();
    let record = &resumed.records()[0];
    let own = StepId {
        session: resumed.id(),
        number: 0,
    };
    assert_eq!((record.seq, record.base, record.step), (0, 3, Some(own)));
    resumed.undo(1).unwrap();
    assert_eq!(resumed.document().paragraphs()[0].text, "one");
    // The next one was made by the earlier session, and the record says so.
    assert!(!resumed.is_next_undo_own());
    resumed.undo(1).unwrap();
    let record = &resumed.records()[2];
    assert_eq!(record.step, kept.records[0].step);
    assert_eq!((record.session, record.seq), (resumed.id(), 2));
}

#[test]
fn undo_tells_when_it_leaves_this_session() {
    let mut kept = Kept::new(vec![para(1, Action, "")]);
    assert!(!kept.writer.session.is_next_undo_own());
    kept.does(|writer| writer.types("one"));
    assert!(kept.writer.session.is_next_undo_own());
    let mut resumed = Session::resume(kept.stretch(0, 3));
    assert!(!resumed.is_next_undo_own());
    let at = place(1, 3);
    resumed
        .replace_range(at, at, "x", Origin::Typing, 0)
        .unwrap();
    assert!(resumed.is_next_undo_own());
    resumed.undo(0).unwrap();
    assert!(!resumed.is_next_undo_own());
    resumed.redo(0).unwrap();
    assert!(resumed.is_next_undo_own());
}

/// The writer sees the same script and presses the same key, so the same has to happen.
#[test]
fn enter_gives_a_joined_paragraph_back_after_reopening_too() {
    let script = vec![
        para(1, Dialogue, "Hello."),
        para(2, SceneHeading, "EXT. FIELD"),
    ];
    let mut kept = Kept::new(script.clone());
    kept.does(|writer| {
        let (start, end) = (place(1, 6), place(2, 0));
        let before = Selection::cursor(end).within(writer.session.draft());
        let joined = writer
            .session
            .replace_range_from(before, start, end, "", Origin::Typing, 0);
        writer.take(joined).unwrap();
    });
    for cuts in [vec![0], vec![0, 1]] {
        let mut resumed = Session::resume(kept.in_stretches(&cuts));
        let at = place(1, 6);
        let before = Selection::cursor(at).within(resumed.draft());
        resumed.split(before, at, Note, 0).unwrap();
        assert_eq!(plain(resumed.document().paragraphs()), script);
    }
}

/// Undone in a later stretch, and written in an earlier one.
#[test]
fn a_stretch_that_needs_older_steps_says_so() {
    let mut kept = Kept::new(vec![para(1, Action, "")]);
    for word in ["one ", "two ", "three "] {
        kept.does(|writer| {
            writer.put(word, Origin::Paste).unwrap();
        });
    }
    kept.does(|writer| {
        writer.undo().unwrap();
        writer.undo().unwrap();
        writer.redo().unwrap();
    });
    // From after the third paste there are only an undo, an undo and a redo.
    let mut past = kept.stretch(3, 6);
    assert!(!past.is_settled());
    past.put_before(kept.stretch(2, 3)).unwrap();
    assert!(!past.is_settled());
    past.put_before(kept.stretch(0, 2)).unwrap();
    assert!(past.is_settled());
    let mut resumed = Session::resume(past);
    assert_same(&kept.writer.session, &resumed);
    assert_eq!(resumed.labels().redo, Some("Paste"));
    resumed.redo(0).unwrap();
    assert_eq!(resumed.document().paragraphs()[0].text, "one two three ");
}

/// Where the older part is lost for good, everything is there that the rest can tell.
#[test]
fn steps_known_only_from_undo_still_work_without_the_older_part() {
    let mut kept = Kept::new(vec![para(1, Action, "")]);
    for word in ["one ", "two ", "three "] {
        kept.does(|writer| {
            writer.put(word, Origin::Paste).unwrap();
        });
    }
    kept.does(|writer| {
        writer.undo().unwrap();
        writer.undo().unwrap();
        writer.redo().unwrap();
    });
    let mut past = kept.stretch(3, 6);
    past.set_first();
    assert!(past.is_settled());
    let mut resumed = Session::resume(past);
    let text = |session: &Session| session.document().paragraphs()[0].text.clone();
    assert_eq!(text(&resumed), "one two ");
    assert_eq!(selection_of(&resumed.redo(0).unwrap()), cursor(1, 14));
    assert_eq!(text(&resumed), "one two three ");
    resumed.undo(0).unwrap();
    resumed.undo(0).unwrap();
    assert_eq!(text(&resumed), "one ");
    assert_eq!(resumed.undo(0), Err(Refusal::Nothing));
}

#[test]
fn older_steps_are_wanted_in_time_and_added_to_a_live_session() {
    let mut kept = Kept::new(vec![para(1, Action, "")]);
    for _ in 0..3_000 {
        kept.does(|writer| {
            writer.put("a", Origin::Paste).unwrap();
        });
    }
    let mut session = Session::resume(kept.stretch(1_500, 3_000));
    assert_eq!(session.start(), 1_500);
    assert!(!session.wants_older());
    for _ in 0..500 {
        session.undo(0).unwrap();
    }
    assert!(!session.wants_older());
    session.undo(0).unwrap();
    assert!(session.wants_older());
    for _ in 0..NEAR_THE_OLDEST - 2 {
        session.undo(0).unwrap();
    }
    // The last one that is known may be the rest of a longer step. And nothing being known is not the
    // same as nothing being there.
    assert_eq!(session.undo(0), Err(Refusal::NotYet));
    assert_eq!(session.labels().undo, None);

    let wrong = kept.stretch(500, 1_000);
    assert_eq!(session.add_older(wrong), Err(Misfit::Version));
    session.add_older(kept.stretch(700, 1_500)).unwrap();
    assert!(session.wants_older());
    session.add_older(kept.stretch(0, 700)).unwrap();
    assert!(!session.wants_older());
    for _ in 0..1_501 {
        session.undo(0).unwrap();
    }
    assert_eq!(session.undo(0), Err(Refusal::Nothing));
    assert_eq!(session.document(), &kept.copies[0]);
    while session.redo(0).is_ok() {}
    assert_eq!(session.document(), &kept.copies[3_000]);
}

#[test]
fn how_early_older_steps_are_wanted_can_be_chosen() {
    let mut kept = Kept::new(vec![para(1, Action, "")]);
    for _ in 0..30 {
        kept.does(|writer| {
            writer.put("a", Origin::Paste).unwrap();
        });
    }
    let mut past = kept.stretch(20, 30);
    assert!(!past.is_settled());
    past.set_near(5);
    assert!(past.is_settled());
    // The choice stays when an older stretch comes before it.
    past.put_before(kept.stretch(10, 20)).unwrap();
    let mut session = Session::resume(past);
    for _ in 0..15 {
        session.undo(0).unwrap();
    }
    assert!(!session.wants_older());
    session.undo(0).unwrap();
    assert!(session.wants_older());

    // One long step, of which only the end is known.
    let mut kept = Kept::new(vec![para(1, Action, "")]);
    kept.does(|writer| writer.types("Fog over the harbor"));
    let mut past = kept.stretch(5, 19);
    past.set_near(5);
    assert!(!past.is_settled());
    assert!(Session::resume(past).wants_older());
}

#[test]
fn half_a_step_is_not_undone() {
    let mut kept = Kept::new(vec![para(1, Action, "")]);
    kept.does(|writer| writer.types("ab"));
    let mut session = Session::resume(kept.stretch(1, 2));
    assert_eq!(session.undo(0), Err(Refusal::NotYet));
    session.add_older(kept.stretch(0, 1)).unwrap();
    session.undo(0).unwrap();
    assert_eq!(session.document().paragraphs()[0].text, "");
}

#[test]
fn what_cannot_be_had_is_not_waited_for() {
    let mut kept = Kept::new(vec![para(1, Action, "")]);
    kept.does(|writer| writer.types("ab"));
    let mut session = Session::resume(kept.stretch(1, 2));
    session.give_up_older();
    assert!(!session.wants_older());
    session.undo(0).unwrap();
    assert_eq!(session.document().paragraphs()[0].text, "a");
    assert_eq!(session.undo(0), Err(Refusal::Nothing));
}

/// An edit that is not the writer's own changes the script and no step.
#[test]
fn a_record_without_a_step_is_followed() {
    let mut kept = Kept::new(three_lines());
    kept.does(|writer| {
        writer.put("x", Origin::Paste).unwrap();
        writer.undo().unwrap();
    });
    let own = &kept.records[1];
    let foreign = Record {
        base: 2,
        origin: Origin::CoWriter,
        step: None,
        commands: vec![Command::InsertText {
            part: kept.writer.session.draft(),
            at: place(1, 0),
            text: "Not mine. ".to_owned(),
        }],
        before: cursor(1, 0).within(own.open),
        after: cursor(1, 0).within(own.open),
        ..own.clone()
    };
    let mut past = kept.stretch(0, 2);
    past.add(foreign.clone()).unwrap();
    let mut session = Session::resume(past);
    assert_eq!(session.document().paragraphs()[0].text, "Not mine. one");
    assert_eq!(session.labels().redo, Some("Paste"));
    session.redo(0).unwrap();
    // Undo and redo without a step make no sense.
    let bad = Record {
        origin: Origin::Undo,
        ..foreign
    };
    assert_eq!(kept.stretch(0, 2).add(bad), Err(Misfit::Step));
}

fn three_lines() -> Vec<Paragraph> {
    vec![
        para(1, Action, "one"),
        para(2, Action, "two"),
        para(3, Action, "three"),
    ]
}

#[test]
fn a_record_that_does_not_fit_is_refused_with_its_number_and_changes_nothing() {
    let (kept, _) = kept_at_random(7, 120);
    let draft = kept.writer.session.draft();
    let gone = cursor(0xdead, 0);
    type Spoil = fn(&mut Record, Selection, PartId);
    let spoil: [(&str, Spoil); 9] = [
        ("base", |r, _, _| r.base += 1),
        ("no commands", |r, _, _| r.commands.clear()),
        ("before", |r, gone, _| r.before.selection = gone),
        ("after", |r, gone, _| r.after.selection = gone),
        ("one more command", |r, _, draft| {
            r.commands.push(Command::DeleteText {
                part: draft,
                para: id(0xdead),
                start: 0,
                end: 1,
            });
        }),
        ("draft", |r, _, _| {
            r.commands[0] = Command::Join {
                part: PartId::from_u128(9),
                first: id(1),
                second: id(2),
            };
        }),
        ("undo of nothing", |r, _, _| {
            r.origin = Origin::Undo;
            r.step = None;
        }),
        ("undo of another step", |r, _, _| {
            r.origin = Origin::Undo;
            r.step = r.step.map(|step| StepId {
                number: step.number + 999,
                ..step
            });
        }),
        ("redo of another step", |r, _, _| {
            r.origin = Origin::Redo;
            r.step = r.step.map(|step| StepId {
                number: step.number + 999,
                ..step
            });
        }),
    ];
    for (what, spoil) in spoil {
        for n in [0, 1, 17, 63, 119] {
            let mut records = kept.records.clone();
            spoil(&mut records[n], gone, draft);
            let bad = records[n].clone();
            let read = Past::read(kept.copies[0].clone(), true, records);
            assert_eq!(read.err().map(|(n, _)| n), Some(n), "{what} in {n}");

            // It leaves the stretch as it was, so that the right one still fits.
            let mut past = kept.stretch(0, n);
            past.add(bad).unwrap_err();
            for record in &kept.records[n..] {
                past.add(record.clone()).unwrap();
            }
            assert_same(&Session::resume(past), &kept.writer.session);
        }
    }
}

/// An undo that is spelled differently from what its step would need is not the undo of that step.
/// How often each edit goes over the whole script, as [`Past`] counts it.
fn passes(kept: &Kept) -> Vec<u64> {
    let passes = kept.records.iter().zip(&kept.copies).map(|(record, copy)| {
        let sizes = copy.paragraphs().iter().map(|para| 16 + para.text.len());
        let size: usize = sizes.sum();
        let mut document = copy.clone();
        document.apply_all(&record.commands).unwrap();
        document.work() / size as u64
    });
    passes.collect()
}

/// An edit that does so two thousand times is refused. Whoever adds one that does more than those here has to
/// look at that limit first.
#[test]
fn no_edit_of_a_session_comes_near_the_limit() {
    let mut most = 0;
    for seed in 0..10 * times() {
        let (kept, _) = kept_at_random(seed, 300);
        most = most.max(passes(&kept).into_iter().max().unwrap());
    }
    // A step holds 200 changes at most, and here each of them moves all of the text.
    let mut kept = Kept::new(vec![para(1, Action, &"Fog. ".repeat(20_000))]);
    kept.does(|writer| {
        writer.moves_to(Selection::cursor(place(1, 0)));
        writer.types(&"a".repeat(300));
        writer.undo().unwrap();
        writer.undo().unwrap();
        writer.redo().unwrap();
        writer.redo().unwrap();
    });
    let step = passes(&kept).into_iter().max().unwrap();
    println!("at random {most} times, a long step {step} times");
    assert!((190..=250).contains(&step), "{step}");
    assert!(most <= 250, "{most}");
}

#[test]
fn an_undo_has_to_match_its_step() {
    let mut kept = Kept::new(three_lines());
    kept.does(|writer| {
        writer.put("xy", Origin::Paste).unwrap();
        writer.undo().unwrap();
        writer.redo().unwrap();
    });
    let mut undo = kept.records[1].clone();
    undo.commands = vec![Command::DeleteText {
        part: kept.writer.session.draft(),
        para: id(3),
        start: 5,
        end: 6,
    }];
    undo.after.selection = cursor(3, 5);
    assert_eq!(kept.stretch(0, 1).add(undo), Err(Misfit::Step));
    let mut redo = kept.records[2].clone();
    redo.commands = vec![Command::InsertText {
        part: kept.writer.session.draft(),
        at: place(3, 5),
        text: "xz".to_owned(),
    }];
    assert_eq!(kept.stretch(0, 2).add(redo), Err(Misfit::Step));
}

#[test]
fn a_stretch_of_other_steps_is_refused_and_changes_nothing() {
    let mut kept = Kept::new(three_lines());
    let mut other = Kept::new(three_lines());
    other.writer.session = Session::resume(Past::new(kept.copies[0].clone(), true));
    other.copies = kept.copies.clone();
    kept.does(|writer| {
        writer.put("x", Origin::Paste).unwrap();
        writer.undo().unwrap();
    });
    // The same words and the same version, but another step.
    other.does(|writer| {
        writer.put("x", Origin::Paste).unwrap();
    });
    let mut past = kept.stretch(1, 2);
    assert_eq!(past.put_before(other.stretch(0, 1)), Err(Misfit::Step));
    past.put_before(kept.stretch(0, 1)).unwrap();
    assert_same(&Session::resume(past), &kept.writer.session);
}

#[test]
fn a_stored_document_is_checked() {
    let title = fields(&[("Title", "Salt")]);
    let restore = |version, paras| {
        Document::restore(DRAFT, DocumentKind::Plan, version, title.clone(), paras)
    };
    let document = restore(7, small_script()).unwrap();
    assert_eq!((document.version(), document.part()), (7, DRAFT));
    assert_eq!(document.kind(), DocumentKind::Plan);
    assert_eq!(document.fields(), &title);
    assert_eq!(plain(document.paragraphs()), small_script());
    assert!(restore(0, vec![]).is_none());
    assert!(restore(0, vec![para(1, Action, "a"), para(1, Note, "b")]).is_none());
    assert!(restore(0, vec![para(1, Action, "a\rb")]).is_none());
    assert!(restore(u64::MAX, small_script()).is_none());
}

/// After erasing the history before some version, a live session holds nothing of it.
#[test]
fn a_session_forgets_what_came_before_a_version() {
    for seed in 0..40 {
        let (mut kept, mut random) = kept_at_random(500 + seed, 150);
        let from = random.below(kept.records.len() + 1);
        let version = kept.copies[from].version();
        let mut past = kept.stretch(from, kept.records.len());
        past.set_first();
        let mut resumed = Session::resume(past);

        let session = &mut kept.writer.session;
        session.forget_before(version);
        assert!(session.records().iter().all(|r| r.base >= version));
        let steps = session.steps();
        let mut edits = steps.iter().flat_map(|step| step.records());
        assert!(edits.all(|r| r.base >= version));
        assert_eq!(session.start(), version);
        assert!(!session.wants_older());

        // Undo goes as far back as in a session that was opened from what is left, and not further.
        let is_done_here = |step: &Step| step.records()[0].base >= version;
        let is_left = resumed.steps().iter().all(|step| is_done_here(step));
        assert!(is_left);
        while session.undo(0).is_ok() {}
        while resumed.undo(0).is_ok() {}
        while session.redo(0).is_ok() {}
        assert_eq!(session.undo(0).is_ok(), session.redo(0).is_ok());
    }
}

#[test]
fn records_are_shared_and_not_copied() {
    let mut kept = Kept::new(three_lines());
    kept.does(|writer| {
        writer.put("x", Origin::Paste).unwrap();
    });
    let session = &kept.writer.session;
    let (record, step) = (&session.records()[0], session.steps()[0]);
    assert!(Arc::ptr_eq(record, &step.records()[0]));
}

/// How many times more than usual, for long series by hand.
fn times() -> u64 {
    let times = std::env::var("ECRIT_TIMES").ok();
    times.and_then(|times| times.parse().ok()).unwrap_or(1)
}

/// Short histories find the smallest things that can go wrong between stretches.
#[test]
fn short_histories_cut_anywhere_give_the_same_session() {
    for seed in 0..1_500 * times() {
        let (mut kept, mut random) = kept_at_random(9_000 + seed, 3 + seed as usize % 9);
        let end = kept.records.len();
        let mut cuts = vec![0];
        cuts.extend((0..random.below(4)).map(|_| random.below(end + 1)));
        cuts.sort_unstable();
        let mut resumed = Session::resume(kept.in_stretches(&cuts));
        assert_same(&kept.writer.session, &resumed);
        assert_same_to_the_ends(&mut kept.writer.session, &mut resumed);
    }
}
