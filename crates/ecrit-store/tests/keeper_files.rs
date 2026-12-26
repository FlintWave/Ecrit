// SPDX-License-Identifier: GPL-3.0-or-later
//! What somebody does to the files of a history while it is kept: another history in the same folder, and files
//! that are deleted at the worst moment. Nothing is mixed, and nothing goes that is nowhere else.
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use common::core::Mirror;
use common::desk::{Desk, Does, LONG, opens, quick};
use common::{Life, Scratch, Story, acknowledge, assert_holds, calm, flush, left_behind, names};
use ecrit_store::history::Fault;
use ecrit_store::history::folder::{Folder, Step, wal_of};
use ecrit_store::history::format::Row;
use ecrit_store::history::keeper::{Keeping, Pace};
use ecrit_store::history::open::{Findings, History};

const BROKEN: ErrorKind = ErrorKind::InvalidData;
const FULL: ErrorKind = ErrorKind::StorageFull;

/// Somebody else goes on writing in a copy of this history.
fn copied(desk: &mut Desk, seed: u64) -> Desk {
    desk.kept = None;
    desk.keeper.close(LONG).unwrap();
    let mut other = Desk::either("copied", seed, quick());
    other.kept = None;
    other.keeper.close(LONG).unwrap();
    for name in names(desk.folder.path()) {
        let [from, to] = [&*desk, &other].map(|desk| desk.folder.path().join(&name));
        std::fs::copy(from, to).unwrap();
    }
    other.first = desk.first.clone();
    other.handed = desk.handed.clone();
    other.writer.now = desk.writer.now;
    other.writer.selection = desk.writer.selection;
    other.writer.mirror = Mirror::of(desk.writer.session.document());
    let draft = desk.writer.session.draft();
    for desk in [desk, &mut other] {
        desk.keeper = opens(&desk.folder, quick(), &desk.bell).unwrap();
        let resumed = desk.keeper.resume(Some(draft), LONG).unwrap().unwrap();
        desk.writer.session = resumed.session;
        desk.kept = Some(resumed.kept);
    }
    other
}

/// The files of histories that were set aside.
fn aside(folder: &Path) -> Vec<PathBuf> {
    let names = names(folder).into_iter();
    let aside = names.filter(|name| name.starts_with("set-aside-") && name.ends_with(".db"));
    aside.map(|name| folder.join(name)).collect()
}

/// What is in a file that was set aside. It has a folder of its own, which has to stay.
fn alone(file: &Path) -> (Scratch, History) {
    let scratch = Scratch::new("alone");
    let own = Folder::new(scratch.path());
    std::fs::copy(file, own.history(1)).unwrap();
    if wal_of(file).exists() {
        std::fs::copy(wal_of(file), wal_of(&own.history(1))).unwrap();
    }
    let history = History::open(&own).unwrap().unwrap().0;
    (scratch, history)
}

/// Whether a file holds every edit of somebody, and nothing else.
fn holds_all_of(file: &Path, desk: &Desk) -> bool {
    let (_scratch, history) = alone(file);
    let rows = history.database().all_rows().unwrap();
    let is_same = |(row, handed): (&Row, &(u64, Arc<_>))| {
        let record: &ecrit_core::Record = &handed.1;
        (row.id, row.seq, &row.session) == (handed.0, record.seq, &record.session.to_string())
    };
    rows.len() == desk.handed.len() && rows.iter().zip(&desk.handed).all(is_same)
}

fn told() -> Findings {
    Findings {
        damaged: Some("Another history was in the folder. All files were kept.".to_owned()),
        ..Findings::default()
    }
}

/// The next opening finds everything of the writer, says that there is something, and both files stay.
#[track_caller]
fn both_are_there(desk: &Desk, other: &Desk, what: &str) {
    let folder = desk.folder.path();
    let problems = desk.problems(folder.to_owned());
    assert_eq!(problems.len(), 1, "{what}: {problems:?}");
    assert!(problems[0].starts_with("Found on opening"), "{problems:?}");
    let found = History::open(&Folder::new(folder)).unwrap().unwrap().1;
    assert_eq!(found, told(), "{what}");
    let aside = aside(folder);
    let holds = |desk: &Desk| aside.iter().any(|file| holds_all_of(file, desk));
    assert!(holds(other), "{what}: the other file is gone: {aside:?}");
}

/// Two histories have different edits under the same numbers. Whatever name the other one gets, the own edits
/// are not taken for its edits.
#[test]
fn another_history_in_front_of_ours_takes_nothing_away() {
    another_history_takes_nothing_away(7);
}

#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn another_history_in_the_place_of_ours_takes_nothing_away() {
    another_history_takes_nothing_away(1);
}

fn another_history_takes_nothing_away(number: u32) {
    for shares_its_beginning in [false, true] {
        let what = format!("history-{number}.db, shares its beginning: {shares_its_beginning}");
        let mut desk = Desk::either("own", 61, quick());
        let mut other = if shares_its_beginning {
            desk.writes(100);
            copied(&mut desk, 62)
        } else {
            Desk::either("other", 62, quick())
        };
        desk.writes(300 - desk.handed.len());
        other.writes(340 - other.handed.len());
        other.kept = None;
        other.keeper.close(LONG).unwrap();
        let new = desk.folder.path().join("new");
        std::fs::copy(other.folder.history(1), &new).unwrap();
        std::fs::rename(&new, desk.folder.history(number)).unwrap();
        desk.kept = None;
        let mut closed = desk.keeper.close(LONG);
        if closed == Err(Fault::Gone) {
            closed = desk.keeper.close(LONG);
        }
        assert_eq!(closed, Ok(vec![]), "{what}");
        both_are_there(&desk, &other, &what);
    }
}

/// The file could not be used any more, and a new one is just being written, or its old edits are about to come over.
/// At that moment somebody puts another history there: in the place of the old one, or with a higher number, which
/// would come first. Its edits are not taken for ours. That also holds if the new file is given up before anything has
/// come over, because the old one was deleted: then nothing is beside the other history that tells whose place it has,
/// and it is newer than a file of ours that is still needed. The disk may even refuse to set it aside at first.
#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn another_history_can_come_while_a_new_file_is_begun() {
    for (moment, number, length, is_refused) in [
        ("history-51.db.new", 1, 90, false),
        ("history-51.db.new", 1, 340, false),
        ("history-51.db", 1, 90, false),
        ("history-52.db.new", 51, 90, false),
        ("history-52.db.new", 51, 340, false),
        ("history-52.db.new", 51, 90, true),
    ] {
        comes_while_a_new_file_is_begun(Desk::either, moment, number, length, is_refused);
    }
}

/// The same with a name that is still free, which works on every system. Once more as on Windows, where nothing is held.
#[test]
fn another_history_in_front_can_come_while_a_new_file_is_begun() {
    for begins in [Desk::either, Desk::either_as_on_windows] {
        for (moment, length) in [
            ("history-51.db.new", 90),
            ("history-51.db", 90),
            ("coming over", 90),
            ("coming over", 340),
        ] {
            comes_while_a_new_file_is_begun(begins, moment, 7, length, false);
        }
    }
}

fn comes_while_a_new_file_is_begun(
    begins: fn(&str, u64, Pace) -> Desk,
    moment: &'static str,
    number: u32,
    length: usize,
    is_refused: bool,
) {
    let what = format!("history-{number}.db with {length} edits, {moment}, {is_refused}");
    let pace = Pace {
        look: LONG,
        ..quick()
    };
    let mut desk = begins("own", 65, pace);
    desk.writes(300);
    desk.flush().unwrap();
    let mut other = Desk::either("other", 66, quick());
    other.writes(length);
    other.kept = None;
    other.keeper.close(LONG).unwrap();
    // There was one before, so that the new file gets a much higher number than the old one.
    let before = "set-aside-20260101T000000Z-other-history-50.db";
    std::fs::copy(other.folder.history(1), desk.folder.path().join(before)).unwrap();
    let (from, folder) = (other.folder.history(1), desk.folder.path().to_owned());
    let (mut is_done, mut is_deleted, mut refuses) = (false, false, is_refused);
    let disk = Arc::clone(&desk.disk);
    desk.disk.before_each(Some(Box::new(move |step| {
        let own = Folder::new(&folder);
        // A new file is in its place, and the old one has just been set aside.
        let is_begun = matches!(step, Step::FlushNames)
            && own.history(51).exists()
            && !own.history(1).exists();
        if is_begun && number == 51 && !is_deleted {
            is_deleted = true;
            let old = aside(&folder).into_iter();
            for old in old.filter(|old| !old.ends_with(before)) {
                std::fs::remove_file(wal_of(&old)).unwrap();
                std::fs::remove_file(old).unwrap();
            }
            if is_refused {
                disk.once_more(Does::RefusesOnce(FULL));
            }
        }
        let is_set_aside = |from: &Path| {
            let names = ["history-51.db-wal", "history-51.db"];
            names.iter().any(|name| from.ends_with(name))
        };
        if matches!(step, Step::Rename(from, _) if refuses && is_set_aside(from)) {
            refuses = false;
            disk.writes(Does::RefusesOnce(FULL));
        }
        let is_now = match step {
            Step::FlushNames if moment == "coming over" => is_begun,
            Step::Commit(path) | Step::Rename(_, path) => path.ends_with(moment),
            _ => false,
        };
        if is_now && !is_done {
            is_done = true;
            let new = folder.join("new");
            std::fs::copy(&from, &new).unwrap();
            std::fs::rename(new, own.history(number)).unwrap();
        }
    })));
    // Nothing in the new file has a number that is in the old one too.
    desk.disk.in_use(Does::RefusesOnce(BROKEN));
    desk.writes(1);
    desk.until("it is noticed", |now| now.troubles > 0);
    desk.until_kept();
    desk.writes(20);
    desk.flush().unwrap();
    desk.kept = None;
    let mut closed = desk.keeper.close(LONG);
    if closed == Err(Fault::Gone) {
        closed = desk.keeper.close(LONG);
    }
    assert_eq!(closed, Ok(vec![]), "{what}");
    println!("{what}");
    both_are_there(&desk, &other, &what);
}

/// A closed history of a story, in a file.
fn written(name: &str, story: Story) -> Life {
    let life = Life::new(name, story);
    let mut history = life.begin();
    life.writes_all(&mut history);
    flush(&history);
    history.close().unwrap();
    life
}

/// Somebody puts another history into the folder while nobody has it open: one with a higher number, which would be
/// opened in place of ours, or one that ours seems to have come from.
#[test]
fn another_history_that_is_there_on_opening_is_only_set_aside() {
    for shares_its_beginning in [false, true] {
        for is_taking_over in [false, true] {
            for number in [7, 1] {
                let what = format!(
                    "history-{number}.db, shares its beginning: {shares_its_beginning}, \
                     is taking over: {is_taking_over}"
                );
                let mut story = Story::of(71, 1, 60);
                let mut other = if shares_its_beginning {
                    story.copied(72)
                } else {
                    Story::of(72, 1, 60)
                };
                story.goes_on(50);
                other.goes_on(90);
                let life = written("own", story);
                let other = written("other", other);
                let mut history = life.begins_again(100).unwrap();
                if !is_taking_over {
                    while history.take_over_some(1_000).unwrap().is_some() {}
                }
                history.close().unwrap();
                let puts = || {
                    std::fs::copy(other.folder.history(1), life.folder.history(number)).unwrap();
                };
                puts();
                for times in 1..3 {
                    let (mut history, found) = life.opens();
                    assert_eq!(found, told(), "{what}");
                    assert_eq!(history.database().number(), 2, "{what}");
                    assert_holds(history.database(), &life.story);
                    acknowledge(&mut history);
                    history.close().unwrap();
                    let aside = aside(life.folder.path()).into_iter();
                    let aside = aside.filter(|file| {
                        let (_scratch, history) = alone(file);
                        let rows = history.database().all_rows().unwrap();
                        rows.len() == other.story.records.len() && {
                            assert_holds(history.database(), &other.story);
                            true
                        }
                    });
                    assert_eq!(aside.count(), times, "{what}");
                    // What was told is not told again, but one that comes later is.
                    let (history, found) = life.opens();
                    assert_eq!(found, Findings::default(), "{what}");
                    history.close().unwrap();
                    puts();
                }
            }
        }
    }
}

/// Everything up to an edit was erased, so the two histories have no number in common, and no edit says which file is
/// whose. The ID of the project does. It is in every point too, in case the row that says it is damaged.
#[test]
fn another_project_is_known_by_its_id() {
    const NO_ID: &str = "UPDATE meta SET value = 'x' WHERE key = 'project'";
    const NO_PACK: &str = "UPDATE packs SET data = zeroblob(9)";
    for (name, ours, theirs) in [
        ("history-1.db", vec![], vec![]),
        ("history-1.db", vec![NO_PACK], vec![]),
        ("history-1.db", vec![NO_PACK, NO_ID], vec![]),
        ("history-1.db", vec![NO_PACK], vec![NO_ID]),
        ("second-copy.db", vec![], vec![]),
        ("second-copy.db", vec![NO_PACK], vec![]),
    ] {
        let what = format!("{name}, {ours:?}, {theirs:?}");
        let life = written("own", Story::of(75, 1, 200));
        let (mut history, _) = life.opens();
        let point = life.story.point(150, Some(0));
        history.database_mut().put(&point).unwrap();
        let mut erasure = history.start_erasing(100, &[]).unwrap();
        while history.erase_some(&mut erasure, 1_000).unwrap() {}
        history.finish_erasing(erasure, &[]).unwrap();
        while history.database_mut().pack_some(&[], 20).unwrap() {}
        let kept = history.database().all_rows().unwrap();
        assert_eq!((kept.len(), kept[0].id), (100, 101));
        history.close().unwrap();
        assert!(!life.folder.second_copy().exists());

        let other = written("other", Story::of(76, 1, 60));
        let theirs_at = life.folder.path().join(name);
        std::fs::copy(other.folder.history(1), &theirs_at).unwrap();
        for (path, changes) in [(life.folder.history(2), &ours), (theirs_at, &theirs)] {
            let conn = rusqlite::Connection::open(path).unwrap();
            for change in changes {
                assert!(conn.execute(change, []).unwrap() > 0, "{change}");
            }
        }
        for times in 1..3 {
            let (mut history, found) = life.opens();
            let is_told = found.damaged.is_some() || found.is_mark_lost;
            assert!(times > 1 || is_told, "{what}: {found:?}");
            let database = history.database();
            assert_eq!(database.project().unwrap(), life.project(), "{what}");
            let lost = database.lost();
            assert!(!lost.holds_any(1, 100), "{what}: {lost:?}");
            let rows = database.all_rows().unwrap();
            let is_ours = |row: &Row| row.id > 100 && kept[row.id as usize - 101] == *row;
            assert!(rows.iter().all(is_ours), "{what}");
            assert_eq!(rows.len() as u64 + lost.count(), 100, "{what}");
            assert_eq!(lost.is_empty(), ours.is_empty(), "{what}");
            acknowledge(&mut history);
            history.second_copy(&calm()).unwrap();
            history.close().unwrap();
            let is_theirs = |file: &PathBuf| {
                file.to_string_lossy().contains("other-history-1") && {
                    let (_scratch, history) = alone(file);
                    assert_holds(history.database(), &other.story);
                    true
                }
            };
            let aside = aside(life.folder.path());
            assert_eq!(
                aside.iter().filter(|file| is_theirs(file)).count(),
                1,
                "{what}: {aside:?}"
            );
        }
    }
}

/// Edits are missing in our own file. A copy that somebody has made of the whole history brings them back. One in
/// which somebody has gone on writing has other edits under the same numbers, and none of those is taken.
#[test]
fn what_is_missing_is_only_taken_from_a_file_of_the_same_history() {
    for goes_on_by_itself in [false, true] {
        let mut story = Story::of(73, 1, 100);
        let mut other = story.copied(74);
        story.goes_on(200);
        if goes_on_by_itself {
            other.goes_on(50);
        }
        let life = written("own", story);
        let whole = written("other", other);
        let from = if goes_on_by_itself { &whole } else { &life };
        std::fs::copy(from.folder.history(1), life.scratch.path().join("copy")).unwrap();
        let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
        let removed = conn.execute("DELETE FROM records WHERE id BETWEEN 101 AND 150", []);
        assert_eq!(removed, Ok(50));
        drop(conn);
        std::fs::rename(life.scratch.path().join("copy"), life.folder.history(7)).unwrap();
        let (history, found) = life.opens();
        assert_eq!(found, told());
        let (history, found) = history.repair().unwrap();
        if goes_on_by_itself {
            assert_eq!(found.lost.runs(), [(101, 150)]);
            assert!(found.damaged.unwrap().contains("Another history"));
        } else {
            assert_holds(history.database(), &life.story);
            assert!(found.lost.is_empty());
        }
        for row in history.database().all_rows().unwrap() {
            let own = &life.story.records[row.id as usize - 1];
            assert_eq!(row, own.to_row().unwrap());
        }
        assert_eq!(
            aside(life.folder.path()).len(),
            1 + usize::from(goes_on_by_itself)
        );
    }
}

/// Something that somebody does to a history while it is used. The second path is that of another history.
type Way = fn(&Path, &Path);

fn replaces(folder: &Path, name: &str, with: &Path) {
    std::fs::copy(with, folder.join("somebody")).unwrap();
    std::fs::rename(folder.join("somebody"), folder.join(name)).unwrap();
}

fn removes(folder: &Path, is_one: impl Fn(&str) -> bool) {
    for name in names(folder).iter().filter(|name| is_one(name)) {
        // It may be renamed or removed just now.
        let _ = std::fs::remove_file(folder.join(name));
    }
}

const IN_FRONT: &str = "another one in front";

const WAYS: [(&str, Way); 8] = [
    ("the database", |folder, _| {
        removes(folder, |name| name == "history-1.db");
    }),
    ("the -wal file", |folder, _| {
        removes(folder, |name| name == "history-1.db-wal");
    }),
    ("the history", |folder, _| {
        removes(folder, |name| name.starts_with("history-"));
    }),
    ("everything", |folder, _| removes(folder, |_| true)),
    ("the folder", |folder, _| {
        let _ = std::fs::remove_dir_all(folder);
    }),
    (IN_FRONT, |folder, other| {
        replaces(folder, "history-7.db", other);
    }),
    ("another one in its place", |folder, other| {
        removes(folder, |name| name.starts_with("history-"));
        replaces(folder, "history-1.db", other);
    }),
    ("only another one", |folder, other| {
        removes(folder, |_| true);
        replaces(folder, "history-7.db", other);
    }),
];

/// All edits that SQLite can read in a folder, each file by itself. One that is being written once more has its
/// `-wal` file under one of two names.
fn edits_in(folder: &Path, own: &BTreeMap<u64, String>) -> BTreeSet<u64> {
    let mut found = BTreeSet::new();
    let names = names(folder);
    for name in names.iter().filter(|name| !name.contains("-wal")) {
        let Some(name) = name
            .strip_suffix(".new")
            .or(Some(name))
            .filter(|name| name.ends_with(".db"))
        else {
            continue;
        };
        for database in [name.to_owned(), format!("{name}.new")] {
            for wal in [
                format!("{name}-wal"),
                format!("{name}.new-wal"),
                String::new(),
            ] {
                let scratch = Scratch::new("one");
                let one = Folder::new(scratch.path());
                if std::fs::copy(folder.join(&database), one.history(1)).is_err()
                    || !wal.is_empty()
                        && std::fs::copy(folder.join(&wal), wal_of(&one.history(1))).is_err()
                {
                    continue;
                }
                if let Ok(Some((history, _))) = History::open(&one) {
                    let rows = history.database().all_rows().unwrap();
                    found.extend(
                        rows.iter()
                            .filter(|row| own.get(&row.id) == Some(&row.session))
                            .map(|row| row.id),
                    );
                }
            }
        }
    }
    found
}

/// The app is killed while it saves what somebody has deleted or replaced. At every step the next opening finds
/// every edit that is in any file, nothing of another history, and says what is missing.
#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn the_app_can_be_killed_at_every_step_of_saving() {
    is_killed_at_every_step(|what| what != IN_FRONT);
}

/// Nothing of ours is taken away here, so this works on every system.
#[test]
fn the_app_can_be_killed_at_every_step_when_another_history_is_in_front() {
    is_killed_at_every_step(|what| what == IN_FRONT);
}

fn is_killed_at_every_step(is_one: fn(&str) -> bool) {
    std::thread::scope(|scope| {
        let ways = WAYS.into_iter().enumerate();
        for (n, (what, way)) in ways.filter(|(_, (what, _))| is_one(what)) {
            for shares_its_beginning in [false, true] {
                // The others put nothing there.
                if shares_its_beginning && !what.contains("another") {
                    continue;
                }
                let what = format!("{what}, shares its beginning: {shares_its_beginning}");
                let begun = std::thread::Builder::new().name(what.clone());
                let killed = move || is_killed_while(n as u64, &what, way, shares_its_beginning);
                begun.spawn_scoped(scope, killed).unwrap();
            }
        }
    });
}

/// What a folder looks like when the copy of a database was written only in part.
fn cut_short(copy: &Scratch) -> Option<Scratch> {
    let names = names(copy.path());
    let name = names.iter().find(|name| name.ends_with(".db.new"))?;
    if names
        .iter()
        .any(|other| other.ends_with("-wal") && other.contains(&name[..name.len() - 4]))
    {
        // That comes only after it.
        return None;
    }
    let cut = left_behind(copy.path());
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(cut.path().join(name))
        .unwrap();
    file.set_len(file.metadata().unwrap().len() / 2).unwrap();
    Some(cut)
}

fn is_killed_while(seed: u64, what: &str, way: Way, shares_its_beginning: bool) {
    let pace = Pace {
        copy_every: 37,
        pack: 10,
        ..quick()
    };
    let mut desk = Desk::either("killed", 400 + seed, pace);
    desk.writes(60);
    let mut other = if shares_its_beginning {
        copied(&mut desk, 500 + seed)
    } else {
        Desk::either("other", 500 + seed, pace)
    };
    other.writes(150);
    other.kept = None;
    other.keeper.close(LONG).unwrap();
    // So that there are edits in the database, and later ones only in the `-wal` file.
    desk.reopens(pace);
    desk.writes(40);
    desk.flush().unwrap();
    desk.until_kept();
    let own: BTreeMap<u64, String> = desk
        .handed
        .iter()
        .map(|(n, record)| (*n, record.session.to_string()))
        .collect();
    let copies = Arc::new(Mutex::new(vec![]));
    let (path, kept) = (desk.folder.path().to_owned(), Arc::clone(&copies));
    desk.disk.before_each(Some(Box::new(move |step| {
        if path.exists() {
            kept.lock()
                .unwrap()
                .push((format!("{step:?}"), left_behind(&path)));
        }
    })));
    let troubles = desk.standing().troubles;
    way(desk.folder.path(), &other.folder.history(1));
    // One in front is only looked for when the history is closed.
    if !desk.folder.history(7).exists() {
        desk.until("there is trouble", |now| now.troubles > troubles);
        // That works when everything has come over.
        desk.bell.until("all is safe", || desk.flush().is_ok());
    }
    desk.kept = None;
    desk.bell
        .until("it is closed", || desk.keeper.close(LONG).is_ok());
    desk.disk.before_each(None);
    let mut copies = std::mem::take(&mut *copies.lock().unwrap());
    let cut = copies
        .iter()
        .filter_map(|(step, copy)| Some((format!("{step}, cut short"), cut_short(copy)?)));
    let cut: Vec<_> = cut.collect();
    copies.extend(cut);
    assert!(copies.len() > 5, "{what}: {}", copies.len());
    for (n, (step, copy)) in copies.iter().enumerate() {
        let what = format!("{what}, step {n}: {step}, {:?}", names(copy.path()));
        let there = edits_in(copy.path(), &own);
        let has_mark = names(copy.path()).contains(&"flushed".to_owned());
        if there.is_empty() && !has_mark {
            // Nothing of ours is left to begin with.
            continue;
        }
        let opened = History::open(&Folder::new(copy.path())).unwrap();
        let (history, found) = opened.expect(&what);
        let rows = history.database().all_rows().unwrap();
        let is_own = |row: &Row| own.get(&row.id) == Some(&row.session);
        let read: BTreeSet<u64> = rows
            .iter()
            .filter(|row| is_own(row))
            .map(|r| r.id)
            .collect();
        drop(history);
        if rows.len() > read.len() {
            // Somebody has replaced our history, and the app was killed before the edits were written that are
            // only in ours. So the other one was opened, and not a mixture.
            let is_shared = |n: &u64| shares_its_beginning && *n <= 60;
            assert!(
                read.iter().all(is_shared),
                "{what}: something of another history"
            );
            // What is left of ours is in the other one too, or both files stay and it is told.
            assert!(
                there.is_subset(&read) || found == told(),
                "{what}: {found:?}"
            );
            assert!(there.iter().all(|n| *n <= 60), "{what}");
            assert_eq!(edits_in(copy.path(), &own), there, "{what}");
            continue;
        }
        let lost: Vec<_> = there.difference(&read).collect();
        assert!(
            lost.is_empty(),
            "{what}: {lost:?} are in a file, and are not read"
        );
        let is_told = |n: &u64| read.contains(n) || found.lost.holds(*n) || !has_mark;
        let silent: Vec<_> = own.keys().filter(|n| !is_told(n)).collect();
        assert!(
            silent.is_empty(),
            "{what}: nothing says that {silent:?} are gone: {found:?}"
        );
    }
    let problems = desk.problems(desk.folder.path().to_owned());
    assert!(
        problems
            .iter()
            .all(|problem| problem.contains("Another history")),
        "{what}: {problems:?}"
    );
}

/// The app was closed before everything had come over, and at the next opening something is in the way. If somebody
/// deletes the old file then, it is as bad as if they had done it right after the trouble.
#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn what_is_still_to_come_over_is_held_from_the_start() {
    for what in ["set-aside-", "second-copy.db"] {
        let life = written("held", Story::of(91, 1, 200));
        if what == "second-copy.db" {
            let (mut history, _) = life.opens();
            history.second_copy(&calm()).unwrap();
            history.close().unwrap();
        }
        let mut history = life.begins_again(180).unwrap();
        acknowledge(&mut history);
        history.close().unwrap();
        let old = aside(life.folder.path()).remove(0);
        if what == "second-copy.db" {
            // Only the second copy still has all of them.
            let conn = rusqlite::Connection::open(&old).unwrap();
            conn.execute("DELETE FROM records WHERE id < 100", [])
                .unwrap();
        }
        let owner = rusqlite::Connection::open(&old).unwrap();
        owner.execute_batch("BEGIN IMMEDIATE").unwrap();

        let bell = Arc::default();
        let keeper = opens(&life.folder, quick(), &bell).unwrap();
        assert_eq!(
            keeper.found().findings.unfinished,
            Some(Fault::InUse),
            "{what}"
        );
        removes(life.folder.path(), |name| name.starts_with(what));
        drop(owner);
        bell.until("it is closed", || keeper.close(LONG).is_ok());
        let found = keeper.found().findings;
        assert!(found.lost.is_empty(), "{what}: {found:?}");
        let (history, found) = life.opens();
        assert!(found.lost.is_empty(), "{what}: {found:?}");
        assert_holds(history.database(), &life.story);
    }
}

/// Somebody has deleted a long history, and there is no room to write it once more. What is written from then on needs
/// little, and is on the disk. The old file comes as soon as there is room, also when the app has let go of it all.
#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn new_edits_are_on_the_disk_when_there_is_no_room_for_the_old_file() {
    for is_dropped in [false, true] {
        let mut desk = Desk::either("no-room", 92, quick());
        desk.writes(300);
        desk.flush().unwrap();
        let trash = left_behind(desk.folder.path());
        desk.disk.once_more(Does::Refuses(FULL));
        removes(desk.folder.path(), |_| true);
        desk.until_not_kept(&Fault::Full);
        desk.writes(50);
        desk.until("the new ones are written", |now| {
            now.committed == now.handed_over
        });
        assert_eq!(desk.standing().keeping, Keeping::NotKept(Fault::Full));

        // Nobody is told that all is well. Still the next opening would find the new ones, and say what is gone.
        assert_eq!(desk.flush(), Err(Fault::Full));
        assert_eq!(desk.keeper.close(LONG), Err(Fault::Full));
        let killed = left_behind(desk.folder.path());
        let (history, found) = History::open(&Folder::new(killed.path())).unwrap().unwrap();
        let rows = history.database().all_rows().unwrap();
        let first = rows[0].id;
        assert!(first <= 301 && rows.len() as u64 == desk.handed.len() as u64 + 1 - first);
        assert_eq!(found.lost.runs(), [(1, first - 1)]);

        // If the app is killed then, somebody can still take the old file out of the trash. It is known as ours.
        let restored = left_behind(desk.folder.path());
        for name in names(trash.path()) {
            if name.starts_with("history-1.db") {
                std::fs::copy(trash.path().join(&name), restored.path().join(&name)).unwrap();
            }
        }
        assert_eq!(desk.problems(restored.path().to_owned()), [""; 0]);

        // The file that is used now can be asked.
        let newest = desk.keeper.ask(LONG, |history| history.database().newest());
        assert_eq!(newest, Ok(desk.handed.len() as u64));

        if is_dropped {
            desk.writes(20);
            let (kept, keeper) = (desk.kept.take(), desk.keeper.clone());
            drop(kept);
            desk.keeper = Desk::either("another", 1, quick()).keeper;
            drop(keeper);
            desk.disk.once_more(Does::Works);
            desk.bell.until("it is all there", || {
                let copy = left_behind(desk.folder.path());
                desk.problems(copy.path().to_owned()).is_empty()
            });
        } else {
            desk.disk.once_more(Does::Works);
            desk.until_kept();
            desk.writes(20);
            assert_eq!(desk.flush(), Ok(desk.handed.len() as u64));
            desk.close_and_check();
        }
    }
}

/// Somebody has deleted the history, and the disk cannot even read it any more for the program that still has it open.
/// Then it is given up, or nothing could ever be kept again. Closing does not hide that.
#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn closing_says_it_when_a_deleted_file_was_given_up() {
    for has_second_copy in [false, true] {
        let mut desk = Desk::either("unreadable", 93, quick());
        desk.writes(100);
        desk.flush().unwrap();
        let before = desk.handed.len();
        if has_second_copy {
            desk.reopens(quick());
            assert!(desk.folder.second_copy().exists());
        }
        desk.disk.reads_deleted(Does::Refuses(BROKEN));
        removes(desk.folder.path(), |name| name.starts_with("history-"));
        desk.until("it is given up", |now| {
            now.troubles > 0 && now.keeping == Keeping::Kept
        });
        desk.writes(20);
        let newest = desk.handed.len() as u64;
        if !has_second_copy {
            let fault = desk.flush().unwrap_err();
            assert!(matches!(fault, Fault::Disk(_)), "{fault:?}");
            assert_eq!(desk.keeper.close(LONG), Err(fault));
            let found = desk.keeper.found().findings;
            assert!(!found.lost.is_empty());
            desk.keeper.acknowledge(&found).unwrap();
        }
        // As soon as the writer knows what is lost, or if nothing is, there is no reason to say it.
        assert_eq!(desk.flush(), Ok(newest));
        desk.kept = None;
        assert_eq!(desk.keeper.close(LONG).map(|_| ()), Ok(()));
        let (history, found) = History::open(&Folder::new(desk.folder.path()))
            .unwrap()
            .unwrap();
        assert_eq!(found, Findings::default());
        assert_eq!(
            history.database().all_rows().unwrap().len(),
            desk.handed.len() - if has_second_copy { 0 } else { before }
        );
    }
}
