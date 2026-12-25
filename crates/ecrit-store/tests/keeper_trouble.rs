// SPDX-License-Identifier: GPL-3.0-or-later
//! What the threads do when something goes wrong while someone writes. Each kind of trouble has a control
//! that shows what happens without it, or without the keeper.
mod common;

use std::io::ErrorKind;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use common::core::{Writer, small_script};
use common::desk::{Desk, Disk, Does, LONG, impatient, opens, quick};
use common::{Life, Scratch, Story, known, left_behind, names, times};
use ecrit_store::history::Fault;
use ecrit_store::history::folder::{Folder, Said};
use ecrit_store::history::keeper::{Keeping, Pace};
use ecrit_store::history::open::{Beginning, Findings, History};
use ecrit_store::history::rows::{Copy, FileState};

const FULL: ErrorKind = ErrorKind::StorageFull;
const BROKEN: ErrorKind = ErrorKind::Other;

/// Something that is done to the files of a history behind its back.
type Way = fn(&Path);

/// The number of the file that was flushed last.
fn number(desk: &Desk) -> u32 {
    match desk.folder.read_mark().unwrap() {
        Said::Flushed(number, _) => number,
        said => panic!("{said:?}"),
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
        let mut desk = Desk::new("fault", seed, quick());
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

/// The control for all of this: without the keeper, one refused write is one lost edit.
#[test]
fn without_a_keeper_a_fault_costs_an_edit() {
    let mut desk = Desk::new("control", 6, quick());
    desk.writes(30);
    let life = Life::new("control-life", Story::new(1, 1));
    let scripts = [Copy::of(
        &ecrit_core::Document::new(desk.writer.session.draft(), small_script()),
        0,
        0,
        true,
    )
    .unwrap()];
    let beginning = Beginning {
        scripts: &scripts,
        ..Default::default()
    };
    let folder = &life.folder;
    let mut history = History::begin(folder, &beginning).unwrap();
    for (number, record) in &desk.handed {
        if *number != 20 {
            let database = history.database_mut();
            let id = database.newest() + 1;
            let record = Arc::clone(record);
            let stored = ecrit_store::history::format::Stored {
                id,
                at_ms: 1,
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
            .any(|problem| problem.contains("No script") || problem.contains("script is"))
    );
}

/// After a failed flush nobody knows what is on the disk. So every edit since the last good one is still in
/// memory, also those that were written, and nothing of the old file is needed for them.
#[test]
fn a_failed_flush_costs_nothing_even_if_the_old_file_is_unreadable() {
    let mut desk = Desk::new("unreadable", 25, quick());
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
    let draft = desk.writer.session.draft();
    let newest = desk.standing().handed_over;
    let known = desk.keeper.ask(LONG, move |history| {
        let recalled = history.recall(draft, 1).unwrap().unwrap();
        recalled.start
    });
    assert!(known.unwrap() <= flushed && newest > flushed + 60);
    desk.keeper.close(LONG).unwrap();
}

/// The disk stays full, or broken. Everything waits in memory, and goes on by itself.
#[test]
fn it_is_tried_again_until_it_works() {
    for (seed, kind) in [(7, FULL), (8, BROKEN)] {
        let mut desk = Desk::new("again", seed, quick());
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
    let mut desk = Desk::new("at-once", 29, pace);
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
    let mut desk = Desk::new("meanwhile", 9, quick());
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
        let mut desk = Desk::new("old-flush", 26, quick());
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
    let mut desk = Desk::new("comes-back", 27, Pace { retry, ..quick() });
    desk.writes(20);
    desk.flush().unwrap();
    let start = std::time::Instant::now();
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
    let mut desk = Desk::new("files", 28, quick());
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
    let mut desk = Desk::new("files-flush", 34, quick());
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
        let left = Scratch::new("left");
        let new = desk.folder.history(round as u32 + 1);
        let name = new.file_name().unwrap().to_str().unwrap();
        for name in [format!("{name}-wal"), name.to_owned()] {
            std::fs::copy(new.with_file_name(&name), left.path().join(&name)).unwrap();
        }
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

/// Someone deletes or replaces the files while they are open.
#[test]
fn a_file_that_is_deleted_or_replaced_is_noticed_and_written_again() {
    if cfg!(windows) {
        // There nobody can do that to a file that is open.
        return;
    }
    let ways: [(&str, Way); 5] = [
        // The control: other files are nobody's business.
        ("nothing", |path| {
            std::fs::write(path.join("notes.txt"), "x").unwrap()
        }),
        ("the file", |path| {
            std::fs::remove_file(path.join("history-1.db")).unwrap()
        }),
        ("the wal", |path| {
            std::fs::remove_file(path.join("history-1.db-wal")).unwrap()
        }),
        ("all", |path| std::fs::remove_dir_all(path).unwrap()),
        ("replaced", |path| {
            let (own, other) = (path.join("history-1.db"), path.join("other"));
            std::fs::copy(&own, &other).unwrap();
            std::fs::rename(other, own).unwrap();
        }),
    ];
    for (n, (what, way)) in ways.into_iter().enumerate() {
        for is_writing in [false, true] {
            let mut desk = Desk::new("deleted", 10 + n as u64, quick());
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
    let mut desk = Desk::new("second", 20, quick());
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
        let mut desk = Desk::new("panic", seed, quick());
        for _ in 0..3 {
            desk.writes(40);
            desk.flush().unwrap();
            let file = number(&desk);
            if writes {
                desk.disk.writes(Does::PanicsOnce);
            } else {
                desk.disk.flushes(Does::PanicsOnce);
            }
            desk.writes(40);
            desk.bell
                .until("a new file is begun", || number(&desk) > file);
            let last = desk.standing().last_trouble;
            assert!(matches!(last, Some(Fault::Panicked(_))), "{last:?}");
            desk.until_kept();
        }
        desk.close_and_check();
    }
    // The app itself makes a mistake when it is called.
    let mut desk = Desk::new("panic-app", 23, quick());
    let other = common::Scratch::new("panic-app-other");
    let disk = Disk::new();
    let folder = disk.folder(other.path());
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let keeper = ecrit_store::history::keeper::Keeper::open(&folder, "", "", quick(), move || {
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

/// The disk is gone for so long that not every edit has room. The script is whole all the same, and what is
/// missing is told.
#[test]
fn when_too_many_edits_wait_the_oldest_make_room() {
    for hangs in [true, false] {
        let pace = Pace {
            most: 1_000,
            // One is due as soon as the disk answers, before anything else is written.
            copy_every: 1,
            ..quick()
        };
        let mut desk = Desk::new("many", 24, pace);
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
        let script = desk.writer.session.document().clone();
        let bell = Arc::clone(&desk.bell);
        desk.disk.does(Does::Works);
        desk.until_kept();
        // What is lost is known when everything else has come over.
        bell.until("everything else has come over", || {
            let taken = desk.keeper.ask(LONG, |h| h.database().takes_over());
            taken == Ok(Ok(None))
        });
        if hangs {
            assert_eq!(desk.standing().last_trouble, Some(Fault::TooMany));
        }
        // Whoever relies on a flush learns that it was not for all of them, and when the writer knows that
        // too, it counts again.
        assert_eq!(desk.flush(), Err(Fault::TooMany));
        let found = desk.keeper.found().findings;
        desk.keeper.acknowledge(&found).unwrap();
        assert_eq!(desk.flush(), Ok(handed));
        let lost = found.lost;
        assert!(lost.last().unwrap() < handed - 900, "{lost}");
        assert!(lost.count() > 1_000 && lost.count() <= 4_200, "{lost}");
        desk.writes(10);
        let script_now = desk.writer.session.document().clone();
        assert_ne!(script, script_now);
        desk.keeper.close(LONG).unwrap();
        let folder = Folder::new(desk.folder.path());
        let (history, _) = History::open(&folder).unwrap().unwrap();
        let recalled = history.recall(script.draft(), 1).unwrap().unwrap();
        assert_eq!(recalled.past.document(), &script_now);
        assert_eq!(history.database().lost(), &lost);
        let rows = history.database().all_rows().unwrap();
        assert_eq!(rows.len() as u64 + lost.count(), desk.handed.len() as u64);
    }
}

/// The disk refuses something before anyone has noticed that the file was deleted. What is in it can still be
/// read, as long as nobody closes it.
#[test]
#[cfg(unix)]
fn a_deleted_file_is_saved_whatever_goes_wrong_first() {
    let pace = Pace {
        flush: LONG,
        look: LONG,
        ..quick()
    };
    let mut desk = Desk::new("deleted-refused", 26, pace);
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

/// A desk whose disk has refused for so long that some of its edits are nowhere any more.
fn with_dropped_edits(name: &str) -> Desk {
    let pace = Pace {
        most: 1_000,
        ..quick()
    };
    let mut desk = Desk::new(name, 24, pace);
    desk.writes(100);
    desk.flush().unwrap();
    desk.disk.does(Does::Refuses(BROKEN));
    desk.writes(5_000);
    desk
}

/// Several can wait for a flush, such as a save and the page. Each of them relies on the answer that it gets.
#[test]
fn everyone_who_waits_for_a_flush_hears_that_edits_are_gone() {
    let desk = with_dropped_edits("all-hear");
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
    assert_eq!(answers, vec![Err(Fault::TooMany); 3]);
    // By then it is known which ones, and that is what the writer has to see.
    let found = desk.keeper.found().findings;
    assert!(found.lost.count() > 1_000, "{found:?}");
    assert_eq!(desk.flush(), Err(Fault::TooMany));
    // The first of them alone is not all.
    let some = Findings {
        lost: "1-500".parse().unwrap(),
        ..Findings::default()
    };
    desk.keeper.acknowledge(&some).unwrap();
    assert_eq!(desk.flush(), Err(Fault::TooMany));
    desk.keeper.acknowledge(&found).unwrap();
    assert_eq!(desk.flush(), Ok(desk.standing().handed_over));
}

/// Closing says that every edit is on the disk, so it must not hide that some are not.
#[test]
fn closing_says_that_edits_are_gone() {
    let desk = with_dropped_edits("close-hears");
    desk.disk.does(Does::Works);
    let closed = loop {
        match desk.keeper.close(LONG) {
            Err(Fault::Disk(_)) => std::thread::sleep(Duration::from_millis(1)),
            other => break other,
        }
    };
    assert_eq!(closed, Err(Fault::TooMany));
    let found = desk.keeper.found().findings;
    assert!(found.lost.count() > 1_000, "{found:?}");
    // Nothing is closed, and everything else is there.
    assert_eq!(desk.standing().keeping, Keeping::Kept);
    assert_eq!(desk.keeper.close(LONG), Err(Fault::TooMany));
    desk.keeper.acknowledge(&found).unwrap();
    desk.keeper.close(LONG).unwrap();
    let (history, findings) = History::open(&desk.folder).unwrap().unwrap();
    assert_eq!(findings, Findings::default());
    assert_eq!(history.database().lost(), &found.lost);
}

/// The file could be written all the time, only never flushed. So all that had to make room is still in it.
#[test]
fn edits_that_made_room_and_came_back_are_no_reason_to_worry() {
    let pace = Pace {
        most: 1_000,
        ..quick()
    };
    let mut desk = Desk::new("came-back", 25, pace);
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

/// The disk is too full for the second copy, which is then tried again later. The full copies in the history
/// itself are another matter: without them the script would not open quickly any more.
#[test]
fn only_the_second_copy_waits_when_there_is_no_room_for_it() {
    let pace = Pace {
        retry: LONG,
        copy_every: 70,
        pack: 20,
        ..quick()
    };
    let mut desk = Desk::new("no-second-copy", 41, pace);
    // One is wanted whenever a draft is closed.
    let other = Writer::new(small_script());
    drop(desk.keeper.begin(&other.session).unwrap());
    desk.disk.refuses_second_copy(FULL);
    for _ in 0..10 {
        desk.writes(50);
        desk.flush().unwrap();
    }
    let draft = desk.writer.session.draft();
    let far = desk.keeper.ask(LONG, move |history| {
        let stretch = |to| history.database().stretch(draft, to).unwrap().unwrap();
        (0..=500).map(|to| to - stretch(to).copy_after()).max()
    });
    // So many are written at once at most, and then so many again.
    assert!(far.clone().unwrap().unwrap() <= 140, "{far:?}");
    assert!(!desk.folder.second_copy().exists());
    desk.close_and_check();
}

/// There is room again, and nobody has to do anything for it.
#[test]
fn a_second_copy_that_failed_is_made_later() {
    let desk = Desk::new("second-copy-later", 42, quick());
    let other = Writer::new(small_script());
    drop(desk.keeper.begin(&other.session).unwrap());
    desk.disk.refuses_second_copy(FULL);
    let copy = desk.folder.second_copy();
    desk.bell.until("there is a second copy", || copy.exists());
    assert_eq!(desk.standing().troubles, 0);
    desk.close_and_check();
}

/// The disk does whatever it likes, and in the end everything is there.
#[test]
fn whatever_the_disk_does_nothing_is_lost() {
    for round in 0..12 * times() {
        let pace = Pace {
            copy_every: 37,
            pack: 10,
            ..impatient()
        };
        let mut desk = Desk::new("random", 100 + round, pace);
        let (send, crashes) = std::sync::mpsc::channel();
        for _ in 0..40 {
            let does = match desk.random.below(9) {
                0 => Does::Hangs,
                1 => Does::Refuses(FULL),
                2 => Does::Refuses(BROKEN),
                3 => Does::RefusesOnce(FULL),
                4 => Does::RefusesOnce(BROKEN),
                5 => Does::PanicsOnce,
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
                1 if !cfg!(windows) => {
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
        desk.disk.between_writes(|| {});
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
        assert!(
            desk.keeper.found().findings.lost.is_empty(),
            "round {round}"
        );
        desk.close_and_check();
    }
}
