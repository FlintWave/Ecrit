// SPDX-License-Identifier: GPL-3.0-or-later
//! Histories that someone has made to do harm, or that damage has turned into something like it. Each of them
//! is opened or refused, with the reason, soon and without much memory. Nothing outside of the folder is
//! touched, and where it is opened the writer goes on as ever.
//!
//! The memory that is measured is that of the whole process. So the test starts itself several times, and each of
//! those tries its share of the files, one after another.
mod common;

use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use common::desk::{Desk, LONG, opens, quick};
use common::{Scratch, known, left_behind, names};
use ecrit_core::{
    Command, Document, Origin, ParaId, ParaKind, Place, RECORD_FORMAT, Record, Selection,
    SessionId, StepId,
};
use ecrit_store::history::Fault;
use ecrit_store::history::folder::Folder;
use ecrit_store::history::format::{self, Stored, checksum};
use ecrit_store::history::keeper::Pace;
use ecrit_store::history::numbers::HIGHEST;
use ecrit_store::history::open::History;
use ecrit_store::history::rows::FileState;
use rusqlite::types::Value;
use rusqlite::{Connection, params};

/// More than the slowest machine needs, and far less than for ever.
const SOON: Duration = Duration::from_secs(60);
/// In megabytes, for the whole process.
const MOST: u64 = 200;

/// What has to come of it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Comes {
    /// It is opened, every edit is there, and nothing is told.
    Whole,
    /// It is opened, every edit is there, and it is told that the file was damaged.
    Repaired,
    /// It is opened. Something is gone, and that is told.
    Told,
    /// It is not opened, because of the disk, and nothing has changed.
    Refused,
}
use Comes::{Refused, Repaired, Told, Whole};

/// 200 edits in packs and rows, full copies and a file, closed as it should be.
fn good() -> Desk {
    let pace = Pace {
        copy_every: 60,
        pack: 50,
        ..quick()
    };
    let mut desk = Desk::new("hostile", 3, pace);
    let draft = desk.writer.session.draft();
    for n in 0..4 {
        desk.writes(50);
        let file = known(draft, n, FileState::Read, 1, "Salt");
        desk.keeper.add_file(file).unwrap();
        desk.flush().unwrap();
        desk.keeper.ask(LONG, |_| {}).unwrap();
    }
    desk.kept = None;
    desk.keeper.close(LONG).unwrap();
    desk
}

/// Opens a history as the app does, goes on writing, closes it, and looks at what is there. If something has
/// to be told, it waits for that: some of it is only seen when all of the file is looked through. Also says how
/// much memory the app would have needed for that.
fn goes_on(
    desk: &Desk,
    folder: &Path,
    has_to_be_told: bool,
) -> Result<(Comes, Option<u64>), Fault> {
    let folder = Folder::new(folder);
    let keeper = opens(&folder, quick(), &desk.bell)?;
    let draft = desk.writer.session.draft();
    let mut later = vec![];
    let mut script = desk.writer.session.document().clone();
    let is_other = match keeper.resume(draft, LONG)? {
        Some(mut resumed) => {
            for _ in 0..10 {
                let text = "later ".to_owned();
                let at = start_of(&script);
                let insert = Command::InsertText {
                    part: draft,
                    at,
                    text,
                };
                script.apply(&insert).unwrap();
                let session = &mut resumed.session;
                let at = start_of(session.document());
                session.end_step();
                let put = session.replace_range(at, at, "later ", Origin::Paste, 0);
                put.unwrap();
                let records = session.records();
                later.push(resumed.kept.hand_over(&records[records.len() - 1])?);
            }
            keeper.flush(LONG)?;
            resumed.is_older || resumed.session.document() != &script
        }
        None => true,
    };
    let is_told = || {
        let found = keeper.found().findings;
        found.damaged.is_some() || !found.lost.is_empty()
    };
    if has_to_be_told || is_other {
        desk.bell.until("it is told", is_told);
    }
    desk.bell.until("all of it is looked through", || {
        keeper.ask(LONG, |history| history.database().takes_over()) == Ok(Ok(None))
    });
    let (found, is_told) = (keeper.found().findings, is_told());
    keeper.acknowledge(&found)?;
    keeper.close(LONG)?;
    drop(keeper);
    let memory = peak();
    let (history, again) = History::open(&folder)?.expect("it is still there");
    assert_eq!(again, Default::default(), "it does not stay repaired");
    let rows = history.database().all_rows()?;
    for number in &later {
        assert!(
            rows.iter().any(|row| row.id == *number),
            "edit {number} is gone"
        );
    }
    let mut are_all_there = !is_other;
    for (number, record) in &desk.handed {
        let row = rows.iter().find(|row| row.id == *number);
        if row.is_none() {
            assert!(
                found.lost.holds(*number),
                "nobody says that {number} is gone"
            );
            are_all_there = false;
        }
        assert!(
            row.is_none_or(|row| Stored::from_row(row).unwrap().record.commands == record.commands)
        );
    }
    let comes = match (are_all_there, is_told) {
        (true, false) => Whole,
        (true, true) => Repaired,
        (false, _) => Told,
    };
    Ok((comes, memory))
}

/// The most memory that the process has had since the last time this was asked.
fn peak() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("VmHWM:"))?;
    let kilobytes: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    std::fs::write("/proc/self/clear_refs", "5").ok()?;
    Some(kilobytes / 1024)
}

/// Gives every row of a table the checksum that belongs to it. Whoever makes such a file can do that too.
fn seal(conn: &Connection, table: &str) {
    let mut query = conn
        .prepare(&format!("SELECT *, rowid FROM {table}"))
        .unwrap();
    let count = query.column_count();
    let mut rows = query.query([]).unwrap();
    while let Some(row) = rows.next().unwrap() {
        let column = |n: usize| match row.get(n).unwrap() {
            Value::Null => vec![],
            Value::Integer(number) => number.to_string().into_bytes(),
            Value::Real(number) => number.to_string().into_bytes(),
            Value::Text(text) => text.into_bytes(),
            Value::Blob(blob) => blob,
        };
        let columns: Vec<Vec<u8>> = (0..count - 2).map(column).collect();
        let columns: Vec<&[u8]> = columns.iter().map(Vec::as_slice).collect();
        let key: i64 = row.get(count - 1).unwrap();
        let change = format!("UPDATE {table} SET crc = ?1 WHERE rowid = ?2");
        conn.execute(&change, (checksum(&columns), key)).unwrap();
    }
}

fn change(folder: &Path, file: &str, sql: &str, sealed: &[&str]) {
    let conn = Connection::open(folder.join(file)).unwrap();
    conn.execute_batch(sql).unwrap();
    sealed.iter().for_each(|table| seal(&conn, table));
}

/// A view that has the columns of a table and never comes to an end.
fn endless(table: &str, columns: &str) -> String {
    format!(
        "ALTER TABLE {table} RENAME TO other;
         CREATE VIEW {table} AS WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n)
         SELECT {columns} FROM n;"
    )
}

/// Packed bytes that unpack to so many megabytes of the same.
fn bomb(megabytes: usize) -> Vec<u8> {
    let mut encoder = zstd::Encoder::new(vec![], 3).unwrap();
    encoder.include_checksum(true).unwrap();
    for _ in 0..megabytes {
        std::io::Write::write_all(&mut encoder, &vec![b' '; 1 << 20]).unwrap();
    }
    encoder.finish().unwrap()
}

/// Edits that follow the others and are all right, ten in a pack. What `pack` puts behind those that hold much
/// more than their bytes make believe can be left out.
fn more_edits(
    document: &Document,
    edits: impl Iterator<Item = Vec<Command>>,
    is_filled: bool,
) -> Spoils {
    let cursor = Selection::cursor(start_of(document));
    let (session, mut base) = (SessionId::random(), document.version());
    let mut rows = (0..).zip(edits).map(|(n, commands)| {
        let record = Record {
            format: RECORD_FORMAT,
            session,
            seq: n,
            rest: 0,
            base,
            origin: Origin::Paste,
            now_ms: 0,
            step: Some(StepId { session, number: n }),
            open: document.part(),
            before: cursor.within(document.part()),
            after: cursor.within(document.part()),
            commands,
        };
        base += record.commands.len() as u64;
        let stored = Stored {
            id: 201 + n,
            at_ms: 0,
            record: record.into(),
        };
        stored.to_row().unwrap()
    });
    let packs = std::iter::from_fn(|| {
        let rows: Vec<_> = rows.by_ref().take(10).collect();
        let (first, last) = (rows.first()?.id as i64, rows.last()?.id as i64);
        let mut data = format::pack(&rows).unwrap();
        let empty = [0x50, 0x2a, 0x4d, 0x18];
        let filler = data.windows(4).rposition(|bytes| bytes == empty);
        if let Some(filler) = filler.filter(|_| !is_filled) {
            data.truncate(filler);
        }
        Some((first, last, data))
    });
    let packs: Vec<(i64, i64, Vec<u8>)> = packs.collect();
    Rc::new(move |folder| {
        let conn = Connection::open(folder.join("history-1.db")).unwrap();
        for (first, last, data) in &packs {
            let insert = "INSERT INTO packs VALUES(?1, ?2, ?3, 0, 0, ?4, 0)";
            let done = conn.execute(insert, params![first, last, session.to_string(), data]);
            assert_eq!(done, Ok(1));
        }
        seal(&conn, "packs");
    })
}

fn start_of(document: &Document) -> Place {
    let para = document.paragraphs()[0].id;
    Place { para, at: 0 }
}

/// A megabyte is put in and taken out again, so many times. Packed that is next to nothing.
fn in_and_out(document: &Document, times: usize) -> impl Iterator<Item = Vec<Command>> + use<> {
    let (draft, at) = (document.part(), start_of(document));
    let text = "a".repeat(1 << 20);
    let take_out = Command::DeleteText {
        part: draft,
        para: at.para,
        start: 0,
        end: text.len(),
    };
    let insert = Command::InsertText {
        part: draft,
        at,
        text,
    };
    (0..times).flat_map(move |_| [vec![insert.clone()], vec![take_out.clone()]])
}

/// A megabyte is put in, and taken apart and put together again a thousand times in one edit.
fn apart_and_together(document: &Document) -> impl Iterator<Item = Vec<Command>> {
    let (draft, first) = (document.part(), start_of(document).para);
    let (new_id, new_kind) = (ParaId::random(), ParaKind::Action);
    let at = Place {
        para: first,
        at: 1 << 19,
    };
    let split = Command::Split {
        part: draft,
        at,
        new_id,
        new_kind,
    };
    let join = Command::Join {
        part: draft,
        first,
        second: new_id,
    };
    let edit = vec![[split, join]; 1_000].concat();
    let mut edits: Vec<Vec<Command>> = in_and_out(document, 1).collect();
    edits.insert(1, edit);
    edits.into_iter()
}

/// The pages of a table lead to the same page again and again, on several levels. By the rules of SQLite that
/// are more rows than anyone can count.
fn goes_in_circles(folder: &Path, table: &str) {
    let path = folder.join("history-1.db");
    let conn = Connection::open(&path).unwrap();
    let root = "SELECT rootpage FROM sqlite_schema WHERE name = ?1";
    let root: i64 = conn.query_row(root, [table], |row| row.get(0)).unwrap();
    drop(conn);
    let mut file = std::fs::read(&path).unwrap();
    let size = 4096;
    let page = |number: usize| (number - 1) * size;
    let root = root as usize;
    // The root moves behind the others, and three levels stand above it.
    let mut child = file.len() / size + 1;
    let old = file[page(root)..page(root + 1)].to_vec();
    file.extend(old);
    for level in 0..4 {
        let mut above = vec![0; size];
        let cells = 400;
        let start = size - cells * 6;
        above[0] = 5;
        above[3..5].copy_from_slice(&(cells as u16).to_be_bytes());
        above[5..7].copy_from_slice(&(start as u16).to_be_bytes());
        above[8..12].copy_from_slice(&(child as u32).to_be_bytes());
        for cell in 0..cells {
            let at = start + cell * 6;
            above[12 + cell * 2..14 + cell * 2].copy_from_slice(&(at as u16).to_be_bytes());
            above[at..at + 4].copy_from_slice(&(child as u32).to_be_bytes());
            let key = cell + 200;
            above[at + 4] = 0x80 | (key >> 7) as u8;
            above[at + 5] = (key & 0x7f) as u8;
        }
        if level == 3 {
            file[page(root)..page(root + 1)].copy_from_slice(&above);
        } else {
            child = file.len() / size + 1;
            file.extend(above);
        }
    }
    let pages = (file.len() / size) as u32;
    file[28..32].copy_from_slice(&pages.to_be_bytes());
    std::fs::write(&path, file).unwrap();
}

fn mark(number: u64, edit: u64) -> String {
    let said = format!("history {number} edit {edit} file 1");
    let sum = crc32(said.as_bytes());
    format!("{:<99}\n", format!("{said} crc32 {sum:08x}"))
}

/// The checksum of the format is made over columns that end with a line feed each. This is the bare one.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = crc >> 1 ^ (0xedb8_8320 * (crc & 1));
        }
    }
    !crc
}

type Case = (&'static str, &'static [Comes], Spoils);
type Spoils = Rc<dyn Fn(&Path)>;

/// What takes long to make is made when its turn comes. Most processes never need it.
fn later(script: &Document, make: impl Fn(&Document) -> Spoils + 'static) -> Spoils {
    let script = script.clone();
    Rc::new(move |folder| make(&script)(folder))
}

/// What is wrong, what has to come of it, and how it is done.
fn cases(desk: &Desk) -> Vec<Case> {
    let sql = |change_it: String, sealed: &'static [&'static str]| -> Spoils {
        Rc::new(move |folder| change(folder, "history-1.db", &change_it, sealed))
    };
    let text = |change_it: &str, sealed| sql(change_it.to_owned(), sealed);
    let big = format!("{HIGHEST}");
    let script = desk.writer.session.document();
    let data = |table: &'static str, blob: Vec<u8>| -> Spoils {
        Rc::new(move |folder| {
            let conn = Connection::open(folder.join("history-1.db")).unwrap();
            let change = format!("UPDATE {table} SET data = ?1");
            assert!(conn.execute(&change, [&blob]).unwrap() > 0);
            seal(&conn, table);
        })
    };
    let bytes = |file: &'static str, bytes: Vec<u8>| -> Spoils {
        Rc::new(move |folder| std::fs::write(folder.join(file), &bytes).unwrap())
    };
    let circles =
        |table: &'static str| -> Spoils { Rc::new(move |folder| goes_in_circles(folder, table)) };
    let mut cases: Vec<Case> = vec![
        // The control: nothing is wrong.
        ("nothing", &[Whole], Rc::new(|_| {})),
        // Programs inside of the file.
        (
            "a trigger that deletes",
            &[Repaired],
            text(
                "CREATE TRIGGER t AFTER INSERT ON records BEGIN DELETE FROM packs; END",
                &[],
            ),
        ),
        (
            "a trigger that fills the memory",
            &[Repaired],
            text(
                "CREATE TRIGGER t AFTER INSERT ON sessions
                 BEGIN SELECT hex(zeroblob(400000000)); END",
                &[],
            ),
        ),
        (
            "a table of someone else",
            &[Repaired],
            text("CREATE TABLE mine(x); INSERT INTO mine VALUES(1)", &[]),
        ),
        ("numbers for searching", &[Repaired], text("ANALYZE", &[])),
        (
            "an index of someone else",
            &[Repaired],
            text("CREATE INDEX i ON records(upper(edit))", &[]),
        ),
        (
            "endless edits",
            &[Repaired],
            sql(
                endless(
                    "records",
                    "i AS id, 1 AS format, '' AS session, i AS seq, 0 AS at_ms, NULL AS draft,
                     0 AS base, '' AS origin, NULL AS step_session, NULL AS step, '' AS edit, 0 AS crc",
                ),
                &[],
            ),
        ),
        (
            "endless notes about the file, each of a gigabyte",
            &[Repaired],
            sql(
                endless("meta", "zeroblob(900000000) AS key, '' AS value, i AS crc"),
                &[],
            ),
        ),
        (
            "endless full copies",
            &[Repaired],
            sql(
                endless(
                    "copies",
                    "i AS after_id, '' AS draft, 0 AS at_ms, 0 AS starts,
                     zeroblob(900000000) AS data, 0 AS crc",
                ),
                &[],
            ),
        ),
        (
            "a column that is worked out",
            &[Repaired],
            text(
                "ALTER TABLE files RENAME TO other;
                 CREATE TABLE files(id INTEGER PRIMARY KEY, draft TEXT, sha256 BLOB, size INTEGER,
                   at_ms INTEGER, state TEXT, after_id INTEGER, saves TEXT, data BLOB,
                   frame BLOB AS (zeroblob(900000000)), crc INTEGER);
                 INSERT INTO files(id, crc) VALUES(1, 1)",
                &[],
            ),
        ),
        // Pages that lead in a circle.
        ("edits in circles", &[Repaired], circles("records")),
        ("packs in circles", &[Repaired], circles("packs")),
        ("copies in circles", &[Repaired], circles("copies")),
        ("sessions in circles", &[Repaired], circles("sessions")),
        ("notes in circles", &[Repaired], circles("meta")),
        ("files in circles", &[Repaired], circles("files")),
        // Numbers that nobody can have reached, all with the right checksum.
        ("the highest mark", &[Told], bytes("flushed", mark(1, HIGHEST - 100).into())),
        ("a mark beyond", &[Whole], bytes("flushed", mark(1, HIGHEST + 1).into())),
        ("a mark of no file", &[Whole], bytes("flushed", mark(u64::from(u32::MAX), 3).into())),
        (
            "a last edit that is far away",
            &[Repaired],
            sql(
                format!("UPDATE packs SET last_id = {big} WHERE first_id = 1"),
                &["packs"],
            ),
        ),
        (
            "a full copy that is far away",
            &[Told],
            sql(
                format!(
                    "INSERT INTO copies SELECT {big} - 100, draft, at_ms, starts, data, crc
                     FROM copies LIMIT 1"
                ),
                &["copies"],
            ),
        ),
        (
            "everything is said to be lost",
            &[Repaired],
            sql(
                format!("INSERT INTO meta VALUES('lost', '1-{} {0}-{big}', 0)", HIGHEST - 200),
                &["meta"],
            ),
        ),
        (
            "all is still to be taken over",
            &[Told],
            sql(
                format!("INSERT INTO meta VALUES('takes_over', '{}', 0)", HIGHEST - 100),
                &["meta"],
            ),
        ),
        (
            "this file itself is to be cleared away",
            &[Repaired],
            text("INSERT INTO meta VALUES('clears', '7', 0)", &["meta"]),
        ),
        (
            "numbers beyond all numbers",
            &[Repaired],
            text(
                "INSERT INTO meta VALUES('takes_over', '18446744073709551615', 0);
                 INSERT INTO meta VALUES('clears', '18446744073709551615', 0);
                 INSERT INTO meta VALUES('lost', '5-18446744073709551615', 0)",
                &["meta"],
            ),
        ),
        (
            // One damaged row is one edit that was there once.
            "an edit with the last number of all",
            &[Told],
            text(
                "INSERT INTO records VALUES(9223372036854775807, 1, '', 0, 0, NULL, 0, 'typing',
                 NULL, NULL, '{}', 0)",
                &["records"],
            ),
        ),
        (
            "a file with the last number of all",
            &[Repaired],
            text(
                "INSERT INTO files SELECT 9223372036854775807, draft, sha256, size, at_ms, state,
                 9223372036854775807, saves, data, frame, 0 FROM files LIMIT 1",
                &["files"],
            ),
        ),
        // A little that unpacks to a great deal.
        ("full copies of a gigabyte", &[Repaired], later(script, move |_| data("copies", bomb(1_000)))),
        ("packs of a gigabyte", &[Repaired], later(script, move |_| data("packs", bomb(1_000)))),
        (
            "a frame of a gigabyte",
            &[Whole, Repaired],
            later(script, move |_| {
                let hex: String = bomb(1_000).iter().map(|b| format!("{b:02x}")).collect();
                let change_it = format!("UPDATE files SET frame = x'{hex}' WHERE frame IS NOT NULL");
                sql(change_it, &["files"])
            }),
        ),
        ("packs in which many frames follow", &[Repaired], later(script, move |_| data("packs", bomb(15).repeat(70)))),
        // Écrit makes a pack larger when so much is in it.
        ("edits with too much text", &[Told], later(script, |script| more_edits(script, in_and_out(script, 80), false))),
        ("edits with much text", &[Whole], later(script, |script| more_edits(script, in_and_out(script, 40), true))),
        ("an edit that is much work", &[Whole], later(script, |script| more_edits(script, apart_and_together(script), true))),
        // Files that are no files.
        (
            "names with numbers beyond all numbers",
            &[Whole],
            Rc::new(|folder| {
                for name in ["history-4294967295.db", "set-aside-x-history-4294967295.db"] {
                    std::fs::write(folder.join(name), "x").unwrap();
                }
            }),
        ),
        (
            "a folder in place of the history",
            &[Refused],
            Rc::new(|folder| std::fs::create_dir(folder.join("history-2.db")).unwrap()),
        ),
    ];
    if cfg!(unix) {
        cases.extend(links());
    }
    cases
}

/// Is written by nobody. The links lead to it.
const VICTIM: &str = "Not yours.";

#[cfg(not(unix))]
fn links() -> Vec<Case> {
    vec![]
}

/// Every place where Écrit reads or writes leads somewhere else, or to a pipe that nobody writes into.
#[cfg(unix)]
fn links() -> Vec<Case> {
    fn link(name: &'static str) -> Spoils {
        Rc::new(move |folder| {
            let _ = std::fs::remove_file(folder.join(name));
            std::os::unix::fs::symlink(folder.with_extension("victim"), folder.join(name)).unwrap();
        })
    }
    fn pipe(name: &'static str) -> Spoils {
        Rc::new(move |folder| {
            let _ = std::fs::remove_file(folder.join(name));
            let made = std::process::Command::new("mkfifo")
                .arg(folder.join(name))
                .status();
            assert!(made.unwrap().success());
        })
    }
    vec![
        // Windows would really make room for all of it.
        (
            "a mark without an end",
            &[Whole],
            Rc::new(|folder| {
                let file = std::fs::File::create(folder.join("flushed")).unwrap();
                file.set_len(1 << 36).unwrap();
            }),
        ),
        ("the mark is a link", &[Whole], link("flushed")),
        ("the mark is a pipe", &[Whole], pipe("flushed")),
        ("the history is a link", &[Refused], link("history-2.db")),
        ("the history is a pipe", &[Refused], pipe("history-2.db")),
        ("the wal is a link", &[Refused], link("history-1.db-wal")),
        ("the wal is a pipe", &[Refused], pipe("history-1.db-wal")),
        (
            "the journal is a pipe",
            &[Refused],
            pipe("history-1.db-journal"),
        ),
        (
            "the second copy is a link",
            &[Whole],
            link("second-copy.db"),
        ),
        (
            "the second copy is a pipe",
            &[Whole],
            pipe("second-copy.db"),
        ),
        (
            "something unfinished is a link",
            &[Whole],
            link("second-copy.db.new"),
        ),
        (
            "so is what belongs to it",
            &[Whole],
            link("second-copy.db.new-wal"),
        ),
        (
            "an old file is a pipe",
            &[Whole],
            pipe("set-aside-20260101T000000Z-history-0.db"),
        ),
    ]
}

/// All of them, each with a name.
fn all(desk: &Desk) -> Vec<(String, bool, Case)> {
    let only = std::env::var("ECRIT_ONLY").unwrap_or_default();
    // What is spoiled can come from the second copy. Without that, something may be gone.
    let cases = cases(desk).into_iter().flat_map(|case| {
        [
            (case.0.to_owned(), true, case.clone()),
            (format!("{}, without a copy", case.0), false, case),
        ]
    });
    cases.filter(|(what, ..)| what.contains(&only)).collect()
}

/// Which share a process that the test has started is to try, and of how many, as in `3/8`.
const SHARE: &str = "ECRIT_SHARE";

#[test]
fn whatever_the_files_are_nothing_runs_away() {
    let desk = good();
    let all = all(&desk);
    if let Ok(share) = std::env::var(SHARE) {
        let (share, shares) = share.split_once('/').unwrap();
        let (share, shares) = (share.parse().unwrap(), shares.parse().unwrap());
        let mine = all.into_iter().skip(share).step_by(shares);
        return nothing_runs_away(&desk, mine);
    }
    let this = std::thread::current().name().unwrap().to_owned();
    // Each file has to be done in some time, so there are never more of them at once than the computer can do.
    let shares = std::thread::available_parallelism().map_or(1, |cores| cores.get().min(8));
    let start = |share: usize| {
        std::process::Command::new(std::env::current_exe().unwrap())
            .args([&this, "--exact", "--nocapture"])
            .env(SHARE, format!("{share}/{shares}"))
            .output()
            .unwrap()
    };
    let came: Vec<_> = std::thread::scope(|scope| {
        let shares: Vec<_> = (0..shares).map(|n| scope.spawn(move || start(n))).collect();
        let came = shares.into_iter().map(|share| share.join().unwrap());
        came.collect()
    });
    let mut said = String::new();
    for came in &came {
        said += &String::from_utf8_lossy(&came.stdout);
        said += &String::from_utf8_lossy(&came.stderr);
    }
    println!("{said}");
    assert!(came.iter().all(|came| came.status.success()));
    for (what, ..) in all {
        let was_tried = said
            .lines()
            .any(|line| line.starts_with(&format!("{what}: ")));
        assert!(was_tried, "{what}: nobody has tried it");
    }
}

fn nothing_runs_away(desk: &Desk, cases: impl Iterator<Item = (String, bool, Case)>) {
    let mut problems = vec![];
    // The name of the test may already stand in the line.
    println!();
    for (what, has_copy, (_, comes, spoil)) in cases {
        let around = Scratch::new("around");
        let folder = around.path().join("salt");
        let left = left_behind(desk.folder.path());
        std::fs::rename(left.path(), &folder).unwrap();
        if !has_copy {
            std::fs::remove_file(folder.join("second-copy.db")).unwrap();
        }
        let victim = folder.with_extension("victim");
        std::fs::write(&victim, VICTIM).unwrap();
        spoil(&folder);
        let before = names(&folder);
        peak();
        let begun = Instant::now();
        let (done, is_done) = mpsc::channel();
        let came = std::thread::scope(|scope| {
            scope.spawn(|| {
                let went = std::panic::AssertUnwindSafe(|| {
                    goes_on(desk, &folder, !comes.contains(&Whole))
                });
                done.send(std::panic::catch_unwind(went)).unwrap();
            });
            let came = is_done.recv_timeout(SOON);
            if came.is_err() {
                // The threads cannot be stopped, and they may take everything there is.
                eprintln!("{what}: it does not come to an end");
                std::process::abort();
            }
            came.unwrap()
        });
        let took = begun.elapsed();
        let memory = match &came {
            Ok(Ok((_, memory))) => *memory,
            _ => peak(),
        };
        println!("{what}: {came:?}, {took:.0?}, {memory:?} MB");
        let is_right = match &came {
            Ok(Ok((Told, _))) if !has_copy && !comes.contains(&Whole) => true,
            Ok(Ok((came, _))) => comes.contains(came),
            Ok(Err(Fault::Disk(_))) => comes.contains(&Refused) && names(&folder) == before,
            _ => false,
        };
        if !is_right {
            problems.push(format!("{what}: {came:?}"));
        }
        if memory.is_some_and(|memory| memory > MOST) {
            problems.push(format!("{what}: {memory:?} MB"));
        }
        if std::fs::read_to_string(&victim).unwrap() != VICTIM {
            problems.push(format!("{what}: a file outside was changed"));
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}
