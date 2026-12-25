// SPDX-License-Identifier: GPL-3.0-or-later
//! One history file: what goes in comes out, and what is damaged is noticed.
mod common;

use common::Scratch;
use common::core::{Random, Writer, plain, small_script};
use ecrit_core::{Document, Past, SessionId};
use ecrit_store::history::Fault;
use ecrit_store::history::database::{Database, FileState, KnownFile, Made};
use ecrit_store::history::format::Stored;

/// Edits of several sessions, and the script after each.
struct Story {
    records: Vec<Stored>,
    scripts: Vec<Document>,
}

fn story(seed: u64, sessions: usize, edits: usize) -> Story {
    let mut random = Random(seed);
    let mut writer = Writer::new(small_script());
    let first = writer.session.document().clone();
    let mut story = Story {
        records: vec![],
        scripts: vec![first.clone()],
    };
    for _ in 0..sessions {
        let made = story.records.len();
        while writer.session.records().len() < edits {
            let _ = match random.below(8) {
                0 => writer.undo(),
                1 => writer.redo(),
                _ => writer.anything(&mut random),
            };
        }
        for (n, record) in writer.session.records().iter().enumerate() {
            let mut script = story.scripts[story.scripts.len() - 1].clone();
            script.apply_all(&record.commands).unwrap();
            story.scripts.push(script);
            story.records.push(Stored {
                id: (made + n + 1) as u64,
                at_ms: 1_000 * (made + n) as i64,
                record: ecrit_core::Record::clone(record),
            });
        }
        let records = story.records.iter().map(|stored| stored.record.clone());
        let past = Past::read(first.clone(), true, records).unwrap();
        writer.session = ecrit_core::Session::resume(past);
    }
    story
}

fn filled(folder: &Scratch, story: &Story) -> Database {
    let path = folder.path().join("history-1.db");
    let mut database = Database::create(&path, 1, "", Made::New, None, |database| {
        database.put_copy(&story.scripts[0], 0, 0, true)
    })
    .unwrap();
    for stored in &story.records {
        database.append(stored).unwrap();
    }
    database
}

fn assert_holds(database: &Database, story: &Story) {
    let rows = database.all_rows().unwrap();
    let read: Vec<Stored> = rows.iter().map(|r| Stored::from_row(r).unwrap()).collect();
    assert_eq!(read.len(), story.records.len());
    for (read, stored) in read.iter().zip(&story.records) {
        assert_eq!((read.id, read.at_ms), (stored.id, stored.at_ms));
        assert_eq!(read.record.commands, stored.record.commands);
        assert_eq!(read.record.step, stored.record.step);
    }
}

#[test]
fn edits_come_back_packed_or_not_and_after_reopening() {
    let folder = Scratch::new("database");
    let story = story(1, 3, 120);
    let mut database = filled(&folder, &story);
    assert_eq!(database.newest(), 360);
    assert_holds(&database, &story);

    // The session that is open stays as it is. The closed ones go into packs of 50.
    let open = story.records[359].record.session;
    let mut packs = 0;
    while database.pack_some(Some(open), 50).unwrap() {
        packs += 1;
        assert_holds(&database, &story);
    }
    assert_eq!(packs, 6);
    let path = database.path().to_owned();
    database.close().unwrap();
    assert!(!path.with_extension("db-wal").exists());
    let mut database = Database::open(&path, 1).unwrap().unwrap();
    assert_eq!(database.newest(), 360);
    assert_holds(&database, &story);
    while database.pack_some(None, 1_000).unwrap() {}
    assert_holds(&database, &story);
}

#[test]
fn the_script_after_every_edit_can_be_had() {
    let folder = Scratch::new("scripts");
    let story = story(2, 2, 60);
    let mut database = filled(&folder, &story);
    for after in [17, 40, 99] {
        let script = &story.scripts[after as usize];
        database.put_copy(script, after, 0, false).unwrap();
    }
    while database.pack_some(None, 25).unwrap() {}
    let draft = story.scripts[0].draft();
    for (after, script) in story.scripts.iter().enumerate() {
        let stretch = database.stretch(draft, after as u64).unwrap().unwrap();
        assert!(stretch.copy.after <= after as u64);
        let (past, bad) = stretch.read().unwrap();
        assert_eq!(bad, None);
        assert_eq!(past.document(), script);
        assert_eq!(past.document().version(), script.version());
    }
    let other = ecrit_core::DraftId::from_u128(1);
    assert!(database.stretch(other, 50).unwrap().is_none());
    assert_eq!(database.newest_draft().unwrap(), Some(draft));
}

#[test]
fn only_one_can_have_a_history_open() {
    let folder = Scratch::new("in-use");
    let story = story(3, 1, 3);
    let database = filled(&folder, &story);
    let path = database.path().to_owned();
    assert_eq!(Database::open(&path, 1).err(), Some(Fault::InUse));
    assert_holds(&database, &story);
    drop(database);
    assert!(Database::open(&path, 1).unwrap().is_some());
}

#[test]
fn what_was_never_finished_and_what_is_newer_is_told_apart() {
    let folder = Scratch::new("strange");
    let path = folder.path().join("history-1.db");
    // Making it failed, so nothing of it is there.
    let failed = Database::create(&path, 1, "", Made::New, None, |_| Err(Fault::Full));
    assert_eq!(failed.err(), Some(Fault::Full));
    assert!(Database::open(&path, 1).unwrap().is_none());

    std::fs::remove_file(&path).unwrap();
    filled(&folder, &story(4, 1, 3)).close().unwrap();
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch("PRAGMA user_version=2").unwrap();
    drop(conn);
    assert_eq!(Database::open(&path, 1).err(), Some(Fault::Newer(2)));

    std::fs::write(&path, "Not a database at all, but long enough to look at.").unwrap();
    assert!(matches!(Database::open(&path, 1), Err(Fault::Damaged(_))));
}

#[test]
fn several_writes_at_once_are_all_or_none() {
    let folder = Scratch::new("at-once");
    let story = story(5, 1, 10);
    let mut database = filled(&folder, &story);
    let failed: Result<(), Fault> = database.at_once(|database| {
        database.put_copy(&story.scripts[10], 11, 0, false)?;
        assert_eq!(database.newest(), 11);
        Err(Fault::Interrupted)
    });
    assert_eq!(failed, Err(Fault::Interrupted));
    assert_eq!(database.newest(), 10);
    let copy = &story.scripts[10];
    database.put_copy(copy, 10, 0, false).unwrap();
    assert_holds(&database, &story);
}

fn known(n: u8, state: FileState, after: u64) -> KnownFile {
    KnownFile {
        draft: ecrit_core::DraftId::from_u128(u128::from(n % 2)),
        sha256: [n / 2; 32],
        size: 10 + u64::from(n),
        at_ms: i64::from(n),
        state,
        after,
        saves: "{}".to_owned(),
        script: None,
    }
}

#[test]
fn script_files_are_remembered() {
    let folder = Scratch::new("files");
    let mut database = filled(&folder, &story(6, 1, 3));
    for n in 0..10 {
        let id = database.add_file(&known(n, FileState::Started, 3)).unwrap();
        assert_eq!(id, u64::from(n) + 1);
    }
    // From started to finished, once.
    assert!(database.finish_file(4).unwrap());
    assert!(!database.finish_file(4).unwrap());
    assert!(!database.finish_file(99).unwrap());
    let read = database.add_file(&known(3, FileState::Read, 3)).unwrap();
    assert!(!database.finish_file(read).unwrap());

    let path = database.path().to_owned();
    drop(database);
    let mut database = Database::open(&path, 1).unwrap().unwrap();
    let same = database.files_with_hash(&[1; 32]).unwrap();
    let ids: Vec<u64> = same.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, [11, 4, 3]);
    assert_eq!(same[1].1, known(3, FileState::Finished, 3));
    assert_eq!(same[2].1, known(2, FileState::Started, 3));
    let odd = ecrit_core::DraftId::from_u128(1);
    let ids = |below| {
        let files = database.files_of(odd, below, 3).unwrap();
        files.into_iter().map(|(id, _)| id).collect::<Vec<_>>()
    };
    assert_eq!(ids(None), [11, 10, 8]);
    assert_eq!(ids(Some(8)), [6, 4, 2]);
    assert!(ids(Some(2)).is_empty());
    assert_eq!(database.file(12).unwrap(), None);
    assert_eq!(
        database
            .add_file(&known(1, FileState::Combined, 3))
            .unwrap(),
        12
    );
}

/// Changes one byte of a value behind the back of SQLite's own checks.
fn spoil(database: Database, change: &str) -> Database {
    let (path, number) = (database.path().to_owned(), database.number());
    database.close().unwrap();
    let conn = rusqlite::Connection::open(&path).unwrap();
    assert_eq!(conn.execute(change, []).unwrap(), 1, "{change}");
    let check: String = conn
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(check, "ok");
    drop(conn);
    Database::open(&path, number).unwrap().unwrap()
}

#[test]
fn a_changed_value_in_any_column_of_an_edit_is_noticed() {
    let columns = [
        "id = 900",
        "format = 2",
        "session = replace(session, substr(session, 1, 1), 'z')",
        "seq = seq + 1",
        "at_ms = at_ms + 1",
        "draft = 'x'",
        "base = base + 1",
        "origin = 'menu'",
        "step_session = NULL",
        "step = step + 1",
        "edit = replace(edit, 'before', 'befor3')",
        "crc = crc + 1",
        "seq = 'three'",
        "edit = x'00ff'",
        "base = -1",
    ];
    for column in columns {
        let folder = Scratch::new("spoiled");
        let mut story = story(7, 1, 30);
        story.records[19].record.origin = ecrit_core::Origin::Typing;
        let database = filled(&folder, &story);
        let database = spoil(
            database,
            &format!("UPDATE records SET {column} WHERE id = 20"),
        );
        let draft = story.scripts[0].draft();
        let stretch = database.stretch(draft, 30).unwrap().unwrap();
        let (past, bad) = stretch.read().unwrap();
        assert_eq!(bad.map(|bad| bad.id), Some(20), "{column}");
        // Everything before it is still good.
        assert_eq!(past.document(), &story.scripts[19]);
        assert!(database.all_rows().is_err(), "{column}");
    }
}

#[test]
fn a_changed_pack_copy_file_or_note_is_noticed() {
    let changes = [
        "UPDATE packs SET last_id = last_id - 1",
        "UPDATE packs SET first_ms = 5",
        "UPDATE packs SET session = 'x'",
        "UPDATE packs SET data = x'28b52ffd'",
        "UPDATE packs SET crc = 0",
    ];
    for change in changes {
        let folder = Scratch::new("spoiled-pack");
        let story = story(8, 1, 40);
        let mut database = filled(&folder, &story);
        while database.pack_some(None, 1_000).unwrap() {}
        let database = spoil(database, change);
        assert!(
            matches!(database.all_rows(), Err(Fault::Damaged(_))),
            "{change}"
        );
        let draft = story.scripts[0].draft();
        let (past, bad) = database
            .stretch(draft, 40)
            .unwrap()
            .unwrap()
            .read()
            .unwrap();
        assert_eq!(bad.map(|bad| bad.id), Some(1));
        assert_eq!(past.document(), &story.scripts[0]);
    }
    for change in [
        "UPDATE copies SET at_ms = 9",
        "UPDATE copies SET starts = 0",
        "UPDATE copies SET data = x'00'",
    ] {
        let folder = Scratch::new("spoiled-copy");
        let story = story(9, 1, 3);
        let database = spoil(filled(&folder, &story), change);
        let stretch = database.stretch(story.scripts[0].draft(), 3);
        assert!(matches!(stretch, Err(Fault::Damaged(_))), "{change}");
    }
    for change in [
        "UPDATE files SET size = 1",
        "UPDATE files SET state = 'saved'",
        "UPDATE files SET state = 'finished'",
        "UPDATE files SET sha256 = zeroblob(32)",
        "UPDATE files SET sha256 = x'01'",
        "UPDATE files SET saves = '{\"a\":1}'",
        "UPDATE files SET data = x'01'",
    ] {
        let folder = Scratch::new("spoiled-file");
        let mut database = filled(&folder, &story(10, 1, 3));
        database.add_file(&known(5, FileState::Started, 3)).unwrap();
        let database = spoil(database, change);
        assert!(
            matches!(database.file(1), Err(Fault::Damaged(_))),
            "{change}"
        );
    }
    let folder = Scratch::new("spoiled-meta");
    let database = filled(&folder, &story(11, 1, 3));
    let database = spoil(database, "UPDATE meta SET value = 'old' WHERE key = 'made'");
    assert!(matches!(database.meta("made"), Err(Fault::Damaged(_))));
}

#[test]
fn a_damaged_edit_is_not_packed_away() {
    let folder = Scratch::new("no-pack");
    let story = story(12, 1, 30);
    let database = filled(&folder, &story);
    let mut database = spoil(database, "UPDATE records SET at_ms = 7 WHERE id = 9");
    assert!(matches!(
        database.pack_some(None, 100),
        Err(Fault::Damaged(_))
    ));
    let conn_rows = database
        .stretch(story.scripts[0].draft(), 30)
        .unwrap()
        .unwrap();
    assert_eq!(conn_rows.read().unwrap().0.document(), &story.scripts[8]);
}

#[test]
fn an_open_session_is_never_packed() {
    let folder = Scratch::new("open");
    let story = story(13, 1, 10);
    let mut database = filled(&folder, &story);
    let open = story.records[0].record.session;
    assert!(!database.pack_some(Some(open), 100).unwrap());
    assert!(
        database
            .pack_some(Some(SessionId::from_u128(1)), 100)
            .unwrap()
    );
    assert!(!database.pack_some(None, 100).unwrap());
    assert_eq!(plain(story.scripts[0].paragraphs()), small_script());
}
