// SPDX-License-Identifier: GPL-3.0-or-later
//! Times are printed always and checked only in release builds:
//! `cargo test -p ecrit-core --release --test speed -- --nocapture --test-threads=1`
mod common;

use std::hint::black_box;
use std::time::{Duration, Instant};

use common::*;
use ecrit_core::{
    Command, Document, Fields, Origin, ParaId, ParaKind, PartId, Place, Project, Selection, Session,
};

/// Runs `work` many times and gives the median and the worst time.
fn time(times: usize, mut work: impl FnMut()) -> (Duration, Duration) {
    let mut taken: Vec<Duration> = (0..times)
        .map(|_| {
            let start = Instant::now();
            work();
            start.elapsed()
        })
        .collect();
    taken.sort_unstable();
    (taken[times / 2], taken[times - 1])
}

fn within(what: &str, taken: Duration, limit: Duration) {
    println!("{what}: {taken:?} (limit {limit:?})");
    if !cfg!(debug_assertions) {
        assert!(taken < limit, "{what} took {taken:?}, over {limit:?}");
    }
}

#[test]
fn taking_a_snapshot() {
    for (count, limit) in [(4_200, 200), (21_000, 1_000)] {
        let document = Document::new(DRAFT, long_script(count));
        let (median, _) = time(200, || {
            black_box(document.snapshot());
        });
        let what = format!("snapshot of {count} paragraphs, median");
        within(&what, median, Duration::from_micros(limit));
    }
}

/// Types letters one at a time in the middle of the open draft and gives the median and worst time.
fn type_letters(mut session: Session) -> (Duration, Duration) {
    let count = session.document().paragraphs().len();
    let mut cursor = place(count as u128 / 2 + 2, 10);
    let mut now = 0;
    let taken = time(2_000, || {
        now += 100;
        let outcome = session
            .replace_range(cursor, cursor, "e", Origin::Typing, now)
            .unwrap();
        cursor = selection_of(&black_box(outcome)).cursor;
        // Now and then the writer clicks somewhere else, so the paragraph has to be found again.
        if now % 10_000 == 0 {
            session.end_step();
            let paras = session.document().paragraphs();
            let row = (now as usize * 7_919) % paras.len();
            cursor = Place {
                para: paras[row].id,
                at: 0,
            };
        }
    });
    assert_eq!(session.version(), 2_000);
    taken
}

#[test]
fn typing_a_letter() {
    for (count, median_limit) in [(4_200, 20), (21_000, 100)] {
        // The machine's own stalls are not ours, so the calmest of a few rounds counts.
        let rounds = (0..5).map(|_| type_letters(Session::new(long_script(count))));
        let (median, worst) = rounds.min_by_key(|(_, worst)| *worst).unwrap();
        let what = format!("one letter in {count} paragraphs");
        within(
            &format!("{what}, median"),
            median,
            Duration::from_micros(median_limit),
        );
        within(&format!("{what}, worst"), worst, Duration::from_millis(1));
    }
}

/// The same with 29 more scripts of that length in the project, which nobody touches.
#[test]
fn typing_a_letter_with_many_drafts() {
    let script = |number| Document::new(PartId::from_u128(number), long_script(4_200));
    let parts = (1..=30).map(script).collect();
    let project = Project::restore(PROJECT, 0, Fields::default(), parts).unwrap();
    let open = PartId::from_u128(15);
    let rounds = (0..5).map(|_| type_letters(Session::of_project(project.clone(), open).unwrap()));
    let (median, worst) = rounds.min_by_key(|(_, worst)| *worst).unwrap();
    let what = "one letter in a session with 30 scripts";
    let limit = Duration::from_micros(20);
    within(&format!("{what}, median"), median, limit);
    within(&format!("{what}, worst"), worst, Duration::from_millis(1));
}

/// What was written in other drafts may not be in the way, however much it is.
#[test]
fn undo_with_100_000_steps_in_other_drafts() {
    let part = |number: u128| PartId::from_u128(number);
    let script = |number| Document::new(part(number), long_script(100));
    let mut parts: Vec<Document> = (1..=5).map(script).collect();
    parts.push(Document::new_plan(part(6), long_script(100)));
    let project = Project::restore(PROJECT, 0, Fields::default(), parts).unwrap();
    let mut session = Session::of_project(project, part(1)).unwrap();
    let writes = |session: &mut Session, number: u128, n: usize| {
        let at = place(n as u128 % 100 + 1, 0);
        let insert = Command::InsertText {
            part: part(number),
            at,
            text: "e".to_owned(),
        };
        let spot = Selection::cursor(at).within(part(number));
        let made = session.run(vec![insert], Origin::Menu, 0, spot, spot);
        made.unwrap();
    };
    for n in 0..100_000 {
        writes(&mut session, 2 + n as u128 % 4, n);
        // Now and then one that is in reach, between those that are not.
        if n % 100 == 0 {
            writes(&mut session, if n % 200 == 0 { 1 } else { 6 }, n);
        }
    }
    let limit = Duration::from_millis(1);
    for what in ["undo", "redo"] {
        let (median, worst) = time(1_000, || {
            let result = if what == "undo" {
                session.undo(0)
            } else {
                session.redo(0)
            };
            black_box(result.unwrap());
        });
        let what = format!("{what} with 100,000 steps in other drafts");
        within(&format!("{what}, median"), median, limit);
        within(&format!("{what}, worst"), worst, limit);
    }
    let (median, _) = time(1_000, || {
        session.open_draft(part(2)).unwrap();
        session.open_draft(part(1)).unwrap();
        black_box((session.labels(), session.wants_older()));
    });
    within("open another draft and come back, median", median, limit);
    // All of a draft goes back, and then something else is written there.
    session.open_draft(part(2)).unwrap();
    let mut undone = 0;
    while session.undo(0).is_ok() {
        undone += 1;
    }
    assert_eq!(undone, 25_000 + 500);
    let (taken, _) = time(1, || writes(&mut session, 2, 0));
    let what = "a letter that sets 25,500 steps aside";
    within(what, taken, Duration::from_millis(20));
}

/// A project with 30 parts, each as long as a script of 120 pages. Only the part that changes may cost anything.
#[test]
fn typing_a_letter_in_a_large_project() {
    let part = |number: u128| PartId::from_u128(number);
    let script = |number| Document::new(part(number), long_script(4_200));
    let mut one = script(15);
    let parts = (1..=30).map(script).collect();
    let mut project = Project::restore(PROJECT, 0, Fields::default(), parts).unwrap();
    let letter = |n: usize| Command::InsertText {
        part: part(15),
        at: place(2_102, 10 + n % 50),
        text: "e".to_owned(),
    };
    let calmest = |rounds: [(Duration, Duration); 5]| {
        let calmest = rounds.into_iter().min_by_key(|(_, worst)| *worst);
        calmest.unwrap()
    };
    let mut n = 0;
    let (alone, _) = calmest([(); 5].map(|()| {
        time(2_000, || {
            n += 1;
            black_box(one.apply(&letter(n)).unwrap());
        })
    }));
    println!("one letter in a document alone, median: {alone:?}");
    n = 0;
    let (median, worst) = calmest([(); 5].map(|()| {
        time(2_000, || {
            n += 1;
            black_box(project.apply(&letter(n)).unwrap());
        })
    }));
    let what = "one letter in a project of 30 scripts";
    within(
        &format!("{what}, median"),
        median,
        Duration::from_micros(20),
    );
    within(&format!("{what}, worst"), worst, Duration::from_millis(1));
    assert_eq!(project.document(part(15)), Some(&one));

    // A refused group is rolled back in the parts it reached, without a look at the others.
    let gone = Command::DeleteParas {
        part: part(15),
        ids: vec![ParaId::from_u128(77_777)],
    };
    let refused = [letter(1), gone];
    let (median, _) = time(200, || {
        black_box(project.apply_all(&refused).unwrap_err());
    });
    let what = "a refused group in it, median";
    within(what, median, Duration::from_micros(200));
    assert_eq!(project.document(part(15)), Some(&one));
}

/// The slower things a writer can do in a long script. None may be felt as a wait.
#[test]
fn large_edits() {
    let limit = Duration::from_millis(500);
    let mut session = Session::new(long_script(21_000));
    let before = session.snapshot();
    let at = place(10_000, 5);
    let line = "Nobody answers. The lamp turns, and turns again, and nobody answers.\r\n";
    let lines = line.repeat(5_000_000 / line.len());
    let one_line = "The lamp turns. ".repeat(5_000_000 / 16);
    let everything = |session: &Session| {
        let paras = session.document().paragraphs();
        let last = &paras[paras.len() - 1];
        let end = Place {
            para: last.id,
            at: last.text.chars().count(),
        };
        (place(1, 0), end)
    };
    let timed = |what: &str, work: &mut dyn FnMut()| {
        let (taken, _) = time(1, work);
        within(what, taken, limit);
    };

    timed("paste 5 MB in 70,000 lines", &mut || {
        session
            .replace_range(at, at, &lines, Origin::Paste, 0)
            .unwrap();
    });
    timed("undo it", &mut || {
        session.undo(0).unwrap();
    });
    timed("redo it", &mut || {
        session.redo(0).unwrap();
    });
    let (start, end) = everything(&session);
    timed("erase all 90,000 paragraphs", &mut || {
        session
            .replace_range(start, end, "", Origin::Typing, 0)
            .unwrap();
    });
    timed("undo that", &mut || {
        session.undo(0).unwrap();
    });
    session.undo(0).unwrap();
    assert_eq!(session.document().paragraphs(), before.paragraphs());

    timed("paste 5 MB in one line", &mut || {
        session
            .replace_range(at, at, &one_line, Origin::Paste, 0)
            .unwrap();
    });
    timed("type a letter after it", &mut || {
        let after = Place {
            at: 5 + one_line.len(),
            ..at
        };
        session
            .replace_range(after, after, "e", Origin::Typing, 0)
            .unwrap();
    });
    session.undo(0).unwrap();
    session.undo(0).unwrap();

    let cursor = Selection::cursor(at).within(session.draft());
    let mut ids: Vec<ParaId> = before.paragraphs().iter().map(|para| para.id).collect();
    timed("change the type of 21,000 paragraphs", &mut || {
        session
            .change_kind(cursor, &ids, ParaKind::Lyric, 0)
            .unwrap();
    });
    timed("undo the type change", &mut || {
        session.undo(0).unwrap();
    });
    assert_eq!(session.document().paragraphs(), before.paragraphs());

    // The binding counts on this one being over in no time, whatever order the paragraphs come in.
    let mut random = Random(1);
    ids.sort_by_cached_key(|_| random.next());
    let (median, _) = time(20, || {
        session
            .change_kind(cursor, &ids[..500], ParaKind::Lyric, 0)
            .unwrap();
        session.undo(0).unwrap();
    });
    let what = "change the type of 500 scattered among 21,000 paragraphs, and undo it";
    within(what, median, Duration::from_millis(2));
}
