// SPDX-License-Identifier: GPL-3.0-or-later
//! When something goes wrong with the file: a new one is begun, everything that can be read is taken over,
//! and what cannot is named.
mod common;

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::core::Random;
use common::{
    Life, Scratch, Story, assert_holds, assert_script, calm, check, flush, known, left_behind,
    names, read, times, undo_all,
};
use ecrit_store::history::Fault;
use ecrit_store::history::folder::{Folder, Step};
use ecrit_store::history::numbers::Numbers;
use ecrit_store::history::open::{Findings, History};
use ecrit_store::history::rows::{FileState, Sitting};

/// Three sessions in two drafts, the first two of them packed, with full copies, files and a second copy
/// from the end of the second.
fn long_life(name: &str, seed: u64) -> (Life, History) {
    let mut life = Life::new(name, Story::new(seed, 2));
    let mut history = life.begin();
    for round in 0..3 {
        life.story.goes_on(70);
        life.writes_all(&mut history);
        let newest = life.story.len();
        for draft in 0..2 {
            let file = known(
                life.story.drafts[draft],
                round,
                FileState::Finished,
                newest,
                "Salt",
            );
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
        for draft in 0..2 {
            let copy = life.story.copy(draft, newest, false);
            history.database_mut().put(&copy).unwrap();
        }
    }
    let sitting = Sitting {
        session: life.story.open_sessions()[0],
        app: "0.1.0".to_owned(),
        opened_ms: 1,
        closed_ms: None,
    };
    history.database().open_session(&sitting).unwrap();
    flush(&history);
    (life, history)
}

fn take_all(history: &mut History, most: u64) -> Numbers {
    let mut lost = Numbers::default();
    while let Some(some) = history.take_over_some(most).unwrap() {
        some.runs().iter().for_each(|run| lost.add(run.0, run.1));
    }
    lost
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
        while let Some(lost) = history.take_over_some(most).unwrap() {
            assert!(lost.is_empty());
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
        assert_eq!(history.database().sessions().unwrap().len(), 1);
        let database = history.database();
        assert_eq!(database.newest_file(), 6);
        assert!(
            database
                .frame_of(life.story.drafts[1], 6)
                .unwrap()
                .is_some()
        );
        // Undo does not end where the trouble was.
        for (n, draft) in life.story.drafts.iter().enumerate() {
            let undone = undo_all(&history, *draft);
            assert_eq!(undone.document(), life.story.script(n, 0));
        }
        // Another trouble before the first one is over.
        history.close().unwrap();
        assert_eq!(life.opens().1, Findings::default());
    }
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
        assert_eq!(
            undo_all(&history, watched.story.drafts[0]).document(),
            watched.story.script(0, 0)
        );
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
                Ok(Some(lost)) => assert!(lost.is_empty()),
                Err(_) => faults += 1,
            }
            assert!(faults < 2);
        }
        assert_holds(history.database(), &story.story);
        assert_eq!(check(&mut history), Ok(()));
        history.close().unwrap();
        let (history, findings) = History::open(&Folder::new(&path)).unwrap().unwrap();
        assert_eq!(findings, Findings::default());
        assert_holds(history.database(), &story.story);
        if count.load(Ordering::Relaxed) <= refused {
            assert!(refused > 10);
            return;
        }
    }
}

/// Everything about a damaged history that has to hold after it was repaired: what is there is right, and
/// what is not there was named.
fn assert_repaired(folder: &Folder, story: &Story, has_second_copy: bool, what: &str) {
    let opened = History::open(folder);
    let (mut history, mut findings) = opened.unwrap().unwrap();
    // Damage to older parts is found when they are looked at.
    let checked = check(&mut history);
    if findings.damaged.is_none() && checked.is_ok() {
        assert_eq!(findings, Findings::default(), "{what}");
        assert_holds(history.database(), story);
        return;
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
    let lost = findings.lost;
    assert_eq!(history.database().lost(), &lost, "{what}");
    let rows = history.database().all_rows().unwrap();
    let mut rows = rows.iter().peekable();
    for stored in &story.records {
        let row = rows.next_if(|row| row.id == stored.id);
        assert_eq!(row.is_none(), lost.holds(stored.id), "{what} {}", stored.id);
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
    let is_whole = lost.is_empty() && findings.lost_files == 0;
    assert!(
        is_whole || set_aside,
        "{what}: what was not taken over whole is kept"
    );
    // Whatever script comes back is one that there was, and it says if it is not the last.
    for (n, draft) in story.drafts.iter().enumerate() {
        for after in [story.len(), 200, 150, 139, 90, 70, 20] {
            let Some(mut stretch) = history.database().stretch(*draft, after).unwrap() else {
                assert!(!has_second_copy, "{what}");
                continue;
            };
            while history.database().fetch(&mut stretch, 100).unwrap() {}
            assert!(!stretch.is_damaged(), "{what}");
            let (past, bad) = stretch.read().unwrap();
            let is_last = past.document() == story.script(n, after);
            assert!(is_last || bad.is_some(), "{what} after {after}");
            if let Some(bad) = bad {
                assert!(lost.holds(bad.id), "{what}");
                assert_eq!(past.document(), story.script(n, bad.id - 1), "{what}");
            }
        }
        if history.recall(*draft, 1).unwrap().is_some() {
            undo_all(&history, *draft);
        }
    }
    // It is told once.
    history.close().unwrap();
    let (history, findings) = History::open(folder).unwrap().unwrap();
    assert_eq!(findings, Findings::default(), "{what}");
    assert_eq!(history.database().lost(), &lost);
}

fn spoil(path: &Path, change: impl Fn(&mut Vec<u8>)) {
    let mut bytes = std::fs::read(path).unwrap();
    change(&mut bytes);
    std::fs::write(path, bytes).unwrap();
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
    let mut losses = [0, 0];
    for page in 0..pages {
        for has_second_copy in [true, false] {
            let scratch = left_behind(life.folder.path());
            let folder = Folder::new(scratch.path());
            if !has_second_copy {
                std::fs::remove_file(folder.second_copy()).unwrap();
            }
            let is_zeroed = page % 2 == 0;
            spoil(&folder.history(1), |bytes| {
                let bytes = &mut bytes[page * 4_096..][..4_096];
                for byte in bytes {
                    *byte = if is_zeroed {
                        0
                    } else {
                        byte.wrapping_mul(31) ^ 0x5a
                    };
                }
            });
            let what = format!("page {page}, second copy {has_second_copy}");
            assert_repaired(&folder, story, has_second_copy, &what);
            let (history, _) = History::open(&folder).unwrap().unwrap();
            losses[usize::from(has_second_copy)] += history.database().lost().count();
        }
    }
    // Without a second copy the first page costs everything, and each other one only a little.
    let count = story.len();
    assert!(losses[0] > count && losses[0] < 6 * count, "{losses:?}");
    assert!(losses[1] < losses[0] / 2, "{losses:?}");
}

/// Single bytes change anywhere in the file. SQLite itself finds only few of them.
#[test]
fn a_changed_byte_anywhere_is_noticed_or_means_nothing() {
    let (life, history) = long_life("bytes", 8);
    history.close().unwrap();
    let mut random = Random(9);
    let size = std::fs::metadata(life.folder.history(1)).unwrap().len() as usize;
    for round in 0..150 * times() {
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
        assert_repaired(&folder, &life.story, true, &format!("byte {at} ^ {change}"));
    }
}

/// Trouble with the file, and then it turns out that some of the old one cannot be read.
#[test]
fn what_is_damaged_in_the_old_file_comes_from_the_second_copy() {
    for has_second_copy in [true, false] {
        let (life, history) = long_life("both", 10);
        history.close().unwrap();
        let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
        // The frames of the first pack, a full copy, rows about files, and one of the edits since.
        conn.execute_batch(
            "UPDATE packs SET data = zeroblob(500) WHERE first_id = 1;
             UPDATE copies SET at_ms = 1 WHERE after_id = 70;
             UPDATE files SET size = 0 WHERE id IN (2, 5);
             UPDATE records SET seq = 999 WHERE id = 200;",
        )
        .unwrap();
        drop(conn);
        if !has_second_copy {
            std::fs::remove_file(life.folder.second_copy()).unwrap();
        }
        let first_pack = 1..=40;
        let mut history = life.begins_again(life.story.len()).unwrap();
        let lost = take_all(&mut history, 33);
        let expected = if has_second_copy {
            "200-200"
        } else {
            "1-40 200-200"
        };
        let expected: Numbers = expected.parse().unwrap();
        // The pack ends where the first session of a draft does.
        if has_second_copy {
            assert_eq!(lost, expected);
        } else {
            assert_eq!(lost.runs().len(), 2);
            assert_eq!(lost.runs()[0].0, *first_pack.start());
            assert_eq!(lost.runs()[1], (200, 200));
        }
        assert_eq!(history.database().lost(), &lost);
        let aside = |name: &String| name.starts_with("set-aside");
        assert!(names(life.folder.path()).iter().any(aside), "it is kept");
        assert_eq!(check(&mut history), Ok(()));
        for (n, draft) in life.story.drafts.iter().enumerate() {
            let newest = life.story.len();
            assert_script(history.database(), &life.story, newest);
            // Undo ends behind a gap in this draft, and goes on past those in the other.
            let undone = undo_all(&history, *draft);
            let mut own = life.story.edits_of(n).into_iter();
            let is_whole = own.all(|id| !lost.holds(id));
            let first = life.story.script(n, 0);
            assert_eq!(undone.document() == first, is_whole, "{n}");
        }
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

/// The first full copies are gone, and nothing leads to the scripts of that time any more. The edits are
/// taken over all the same.
#[test]
fn edits_without_their_full_copy_are_taken_over() {
    let (life, history) = long_life("no-first", 13);
    history.close().unwrap();
    std::fs::remove_file(life.folder.second_copy()).unwrap();
    let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
    let change = "UPDATE copies SET after_id = 5 WHERE after_id = 0";
    assert_eq!(conn.execute(change, []).unwrap(), 2);

    drop(conn);
    let (history, _) = life.opens();
    let (mut history, findings) = history.repair().unwrap();
    assert!(findings.lost.is_empty(), "{}", findings.lost);
    assert_eq!(
        history.database().all_rows().unwrap().len() as u64,
        life.story.len()
    );
    for after in [70, 71, 140, 200, life.story.len()] {
        assert_script(history.database(), &life.story, after);
    }
    assert!(
        history
            .database()
            .stretch(life.story.drafts[0], 69)
            .unwrap()
            .is_none()
    );
    assert_eq!(check(&mut history), Ok(()));
}

/// The end of the file is cut off, as by a disk that was full or a copy that was interrupted.
#[test]
fn a_file_that_is_cut_short_costs_what_was_cut_off() {
    let (life, history) = long_life("cut", 14);
    history.close().unwrap();
    let size = std::fs::metadata(life.folder.history(1)).unwrap().len();
    for part in 0..24 {
        let scratch = left_behind(life.folder.path());
        let folder = Folder::new(scratch.path());
        let has_second_copy = part % 2 == 0;
        if !has_second_copy {
            std::fs::remove_file(folder.second_copy()).unwrap();
        }
        let to = size * part / 24;
        spoil(&folder.history(1), |bytes| bytes.truncate(to as usize));
        let what = format!("cut to {to}, second copy {has_second_copy}");
        assert_repaired(&folder, &life.story, has_second_copy, &what);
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
            assert!(history.take_over_some(20).unwrap().unwrap().is_empty());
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
    for (n, draft) in life.story.drafts.iter().enumerate() {
        assert_eq!(
            undo_all(&history, *draft).document(),
            life.story.script(n, 0)
        );
    }
}

/// Edits that nobody has any more, because too many were waiting.
#[test]
fn edits_that_were_never_written_are_named() {
    let (mut life, history) = long_life("overflow", 12);
    history.abandon();
    let written = life.story.len();
    life.story.goes_on(30);
    let mut history = life.begins_again(written + 11).unwrap();
    let lost = take_all(&mut history, 1_000);
    assert_eq!(lost.runs(), [(written + 1, written + 10)]);
    let newest = life.story.len();
    assert_script(history.database(), &life.story, newest);
    assert_script(history.database(), &life.story, written);
    let (_, bad) = read(history.database(), life.story.drafts[0], written + 15);
    assert_eq!(bad.map(|bad| bad.id), Some(written + 1));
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
        assert!(take_all(&mut history, 50).is_empty());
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
