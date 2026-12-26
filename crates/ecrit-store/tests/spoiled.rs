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
use ecrit_core::{Document, PartId};
use ecrit_store::history::Fault;
use ecrit_store::history::folder::Folder;
use ecrit_store::history::numbers::Numbers;
use ecrit_store::history::open::History;
use ecrit_store::history::rows::FileState;

/// More than the slowest machine needs, and far less than for ever.
const SOON: Duration = Duration::from_secs(60);
/// How many bytes of a file are taken.
const SOME: usize = 25;

/// A project with two drafts in three sessions that were closed and one that was not: packs, rows, points, files, a
/// second copy, and the last edits only in the `-wal` file.
fn cut_off() -> Life {
    let mut life = Life::new("spoiled", Story::new(77, 2));
    let mut history = life.begin();
    let mut last = 0;
    for round in 0..3 {
        goes_on(&mut life, &mut history, 40);
        let after = life.story.len();
        let point = life.story.point(after, Some(last));
        history.database_mut().put(&point).unwrap();
        last = after;
        for (hash, draft) in (round * 2..).zip(&life.story.drafts[..2]) {
            let file = known(*draft, hash, FileState::Finished, after, "Salt");
            history.database_mut().add_file(&file).unwrap();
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
    history.database().open_session(&life.sitting()).unwrap();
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
    let resumed = keeper.resume(None, LONG);
    let resumed = resumed.unwrap_or_else(|fault| panic!("{what}: {fault:?}"));
    let found = keeper.found().findings;
    let is_told = found.is_mark_lost || !found.lost.is_empty();
    let newest = keeper.ask(LONG, |history| history.database().newest());
    let newest = newest.unwrap();
    // Of an edit that is gone nobody can say in which part it was made. But a later one of the same part shows it.
    let is_lost_from = |part: PartId, version: u64| {
        let own = story
            .records
            .iter()
            .filter(|stored| stored.record.part() == Some(part) && stored.record.base >= version);
        let is_told = |id: u64| found.lost.holds(id) || (found.is_mark_lost && id > newest);
        own.clone().count() > 0 && own.clone().all(|stored| is_told(stored.id))
    };
    let last = story.project(story.len());
    if let Some(resumed) = resumed {
        let project = resumed.session.project();
        for (part, version) in last.versions() {
            let own = project.version_of(part);
            let is_there = own == Some(version)
                && project.document(part) == last.document(part)
                && (part != last.part() || project.fields() == last.fields());
            let is_missing = found.missing.contains(&part);
            let is_named = is_missing || found.older.contains(&part);
            assert!(
                is_there || is_named || own.is_some_and(|own| is_lost_from(part, own)),
                "{what}: nobody says that {part} is older"
            );
            assert!(is_there || resumed.is_older || is_told, "{what}");
            let then = own.and_then(|own| story.when(part, own));
            let mut was = then.is_some_and(|then| project.document(part) == then.document(part));
            if is_missing {
                // An empty draft takes the place of one that is gone, if there is no other.
                let empty = |own: &Document| {
                    let words = own.paragraphs().iter().map(|para| para.text.len());
                    words.sum::<usize>() == 0 && own.fields().as_slice().is_empty()
                };
                was = project.document(part).is_none_or(empty);
            }
            assert!(was, "{what}: {part} never was like that");
        }
    } else {
        assert!(is_told, "{what}: nobody says that the project is gone");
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
