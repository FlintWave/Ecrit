// SPDX-License-Identifier: GPL-3.0-or-later
//! What the threads do when something goes wrong while someone writes. Each kind of trouble has a control
//! that shows what happens without it, or without the keeper.
mod common;

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use common::desk::{Desk, Disk, Does, LONG, impatient, opens, quick};
use common::{Scratch, known, left_behind, left_behind_of, names, times};
use ecrit_store::history::Fault;
use ecrit_store::history::folder::{Folder, Said, Step};
use ecrit_store::history::keeper::{Chore, Keeper, Keeping, Pace};
use ecrit_store::history::open::{Beginning, Findings, History};
use ecrit_store::history::point::Point;
use ecrit_store::history::rows::FileState;

const FULL: ErrorKind = ErrorKind::StorageFull;
const BROKEN: ErrorKind = ErrorKind::Other;

/// Something that is done to the files of a history behind its back.
type Way = fn(&Path);

const CLOSED: Fault = Fault::Misuse("The history is closed.");

/// The number of the file that was flushed last.
fn number(desk: &Desk) -> u32 {
    let start = Instant::now();
    loop {
        match desk.folder.read_mark().unwrap() {
            Said::Flushed(number, _) => return number,
            // The keeper is just writing it.
            Said::Unreadable if start.elapsed() < LONG => {}
            said => panic!("{said:?}"),
        }
    }
}

fn is(fault: &Option<Fault>, kind: ErrorKind) -> bool {
    match kind {
        FULL => *fault == Some(Fault::Full),
        _ => matches!(fault, Some(Fault::Disk(_))),
    }
}

/// One step fails, and then the disk works again.
#[test]
fn after_a_fault_a_new_file_is_begun_and_nothing_is_missing() {
    for (seed, fault) in [
        // The control: without a fault it stays the same file, and nobody is told anything.
        (1, None),
        (2, Some((true, FULL))),
        (3, Some((true, BROKEN))),
        (4, Some((false, FULL))),
        (5, Some((false, BROKEN))),
    ] {
        let mut desk = Desk::either("fault", seed, quick());
        desk.writes(150);
        desk.flush().unwrap();
        match fault {
            None => {}
            Some((true, kind)) => desk.disk.writes(Does::RefusesOnce(kind)),
            Some((false, kind)) => desk.disk.flushes(Does::RefusesOnce(kind)),
        }
        desk.writes(150);
        let last = desk.flush().unwrap();
        assert_eq!(last, desk.handed.len() as u64, "{fault:?}");
        desk.writes(20);
        desk.until_kept();
        let now = desk.standing();
        if let Some((_, kind)) = fault {
            assert!(is(&now.last_trouble, kind), "{now:?}");
            assert_eq!((now.troubles, number(&desk)), (1, 2), "{fault:?}");
            desk.bell.until("it was told", || desk.bell.rang() > 0);
        } else {
            assert_eq!((now.troubles, number(&desk)), (0, 1));
            assert_eq!(desk.bell.rang(), 0);
        }
        assert!(desk.keeper.found().findings.lost.is_empty());
        desk.close_and_check();
    }
}

/// Edits are kept again as soon as there is a new file. Whether something was lost with the old one is only known when
/// that was read to its end, so the app has to know when that is, and is told to look again then.
#[test]
fn it_says_as_long_as_an_older_file_is_still_being_read() {
    let mut desk = Desk::either("reading-older", 6, quick());
    desk.writes(150);
    desk.flush().unwrap();
    assert!(!desk.standing().is_reading_older);
    desk.disk.takes_over(Does::Hangs);
    desk.disk.in_use(Does::RefusesOnce(BROKEN));
    desk.writes(20);
    desk.until("there was trouble", |now| now.troubles > 0);
    desk.disk.is_stuck();
    let now = desk.standing();
    assert_eq!((now.keeping, now.is_reading_older), (Keeping::Kept, true));
    // Everything that happened up to here has been told.
    let mut rang = usize::MAX;
    while rang != desk.bell.rang() {
        rang = desk.bell.rang();
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(desk.standing().is_reading_older);
    desk.disk.takes_over(Does::Works);
    desk.until("it is read to its end", |now| !now.is_reading_older);
    let asked = desk
        .keeper
        .ask(LONG, |history| history.database().takes_over());
    assert_eq!(asked, Ok(Ok(None)));
    let bell = &desk.bell;
    bell.until("the app is told to look again", || bell.rang() > rang);
}

/// The control for all of this: without the keeper, one refused write is one lost edit.
#[test]
fn without_a_keeper_a_fault_costs_an_edit() {
    let mut desk = Desk::either("control", 6, quick());
    let point = Point::of(&desk.first, desk.writer.session.draft(), 0, 0, None);
    desk.writes(30);
    let beginning = Beginning {
        points: &[point.unwrap()],
        ..Default::default()
    };
    let scratch = Scratch::new("control-life");
    let folder = &Folder::new(scratch.path());
    let mut history = History::begin(folder, &beginning).unwrap();
    for (number, record) in &desk.handed {
        if *number != 20 {
            let database = history.database_mut();
            let id = database.newest() + 1;
            let record = Arc::clone(record);
            let stored = ecrit_store::history::format::Stored {
                id,
                at_ms: 1,
                parts: vec![],
                record,
            };
            database.append(&stored).unwrap();
        }
    }
    history.close().unwrap();
    let problems = desk.problems(folder.path().to_owned());
    assert!(problems.iter().any(|problem| problem.contains("Edit 20 ")));
    assert!(
        problems
            .iter()
            .any(|problem| problem.contains("The project is another one"))
    );
}

/// After a failed flush nobody knows what is on the disk. So every edit since the last good one is still in
/// memory, also those that were written, and nothing of the old file is needed for them.
#[test]
fn a_failed_flush_costs_nothing_even_if_the_old_file_is_unreadable() {
    let mut desk = Desk::either("unreadable", 25, quick());
    desk.writes(50);
    desk.flush().unwrap();
    desk.disk.flushes(Does::Hangs);
    desk.writes(1);
    desk.disk.is_stuck();
    desk.writes(60);
    let handed = desk.standing().handed_over;
    desk.until("it is written", |now| now.committed == handed);
    let path = desk.folder.path().to_owned();
    desk.disk.between_writes(move || {
        for name in names(&path) {
            // While it is open on Windows, it can only be emptied.
            let _ = std::fs::write(path.join(name), "");
        }
    });
    desk.disk.flushes(Does::RefusesOnce(BROKEN));
    desk.flush().unwrap();
    let bell = Arc::clone(&desk.bell);
    bell.until("everything else has come over", || {
        desk.keeper.ask(LONG, |h| h.database().takes_over()) == Ok(Ok(None))
    });
    let lost = desk.keeper.found().findings.lost;
    let flushed = desk.handed[49].0;
    assert!(lost.last() <= Some(flushed), "{lost} of {flushed}");
    // The edits that are left can all be undone.
    let newest = desk.standing().handed_over;
    let known = desk.keeper.ask(LONG, move |history| {
        let recalled = history.recall(None, 1_000).unwrap().unwrap();
        recalled.start
    });
    assert!(known.unwrap() <= flushed && newest > flushed + 60);
    desk.keeper.close(LONG).unwrap();
}

/// The disk stays full, or broken. Everything waits in memory, and goes on by itself.
#[test]
fn it_is_tried_again_until_it_works() {
    for (seed, kind) in [(7, FULL), (8, BROKEN)] {
        let mut desk = Desk::either("again", seed, quick());
        desk.writes(50);
        desk.flush().unwrap();
        desk.disk.does(Does::Refuses(kind));
        desk.writes(50);
        desk.until(
            "it is not kept",
            |now| matches!(&now.keeping, Keeping::NotKept(fault) if is(&Some(fault.clone()), kind)),
        );
        // Whoever asks is told at once, and why.
        let flushed = desk.flush();
        assert!(is(&flushed.clone().err(), kind), "{flushed:?}");
        let closed = desk.keeper.close(LONG).map(|_| 0);
        assert!(is(&closed.err(), kind));
        let asked = desk.keeper.ask(LONG, |history| history.database().newest());
        assert!(is(&asked.err(), kind));
        desk.writes(500);
        let now = desk.standing();
        assert_eq!(
            (now.handed_over, now.troubles),
            (desk.handed.len() as u64, 1)
        );
        assert!(now.flushed <= 101);
        // It is told once, however often it is tried.
        let rang = desk.bell.rang();
        std::thread::sleep(Duration::from_millis(50));
        assert!(desk.bell.rang() <= rang + 1, "{} {rang}", desk.bell.rang());
        desk.disk.does(Does::Works);
        desk.until_kept();
        assert_eq!(desk.standing().troubles, 1);
        desk.close_and_check();
    }
}

/// Whoever waits for a flush does not also wait until it is time for the next attempt.
#[test]
fn asking_for_a_flush_tries_again_at_once() {
    let pace = Pace {
        retry: LONG * 10,
        ..quick()
    };
    let mut desk = Desk::either("at-once", 29, pace);
    desk.writes(10);
    desk.disk.does(Does::Refuses(FULL));
    desk.writes(10);
    desk.until_not_kept(&Fault::Full);
    // Now it has been tried in vain, and it is long until the next time.
    assert_eq!(desk.flush(), Err(Fault::Full));
    desk.disk.does(Does::Works);
    assert_eq!(desk.flush(), Ok(desk.handed.len() as u64));
    desk.close_and_check();
}

/// The disk hangs just when a new file is begun, and the writer goes on.
#[test]
fn edits_that_come_while_a_new_file_is_begun_are_in_it() {
    let mut desk = Desk::either("meanwhile", 9, quick());
    desk.writes(50);
    desk.flush().unwrap();
    desk.disk.writes(Does::RefusesOnce(BROKEN));
    desk.disk.flushes(Does::Hangs);
    desk.writes(1);
    desk.until("trouble", |now| {
        matches!(now.keeping, Keeping::NotKept(Fault::Disk(_)))
    });
    // It is stuck where the new file is put on the disk.
    desk.disk.is_stuck();
    desk.writes(400);
    assert!(desk.standing().committed < 100);
    desk.disk.does(Does::Works);
    desk.until_kept();
    desk.close_and_check();
}

/// A flush hangs, and meanwhile another file has taken the place of that one. Whatever becomes of the
/// flush says nothing about the new file.
#[test]
fn a_flush_of_a_file_that_was_given_up_does_not_count() {
    for ends in [Does::WorksOnce, Does::RefusesOnce(BROKEN)] {
        let mut desk = Desk::either("old-flush", 26, quick());
        desk.writes(20);
        desk.flush().unwrap();
        desk.disk.flusher(Does::Hangs);
        desk.writes(1);
        desk.disk.is_stuck();
        desk.writes(20);
        desk.disk.writes(Does::RefusesOnce(BROKEN));
        desk.writes(20);
        desk.until("a new file is begun", |now| {
            now.troubles == 1 && now.keeping == Keeping::Kept
        });
        let flushed = desk.standing().flushed;
        assert!(flushed > 40);
        desk.writes(20);
        let handed = desk.standing().handed_over;
        desk.until("it is written", |now| now.committed == handed);
        assert_eq!(number(&desk), 2);
        // The old flush ends, and the next one is of the new file.
        if ends == Does::WorksOnce {
            desk.disk.answers_flusher_once();
            assert_eq!(desk.standing().flushed, flushed);
            desk.disk.flusher(Does::Works);
        } else {
            desk.disk.flusher(ends);
        }
        assert_eq!(desk.flush(), Ok(handed));
        // Whatever the writing thread has heard of, it has dealt with when it answers.
        desk.keeper.ask(LONG, |_| {}).unwrap();
        desk.until_kept();
        assert_eq!((desk.standing().troubles, number(&desk)), (1, 2));
        desk.close_and_check();
    }
}

/// New files can be begun, but nothing can be added to them. That must not fill the disk with files.
#[test]
fn trouble_that_comes_back_waits_before_the_next_file() {
    let retry = Duration::from_millis(100);
    let mut desk = Desk::either("comes-back", 27, Pace { retry, ..quick() });
    desk.writes(20);
    desk.flush().unwrap();
    let start = Instant::now();
    desk.disk.in_use(Does::Refuses(BROKEN));
    while start.elapsed() < retry * 4 {
        desk.writes(1);
        std::thread::sleep(Duration::from_millis(1));
    }
    let files = number(&desk) as u128;
    let most = start.elapsed().as_millis() / retry.as_millis() + 3;
    assert!(files <= most, "{files} files where {most} are enough");
    desk.disk.in_use(Does::Works);
    desk.until_kept();
    desk.close_and_check();
}

/// A save is about to start while there is trouble. When a flush says that this is safe, it is there, with
/// the number that it was given, and so is the end of an earlier save.
#[test]
fn what_is_known_about_files_survives_trouble() {
    let mut desk = Desk::either("files", 28, quick());
    let draft = desk.writer.session.draft();
    let file = |n, state| known(draft, n, state, 0, "A");
    for n in 1..=3 {
        desk.keeper.add_file(file(n, FileState::Started)).unwrap();
    }
    desk.writes(5);
    desk.flush().unwrap();
    desk.disk.does(Does::Refuses(FULL));
    let keeper = desk.keeper.clone();
    keeper.finish_file(2, file(2, FileState::Started)).unwrap();
    assert_eq!(keeper.add_file(file(4, FileState::Started)), Ok(4));
    desk.writes(5);
    assert_eq!(keeper.flush(LONG), Err(Fault::Full));
    assert_eq!(keeper.add_file(file(5, FileState::Started)), Ok(5));
    keeper.finish_file(4, file(4, FileState::Started)).unwrap();
    desk.disk.does(Does::Works);
    keeper.flush(LONG).unwrap();
    let states = move |history: &History| {
        let files = history.database().files_of(draft, None, 9).unwrap();
        let states = files.iter().map(|row| (row.id, row.file.state));
        states.collect::<Vec<_>>()
    };
    let is = [
        (5, FileState::Started),
        (4, FileState::Finished),
        (3, FileState::Started),
        (2, FileState::Finished),
        (1, FileState::Started),
    ];
    assert_eq!(keeper.ask(LONG, states), Ok(is.to_vec()));
    let left = left_behind(desk.folder.path());
    let opened = History::open(&Folder::new(left.path())).unwrap();
    let history = opened.unwrap().0;
    assert_eq!(states(&history), is, "after a crash");
    drop(history);
    desk.close_and_check();
}

/// Many rows about files are written and not flushed when the flush fails. They come into the new file one
/// after another, and until the last one is there, no flush says that they are safe.
#[test]
fn a_flush_does_not_count_for_files_that_the_new_history_does_not_have_yet() {
    let mut desk = Desk::either("files-flush", 34, quick());
    let draft = desk.writer.session.draft();
    desk.writes(5);
    desk.flush().unwrap();
    for round in 1..=3 {
        desk.disk.flusher(Does::Hangs);
        desk.writes(1);
        desk.disk.is_stuck();
        let mut last = 0;
        for n in 0..800 {
            let file = known(draft, n as u8, FileState::Started, 0, "A");
            last = desk.keeper.add_file(file).unwrap();
        }
        // All of them are written, and this flush began before.
        desk.keeper.ask(LONG, |_| {}).unwrap();
        let keeper = desk.keeper.clone();
        let flushes = std::thread::spawn(move || keeper.flush(LONG));
        desk.disk.flusher(Does::RefusesOnce(ErrorKind::Other));
        let _ = flushes.join().unwrap();
        // Whatever that said, the next one waits for the new file.
        desk.flush().unwrap();
        // The new file as a crash leaves it now. The old one may just be going away.
        let new = desk.folder.history(round as u32 + 1);
        let name = new.file_name().unwrap().to_str().unwrap();
        let left = left_behind_of(desk.folder.path(), |file| file.starts_with(name));
        let conn = rusqlite::Connection::open(left.path().join(name)).unwrap();
        // What was flushed before may still have to come over from the old one.
        let count = "SELECT count(*) FROM files WHERE id > ?1";
        let count = conn.query_row(count, [last as i64 - 800], |row| row.get::<_, i64>(0));
        assert_eq!(count, Ok(800), "round {round}");
        assert_eq!(desk.standing().troubles, round);
        desk.until_kept();
    }
    desk.close_and_check();
}

/// The files in a folder whose names begin and end like this.
fn files(path: &Path, begin: &str, end: &str) -> Vec<PathBuf> {
    let names = std::fs::read_dir(path).into_iter().flatten();
    let names = names.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let own = names.filter(|name| name.starts_with(begin) && name.ends_with(end));
    own.map(|name| path.join(name)).collect()
}

fn removes(path: &Path, begin: &str, end: &str) {
    for file in files(path, begin, end) {
        // The history may just be giving it another name.
        let _ = std::fs::remove_file(file);
    }
}

/// How the files of a history can go while they are open. On Windows nobody can do that.
const WAYS: [(&str, Way); 4] = [
    ("the file", |path| removes(path, "history-", ".db")),
    ("the wal", |path| removes(path, "history-", ".db-wal")),
    ("all", |path| drop(std::fs::remove_dir_all(path))),
    // Nothing of what was written since is in the database itself.
    ("an older one", |path| {
        for own in files(path, "history-", ".db") {
            let other = path.join("other");
            let copied = std::fs::copy(&own, &other);
            let _ = copied.and_then(|_| std::fs::rename(other, own));
        }
        removes(path, "history-", ".db-wal");
    }),
];

/// All of it is still there, in a file that is not the one that is open.
const REPLACED: (&str, Way) = ("replaced", |path| {
    for own in files(path, "history-", ".db") {
        let other = path.join("other");
        std::fs::copy(&own, &other).unwrap();
        std::fs::rename(other, own).unwrap();
    }
});

type Takes = fn(&Path) -> std::io::Result<()>;

/// What somebody does to the files in use, except to write into them.
const TAKES_AWAY: [(&str, Takes); 6] = [
    ("deletes the database", |path| {
        std::fs::remove_file(path.join("history-1.db"))
    }),
    ("deletes the wal", |path| {
        std::fs::remove_file(path.join("history-1.db-wal"))
    }),
    ("moves the database", |path| {
        std::fs::rename(path.join("history-1.db"), path.join("moved"))
    }),
    ("moves the wal", |path| {
        std::fs::rename(path.join("history-1.db-wal"), path.join("moved"))
    }),
    ("replaces the database", |path| {
        std::fs::copy(path.join("history-1.db"), path.join("other"))?;
        std::fs::rename(path.join("other"), path.join("history-1.db"))
    }),
    ("moves the folder", |path| {
        std::fs::rename(path, path.with_file_name("moved"))
    }),
];

/// Windows refuses all of this while a file is open, so nothing is held there, and the tests that take files away in use say
/// that they do not run there. If Windows ever allowed one of these, this would show it. Files that are not open can be taken
/// away on every system, and those tests run on every one: `another_history_that_is_there_on_opening_is_only_set_aside`,
/// `another_history_in_front_can_come_while_a_new_file_is_begun` and most of `trouble.rs`.
#[test]
fn files_in_use_can_only_be_taken_away_where_they_are_held() {
    for (n, (what, takes)) in TAKES_AWAY.into_iter().enumerate() {
        let mut desk = Desk::either("in-use", 120 + n as u64, quick());
        desk.writes(60);
        desk.flush().unwrap();
        let taken = takes(desk.folder.path());
        assert_eq!(taken.is_err(), cfg!(windows), "{what}: {taken:?}");
        desk.writes(20);
        desk.bell
            .until("it is closed", || desk.keeper.close(LONG).is_ok());
        let problems = desk.problems(desk.folder.path().to_owned());
        assert_eq!(problems, Vec::<String>::new(), "{what}");
    }
}

/// Someone deletes or replaces the files while they are open.
#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn a_file_that_is_deleted_or_replaced_is_noticed_and_written_again() {
    // The control: other files are nobody's business.
    let nothing: (&str, Way) = ("nothing", |path| {
        std::fs::write(path.join("notes.txt"), "x").unwrap()
    });
    let ways = [nothing, REPLACED].into_iter().chain(WAYS);
    for (n, (what, way)) in ways.enumerate() {
        for is_writing in [false, true] {
            let mut desk = Desk::either("deleted", 10 + n as u64, quick());
            desk.writes(120);
            desk.flush().unwrap();
            way(desk.folder.path());
            if what == "nothing" {
                std::thread::sleep(Duration::from_millis(30));
                assert_eq!((desk.standing().troubles, desk.bell.rang()), (0, 0));
                desk.close_and_check();
                break;
            }
            if is_writing {
                // Without looking, this would be flushed into a file that is gone.
                desk.writes(1);
                desk.flush().unwrap();
                assert_eq!(desk.standing().last_trouble, Some(Fault::Gone), "{what}");
            }
            desk.until("it is told", |now| now.last_trouble == Some(Fault::Gone));
            desk.until_kept();
            desk.writes(30);
            desk.flush().unwrap();
            let bell = Arc::clone(&desk.bell);
            bell.until("the rest has come over", || {
                !names(desk.folder.path())
                    .iter()
                    .any(|name| name.starts_with("set-aside"))
            });
            assert!(desk.keeper.found().findings.lost.is_empty(), "{what}");
            desk.close_and_check();
        }
    }
}

/// Another program has the history open. The first one is not disturbed by the second.
#[test]
fn a_second_process_is_told_why_and_disturbs_nobody() {
    let mut desk = Desk::either("second", 20, quick());
    desk.writes(20);
    let second = opens(&desk.folder, quick(), &desk.bell);
    assert_eq!(second.err(), Some(Fault::InUse));
    desk.writes(20);
    desk.flush().unwrap();
    assert_eq!(desk.standing().troubles, 0);
    desk.keeper.close(LONG).unwrap();
    // The control: as soon as the first is done, the second gets it.
    let second = opens(&desk.folder, quick(), &desk.bell).unwrap();
    second.close(LONG).unwrap();
    assert_eq!(
        desk.problems(desk.folder.path().to_owned()),
        Vec::<String>::new()
    );
}

/// A mistake in one of the threads stops neither the history nor the app.
#[test]
fn a_panic_in_a_thread_loses_nothing() {
    for (seed, writes) in [(21, true), (22, false)] {
        let mut desk = Desk::either("panic", seed, quick());
        for _ in 0..3 {
            desk.writes(40);
            desk.flush().unwrap();
            let file = number(&desk);
            // Only what is done with the file in use. An old one may still have to be removed, and a panic there is no reason to
            // begin another.
            if writes {
                desk.disk.in_use(Does::PanicsOnce);
            } else {
                desk.disk.flusher(Does::PanicsOnce);
            }
            desk.writes(40);
            desk.bell
                .until("a new file is begun", || number(&desk) > file);
            let last = desk.standing().last_trouble;
            assert!(matches!(last, Some(Fault::Panicked(_))), "{last:?}");
            desk.until_kept();
        }
        // Other trouble comes later, and the mistake is still known.
        desk.disk.in_use(Does::RefusesOnce(FULL));
        desk.writes(40);
        desk.until("there was trouble", |now| {
            now.last_trouble == Some(Fault::Full)
        });
        desk.until_kept();
        let first = desk.standing().mistake;
        assert!(matches!(first, Some(Fault::Panicked(_))), "{first:?}");
        desk.close_and_check();
    }
    // The app itself makes a mistake when it is called.
    let mut desk = Desk::either("panic-app", 23, quick());
    let other = Scratch::new("panic-app-other");
    let disk = Disk::new();
    let folder = disk.folder(other.path());
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let keeper = ecrit_store::history::keeper::Keeper::open(&folder, "", quick(), move || {
        counted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        panic!("a test asked for this");
    });
    let keeper = keeper.unwrap();
    let kept = keeper.begin(&desk.writer.session).unwrap();
    for round in 1..=2 {
        disk.writes(Does::RefusesOnce(FULL));
        let before = desk.handed.len();
        desk.writes(10);
        for (_, record) in &desk.handed[before..] {
            kept.hand_over(record).unwrap();
        }
        keeper.flush(LONG).unwrap();
        let called = || calls.load(std::sync::atomic::Ordering::Relaxed) >= round;
        desk.bell.until("it is called again", called);
        // Faults that follow each other closely are one trouble.
        std::thread::sleep(quick().retry * 2);
    }
    keeper.close(LONG).unwrap();
    desk.close_and_check();
}

/// The disk is gone for long, and one point is due as soon as it answers, before anything else is written. Every edit is kept,
/// and nobody is told that something was lost.
#[test]
fn however_many_edits_wait_all_of_them_are_kept() {
    for hangs in [true, false] {
        for seed in [24, 25] {
            let pace = Pace {
                copy_every: 1,
                ..quick()
            };
            let mut desk = Desk::either("many", seed, pace);
            desk.writes(100);
            desk.flush().unwrap();
            if hangs {
                desk.disk.writes(Does::Hangs);
                desk.writes(1);
                desk.disk.is_stuck();
            } else {
                desk.disk.does(Does::Refuses(BROKEN));
            }
            desk.writes(5_000);
            let handed = desk.standing().handed_over;
            desk.disk.does(Does::Works);
            desk.until_kept();
            assert_eq!(desk.flush(), Ok(handed));
            assert_eq!(desk.keeper.found().findings, Findings::default());
            desk.close_and_check();
        }
    }
}

/// The disk refuses something before anyone has noticed that the file was deleted. What is in it can still be
/// read, as long as nobody closes it.
#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn a_deleted_file_is_saved_whatever_goes_wrong_first() {
    let pace = Pace {
        flush: LONG,
        look: LONG,
        ..quick()
    };
    let mut desk = Desk::either("deleted-refused", 26, pace);
    desk.writes(300);
    desk.flush().unwrap();
    for name in names(desk.folder.path()) {
        if name.starts_with("history-") {
            std::fs::remove_file(desk.folder.path().join(name)).unwrap();
        }
    }
    desk.disk.in_use(Does::RefusesOnce(BROKEN));
    desk.writes(5);
    desk.until("there is trouble", |now| now.troubles == 1);
    desk.until_kept();
    assert!(is(&desk.standing().last_trouble, BROKEN));
    desk.keeper.ask(LONG, |_| {}).unwrap();
    assert_eq!(desk.keeper.found().findings, Findings::default());
    desk.close_and_check();
}

/// Nobody looks by himself whether the files are still there, and nothing is tried again by itself.
fn patient() -> Pace {
    Pace {
        look: LONG,
        retry: LONG,
        ..quick()
    }
}

/// Closing is the last moment at which deleted files can still be read.
#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn closing_saves_files_that_are_gone() {
    for (n, (what, way)) in WAYS.into_iter().enumerate() {
        for moment in ["nobody knows", "nothing is begun yet", "a new one is begun"] {
            let look = match moment {
                "nobody knows" => LONG,
                _ => quick().look,
            };
            let pace = Pace { look, ..patient() };
            let mut desk = Desk::either("closing-gone", 50 + n as u64, pace);
            desk.writes(120);
            desk.flush().unwrap();
            let path = desk.folder.path().to_owned();
            let keeper = desk.keeper.clone();
            let closed = match moment {
                "nobody knows" => {
                    way(&path);
                    keeper.close(LONG)
                }
                "nothing is begun yet" => {
                    desk.disk.does(Does::Refuses(BROKEN));
                    way(&path);
                    desk.until("it is refused", |now| {
                        matches!(now.keeping, Keeping::NotKept(Fault::Disk(_)))
                    });
                    desk.disk.does(Does::Works);
                    keeper.close(LONG)
                }
                _ => {
                    desk.disk.does(Does::Hangs);
                    way(&path);
                    desk.disk.is_stuck();
                    let closes = std::thread::spawn(move || keeper.close(LONG));
                    // That everybody waits now cannot be seen from here. It has to work either way.
                    std::thread::sleep(Duration::from_millis(5));
                    desk.disk.does(Does::Works);
                    closes.join().unwrap()
                }
            };
            assert_eq!(closed, Ok(vec![]), "{what}, {moment}");
            assert_eq!(
                desk.problems(path),
                Vec::<String>::new(),
                "{what}, {moment}"
            );
        }
    }
}

/// What is not left to do any more has to be there.
#[track_caller]
fn assert_done(desk: &Desk, left: &[Chore], what: &str) {
    let copied = desk.folder.second_copy().exists();
    assert!(left.contains(&Chore::SecondCopy) || copied, "{what}");
    // One whose database was deleted is nothing, and goes with the next opening.
    let databases = files(desk.folder.path(), "history-", ".db").into_iter();
    let mut wals = databases.map(|path| path.with_extension("db-wal"));
    let is_one_file = !wals.any(|wal| wal.exists());
    assert!(left.contains(&Chore::CloseFile) || is_one_file, "{what}");
}

/// Making the second copy takes longer than anybody waits. What somebody has deleted is saved before that.
#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn what_is_gone_is_saved_before_anything_that_takes_long() {
    for (n, (what, way)) in WAYS.into_iter().enumerate() {
        let pace = Pace {
            quiet: LONG,
            ..patient()
        };
        let mut desk = Desk::either("closing-first", 120 + n as u64, pace);
        desk.writes(120);
        desk.flush().unwrap();
        let path = desk.folder.path().to_owned();
        // That the session has ended is written first.
        desk.disk.before_write(0, move || way(&path));
        desk.disk.second_copy(Does::Hangs);
        let keeper = desk.keeper.clone();
        let closes = std::thread::spawn(move || keeper.close(LONG));
        desk.disk.is_stuck();
        let left = left_behind(desk.folder.path());
        assert_eq!(
            desk.problems(left.path().to_owned()),
            Vec::<String>::new(),
            "{what}"
        );
        desk.disk.second_copy(Does::Works);
        assert_eq!(closes.join().unwrap(), Ok(vec![]), "{what}");
        desk.close_and_check();
    }
}

/// The files go before any write that is made on closing or after a fault, and what was set aside goes too.
/// `first` says what has happened before.
fn files_go_before_any_write(first: &str) {
    let aside: (&str, Way) = ("what was set aside", |path| removes(path, "set-aside", ""));
    let ways = WAYS.into_iter().chain([REPLACED, aside]);
    for (n, (what, way)) in ways.enumerate() {
        for number in 0.. {
            let pace = Pace {
                copy_every: 37,
                pack: 20,
                ..patient()
            };
            let mut desk = Desk::either("any-write", 60 + n as u64, pace);
            desk.writes(90);
            desk.flush().unwrap();
            let path = desk.folder.path().to_owned();
            let is_done = Arc::new(AtomicBool::new(false));
            let done = Arc::clone(&is_done);
            let goes = move || {
                way(&path);
                done.store(true, Ordering::Relaxed);
            };
            match first {
                "a fault" => {
                    desk.disk.in_use(Does::RefusesOnce(BROKEN));
                    // The write that is refused comes before.
                    desk.disk.before_write(number + 1, goes);
                    desk.writes(1);
                }
                "gone" => {
                    WAYS[2].1(desk.folder.path());
                    desk.disk.before_write(number, goes);
                }
                _ => desk.disk.before_write(number, goes),
            }
            // What is left to do then is no loss.
            let closed = desk.keeper.close(LONG);
            let told = format!("{what}, {first}, {number}: {closed:?}");
            assert_done(&desk, &closed.expect(&told), &told);
            let problems = desk.problems(desk.folder.path().to_owned());
            assert_eq!(problems, Vec::<String>::new(), "{what}, {first}, {number}");
            if !is_done.load(Ordering::Relaxed) {
                assert!(number > 3, "{what}, {first}: only {number} writes");
                break;
            }
        }
    }
}

#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn files_go_at_any_moment_of_closing() {
    files_go_before_any_write("nothing");
}

#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn files_go_at_any_moment_after_a_fault() {
    files_go_before_any_write("a fault");
}

#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn files_go_again_at_any_moment() {
    files_go_before_any_write("gone");
}

/// What cannot be saved is not called safe, and nothing is closed. Whoever writes can go on.
#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn closing_says_when_files_that_are_gone_cannot_be_saved() {
    for (n, (what, way)) in WAYS.into_iter().enumerate() {
        for kind in [FULL, BROKEN] {
            let mut desk = Desk::either("closing-refused", 70 + n as u64, patient());
            desk.writes(120);
            desk.flush().unwrap();
            desk.disk.does(Does::Refuses(kind));
            way(desk.folder.path());
            // However often it is tried.
            for _ in 0..5 {
                let refused = desk.keeper.close(LONG).err();
                assert!(is(&refused, kind), "{what}: {refused:?}");
            }
            desk.writes(20);
            assert!(is(&desk.flush().err(), kind), "{what}");
            desk.disk.does(Does::Works);
            assert_eq!(desk.keeper.close(LONG), Ok(vec![]), "{what}");
            desk.close_and_check();
        }
    }
}

/// Nothing has to be saved when all of it is there, so closing needs no disk that keeps anything new. It only
/// has to answer.
#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn closing_needs_no_new_file_when_everything_is_there() {
    for does in [Does::Refuses(FULL), Does::Refuses(BROKEN), Does::Hangs] {
        let pace = Pace {
            look: quick().look,
            ..patient()
        };
        let mut desk = Desk::either("closing-replaced", 85, pace);
        desk.writes(120);
        desk.flush().unwrap();
        desk.disk.does(does);
        REPLACED.1(desk.folder.path());
        desk.until("trouble is told", |now| now.last_trouble.is_some());
        if does == Does::Hangs {
            desk.disk.is_stuck();
            let late = desk.keeper.close(Duration::from_millis(20));
            assert!(late.is_err(), "{late:?}");
        } else {
            let closed = desk.keeper.close(LONG);
            assert_eq!(closed.map(|left| left.len()), Ok(4), "{does:?}");
        }
        desk.disk.does(Does::Works);
        desk.keeper.close(LONG).unwrap();
        let problems = desk.problems(desk.folder.path().to_owned());
        assert_eq!(problems, Vec::<String>::new(), "{does:?}");
    }
}

/// The same when there is no time for it. It is tried all the same.
#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn closing_says_when_there_is_no_time_to_save_files_that_are_gone() {
    let soon = Duration::from_millis(20);
    for (n, (what, way)) in WAYS.into_iter().enumerate() {
        for limit in [Duration::ZERO, soon] {
            let mut desk = Desk::either("closing-late", 80 + n as u64, patient());
            desk.writes(120);
            desk.flush().unwrap();
            desk.disk.does(Does::Hangs);
            way(desk.folder.path());
            for _ in 0..2 {
                let late = desk.keeper.close(limit);
                assert!(late.is_err(), "{what}: {late:?}");
            }
            desk.writes(20);
            desk.disk.does(Does::Works);
            // Nobody has to ask for it once more.
            desk.until_kept();
            desk.close_and_check();
        }
    }
}

/// Whether SQLite keeps other processes out of the history that is used. It would not notice if that ended: a
/// process loses its locks on a file as soon as it closes that file anywhere.
///
/// The list of locks is read in pieces, and can leave out one that is held while others come and go. So this looks
/// more than once. A lock that is lost does not come back.
#[cfg(target_os = "linux")]
fn is_locked(path: &Path) -> std::io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let file = format!(":{} ", std::fs::metadata(path)?.ino());
    let own = format!(" {} ", std::process::id());
    Ok((0..50).any(|_| {
        let locks = std::fs::read_to_string("/proc/locks").unwrap();
        let mut locks = locks.lines();
        locks.any(|lock| lock.contains(&file) && lock.contains(&own))
    }))
}

/// The thread that writes looks for it, so it does not begin another file just then. It may be about to: whoever deletes the
/// files one after the other can still be at it when the first new one is in use.
#[cfg(target_os = "linux")]
#[track_caller]
fn assert_locked(desk: &Desk, round: usize) {
    desk.bell.until("the file in use is there", || {
        let look = |history: &History| is_locked(history.database().path()).ok();
        let is_locked = desk.keeper.ask(LONG, look).unwrap();
        assert_ne!(is_locked, Some(false), "{round}");
        is_locked.is_some()
    });
}

/// The files that are held for saving them are closed before the same history is opened again.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "only Linux says who has locked a file: see another_process_is_kept_out_and_leaves_everything_when_it_is_killed"
)]
fn no_other_process_gets_in_after_files_were_held() {
    #[cfg(target_os = "linux")]
    is_always_locked(Desk::either("locks", 87, quick()));
}

#[cfg(target_os = "linux")]
fn is_always_locked(mut desk: Desk) {
    for round in 0..30 {
        desk.writes(40);
        desk.flush().unwrap();
        assert_locked(&desk, round);
        if round % 3 > 0 {
            WAYS[round % 4].1(desk.folder.path());
            desk.until("it is noticed", |now| now.last_trouble.is_some());
            desk.until_kept();
            desk.bell.until("the rest has come over", || {
                files(desk.folder.path(), "set-aside", "").is_empty()
            });
            assert_locked(&desk, round);
        }
        desk.reopens(quick());
        desk.writes(1);
        desk.until_kept();
        assert_locked(&desk, round);
    }
    desk.close_and_check();
}

/// Closing takes a while, and somebody opens the same history before it is over. The first keeper has closed the
/// database by then, but still holds its files. If the second one could have them already, it would lose its lock as
/// soon as the first one lets go of them, and another program could write into the same file.
#[test]
fn a_history_is_not_opened_while_the_keeper_before_is_ending() {
    let mut desk = Desk::either("ending", 88, quick());
    desk.writes(40);
    desk.flush().unwrap();
    // The last thing that is done when the database is closed does not come to an end.
    let (stuck, is_stuck) = mpsc::channel();
    let (go, goes) = mpsc::channel::<()>();
    let mark = desk.folder.mark();
    desk.disk.before_each(Some(Box::new(move |step| {
        if *step == Step::Flush(mark.clone()) {
            stuck.send(()).unwrap();
            goes.recv().unwrap();
        }
    })));
    let first = desk.keeper.clone();
    let closing = std::thread::spawn(move || first.close(LONG));
    is_stuck.recv_timeout(LONG).unwrap();
    desk.kept = None;
    #[cfg(target_os = "linux")]
    assert!(!is_locked(&desk.folder.history(1)).unwrap());

    // The same folder has other names too, and one of them goes through a link. Making that takes a right on Windows.
    let link = desk.scratch.path().join("link");
    #[cfg(unix)]
    std::os::unix::fs::symlink(desk.folder.path(), &link).unwrap();
    #[cfg(not(unix))]
    let link = desk.scratch.path().join("projects/../projects/salt");
    for path in [desk.folder.path(), &link] {
        let second = opens(&Folder::new(path), hasty(), &desk.bell);
        assert_eq!(second.err(), Some(Fault::StillClosing), "{path:?}");
    }
    let folder = Folder::new(desk.folder.path());
    let bell = Arc::clone(&desk.bell);
    let opening = std::thread::spawn(move || opens(&folder, quick(), &bell));
    std::thread::sleep(Duration::from_millis(20));
    go.send(()).unwrap();
    assert_eq!(closing.join().unwrap(), Ok(vec![]));
    desk.keeper = opening.join().unwrap().unwrap();
    desk.resumes();
    desk.writes(20);
    desk.flush().unwrap();
    #[cfg(target_os = "linux")]
    assert_locked(&desk, 0);
    desk.close_and_check();
}

/// Waits hardly at all for somebody who is closing the same history.
fn hasty() -> Pace {
    Pace {
        closing: Duration::from_millis(50),
        ..quick()
    }
}

/// When the time for closing is over, nothing is begun any more that takes long. Whoever opens the history next does not
/// have to wait until everything is in one file.
#[test]
fn closing_begins_nothing_more_when_its_time_is_over() {
    let mut desk = Desk::either("time-is-over", 90, quick());
    desk.writes(300);
    desk.flush().unwrap();
    // From now on nothing comes back from the disk that has to be on it.
    desk.disk.flusher(Does::Works);
    desk.disk.flushes(Does::Hangs);
    let left = desk.keeper.close(Duration::ZERO).unwrap();
    assert!(left.contains(&Chore::CloseFile), "{left:?}");
    desk.kept = None;
    let folder = Folder::new(desk.folder.path());
    desk.keeper = opens(&folder, quick(), &desk.bell).unwrap();
    assert_eq!(desk.keeper.found(), Default::default());
    desk.resumes();
    desk.writes(20);
    desk.flush().unwrap();
    desk.close_and_check();
}

/// The disk takes more than a second for the last thing that it was asked for before the time was over.
#[test]
fn opening_waits_until_the_keeper_before_has_closed_the_history() {
    let mut desk = Desk::either("waits", 91, quick());
    desk.writes(40);
    desk.flush().unwrap();
    desk.disk.writes(Does::Hangs);
    desk.keeper.close(Duration::ZERO).unwrap();
    desk.disk.is_stuck();
    desk.kept = None;
    let folder = Folder::new(desk.folder.path());
    let bell = Arc::clone(&desk.bell);
    let opening = std::thread::spawn(move || opens(&folder, quick(), &bell));
    std::thread::sleep(Duration::from_millis(1_500));
    desk.disk.does(Does::Works);
    desk.keeper = opening.join().unwrap().unwrap();
    desk.resumes();
    desk.close_and_check();
}

/// Leaving is not closing. As long as something is not on the disk, closing says so, and when the disk works again, it
/// all gets there.
#[test]
fn a_history_that_was_left_goes_on_trying() {
    let mut desk = Desk::either("left", 93, quick());
    desk.writes(40);
    desk.flush().unwrap();
    desk.disk.does(Does::Hangs);
    desk.writes(20);
    desk.keeper.leave();
    let soon = Duration::from_millis(50);
    assert_eq!(desk.keeper.close(soon), Err(Fault::NoAnswer));
    let second = opens(&Folder::new(desk.folder.path()), hasty(), &desk.bell);
    assert_eq!(second.err(), Some(Fault::StillClosing));
    desk.disk.does(Does::Works);
    assert_eq!(desk.keeper.close(LONG), Ok(vec![]));
    let path = desk.folder.path().to_owned();
    assert_eq!(desk.problems(path), Vec::<String>::new());
}

/// A second process with a history of its own, and how many edits are in it.
struct Other {
    process: std::process::Child,
    folder: PathBuf,
    edits: u64,
    /// With everything that the process leaves behind.
    _scratch: Scratch,
}

const OTHER: &str = "ECRIT_OTHER_PROCESS";

impl Other {
    /// `does` is what it does in the end, before it waits to be killed.
    fn that(does: &str) -> Self {
        let scratch = Scratch::new(does);
        let mut process = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "a_process_with_a_history", "--nocapture"])
            .env(OTHER, does)
            .env("ECRIT_TEST_DISK", scratch.path())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let said = std::io::BufReader::new(process.stdout.take().unwrap());
        let ready = std::io::BufRead::lines(said).find_map(|line| {
            let line = line.unwrap();
            let (edits, folder) = line.split_once("ready ")?.1.split_once(' ')?;
            Some((edits.parse().unwrap(), PathBuf::from(folder)))
        });
        let (edits, folder) = ready.unwrap();
        Self {
            process,
            folder,
            edits,
            _scratch: scratch,
        }
    }

    fn is_killed(&mut self) {
        self.process.kill().unwrap();
        self.process.wait().unwrap();
    }
}

impl Drop for Other {
    fn drop(&mut self) {
        self.is_killed();
    }
}

/// Not a test of its own: the second process of the ones below.
#[test]
fn a_process_with_a_history() {
    let Some(does) = std::env::var_os(OTHER) else {
        return;
    };
    let mut desk = Desk::either("other", 92, quick());
    desk.writes(40);
    desk.flush().unwrap();
    desk.disk.writes(Does::Hangs);
    match does.to_str().unwrap() {
        "writes" => {}
        "closes" => drop(desk.keeper.close(Duration::ZERO).unwrap()),
        "leaves" => {
            desk.writes(1);
            let refused = desk.keeper.close(Duration::from_millis(50));
            assert_eq!(refused, Err(Fault::NoAnswer));
            desk.keeper.leave();
        }
        other => panic!("{other}"),
    }
    println!("ready 40 {}", desk.folder.path().display());
    std::thread::sleep(LONG);
}

/// Somebody may still write there, so there is nothing to wait for.
#[test]
fn a_history_that_another_process_has_open_is_refused_at_once() {
    let other = Other::that("writes");
    let began = Instant::now();
    let refused = opens(&Folder::new(&other.folder), quick(), &Arc::default());
    let took = began.elapsed();
    assert_eq!(refused.err(), Some(Fault::InUse));
    assert!(took < quick().closing / 2, "{took:?}");
}

/// The writer has closed the window, and the program behind it is still busy with the disk when the script is opened again.
#[test]
fn a_history_that_another_process_is_closing_is_waited_for() {
    for does in ["closes", "leaves"] {
        let mut other = Other::that(does);
        let folder = Folder::new(&other.folder);
        let refused = opens(&folder, hasty(), &Arc::default());
        assert_eq!(refused.err(), Some(Fault::StillClosing), "{does}");

        let (again, bell) = (folder.clone(), Arc::default());
        let opening = std::thread::spawn(move || opens(&again, quick(), &bell));
        std::thread::sleep(Duration::from_millis(500));
        assert!(!opening.is_finished(), "{does}");
        other.is_killed();
        let keeper = opening.join().unwrap().unwrap();
        let edits = keeper.standing().handed_over;
        assert_eq!(edits, other.edits, "{does}");
        assert!(keeper.found().findings.lost.is_empty(), "{does}");
        // The control: with somebody who may write, the same folder is refused again.
        let third = History::open(&folder);
        assert_eq!(third.err(), Some(Fault::InUse), "{does}");
        keeper.close(LONG).unwrap();
    }
}

/// A mistake in Écrit itself comes back every time. It is tried again now and then, and not all the time.
#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn a_panic_while_files_that_are_gone_are_saved_does_not_come_back_at_once() {
    let mut desk = Desk::either("panic-gone", 86, quick());
    desk.writes(120);
    desk.flush().unwrap();
    desk.disk.does(Does::Panics);
    WAYS[2].1(desk.folder.path());
    desk.until("it has panicked", |now| {
        matches!(now.last_trouble, Some(Fault::Panicked(_)))
    });
    let before = desk.disk.asked_so_far();
    std::thread::sleep(Duration::from_millis(50));
    let asked = desk.disk.asked_so_far() - before;
    let closed = desk.keeper.close(LONG);
    assert!(matches!(closed, Err(Fault::Panicked(_))), "{closed:?}");
    desk.disk.does(Does::Works);
    desk.until_kept();
    desk.close_and_check();
    assert!(asked < 100, "{asked}");
}

/// Nobody closes the history. The threads still save what they have, before they end.
#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn files_that_are_gone_are_saved_when_the_keeper_is_dropped() {
    for (n, (what, way)) in WAYS.into_iter().enumerate() {
        for refused in [0, 1, 2] {
            let pace = Pace {
                retry: quick().retry,
                ..patient()
            };
            let mut desk = Desk::either("dropped-gone", 90 + n as u64, pace);
            desk.writes(120);
            desk.flush().unwrap();
            if refused > 0 {
                desk.disk.does(Does::Refuses([FULL, BROKEN][refused - 1]));
            }
            way(desk.folder.path());
            desk.kept = None;
            let other = Scratch::new("other");
            let other = opens(&Folder::new(other.path()), quick(), &Arc::default()).unwrap();
            drop(std::mem::replace(&mut desk.keeper, other));
            if refused > 0 {
                let before = desk.disk.asked_so_far();
                std::thread::sleep(Duration::from_millis(50));
                // It rests longer and longer, or it would keep the computer busy for nothing.
                let asked = desk.disk.asked_so_far() - before;
                assert!(asked < 100, "{what}, {refused}: {asked}");
                desk.disk.does(Does::Works);
            }
            // The threads have it too.
            let bell = Arc::clone(&desk.bell);
            bell.until("the threads have ended", || Arc::strong_count(&bell) == 2);
            let problems = desk.problems(desk.folder.path().to_owned());
            assert_eq!(problems, Vec::<String>::new(), "{what}, {refused}");
        }
    }
}

/// The disk is full, and the app lets go of the history without closing it. What is only in memory by then is kept as
/// soon as there is room.
#[test]
fn what_is_only_in_memory_is_kept_after_the_keeper_is_dropped() {
    for (n, what) in ["writing", "flushing", "closing"].into_iter().enumerate() {
        let pace = Pace {
            retry: quick().retry,
            flush: if what == "closing" {
                LONG
            } else {
                quick().flush
            },
            ..patient()
        };
        let mut desk = Desk::either("dropped-full", 96 + n as u64, pace);
        desk.writes(60);
        desk.flush().unwrap();
        match what {
            "writing" => desk.disk.writes(Does::Refuses(FULL)),
            _ => desk.disk.flushes(Does::Refuses(FULL)),
        }
        desk.writes(60);
        if what == "closing" {
            // Nothing is flushed by itself so soon, so nobody knows about the disk yet.
            desk.until("they are written", |now| now.committed == now.handed_over);
        } else {
            assert_eq!(desk.flush(), Err(Fault::Full), "{what}");
        }
        desk.kept = None;
        let other = Desk::either("another", 1, quick()).keeper;
        drop(std::mem::replace(&mut desk.keeper, other));

        // There is no room for a while. It does not keep the computer busy.
        let before = desk.disk.asked_so_far();
        std::thread::sleep(Duration::from_millis(50));
        let asked = desk.disk.asked_so_far() - before;
        assert!(asked < 100, "{what}: {asked}");
        desk.disk.does(Does::Works);
        let bell = Arc::clone(&desk.bell);
        bell.until("the threads have ended", || Arc::strong_count(&bell) == 2);
        // Not only in the file, but also on the disk after a power cut.
        let (last, said) = (desk.handed.len() as u64, desk.folder.read_mark());
        let is_flushed = matches!(said, Ok(Said::Flushed(_, reach)) if reach.edit == last);
        assert!(is_flushed, "{what}: {said:?}");
        let problems = desk.problems(desk.folder.path().to_owned());
        assert_eq!(problems, Vec::<String>::new(), "{what}");
    }
}

/// Erasing brings everything that stays into another file, and the old one may be gone by then.
#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn erasing_loses_nothing_else_when_the_files_are_gone() {
    for (n, (what, way)) in WAYS.into_iter().enumerate() {
        for number in 0.. {
            let mut desk = Desk::either("erasing-gone", 100 + n as u64, patient());
            desk.writes(120);
            desk.flush().unwrap();
            let path = desk.folder.path().to_owned();
            let is_done = Arc::new(AtomicBool::new(false));
            let done = Arc::clone(&is_done);
            desk.disk.before_write(number, move || {
                way(&path);
                done.store(true, Ordering::Relaxed);
            });
            // If something is gone, it may have to be begun again first.
            desk.bell
                .until("it is erased", || desk.keeper.erase(50, &[], LONG).is_ok());
            desk.keeper.close(LONG).unwrap();
            let (history, findings) = History::open(&desk.folder).unwrap().unwrap();
            assert_eq!(findings, Findings::default(), "{what}, {number}");
            let rows = history.database().all_rows().unwrap();
            let rows: Vec<u64> = rows.iter().map(|row| row.id).collect();
            let last = desk.handed.len() as u64;
            let first = desk.end(50) + 1;
            assert_eq!(rows, (first..=last).collect::<Vec<_>>(), "{what}, {number}");
            let recalled = history.recall(None, 10).unwrap().unwrap();
            let project = desk.writer.session.project();
            assert_eq!(recalled.past.project(), project, "{what}, {number}");
            if !is_done.load(Ordering::Relaxed) {
                assert!(number > 3, "{what}: only {number} writes");
                break;
            }
        }
    }
}

/// The files go while the history is being closed already, and cannot be saved. Then it is not closed.
#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn files_that_go_while_closing_are_saved_later() {
    for (n, (what, way)) in WAYS.into_iter().enumerate() {
        for does in [Does::Refuses(FULL), Does::Refuses(BROKEN), Does::Hangs] {
            let (mut number, mut limit) = (0, LONG);
            if does == Does::Hangs {
                limit = Duration::from_millis(60);
            }
            loop {
                // Nothing is written before it is closed.
                let pace = Pace {
                    quiet: LONG,
                    ..patient()
                };
                let mut desk = Desk::either("closing-later", 110 + n as u64, pace);
                desk.writes(60);
                desk.flush().unwrap();
                let (path, disk) = (desk.folder.path().to_owned(), Arc::clone(&desk.disk));
                // Whether it has happened. `None` when it is too late for it.
                let happened = Arc::new(Mutex::new(Some(false)));
                let happens = Arc::clone(&happened);
                desk.disk.before_write(number, move || {
                    if let Some(happens) = &mut *happens.lock().unwrap() {
                        way(&path);
                        disk.does(does);
                        *happens = true;
                    }
                });
                // What was not noticed in time may have been deleted right after closing.
                let closed = desk.keeper.close(limit);
                let is_done = happened.lock().unwrap().take().unwrap();
                if !is_done && limit < LONG && closed != Ok(vec![]) {
                    // The computer is so busy that the time was over before that write.
                    limit *= 4;
                    continue;
                }
                let is_refused = is_done && does != Does::Hangs;
                assert!(
                    closed.is_err() || !is_refused,
                    "{what}, {number}: {closed:?}"
                );
                assert_eq!(desk.flush(), Err(CLOSED));
                desk.disk.does(Does::Works);
                let closed = desk.keeper.close(LONG);
                let told = format!("{what}, {number}, {does:?}: {closed:?}");
                assert_done(&desk, &closed.expect(&told), &told);
                let problems = desk.problems(desk.folder.path().to_owned());
                assert_eq!(problems, Vec::<String>::new(), "{what}, {number}, {does:?}");
                if !is_done {
                    assert!(number > 2, "{what}: only {number} writes");
                    break;
                }
                number += 1;
            }
        }
    }
}

/// A desk whose disk has refused for long, while many edits were made.
fn with_waiting_edits(name: &str) -> Desk {
    let mut desk = Desk::either(name, 24, quick());
    desk.writes(100);
    desk.flush().unwrap();
    desk.disk.does(Does::Refuses(BROKEN));
    desk.writes(5_000);
    desk
}

/// Several can wait for a flush, such as a save and the page. Each of them relies on the answer that it gets.
#[test]
fn everyone_who_waits_for_a_flush_hears_when_all_is_there() {
    let desk = with_waiting_edits("all-hear");
    let answers: Vec<_> = std::thread::scope(|scope| {
        let ask = || {
            // While there is trouble a flush waits for one attempt only.
            loop {
                match desk.flush() {
                    Err(Fault::Disk(_)) => std::thread::sleep(Duration::from_millis(1)),
                    other => return other,
                }
            }
        };
        let asks: Vec<_> = (0..3).map(|_| scope.spawn(ask)).collect();
        std::thread::sleep(Duration::from_millis(20));
        desk.disk.does(Does::Works);
        asks.into_iter().map(|ask| ask.join().unwrap()).collect()
    });
    assert_eq!(answers, vec![Ok(desk.standing().handed_over); 3]);
    desk.close_and_check();
}

/// Nothing is tried again by itself while a test runs, only because somebody asks.
fn tries_only_when_asked() -> Pace {
    Pace {
        retry: LONG * 10,
        ..quick()
    }
}

/// The disk has refused to begin a new file, and works again. The thread that writes is still removing what is left of that
/// file, and takes note of the refusal only after it was sent on. The other end hears whenever a file is begun after this.
fn refused_but_not_noted(desk: &mut Desk) -> (mpsc::Sender<()>, mpsc::Receiver<()>) {
    let (held, is_held) = mpsc::channel();
    let (go, goes) = mpsc::channel();
    let (begins, begun) = mpsc::channel();
    let disk = Arc::downgrade(&desk.disk);
    let (mut is_refused, mut is_first) = (false, true);
    desk.disk.before_each(Some(Box::new(move |step| {
        let (Step::Commit(path) | Step::Remove(path)) = step else {
            return;
        };
        if path.extension().is_none_or(|end| end != "new") {
            return;
        }
        match step {
            Step::Commit(_) if is_first => {
                (is_first, is_refused) = (false, true);
                disk.upgrade().unwrap().writes(Does::RefusesOnce(BROKEN));
            }
            Step::Remove(_) if is_refused => {
                is_refused = false;
                held.send(()).unwrap();
                goes.recv().unwrap();
            }
            // What was left of an earlier attempt goes first of all.
            Step::Remove(_) if !is_first => drop(begins.send(())),
            _ => {}
        }
    })));
    desk.disk.in_use(Does::RefusesOnce(BROKEN));
    desk.writes(1);
    is_held.recv_timeout(LONG).unwrap();
    (go, begun)
}

/// Asks for something on another thread, and gives that enough time to be waiting for the answer.
fn is_asked<T: Send + 'static>(
    desk: &Desk,
    asks: impl FnOnce(&Keeper) -> T + Send + 'static,
) -> std::thread::JoinHandle<T> {
    let keeper = desk.keeper.clone();
    let (begins, began) = mpsc::channel();
    let asking = std::thread::spawn(move || {
        begins.send(()).unwrap();
        asks(&keeper)
    });
    began.recv().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(!asking.is_finished());
    asking
}

/// Somebody asks while an attempt is going on that the disk has refused already. That says nothing about the disk as it is
/// now. So another attempt follows at once, and only that is the answer.
#[test]
fn an_attempt_from_before_is_no_answer() {
    type First = fn(&mut Desk);
    type Asks = fn(&Keeper) -> Result<(), Fault>;
    let ways: [(&str, First, Asks); 5] = [
        ("flush", |_| {}, |keeper| keeper.flush(LONG).map(drop)),
        (
            "erase",
            |_| {},
            |keeper| keeper.erase(0, &[], LONG).map(drop),
        ),
        (
            "resume",
            |desk| desk.kept = None,
            |keeper| keeper.resume(None, LONG).map(drop),
        ),
        ("close", |_| {}, |keeper| keeper.close(LONG).map(drop)),
        (
            "close-left",
            |desk| desk.keeper.leave(),
            |keeper| keeper.close(LONG).map(drop),
        ),
    ];
    let answers = ways.map(|(what, first, asks)| {
        let mut desk = Desk::either(what, 94, tries_only_when_asked());
        desk.writes(20);
        desk.flush().unwrap();
        let (go, _begun) = refused_but_not_noted(&mut desk);
        first(&mut desk);
        let asking = is_asked(&desk, asks);
        go.send(()).unwrap();
        let answer = asking.join().unwrap();
        if answer.is_ok() {
            desk.keeper.close(LONG).unwrap();
            let problems = desk.problems(desk.folder.path().to_owned());
            assert_eq!(problems, Vec::<String>::new(), "{what}");
        }
        (what, answer)
    });
    assert_eq!(answers, ways.map(|(what, ..)| (what, Ok(()))));
}

/// The same when the file was begun only just now, and what was going on is a flush of it, or a write into it.
#[test]
fn a_flush_from_before_is_no_answer() {
    type Sets = fn(&Disk, Does);
    let refuses = Does::RefusesOnce(BROKEN);
    let ways: [(&str, Sets, Does); 3] = [
        ("flush-before", Disk::flusher, refuses),
        ("write-before", Disk::in_use, refuses),
        ("mistake-before", Disk::flusher, Does::PanicsOnce),
    ];
    let answers = ways.map(|(what, sets, then)| {
        let mut desk = Desk::either(what, 95, tries_only_when_asked());
        desk.writes(20);
        desk.flush().unwrap();
        desk.disk.in_use(Does::RefusesOnce(BROKEN));
        desk.writes(1);
        desk.flush().unwrap();
        assert_eq!(number(&desk), 2, "{what}");
        sets(&desk.disk, Does::Hangs);
        desk.writes(5);
        desk.disk.is_stuck();
        let asking = is_asked(&desk, |keeper| keeper.flush(LONG));
        sets(&desk.disk, then);
        let answer = asking.join().unwrap();
        if answer.is_ok() {
            assert_eq!(number(&desk), 3, "{what}");
            desk.close_and_check();
        }
        (what, answer.map(drop))
    });
    assert_eq!(answers, ways.map(|(what, ..)| (what, Ok(()))));
}

/// A new file is begun because somebody asks, and is given up for something that is older than the question: the thread that
/// flushes was still busy with the file before, and makes a mistake there. Then they need not wait until it would be time for
/// the next attempt.
#[test]
fn a_new_file_that_is_given_up_for_an_old_mistake_is_followed_by_another() {
    let mut desk = Desk::either("old-mistake", 97, tries_only_when_asked());
    desk.writes(20);
    desk.flush().unwrap();
    desk.disk.in_use(Does::RefusesOnce(BROKEN));
    desk.writes(1);
    desk.flush().unwrap();
    desk.disk.flusher(Does::Hangs);
    desk.writes(5);
    desk.disk.is_stuck();
    desk.disk.in_use(Does::RefusesOnce(BROKEN));
    desk.writes(1);
    desk.until("the second file is given up", |now| {
        matches!(now.keeping, Keeping::NotKept(_))
    });
    // All edits are flushed with a new file, but not what is known about other files.
    let file = known(desk.writer.session.draft(), 1, FileState::Read, 1, "Salt");
    desk.keeper.add_file(file).unwrap();
    let asking = is_asked(&desk, |keeper| keeper.flush(LONG));
    desk.until("there is a third file", |now| {
        !matches!(now.keeping, Keeping::NotKept(_))
    });
    desk.disk.flusher(Does::PanicsThenHangs);
    desk.until("the third file is given up", |now| now.mistake.is_some());
    desk.until("there is a fourth file", |now| {
        !matches!(now.keeping, Keeping::NotKept(_))
    });
    desk.disk.flusher(Does::Works);
    assert_eq!(asking.join().unwrap().map(drop), Ok(()));
    assert_eq!(number(&desk), 4);
    desk.close_and_check();
}

/// While the disk refuses, whoever asks hears that after one new attempt, and never waits longer than they said.
#[test]
fn one_more_attempt_is_enough_for_an_answer() {
    let mut desk = Desk::either("one-more", 96, tries_only_when_asked());
    desk.writes(20);
    desk.flush().unwrap();
    let (go, begun) = refused_but_not_noted(&mut desk);
    // The attempt does not end.
    let began = Instant::now();
    let refused = desk.keeper.flush(Duration::from_millis(50));
    assert!(matches!(refused, Err(Fault::Disk(_))), "{refused:?}");
    assert!(began.elapsed() < LONG / 2);
    assert!(begun.try_recv().is_err());

    let asking = is_asked(&desk, |keeper| keeper.flush(LONG));
    desk.disk.does(Does::Refuses(BROKEN));
    let began = Instant::now();
    go.send(()).unwrap();
    let refused = asking.join().unwrap();
    assert!(matches!(refused, Err(Fault::Disk(_))), "{refused:?}");
    // It would say the same when its time is over.
    assert!(began.elapsed() < LONG / 2);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(begun.try_iter().count(), 1);
    desk.disk.before_each(None);
    desk.disk.does(Does::Works);
    desk.flush().unwrap();
    desk.close_and_check();
}

/// Closing is refused as long as the edits are only in memory, and nothing is closed then.
#[test]
fn closing_waits_for_edits_that_are_only_in_memory() {
    let desk = with_waiting_edits("close-waits");
    assert!(matches!(desk.keeper.close(LONG), Err(Fault::Disk(_))));
    assert_eq!(desk.keeper.found().findings, Findings::default());
    desk.disk.does(Does::Works);
    desk.until_kept();
    desk.close_and_check();
}

/// The file could be written all the time, only never flushed. So another one is begun, and all edits are there once.
#[test]
fn edits_that_were_never_flushed_come_once_into_the_next_file() {
    let mut desk = Desk::either("came-back", 25, quick());
    desk.writes(100);
    desk.flush().unwrap();
    desk.disk.flushes(Does::Hangs);
    for _ in 0..30 {
        desk.writes(100);
        desk.until("they are written", |now| now.committed == now.handed_over);
    }
    assert_eq!(desk.standing().flushed, 100);
    desk.disk.flushes(Does::Refuses(BROKEN));
    desk.until("there is trouble", |now| now.troubles == 1);
    desk.disk.does(Does::Works);
    let flushed = loop {
        match desk.flush() {
            Err(Fault::Disk(_)) => std::thread::sleep(Duration::from_millis(1)),
            other => break other,
        }
    };
    assert_eq!(flushed, Ok(desk.standing().handed_over));
    assert_eq!(desk.standing().flushed, desk.standing().handed_over);
    assert_eq!(desk.keeper.found().findings, Findings::default());
    desk.close_and_check();
}

/// The disk is too full for the second copy, which is then tried again later. The points in the history
/// itself are another matter: without them the project would not open quickly any more.
#[test]
fn only_the_second_copy_waits_when_there_is_no_room_for_it() {
    let pace = Pace {
        retry: LONG,
        copy_every: 70,
        pack: 20,
        ..quick()
    };
    let mut desk = Desk::either("no-second-copy", 41, pace);
    // One is wanted whenever a project is closed. It may come at once, so it is refused before that.
    desk.disk.second_copy(Does::RefusesOnce(FULL));
    desk.kept = None;
    desk.resumes();
    desk.disk.has_refused_second_copy();
    for _ in 0..10 {
        desk.writes(50);
        desk.flush().unwrap();
    }
    let far = desk.keeper.ask(LONG, move |history| {
        let stretch = |to| history.database().stretch(to, None).unwrap().unwrap();
        (0..=500).map(|to| to - stretch(to).start()).max()
    });
    // So many are written at once at most, and then so many again.
    assert!(far.clone().unwrap().unwrap() <= 140, "{far:?}");
    assert!(!desk.folder.second_copy().exists());
    desk.close_and_check();
}

/// There is room again, and nobody has to do anything for it.
#[test]
fn a_second_copy_that_failed_is_made_later() {
    let mut desk = Desk::either("second-copy-later", 42, quick());
    desk.kept = None;
    desk.disk.refuses_second_copy(FULL);
    let copy = desk.folder.second_copy();
    desk.bell.until("there is a second copy", || copy.exists());
    assert_eq!(desk.standing().troubles, 0);
    desk.close_and_check();
}

/// Somebody puts another history into the folder: under an old name, in the place of the one that is used, or where
/// the next opening looks first.
fn puts_another(history: &Path, folder: &Path, which: usize) {
    let used = Folder::new(folder).list().ok();
    let used = used.and_then(|listing| listing.histories.first().copied());
    let number = [Some(1), used, Some(90)][which].unwrap_or(1);
    let new = folder.join("new");
    // There may be no folder at the moment.
    let copied = std::fs::copy(history, &new);
    let _ = copied.and_then(|_| std::fs::rename(new, folder.join(format!("history-{number}.db"))));
}

/// What is left when the app is killed, and how many edits were in the folder before that.
type Killed = Arc<Mutex<Option<(usize, Scratch)>>>;

/// Whatever was there once is still there, and nothing is called lost.
fn assert_survived(desk: &Desk, killed: &Killed, what: &str) -> bool {
    let Some((safe, left)) = killed.lock().unwrap().take() else {
        return false;
    };
    let opened = History::open(&Folder::new(left.path())).unwrap();
    let (history, found) = opened.expect(what);
    assert!(found.lost.is_empty(), "{what}: {found:?}");
    let rows = history.database().all_rows().unwrap();
    for (number, record) in &desk.handed[..safe] {
        let row = rows.binary_search_by_key(number, |row| row.id);
        let row = &rows[row.unwrap_or_else(|_| panic!("{what}: {number} is gone"))];
        let is_same = row.seq == record.seq && row.session == record.session.to_string();
        assert!(is_same, "{what}: {number} is another edit");
    }
    true
}

/// The disk does whatever it likes, and somebody deletes the files or puts others there, again and again. Whenever
/// closing says that it is done, everything is there. And once everything is in the folder, the app can be killed at
/// any moment until somebody touches the files again.
fn somebody_does_whatever(rounds: std::ops::Range<u64>) {
    let mut other = Desk::either("another", 299, quick());
    other.writes(90);
    other.kept = None;
    other.keeper.close(LONG).unwrap();
    let other = other.folder.history(1);
    let aside: Way = |path| removes(path, "set-aside", "");
    let mut kills = 0;
    for round in rounds {
        let pace = Pace {
            copy_every: 37,
            pack: 10,
            look: [LONG, quick().look][round as usize % 2],
            ..impatient()
        };
        let mut desk = Desk::either("random-gone", 300 + round, pace);
        let killed = Killed::default();
        for step in 0..12 {
            let does = match desk.random.below(8) {
                0 => Does::Hangs,
                1 => Does::Refuses(FULL),
                2 => Does::Refuses(BROKEN),
                3 => Does::RefusesOnce(FULL),
                4 => Does::RefusesOnce(BROKEN),
                _ => Does::Works,
            };
            desk.disk.does(does);
            // If closing is not over yet, nothing can be written any more, but files can still go.
            if desk.keeper.flush(Duration::ZERO) != Err(CLOSED) {
                let edits = desk.random.below(30);
                desk.writes(edits);
            }
            let path = desk.folder.path().to_owned();
            if desk.random.one_in(3) {
                desk.disk.is_left_alone();
                desk.disk.does(Does::Works);
                // It may not have been noticed yet that something is gone. Only what is there can stay there.
                let is_there = |desk: &Desk| {
                    let copy = left_behind(desk.folder.path());
                    let opened = History::open(&Folder::new(copy.path())).unwrap();
                    opened.is_some_and(|(history, found)| {
                        let newest = history.database().newest();
                        newest == desk.handed.len() as u64 && found.lost.is_empty()
                    })
                };
                let is_safe = desk.flush().is_ok() && is_there(&desk);
                if is_safe {
                    let (safe, mut left) = (desk.handed.len(), desk.random.below(8));
                    let (killed, path) = (Arc::clone(&killed), path.clone());
                    desk.disk.before_each(Some(Box::new(move |_| {
                        if left == 0 {
                            *killed.lock().unwrap() = Some((safe, left_behind(&path)));
                        }
                        left = left.wrapping_sub(1);
                    })));
                }
                desk.disk.does(does);
                if is_safe {
                    // Something to do, and some time for it.
                    desk.writes(20);
                    std::thread::sleep(Duration::from_millis(desk.random.below(8) as u64));
                }
            }
            if desk.random.one_in(2) {
                desk.disk.before_each(None);
                kills += u32::from(assert_survived(&desk, &killed, &format!("round {round}")));
                let ways = [WAYS[0].1, WAYS[1].1, WAYS[2].1, WAYS[3].1, aside];
                let (which, number) = (desk.random.below(8), desk.random.below(6));
                let other = other.clone();
                let way = move |path: &Path| match ways.get(which) {
                    Some(way) => way(path),
                    None => puts_another(&other, path, which - 5),
                };
                match number {
                    // While the threads do whatever they are at.
                    0 | 1 => way(&path),
                    _ => desk.disk.before_write(number - 2, move || way(&path)),
                }
            }
            if step > 5 || desk.random.one_in(6) {
                let limit = Duration::from_millis([0, 1, 5, 20][desk.random.below(4)]);
                if desk.keeper.close(limit).is_ok() {
                    break;
                }
            }
        }
        // Nobody does anything after that.
        desk.disk.is_left_alone();
        desk.disk.before_each(None);
        kills += u32::from(assert_survived(&desk, &killed, &format!("round {round}")));
        desk.disk.does(Does::Works);
        desk.bell
            .until("it is closed", || desk.keeper.close(LONG).is_ok());
        let mut problems = desk.problems(desk.folder.path().to_owned());
        // If there was no time to begin a new file, that is told, and so is another history. Nothing is lost.
        let is_told = |found: &String| {
            let mut known = ["The file is gone.", "Another history was in the folder."].iter();
            known.any(|known| found.contains(known)) && found.contains("lost: Numbers([])")
        };
        problems.retain(|problem| !is_told(problem));
        assert_eq!(problems, Vec::<String>::new(), "round {round}");
    }
    println!("killed {kills} times");
    assert!(kills > 5, "{kills}");
}

#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn whatever_somebody_does_closing_loses_nothing() {
    somebody_does_whatever(0..20 * times());
}

#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn whatever_else_somebody_does_closing_loses_nothing() {
    somebody_does_whatever(20 * times()..40 * times());
}

/// The disk does whatever it likes, and in the end everything is there. Half of the time that is so without holding any file,
/// as on Windows, where nothing puts right afterwards what went wrong with the names.
#[test]
fn whatever_the_disk_does_nothing_is_lost() {
    for round in 0..16 * times() {
        let pace = Pace {
            copy_every: 37,
            pack: 10,
            ..impatient()
        };
        let as_on_windows = round % 4 > 1;
        println!("round {round}, as on Windows: {as_on_windows}");
        let mut desk = if as_on_windows {
            Desk::either_as_on_windows("random", 100 + round, pace)
        } else {
            Desk::either("random", 100 + round, pace)
        };
        let (send, crashes) = std::sync::mpsc::channel();
        for _ in 0..40 {
            let does = match desk.random.below(11) {
                0 => Does::Hangs,
                1 => Does::Refuses(FULL),
                2 => Does::Refuses(BROKEN),
                3 => Does::RefusesOnce(FULL),
                4 => Does::RefusesOnce(BROKEN),
                5 => Does::PanicsOnce,
                6 => Does::RefusesSomeNames(FULL),
                7 => Does::RefusesSomeNames(BROKEN),
                _ => Does::Works,
            };
            match desk.random.below(3) {
                0 => desk.disk.writes(does),
                1 => desk.disk.flushes(does),
                _ => desk.disk.does(does),
            }
            let edits = desk.random.below(30);
            desk.writes(edits);
            match desk.random.below(6) {
                0 => drop(desk.keeper.flush(Duration::from_millis(3))),
                1 if !cfg!(windows) && !as_on_windows => {
                    let _ = std::fs::remove_file(desk.folder.path().join("flushed"));
                }
                2 => std::thread::sleep(Duration::from_millis(desk.random.below(12) as u64)),
                _ => {}
            }
            // A crash at any moment leaves everything that was committed.
            let (keeper, path) = (desk.keeper.clone(), desk.folder.path().to_owned());
            let send = send.clone();
            desk.disk.between_writes(move || {
                let committed = keeper.standing().committed;
                let _ = send.send((committed, left_behind(&path)));
            });
        }
        // Only one that has not run yet still holds on to the keeper.
        desk.disk.is_left_alone();
        drop(send);
        for (committed, left) in crashes {
            let opened = History::open(&Folder::new(left.path())).unwrap();
            let newest = opened.map_or(0, |(history, _)| history.database().newest());
            assert!(
                newest >= committed,
                "round {round}: {newest} of {committed}"
            );
        }
        desk.disk.does(Does::Works);
        desk.until_kept();
        let found = desk.keeper.found().findings;
        let there = names(desk.folder.path());
        assert!(found.lost.is_empty(), "{found:?}, and there is {there:#?}");
        desk.close_and_check();
    }
}
