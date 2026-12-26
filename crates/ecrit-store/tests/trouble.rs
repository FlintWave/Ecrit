// SPDX-License-Identifier: GPL-3.0-or-later
//! When something goes wrong with the file: a new one is begun, everything that can be read is taken over,
//! and what cannot is named.
mod common;

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use common::core::{Random, add_part, para};
use common::{
    Life, Scratch, Story, acknowledge, assert_holds, assert_is, assert_script, assert_undone, calm,
    check, flush, known, left_behind, names, number_of_copy, put_points, read, times, undo_all,
    write_later_row,
};
use ecrit_core::{Document, Fields, ParaKind, PartId, Project, Session, SessionId};
use ecrit_store::history::Fault;
use ecrit_store::history::database::{Database, Made};
use ecrit_store::history::folder::{Folder, Reach, Step};
use ecrit_store::history::format::checksum;
use ecrit_store::history::numbers::Numbers;
use ecrit_store::history::open::{Beginning, Findings, History};
use ecrit_store::history::rows::FileState;
use rusqlite::config::DbConfig;

/// Three sessions in a project with two drafts, the first two of them packed, with points, files and a second copy from
/// the end of the second.
fn long_life(name: &str, seed: u64) -> (Life, History) {
    let mut life = Life::new(name, Story::new(seed, 2));
    let mut history = life.begin();
    let mut last = 0;
    for round in 0..3 {
        life.story.goes_on(70);
        life.writes_all(&mut history);
        let newest = life.story.len();
        for draft in &life.story.drafts {
            let file = known(*draft, round, FileState::Finished, newest, "Salt");
            history.database_mut().add_file(&file).unwrap();
        }
        if round == 2 {
            break;
        }
        while history.database_mut().pack_some(&[], 40).unwrap() {}
        history.second_copy(&calm()).unwrap();
        history.close().unwrap();
        life.story.reopen();
        history = life.opens().0;
        let point = life.story.point(newest, Some(last));
        history.database_mut().put(&point).unwrap();
        last = newest;
    }
    // Nothing was written in the first one.
    for sitting in [life.sitting_of(SessionId::from_u128(1)), life.sitting()] {
        history.database().open_session(&sitting).unwrap();
    }
    flush(&history);
    (life, history)
}

/// The edits after which there are points in a long life.
fn points_of(history: &History) -> [u64; 3] {
    let points = history.database().points().unwrap();
    assert_eq!(points.iter().filter(|(_, starts)| *starts).count(), 1);
    let points: Vec<u64> = points.into_iter().map(|(after, _)| after).collect();
    points.try_into().unwrap()
}

fn take_all(history: &mut History, most: u64) -> Findings {
    let mut all = Findings::default();
    while let Some(found) = history.take_over_some(most).unwrap() {
        all.damaged = all.damaged.or(found.damaged);
        all.lost.add_all(&found.lost);
        all.lost_files.add_all(&found.lost_files);
        all.lost_copies.add_all(&found.lost_copies);
    }
    all
}

/// The file fails while the writer types. Some edits had been handed over and not been written.
#[test]
fn a_new_file_goes_on_at_once_and_the_rest_comes_over() {
    for (seed, most) in [(1, 1), (2, 7), (3, 100), (4, 10_000)] {
        let (mut life, history) = long_life("again", seed);
        history.abandon();
        let written = life.story.len();
        life.story.goes_on(15);
        let mut history = life.begins_again(written - 5).unwrap();
        assert_eq!(history.database().number(), 2);
        assert_eq!(history.database().newest(), life.story.len());
        // The script is there before anything has come over, and writing goes on.
        assert_script(history.database(), &life.story, life.story.len());
        assert!(matches!(
            history.second_copy(&calm()),
            Err(Fault::Misuse(_))
        ));
        let mut portions = 0;
        while let Some(taken) = history.take_over_some(most).unwrap() {
            assert_eq!(taken, Findings::default());
            portions += 1;
            if portions < 30 {
                life.story.goes_on(1);
                life.writes_all(&mut history);
            }
            assert_script(history.database(), &life.story, life.story.len());
        }
        assert_eq!(history.take_over_some(most).unwrap(), None);
        assert_holds(history.database(), &life.story);
        assert_eq!(check(&mut history), Ok(()));
        assert_eq!(names(life.folder.path()).len(), 4, "the old file is gone");
        // The session that is open is there once, after the one before it.
        let sessions = history.database().sessions().unwrap();
        let before = life.sitting_of(SessionId::from_u128(1));
        assert_eq!(sessions, [before, life.sitting()]);
        let database = history.database();
        assert_eq!(database.newest_file(), 6);
        assert!(
            database
                .frame_of(life.story.drafts[1], 6)
                .unwrap()
                .is_some()
        );
        // Undo does not end where the trouble was.
        assert_undone(&undo_all(&history), &life.story, 0);
        // Another trouble before the first one is over.
        history.close().unwrap();
        assert_eq!(life.opens().1, Findings::default());
    }
}

/// The `-wal` file has its new name, and then the disk refuses to rename the database, and to take the first back too. When
/// the next trouble comes, the two must not get different names: without its `-wal` file a database looks whole, and nobody
/// would know why so many edits are missing.
#[test]
fn a_database_never_stays_without_its_wal_file() {
    let (mut life, history) = long_life("apart", 71);
    history.abandon();
    let path = life.folder.path().to_owned();
    let asked = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&asked);
    let watch = move |step: &Step| match step {
        Step::Rename(from, to)
            if [from, to].iter().any(|path| path.ends_with("history-1.db"))
                || [from, to]
                    .iter()
                    .any(|path| path.ends_with("history-1.db-wal")) =>
        {
            match counted.fetch_add(1, Ordering::Relaxed) {
                1 | 2 => Err(io::ErrorKind::StorageFull.into()),
                _ => Ok(()),
            }
        }
        _ => Ok(()),
    };
    life.folder = Folder::watched(&path, Arc::new(watch));
    let history = life.begins_again(life.story.len()).unwrap();
    assert_eq!(asked.load(Ordering::Relaxed), 3);
    let there = names(&path);
    assert!(there.contains(&"history-1.db".to_owned()), "{there:?}");
    assert!(!there.contains(&"history-1.db-wal".to_owned()), "{there:?}");
    // The next trouble, before anything has come over.
    history.abandon();
    let mut history = life.begins_again(life.story.len()).unwrap();
    assert_eq!(take_all(&mut history, 1_000), Findings::default());
    assert_holds(history.database(), &life.story);
    assert_undone(&undo_all(&history), &life.story, 0);
}

/// SQLite would take a `-wal` file for one of a new history that has the same name.
#[test]
fn a_new_file_never_gets_a_number_that_was_used() {
    let (life, history) = long_life("number", 23);
    history.abandon();
    let path = life.folder.path();
    std::fs::copy(path.join("history-1.db-wal"), path.join("history-2.db-wal")).unwrap();
    let mut history = life.begins_again(life.story.len()).unwrap();
    assert_eq!(history.database().number(), 3);
    assert_eq!(take_all(&mut history, 1_000), Findings::default());
    assert_holds(history.database(), &life.story);
}

/// The app is killed at every step of beginning again and taking over. Whatever it leaves, nothing is
/// missing at the next opening, except the edits that were only in memory.
#[test]
fn a_kill_at_any_step_of_beginning_again_loses_nothing() {
    let (life, history) = long_life("again-killed", 5);
    let folder = history.abandon();
    let left: Arc<std::sync::Mutex<Vec<(Step, Scratch)>>> = Arc::default();
    let (path, kept) = (folder.path().to_owned(), Arc::clone(&left));
    let watched = Folder::watched(
        folder.path(),
        Arc::new(move |step| {
            let copy = left_behind(&path);
            kept.lock().unwrap().push((step.clone(), copy));
            Ok(())
        }),
    );
    let written = life.story.len();
    let watched = Life {
        scratch: Scratch::new("unused"),
        folder: watched,
        story: life.story,
    };
    let mut history = watched.begins_again(written - 3).unwrap();
    loop {
        let copy = left_behind(folder.path());
        left.lock().unwrap().push((Step::FlushNames, copy));
        if history.take_over_some(25).unwrap().is_none() {
            break;
        }
    }
    let left = std::mem::take(&mut *left.lock().unwrap());
    assert!(left.len() > 20, "{}", left.len());
    for (step, scratch) in left {
        let (mut history, findings) = History::open(&Folder::new(scratch.path()))
            .unwrap()
            .unwrap();
        assert_eq!(findings, Findings::default(), "{step:?}");
        assert_holds(history.database(), &watched.story);
        assert_eq!(check(&mut history), Ok(()), "{step:?}");
        let names = names(scratch.path());
        let aside = names
            .iter()
            .filter(|name| name.starts_with("set-aside"))
            .count();
        assert!(aside == 0 && names.len() <= 4, "{step:?} {names:?}");
        assert_undone(&undo_all(&history), &watched.story, 0);
    }
}

/// The disk refuses one step after the other. Trying again always leads to the whole history.
#[test]
fn a_refused_step_is_tried_again() {
    for refused in 0.. {
        let (life, history) = long_life("again-refused", 6);
        let path = history.abandon().path().to_owned();
        let count = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&count);
        let story = Life {
            scratch: life.scratch,
            folder: Folder::watched(
                &path,
                Arc::new(move |_| {
                    let is_refused = counted.fetch_add(1, Ordering::Relaxed) == refused;
                    if is_refused {
                        return Err(io::Error::from(io::ErrorKind::StorageFull));
                    }
                    Ok(())
                }),
            ),
            story: life.story,
        };
        let from = story.story.len() - 2;
        let begun = story
            .begins_again(from)
            .or_else(|_| story.begins_again(from));
        let mut history = begun.unwrap();
        let mut faults = 0;
        loop {
            match history.take_over_some(1_000) {
                Ok(None) => break,
                Ok(Some(taken)) => assert_eq!(taken, Findings::default()),
                Err(_) => faults += 1,
            }
            assert!(faults < 2);
        }
        assert_holds(history.database(), &story.story);
        assert_eq!(check(&mut history), Ok(()));
        // If that is refused, the file stays as it is.
        let closed = history.close();
        assert!(matches!(closed, Ok(()) | Err(Fault::Full)), "{closed:?}");
        let (history, findings) = History::open(&Folder::new(&path)).unwrap().unwrap();
        assert_eq!(findings, Findings::default());
        assert_holds(history.database(), &story.story);
        if count.load(Ordering::Relaxed) <= refused {
            assert!(refused > 10);
            return;
        }
    }
}

/// At every trouble the history begins anew, until it is known that the edits lead there. However often that was, and
/// however large the project is, nothing of that is left in the end, and undo goes through all of these places.
#[test]
fn undo_goes_through_every_place_that_the_edits_lead_to() {
    let mut project = Session::new(vec![]).project().clone();
    let long = (1..=130_000).map(|n| para(n, ParaKind::Action, ""));
    let long = Document::new_plan(PartId::from_u128(0xf1), long.collect());
    project.apply(&add_part(&long, None)).unwrap();
    let mut story = Story::of_project(3, project);
    story.goes_on(20);
    let life = Life::new("many-troubles", story);
    let mut history = life.begin();
    life.writes_all(&mut history);
    for after in life.story.edits_from(1) {
        let point = life.story.point(after, None);
        history.database_mut().put(&point).unwrap();
    }
    let begins_anew = |history: &History| {
        let points = history.database().points().unwrap();
        let starts = points.iter().filter(|(_, starts)| *starts);
        starts.map(|(after, _)| *after).collect::<Vec<u64>>()
    };
    assert!(begins_anew(&history).len() > 15);
    let (mut history, findings) = history.repair().unwrap();
    assert!(findings.lost.is_empty());
    take_all(&mut history, 1_000);
    assert_eq!(begins_anew(&history), [0]);
    assert_undone(&undo_all(&history), &life.story, 0);
}

/// A point behind a gap gets a copy of everything, which is far more than the point. A small file does not fill the disk
/// with that, however many gaps it has.
#[test]
fn a_file_with_many_gaps_grows_only_as_far_as_its_size_allows() {
    let mut random = Random(5);
    let letters = (0..1 << 20).map(|_| char::from(b'0' + random.below(64) as u8));
    let mut project = Session::new(vec![]).project().clone();
    let long = vec![para(1, ParaKind::Action, &letters.collect::<String>())];
    let long = Document::new_plan(PartId::from_u128(0xf1), long);
    project.apply(&add_part(&long, None)).unwrap();
    let mut story = Story::of_project(3, project);
    story.goes_on(300);
    let life = Life::new("many-gaps", story);
    let mut history = life.begin();
    life.writes_all(&mut history);
    let ends: Vec<u64> = life.story.edits_from(1).collect();
    put_points(history.database_mut(), &life.story, &ends);
    let path = history.database().path().to_owned();
    history.close().unwrap();
    let conn = rusqlite::Connection::open(&path).unwrap();
    let gone = conn.execute("DELETE FROM records WHERE id % 2 = 1", []);
    assert!(gone.unwrap() >= 150);
    drop(conn);
    let size = |path: &Path| std::fs::metadata(path).unwrap().len();
    let before = size(&path);
    assert!(before < 5 << 20, "{before}");

    let (mut history, findings) = life.opens().0.repair().unwrap();
    assert!(findings.lost.count() >= 150);
    take_all(&mut history, 1_000);
    let points = history.database().points().unwrap();
    let begin_anew = points.iter().filter(|(_, starts)| *starts).count();
    assert!((50..120).contains(&begin_anew), "{begin_anew}");
    // The last ones come first, because undo comes through them first.
    let starts = |points: &[(u64, bool)]| points.iter().any(|(_, starts)| *starts);
    assert!(starts(&points[points.len() - 5..]) && !starts(&points[1..20]));
    let path = history.database().path().to_owned();
    history.close().unwrap();
    let after = size(&path);
    assert!(after < (70 << 20) + 9 * before, "{after} from {before}");
}

/// Edits that were erased are not lost ones, also when the app is killed after the old file is gone.
#[test]
fn what_was_erased_is_not_called_lost_after_trouble() {
    let life = Life::new("erased-again", Story::new(18, 2).with(1, 100));
    let mut history = life.begin();
    life.writes_all(&mut history);
    let until = life.story.end(40);
    let erasure = history.start_erasing(until, &[]).unwrap();
    history.finish_erasing(erasure, &[]).unwrap();
    let path = history.abandon().path().to_owned();
    let left: Arc<std::sync::Mutex<Vec<(Step, Scratch)>>> = Arc::default();
    let (own, kept) = (path.clone(), Arc::clone(&left));
    let watch = Arc::new(move |step: &Step| {
        kept.lock().unwrap().push((step.clone(), left_behind(&own)));
        Ok(())
    });
    let life = Life {
        folder: Folder::watched(&path, watch),
        ..life
    };
    let mut history = life.begins_again(life.story.len()).unwrap();
    assert_eq!(take_all(&mut history, 17), Findings::default());
    let last = left_behind(&path);
    left.lock().unwrap().push((Step::FlushNames, last));
    for (step, scratch) in std::mem::take(&mut *left.lock().unwrap()) {
        let opened = History::open(&Folder::new(scratch.path()));
        let (mut history, findings) = opened.unwrap().unwrap();
        assert_eq!(findings, Findings::default(), "{step:?}");
        let rows = history.database().all_rows().unwrap();
        assert_eq!(rows.len() as u64, life.story.len() - until, "{step:?}");
        assert_script(history.database(), &life.story, until);
        assert_script(history.database(), &life.story, life.story.len());
        assert!(history.database().lost().is_empty());
        assert_eq!(check(&mut history), Ok(()));
        let nothing = Project::new(life.story.project(0).part(), Fields::default());
        let older = history.database().older(until, &nothing).unwrap();
        assert!(older.is_none(), "{step:?}");
    }
}

/// A damaged full copy says that it is after an edit that was erased. That is no reason to look for the edits
/// from there on, and to tell the writer that they are lost.
#[test]
fn a_wrong_number_in_a_copy_does_not_make_lost_edits_of_erased_ones() {
    for drafts in [1, 2] {
        let life = Life::new("wrong-copy", Story::new(19, drafts).with(1, 100));
        let mut history = life.begin();
        life.writes_all(&mut history);
        let until = life.story.end(40);
        let erasure = history.start_erasing(until, &[]).unwrap();
        history.finish_erasing(erasure, &[]).unwrap();
        let point = life.story.point(life.story.whole(70), Some(until));
        history.database_mut().put(&point).unwrap();
        let path = history.database().path().to_owned();
        history.close().unwrap();
        // The number is in the row and in the index. Only the row is changed.
        let mut bytes = std::fs::read(&path).unwrap();
        let number = number_of_copy(&bytes, &point.copies[0]);
        bytes[number].copy_from_slice(&[3]);
        std::fs::write(&path, bytes).unwrap();
        let (history, _) = History::open(&life.folder).unwrap().unwrap();
        let (mut history, findings) = history.repair().unwrap();
        assert!(findings.damaged.is_some());
        assert!(findings.lost.is_empty(), "{:?}", findings.lost);
        assert!(history.database().lost().is_empty());
        assert_script(history.database(), &life.story, life.story.len());
        assert_eq!(check(&mut history), Ok(()));
    }
}

/// There may be no edits at all to take over, and still files and sessions.
#[test]
fn trouble_before_the_first_edit_loses_nothing() {
    for erases in [false, true] {
        let mut story = Story::new(22, 2);
        if erases {
            story.goes_on(30);
        }
        let life = Life::new("no-edits", story);
        let mut history = life.begin();
        life.writes_all(&mut history);
        let newest = life.story.len();
        if erases {
            let erasure = history.start_erasing(newest, &[]).unwrap();
            history.finish_erasing(erasure, &[]).unwrap();
        }
        let file = known(life.story.drafts[1], 1, FileState::Finished, newest, "Salt");
        history.database_mut().add_file(&file).unwrap();
        let sitting = life.sitting();
        history.database().open_session(&sitting).unwrap();
        flush(&history);
        history.abandon();
        let beginning = Beginning {
            project: &life.project(),
            points: &[life.story.point(newest, None)],
            reach: Reach {
                edit: newest,
                file: 1,
            },
            ..Beginning::default()
        };
        let mut history = History::begin_again(&life.folder, &beginning).unwrap();
        assert_eq!(take_all(&mut history, 1_000), Findings::default());
        assert_script(history.database(), &life.story, newest);
        assert_eq!(history.database().sessions().unwrap(), [sitting]);
        let files = history.database().files_of(life.story.drafts[1], None, 9);
        assert_eq!(files.unwrap().len(), 1);
        history.close().unwrap();
        assert_eq!(life.opens().1, Findings::default());
    }
}

/// Damages the second frame of the only pack.
fn spoil_second_hundred(path: &Path) {
    let conn = rusqlite::Connection::open(path).unwrap();
    let query = "SELECT data FROM packs";
    let mut data: Vec<u8> = conn.query_row(query, [], |row| row.get(0)).unwrap();
    let start = [0x28, 0xb5, 0x2f, 0xfd];
    let second = (4..data.len())
        .find(|at| data[*at..].starts_with(&start))
        .unwrap();
    data[second + 100] ^= 1;
    let changed = conn.execute("UPDATE packs SET data = ?1", [&data]);
    assert_eq!(changed.unwrap(), 1);
}

/// Of a damaged pack every frame that is whole is taken over. What is lost is told once, and not again
/// when there is trouble for a second time.
#[test]
fn a_damaged_pack_is_taken_over_in_part_and_told_once() {
    let life = Life::new("part", Story::of(19, 1, 260));
    let mut history = life.begin();
    life.writes_all(&mut history);
    while history.database_mut().pack_some(&[], 1_000).unwrap() {}
    history.close().unwrap();
    spoil_second_hundred(&life.folder.history(1));
    let (mut history, findings) = life.opens();
    assert!(findings.damaged.is_some());
    assert_eq!(findings.lost.runs(), [(101, 200)]);
    let rows = history.database().all_rows().unwrap();
    assert_eq!(rows.len() as u64, life.story.len() - 100);
    assert_eq!(check(&mut history), Ok(()));

    history.abandon();
    let mut history = life.begins_again(life.story.len()).unwrap();
    assert_eq!(take_all(&mut history, 90), Findings::default());
    assert_eq!(history.database().lost().runs(), [(101, 200)]);
    assert_eq!(history.database().all_rows().unwrap(), rows);
    assert_eq!(check(&mut history), Ok(()));
}

/// The records of one edit can lie on both sides of where something is lost. Nothing can be done with those that are left,
/// so the whole edit is told as lost.
#[test]
fn an_edit_that_is_lost_in_part_is_lost() {
    let mut story = Story::new(19, 2);
    let parts: Vec<_> = story.project(0).versions().into_keys().collect();
    assert_eq!(parts.len(), 4, "two drafts, a plan and the project");
    // They are packed by the hundred, and the second hundred will be damaged.
    for upto in [98, 198, 260] {
        while story.len() < upto {
            story.pastes(0, "word ", false);
        }
        story.changes(&parts, &format!(":kept {upto}"));
    }
    assert_eq!((story.end(100), story.end(200)), (102, 202));
    let life = Life::new("part-of-edit", story);
    let mut history = life.begin();
    life.writes_all(&mut history);
    while history.database_mut().pack_some(&[], 1_000).unwrap() {}
    history.close().unwrap();
    spoil_second_hundred(&life.folder.history(1));
    let (mut history, findings) = life.opens();
    assert_eq!(findings.lost.runs(), [(99, 202)]);
    assert_eq!(history.database().lost(), &findings.lost);
    // The rows stay, for whoever can make something of them one day.
    let rows = history.database().all_rows().unwrap();
    assert_eq!(rows.len() as u64, life.story.len() - 100);
    assert_script(history.database(), &life.story, 98);
    assert_eq!(check(&mut history), Ok(()));
    acknowledge(&mut history);
    history.abandon();
    let mut history = life.begins_again(life.story.len()).unwrap();
    assert_eq!(take_all(&mut history, 90), Findings::default());
    assert_eq!(history.database().lost().runs(), [(99, 202)]);
    assert_eq!(check(&mut history), Ok(()));
}

/// The records at the end can vanish without a sign when no flush has been noted since. That an edit should go on is seen
/// from those that are left.
#[test]
fn an_edit_at_the_end_that_should_go_on_is_lost() {
    let mut story = Story::new(29, 2);
    let parts: Vec<_> = story.project(0).versions().into_keys().collect();
    while story.len() < 40 {
        story.pastes(0, "word ", false);
    }
    let first = story.len() + 1;
    story.changes(&parts, ":kept");
    let life = Life::new("goes-on", story);
    let mut history = life.begin();
    life.writes_all(&mut history);
    drop(history);
    let edit = &life.story.records[first as usize - 1..];
    for left in first..life.story.len() {
        // What is left of it counts for the parts that it is about, and the others are named.
        let (there, gone) = edit.split_at((left - first) as usize + 1);
        let mut then = life.story.project(first - 1).clone();
        for stored in there {
            then.apply_all(&stored.record.commands).unwrap();
        }
        let older = gone.iter().map(|stored| stored.record.part().unwrap());
        let mut older: Vec<_> = older.collect();
        older.sort_unstable();
        let copy = left_behind(life.folder.path());
        let folder = Folder::new(copy.path());
        let conn = rusqlite::Connection::open(folder.history(1)).unwrap();
        let gone = conn.execute("DELETE FROM records WHERE id > ?1", [left as i64]);
        assert_eq!(gone, Ok((life.story.len() - left) as usize));
        drop(conn);

        let (history, findings) = History::open(&folder).unwrap().unwrap();
        assert_eq!(findings, Findings::default());
        let recalled = history.recall(None, 10).unwrap().unwrap();
        assert_is(recalled.past.project(), &then, "before the repair");
        assert_eq!(recalled.bad.map(|bad| bad.id), Some(first));
        assert_eq!(recalled.older, older);
        assert!(recalled.is_damaged && recalled.is_older());

        let (mut history, findings) = history.repair().unwrap();
        assert_eq!(findings.lost.runs(), [(first, left)]);
        assert_eq!(history.database().lost(), &findings.lost);
        assert_eq!(history.database().newest(), left);
        assert_eq!(check(&mut history), Ok(()));
        let recalled = history.recall(None, 10).unwrap().unwrap();
        assert_is(recalled.past.project(), &then, "after the repair");
        assert_eq!(recalled.older, older);
    }
}

/// On Windows another program can hold on to a file, and then it keeps its name.
#[test]
fn a_file_that_cannot_be_renamed_is_taken_over_where_it_is() {
    let (life, history) = long_life("held", 16);
    let path = history.abandon().path().to_owned();
    let watch = Arc::new(|step: &Step| match step {
        Step::Rename(from, _) if from.ends_with("history-1.db") => {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        }
        _ => Ok(()),
    });
    let life = Life {
        folder: Folder::watched(&path, watch),
        ..life
    };
    let mut history = life.begins_again(life.story.len() - 3).unwrap();
    assert!(names(&path).contains(&"history-1.db-wal".to_owned()));
    assert_eq!(take_all(&mut history, 1_000), Findings::default());
    assert_holds(history.database(), &life.story);
    assert_eq!(names(&path).len(), 4);
}

/// Everything about a damaged history that has to hold after it was repaired: what is there is right, and
/// what is not there was named.
fn assert_repaired(folder: &Folder, story: &Story, has_second_copy: bool, what: &str) -> Numbers {
    let opened = History::open(folder);
    let (mut history, mut findings) = opened.unwrap().unwrap();
    // Damage to older parts is found when they are looked at.
    let checked = check(&mut history);
    if findings.damaged.is_none() && checked.is_ok() {
        assert_eq!(findings, Findings::default(), "{what}");
        assert_holds(history.database(), story);
        return Numbers::default();
    }
    if checked.is_err() {
        assert!(
            matches!(checked, Err(Fault::Damaged(_))),
            "{what} {checked:?}"
        );
        assert_eq!(findings.damaged, None, "{what}");
        (history, findings) = history.repair().unwrap();
    }
    assert!(findings.damaged.is_some(), "{what}");
    assert_eq!(findings.unfinished, None, "{what}");
    assert_eq!(check(&mut history), Ok(()), "{what}");
    let lost = findings.lost.clone();
    assert_eq!(history.database().lost(), &lost, "{what}");
    let rows = history.database().all_rows().unwrap();
    let is_gone = |id: u64| rows.binary_search_by_key(&id, |row| row.id).is_err();
    for stored in &story.records {
        // With one record of an edit the others are of no use.
        let (from, to) = stored.edit();
        let is_lost = (from..=to).any(is_gone);
        assert_eq!(is_lost, lost.holds(stored.id), "{what} {}", stored.id);
    }
    let mut rows = rows.iter().peekable();
    for stored in &story.records {
        let row = rows.next_if(|row| row.id == stored.id);
        assert!(
            row.is_none_or(|row| *row == stored.to_row().unwrap()),
            "{what}"
        );
    }
    assert_eq!(rows.next(), None);
    if has_second_copy {
        // Only what was written since that was made can be lost.
        assert!(
            lost.runs().first().is_none_or(|run| run.0 > 140),
            "{what} {lost}"
        );
    }
    let set_aside = names(folder.path())
        .iter()
        .any(|name| name.starts_with("set-aside"));
    let is_whole = lost.is_empty() && findings.lost_files.is_empty();
    assert!(
        is_whole || set_aside,
        "{what}: what was not taken over whole is kept"
    );
    // Every part that comes back is as it was once, and it is told if it is not as it was last.
    let named: Vec<_> = findings.older.iter().chain(&findings.missing).collect();
    for after in [story.len(), 200, 150, 139, 90, 70, 20] {
        let after = story.whole(after);
        let Some(mut stretch) = history.database().stretch(after, None).unwrap() else {
            assert!(!has_second_copy, "{what}");
            continue;
        };
        while history.database().fetch(&mut stretch, 100).unwrap() {}
        assert!(!stretch.is_damaged(), "{what}");
        let (past, bad) = stretch.read().unwrap();
        assert!(bad.is_none_or(|bad| lost.holds(bad.id)), "{what}");
        let whole = story.project(story.whole(bad.map_or(after, |bad| bad.id - 1)));
        let project = past.project();
        assert_eq!(project.part(), whole.part(), "{what}");
        for (part, version) in whole.versions() {
            let own = project.version_of(part);
            let is_there = own == Some(version)
                && project.document(part) == whole.document(part)
                && (part != whole.part() || project.fields() == whole.fields());
            let is_broken = lost.holds_any(1, after) || findings.lost_copies.holds_any(0, after);
            let is_told = is_broken && named.contains(&&part);
            assert!(is_there || is_told, "{what} after {after}: {part}");
            if !findings.missing.contains(&part) {
                let then = own.and_then(|own| story.when(part, own));
                let then = then.unwrap_or_else(|| panic!("{what}: {part}"));
                assert_eq!(project.document(part), then.document(part), "{what}");
            }
        }
    }
    if history.recall(None, 1).unwrap().is_some() {
        undo_all(&history);
    }
    // It is told until it was shown.
    assert_beginnings(history.database(), &lost, what);
    history.close().unwrap();
    let (mut history, again) = History::open(folder).unwrap().unwrap();
    assert_eq!(again, findings, "{what}");
    acknowledge(&mut history);
    history.close().unwrap();
    let (history, findings) = History::open(folder).unwrap().unwrap();
    assert_eq!(findings, Findings::default(), "{what}");
    assert_eq!(history.database().lost(), &lost);
    lost
}

/// Every point says whether the edits before it lead to it. Where a copy is missing nobody can go on from it.
fn assert_beginnings(database: &Database, lost: &Numbers, what: &str) {
    let is_whole = |after: u64| {
        let stretch = database.stretch(after, None);
        stretch.is_ok_and(|stretch| stretch.is_some_and(|stretch| stretch.start() == after))
    };
    // Nothing leads to the first.
    let mut is_broken = true;
    let mut before = 0;
    for (after, starts) in database.points().unwrap() {
        is_broken |= lost.holds_any(before + 1, after);
        let is_there = is_whole(after);
        if is_there {
            assert_eq!(starts, is_broken, "{what}: the point after {after}");
        }
        (before, is_broken) = (after, !is_there);
    }
}

fn spoil(path: &Path, mut change: impl FnMut(&mut Vec<u8>)) {
    let mut bytes = std::fs::read(path).unwrap();
    change(&mut bytes);
    std::fs::write(path, bytes).unwrap();
}

/// Does something for every number on several threads, because each time takes a while.
fn side_by_side<T: Send>(count: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let worker = || {
        let mut done = vec![];
        loop {
            let n = next.fetch_add(1, Ordering::Relaxed);
            if n >= count {
                return done;
            }
            done.push(work(n));
        }
    };
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..4).map(|_| scope.spawn(worker)).collect();
        let done = workers.into_iter().map(|worker| worker.join().unwrap());
        done.flatten().collect()
    })
}

/// Every page of the file in turn is lost, with a second copy and without.
#[test]
fn a_lost_page_costs_what_was_on_it() {
    let (life, history) = long_life("pages", 7);
    history.close().unwrap();
    let story = &life.story;
    let whole = std::fs::read(life.folder.history(1)).unwrap();
    let pages = whole.len() / 4_096;
    assert!((20..200).contains(&pages), "{pages}");
    let losses = side_by_side(2 * pages, |n| {
        let (page, has_second_copy) = (n / 2, n % 2 == 0);
        let scratch = left_behind(life.folder.path());
        let folder = Folder::new(scratch.path());
        if !has_second_copy {
            std::fs::remove_file(folder.second_copy()).unwrap();
        }
        spoil(&folder.history(1), |bytes| {
            let bytes = &mut bytes[page * 4_096..][..4_096];
            for byte in bytes {
                let garbled = byte.wrapping_mul(31) ^ 0x5a;
                *byte = if page % 2 == 0 { 0 } else { garbled };
            }
        });
        let what = format!("page {page}, second copy {has_second_copy}");
        let lost = assert_repaired(&folder, story, has_second_copy, &what);
        (page, has_second_copy, lost)
    });
    let count = story.len();
    let sum = |which: &dyn Fn(usize, bool) -> bool| -> u64 {
        let losses = losses.iter().filter(|(page, copy, _)| which(*page, *copy));
        losses.map(|(_, _, lost)| lost.count()).sum()
    };
    let first = sum(&|page, has_copy| page == 0 && !has_copy);
    assert_eq!(first, count, "the first page tells where everything is");
    // Every record is on one of the pages with rows, and not on those that lead to others. So all of these together
    // have cost each of them once, and none for nothing. Only one whose edit is on two pages is lost with both.
    let is_leaf = |page: usize| page > 0 && whole[page * 4_096] == 13;
    for stored in &story.records {
        let costs = losses
            .iter()
            .filter(|(page, has_copy, lost)| is_leaf(*page) && !has_copy && lost.holds(stored.id));
        let (from, to) = stored.edit();
        let costs = costs.count() as u64;
        assert!(
            (1..=1 + to - from).contains(&costs),
            "{}: {costs}",
            stored.id
        );
    }
    let with_copy = sum(&|_, has_copy| has_copy);
    assert!(with_copy < 3 * count, "{with_copy}");
}

/// Every second page with rows is lost, so that each of them has to be passed over for itself. With a million edits
/// and optimisation that took six seconds.
#[test]
fn half_of_all_pages_can_be_lost_and_opening_is_still_quick() {
    side_by_side(2, |n| {
        let is_packed = n == 0;
        let mut life = Life::new("many-pages", Story::new(33, 1));
        let mut history = life.begin();
        life.story.goes_on(10_000);
        life.writes_all(&mut history);
        while is_packed && history.database_mut().pack_some(&[], 200).unwrap() {}
        flush(&history);
        history.close().unwrap();
        let (mut leaves, mut damaged) = (0, 0);
        spoil(&life.folder.history(1), |bytes| {
            for page in bytes.chunks_mut(4_096).skip(1) {
                leaves += usize::from(page[0] == 13);
                if page[0] == 13 && leaves % 2 == 0 {
                    page.fill(0x5a);
                    damaged += 1;
                }
            }
        });
        assert!(damaged > if is_packed { 5 } else { 500 }, "{damaged}");
        let what = format!("{damaged} pages, packed {is_packed}");
        let begun = Instant::now();
        let lost = assert_repaired(&life.folder, &life.story, false, &what).count();
        let took = begun.elapsed();
        println!("{what}: {took:.0?}");
        // It takes a second.
        assert!(took < Duration::from_secs(20), "{what}: {took:?}");
        let half = life.story.len() / 2;
        assert!((half / 2..half * 3 / 2).contains(&lost), "{what}: {lost}");
    });
}

/// A thousand edits that are packed lie on many pages. When one of those is lost, what is on the pages before
/// it comes back.
#[test]
fn a_lost_page_of_a_pack_costs_what_comes_after_it() {
    let mut life = Life::new("pack-pages", Story::new(21, 1));
    let mut history = life.begin();
    life.story.goes_on(1_000);
    life.writes_all(&mut history);
    let newest = life.story.len();
    while history.database_mut().pack_some(&[], 2_000).unwrap() {}
    flush(&history);
    history.close().unwrap();
    let whole = std::fs::read(life.folder.history(1)).unwrap();
    let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
    let packed = "SELECT data FROM packs WHERE last_id - first_id > 900";
    let data: Vec<u8> = conn.query_row(packed, [], |row| row.get(0)).unwrap();
    drop(conn);
    // Where in the pack the page begins, after the number of the next page.
    let place = |page: usize| {
        let start = &whole[page * 4_096 + 4..][..64];
        data.windows(64).position(|bytes| bytes == start)
    };
    let mut pages: Vec<(usize, usize)> = (0..whole.len() / 4_096)
        .filter_map(|page| Some((place(page)?, page)))
        .collect();
    pages.sort_unstable();
    assert!(pages.len() > 5, "{pages:?}");
    for (before, page) in pages {
        for byte in [0, 0x5a] {
            let scratch = left_behind(life.folder.path());
            let folder = Folder::new(scratch.path());
            spoil(&folder.history(1), |bytes| {
                bytes[page * 4_096..][..4_096].fill(byte);
            });
            let what = format!(
                "page {page} of {byte}, {before} of {} before it",
                data.len()
            );
            let lost = assert_repaired(&folder, &life.story, false, &what);
            let [(first, last)] = lost.runs() else {
                panic!("{what}: {lost}");
            };
            assert_eq!(*last, newest, "{what}");
            // They are packed by the hundred, and not every hundred is as long as the others.
            let kept = newest * before as u64 / data.len() as u64;
            assert!(first + 250 > kept, "{what}: {lost}");
        }
    }
}

/// Single bytes change anywhere in the file. SQLite itself finds only few of them.
#[test]
fn a_changed_byte_anywhere_is_noticed_or_means_nothing() {
    let (life, history) = long_life("bytes", 8);
    history.close().unwrap();
    let size = std::fs::metadata(life.folder.history(1)).unwrap().len() as usize;
    side_by_side(150 * times() as usize, |round| {
        let mut random = Random(round as u64);
        let scratch = left_behind(life.folder.path());
        let folder = Folder::new(scratch.path());
        // The number of the format is in the bytes 60 to 63. If those are damaged, the file is taken for one
        // of a newer app, and nothing is done to it.
        let at = loop {
            let at = random.below(if round % 10 == 0 { 100 } else { size });
            if !(60..64).contains(&at) {
                break at;
            }
        };
        let change = 1 << random.below(8);
        spoil(&folder.history(1), |bytes| bytes[at] ^= change);
        let what = format!("byte {at} ^ {change}");
        assert_repaired(&folder, &life.story, true, &what);
    });
}

/// The names of the tables are only text on the first page. One that is damaged hides that table and no
/// other.
#[test]
fn a_table_that_is_gone_costs_only_that_table() {
    let (life, history) = long_life("tables", 20);
    let packed = history.database().packed().unwrap();
    history.close().unwrap();
    let tables = [
        "meta", "sessions", "records", "packs", "points", "copies", "files",
    ];
    for table in tables {
        for has_second_copy in [true, false] {
            let scratch = left_behind(life.folder.path());
            let folder = Folder::new(scratch.path());
            if !has_second_copy {
                std::fs::remove_file(folder.second_copy()).unwrap();
            }
            let conn = rusqlite::Connection::open(folder.history(1)).unwrap();
            let change = format!("ALTER TABLE {table} RENAME TO gone");
            conn.execute_batch(&change).unwrap();
            drop(conn);
            let lost = assert_repaired(&folder, &life.story, has_second_copy, table);
            // The pack can end in the middle of an edit.
            let expected = match (table, has_second_copy) {
                ("records", _) => life.story.whole(packed) + 1..=life.story.len(),
                ("packs", false) => 1..=life.story.end(packed),
                _ => 0..=0,
            };
            let mut numbers = Numbers::default();
            if *expected.end() > 0 {
                numbers.add(*expected.start(), *expected.end());
            }
            assert_eq!(lost, numbers, "{table}, second copy {has_second_copy}");
        }
    }
}

/// Trouble with the file, and then it turns out that some of the old one cannot be read.
#[test]
fn what_is_damaged_in_the_old_file_comes_from_the_second_copy() {
    for has_second_copy in [true, false] {
        let (life, history) = long_life("both", 10);
        let [_, second, _] = points_of(&history);
        history.close().unwrap();
        let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
        let query = "SELECT last_id FROM packs WHERE first_id = 1";
        let first_pack: u32 = conn.query_row(query, [], |row| row.get(0)).unwrap();
        // The frames of the first pack, a full copy, rows about files, and one of the edits since.
        conn.execute_batch(&format!(
            "UPDATE packs SET data = zeroblob(500) WHERE first_id = 1;
             UPDATE copies SET at_ms = 1 WHERE after_id = {second};
             UPDATE files SET size = 0 WHERE id IN (2, 5);
             UPDATE records SET seq = 999 WHERE id = 200;",
        ))
        .unwrap();
        drop(conn);
        if !has_second_copy {
            std::fs::remove_file(life.folder.second_copy()).unwrap();
        }
        let mut history = life.begins_again(life.story.len()).unwrap();
        let Findings {
            lost, lost_files, ..
        } = take_all(&mut history, 33);
        assert_eq!(lost_files.count(), if has_second_copy { 1 } else { 2 });
        // With one record of an edit the others are of no use.
        let mut expected = Numbers::default();
        let (from, to) = life.story.records[199].edit();
        expected.add(from, to);
        if !has_second_copy {
            expected.add(1, life.story.end(u64::from(first_pack)));
        }
        assert_eq!(lost, expected);
        assert_eq!(history.database().lost(), &lost);
        let aside = |name: &String| name.starts_with("set-aside");
        assert!(names(life.folder.path()).iter().any(aside), "it is kept");
        assert_eq!(check(&mut history), Ok(()));
        // Undo ends behind the gap, where the new file began.
        let newest = life.story.len();
        assert_script(history.database(), &life.story, newest);
        let begun = life.story.whole(newest - 1);
        assert_undone(&undo_all(&history), &life.story, begun);
        // One of the two files was known when the second copy was made.
        let files = history.database().files_of(life.story.drafts[1], None, 10);
        let ids: Vec<u64> = files.unwrap().iter().map(|row| row.id).collect();
        assert_eq!(
            ids,
            if has_second_copy {
                &[6, 4, 2][..]
            } else {
                &[6, 4]
            }
        );
    }
}

/// The first full copies are gone, and nothing leads to the project of that time any more. The edits are
/// taken over all the same.
#[test]
fn edits_without_their_full_copy_are_taken_over() {
    let (life, history) = long_life("no-first", 13);
    let [_, second, third] = points_of(&history);
    let documents = life.story.project(second).documents().count() as i64;
    history.close().unwrap();
    std::fs::remove_file(life.folder.second_copy()).unwrap();
    let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
    let query = "SELECT count(*) FROM copies WHERE after_id = ?1";
    let copied = |after: u64| conn.query_row(query, [after as i64], |row| row.get::<_, i64>(0));
    assert_eq!(copied(second), Ok(documents), "all of them have changed");
    let change = "UPDATE copies SET after_id = 5 WHERE after_id = 0";
    assert_eq!(conn.execute(change, []).unwrap(), 3);

    drop(conn);
    let (history, _) = life.opens();
    let (mut history, findings) = history.repair().unwrap();
    assert!(findings.lost.is_empty(), "{}", findings.lost);
    assert_eq!(
        history.database().all_rows().unwrap().len() as u64,
        life.story.len()
    );
    for after in [second, second + 4, third, 200, life.story.len()] {
        assert_script(history.database(), &life.story, after);
    }
    let before = history.database().stretch(second - 1, None).unwrap();
    assert!(before.is_none());
    // The first point that is left is where the history begins now.
    let (past, _) = read(history.database(), life.story.whole(second + 9));
    assert!(!ecrit_core::Session::resume(past).wants_older());
    assert_undone(&undo_all(&history), &life.story, second);
    assert_eq!(check(&mut history), Ok(()));
}

/// Only rows about files are lost. That is told too, and the old file is kept.
#[test]
fn a_lost_row_about_a_file_is_told() {
    let (life, history) = long_life("lost-file", 17);
    history.close().unwrap();
    std::fs::remove_file(life.folder.second_copy()).unwrap();
    let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
    conn.execute_batch("UPDATE files SET size = 0 WHERE id IN (3, 6)")
        .unwrap();
    drop(conn);
    // The last one was just written, so it is looked at when the file is opened.
    let (mut history, findings) = life.opens();
    assert!(findings.damaged.is_some());
    assert!(findings.lost.is_empty());
    assert_eq!(findings.lost_files.runs(), [(3, 3), (6, 6)]);
    flush(&history);
    acknowledge(&mut history);
    history.close().unwrap();
    let (mut history, findings) = life.opens();
    assert_eq!(findings, Findings::default());
    let aside = |name: &String| name.starts_with("set-aside");
    assert!(names(life.folder.path()).iter().any(aside));
    assert_holds(history.database(), &life.story);
    assert_eq!(check(&mut history), Ok(()));
}

/// The files that were set aside, without what belongs to them.
fn set_aside(folder: &Folder) -> Vec<String> {
    let mut names = names(folder.path());
    names.retain(|name| name.starts_with("set-aside") && name.ends_with(".db"));
    names
}

/// The edits of a draft lead nowhere without the full copy that they begin from. Nothing else is missing, and
/// still the script is gone. Perhaps somebody can read it from the old file one day.
#[test]
fn a_full_copy_that_is_lost_is_told_and_its_file_stays() {
    let life = Life::new("only-copy", Story::of(31, 1, 60));
    let mut history = life.begin();
    life.writes_all(&mut history);
    history.close().unwrap();
    let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
    let change = "UPDATE copies SET data = CAST('X' || substr(data, 2) AS BLOB)";
    assert_eq!(conn.execute(change, []).unwrap(), 1);
    drop(conn);
    // It is seen when the project is read.
    let (history, findings) = life.opens();
    assert_eq!(findings, Findings::default());
    // Nothing leads to the script. Nobody could write without one, so there is an empty one that says so.
    let is_empty = |history: &History| {
        let recalled = history.recall(None, 1).unwrap().unwrap();
        assert_eq!(recalled.missing, life.story.drafts);
        assert!(recalled.is_damaged && recalled.older.is_empty());
        let paras = recalled.past.document().paragraphs();
        paras.len() == 1 && paras[0].text.is_empty()
    };
    assert!(is_empty(&history));
    let (mut history, findings) = history.repair().unwrap();
    assert!(is_empty(&history));
    assert!(findings.damaged.is_some() && findings.lost.is_empty());
    let copies = &findings.lost_copies.copies;
    assert_eq!(copies[&life.story.drafts[0]].runs(), [(0, 0)]);
    assert_eq!(findings.lost_copies.count(), 1);
    let kept = set_aside(&life.folder);
    assert_eq!(kept.len(), 1);
    // It is not told again when there is trouble later.
    acknowledge(&mut history);
    history.abandon();
    let mut history = life.begins_again(life.story.len()).unwrap();
    assert_eq!(take_all(&mut history, 1_000), Findings::default());
    history.close().unwrap();
    assert_eq!(life.opens().1, Findings::default());
    assert_eq!(set_aside(&life.folder), kept);
}

/// Whatever goes wrong later, and however often, the only file that holds what could not be read is not
/// removed.
#[test]
fn a_file_with_something_that_could_not_be_read_stays_for_good() {
    for (change, loses) in [
        // Every edit in it can still be read.
        ("UPDATE packs SET last_ms = 1", false),
        ("UPDATE packs SET data = zeroblob(500)", true),
        ("UPDATE sessions SET app = 'x'", false),
        ("UPDATE files SET size = 0", true),
        ("UPDATE meta SET crc = 1 WHERE key = 'project'", false),
        ("DROP TABLE files", true),
    ] {
        let life = Life::new("stays", Story::of(9, 1, 260));
        let mut history = life.begin();
        history.database().open_session(&life.sitting()).unwrap();
        life.writes_all(&mut history);
        let file = known(life.story.drafts[0], 1, FileState::Read, 260, "Salt");
        history.database_mut().add_file(&file).unwrap();
        while history.database_mut().pack_some(&[], 1_000).unwrap() {}
        history.close().unwrap();
        let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
        let changed = conn.execute(change, []).unwrap();
        assert!(changed > 0 || change.starts_with("DROP"), "{change}");
        drop(conn);
        // Some of it is only seen when all of the file is looked through.
        let (mut history, findings) = life.opens().0.repair().unwrap();
        let is_lost = !findings.lost.is_empty() || !findings.lost_files.is_empty();
        assert_eq!(is_lost, loses, "{change}: {findings:?}");
        let kept = set_aside(&life.folder);
        assert!(!kept.is_empty(), "{change}");
        acknowledge(&mut history);
        for _ in 0..3 {
            history.abandon();
            history = life.begins_again(life.story.len()).unwrap();
            assert_eq!(take_all(&mut history, 90), Findings::default(), "{change}");
            assert_eq!(set_aside(&life.folder), kept, "{change}");
        }
        history.close().unwrap();
        let (mut history, findings) = life.opens();
        assert_eq!(findings, Findings::default(), "{change}");
        assert_eq!(set_aside(&life.folder), kept, "{change}");
        // Whoever erases wants it gone.
        let erasure = history.start_erasing(200, &[]).unwrap();
        history.finish_erasing(erasure, &[]).unwrap();
        assert_eq!(set_aside(&life.folder), Vec::<String>::new(), "{change}");
    }
}

/// Taking over consists of many steps, and what one of them finds, the others do not see. The app can be
/// killed after each, and it can have shown some of it before.
#[test]
fn a_kill_between_two_steps_of_taking_over_hides_nothing() {
    let (life, history) = long_life("portions", 33);
    history.close().unwrap();
    std::fs::remove_file(life.folder.second_copy()).unwrap();
    let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
    let mut copies = 0;
    for change in [
        "UPDATE packs SET data = zeroblob(9)
         WHERE first_id = (SELECT first_id FROM packs ORDER BY last_id - first_id DESC LIMIT 1)",
        "DELETE FROM records WHERE id IN (150, 190)",
        "UPDATE files SET size = 0 WHERE id = 3",
        "UPDATE copies SET at_ms = 1
         WHERE after_id = (SELECT min(after_id) FROM copies WHERE after_id > 0)",
    ] {
        copies = conn.execute(change, []).unwrap();
        assert!(copies > 0, "{change}");
    }
    drop(conn);
    let mut history = life.begins_again(life.story.len()).unwrap();
    let mut left = vec![];
    let mut found = Findings::default();
    loop {
        left.push((left_behind(life.folder.path()), found.clone()));
        let Some(new) = history.take_over_some(15).unwrap() else {
            break;
        };
        found.damaged = found.damaged.or(new.damaged);
        found.lost.add_all(&new.lost);
        found.lost_files.add_all(&new.lost_files);
        found.lost_copies.add_all(&new.lost_copies);
    }
    assert!(left.len() > 10, "{}", left.len());
    assert!(
        found.lost.count() > 12 && found.lost.holds(150) && found.lost.holds(190),
        "{found:?}"
    );
    assert_eq!(found.lost_files.runs(), [(3, 3)]);
    assert_eq!(found.lost_copies.count(), copies as u64);
    assert_eq!(found.lost_copies.copies.len(), copies);
    assert!(found.damaged.is_some());
    for (n, (scratch, before)) in left.iter().enumerate() {
        let folder = Folder::new(scratch.path());
        for was_shown in [false, true] {
            let shown = left_behind(scratch.path());
            let folder = Folder::new(shown.path());
            if was_shown {
                let mut database = Database::open(&folder.history(2), 2).unwrap();
                database.set_found(&Findings::default()).unwrap();
                database.close().unwrap();
            }
            let (mut history, findings) = History::open(&folder).unwrap().unwrap();
            let shown = if was_shown {
                before
            } else {
                &Findings::default()
            };
            let what = format!("step {n}, {was_shown}");
            assert_eq!(findings.lost, found.lost.without(&shown.lost), "{what}");
            let files = found.lost_files.without(&shown.lost_files);
            assert_eq!(findings.lost_files, files, "{what}");
            let copies = found.lost_copies.without(&shown.lost_copies);
            assert_eq!(findings.lost_copies, copies, "{what}");
            assert!(was_shown || findings.damaged == found.damaged, "{what}");
            assert_eq!(history.database().lost(), &found.lost, "{what}");
            assert_eq!(set_aside(&folder).len(), 1, "{what}");
            assert_eq!(check(&mut history), Ok(()), "{what}");
        }
        assert!(folder.history(2).exists());
    }
    // Nobody can read any more what was not shown yet. Then all is told that is known to be lost.
    history.close().unwrap();
    let conn = rusqlite::Connection::open(life.folder.history(2)).unwrap();
    let change = "UPDATE meta SET value = 'x' WHERE key = 'found'";
    assert_eq!(conn.execute(change, []), Ok(1));
    drop(conn);
    let (history, again) = life.opens();
    assert_eq!(history.database().number(), 3);
    assert_eq!(again.lost, found.lost);
    assert_eq!(again.lost_files, found.lost_files);
    assert_eq!(again.lost_copies, found.lost_copies);
}

/// The history is gone, and the second copy is all that there is of it. When something in that cannot be read,
/// the next second copy must not take its place.
#[test]
fn a_damaged_second_copy_that_is_the_only_file_stays_too() {
    let (life, history) = long_life("only-second", 38);
    history.close().unwrap();
    std::fs::remove_file(life.folder.history(1)).unwrap();
    let conn = rusqlite::Connection::open(life.folder.second_copy()).unwrap();
    let change = "UPDATE packs SET data = zeroblob(500) WHERE first_id > 80";
    assert!(conn.execute(change, []).unwrap() > 0);
    drop(conn);
    let is_kept = |folder: &Folder| {
        let mut data = set_aside(folder).into_iter().map(|name| {
            let conn = rusqlite::Connection::open(folder.path().join(name)).unwrap();
            let query = "SELECT count(*) FROM packs WHERE data = zeroblob(500)";
            conn.query_row(query, [], |row| row.get::<_, u32>(0))
                .unwrap()
        });
        data.any(|damaged| damaged > 0)
    };
    // The app can be killed at any step of it.
    let left: Arc<std::sync::Mutex<Vec<(Step, Scratch)>>> = Arc::default();
    let (own, kept) = (life.folder.path().to_owned(), Arc::clone(&left));
    let watch = Arc::new(move |step: &Step| {
        kept.lock().unwrap().push((step.clone(), left_behind(&own)));
        Ok(())
    });
    let opened = History::open(&Folder::watched(life.folder.path(), watch));
    let (mut history, findings) = opened.unwrap().unwrap();
    assert!(findings.damaged.is_some() && !findings.lost.is_empty());
    history.second_copy(&calm()).unwrap();
    history.close().unwrap();
    assert!(is_kept(&life.folder));
    let left = std::mem::take(&mut *left.lock().unwrap());
    assert!(left.len() > 8, "{}", left.len());
    for (step, scratch) in left {
        let folder = Folder::new(scratch.path());
        let (mut history, again) = History::open(&folder).unwrap().unwrap();
        assert_eq!(again.lost, findings.lost, "{step:?}");
        history.second_copy(&calm()).unwrap();
        history.abandon();
        assert!(is_kept(&folder), "{step:?}");
    }
}

/// The findings are written before anything is taken away. If the page for them is damaged in a way that only
/// writing notices, the history is repaired like any other.
#[test]
fn a_page_that_cannot_be_written_does_not_keep_the_history_shut() {
    let life = Life::new("no-writing", Story::of(39, 1, 60));
    let mut history = life.begin();
    life.writes_all(&mut history);
    history.close().unwrap();
    std::fs::remove_file(life.folder.mark()).unwrap();
    let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
    let query = "SELECT rootpage FROM sqlite_schema WHERE name = 'meta'";
    let page: u32 = conn.query_row(query, [], |row| row.get(0)).unwrap();
    drop(conn);
    // Where the first free part of the page begins: inside its last bytes, where none can be.
    spoil(&life.folder.history(1), |bytes| {
        bytes[(page as usize - 1) * 4_096 + 1..][..2].copy_from_slice(&[0x0f, 0xff]);
    });
    let (mut history, findings) = life.opens();
    assert_eq!(history.database().number(), 2);
    assert!(findings.damaged.is_some() && findings.is_mark_lost);
    assert_holds(history.database(), &life.story);
    assert_eq!(check(&mut history), Ok(()));
}

/// A table of full copies that has lost its index, as only another program can leave it.
#[test]
fn a_table_without_its_index_can_still_be_read() {
    let life = Life::new("no-index", Story::of(40, 1, 60));
    let mut history = life.begin();
    life.writes_all(&mut history);
    history.close().unwrap();
    std::fs::remove_file(life.folder.mark()).unwrap();
    let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
    conn.execute_batch(
        "ALTER TABLE copies RENAME TO old;
         CREATE TABLE copies(part TEXT, after_id INTEGER, version INTEGER, at_ms INTEGER, data BLOB,
           crc INTEGER);
         INSERT INTO copies SELECT * FROM old;
         DROP TABLE old;",
    )
    .unwrap();
    drop(conn);
    let (mut history, findings) = life.opens();
    assert!(findings.damaged.is_some());
    assert!(findings.lost.is_empty() && findings.lost_copies.is_empty());
    assert_holds(history.database(), &life.story);
    assert_eq!(check(&mut history), Ok(()));
}

const REPAIRS: &str = "ECRIT_REPAIRS_HISTORY";

/// Not a test of its own: the other process of the one below. It repairs a history, and once more after
/// trouble in small steps, and says before each what it is about to do.
#[test]
fn a_process_that_repairs_a_history() {
    let Some(path) = std::env::var_os(REPAIRS) else {
        return;
    };
    let says = |_: &Step| {
        println!("step");
        Ok(())
    };
    let folder = Folder::watched(Path::new(&path), Arc::new(says));
    let (history, found) = History::open(&folder).unwrap().unwrap();
    let reach = history.database().reach();
    history.abandon();
    let beginning = Beginning {
        reach,
        found,
        ..Beginning::default()
    };
    let mut history = History::begin_again(&folder, &beginning).unwrap();
    while history.take_over_some(20).unwrap().is_some() {
        println!("step");
    }
    println!("done");
}

/// A process is really killed, at any moment of a repair and of the one after it.
#[test]
fn a_repair_that_is_killed_is_told_all_the_same() {
    use std::io::BufRead;
    let life = Life::new("repair-kills", Story::of(37, 2, 250));
    let mut history = life.begin();
    life.writes(&mut history, 300);
    while history.database_mut().pack_some(&[], 100).unwrap() {}
    let point = life.story.point(300, Some(0));
    history.database_mut().put(&point).unwrap();
    life.writes_all(&mut history);
    history.close().unwrap();
    let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
    for change in [
        "UPDATE packs SET data = zeroblob(500) WHERE first_id = 101",
        "UPDATE points SET at_ms = 1 WHERE after_id = 300",
    ] {
        assert_eq!(conn.execute(change, []).unwrap(), 1, "{change}");
    }
    drop(conn);
    let repairs = |path: &Path, scratch: &Scratch| {
        let program = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "a_process_that_repairs_a_history", "--nocapture"])
            .env(REPAIRS, path)
            .env("ECRIT_TEST_DISK", scratch.path())
            .stdout(std::process::Stdio::piped())
            .spawn();
        let mut program = program.unwrap();
        let said = std::io::BufReader::new(program.stdout.take().unwrap()).lines();
        let steps = said
            .map(Result::unwrap)
            .filter(|line| line.ends_with("step"));
        (program, steps)
    };
    let own = Scratch::new("repairs");
    let whole = left_behind(life.folder.path());
    let (mut program, steps) = repairs(whole.path(), &own);
    let steps = steps.count();
    assert!(program.wait().unwrap().success());
    assert!(steps > 40, "{steps}");
    let newest = life.story.len();
    let kills = 40 * times() as usize;
    let mut random = Random(5);
    for kill in 0..kills {
        let left = left_behind(life.folder.path());
        let (mut program, mut said) = repairs(left.path(), &own);
        let step = steps * kill / kills;
        assert!(said.nth(step).is_some(), "{step}");
        std::thread::sleep(Duration::from_micros(random.below(1_500) as u64));
        program.kill().unwrap();
        program.wait().unwrap();

        let folder = Folder::new(left.path());
        let (mut history, findings) = History::open(&folder).unwrap().unwrap();
        assert!(findings.damaged.is_some(), "killed at step {step}");
        assert_eq!(findings.lost.runs(), [(101, 200)], "killed at step {step}");
        assert_eq!(findings.lost_copies.points.runs(), [(300, 300)]);
        assert_eq!(findings.lost_copies.count(), 1);
        assert_eq!(history.database().lost(), &findings.lost);
        let rows = history.database().all_rows().unwrap();
        let numbers: Vec<u64> = rows.iter().map(|row| row.id).collect();
        assert!(numbers.into_iter().eq((1..=100).chain(201..=newest)));
        assert!(!set_aside(&folder).is_empty(), "killed at step {step}");
        assert_eq!(check(&mut history), Ok(()), "killed at step {step}");
    }
}

/// A new file with this number that is whole and has not got its name yet. It is all in its `-wal` file, and nothing
/// has come over yet.
fn unfinished(life: &Life, number: u32) -> std::path::PathBuf {
    let new = life.folder.history(number).with_extension("db.new");
    let database = Database::create(&new, number, "", Made::Trouble, Some(number - 1)).unwrap();
    database.abandon();
    let conn = rusqlite::Connection::open(&new).unwrap();
    let stays = DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE;
    conn.set_db_config(stays, true).unwrap();
    let before = (life.story.len() + 1).to_string();
    let crc = checksum(&[b"takes_over", before.as_bytes()]);
    let add = "INSERT INTO meta (key, value, crc) VALUES ('takes_over', ?1, ?2)";
    conn.execute(add, (&before, crc)).unwrap();
    new
}

/// One of ours was used after it and then set aside. So it was left over, and is not used any more.
#[test]
fn a_new_file_that_was_left_over_is_not_used() {
    let life = Life::new("left-over", Story::of(40, 1, 90));
    let mut history = life.begin();
    life.writes_all(&mut history);
    history.close().unwrap();
    let aside = "set-aside-20260101T000000Z-history-1.db";
    std::fs::rename(life.folder.history(1), life.folder.path().join(aside)).unwrap();
    unfinished(&life, 1);

    let (mut history, findings) = life.opens();
    assert_eq!(findings.damaged.as_deref(), Some("The file is gone."));
    assert!(findings.lost.is_empty(), "{findings:?}");
    assert_eq!(history.database().number(), 2);
    assert_eq!(history.database().all_rows().unwrap().len(), 90);
    assert_eq!(check(&mut history), Ok(()));
    history.close().unwrap();
    // What was left over goes with the next opening.
    life.opens().0.close().unwrap();
    let names = names(life.folder.path());
    assert!(!names.iter().any(|name| name.contains(".new")), "{names:?}");
}

/// A repair can be killed when all of the new file is still in its `-wal` file. It is used with that. And if the
/// `-wal` file is gone, the damaged history is still ours.
#[test]
fn a_new_file_that_is_all_in_its_wal_file_is_used() {
    for has_wal in [true, false] {
        let life = Life::new("all-in-wal", Story::of(38, 1, 90));
        let mut history = life.begin();
        life.writes_all(&mut history);
        history.close().unwrap();
        let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
        let change = "UPDATE records SET at_ms = 1 WHERE id = 40";
        assert_eq!(conn.execute(change, []).unwrap(), 1);
        drop(conn);
        let (path, new) = (life.folder.history(2), unfinished(&life, 2));
        let wal = life.folder.path().join("history-2.db.new-wal");
        assert!(std::fs::metadata(&wal).unwrap().len() > 4_096);
        assert_eq!(std::fs::metadata(&new).unwrap().len(), 4_096);
        if !has_wal {
            std::fs::remove_file(&wal).unwrap();
            std::fs::rename(&new, &path).unwrap();
        }

        let (mut history, findings) = life.opens();
        assert_eq!(findings.lost.runs(), [(40, 40)], "{findings:?}");
        let number = if has_wal { 2 } else { 3 };
        assert_eq!(history.database().number(), number);
        let rows = history.database().all_rows().unwrap();
        let numbers: Vec<u64> = rows.iter().map(|row| row.id).collect();
        assert!(numbers.into_iter().eq((1..40).chain(41..=life.story.len())));
        let aside = set_aside(&life.folder);
        assert!(
            !aside.iter().any(|name| name.contains("other")),
            "{aside:?}"
        );
        assert_eq!(check(&mut history), Ok(()));
    }
}

/// Twice there was trouble, and nothing has come over yet. The file in the middle is gone, so nothing says any more
/// that the first one is ours. It is not called another history because of that, and all of it is read back.
#[test]
fn the_first_of_three_files_is_ours_without_the_second() {
    let life = Life::new("no-middle", Story::of(39, 1, 90));
    let mut history = life.begin();
    life.writes(&mut history, 80);
    let reach = history.database().reach();
    history.close().unwrap();
    for until in [0, 90] {
        let beginning = Beginning {
            reach,
            ..Beginning::default()
        };
        let mut next = History::begin_again(&life.folder, &beginning).unwrap();
        life.writes(&mut next, until);
        next.close().unwrap();
    }
    let aside = set_aside(&life.folder);
    let [first, second] = &aside[..] else {
        panic!("{aside:?}");
    };
    assert!(second.ends_with("history-2.db"), "{aside:?}");
    let first = life.folder.path().join(first);
    std::fs::remove_file(life.folder.path().join(second)).unwrap();
    std::fs::rename(first, life.folder.history(1)).unwrap();

    let (mut history, findings) = life.opens();
    assert_eq!(history.database().number(), 3);
    let later = take_all(&mut history, 1_000);
    for found in [findings, later] {
        assert!(
            found.lost.is_empty() && found.damaged.is_none(),
            "{found:?}"
        );
    }
    assert_eq!(history.database().all_rows().unwrap().len(), 90);
    assert_eq!(check(&mut history), Ok(()));
}

/// Without the mark nobody knows where a damaged history ended. So the old file is kept, also when nothing
/// seems to be missing.
#[test]
fn a_damaged_history_without_its_mark_is_kept() {
    let (life, history) = long_life("no-mark", 21);
    history.close().unwrap();
    std::fs::remove_file(life.folder.mark()).unwrap();
    let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
    let last = "(SELECT max(after_id) FROM points)";
    let change = format!("UPDATE points SET at_ms = 1 WHERE after_id = {last}");
    assert!(conn.execute(&change, []).unwrap() > 0);
    drop(conn);
    // Nor may that be forgotten when the app is killed on the way.
    let left: Arc<std::sync::Mutex<Vec<(Step, Scratch)>>> = Arc::default();
    let (own, kept) = (life.folder.path().to_owned(), Arc::clone(&left));
    let watch = Arc::new(move |step: &Step| {
        kept.lock().unwrap().push((step.clone(), left_behind(&own)));
        Ok(())
    });
    let opened = History::open(&Folder::watched(life.folder.path(), watch));
    let (history, findings) = opened.unwrap().unwrap();
    assert!(findings.damaged.is_some() && findings.is_mark_lost);
    assert!(findings.lost.is_empty() && findings.lost_files.is_empty());
    assert_holds(history.database(), &life.story);
    // The other one is what was the second copy.
    assert_eq!(set_aside(&life.folder).len(), 2);
    drop(history);
    let left = std::mem::take(&mut *left.lock().unwrap());
    assert!(left.len() > 8, "{}", left.len());
    for (step, scratch) in left {
        let folder = Folder::new(scratch.path());
        let (_, findings) = History::open(&folder).unwrap().unwrap();
        assert!(findings.damaged.is_some(), "{step:?}");
        assert!(findings.is_mark_lost, "{step:?}");
        assert_eq!(set_aside(&folder).len(), 2, "{step:?}");
    }
}

/// Behind a gap there may be edits of a later format. This version cannot tell whether they lead to the
/// next full copy, so it does not say that they do not.
#[test]
fn what_a_later_version_wrote_is_not_judged() {
    let life = Life::new("later", Story::of(24, 1, 20));
    let newest = life.story.len();
    let mut history = life.begin();
    life.writes_all(&mut history);
    let mut lost = Numbers::default();
    lost.add(newest + 1, newest + 1);
    history.database_mut().add_lost(&lost).unwrap();
    let path = history.database().path().to_owned();
    history.close().unwrap();
    let draft = life.story.drafts[0];
    let version = life.story.script(0, newest).version();
    write_later_row(&path, newest + 2, draft, version);
    let (mut history, _) = life.opens();
    let mut point = life.story.point(newest, Some(0));
    point.row.after = newest + 2;
    point
        .copies
        .iter_mut()
        .for_each(|copy| copy.after = newest + 2);
    history.database_mut().put(&point).unwrap();
    history.abandon();
    let beginning = Beginning {
        reach: Reach {
            edit: newest + 2,
            file: 0,
        },
        ..Beginning::default()
    };
    let mut history = History::begin_again(&life.folder, &beginning).unwrap();
    assert_eq!(take_all(&mut history, 100), Findings::default());
    let project = life.story.project(newest);
    let older = history.database().older(newest + 2, project).unwrap();
    assert!(older.is_some());
}

/// Edits that vanish from the start of a file without a sign, with the first point, are noticed and told.
/// Those that were erased there are not missing.
#[test]
fn a_history_knows_where_it_begins() {
    let vanishes = "DELETE FROM packs";
    for (until, spoiled) in [
        (0, vanishes),
        (100, vanishes),
        // Then nobody can say any more what was erased, but everything can be read.
        (100, "UPDATE meta SET crc = 0 WHERE key = 'first'"),
        (100, "UPDATE meta SET key = '?' WHERE key = 'first'"),
    ] {
        let what = format!("{until} erased, {spoiled}");
        let (life, mut history) = long_life("begins", 16);
        let packed = history.database().packed().unwrap();
        let until = life.story.end(until);
        if until > 0 {
            let erasure = history.start_erasing(until, &[]).unwrap();
            history.finish_erasing(erasure, &[]).unwrap();
        }
        assert_eq!(check(&mut history), Ok(()), "{what}");
        history.close().unwrap();
        let number = life.folder.list().unwrap().histories[0];
        life.folder.remove(&life.folder.second_copy()).unwrap();
        let conn = rusqlite::Connection::open(life.folder.history(number)).unwrap();
        assert!(conn.execute(spoiled, []).unwrap() > 0, "{what}");
        for table in ["copies", "points"] {
            let vanish = format!("DELETE FROM {table} WHERE after_id < ?1");
            assert!(
                conn.execute(&vanish, [packed as i64]).unwrap() > 0,
                "{what}"
            );
        }
        drop(conn);

        let mut history = life.opens().0;
        let checked = check(&mut history);
        assert!(matches!(checked, Err(Fault::Damaged(_))), "{what}");
        let mut expected = Numbers::default();
        if spoiled == vanishes {
            expected.add(until + 1, life.story.end(packed));
        }
        // Whoever has to repair it once more knows it as well.
        for lost in [expected, Numbers::default()] {
            let (repaired, found) = history.repair().unwrap();
            assert_eq!(found.lost, lost, "{what}");
            history = repaired;
            acknowledge(&mut history);
            assert_eq!(check(&mut history), Ok(()), "{what}");
        }
    }
}

/// The end of the file is cut off, as by a disk that was full or a copy that was interrupted. SQLite refuses
/// all of such a file, though everything before the end is as it was.
#[test]
fn a_file_that_is_cut_short_costs_what_was_cut_off() {
    let (life, history) = long_life("cut", 14);
    history.close().unwrap();
    let whole = std::fs::read(life.folder.history(1)).unwrap();
    let size = whole.len();
    let mut ends: Vec<usize> = (0..24).map(|part| size * part / 24).collect();
    ends.extend([size - 4_096, size - 1]);
    let costs = side_by_side(2 * ends.len(), |n| {
        let (end, has_second_copy) = (ends[n / 2], n % 2 == 0);
        let [cut, zeros] = [end, size].map(|long| {
            let scratch = left_behind(life.folder.path());
            let folder = Folder::new(scratch.path());
            if !has_second_copy {
                std::fs::remove_file(folder.second_copy()).unwrap();
            }
            let mut bytes = whole[..end].to_vec();
            bytes.resize(long, 0);
            std::fs::write(folder.history(1), &bytes).unwrap();
            let what = format!("{end} of {long} left, second copy {has_second_copy}");
            let lost = assert_repaired(&folder, &life.story, has_second_copy, &what);
            let aside = folder.list().unwrap().set_aside;
            let mut aside = aside
                .iter()
                .map(|aside| std::fs::read(&aside.path).unwrap());
            let is_kept = lost.is_empty() || aside.any(|kept| kept == bytes);
            assert!(is_kept, "{what}: the file is not as it was");
            lost
        });
        assert_eq!(cut, zeros, "{end} left, second copy {has_second_copy}");
        (n, cut.count())
    });
    let mut costs: Vec<_> = costs.into_iter().filter(|(n, _)| n % 2 == 1).collect();
    costs.sort_unstable();
    let costs: Vec<u64> = costs.into_iter().map(|(_, lost)| lost).collect();
    assert_eq!(costs[0], life.story.len());
    assert!(costs.is_sorted_by(|less, more| less >= more), "{costs:?}");
    assert!(costs[24] < life.story.len() / 4, "{costs:?}");
}

/// The app is killed while a damaged file is repaired.
#[test]
fn a_kill_during_the_repair_loses_nothing_more() {
    for damages_a_page in [true, false] {
        let (life, history) = long_life("repair-killed", 15);
        let packed = history.database().packed().unwrap();
        history.close().unwrap();
        let path = life.folder.path().to_owned();
        let newest = life.story.len();
        let mut expected = Numbers::default();
        if damages_a_page {
            // Everything since the second copy is lost with the first page.
            spoil(&life.folder.history(1), |bytes| bytes[..4_096].fill(0));
            expected.add(life.story.whole(packed) + 1, newest);
        } else {
            // The newest row about a file is looked at on opening. No edit is lost.
            let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
            conn.execute_batch("UPDATE files SET size = 0 WHERE id = 6")
                .unwrap();
        }
        let left: Arc<std::sync::Mutex<Vec<(Step, Scratch)>>> = Arc::default();
        let (own, kept) = (path.clone(), Arc::clone(&left));
        let watch = Arc::new(move |step: &Step| {
            kept.lock().unwrap().push((step.clone(), left_behind(&own)));
            Ok(())
        });
        let opened = History::open(&Folder::watched(&path, watch));
        let (history, findings) = opened.unwrap().unwrap();
        assert_eq!(findings.lost, expected);
        drop(history);
        let left = std::mem::take(&mut *left.lock().unwrap());
        assert!(left.len() > 8, "{}", left.len());
        for (step, scratch) in left {
            let opened = History::open(&Folder::new(scratch.path()));
            let (mut history, findings) = opened.unwrap().unwrap();
            assert_eq!(history.database().newest(), newest, "{step:?}");
            assert_eq!(history.database().lost(), &expected, "{step:?}");
            assert!(findings.damaged.is_some(), "{step:?}");
            assert_eq!(findings.lost, expected, "{step:?}");
            assert_script(history.database(), &life.story, packed);
            assert_eq!(check(&mut history), Ok(()), "{step:?}");
        }
    }
}

/// Trouble again before everything has come over from the first time.
#[test]
fn trouble_on_trouble_loses_nothing() {
    let (mut life, history) = long_life("twice", 11);
    history.abandon();
    for round in 0..3 {
        let written = life.story.len();
        life.story.goes_on(12);
        let mut history = life.begins_again(written - 4).unwrap();
        for _ in 0..=round {
            let taken = history.take_over_some(20).unwrap();
            assert_eq!(taken, Some(Findings::default()));
        }
        life.story.goes_on(5);
        life.writes_all(&mut history);
        history.abandon();
    }
    let (mut history, findings) = life.opens();
    assert_eq!(findings, Findings::default());
    assert_eq!(history.database().number(), 4);
    assert_holds(history.database(), &life.story);
    assert_eq!(check(&mut history), Ok(()));
    assert_eq!(names(life.folder.path()).len(), 4);
    assert_undone(&undo_all(&history), &life.story, 0);
}

/// Edits that nobody has any more, because too many were waiting.
#[test]
fn edits_that_were_never_written_are_named() {
    let (mut life, history) = long_life("overflow", 12);
    history.abandon();
    let written = life.story.len();
    life.story.goes_on(30);
    let gone = life.story.end(written + 10);
    let mut history = life.begins_again(gone + 1).unwrap();
    let lost = take_all(&mut history, 1_000).lost;
    assert_eq!(lost.runs(), [(written + 1, gone)]);
    let newest = life.story.len();
    assert_script(history.database(), &life.story, newest);
    assert_script(history.database(), &life.story, written);
    // The project before those that were waiting was in memory too.
    assert_script(history.database(), &life.story, gone);
    assert_script(history.database(), &life.story, gone + 5);
    life.story.assert_undone_to(&undo_all(&history), gone);
    assert_eq!(check(&mut history), Ok(()));
    // The edits on both sides of the gap are packed, but not together.
    let rows = history.database().all_rows().unwrap();
    while history.database_mut().pack_some(&[], 1_000).unwrap() {}
    assert_eq!(history.database().all_rows().unwrap(), rows);
    assert_eq!(check(&mut history), Ok(()));
}

/// The disk is really full. This needs a small one of its own, and `tests/full-disk.sh` makes that.
#[test]
fn a_full_disk_costs_nothing_that_was_written() {
    let Some(disk) = std::env::var_os("ECRIT_SMALL_DISK") else {
        return;
    };
    let disk = Path::new(&disk);
    for round in 0..12 {
        let mut life = Life::new("full", Story::new(round, 1));
        life.folder = Folder::new(&disk.join("salt"));
        let mut history = life.begin();
        life.story.goes_on(200);
        life.writes(&mut history, 100);
        flush(&history);
        let filler = disk.join("filler");
        fill(&filler, round as usize * 5_000);
        let mut written = 100;
        let full = loop {
            let next = &life.story.records[written as usize];
            match history.database_mut().append(next) {
                Ok(()) => written += 1,
                Err(fault) => break fault,
            }
            if written == life.story.len() {
                life.story.goes_on(200);
            }
        };
        assert_eq!(full, Fault::Full);
        let done = history.second_copy(&calm());
        assert!(matches!(done, Err(Fault::Full)), "{done:?}");
        // Erasing needs room too, and without it nothing changes.
        let erased = history
            .start_erasing(50, &[])
            .and_then(|erasure| history.finish_erasing(erasure, &[]));
        assert!(matches!(erased, Err(Fault::Full)), "{erased:?}");
        assert_script(history.database(), &life.story, written);
        history.abandon();
        let begun = life.begins_again(written + 1);
        assert!(matches!(begun, Err(Fault::Full)), "{begun:?}");
        // The old one is still there, and opens on a full disk.
        let (history, findings) = life.opens();
        assert_eq!(findings, Findings::default());
        assert_eq!(history.database().newest(), written);
        history.abandon();
        std::fs::remove_file(&filler).unwrap();
        let mut history = life.begins_again(written + 1).unwrap();
        assert_eq!(take_all(&mut history, 50), Findings::default());
        assert_holds(history.database(), &life.story);
        history.close().unwrap();
        std::fs::remove_dir_all(life.folder.path()).unwrap();
    }
}

/// Fills a disk up to so many bytes.
fn fill(path: &Path, leave: usize) {
    use std::io::Write;
    let mut file = std::fs::File::create(path).unwrap();
    for size in [4_096, 512, 1] {
        while file.write_all(&vec![7; size]).is_ok() {}
    }
    let size = file.metadata().unwrap().len();
    file.set_len(size.saturating_sub(leave as u64)).unwrap();
}
