// SPDX-License-Identifier: GPL-3.0-or-later
//! Damage that is met on the way to a script: the history is opened all the same, it is told, and whoever
//! opens a draft waits for the repair and learns nothing else of it.
mod common;

use std::cell::Cell;
use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::desk::{Desk, Does, LONG, opens, quick};
use common::{Scratch, check, known, left_behind, left_behind_of, names, seal};
use ecrit_core::PartId;
use ecrit_store::history::Fault;
use ecrit_store::history::folder::Folder;
use ecrit_store::history::keeper::{Chore, Keeping, Pace, Resumed};
use ecrit_store::history::numbers::HIGHEST;
use ecrit_store::history::open::{Findings, History};
use ecrit_store::history::rows::FileState;

/// One session of 200 edits that was closed, with a few points, and one row about a file. It is of one draft or of a
/// project of several parts.
fn closed(name: &str, is_film: bool) -> Desk {
    let pace = Pace {
        copy_every: 70,
        ..quick()
    };
    let mut desk = match is_film {
        true => Desk::of_film(name, 3, pace),
        false => Desk::new(name, 3, pace),
    };
    // The points are made between the edits.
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
    let folder = Scratch::new("moment");
    let write = |name, what| std::fs::write(folder.path().join(name), what).unwrap();
    ["a", "b", "c"].iter().for_each(|name| write(name, "old"));
    // Every file is read before the next one is asked for.
    let asked = Cell::new(0);
    let left = left_behind_of(folder.path(), |name| {
        asked.set(asked.get() + 1);
        match (asked.get(), name) {
            (2, "b") => ["a", "b"].iter().for_each(|name| write(name, "new")),
            (9, "c") => std::fs::remove_file(folder.path().join("c")).unwrap(),
            _ => {}
        }
        true
    });
    assert_eq!(names(left.path()), ["a", "b"]);
    for name in ["a", "b"] {
        let copied = std::fs::read_to_string(left.path().join(name)).unwrap();
        assert_eq!(copied, "new", "{name}");
    }
    // After both changes it was begun again.
    assert_eq!(asked.get(), 6 + 3 + 4);
}

/// Values that nothing else depends on, or that are only looked at after the file has been opened.
#[test]
fn a_changed_value_anywhere_does_not_keep_the_history_shut() {
    a_value_is_changed(false);
}

#[test]
fn a_changed_value_anywhere_does_not_keep_a_project_shut() {
    a_value_is_changed(true);
}

fn a_value_is_changed(is_film: bool) {
    let desk = closed("changed-value", is_film);
    let draft = desk.writer.session.draft();
    for change in [
        "UPDATE sessions SET app = 'x'",
        "UPDATE sessions SET session = 'x'",
        "UPDATE sessions SET closed_ms = closed_ms + 1",
        "UPDATE sessions SET crc = crc + 1",
        "UPDATE copies SET part = CAST(rowid AS TEXT) WHERE after_id = 0",
        "UPDATE copies SET part = CAST(rowid AS TEXT)",
        "UPDATE copies SET part = CAST(rowid AS BLOB) WHERE after_id = 0",
        "UPDATE copies SET part = CAST(x'ff80' AS TEXT) || rowid WHERE after_id = 0",
        "UPDATE copies SET after_id = -1 WHERE after_id = 0",
        "UPDATE copies SET after_id = 'x' WHERE after_id = 0",
        "UPDATE copies SET version = version + 1",
        "UPDATE copies SET data = 'x'",
        "UPDATE points SET open = 'x' WHERE after_id = 0",
        "UPDATE points SET open = 'x'",
        "UPDATE points SET open = x'ff'",
        "UPDATE points SET after_id = -1 WHERE after_id = 0",
        "UPDATE points SET after_id = after_id + 1 WHERE after_id = 0",
        "UPDATE points SET starts = 1 - starts",
        "UPDATE points SET starts = 'x'",
        "UPDATE points SET data = 'x'",
        "UPDATE meta SET value = 'x' WHERE key = 'project'",
        "UPDATE meta SET value = 'x' WHERE key = 'number'",
        "UPDATE meta SET value = 'x' WHERE key = 'follows'",
        "UPDATE meta SET value = 'x' WHERE key = 'format'",
        "UPDATE meta SET crc = 1",
        "UPDATE packs SET session = 'x'",
        "UPDATE packs SET first_id = 2",
        "UPDATE files SET size = 0",
        "UPDATE files SET part = 'x'",
    ] {
        let left = left_behind(desk.folder.path());
        let folder = Folder::new(left.path());
        let conn = rusqlite::Connection::open(folder.history(1)).unwrap();
        assert!(conn.execute(change, []).unwrap() > 0, "{change}");
        drop(conn);
        let keeper = opens(&folder, quick(), &desk.bell);
        let keeper = keeper.unwrap_or_else(|fault| panic!("{change}: {fault:?}"));
        let resumed = keeper.resume(Some(draft), LONG).unwrap();
        let resumed = resumed.unwrap_or_else(|| panic!("{change}: the draft is gone"));
        let project = desk.writer.session.project();
        assert_eq!(resumed.session.project(), project, "{change}");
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
        let rows = history.database().all_rows().unwrap();
        assert_eq!(rows.len(), desk.handed.len());
        drop(history);
        let _ = std::fs::remove_dir_all(left.path());
    }
}

/// Making the second copy looks at every byte. What that finds is told, also when it is the last thing that
/// happens.
#[test]
fn damage_that_is_found_on_closing_is_told() {
    let desk = closed("damage-closing", true);
    let left = left_behind(desk.folder.path());
    let folder = Folder::new(left.path());
    let conn = rusqlite::Connection::open(folder.history(1)).unwrap();
    let change = "UPDATE copies SET at_ms = 1 WHERE rowid = (SELECT min(rowid) FROM copies)";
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
    let mut desk = closed("shown", true);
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

/// A draft is gone or older than it was, and the app is killed at any moment while the project is opened. Either the next
/// opening finds that again, or it is written down: the first point of the new session says that all is well.
#[test]
fn which_parts_are_older_is_never_forgotten_by_a_kill() {
    for changes in [
        // Nothing is left of the draft.
        vec!["UPDATE copies SET data = x'00' WHERE part = ?1"],
        // Only what it was in the beginning.
        vec![
            "UPDATE copies SET data = x'00' WHERE part = ?1 AND after_id > 0",
            "UPDATE packs SET data = x'00' WHERE ?1 = ?1",
        ],
    ] {
        let mut desk = closed("forgotten", true);
        std::fs::remove_file(desk.folder.second_copy()).unwrap();
        let draft = desk.writer.session.draft();
        let conn = rusqlite::Connection::open(desk.folder.history(1)).unwrap();
        for change in &changes {
            assert!(conn.execute(change, [draft.to_string()]).unwrap() > 0);
        }
        drop(conn);
        let left = Arc::new(Mutex::new(vec![]));
        let (steps, path) = (Arc::clone(&left), desk.folder.path().to_owned());
        desk.disk.before_each(Some(Box::new(move |_| {
            steps.lock().unwrap().push(left_behind(&path));
        })));
        desk.keeper = opens(&desk.folder, quick(), &desk.bell).unwrap();
        let resumed = desk.keeper.resume(None, LONG).unwrap().unwrap();
        assert!(resumed.is_older);
        desk.keeper.flush(LONG).unwrap();
        desk.disk.before_each(None);
        let left = std::mem::take(&mut *left.lock().unwrap());
        assert!(left.len() > 5, "{}", left.len());
        let mut only_written = 0;
        for (n, left) in left
            .iter()
            .chain([&left_behind(desk.folder.path())])
            .enumerate()
        {
            let opened = History::open(&Folder::new(left.path())).unwrap();
            let (history, findings) = opened.unwrap();
            let (history, more) = history.repair().unwrap();
            let recalled = history.recall(None, 10).unwrap().unwrap();
            let names = |parts: &BTreeSet<PartId>| parts.contains(&draft);
            let is_written = [&findings, &more]
                .iter()
                .any(|found| names(&found.older) || names(&found.missing));
            let is_seen = recalled.older.contains(&draft) || recalled.missing.contains(&draft);
            assert!(is_written || is_seen, "after {n} steps");
            only_written += u32::from(!is_seen);
        }
        assert!(only_written > 0);
        drop(resumed);
        desk.keeper.close(LONG).unwrap();
    }
}

/// The databases in a folder, whatever their names are, without the second copy.
fn databases(desk: &Desk) -> usize {
    let names = names(desk.folder.path()).into_iter();
    names
        .filter(|name| name.ends_with(".db") && name != "second-copy.db")
        .count()
}

/// Opens a history in which something was changed, and goes on in it until nothing is left to be done. No more than one
/// new file may be begun for that beside the one that the opening begins. Says what the project is, and whether edits are
/// still kept.
fn goes_on(desk: &mut Desk, change: &str, sealed: &[&str]) -> (Resumed, bool) {
    let conn = rusqlite::Connection::open(desk.folder.history(1)).unwrap();
    conn.execute_batch(change).unwrap();
    sealed.iter().for_each(|table| seal(&conn, table));
    drop(conn);
    desk.keeper = opens(&desk.folder, quick(), &desk.bell).unwrap();
    let mut resumed = desk.keeper.resume(None, LONG).unwrap().unwrap();
    let at = desk.writer.session.document().paragraphs()[0].id;
    let at = ecrit_core::Place { para: at, at: 0 };
    let typing = ecrit_core::Origin::Typing;
    resumed
        .session
        .replace_range(at, at, "on", typing, 1)
        .unwrap();
    let last = resumed.session.records().last().cloned().unwrap();
    let is_kept = resumed.kept.hand_over(&last).is_ok();
    assert_eq!(desk.keeper.flush(LONG).is_ok(), is_kept);
    desk.bell.until("nothing is left to do", || {
        let asked = desk
            .keeper
            .ask(LONG, |history| history.database().takes_over());
        asked == Ok(Ok(None))
    });
    let standing = desk.keeper.standing();
    assert!(
        databases(desk) <= 3,
        "{standing:?} {:?}",
        names(desk.folder.path())
    );
    (resumed, is_kept)
}

/// A later version of Écrit may have written a point into this file. Nobody can read that here, and the file is
/// damaged somewhere else. That is no reason to begin with the repair again and again.
#[test]
fn a_repair_passes_over_a_point_of_a_later_format() {
    let later = zstd::encode_all(br#"{"format":8,"parts":[]}"#.as_slice(), 3).unwrap();
    let later: String = later.iter().map(|byte| format!("{byte:02x}")).collect();
    let point = format!(
        "UPDATE points SET data = x'{later}' WHERE after_id =
         (SELECT max(after_id) FROM points WHERE after_id < 120)"
    );
    for is_damaged in [true, false] {
        let mut desk = closed("later-point", true);
        std::fs::remove_file(desk.folder.second_copy()).unwrap();
        let damage = "; UPDATE files SET state = 'finished'";
        let change = format!("{point}{}", if is_damaged { damage } else { "" });
        let (resumed, is_kept) = goes_on(&mut desk, &change, &["points"]);
        assert!(is_kept && !resumed.is_older);
        let lost = desk.keeper.found().findings;
        assert!(
            lost.lost.is_empty() && lost.lost_copies.is_empty(),
            "{lost:?}"
        );
        // It is still there, for whoever can read it.
        let count = format!("SELECT count(*) FROM points WHERE data = x'{later}'");
        desk.keeper.close(LONG).unwrap();
        let number = if is_damaged { 2 } else { 1 };
        let conn = rusqlite::Connection::open(desk.folder.history(number)).unwrap();
        let count = conn.query_row(&count, [], |row| row.get::<_, i64>(0));
        assert_eq!(count, Ok(1));
        drop(conn);
        // Looking through all of it at the next opening finds nothing that would begin another file.
        let (mut history, _) = History::open(&desk.folder).unwrap().unwrap();
        assert_eq!(check(&mut history), Ok(()));
    }
}

/// The highest number that there can be, in all places where one says how far the history goes. If there is no number left
/// for another edit, that is said, and nothing is tried again and again.
#[test]
fn a_history_that_has_used_all_numbers_is_read_and_says_so() {
    let point = format!(
        "INSERT INTO points SELECT {HIGHEST}, at_ms, open, starts, data, 0 FROM points
         ORDER BY after_id DESC LIMIT 1"
    );
    let lost = format!("INSERT INTO meta VALUES('lost', '1000-{HIGHEST}', 0)");
    let damage = "UPDATE files SET state = 'finished'";
    let edit = |desk: &Desk| {
        let draft = desk.writer.session.document();
        let (part, version) = (draft.part(), draft.version());
        let place = format!(r#"["{}",0]"#, draft.paragraphs()[0].id);
        let insert = format!(r#"{{"insert_text":{{"at":{place},"text":"a"}}}}"#);
        let edit = format!(r#"{{"before":{place},"after":{place},"commands":[{insert}]}}"#);
        let session = ecrit_core::SessionId::random();
        format!(
            "INSERT INTO records VALUES({HIGHEST}, 1, '{session}', 0, 0, 0, '{part}', {version},
             'typing', NULL, NULL, NULL, '{edit}', 0)"
        )
    };
    for (what, change, table) in [
        ("an edit", None, "records"),
        ("a point", Some(&point), "points"),
        ("lost edits", Some(&lost), "meta"),
    ] {
        for is_damaged in [false, true] {
            let mut desk = closed("numbers", true);
            let change = change.cloned().unwrap_or_else(|| edit(&desk));
            let change = match is_damaged {
                true => format!("{change};{damage}"),
                false => change,
            };
            println!("{what}, damaged: {is_damaged}");
            let (_, is_kept) = goes_on(&mut desk, &change, &[table]);
            assert!(!is_kept, "{what}");
            let standing = desk.keeper.standing().keeping;
            assert!(
                matches!(standing, Keeping::NotKept(Fault::Damaged(_))),
                "{standing:?}"
            );
        }
    }
}

/// A repair begins with a new file. When the disk refuses that, it is told at once, and nothing of it is an answer for whoever
/// asks later.
#[test]
fn a_repair_that_the_disk_refuses_is_told_and_begun_again() {
    let mut desk = closed("refused", true);
    let conn = rusqlite::Connection::open(desk.folder.history(1)).unwrap();
    let change = "UPDATE copies SET data = x'00' WHERE part = ?1";
    let draft = desk.writer.session.draft().to_string();
    assert!(conn.execute(change, [draft]).unwrap() > 0);
    drop(conn);
    // Nothing is tried or found by itself.
    let later = LONG * 10;
    let pace = Pace {
        retry: later,
        look: later,
        quiet: later,
        ..quick()
    };
    desk.keeper = opens(&desk.folder, pace, &desk.bell).unwrap();
    desk.disk.writes(Does::Refuses(ErrorKind::Other));
    let began = Instant::now();
    let refused = desk.keeper.resume(None, LONG).map(drop);
    assert!(matches!(refused, Err(Fault::Disk(_))), "{refused:?}");
    // It would say the same when its time is over.
    assert!(began.elapsed() < LONG / 2);
    // The attempt that this leads to is refused as well, and then there is one more for the question.
    desk.disk.writes(Does::RefusesOnce(ErrorKind::Other));
    assert!(desk.keeper.resume(None, LONG).unwrap().is_some());
    desk.keeper.close(LONG).unwrap();
}

/// Something that Écrit cannot do with a file will not work the second time either. Then it stops there and says so. All
/// files stay, because something in them may not have come over.
#[test]
fn a_repair_that_fails_again_is_not_begun_once_more() {
    let mut desk = closed("again", true);
    desk.keeper = opens(&desk.folder, quick(), &desk.bell).unwrap();
    // The old file is removed when everything else is done.
    desk.disk.removes(Does::Panics);
    desk.disk.in_use(Does::RefusesOnce(ErrorKind::Other));
    let file = known(desk.writer.session.draft(), 2, FileState::Read, 1, "Salt");
    desk.keeper.add_file(file).unwrap();
    desk.until("there was trouble", |now| now.troubles > 0);
    let resumed = desk.keeper.resume(None, LONG).unwrap().unwrap();
    assert!(!resumed.is_older);
    desk.bell.until("nothing is left to do", || {
        let asked = desk
            .keeper
            .ask(LONG, |history| history.database().takes_over());
        asked == Ok(Ok(None))
    });
    assert_eq!(databases(&desk), 3, "{:?}", names(desk.folder.path()));
    let found = desk.keeper.found().findings;
    assert!(
        found.damaged.is_some() && found.lost.is_empty(),
        "{found:?}"
    );
    assert!(matches!(
        desk.keeper.standing().mistake,
        Some(Fault::Panicked(_))
    ));
    desk.keeper.close(LONG).unwrap();
    // Nor does the next opening try it again.
    desk.keeper = opens(&desk.folder, quick(), &desk.bell).unwrap();
    assert!(desk.keeper.resume(None, LONG).unwrap().is_some());
    assert_eq!(databases(&desk), 3, "{:?}", names(desk.folder.path()));
    desk.keeper.close(LONG).unwrap();
}

/// The same when it already fails with the edits. It is told that they are gone here, and the file that has them stays.
#[test]
fn what_cannot_be_taken_over_is_told_and_stays() {
    let mut desk = closed("no-way-over", true);
    let written = desk.handed.last().unwrap().0;
    desk.keeper = opens(&desk.folder, quick(), &desk.bell).unwrap();
    desk.disk.takes_over(Does::Panics);
    desk.disk.in_use(Does::RefusesOnce(ErrorKind::Other));
    let file = known(desk.writer.session.draft(), 2, FileState::Read, 1, "Salt");
    desk.keeper.add_file(file).unwrap();
    desk.until("there was trouble", |now| now.troubles > 0);
    desk.bell.until("nothing is left to do", || {
        let asked = desk
            .keeper
            .ask(LONG, |history| history.database().takes_over());
        asked == Ok(Ok(None))
    });
    assert_eq!(databases(&desk), 3, "{:?}", names(desk.folder.path()));
    let found = desk.keeper.found().findings;
    assert!(found.damaged.is_some(), "{found:?}");
    assert_eq!(found.lost.runs(), [(1, written)]);
    desk.keeper.close(LONG).unwrap();
    let (mut history, _) = History::open(&desk.folder).unwrap().unwrap();
    assert_eq!(check(&mut history), Ok(()));
    history.close().unwrap();
    let listing = desk.folder.list().unwrap();
    let mut old = listing.set_aside.iter().map(|aside| &aside.path);
    let has_all = |path: &std::path::PathBuf| {
        let conn = rusqlite::Connection::open(path).unwrap();
        let last = "SELECT max(last_id) FROM packs";
        conn.query_row(last, [], |row| row.get(0)) == Ok(Some(written as i64))
    };
    assert!(old.any(has_all), "{:?}", names(desk.folder.path()));
}

/// Damage that is only met while the app is in use is as good a reason to tell the writer.
#[test]
fn damage_that_is_met_later_is_told_after_a_kill() {
    let mut desk = closed("met-later", true);
    let conn = rusqlite::Connection::open(desk.folder.history(1)).unwrap();
    let change = "UPDATE copies SET at_ms = 1 WHERE rowid = (SELECT min(rowid) FROM copies)";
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
    an_index_loses_its_entries(false);
    an_index_loses_its_entries(true);
}

fn an_index_loses_its_entries(is_film: bool) {
    let desk = closed("empty-index", is_film);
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
        let resumed = keeper
            .resume(Some(desk.writer.session.draft()), LONG)
            .unwrap();
        let resumed = resumed.expect("the draft is there");
        assert_eq!(resumed.session.project(), desk.writer.session.project());
        drop(resumed);
        desk.bell.until("the damage is told", || {
            keeper.found().findings.damaged.is_some()
        });
        keeper.close(LONG).unwrap();
    }
}

/// The index says of a full copy that it is an older one. Whoever looks for the last one must not take it for that, nor
/// come past it again and again.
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
    // How the index writes it: four bytes that say what follows, the draft, and the number of the edit.
    let name = draft.to_string();
    let bytes = std::fs::read(desk.folder.history(1)).unwrap();
    let entries = bytes.windows(5 + name.len()).enumerate();
    let entries = entries.filter(|(_, part)| part.starts_with(&[4, 0x4d, 1, 1]));
    let is_it = |part: &[u8]| part[4..].starts_with(name.as_bytes()) && part[4 + name.len()] > 1;
    let entries = entries.filter(|(_, part)| is_it(part));
    let entries: Vec<usize> = entries.map(|(at, _)| at).collect();
    assert!(entries.len() > 5, "{entries:?}");
    for entry in entries {
        let left = left_behind(desk.folder.path());
        let folder = Folder::new(left.path());
        let mut bytes = bytes.clone();
        bytes[entry + 4 + name.len()] = 0;
        std::fs::write(folder.history(1), bytes).unwrap();
        let keeper = opens(&folder, quick(), &desk.bell).unwrap();
        let resumed = keeper.resume(Some(draft), LONG).unwrap();
        let resumed = resumed.expect("the draft is there");
        assert_eq!(resumed.session.project(), desk.writer.session.project());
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
    let mut desk = Desk::of_film("waits", 4, quick());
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
    let resumed = desk.keeper.resume(Some(draft), LONG).unwrap().unwrap();
    assert_eq!(resumed.session.project(), desk.writer.session.project());
    assert!(start.elapsed() < LONG);
    assert_eq!(desk.standing().keeping, Keeping::Kept);
    // If it does not work, that is told, and nobody waits for ever.
    desk.disk.does(Does::Refuses(ErrorKind::StorageFull));
    let file = known(draft, 3, FileState::Read, 1, "Salt");
    desk.keeper.add_file(file).unwrap();
    desk.until_not_kept(&Fault::Full);
    drop(resumed);
    let refused = desk.keeper.resume(Some(draft), LONG).err();
    assert_eq!(refused, Some(Fault::Full));
    desk.disk.does(Does::Hangs);
    let refused = desk
        .keeper
        .resume(Some(draft), Duration::from_millis(50))
        .err();
    assert!(refused.is_some());
    desk.disk.does(Does::Works);
}
