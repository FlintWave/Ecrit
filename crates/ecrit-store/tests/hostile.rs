// SPDX-License-Identifier: GPL-3.0-or-later
//! Histories that someone has made to do harm, or that damage has turned into something like it. Each of them
//! is opened or refused, with the reason, soon and without much memory. Nothing outside of the folder is
//! touched, and where it is opened the writer goes on as ever.
//!
//! The memory that is measured is that of a whole process. So the test makes the files, and starts itself once more for
//! each of them. That process does with it what the app does, and nothing else.
mod common;

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::path::Path;
use std::process::{Command as Process, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use common::desk::{Bell, Desk, LONG, older, opens, quick};
use common::{Scratch, check, known, left_behind, names, seal};
use ecrit_core::{
    Command, Document, DocumentKind, Fields, Origin, ParaId, ParaKind, Paragraph, PartId, Place,
    Project, RECORD_FORMAT, Record, Refusal, Selection, Session, SessionId, StepId,
};
use ecrit_store::history::Fault;
use ecrit_store::history::folder::Folder;
use ecrit_store::history::format::{self, Listed, Overview, Stored};
use ecrit_store::history::keeper::{Pace, Session as Kept};
use ecrit_store::history::numbers::{HIGHEST, Numbers};
use ecrit_store::history::open::History;
use ecrit_store::history::rows::FileState;
use rusqlite::{Connection, params};

/// More than the slowest machine needs, and far less than for ever.
const SOON: Duration = Duration::from_secs(60);
/// In megabytes, for the whole process that opens it.
const MOST: u64 = 200;
/// How many edits are made after it was opened.
const LATER: usize = 10;
/// How many steps are taken back then, and brought back again.
const UNDONE: usize = 25;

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

/// 200 edits in packs and rows, points with full copies, and a file, closed as it should be. Either there is one draft
/// and nothing else, or a project of several parts, some of whose edits change more than one.
fn good(is_film: bool) -> Desk {
    let pace = Pace {
        copy_every: 60,
        pack: 50,
        ..quick()
    };
    let mut desk = match is_film {
        false => Desk::new("hostile", 3, pace),
        true => Desk::of_film("hostile-film", 3, pace),
    };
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

/// What the process that opens a history is told, in its environment.
mod told {
    pub const FOLDER: &str = "ECRIT_FOLDER";
    /// The draft that is opened.
    pub const DRAFT: &str = "ECRIT_DRAFT";
    /// What the project has to be after the edits, as [`super::said_in`] puts it.
    pub const SAID: &str = "ECRIT_SAID";
    /// The highest number of the edits that were there before anything was wrong.
    pub const LAST: &str = "ECRIT_LAST";
    /// It has to be told that something was wrong.
    pub const HAS_TO_BE_TOLD: &str = "ECRIT_HAS_TO_BE_TOLD";
    /// Everything before the new edits is to be erased.
    pub const ERASES: &str = "ECRIT_ERASES";
    /// There is never a quiet moment in which the app would look through the whole file.
    pub const HURRIES: &str = "ECRIT_HURRIES";
}

/// In front of what that process answers.
const CAME: &str = "came ";

/// What came of opening a history.
#[derive(serde::Serialize, serde::Deserialize)]
struct Came {
    /// Why the disk has refused it. There is nothing else to say then.
    refused: Option<String>,
    is_told: bool,
    /// The project is not what it was, or older.
    is_other: bool,
    /// The edits that are told to be lost.
    lost: String,
    /// Of every edit from before that is there now, its number and [`said_by`] it.
    there: Vec<(u64, u64)>,
    /// For the first opening, with everything that was done then.
    memory: Option<u64>,
}

/// Everything that is in a project, as a few letters, so that nobody has to keep a second one.
fn said_in(project: &Project) -> String {
    let mut said = DefaultHasher::new();
    for own in project.documents() {
        (own.part(), own.kind()).hash(&mut said);
        for para in own.paragraphs() {
            (para.id, para.kind, &para.text).hash(&mut said);
        }
        format!("{:?}", own.fields()).hash(&mut said);
    }
    format!("{:?}", project.fields()).hash(&mut said);
    format!("{:x}", said.finish())
}

fn said_by(record: &Record) -> u64 {
    let mut said = DefaultHasher::new();
    format!("{:?}", record.commands).hash(&mut said);
    said.finish()
}

/// One of the edits that are made after a history was opened.
fn insert_later(draft: &Document) -> Command {
    Command::InsertText {
        part: draft.part(),
        at: start_of(draft),
        text: "later ".to_owned(),
    }
}

/// Opens a history as the app does, goes on writing, takes that and some more back and brings it back again, and closes it.
/// If something has to be told, it waits for that: some of it is only seen when all of the file is looked through. Then it
/// looks at what is there. This is done by a process of its own.
fn goes_on(folder: &Path) -> Result<Came, Fault> {
    let told = |name| std::env::var(name).unwrap();
    let draft: PartId = told(told::DRAFT).parse().unwrap();
    let last: u64 = told(told::LAST).parse().unwrap();
    let erases = std::env::var(told::ERASES).is_ok();
    let bell = Arc::new(Bell::default());
    peak();
    let folder = Folder::new(folder);
    let mut pace = quick();
    if std::env::var(told::HURRIES).is_ok() {
        pace.quiet = 10 * LONG;
    }
    let keeper = opens(&folder, pace, &bell)?;
    let mut later = vec![];
    let mut is_other = true;
    let mut said = None;
    // If the draft is gone, the app goes on with another one.
    let resumed = match keeper.resume(Some(draft), LONG)? {
        None => keeper.resume(None, LONG)?,
        resumed => resumed,
    };
    if let Some(resumed) = resumed {
        let (mut session, kept) = (resumed.session, resumed.kept);
        let before = said_in(session.project());
        for _ in 0..LATER {
            session.end_step();
            let at = start_of(session.document());
            let put = session.replace_range(at, at, "later ", Origin::Paste, 0);
            put.unwrap();
            hands_over(&session, &kept, &mut later)?;
        }
        keeper.flush(LONG)?;
        is_other = resumed.is_older || said_in(session.project()) != told(told::SAID);
        if erases {
            let until = later[0] - 1;
            let erase = || keeper.erase(until, &[], LONG);
            // If something in the file has to be repaired first, the writer tries again, but not for ever.
            let erased = erase().or_else(|_| erase()).or_else(|_| erase())?;
            session.forget_before_point(&erased.versions);
        }
        takes_back(&mut session, &kept, &bell, &before, &mut later)?;
        keeper.flush(LONG)?;
        said = Some(said_in(session.project()));
    }
    let is_told = || {
        let found = keeper.found().findings;
        found.damaged.is_some() || !found.lost.is_empty()
    };
    // What was wrong may have gone with everything else that was erased.
    if (std::env::var(told::HAS_TO_BE_TOLD).is_ok() && !erases) || is_other {
        bell.until("it is told", is_told);
    }
    bell.until("all of it is looked through", || {
        keeper.ask(LONG, |history| history.database().takes_over()) == Ok(Ok(None))
    });
    let (found, is_told) = (keeper.found().findings, is_told());
    keeper.acknowledge(&found)?;
    keeper.close(LONG)?;
    drop(keeper);
    let memory = peak();

    let opens = || History::open(&folder).map(|opened| opened.expect("it is still there"));
    let (mut history, again) = opens()?;
    assert_eq!(again, Default::default(), "it does not stay repaired");
    // The app looks through all of it at every opening, and would begin one new file after another.
    assert_eq!(check(&mut history), Ok(()), "it does not stay repaired");
    let rows = history.database().all_rows()?;
    for number in &later {
        let is_there = rows.iter().any(|row| row.id == *number);
        assert!(is_there, "edit {number} is gone");
    }
    let is_first = later.first() == rows.first().map(|row| &row.id);
    assert!(!erases || is_first, "something is not erased");
    let recalled = history.recall(None, 1)?;
    let recalled = recalled.map(|recalled| said_in(recalled.past.project()));
    assert_eq!(
        recalled, said,
        "it is not what was there when it was closed"
    );
    let there = rows.iter().filter(|row| row.id <= last);
    let there = there.map(|row| (row.id, said_by(&Stored::from_row(row).unwrap().record)));
    Ok(Came {
        refused: None,
        is_told,
        is_other,
        lost: found.lost.to_string(),
        there: there.collect(),
        memory,
    })
}

/// Hands over the newest record.
fn hands_over(session: &Session, kept: &Kept, numbers: &mut Vec<u64>) -> Result<(), Fault> {
    let record = session.records().last().unwrap();
    numbers.push(kept.hand_over(record)?);
    Ok(())
}

/// Takes the edits back that were made since the history was opened, and as many from before as there are up to some number.
/// Then it does all of them again.
fn takes_back(
    session: &mut Session,
    kept: &Kept,
    bell: &Bell,
    before: &str,
    numbers: &mut Vec<u64>,
) -> Result<(), Fault> {
    let all = said_in(session.project());
    let mut undone = 0;
    while undone < UNDONE {
        older(session, kept);
        let mut did = session.undo(0).map(drop);
        if did == Err(Refusal::NotYet) {
            bell.until("the older steps arrive", || {
                older(session, kept);
                did = session.undo(0).map(drop);
                did != Err(Refusal::NotYet)
            });
        }
        match did {
            Ok(()) => undone += 1,
            Err(Refusal::Nothing | Refusal::OtherDraft(_)) => break,
            Err(refusal) => panic!("{refusal:?}"),
        }
        hands_over(session, kept, numbers)?;
        if undone == LATER {
            assert_eq!(said_in(session.project()), before, "it is not taken back");
        }
    }
    assert!(undone >= LATER, "only {undone} steps can be taken back");
    for _ in 0..undone {
        session.redo(0).unwrap();
        hands_over(session, kept, numbers)?;
    }
    assert_eq!(said_in(session.project()), all, "it does not come back");
    Ok(())
}

/// The most memory that the process has had since the last time this was asked.
fn peak() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("VmHWM:"))?;
    let kilobytes: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    std::fs::write("/proc/self/clear_refs", "5").ok()?;
    Some(kilobytes / 1024)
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

/// Edits that follow the last one and are all right, ten in a pack. What `pack` puts behind those that hold much
/// more than their bytes make believe can be left out.
fn more_edits(
    last: u64,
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
            id: last + 1 + n,
            at_ms: 0,
            parts: vec![],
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

/// One more edit, or rather the first record of it. It lists so many parts, and says how many records are still to
/// come.
fn half_an_edit(desk: &Desk, parts: u128, rest: u32) -> Spoils {
    let last = &desk.handed.last().unwrap();
    let draft = desk.writer.session.document();
    let listed = (1..parts).map(PartId::from_u128);
    let stored = Stored {
        id: last.0 + 1,
        at_ms: 0,
        parts: std::iter::once(draft.part()).chain(listed).collect(),
        record: Arc::new(Record {
            seq: last.1.seq + 1,
            rest: parts as u32 - 1,
            base: draft.version(),
            origin: Origin::Paste,
            step: None,
            open: draft.part(),
            commands: vec![Command::InsertText {
                part: draft.part(),
                at: start_of(draft),
                text: "half ".to_owned(),
            }],
            ..Record::clone(&last.1)
        }),
    };
    let row = stored.to_row().unwrap();
    Rc::new(move |folder| {
        let conn = Connection::open(folder.join("history-1.db")).unwrap();
        let insert = "INSERT INTO records
                      VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL, NULL, NULL, ?10, 0)";
        let (id, seq, base) = (row.id as i64, row.seq as i64, row.base as i64);
        let (session, part, origin) = (&row.session, &row.part, &row.origin);
        let row = params![
            id, row.format, session, seq, rest, row.at_ms, part, base, origin, row.edit
        ];
        assert_eq!(conn.execute(insert, row), Ok(1));
        seal(&conn, "records");
    })
}

/// Points one after the other, each of which lists very many documents that are nowhere. Packed one of them takes two or
/// three bytes, and it is looked for each time.
fn many_points(last: u64) -> Spoils {
    let listed = (1..=1_000).map(|n| Listed {
        part: PartId::from_u128(n),
        kind: DocumentKind::Plan,
        version: 1,
    });
    let overview = Overview {
        part: PartId::from_u128(0),
        version: 0,
        fields: Fields::default(),
        documents: listed.collect(),
    };
    let data = format::pack_point(&overview).unwrap();
    Rc::new(move |folder| {
        let conn = Connection::open(folder.join("history-1.db")).unwrap();
        let insert = "WITH RECURSIVE n(i) AS (SELECT ?2 UNION ALL SELECT i - 1 FROM n LIMIT 100)
                      INSERT OR REPLACE INTO points
                      SELECT i, 0, (SELECT open FROM points LIMIT 1), 0, ?1, 0 FROM n";
        assert_eq!(conn.execute(insert, params![data, last as i64]), Ok(100));
        seal(&conn, "points");
    })
}

/// Points one after the other with no edits between them. Each lists all documents of the project and a very long one,
/// of which there is one copy at the first of them. Each says something else of the fields.
fn many_points_of_a_long_script(last: u64, project: &Project) -> Spoils {
    let empty = |id| Paragraph {
        id: ParaId::from_u128(id),
        kind: ParaKind::Action,
        text: String::new(),
    };
    let long = Document::new_plan(PartId::from_u128(1), (1..=200_000).map(empty).collect());
    let copy = format::pack_copy(&long).unwrap();
    let documents = project.documents().chain([&long]);
    let listed = documents.map(|own| Listed {
        part: own.part(),
        kind: own.kind(),
        version: own.version(),
    });
    let listed: Vec<Listed> = listed.collect();
    let overviews = [0, 1].map(|n| Overview {
        part: project.part(),
        version: project.version() + n,
        fields: project.fields().clone(),
        documents: listed.clone(),
    });
    let data = overviews.map(|overview| format::pack_point(&overview).unwrap());
    let part = long.part().to_string();
    Rc::new(move |folder| {
        let conn = Connection::open(folder.join("history-1.db")).unwrap();
        let insert = "INSERT INTO copies VALUES(?1, ?2, 0, 0, ?3, 0)";
        let done = conn.execute(insert, params![part, last as i64 + 1, copy]);
        assert_eq!(done, Ok(1));
        let insert = "WITH RECURSIVE n(i) AS (SELECT ?1 UNION ALL SELECT i + 1 FROM n LIMIT 3000)
                      INSERT INTO points SELECT i, 0, (SELECT open FROM points LIMIT 1), 0,
                      CASE i % 2 WHEN 0 THEN ?2 ELSE ?3 END, 0 FROM n";
        let done = conn.execute(insert, params![last as i64 + 1, data[0], data[1]]);
        assert_eq!(done, Ok(3_000));
        seal(&conn, "copies");
        seal(&conn, "points");
    })
}

/// Very many documents, and after them one full copy after the other without a point beside it. Each says something else of
/// the same document, so the project is another one each time.
fn copies_without_points(last: u64, project: &Project) -> Spoils {
    let plan = |id: u128, text: &str| {
        let para = Paragraph {
            id: ParaId::from_u128(1),
            kind: ParaKind::Action,
            text: text.to_owned(),
        };
        Document::new_plan(PartId::from_u128(id), vec![para])
    };
    let many: Vec<Document> = (1..=10_000).map(|id| plan(id, "")).collect();
    let listed = project.documents().chain(&many).map(|own| Listed {
        part: own.part(),
        kind: own.kind(),
        version: own.version(),
    });
    let overview = Overview {
        part: project.part(),
        version: project.version(),
        fields: project.fields().clone(),
        documents: listed.collect(),
    };
    let point = format::pack_point(&overview).unwrap();
    let packed = |own: &Document| (own.part().to_string(), format::pack_copy(own).unwrap());
    let copies: Vec<_> = many.iter().map(packed).collect();
    let loose = ["one", "two"].map(|text| packed(&plan(1, text)).1);
    Rc::new(move |folder| {
        let mut conn = Connection::open(folder.join("history-1.db")).unwrap();
        let change = conn.transaction().unwrap();
        let first = last as i64 + 1;
        let insert =
            "INSERT INTO points VALUES(?1, 0, (SELECT open FROM points LIMIT 1), 0, ?2, 0)";
        assert_eq!(change.execute(insert, params![first, point]), Ok(1));
        for (part, data) in &copies {
            let insert = "INSERT INTO copies VALUES(?1, ?2, 0, 0, ?3, 0)";
            assert_eq!(change.execute(insert, params![part, first, data]), Ok(1));
        }
        let insert = "WITH RECURSIVE n(i) AS (SELECT ?1 UNION ALL SELECT i + 1 FROM n LIMIT 30000)
                      INSERT INTO copies SELECT ?2, i, 0, 0, CASE i % 2 WHEN 0 THEN ?3 ELSE ?4 END, 0
                      FROM n";
        let loose = params![first + 1, copies[0].0, loose[0], loose[1]];
        assert_eq!(change.execute(insert, loose), Ok(30_000));
        seal(&change, "points");
        seal(&change, "copies");
        change.commit().unwrap();
        // Up to there all of it is read.
        std::fs::write(folder.join("flushed"), mark(1, last + 30_002)).unwrap();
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

/// A megabyte is put in, and taken apart and put together again ten thousand times in one edit. All of the text goes by
/// twenty thousand times that way, if nobody sees to it that it does not.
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
    let edit = vec![[split, join]; 10_000].concat();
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
    let last = desk.handed.last().unwrap().0;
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
    let cases: Vec<Case> = vec![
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
                    "i AS id, 1 AS format, '' AS session, i AS seq, 0 AS rest, 0 AS at_ms, '' AS part,
                     0 AS base, '' AS origin, NULL AS step_session, NULL AS step, NULL AS open,
                     '' AS edit, 0 AS crc",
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
                    "'' AS part, i AS after_id, 0 AS version, 0 AS at_ms,
                     zeroblob(900000000) AS data, 0 AS crc",
                ),
                &[],
            ),
        ),
        (
            "endless points",
            &[Repaired],
            sql(
                endless(
                    "points",
                    "i AS after_id, 0 AS at_ms, '' AS open, 0 AS starts,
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
                 CREATE TABLE files(id INTEGER PRIMARY KEY, part TEXT, sha256 BLOB, size INTEGER,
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
        ("points in circles", &[Repaired], circles("points")),
        ("sessions in circles", &[Repaired], circles("sessions")),
        ("notes in circles", &[Repaired], circles("meta")),
        ("files in circles", &[Repaired], circles("files")),
        // Numbers that nobody can have reached, all with the right checksum.
        // No history can have grown by so much since. If one had, there would be no number left for the next edit.
        ("a very high mark", &[Whole], bytes("flushed", mark(1, HIGHEST - 100).into())),
        ("the highest mark", &[Whole], bytes("flushed", mark(1, HIGHEST).into())),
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
            // Without its point it says nothing about the others, so nothing is missing before it.
            &[Repaired],
            sql(
                format!(
                    "INSERT INTO copies SELECT part, {big} - 100, version, at_ms, data, crc
                     FROM copies LIMIT 1"
                ),
                &["copies"],
            ),
        ),
        (
            "a point that is far away",
            &[Told],
            sql(
                format!(
                    "INSERT INTO points SELECT {big} - 100, at_ms, open, starts, data, crc
                     FROM points LIMIT 1"
                ),
                &["points"],
            ),
        ),
        ("half an edit", &[Told], half_an_edit(desk, 2, 1)),
        (
            "half an edit of very many parts",
            &[Told],
            half_an_edit(desk, 100_000, 99_999),
        ),
        (
            "an edit of which nearly everything is still to come",
            &[Told],
            half_an_edit(desk, 3, u32::MAX),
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
                "INSERT INTO records VALUES(9223372036854775807, 1, '', 0, 0, 0, '', 0, 'typing',
                 NULL, NULL, NULL, '{}', 0)",
                &["records"],
            ),
        ),
        (
            "a file with the last number of all",
            &[Repaired],
            text(
                "INSERT INTO files SELECT 9223372036854775807, part, sha256, size, at_ms, state,
                 9223372036854775807, saves, data, frame, 0 FROM files LIMIT 1",
                &["files"],
            ),
        ),
        // A little that unpacks to a great deal.
        ("full copies of a gigabyte", &[Repaired], later(script, move |_| data("copies", bomb(1_000)))),
        ("points of a gigabyte", &[Repaired], later(script, move |_| data("points", bomb(1_000)))),
        ("many points of many documents", &[Told], later(script, move |_| many_points(last))),
        ("many points of a long script", &[Told], {
            let project = desk.writer.session.project().clone();
            later(script, move |_| many_points_of_a_long_script(last, &project))
        }),
        ("many copies without points", &[Told], {
            let project = desk.writer.session.project().clone();
            later(script, move |_| copies_without_points(last, &project))
        }),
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
        ("edits with too much text", &[Told], later(script, move |script| more_edits(last, script, in_and_out(script, 80), false))),
        ("edits with much text", &[Whole], later(script, move |script| more_edits(last, script, in_and_out(script, 40), true))),
        ("an edit that is much work", &[Whole], later(script, move |script| more_edits(last, script, apart_and_together(script), true))),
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
    cases
}

/// Is written by nobody. The links lead to it.
const VICTIM: &str = "Not yours.";

/// Every place where Écrit reads or writes leads somewhere else, or to a pipe that nobody writes into.
#[cfg(unix)]
fn links(_: &Desk) -> Vec<Case> {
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

/// What is gone for good without the second copy: all points or full copies, or all edits. Of the others nothing is gone,
/// or nothing that the second copy has.
const NEEDS_THE_COPY: [&str; 6] = [
    "endless full copies",
    "endless points",
    "full copies of a gigabyte",
    "points of a gigabyte",
    "packs of a gigabyte",
    "packs in which many frames follow",
];

/// What is wrong stands behind everything that was there before, and it takes long. The second copy has nothing of it and is
/// not needed, and it is read in the same way whatever the project is. So it is tried without a copy in a script, and with one
/// in a film, but not the other way round, and it is erased only in the film.
const BEHIND_EVERYTHING: [&str; 6] = [
    "many points of many documents",
    "many points of a long script",
    "many copies without points",
    "edits with too much text",
    "edits with much text",
    "an edit that is much work",
];

/// One file to try.
struct Trial {
    what: String,
    /// It is a project of several parts.
    is_film: bool,
    has_copy: bool,
    /// Everything before is erased as soon as it is opened.
    erases: bool,
    /// The same, and it is certain that the app has not looked through the file before. Otherwise that depends on how busy the
    /// computer is, and how many cores it has.
    hurries: bool,
    case: Case,
}

/// All of them for both histories, each with a name.
fn all(desks: &[Desk; 2], cases: fn(&Desk) -> Vec<Case>) -> Vec<Trial> {
    let only = std::env::var("ECRIT_ONLY").unwrap_or_default();
    let cases = [false, true].into_iter().flat_map(|is_film| {
        let cases = cases(&desks[usize::from(is_film)]).into_iter();
        cases.map(move |case| (is_film, case))
    });
    // What is spoiled can come from the second copy. Without that, something may be gone.
    let cases = cases.flat_map(|(is_film, case)| {
        let ways = [
            (true, false, false),
            (false, false, false),
            (true, true, false),
            (true, true, true),
        ];
        let ways = ways.into_iter().filter(move |(has_copy, ..)| {
            is_film == *has_copy || !BEHIND_EVERYTHING.contains(&case.0)
        });
        ways.map(move |(has_copy, erases, hurries)| Trial {
            what: [
                case.0,
                if is_film { " in a film" } else { "" },
                if has_copy { "" } else { ", without a copy" },
                if erases { ", erased" } else { "" },
                if hurries { " at once" } else { "" },
            ]
            .concat(),
            is_film,
            has_copy,
            erases,
            hurries,
            case: case.clone(),
        })
    });
    cases.filter(|trial| trial.what.contains(&only)).collect()
}

/// The name of the test, for the processes that it starts.
const THIS: &str = "whatever_the_files_are_nothing_runs_away";

#[test]
fn whatever_the_files_are_nothing_runs_away() {
    if let Ok(folder) = std::env::var(told::FOLDER) {
        let came = goes_on(Path::new(&folder)).unwrap_or_else(|fault| match fault {
            Fault::Disk(_) => Came {
                refused: Some(format!("{fault:?}")),
                is_told: true,
                is_other: true,
                lost: String::new(),
                there: vec![],
                memory: peak(),
            },
            fault => panic!("{fault:?}"),
        });
        // The name of the test may already stand in the line.
        return println!("\n{CAME}{}", serde_json::to_string(&came).unwrap());
    }
    assert!(are_tried(cases) > 0, "no file has such a name");
}

#[test]
#[cfg_attr(
    windows,
    ignore = "making a link takes a right there that few have, a folder holds no pipes, and an endless file would fill the disk"
)]
fn whatever_the_files_lead_to_nothing_runs_away() {
    #[cfg(unix)]
    let _ = are_tried(links);
}

/// Returns how many there were.
fn are_tried(cases: fn(&Desk) -> Vec<Case>) -> usize {
    let desks = [good(false), good(true)];
    let said = desks.each_ref().map(|desk| {
        let mut project = desk.writer.session.project().clone();
        for _ in 0..LATER {
            let draft = project.document(desk.writer.session.draft()).unwrap();
            project.apply(&insert_later(draft)).unwrap();
        }
        said_in(&project)
    });
    // Each file has to be done in some time, so there are never more of them at once than the computer can do.
    let shares = std::thread::available_parallelism().map_or(1, |cores| cores.get().min(8));
    let next = AtomicUsize::new(0);
    let tries = || {
        let mut problems = vec![];
        // What takes long to make is made by the one whose turn it is.
        let mut all: Vec<_> = all(&desks, cases).into_iter().map(Some).collect();
        while let Some(trial) = all.get_mut(next.fetch_add(1, Ordering::Relaxed)) {
            let trial = trial.take().unwrap();
            let is_film = usize::from(trial.is_film);
            problems.extend(is_tried(&trial, &desks[is_film], &said[is_film]));
        }
        problems
    };
    let problems: Vec<String> = std::thread::scope(|scope| {
        let shares: Vec<_> = (0..shares).map(|_| scope.spawn(tries)).collect();
        let shares = shares.into_iter();
        shares.flat_map(|share| share.join().unwrap()).collect()
    });
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    next.into_inner() - shares
}

/// Makes one of the files, lets another process open it, and says what is not as it should be.
fn is_tried(trial: &Trial, desk: &Desk, said: &str) -> Option<String> {
    let what = &trial.what;
    let (name, mut comes, ref spoil) = trial.case;
    if !trial.has_copy && NEEDS_THE_COPY.contains(&name) {
        comes = &[Told];
    }
    let around = Scratch::new("around");
    let folder = around.path().join("salt");
    let left = left_behind(desk.folder.path());
    std::fs::rename(left.path(), &folder).unwrap();
    if !trial.has_copy {
        std::fs::remove_file(folder.join("second-copy.db")).unwrap();
    }
    let victim = folder.with_extension("victim");
    std::fs::write(&victim, VICTIM).unwrap();
    spoil(&folder);
    let before = names(&folder);

    let mut process = Process::new(std::env::current_exe().unwrap());
    process
        .args([THIS, "--exact", "--nocapture"])
        .env(told::FOLDER, &folder)
        .env(told::DRAFT, desk.writer.session.draft().to_string())
        .env(told::SAID, said)
        .env(told::LAST, desk.handed.last().unwrap().0.to_string())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if !comes.contains(&Whole) {
        process.env(told::HAS_TO_BE_TOLD, "1");
    }
    if trial.erases {
        process.env(told::ERASES, "1");
    }
    if trial.hurries {
        process.env(told::HURRIES, "1");
    }
    let begun = Instant::now();
    let mut running = process.spawn().unwrap();
    let answers = all_of(running.stdout.take().unwrap());
    let complains = all_of(running.stderr.take().unwrap());
    while running.try_wait().unwrap().is_none() {
        if begun.elapsed() > SOON {
            running.kill().unwrap();
            running.wait().unwrap();
            let complaint = complains.join().unwrap();
            return Some(format!("{what}: it does not come to an end. {complaint}"));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let took = begun.elapsed();
    let (answer, complaint) = (answers.join().unwrap(), complains.join().unwrap());
    let Some(came) = answer.lines().find_map(|line| line.strip_prefix(CAME)) else {
        return Some(format!("{what}: {complaint}"));
    };
    let came: Came = serde_json::from_str(came).unwrap();
    let memory = came.memory;
    let now = came.comes(desk, trial.erases);
    println!("{what}: {now:?}, {took:.0?}, {memory:?} MB");
    let is_right = match now {
        Err(why) => return Some(format!("{what}: {why}")),
        Ok(Refused) => comes.contains(&Refused) && names(&folder) == before,
        // What was wrong went with everything else before anybody saw it.
        Ok(Whole) if trial.erases => true,
        Ok(now) => comes.contains(&now),
    };
    if !is_right {
        return Some(format!("{what}: {now:?}, {:?}", came.refused));
    }
    if memory.is_some_and(|memory| memory > MOST) {
        return Some(format!("{what}: {memory:?} MB"));
    }
    let is_changed = std::fs::read_to_string(&victim).unwrap() != VICTIM;
    is_changed.then(|| format!("{what}: a file outside was changed"))
}

/// Reads all that a process says, while it says it.
fn all_of(mut pipe: impl Read + Send + 'static) -> JoinHandle<String> {
    std::thread::spawn(move || {
        let mut said = vec![];
        pipe.read_to_end(&mut said).unwrap();
        String::from_utf8_lossy(&said).into_owned()
    })
}

impl Came {
    /// Compares it with the edits that were there before anything was wrong.
    fn comes(&self, desk: &Desk, erases: bool) -> Result<Comes, String> {
        if self.refused.is_some() {
            return Ok(Refused);
        }
        let lost: Numbers = self.lost.parse().unwrap();
        let there: HashMap<u64, u64> = self.there.iter().copied().collect();
        let mut is_all_there = !self.is_other;
        let before = desk.handed.iter().filter(|_| !erases);
        for (number, record) in before {
            match there.get(number) {
                Some(said) if *said == said_by(record) => {}
                Some(_) => return Err(format!("{number} is another edit")),
                None if lost.holds(*number) => is_all_there = false,
                None => return Err(format!("nobody says that {number} is gone")),
            }
        }
        match (is_all_there, self.is_told) {
            (true, false) => Ok(Whole),
            (true, true) => Ok(Repaired),
            (false, true) => Ok(Told),
            (false, false) => Err("nobody says that something is gone".to_owned()),
        }
    }
}
