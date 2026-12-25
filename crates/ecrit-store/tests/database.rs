// SPDX-License-Identifier: GPL-3.0-or-later
//! One history file: what goes in comes out, and what is damaged is noticed.
mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use common::{
    Scratch, Story, Undoing, assert_holds, assert_is, assert_script, assert_script_or_torn,
    assert_undone, filled, frame, known, put_points, read, times, write_later_row,
};
use ecrit_core::{Origin, PartId, Past, Session, SessionId};
use ecrit_store::history::Fault;
use ecrit_store::history::database::{Database, Made, Script};
use ecrit_store::history::folder::Reach;
use ecrit_store::history::format::{checksum, pack_copy, pack_frame};
use ecrit_store::history::point::Point;
use ecrit_store::history::rows::{FileState, KnownFile, Sitting};

#[test]
fn edits_come_back_packed_or_not_and_after_reopening() {
    let folder = Scratch::new("database");
    let story = Story::of(1, 3, 120);
    let mut database = filled(&folder, &story);
    let count = story.len();
    assert_eq!(database.newest(), count);
    assert_holds(&database, &story);

    // The session that is open stays as it is. The closed ones go into packs of 50.
    let open = story.open_sessions();
    let mut packs = 0;
    while database.pack_some(&open, 50).unwrap() {
        packs += 1;
        assert_holds(&database, &story);
    }
    assert_eq!(packs, 6);
    let path = database.path().to_owned();
    database.close().unwrap();
    assert!(!path.with_extension("db-wal").exists());
    let mut database = Database::open(&path, 1).unwrap();
    assert_eq!(database.newest(), count);
    assert_holds(&database, &story);
    while database.pack_some(&[], 1_000).unwrap() {}
    assert_holds(&database, &story);
}

/// Several drafts are written in by turns and other parts are changed too, with points here and there, and some of it
/// is packed.
#[test]
fn the_project_after_every_edit_can_be_had() {
    for seed in 0..4 * times() {
        let folder = Scratch::new("scripts");
        let mut story = Story::new(seed, 3);
        for _ in 0..3 {
            story.goes_on(60);
            story.reopen();
        }
        let mut database = filled(&folder, &story);
        put_points(&mut database, &story, &[17, 40, 99, 101, 140]);
        let packed = seed % 4 * 60;
        while database.packs_up_to(packed) {}
        for after in 0..=story.len() {
            assert_script_or_torn(&database, &story, after);
        }
        let (first, last) = story.several_from(1);
        assert_script_or_torn(&database, &story, last - 1);
        assert!(story.whole(last - 1) < first);
    }
}

/// Writing in one draft costs no more because there are others. What was not changed is only a line in a list.
#[test]
fn a_part_that_has_not_changed_gets_no_new_copy() {
    let folder = Scratch::new("no-copies");
    let mut story = Story::new(5, 30);
    for n in 0..60 {
        story.pastes(4, &format!("word {n} "), false);
    }
    let mut database = filled(&folder, &story);
    put_points(&mut database, &story, &[20, 40, 60]);
    let path = database.path().to_owned();
    database.close().unwrap();
    let conn = rusqlite::Connection::open(&path).unwrap();
    let count = |query: &str| {
        conn.query_row(query, [], |row| row.get::<_, i64>(0))
            .unwrap()
    };
    // 30 drafts and the plan at the beginning.
    assert_eq!(count("SELECT count(*) FROM copies WHERE after_id = 0"), 31);
    assert_eq!(count("SELECT count(*) FROM copies WHERE after_id > 0"), 3);
    let part = format!("part = '{}'", story.drafts[4]);
    assert_eq!(
        count(&format!("SELECT count(*) FROM copies WHERE {part}")),
        4
    );
    assert!(count("SELECT max(length(data)) FROM points") < 31 * 35);
    drop(conn);
    let database = Database::open(&path, 1).unwrap();
    for after in 0..=60 {
        assert_script(&database, &story, after);
    }
}

trait Packs {
    fn packs_up_to(&mut self, edit: u64) -> bool;
}

impl Packs for Database {
    /// Packs the oldest rows as long as they are up to an edit.
    fn packs_up_to(&mut self, edit: u64) -> bool {
        let rows = self.all_rows().unwrap();
        let packed = self.packed().unwrap();
        packed < edit && !rows.is_empty() && self.pack_some(&[], 25).unwrap()
    }
}

/// Undo after reopening: the history is read back in stretches from the newest, until undo and redo can
/// go on, and the older ones come later. That has to be the session as it was, in every draft.
#[test]
fn a_session_goes_on_from_the_newest_stretches_as_if_it_had_never_been_closed() {
    let mut asked = 0;
    for seed in 0..12 * times() {
        let folder = Scratch::new("resume");
        let drafts = 1 + seed as usize % 3;
        let mut story = Story::new(100 + seed, drafts);
        for _ in 0..3 {
            story.goes_on(50);
            story.reopen();
        }
        let mut database = filled(&folder, &story);
        let points: Vec<u64> = (5..story.len()).step_by(5 + seed as usize % 30).collect();
        put_points(&mut database, &story, &points);
        while database.pack_some(&[], 7).unwrap() {}
        let mut whole = Session::resume(read_all(&database, &story, usize::MAX).0);
        let (past, mut start) = read_all(&database, &story, 10);
        let mut session = Session::resume(past);
        let mut undoing = Undoing::of(&session);
        loop {
            while session.wants_older() {
                asked += 1;
                let older = database.older(start, story.project(start));
                let mut older = older.unwrap().unwrap();
                while database.fetch(&mut older, 11).unwrap() {}
                start = older.start();
                let (past, bad) = older.read().unwrap();
                assert_eq!(bad, None);
                session.add_older(past).unwrap();
            }
            assert_eq!(session.labels(), whole.labels());
            let undone = whole.undo(0);
            assert_eq!(session.undo(0), undone);
            if let Err(refusal) = undone {
                if !undoing.goes_on(&mut session, refusal) {
                    break;
                }
                whole.open_draft(session.draft()).unwrap();
            }
        }
        assert_eq!(start, 0);
        assert_undone(&session, &story, 0);
        for draft in &story.drafts {
            session.open_draft(*draft).unwrap();
            whole.open_draft(*draft).unwrap();
            while whole.redo(0).is_ok() {
                session.redo(0).unwrap();
            }
        }
        assert_is(session.project(), whole.project(), "redone");
    }
    assert!(asked > 50, "{asked}");
}

/// The newest stretches, until the session can go on and has so many edits to undo.
fn read_all(database: &Database, story: &Story, near: usize) -> (Past, u64) {
    let mut stretch = database.stretch(database.newest(), None).unwrap();
    let mut whole: Option<(Past, u64)> = None;
    while let Some(mut next) = stretch.take() {
        while database.fetch(&mut next, 1_000).unwrap() {}
        let start = next.start();
        let (mut past, bad) = next.read().unwrap();
        assert_eq!(bad, None);
        whole = Some(match whole {
            None => {
                past.set_near(near);
                (past, start)
            }
            Some((mut newer, _)) => {
                newer.put_before(past).unwrap();
                (newer, start)
            }
        });
        let is_settled = whole.as_ref().is_some_and(|(past, _)| past.is_settled());
        if !is_settled {
            stretch = database.older(start, story.project(start)).unwrap();
        }
    }
    whole.unwrap()
}

#[test]
fn only_one_can_have_a_history_open() {
    let folder = Scratch::new("in-use");
    let story = Story::of(3, 1, 3);
    let database = filled(&folder, &story);
    let path = database.path().to_owned();
    let before = std::time::Instant::now();
    assert_eq!(Database::open(&path, 1).err(), Some(Fault::InUse));
    assert!(before.elapsed().as_secs() < 3, "nobody waits for that");
    assert_holds(&database, &story);
    drop(database);
    assert_holds(&Database::open(&path, 1).unwrap(), &story);
}

/// Every file in a folder with its bytes and the time when it was last written.
fn contents(folder: &Path) -> BTreeMap<String, (Vec<u8>, std::time::SystemTime)> {
    let files = std::fs::read_dir(folder).unwrap().map(|entry| {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        let written = std::fs::metadata(&path).unwrap().modified().unwrap();
        (name, (std::fs::read(&path).unwrap(), written))
    });
    files.collect()
}

/// Changes something behind the back of the store. SQLite itself finds nothing wrong with it.
fn change_behind(path: &Path, change: &str) {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(change).unwrap();
    let check = "PRAGMA integrity_check";
    let check: String = conn.query_row(check, [], |row| row.get(0)).unwrap();
    assert_eq!(check, "ok");
}

#[test]
fn a_history_of_a_newer_app_is_refused_and_nothing_changes() {
    let folder = Scratch::new("newer");
    let path = folder.path().join("history-1.db");
    filled(&folder, &Story::of(4, 1, 3)).close().unwrap();
    change_behind(&path, &raised(2, 2));
    let before = contents(folder.path());
    assert_eq!(Database::open(&path, 1).err(), Some(Fault::Newer(2)));
    assert_eq!(contents(folder.path()), before);

    // The newer app crashed, and that it is newer is only in the `-wal` file.
    let other = Scratch::new("newer-wal");
    change_behind(&path, &raised(1, 1));
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(&raised(3, 3)).unwrap();
    for name in ["history-1.db", "history-1.db-wal"] {
        std::fs::copy(folder.path().join(name), other.path().join(name)).unwrap();
    }
    let before = contents(other.path());
    assert!(!before["history-1.db-wal"].0.is_empty());
    let path = other.path().join("history-1.db");
    assert_eq!(Database::open(&path, 1).err(), Some(Fault::Newer(3)));
    assert_eq!(contents(other.path()), before);
}

/// What a later version changes about a file to be left alone: `user_version`, and what `meta` says.
fn raised(version: u32, format: u32) -> String {
    let format = format.to_string();
    let crc = checksum(&[b"format", format.as_bytes()]);
    format!(
        "PRAGMA user_version={version};
         UPDATE meta SET value = '{format}', crc = {crc} WHERE key = 'format'"
    )
}

/// Refusing a file as newer is for good, so one changed byte must not be enough for that.
#[test]
fn a_damaged_version_is_not_taken_for_a_newer_one() {
    let opens = |changes: &str| {
        let folder = Scratch::new("version");
        let path = folder.path().join("history-1.db");
        filled(&folder, &Story::of(4, 1, 3)).close().unwrap();
        change_behind(&path, changes);
        Database::open(&path, 1).err()
    };
    let spoiled = "PRAGMA user_version=2; UPDATE meta SET crc = 7 WHERE key = 'format'";
    let without = "PRAGMA user_version=2; DELETE FROM meta WHERE key = 'format'";
    for damage in [&raised(2, 1), &raised(0, 1), spoiled, without] {
        assert!(matches!(opens(damage), Some(Fault::Damaged(_))), "{damage}");
    }
    // A later version may even keep that in another way. And what `meta` says has a checksum.
    let unknown = "PRAGMA user_version=2; ALTER TABLE meta RENAME TO about";
    let other = "PRAGMA user_version=2; ALTER TABLE meta RENAME COLUMN crc TO sum";
    for newer in [&raised(2, 2), &raised(1, 2), unknown, other] {
        assert_eq!(opens(newer), Some(Fault::Newer(2)), "{newer}");
    }
    assert_eq!(opens(&raised(1, 1)), None);
}

/// A later version may know edits that this one does not. What is before one of them can be read, and so can what
/// comes behind a point after it.
#[test]
fn rows_of_a_later_format_are_only_in_the_way_where_they_are_needed() {
    let folder = Scratch::new("later-rows");
    let story = Story::new(21, 2).with(1, 40);
    let database = filled(&folder, &story);
    let path = database.path().to_owned();
    database.close().unwrap();
    let later = story.len() + 1;
    write_later_row(
        &path,
        later,
        story.drafts[0],
        story.script(0, later).version(),
    );
    let mut database = Database::open(&path, 1).unwrap();
    assert_eq!(database.newest(), later);
    let refused = |database: &Database, to: u64| {
        let mut stretch = database.stretch(to, None).unwrap().unwrap();
        while database.fetch(&mut stretch, 100).unwrap() {}
        stretch.read().map(|_| ()).map_err(Fault::from)
    };
    // They are packed like all others, and stay what they are.
    let rows = database.all_rows().unwrap();
    for _ in 0..2 {
        assert_script(&database, &story, story.len());
        assert_eq!(refused(&database, later), Err(Fault::Newer(2)));
        while database.pack_some(&[], 100).unwrap() {}
        assert_eq!(database.all_rows().unwrap(), rows);
    }
    let own = &rows[rows.len() - 1];
    assert_eq!((own.id, own.format), (later, 2));
    let mut point = story.point(story.len(), None);
    point.row.after = later;
    point.copies.iter_mut().for_each(|copy| copy.after = later);
    database.put(&point).unwrap();
    let (past, bad) = read(&database, later);
    assert_is(past.project(), story.project(story.len()), "the point");
    assert_eq!(bad, None);

    // A point or a full copy of a later format.
    let later = |json: &str| zstd::encode_all(json.as_bytes(), 3).unwrap();
    let good = point.copies[0].data.clone();
    point.copies[0].data = later(r#"{"format":7,"scenes":[]}"#);
    database.put(&point).unwrap();
    assert_eq!(refused(&database, point.row.after), Err(Fault::Newer(7)));
    point.copies[0].data = good;
    point.row.data = later(r#"{"format":8,"parts":[]}"#);
    database.put(&point).unwrap();
    let stretch = database.stretch(point.row.after, None);
    assert_eq!(stretch.err(), Some(Fault::Newer(8)));
    assert_script(&database, &story, story.len());
}

#[test]
fn what_is_no_history_is_damage() {
    let folder = Scratch::new("strange");
    let path = folder.path().join("history-1.db");
    let is_damaged = |path: &Path| matches!(Database::open(path, 1), Err(Fault::Damaged(_)));
    assert!(matches!(Database::open(&path, 1), Err(Fault::Disk(_))));
    std::fs::write(&path, "").unwrap();
    assert!(is_damaged(&path));
    std::fs::write(&path, "Not a database at all, but long enough to look at.").unwrap();
    assert!(is_damaged(&path));
    std::fs::remove_file(&path).unwrap();
    change_behind(&path, "CREATE TABLE cats(name TEXT); PRAGMA user_version=1");
    assert!(is_damaged(&path));

    for damage in [
        "DROP TABLE records",
        "ALTER TABLE packs RENAME TO pucks",
        "ALTER TABLE copies RENAME COLUMN data TO date",
        "UPDATE meta SET value = '7-6-5' WHERE key = 'lost'",
        "ALTER TABLE points RENAME COLUMN open TO opened",
        "DROP TABLE points",
        "UPDATE points SET at_ms = 1 WHERE after_id = 3",
        "UPDATE files SET at_ms = 7 WHERE id = 1",
        "UPDATE records SET at_ms = 1 WHERE id = (SELECT max(id) FROM records)",
    ] {
        let folder = Scratch::new("strange-inside");
        let story = Story::of(4, 1, 3);
        let mut database = filled(&folder, &story);
        put_points(&mut database, &story, &[3]);
        let file = known(story.drafts[0], 1, FileState::Read, 3, "A");
        database.add_file(&file).unwrap();
        let path = database.path().to_owned();
        database.close().unwrap();
        let lost = "INSERT OR REPLACE INTO meta VALUES('lost', '9-9', 1)";
        change_behind(
            &path,
            &format!("{lost}; DELETE FROM meta WHERE key = 'lost'"),
        );
        assert!(Database::open(&path, 1).is_ok());
        let first = if damage.contains("lost") { lost } else { "" };
        change_behind(&path, &format!("{first}; {damage}"));
        assert!(is_damaged(&path), "{damage}");
    }
}

#[test]
fn several_writes_at_once_are_all_or_none() {
    let folder = Scratch::new("at-once");
    let story = Story::of(5, 1, 10);
    let mut database = filled(&folder, &story);
    let failed: Result<(), Fault> = database.at_once(|database| {
        database.put(&story.point(10, None))?;
        let mut point = story.point(10, None);
        point.row.after = 11;
        point.copies[0].after = 11;
        database.put(&point)?;
        let file = known(story.drafts[0], 1, FileState::Read, 3, "A");
        assert_eq!(database.add_file(&file)?, 1);
        assert_eq!((database.newest(), database.newest_file()), (11, 1));
        // One inside of another would end the first too soon. That is a mistake and not the disk.
        let within = database.at_once(|_| Ok(()));
        assert!(matches!(within, Err(Fault::Misuse(_))), "{within:?}");
        Err(Fault::Interrupted)
    });
    assert_eq!(failed, Err(Fault::Interrupted));
    assert_eq!((database.newest(), database.newest_file()), (10, 0));
    // The frame of the row that is gone is not counted on.
    let file = known(story.drafts[0], 1, FileState::Read, 3, "A");
    assert_eq!(database.add_file(&file).unwrap(), 1);
    assert!(database.frame_of(story.drafts[0], 1).unwrap().is_some());
    // The same point twice is one.
    put_points(&mut database, &story, &[10]);
    put_points(&mut database, &story, &[10]);
    assert_holds(&database, &story);
}

#[test]
fn a_number_is_never_used_twice() {
    let folder = Scratch::new("numbers");
    let story = Story::of(6, 1, 10);
    let mut database = filled(&folder, &story);
    while database.pack_some(&[], 100).unwrap() {}
    for n in [0, 4, 9] {
        let again = database.append(&story.records[n]);
        assert!(matches!(again, Err(Fault::Misuse(_))));
    }
    // And none is left out, because that would look like damage.
    let mut later = story.records[0].clone();
    later.id = database.newest() + 2;
    assert!(matches!(database.append(&later), Err(Fault::Misuse(_))));
    assert_holds(&database, &story);
}

#[test]
fn script_files_are_remembered() {
    let folder = Scratch::new("files");
    let mut database = filled(&folder, &Story::of(6, 1, 3));
    let part = |n: u8| PartId::from_u128(u128::from(n % 2));
    let file = |n: u8, state| known(part(n), n / 2, state, 3, "Salt");
    for n in 0..10 {
        let id = database.add_file(&file(n, FileState::Started)).unwrap();
        assert_eq!(id, u64::from(n) + 1);
    }
    // From started to finished, once.
    assert!(database.finish_file(4).unwrap());
    assert!(!database.finish_file(4).unwrap());
    assert!(!database.finish_file(99).unwrap());
    let read = database.add_file(&file(3, FileState::Read)).unwrap();
    assert!(!database.finish_file(read).unwrap());

    let path = database.path().to_owned();
    drop(database);
    let mut database = Database::open(&path, 1).unwrap();
    let same = database.files_with_hash(&[1; 32]).unwrap();
    let ids: Vec<u64> = same.iter().map(|row| row.id).collect();
    assert_eq!(ids, [11, 4, 3]);
    let without_frame = |file: KnownFile| KnownFile {
        frame: None,
        ..file
    };
    let finished = without_frame(file(3, FileState::Finished));
    assert_eq!(same[1].file, finished);
    assert_eq!(same[2].file, without_frame(file(2, FileState::Started)));
    let ids = |below| {
        let files = database.files_of(part(1), below, 3).unwrap();
        files.into_iter().map(|row| row.id).collect::<Vec<_>>()
    };
    assert_eq!(ids(None), [11, 10, 8]);
    assert_eq!(ids(Some(8)), [6, 4, 2]);
    assert!(ids(Some(2)).is_empty());
    assert_eq!(database.file(12).unwrap(), None);
    assert_eq!(database.newest_file(), 11);
    let combined = file(1, FileState::Combined);
    assert_eq!(database.add_file(&combined).unwrap(), 12);
}

/// A frame is only written when it changes, and every file still knows its own.
#[test]
fn what_surrounds_a_script_is_kept_for_every_file() {
    let folder = Scratch::new("frames");
    let mut database = filled(&folder, &Story::of(6, 1, 3));
    let (one, other) = (PartId::from_u128(1), PartId::from_u128(2));
    let mut expected = vec![];
    for n in 0..1_100_u32 {
        let draft = if n % 3 == 0 { other } else { one };
        let title = if draft == one && n >= 20 {
            "New"
        } else {
            "Old"
        };
        let file = known(draft, 1, FileState::Finished, 3, title);
        expected.push((draft, title, database.add_file(&file).unwrap()));
        if n == 500 {
            let path = database.path().to_owned();
            drop(database);
            database = Database::open(&path, 1).unwrap();
        }
    }
    let mut written = 0;
    for (draft, title, id) in expected {
        let (found, _) = database.frame_of(draft, id).unwrap().unwrap();
        assert_eq!(found, frame(title), "file {id}");
        written += u32::from(database.file(id).unwrap().unwrap().frame.is_some());
    }
    // Three times because it was new, and now and then again.
    assert!((4..10).contains(&written), "{written}");
    assert!(
        database
            .frame_of(PartId::from_u128(9), 50)
            .unwrap()
            .is_none()
    );

    // A damaged row may have held another frame, so what comes after it is not certain any more.
    let path = database.path().to_owned();
    database.close().unwrap();
    change_behind(&path, "DELETE FROM files WHERE id = 60");
    let database = Database::open(&path, 1).unwrap();
    assert!(database.frame_of(one, 59).unwrap().is_some());
    for id in [60, 61, 62] {
        assert!(matches!(database.frame_of(one, id), Err(Fault::Damaged(_))));
    }
    database.close().unwrap();
    change_behind(&path, "UPDATE files SET size = 0 WHERE id = 30");
    let mut database = Database::open(&path, 1).unwrap();
    assert!(database.frame_of(one, 29).unwrap().is_some());
    for id in [30, 31, 59, 60, 61] {
        assert!(matches!(database.frame_of(one, id), Err(Fault::Damaged(_))));
    }
    // It is written again as soon as there is a new file.
    let path = database.path().to_owned();
    database
        .add_file(&known(one, 1, FileState::Read, 3, "New"))
        .unwrap();
    database.close().unwrap();
    change_behind(&path, "DELETE FROM files WHERE id = 1101");
    let mut database = Database::open(&path, 1).unwrap();
    let id = database.add_file(&known(one, 1, FileState::Read, 3, "New"));
    assert_eq!(
        database.frame_of(one, id.unwrap()).unwrap().unwrap().0,
        frame("New")
    );
}

#[test]
fn a_file_comes_with_its_draft_and_its_frame() {
    let folder = Scratch::new("bare-file");
    let mut database = filled(&folder, &Story::of(6, 1, 3));
    let whole = known(PartId::from_u128(1), 1, FileState::Read, 3, "A");
    let bare = [
        KnownFile {
            frame: None,
            ..whole.clone()
        },
        KnownFile {
            part: None,
            ..whole.clone()
        },
    ];
    for file in bare {
        assert!(matches!(database.add_file(&file), Err(Fault::Misuse(_))));
    }
    assert_eq!(database.add_file(&whole).unwrap(), 1);
}

#[test]
fn the_script_of_every_file_can_be_had() {
    let folder = Scratch::new("file-scripts");
    let story = Story::new(31, 2).with(1, 80);
    let mut database = filled(&folder, &story);
    let mut writer = common::core::Writer::new(common::core::small_script());
    writer.types("From somewhere else.");
    let foreign = writer.session.document();
    for after in [0, story.whole(13), story.len()] {
        let mut file = known(story.drafts[1], 1, FileState::Finished, after, "A");
        for script in [None, Some(foreign)] {
            file.script = script.map(|script| pack_copy(script).unwrap());
            if script.is_some() {
                file.part = Some(foreign.part());
            }
            let id = database.add_file(&file).unwrap();
            let kept = database.file(id).unwrap().unwrap();
            match (database.script_in(&kept).unwrap().unwrap(), script) {
                (Script::Own(own), Some(script)) => assert_eq!(&*own, script),
                (Script::At(mut stretch), None) => {
                    while database.fetch(&mut stretch, 100).unwrap() {}
                    let (past, bad) = stretch.read().unwrap();
                    assert_eq!(bad, None);
                    let own = past.project().document(kept.part.unwrap());
                    assert_eq!(own, Some(story.script(1, after)));
                }
                (found, _) => panic!("{found:?}"),
            }
        }
    }
    let beyond = known(
        story.drafts[1],
        1,
        FileState::Finished,
        story.len() + 1,
        "A",
    );
    assert!(database.script_in(&beyond).unwrap().is_none());
    // A file says of which document it is, and the script in it says it too.
    let mut other = known(story.drafts[1], 1, FileState::Finished, 0, "A");
    other.script = Some(pack_copy(foreign).unwrap());
    let refused = database.script_in(&other).map(|_| ());
    assert!(matches!(refused, Err(Fault::Damaged(_))));
}

#[test]
fn sessions_are_remembered_and_a_crash_shows() {
    let folder = Scratch::new("sessions");
    let database = filled(&folder, &Story::of(6, 1, 3));
    let sitting = |n: u128, closed_ms| Sitting {
        session: SessionId::from_u128(n),
        app: "0.1.0".to_owned(),
        // The clock was set back in between.
        opened_ms: 1_000 - n as i64,
        closed_ms,
    };
    for n in 1..=3 {
        database.open_session(&sitting(n, None)).unwrap();
        if n != 2 {
            let session = SessionId::from_u128(n);
            assert!(database.close_session(session, 5_000).unwrap());
            assert!(!database.close_session(session, 6_000).unwrap());
        }
    }
    assert!(!database.close_session(SessionId::from_u128(4), 1).unwrap());
    let path = database.path().to_owned();
    database.close().unwrap();
    let database = Database::open(&path, 1).unwrap();
    let expected = [
        sitting(1, Some(5_000)),
        sitting(2, None),
        sitting(3, Some(5_000)),
    ];
    assert_eq!(database.sessions().unwrap(), expected);
}

/// Changes one row behind the back of the store and opens the file again.
fn spoil(database: Database, change: &str) -> Database {
    let (path, number) = (database.path().to_owned(), database.number());
    database.close().unwrap();
    change_behind(&path, change);
    Database::open(&path, number).unwrap()
}

#[test]
fn a_changed_value_in_any_column_of_an_edit_is_noticed() {
    let columns = [
        "format = 2",
        "session = replace(session, substr(session, 1, 1), 'z')",
        "seq = seq + 1",
        "rest = 1",
        "rest = -1",
        "at_ms = at_ms + 1",
        "part = ''",
        "part = 'x'",
        "open = ''",
        "open = part",
        "base = base + 1",
        "origin = 'menu'",
        "step_session = NULL",
        "step = NULL",
        "step_session = NULL, step = NULL",
        "step = step + 1",
        "edit = replace(edit, 'before', 'befor3')",
        "edit = edit || ' '",
        "crc = crc + 1",
        "crc = -1",
        "seq = 'three'",
        "edit = x'00ff'",
        "base = -1",
    ];
    for column in columns {
        let folder = Scratch::new("spoiled");
        let mut story = Story::of(7, 1, 30);
        Arc::make_mut(&mut story.records[19].record).origin = Origin::Typing;
        let change = format!("UPDATE records SET {column} WHERE id = 20");
        let database = spoil(filled(&folder, &story), &change);
        let mut stretch = database.stretch(30, None).unwrap().unwrap();
        while database.fetch(&mut stretch, 7).unwrap() {}
        assert!(stretch.is_damaged(), "{column}");
        let (past, bad) = stretch.read().unwrap();
        assert_eq!(bad.map(|bad| bad.id), Some(20), "{column}");
        // Everything before it is still good.
        assert_eq!(past.document(), story.script(0, 19));
        assert!(matches!(database.all_rows(), Err(Fault::Damaged(_))));
        assert!(
            matches!(check(database), Err(Fault::Damaged(_))),
            "{column}"
        );
    }
}

/// An empty column counts as nothing in the checksum, so it has to be empty in both.
#[test]
fn half_a_step_is_damage() {
    let folder = Scratch::new("half-step");
    let mut story = Story::of(7, 1, 30);
    Arc::make_mut(&mut story.records[19].record).step = None;
    let database = filled(&folder, &story);
    assert_eq!(database.all_rows().unwrap()[19].step, None);
    let database = spoil(database, "UPDATE records SET step = 3 WHERE id = 20");
    assert!(matches!(database.all_rows(), Err(Fault::Damaged(_))));
}

/// Looks through all of a file, in small portions.
fn check(mut database: Database) -> Result<(), Fault> {
    let mut check = database.start_check();
    while database.check_some(&mut check, 1_000)? {}
    database.check_structure(&Arc::new(AtomicBool::new(false)))
}

/// The edits before the damage can be had, and those behind the next point. An edit of several parts is there with all
/// of its records or not at all. What is still good of the other parts is another matter: see `salvage.rs`.
#[test]
fn damage_costs_only_what_cannot_be_had_without_it() {
    for seed in 0..6 * times() {
        for is_gone in [false, true] {
            let folder = Scratch::new("doubt");
            let story = Story::new(200 + seed, 2).with(1, 60);
            let mut database = filled(&folder, &story);
            put_points(&mut database, &story, &[45]);
            let point = story.whole(45);
            // Once any edit, and once the middle or the end of one of several parts.
            let (from, to) = story.several_from(15);
            for bad_id in [20 + seed % 20, from, to] {
                if bad_id > point {
                    continue;
                }
                let copied = common::left_behind(folder.path());
                let path = copied.path().join("history-1.db");
                let change = if is_gone {
                    format!("DELETE FROM records WHERE id = {bad_id}")
                } else {
                    format!("UPDATE records SET seq = 999 WHERE id = {bad_id}")
                };
                change_behind(&path, &change);
                let database = Database::open(&path, 1).unwrap();
                let good = story.whole(bad_id - 1);
                for after in 0..=story.len() {
                    if after < bad_id || after >= point {
                        assert_script_or_torn(&database, &story, after);
                        continue;
                    }
                    let (past, bad) = read(&database, after);
                    assert_eq!(bad.map(|bad| bad.id), Some(good + 1), "after {after}");
                    assert_is(past.project(), story.project(good), "before it");
                }
                assert!(matches!(check(database), Err(Fault::Damaged(_))));
            }
        }
    }
}

/// What lies before a new beginning does not lead to it, even if it looks as if it did.
#[test]
fn nothing_is_older_than_a_new_beginning() {
    let folder = Scratch::new("beginning");
    let story = Story::of(9, 1, 60);
    let mut database = filled(&folder, &story);
    put_points(&mut database, &story, &[20]);
    database.put(&story.point(40, None)).unwrap();
    let older = |start: u64| database.older(start, story.project(start)).unwrap();
    assert!(older(40).is_none());
    assert_eq!(older(20).unwrap().start(), 0);
    assert!(older(0).is_none());
    let (past, _) = read(&database, 60);
    assert!(!Session::resume(past).wants_older());
    let (past, _) = read(&database, 30);
    assert!(Session::resume(past).wants_older());
}

/// Where the history begins anew there may have been a point before, of a project with more in it.
#[test]
fn a_new_beginning_leaves_no_copy_of_what_was_there_before() {
    let folder = Scratch::new("anew");
    let story = Story::new(9, 2).with(1, 30);
    let mut database = filled(&folder, &story);
    let after = story.whole(20);
    put_points(&mut database, &story, &[after]);
    let alone = Story::of(9, 1, 0);
    let (project, open) = (alone.project(0), alone.open(0));
    let point = Point::of(project, open, after, 0, None).unwrap();
    database.put(&point).unwrap();
    let path = database.path().to_owned();
    database.close().unwrap();
    let conn = rusqlite::Connection::open(path).unwrap();
    let query = "SELECT part FROM copies WHERE after_id = ?1";
    let mut query = conn.prepare(query).unwrap();
    let parts = query.query_map([after as i64], |row| row.get::<_, String>(0));
    let parts: Vec<_> = parts.unwrap().map(Result::unwrap).collect();
    assert_eq!(parts, [open.to_string()]);
}

/// A record says that others of its edit are before it, and what is there is something else.
#[test]
fn an_edit_that_lacks_its_beginning_is_bad() {
    let folder = Scratch::new("beginning-gone");
    let story = Story::of(9, 1, 4);
    let mut database = filled(&folder, &story);
    let mut story = story;
    story.goes_on(1);
    let mut last = story.records[4].clone();
    last.parts = vec![PartId::from_u128(1), last.record.part().unwrap()];
    assert_eq!(last.edit(), (4, 5));
    database.append(&last).unwrap();
    let (past, bad) = read(&database, 5);
    assert_eq!(bad.map(|bad| bad.id), Some(5));
    assert_is(past.project(), story.project(4), "before it");
}

#[test]
fn a_damaged_point_or_copy_is_passed_over() {
    for change in [
        "copies SET at_ms = 9",
        "copies SET version = version + 1",
        "copies SET version = -1",
        "copies SET data = x'00'",
        "copies SET crc = 0",
        "copies SET part = 'x'",
        "copies SET part = replace(part, substr(part, 1, 1), 'z')",
        // Values of another kind, and a number that is none here.
        "copies SET at_ms = 'soon'",
        "copies SET data = 'text'",
        "copies SET crc = -1",
        "points SET at_ms = 9",
        "points SET open = 'x'",
        "points SET open = replace(open, substr(open, 1, 1), 'z')",
        "points SET starts = 1",
        "points SET starts = 2",
        "points SET data = x'00'",
        "points SET crc = 0",
        "points SET at_ms = 'soon'",
        "points SET data = 'text'",
        "points SET crc = -1",
    ] {
        let folder = Scratch::new("spoiled-copy");
        let story = Story::of(9, 1, 40);
        let mut database = filled(&folder, &story);
        put_points(&mut database, &story, &[10, 25, 30]);
        let database = spoil(database, &format!("UPDATE {change} WHERE after_id = 25"));
        for after in 0..=40 {
            let mut stretch = database.stretch(after, None).unwrap().unwrap();
            while database.fetch(&mut stretch, 100).unwrap() {}
            let saw_it = (25..30).contains(&after);
            assert_eq!(stretch.is_damaged(), saw_it, "{change} after {after}");
            let (past, bad) = stretch.read().unwrap();
            assert_is(past.project(), story.project(after), change);
            assert_eq!(bad, None);
        }
        assert!(
            matches!(check(database), Err(Fault::Damaged(_))),
            "{change}"
        );
    }
    // Without another point nothing leads to the project, and that is not the same as an empty history.
    for change in ["copies SET at_ms = 9", "points SET at_ms = 9"] {
        let folder = Scratch::new("spoiled-copies");
        let story = Story::of(9, 1, 6);
        let mut database = filled(&folder, &story);
        database.put(&story.point(6, None)).unwrap();
        let database = spoil(database, &format!("UPDATE {change} WHERE after_id = 0"));
        let stretch = database.stretch(3, None);
        assert!(matches!(stretch, Err(Fault::Damaged(_))), "{change}");
    }
}

/// A row that vanished leaves no trace of its own, but the list of the point says that there was one. An older copy
/// of the same document is not taken in its place.
#[test]
fn a_copy_that_has_vanished_is_missed() {
    let folder = Scratch::new("vanished");
    let story = Story::new(9, 2).with(1, 60);
    let mut database = filled(&folder, &story);
    put_points(&mut database, &story, &[25, 40]);
    let point = story.whole(40);
    let change = format!("DELETE FROM copies WHERE after_id = {}", story.whole(25));
    let database = spoil(database, &change);
    // Only those that did not change until the next point were needed there.
    let still = story.drafts.iter().any(|part| {
        let version = |after| story.project(after).document(*part).unwrap().version();
        version(25) == version(40)
    });
    for after in 0..=story.len() {
        let mut stretch = database.stretch(after, None).unwrap().unwrap();
        while database.fetch(&mut stretch, 100).unwrap() {}
        let saw_it = (story.whole(25)..point).contains(&after) || (after >= point && still);
        assert_eq!(stretch.is_damaged(), saw_it, "after {after}");
        assert_script_or_torn(&database, &story, after);
    }
    assert!(matches!(check(database), Err(Fault::Damaged(_))));
}

#[test]
fn a_changed_pack_file_session_or_note_is_noticed() {
    let changes = [
        "UPDATE packs SET last_id = last_id - 1",
        "UPDATE packs SET first_ms = 5",
        "UPDATE packs SET last_ms = 5",
        "UPDATE packs SET session = 'x'",
        "UPDATE packs SET data = data || x'00'",
        "UPDATE packs SET crc = 0",
        "UPDATE files SET size = 1",
        "UPDATE files SET part = NULL",
        "UPDATE files SET part = ''",
        "UPDATE files SET state = 'saved'",
        "UPDATE files SET state = 'finished'",
        "UPDATE files SET sha256 = zeroblob(32)",
        "UPDATE files SET sha256 = x'01'",
        "UPDATE files SET saves = '{\"a\":1}'",
        "UPDATE files SET data = x'01'",
        "UPDATE files SET frame = NULL",
        "UPDATE sessions SET app = '0.2.0'",
        "UPDATE sessions SET opened_ms = 1",
        "UPDATE sessions SET closed_ms = 1",
        "UPDATE sessions SET session = 'x'",
        "UPDATE meta SET value = 'old' WHERE key = 'made'",
        "UPDATE meta SET key = 'follow' WHERE key = 'follows'",
    ];
    for change in changes {
        let folder = Scratch::new("spoiled-rows");
        let mut story = Story::of(8, 1, 40);
        let mut database = filled(&folder, &story);
        while database.pack_some(&[], 1_000).unwrap() {}
        let packed = story.records.len();
        story.reopen();
        story.goes_on(3);
        for stored in &story.records[packed..] {
            database.append(stored).unwrap();
        }
        for n in 0..2 {
            let mut file = known(story.drafts[0], 1, FileState::Started, 3, "A");
            file.size += n;
            database.add_file(&file).unwrap();
        }
        let sitting = Sitting {
            session: SessionId::from_u128(1),
            app: "0.1.0".to_owned(),
            opened_ms: 9,
            closed_ms: None,
        };
        database.open_session(&sitting).unwrap();
        let path = database.path().to_owned();
        database.close().unwrap();
        assert_eq!(check(Database::open(&path, 1).unwrap()), Ok(()));
        let first = if change.contains("files") {
            " WHERE id = 1"
        } else {
            ""
        };
        change_behind(&path, &format!("{change}{first}"));
        // It is found when the file is opened, or when it is looked through.
        let checked = Database::open(&path, 1).and_then(check);
        assert!(matches!(checked, Err(Fault::Damaged(_))), "{change}");
    }
}

/// A pack is one row, but only the frame that is damaged is lost.
#[test]
fn a_pack_with_a_damaged_frame_costs_the_edits_in_that_frame() {
    let folder = Scratch::new("frame");
    let story = Story::of(8, 1, 350);
    let mut database = filled(&folder, &story);
    put_points(&mut database, &story, &[150, 250]);
    while database.pack_some(&[], 300).unwrap() {}
    let path = database.path().to_owned();
    database.close().unwrap();
    let conn = rusqlite::Connection::open(&path).unwrap();
    let query = "SELECT data FROM packs WHERE first_id = 1";
    let data: Vec<u8> = conn.query_row(query, [], |row| row.get(0)).unwrap();
    let start = [0x28, 0xb5, 0x2f, 0xfd];
    let is_start = |at: &usize| data[*at..].starts_with(&start);
    let frames: Vec<usize> = (0..data.len()).filter(is_start).collect();
    assert_eq!(frames.len(), 3);
    drop(conn);
    // Edits 101 to 200 are in the second frame. The bytes are in its start, its head, its middle and its
    // checksum.
    for at in [0, 4, 60, frames[2] - frames[1] - 1] {
        let mut spoiled = data.clone();
        spoiled[frames[1] + at] ^= 0x20;
        let conn = rusqlite::Connection::open(&path).unwrap();
        let change = "UPDATE packs SET data = ?1 WHERE first_id = 1";
        conn.execute(change, [&spoiled]).unwrap();
        drop(conn);
        let database = Database::open(&path, 1).unwrap();
        for after in [30, 100, 101, 149, 150, 151, 200, 249, 250, 300, 350] {
            let mut stretch = database.stretch(after, None).unwrap().unwrap();
            while database.fetch(&mut stretch, 20).unwrap() {}
            assert_eq!(stretch.is_damaged(), !matches!(after, 150 | 250));
            let (past, bad) = stretch.read().unwrap();
            let bad_id = match after {
                101..=149 => Some(101),
                151..=249 => Some(151),
                _ => None,
            };
            assert_eq!(bad.map(|bad| bad.id), bad_id, "byte {at} after {after}");
            let good = bad_id.map_or(after, |id| id - 1);
            assert_eq!(past.document(), story.script(0, good));
        }
    }
}

#[test]
fn a_damaged_edit_is_not_packed_away() {
    let folder = Scratch::new("no-pack");
    let story = Story::of(12, 1, 30);
    let database = filled(&folder, &story);
    let mut database = spoil(database, "UPDATE records SET at_ms = 7 WHERE id = 9");
    let packed = database.pack_some(&[], 100);
    assert!(matches!(packed, Err(Fault::Damaged(_))));
    let (past, bad) = read(&database, 30);
    assert_eq!(past.document(), story.script(0, 8));
    assert_eq!(bad.map(|bad| bad.id), Some(9));
}

/// A pack has no gaps. Where edits were lost, a new one begins.
#[test]
fn edits_on_both_sides_of_a_gap_are_packed_apart() {
    let folder = Scratch::new("pack-gap");
    let mut story = Story::of(12, 1, 30);
    let mut later = story.records.split_off(12);
    story.records.truncate(10);
    let mut database = filled(&folder, &story);
    database.add_lost(&"11-12".parse().unwrap()).unwrap();
    for stored in &later {
        database.append(stored).unwrap();
    }
    while database.pack_some(&[], 100).unwrap() {}
    story.records.append(&mut later);
    let rows = database.all_rows().unwrap();
    let ids: Vec<u64> = rows.iter().map(|row| row.id).collect();
    let expected: Vec<u64> = story.records.iter().map(|stored| stored.id).collect();
    assert_eq!(ids, expected);
    assert_eq!(check(database), Ok(()));
}

#[test]
fn an_open_session_is_never_packed() {
    let folder = Scratch::new("open");
    let story = Story::of(13, 1, 10);
    let mut database = filled(&folder, &story);
    let open = story.open_sessions();
    assert!(!database.pack_some(&open, 100).unwrap());
    let other = SessionId::from_u128(1);
    assert!(database.pack_some(&[other], 100).unwrap());
    assert!(!database.pack_some(&[], 100).unwrap());
}

/// Edits are packed by their size too, so that one portion never holds up the others for long.
#[test]
fn edits_of_megabytes_are_packed_in_small_portions() {
    let folder = Scratch::new("large");
    let mut story = Story::new(1, 1);
    let mut writer = common::core::Writer::new(common::core::small_script());
    let text = "The lamp turns. ".repeat(5_000_000 / 16);
    let first = writer.session.project().clone();
    writer.put(&text, Origin::Paste).unwrap();
    writer.undo().unwrap();
    writer.redo().unwrap();
    writer.types("a");
    let path = folder.path().join("history-1.db");
    let mut database = Database::create(&path, 1, "", Made::New, None).unwrap();
    let point = Point::of(&first, writer.session.draft(), 0, 0, None);
    database.put(&point.unwrap()).unwrap();
    story.records.clear();
    for (id, record) in (1..).zip(writer.session.records()) {
        let stored = ecrit_store::history::format::Stored {
            id,
            at_ms: 0,
            parts: vec![],
            record: Arc::clone(record),
        };
        database.append(&stored).unwrap();
    }
    let mut packs = 0;
    while database.pack_some(&[], 1_000).unwrap() {
        packs += 1;
    }
    // The two large ones are not packed together.
    assert_eq!(packs, 2);
    let (past, bad) = read(&database, 4);
    assert_eq!((past.document(), bad), (writer.session.document(), None));
}

/// Long work ends as soon as an edit is waiting, and nothing has changed then.
#[test]
fn a_check_gives_way() {
    let folder = Scratch::new("hurry");
    let story = Story::of(14, 1, 2_000);
    let mut database = filled(&folder, &story);
    let hurry = Arc::new(AtomicBool::new(true));
    assert_eq!(database.check_structure(&hurry), Err(Fault::Interrupted));
    // Everything else goes on as always.
    assert_eq!(database.all_rows().unwrap().len() as u64, story.len());
    hurry.store(false, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(database.check_structure(&hurry), Ok(()));
    assert_holds(&database, &story);
}

/// Edits go on arriving while the file is looked through.
#[test]
fn a_check_goes_on_while_edits_arrive_and_are_packed() {
    let folder = Scratch::new("check-busy");
    let mut story = Story::of(15, 2, 100);
    let mut database = filled(&folder, &story);
    let mut check = database.start_check();
    let mut portions = 0;
    while database.check_some(&mut check, 3_000).unwrap() {
        portions += 1;
        story.goes_on(1);
        while database.newest() < story.len() {
            let next = &story.records[database.newest() as usize];
            database.append(next).unwrap();
        }
        database.pack_some(&story.open_sessions(), 10).unwrap();
        let file = known(story.drafts[0], 1, FileState::Read, 3, "A");
        database.add_file(&file).unwrap();
    }
    assert!(portions > 5, "{portions}");
    assert_holds(&database, &story);
}

#[test]
fn a_frame_is_kept_whole() {
    for line_ending in ["\n", "\r\n", "\r"] {
        let frame = ecrit_core::fountain::Frame {
            top: "\u{feff}Title: \"Salz\"\r\n\r\n".to_owned(),
            end: "\r\n/* BEAT: {} */".to_owned(),
            line_ending,
        };
        let packed = pack_frame(&frame).unwrap();
        assert_eq!(
            ecrit_store::history::format::unpack_frame(&packed),
            Ok(frame)
        );
    }
}

/// The copy is a history like any other, and making it changes nothing.
#[test]
fn all_of_it_can_be_copied_into_one_file() {
    let folder = Scratch::new("copy ü into");
    let story = Story::of(16, 2, 200);
    let mut database = filled(&folder, &story);
    let other = folder.path().join("other 'file' & 100%.db");
    let hurry = Arc::new(AtomicBool::new(true));
    assert_eq!(database.copy_into(&other, &hurry), Err(Fault::Interrupted));
    std::fs::remove_file(&other).unwrap();
    hurry.store(false, std::sync::atomic::Ordering::Relaxed);
    database.copy_into(&other, &hurry).unwrap();
    assert_holds(&database, &story);
    assert_holds(&Database::open(&other, 1).unwrap(), &story);
}

/// Everything that takes long can be done on other threads.
#[test]
fn everything_can_go_to_another_thread() {
    fn goes<T: Send>() {}
    goes::<Database>();
    goes::<ecrit_store::history::open::History>();
    goes::<ecrit_store::history::open::Flusher>();
    goes::<ecrit_store::history::stretch::Stretch>();
    goes::<Point>();
    goes::<Past>();
}

/// The threads give a row its number before it is written, and after trouble some are written again.
#[test]
fn a_file_can_be_put_where_its_number_says() {
    let folder = Scratch::new("put-file");
    let story = Story::of(8, 1, 3);
    let mut database = filled(&folder, &story);
    let draft = story.drafts[0];
    let started = known(draft, 1, FileState::Started, 3, "A");
    database.put_file(1, &started).unwrap();
    database
        .put_file(2, &known(draft, 2, FileState::Read, 3, "A"))
        .unwrap();
    assert_eq!(database.newest_file(), 2);
    let finished = known(draft, 1, FileState::Finished, 3, "A");
    for _ in 0..2 {
        database.put_file(1, &finished).unwrap();
        assert_eq!(
            database.file(1).unwrap().unwrap().state,
            FileState::Finished
        );
    }
    // After trouble the numbers go on, and the row from before is not there yet.
    let other = Scratch::new("put-file-again");
    let mut database = filled(&other, &story);
    database.go_on_after(Reach { edit: 0, file: 6 });
    database.put_file(7, &started).unwrap();
    database.put_file(5, &finished).unwrap();
    assert_eq!(database.file(5).unwrap(), Some(finished));
    assert_eq!(
        (database.newest_file(), database.add_file(&started)),
        (7, Ok(8))
    );
    let mut check = database.start_check();
    while database.check_some(&mut check, 1_000).unwrap() {}
}
