// SPDX-License-Identifier: GPL-3.0-or-later
//! Damage that is met on the way to a script: the history is opened all the same, it is told, and whoever
//! opens a draft waits for the repair and learns nothing else of it.
mod common;

use std::io::ErrorKind;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use common::desk::{Desk, Does, LONG, opens, quick};
use common::{Scratch, known, left_behind};
use ecrit_store::history::Fault;
use ecrit_store::history::folder::Folder;
use ecrit_store::history::keeper::{Chore, Keeping, Pace};
use ecrit_store::history::open::{Findings, History};
use ecrit_store::history::rows::FileState;

/// One session of 200 edits that was closed, with a few full copies, and one row about a file.
fn closed(name: &str) -> Desk {
    let pace = Pace {
        copy_every: 70,
        ..quick()
    };
    let mut desk = Desk::new(name, 3, pace);
    // The full copies are made between the edits.
    for _ in 0..4 {
        desk.writes(50);
        desk.flush().unwrap();
        desk.keeper.ask(LONG, |_| {}).unwrap();
    }
    desk.kept = None;
    let draft = desk.writer.session.draft();
    let file = known(draft, 1, FileState::Read, 1, "Salt");
    desk.keeper.add_file(file).unwrap();
    desk.keeper.close(LONG).unwrap();
    desk
}

/// These tests copy a folder while a keeper is at work in it. Files that were copied before and after a change
/// would show a state that never was, and so would a copy without the file that has just gone.
#[test]
fn what_is_left_behind_was_there_at_one_moment() {
    let (folder, other) = (Scratch::new("moment"), Scratch::new("moment-new"));
    let file = |n: u64| folder.path().join(format!("{n:02}"));
    // The files are changed one after another, so an earlier one is never behind a later one.
    let changes = |round: u64| {
        for n in 0..20 {
            let new = other.path().join("new");
            std::fs::write(&new, round.to_string()).unwrap();
            // On Windows nobody can do that while it is being copied.
            while std::fs::remove_file(file(n)).is_err() && file(n).exists() {}
            while std::fs::rename(&new, file(n)).is_err() {}
        }
    };
    changes(0);
    let is_over = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for round in 1.. {
                changes(round);
                std::thread::sleep(Duration::from_millis(round % 8));
                if is_over.load(Ordering::Relaxed) {
                    return;
                }
            }
        });
        let copies: Vec<_> = (0..40)
            .map(|_| std::panic::catch_unwind(|| left_behind(folder.path())))
            .collect();
        is_over.store(true, Ordering::Relaxed);
        for copy in copies {
            let copy = copy.expect("a file has gone meanwhile");
            let round = |n: u64| std::fs::read_to_string(copy.path().join(format!("{n:02}")));
            let rounds: Vec<u64> = (0..20)
                .filter_map(|n| round(n).ok()?.parse().ok())
                .collect();
            assert!(rounds.len() >= 19, "{rounds:?}");
            assert!(rounds.is_sorted_by(|a, b| a >= b), "{rounds:?}");
            assert!(rounds[0] - rounds[rounds.len() - 1] <= 1, "{rounds:?}");
        }
    });
}

/// Values that nothing else depends on, or that are only looked at after the file has been opened.
#[test]
fn a_changed_value_anywhere_does_not_keep_the_history_shut() {
    let desk = closed("changed-value");
    let draft = desk.writer.session.draft();
    for change in [
        "UPDATE sessions SET app = 'x'",
        "UPDATE sessions SET session = 'x'",
        "UPDATE sessions SET closed_ms = closed_ms + 1",
        "UPDATE sessions SET crc = crc + 1",
        "UPDATE copies SET draft = 'x' WHERE after_id = 0",
        "UPDATE copies SET draft = 'x'",
        "UPDATE copies SET draft = x'ff' WHERE after_id = 0",
        "UPDATE copies SET draft = CAST(x'ff80' AS TEXT) WHERE after_id = 0",
        "UPDATE copies SET after_id = -1 WHERE after_id = 0",
        "UPDATE copies SET after_id = 'x' WHERE after_id = 0",
        "UPDATE copies SET data = 'x'",
        "UPDATE meta SET value = 'x' WHERE key = 'project'",
        "UPDATE meta SET value = 'x' WHERE key = 'number'",
        "UPDATE meta SET value = 'x' WHERE key = 'follows'",
        "UPDATE meta SET value = 'x' WHERE key = 'format'",
        "UPDATE meta SET crc = 1",
        "UPDATE packs SET session = 'x'",
        "UPDATE packs SET first_id = 2",
        "UPDATE files SET size = 0",
        "UPDATE files SET draft = 'x'",
    ] {
        let left = left_behind(desk.folder.path());
        let folder = Folder::new(left.path());
        let conn = rusqlite::Connection::open(folder.history(1)).unwrap();
        assert!(conn.execute(change, []).unwrap() > 0, "{change}");
        drop(conn);
        let keeper = opens(&folder, quick(), &desk.bell);
        let keeper = keeper.unwrap_or_else(|fault| panic!("{change}: {fault:?}"));
        let resumed = keeper.resume(draft, LONG).unwrap();
        let resumed = resumed.unwrap_or_else(|| panic!("{change}: the draft is gone"));
        let script = desk.writer.session.document();
        assert_eq!(resumed.session.document(), script, "{change}");
        assert!(!resumed.is_older);
        drop(resumed);
        // At the latest when all of it is looked through.
        desk.bell.until("the damage is told", || {
            keeper.found().findings.damaged.is_some()
        });
        desk.bell.until("all of it has come over", || {
            keeper.ask(LONG, |history| history.database().takes_over()) == Ok(Ok(None))
        });
        keeper.acknowledge(&keeper.found().findings).unwrap();
        keeper.close(LONG).unwrap();
        // What was repaired stays repaired.
        let (history, findings) = History::open(&folder).unwrap().unwrap();
        assert_eq!(findings, Findings::default(), "{change}");
        assert_eq!(history.database().all_rows().unwrap().len(), 200);
        drop(history);
        let _ = std::fs::remove_dir_all(left.path());
    }
}

/// Making the second copy looks at every byte. What that finds is told, also when it is the last thing that
/// happens.
#[test]
fn damage_that_is_found_on_closing_is_told() {
    let desk = closed("damage-closing");
    let left = left_behind(desk.folder.path());
    let folder = Folder::new(left.path());
    let conn = rusqlite::Connection::open(folder.history(1)).unwrap();
    let change = "UPDATE copies SET at_ms = 1 WHERE after_id = (SELECT min(after_id) FROM copies)";
    assert_eq!(conn.execute(change, []), Ok(1));
    drop(conn);
    // It is closed before there is a quiet moment to look.
    let pace = Pace {
        quiet: LONG,
        ..quick()
    };
    let keeper = opens(&folder, pace, &desk.bell).unwrap();
    assert_eq!(keeper.found().findings, Findings::default());
    let left = keeper.close(LONG).unwrap();
    assert_eq!(left, [Chore::SecondCopy]);
    let standing = keeper.standing();
    assert_eq!(standing.troubles, 1);
    assert!(matches!(standing.last_trouble, Some(Fault::Damaged(_))));
    // An app that is closing has no window any more, so it is told the next time at the latest.
    let found = keeper.found().findings;
    assert!(found.damaged.is_some());
    drop(keeper);
    let (_, findings) = History::open(&folder).unwrap().unwrap();
    assert_eq!(findings, found);
}

/// What there is to tell about a folder as it is now, if the app is killed.
fn told_after_a_kill(desk: &Desk) -> Findings {
    let left = left_behind(desk.folder.path());
    History::open(&Folder::new(left.path())).unwrap().unwrap().1
}

/// The app may show it much later than the history was repaired, or be killed before it does.
#[test]
fn what_was_found_is_told_until_the_app_has_shown_it() {
    let mut desk = closed("shown");
    std::fs::remove_file(desk.folder.second_copy()).unwrap();
    let conn = rusqlite::Connection::open(desk.folder.history(1)).unwrap();
    let change = "UPDATE packs SET data = zeroblob(9)";
    assert!(conn.execute(change, []).unwrap() > 0);
    drop(conn);
    desk.keeper = opens(&desk.folder, quick(), &desk.bell).unwrap();
    let found = desk.keeper.found().findings;
    assert!(found.damaged.is_some() && found.lost.count() > 100);
    assert_eq!(told_after_a_kill(&desk), found);
    desk.keeper.close(LONG).unwrap();
    let refused = desk.keeper.acknowledge(&found);
    assert!(matches!(refused, Err(Fault::Misuse(_))), "{refused:?}");
    desk.keeper = opens(&desk.folder, quick(), &desk.bell).unwrap();
    assert_eq!(desk.keeper.found().findings, found);

    // There is trouble before it is shown, and the app is killed as soon as there is a new file.
    let file = |n| known(desk.writer.session.draft(), n, FileState::Read, 1, "Salt");
    desk.disk.in_use(Does::RefusesOnce(ErrorKind::Other));
    desk.keeper.add_file(file(2)).unwrap();
    desk.until("there was trouble", |now| now.troubles == 1);
    desk.until_kept();
    assert_eq!(told_after_a_kill(&desk), found);

    // Half of it is on the screen.
    let half = Findings {
        lost: "1-50".parse().unwrap(),
        ..Findings::default()
    };
    desk.keeper.acknowledge(&half).unwrap();
    let rest = Findings {
        lost: found.lost.without(&half.lost),
        ..found.clone()
    };
    assert_eq!(desk.keeper.found().findings, rest);
    desk.flush().unwrap();
    assert_eq!(told_after_a_kill(&desk), rest);

    // The disk does not answer. Saying that it was shown does not wait for that, and it counts afterwards.
    desk.disk.does(Does::Refuses(ErrorKind::Other));
    desk.keeper.add_file(file(3)).unwrap();
    desk.until("there is trouble", |now| {
        matches!(now.keeping, Keeping::NotKept(_))
    });
    desk.keeper.acknowledge(&found).unwrap();
    assert_eq!(desk.keeper.found().findings, Findings::default());
    assert_eq!(told_after_a_kill(&desk), rest);
    desk.disk.does(Does::Works);
    desk.until_kept();
    desk.flush().unwrap();
    assert_eq!(told_after_a_kill(&desk), Findings::default());
    desk.keeper.close(LONG).unwrap();
}

/// Damage that is only met while the app is in use is as good a reason to tell the writer.
#[test]
fn damage_that_is_met_later_is_told_after_a_kill() {
    let mut desk = closed("met-later");
    let conn = rusqlite::Connection::open(desk.folder.history(1)).unwrap();
    let change = "UPDATE copies SET at_ms = 1 WHERE after_id = (SELECT min(after_id) FROM copies)";
    assert_eq!(conn.execute(change, []), Ok(1));
    drop(conn);
    desk.keeper = opens(&desk.folder, quick(), &desk.bell).unwrap();
    desk.until("the damage is met", |now| now.troubles == 1);
    desk.until_kept();
    let found = desk.keeper.found().findings;
    assert!(found.damaged.is_some(), "{found:?}");
    assert!(told_after_a_kill(&desk).damaged.is_some());
    desk.keeper.close(LONG).unwrap();
    assert!(told_after_a_kill(&desk).damaged.is_some());
}

/// The index is what a full copy is looked up in. When its page says that it has no entries, the draft is
/// still there, and nobody may be told that there never was one.
#[test]
fn an_index_that_lost_its_entries_hides_nothing() {
    let desk = closed("empty-index");
    let conn = rusqlite::Connection::open(desk.folder.history(1)).unwrap();
    let query = "SELECT rootpage FROM sqlite_schema WHERE type = 'index'";
    let mut query = conn.prepare(query).unwrap();
    let pages = query.query_map([], |row| row.get(0)).unwrap();
    let pages: Vec<u32> = pages.map(Result::unwrap).collect();
    drop(query);
    drop(conn);
    assert_eq!(pages.len(), 4);
    for page in pages {
        let left = left_behind(desk.folder.path());
        let folder = Folder::new(left.path());
        let mut bytes = std::fs::read(folder.history(1)).unwrap();
        let count = (page as usize - 1) * 4096 + 3;
        assert!(bytes[count + 1] > 0);
        bytes[count..count + 2].fill(0);
        std::fs::write(folder.history(1), bytes).unwrap();
        let keeper = opens(&folder, quick(), &desk.bell).unwrap();
        let resumed = keeper.resume(desk.writer.session.draft(), LONG).unwrap();
        let resumed = resumed.expect("the draft is there");
        assert_eq!(resumed.session.document(), desk.writer.session.document());
        drop(resumed);
        desk.bell.until("the damage is told", || {
            keeper.found().findings.damaged.is_some()
        });
        keeper.close(LONG).unwrap();
    }
}

/// The index says of a full copy that it is an older one. Whoever goes back from copy to copy must not come
/// past it again and again.
#[test]
fn an_index_with_a_wrong_number_does_not_lead_in_a_circle() {
    let pace = Pace {
        copy_every: 10,
        ..quick()
    };
    let mut desk = Desk::new("wrong-index", 3, pace);
    for _ in 0..12 {
        desk.writes(10);
        desk.flush().unwrap();
        desk.keeper.ask(LONG, |_| {}).unwrap();
    }
    desk.kept = None;
    desk.keeper.close(LONG).unwrap();
    let draft = desk.writer.session.draft();
    // How the index writes it: four bytes that say what follows, the number of the edit, and the draft.
    let name = draft.to_string();
    let bytes = std::fs::read(desk.folder.history(1)).unwrap();
    let entries = bytes.windows(5 + name.len()).enumerate();
    let entries = entries.filter(|(_, part)| part.starts_with(&[4, 1, 0x4d, 1]));
    let entries = entries.filter(|(_, part)| part[4] > 1 && part.ends_with(name.as_bytes()));
    let entries: Vec<usize> = entries.map(|(at, _)| at).collect();
    assert!(entries.len() > 5, "{entries:?}");
    for entry in entries {
        let left = left_behind(desk.folder.path());
        let folder = Folder::new(left.path());
        let mut bytes = bytes.clone();
        bytes[entry + 4] = 0;
        std::fs::write(folder.history(1), bytes).unwrap();
        let keeper = opens(&folder, quick(), &desk.bell).unwrap();
        let resumed = keeper.resume(draft, LONG).unwrap();
        let resumed = resumed.expect("the draft is there");
        assert_eq!(resumed.session.document(), desk.writer.session.document());
        drop(resumed);
        desk.bell.until("the damage is told", || {
            keeper.found().findings.damaged.is_some()
        });
        keeper.close(LONG).unwrap();
    }
}

/// The history was repaired a moment ago, so the next time it waits before it tries again. Someone who opens
/// a draft meanwhile is no reason to say that there is none.
#[test]
fn opening_a_draft_waits_for_the_repair() {
    let mut desk = Desk::new("waits", 4, quick());
    desk.writes(100);
    desk.keeper.close(LONG).unwrap();
    desk.kept = None;
    let pace = Pace {
        retry: LONG * 10,
        ..quick()
    };
    let draft = desk.writer.session.draft();
    desk.keeper = opens(&desk.folder, pace, &desk.bell).unwrap();
    // There was trouble, and then again. Now it waits for a long time.
    for trouble in 1..=2 {
        desk.disk.in_use(Does::RefusesOnce(ErrorKind::Other));
        let file = known(draft, trouble, FileState::Read, 1, "Salt");
        desk.keeper.add_file(file).unwrap();
        desk.until("there was trouble", |now| now.last_trouble.is_some());
        if trouble == 1 {
            desk.until_kept();
        }
    }
    let why = Fault::from(std::io::Error::from(ErrorKind::Other));
    desk.until_not_kept(&why);
    let start = std::time::Instant::now();
    let resumed = desk.keeper.resume(draft, LONG).unwrap().unwrap();
    assert_eq!(resumed.session.document(), desk.writer.session.document());
    assert!(start.elapsed() < LONG);
    assert_eq!(desk.standing().keeping, Keeping::Kept);
    // If it does not work, that is told, and nobody waits for ever.
    desk.disk.does(Does::Refuses(ErrorKind::StorageFull));
    let file = known(draft, 3, FileState::Read, 1, "Salt");
    desk.keeper.add_file(file).unwrap();
    desk.until_not_kept(&Fault::Full);
    drop(resumed);
    let refused = desk.keeper.resume(draft, LONG).err();
    assert_eq!(refused, Some(Fault::Full));
    desk.disk.does(Does::Hangs);
    let refused = desk.keeper.resume(draft, Duration::from_millis(50)).err();
    assert!(refused.is_some());
    desk.disk.does(Does::Works);
}
