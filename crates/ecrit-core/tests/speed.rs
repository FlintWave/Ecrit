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

/// Types letters one at a time in the middle of the script and gives the median and worst time.
fn type_letters(count: usize) -> (Duration, Duration) {
    let mut session = Session::new(long_script(count));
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
        let rounds = (0..5).map(|_| type_letters(count));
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
