// SPDX-License-Identifier: GPL-3.0-or-later
//! One byte is changed in a file of a history, or the file ends there. Whatever byte it is, the history is
//! opened, what is lost is told, and nothing appears that was never written.
//!
//! Usually this takes some bytes of each file. `ECRIT_TIMES=4000` takes every byte (some hours), and
//! `ECRIT_PART=3` begins with another one.
mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use common::core::Random;
use common::desk::{Bell, LONG, opens, quick};
use common::{Life, Story, calm, check, flush, known, left_behind, times};
use ecrit_store::history::Fault;
use ecrit_store::history::folder::Folder;
use ecrit_store::history::numbers::Numbers;
use ecrit_store::history::open::History;
use ecrit_store::history::rows::FileState;

/// More than the slowest machine needs, and far less than for ever.
const SOON: Duration = Duration::from_secs(60);
/// How many bytes of a file are taken.
const SOME: usize = 25;

/// Two drafts in three sessions that were closed and one that was not: packs, rows, files, a second copy, and
/// the last edits only in the `-wal` file.
fn cut_off() -> Life {
    let mut life = Life::new("spoiled", Story::new(77, 2));
    let mut history = life.begin();
    for round in 0..3 {
        goes_on(&mut life, &mut history, 40);
        for draft in 0..2 {
            let after = life.story.len();
            let hash = round * 2 + draft as u8;
            let file = known(
                life.story.drafts[draft],
                hash,
                FileState::Finished,
                after,
                "Salt",
            );
            let database = history.database_mut();
            database.put(&life.story.copy(draft, after, false)).unwrap();
            database.add_file(&file).unwrap();
        }
        for session in life.story.open_sessions() {
            history.database().close_session(session, 5).unwrap();
        }
        if round == 0 {
            while history.database_mut().pack_some(&[], 25).unwrap() {}
        }
        if round == 1 {
            history.second_copy(&calm()).unwrap();
        }
    }
    flush(&history);
    history.close().unwrap();
    let (mut history, _) = life.opens();
    goes_on(&mut life, &mut history, 12);
    flush(&history);
    history.abandon();
    life
}

fn goes_on(life: &mut Life, history: &mut History, edits: usize) {
    life.story.reopen();
    for draft in 0..2 {
        history
            .database()
            .open_session(&life.sitting(draft))
            .unwrap();
    }
    life.story.goes_on(edits);
    life.writes_all(history);
}

#[derive(Clone, Copy, Debug)]
enum Harm {
    Flip(u8),
    Cut,
}

/// Opens the history as the app does after one of its files was spoiled, and looks at everything in it.
fn is_told(life: &Life, name: &str, at: usize, harm: Harm) {
    let what = format!("{name}, byte {at}, {harm:?}");
    let left = left_behind(life.folder.path());
    let folder = Folder::new(left.path());
    let path = left.path().join(name);
    let mut bytes = std::fs::read(&path).unwrap();
    match harm {
        Harm::Flip(bit) => bytes[at] ^= 1 << bit,
        Harm::Cut => bytes.truncate(at),
    }
    std::fs::write(&path, bytes).unwrap();

    let story = &life.story;
    let begun = Instant::now();
    let bell = std::sync::Arc::new(Bell::default());
    let keeper = opens(&folder, quick(), &bell).unwrap_or_else(|f| panic!("{what}: {f:?}"));
    for (n, draft) in story.drafts.iter().enumerate() {
        let resumed = keeper.resume(*draft, LONG);
        let resumed = resumed.unwrap_or_else(|fault| panic!("{what}: {fault:?}"));
        let found = keeper.found().findings;
        let is_told = found.is_mark_lost || !found.lost.is_empty();
        let Some(resumed) = resumed else {
            assert!(is_told, "{what}: nobody says that a draft is gone");
            continue;
        };
        let script = resumed.session.document();
        if script != story.script(n, story.len()) {
            assert!(
                is_told || resumed.is_older,
                "{what}: nobody says that it is older"
            );
            let was = (0..story.len()).any(|after| script == story.script(n, after));
            assert!(was, "{what}: the script never was like that");
        }
    }
    keeper.close(LONG).unwrap();
    let mut findings = vec![keeper.found().findings];
    drop(keeper);

    // What was not seen while it was open is found by looking through all of it.
    let (mut history, found) = History::open(&folder).unwrap().unwrap();
    findings.push(found);
    match check(&mut history) {
        Err(Fault::Damaged(_)) => {
            let (repaired, found) = history.repair().unwrap();
            history = repaired;
            findings.push(found);
            check(&mut history).unwrap_or_else(|f| panic!("{what}: still {f:?}"));
        }
        checked => checked.unwrap(),
    }
    let mut lost = Numbers::default();
    for (first, last) in findings.iter().flat_map(|found| found.lost.runs()) {
        assert!(*last <= story.len(), "{what}: more is lost than there was");
        lost.add(*first, *last);
    }
    let is_end_unknown = findings.iter().any(|found| found.is_mark_lost);
    let mut rows = history.database().all_rows().unwrap().into_iter();
    let mut row = rows.next();
    for stored in &story.records {
        if row.as_ref().is_some_and(|row| row.id == stored.id) {
            assert_eq!(row, Some(stored.to_row().unwrap()), "{what}");
            row = rows.next();
        } else {
            let is_told = lost.holds(stored.id) || is_end_unknown;
            assert!(is_told, "{what}: nobody says that {} is gone", stored.id);
        }
    }
    assert_eq!(row, None, "{what}: an edit that nobody made");
    assert!(
        begun.elapsed() < SOON,
        "{what}: it took {:?}",
        begun.elapsed()
    );
}

/// Whatever byte is spoiled, what is lost is told. There is a test for each file, so that they run at the same
/// time.
fn all_is_told(name: &str, seed: u64) {
    let life = cut_off();
    let part = std::env::var("ECRIT_PART").map_or(0, |part| part.parse().unwrap());
    let mut random = Random((part as u64) << 8 | seed);
    let mut all = vec![];
    let size = std::fs::metadata(life.folder.path().join(name));
    let size = size.unwrap().len() as usize;
    let step = (size / (SOME * times() as usize)).max(1);
    for at in (part % step..size).step_by(step) {
        all.push((at, Harm::Flip(random.below(8) as u8)));
        all.push((at, Harm::Cut));
    }
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some((at, harm)) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    is_told(&life, name, *at, *harm);
                }
            });
        }
    });
}

#[test]
fn a_byte_of_the_history_is_spoiled() {
    all_is_told("history-1.db", 1);
}

#[test]
fn a_byte_of_the_newest_edits_is_spoiled() {
    all_is_told("history-1.db-wal", 2);
}

#[test]
fn a_byte_of_the_mark_is_spoiled() {
    all_is_told("flushed", 3);
}

#[test]
fn a_byte_of_the_second_copy_is_spoiled() {
    all_is_told("second-copy.db", 4);
}
