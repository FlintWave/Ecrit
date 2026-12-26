// SPDX-License-Identifier: GPL-3.0-or-later
//! The rows of a history file, each with a checksum over all of it. `FORMAT.md` describes the columns.

use ecrit_core::{PartId, SessionId};
use rusqlite::{Connection, params};

use super::Fault;
use super::format::{Overview, Row, Unreadable, checksum, unpack, unpack_point};
use super::numbers::HIGHEST;

/// Described in `FORMAT.md`, word for word.
pub(super) const SCHEMA: &str = "\
CREATE TABLE meta(
  key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL, crc INTEGER NOT NULL);
CREATE TABLE sessions(
  session TEXT PRIMARY KEY NOT NULL, app TEXT NOT NULL, opened_ms INTEGER NOT NULL,
  closed_ms INTEGER, crc INTEGER NOT NULL);
CREATE TABLE records(
  id INTEGER PRIMARY KEY, format INTEGER NOT NULL, session TEXT NOT NULL, seq INTEGER NOT NULL,
  rest INTEGER NOT NULL, at_ms INTEGER NOT NULL, part TEXT NOT NULL, base INTEGER NOT NULL,
  origin TEXT NOT NULL, step_session TEXT, step INTEGER, open TEXT, edit TEXT NOT NULL,
  crc INTEGER NOT NULL);
CREATE TABLE packs(
  first_id INTEGER PRIMARY KEY, last_id INTEGER NOT NULL, session TEXT NOT NULL,
  first_ms INTEGER NOT NULL, last_ms INTEGER NOT NULL, data BLOB NOT NULL, crc INTEGER NOT NULL);
CREATE TABLE points(
  after_id INTEGER PRIMARY KEY, at_ms INTEGER NOT NULL, open TEXT NOT NULL,
  starts INTEGER NOT NULL, data BLOB NOT NULL, crc INTEGER NOT NULL);
CREATE TABLE copies(
  part TEXT NOT NULL, after_id INTEGER NOT NULL, version INTEGER NOT NULL, at_ms INTEGER NOT NULL,
  data BLOB NOT NULL, crc INTEGER NOT NULL, PRIMARY KEY(part, after_id));
CREATE TABLE files(
  id INTEGER PRIMARY KEY, part TEXT, sha256 BLOB NOT NULL, size INTEGER NOT NULL,
  at_ms INTEGER NOT NULL, state TEXT NOT NULL, after_id INTEGER NOT NULL, saves TEXT NOT NULL,
  data BLOB, frame BLOB, crc INTEGER NOT NULL);
CREATE INDEX files_by_hash ON files(sha256);
";

/// Reads a row, or `None` if it is not what was written.
pub(super) type Found<T> = rusqlite::Result<Option<T>>;

/// A row of one of the tables.
pub(super) trait Kept: Sized {
    const TABLE: &'static str;
    /// The column that the rows are gone through by. It is a whole number and none comes twice.
    const KEY: &'static str;
    /// The columns in the order in which they are read, are written, and go into the checksum.
    const COLUMNS: &'static str;

    fn read(found: &rusqlite::Row<'_>) -> Found<Self>;

    /// Writes the row. If there is one with its key, that is a fault.
    fn insert(&self, conn: &Connection) -> Result<(), Fault>;

    /// About how many bytes it takes.
    fn size(&self) -> usize;
}

/// `INSERT INTO t(a, b) VALUES(?1, ?2)`
fn insert_into<T: Kept>() -> String {
    let count = T::COLUMNS.split(',').count();
    let values: Vec<String> = (1..=count).map(|n| format!("?{n}")).collect();
    let (table, columns) = (T::TABLE, T::COLUMNS);
    format!(
        "INSERT INTO {table}({columns}) VALUES({})",
        values.join(", ")
    )
}

impl Kept for Row {
    const TABLE: &'static str = "records";
    const KEY: &'static str = "id";
    const COLUMNS: &'static str = "id, format, session, seq, rest, at_ms, part, base, origin, step_session, step, open, edit, crc";

    fn read(found: &rusqlite::Row<'_>) -> Found<Self> {
        or_damaged((|| {
            let session: Option<String> = found.get(9)?;
            let number: Option<i64> = found.get(10)?;
            let open: Option<String> = found.get(11)?;
            // An empty column counts as nothing in the checksum, so it has to be nothing.
            if open.as_deref() == Some("") {
                return Ok(None);
            }
            let step = match (session, number) {
                (Some(session), Some(_)) => Some((session, unsigned(found, 10)?)),
                (None, None) => None,
                _ => return Ok(None),
            };
            let row = Self {
                id: unsigned(found, 0)?,
                format: found.get(1)?,
                session: found.get(2)?,
                seq: unsigned(found, 3)?,
                rest: found.get(4)?,
                at_ms: found.get(5)?,
                part: found.get(6)?,
                base: unsigned(found, 7)?,
                origin: found.get(8)?,
                step,
                open,
                edit: found.get(12)?,
            };
            let crc: u32 = found.get(13)?;
            Ok((row.checksum() == crc).then_some(row))
        })())
    }

    fn insert(&self, conn: &Connection) -> Result<(), Fault> {
        let (session, step) = match &self.step {
            Some((session, step)) => (Some(session), Some(number_out(*step)?)),
            None => (None, None),
        };
        conn.prepare_cached(&insert_into::<Self>())?
            .execute(params![
                number_out(self.id)?,
                self.format,
                self.session,
                number_out(self.seq)?,
                self.rest,
                self.at_ms,
                self.part,
                number_out(self.base)?,
                self.origin,
                session,
                step,
                self.open,
                self.edit,
                self.checksum(),
            ])?;
        Ok(())
    }

    /// Never more than its line in a pack.
    fn size(&self) -> usize {
        170 + self.edit.len()
    }
}

/// Edits that follow each other, packed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pack {
    pub first: u64,
    pub last: u64,
    pub session: String,
    /// The earliest and the latest time of its edits. A clock can be set back.
    pub first_ms: i64,
    pub last_ms: i64,
    pub data: Vec<u8>,
}

impl Pack {
    fn checksum(&self) -> u32 {
        checksum(&[
            self.first.to_string().as_bytes(),
            self.last.to_string().as_bytes(),
            self.session.as_bytes(),
            self.first_ms.to_string().as_bytes(),
            self.last_ms.to_string().as_bytes(),
            &self.data,
        ])
    }

    /// The edits in it, if they are what its columns say.
    pub fn rows(&self) -> Result<Vec<Row>, Unreadable> {
        unpack(&self.data, self.first, self.last)
    }
}

impl Kept for Pack {
    const TABLE: &'static str = "packs";
    const KEY: &'static str = "first_id";
    const COLUMNS: &'static str = "first_id, last_id, session, first_ms, last_ms, data, crc";

    fn read(found: &rusqlite::Row<'_>) -> Found<Self> {
        or_damaged((|| {
            let pack = Self {
                first: unsigned(found, 0)?,
                last: unsigned(found, 1)?,
                session: found.get(2)?,
                first_ms: found.get(3)?,
                last_ms: found.get(4)?,
                data: found.get(5)?,
            };
            let crc: u32 = found.get(6)?;
            let is_whole = pack.first <= pack.last && pack.checksum() == crc;
            Ok(is_whole.then_some(pack))
        })())
    }

    fn insert(&self, conn: &Connection) -> Result<(), Fault> {
        conn.prepare_cached(&insert_into::<Self>())?
            .execute(params![
                number_out(self.first)?,
                number_out(self.last)?,
                self.session,
                self.first_ms,
                self.last_ms,
                self.data,
                self.checksum(),
            ])?;
        Ok(())
    }

    fn size(&self) -> usize {
        200 + self.data.len()
    }
}

/// A place in the history where the whole project is known, as it lies in the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PointRow {
    /// The number of the last record before it. Never one in the middle of an edit.
    pub after: u64,
    pub at_ms: i64,
    /// The draft that was open.
    pub open: PartId,
    /// Whether the history begins anew with it, so that the edits before it do not lead to it.
    pub starts: bool,
    /// The project itself and the list of its documents, as [`pack_point`](super::format::pack_point) gives it.
    pub data: Vec<u8>,
}

impl PointRow {
    fn checksum(&self) -> u32 {
        checksum(&[
            self.after.to_string().as_bytes(),
            self.at_ms.to_string().as_bytes(),
            self.open.to_string().as_bytes(),
            u8::from(self.starts).to_string().as_bytes(),
            &self.data,
        ])
    }

    /// What it says about the project.
    pub fn overview(&self) -> Result<Overview, Unreadable> {
        unpack_point(&self.data)
    }
}

impl Kept for PointRow {
    const TABLE: &'static str = "points";
    const KEY: &'static str = "after_id";
    const COLUMNS: &'static str = "after_id, at_ms, open, starts, data, crc";

    fn read(found: &rusqlite::Row<'_>) -> Found<Self> {
        or_damaged((|| {
            let open: String = found.get(2)?;
            let starts: i64 = found.get(3)?;
            let (Ok(open), 0 | 1) = (open.parse(), starts) else {
                return Ok(None);
            };
            let point = Self {
                after: unsigned(found, 0)?,
                at_ms: found.get(1)?,
                open,
                starts: starts == 1,
                data: found.get(4)?,
            };
            let crc: u32 = found.get(5)?;
            Ok((point.checksum() == crc).then_some(point))
        })())
    }

    fn insert(&self, conn: &Connection) -> Result<(), Fault> {
        conn.prepare_cached(&insert_into::<Self>())?
            .execute(params![
                number_out(self.after)?,
                self.at_ms,
                self.open.to_string(),
                self.starts,
                self.data,
                self.checksum(),
            ])?;
        Ok(())
    }

    fn size(&self) -> usize {
        100 + self.data.len()
    }
}

/// A full copy of a document as it lies in the file. It was made at a point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copy {
    pub part: PartId,
    /// The number of the last record before it.
    pub after: u64,
    /// The version of the document. It is in the copy too, but there it takes time to look.
    pub version: u64,
    pub at_ms: i64,
    pub data: Vec<u8>,
}

impl Copy {
    fn checksum(&self) -> u32 {
        checksum(&[
            self.part.to_string().as_bytes(),
            self.after.to_string().as_bytes(),
            self.version.to_string().as_bytes(),
            self.at_ms.to_string().as_bytes(),
            &self.data,
        ])
    }
}

impl Kept for Copy {
    const TABLE: &'static str = "copies";
    const KEY: &'static str = "rowid";
    const COLUMNS: &'static str = "part, after_id, version, at_ms, data, crc";

    fn read(found: &rusqlite::Row<'_>) -> Found<Self> {
        or_damaged((|| {
            let part: String = found.get(0)?;
            let Ok(part) = part.parse() else {
                return Ok(None);
            };
            let copy = Self {
                part,
                after: unsigned(found, 1)?,
                version: unsigned(found, 2)?,
                at_ms: found.get(3)?,
                data: found.get(4)?,
            };
            let crc: u32 = found.get(5)?;
            Ok((copy.checksum() == crc).then_some(copy))
        })())
    }

    fn insert(&self, conn: &Connection) -> Result<(), Fault> {
        conn.prepare_cached(&insert_into::<Self>())?
            .execute(params![
                self.part.to_string(),
                number_out(self.after)?,
                number_out(self.version)?,
                self.at_ms,
                self.data,
                self.checksum(),
            ])?;
        Ok(())
    }

    fn size(&self) -> usize {
        100 + self.data.len()
    }
}

/// What happened to a script file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileState {
    /// It is about to be written.
    Started,
    Finished,
    /// It was found on the disk and opened.
    Read,
    /// It was found on the disk, and its changes were taken in.
    Combined,
}

impl FileState {
    const ALL: [Self; 4] = [Self::Started, Self::Finished, Self::Read, Self::Combined];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Started => "started",
            Self::Finished => "finished",
            Self::Read => "read",
            Self::Combined => "combined",
        }
    }
}

/// A script file that the history knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownFile {
    /// The document in it. Nothing for files of later versions that hold none.
    pub part: Option<PartId>,
    pub sha256: [u8; 32],
    pub size: u64,
    pub at_ms: i64,
    pub state: FileState,
    /// The number of the last edit that is in it.
    pub after: u64,
    /// The save counts of other computers, as a JSON object.
    pub saves: String,
    /// The script in the file as [`pack_copy`](super::format::pack_copy) gives it, when it is not exactly
    /// the document after that edit.
    pub script: Option<Vec<u8>>,
    /// What surrounds the script, as [`pack_frame`](super::format::pack_frame) gives it. `None` when it
    /// is the same as in the file of that document before this one.
    pub frame: Option<Vec<u8>>,
}

/// A known file with the number of its row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRow {
    pub id: u64,
    pub file: KnownFile,
}

impl FileRow {
    pub(super) fn checksum(&self) -> u32 {
        let file = &self.file;
        let part = file.part.map(|part| part.to_string());
        checksum(&[
            self.id.to_string().as_bytes(),
            part.unwrap_or_default().as_bytes(),
            &file.sha256,
            file.size.to_string().as_bytes(),
            file.at_ms.to_string().as_bytes(),
            file.state.name().as_bytes(),
            file.after.to_string().as_bytes(),
            file.saves.as_bytes(),
            file.script.as_deref().unwrap_or_default(),
            file.frame.as_deref().unwrap_or_default(),
        ])
    }
}

impl Kept for FileRow {
    const TABLE: &'static str = "files";
    const KEY: &'static str = "id";
    const COLUMNS: &'static str =
        "id, part, sha256, size, at_ms, state, after_id, saves, data, frame, crc";

    fn read(found: &rusqlite::Row<'_>) -> Found<Self> {
        or_damaged((|| {
            let part: Option<String> = found.get(1)?;
            let part = part.map(|part| part.parse()).transpose();
            let state: String = found.get(5)?;
            let state = FileState::ALL.into_iter().find(|s| s.name() == state);
            let (Ok(part), Some(state)) = (part, state) else {
                return Ok(None);
            };
            let file = KnownFile {
                part,
                sha256: found.get(2)?,
                size: unsigned(found, 3)?,
                at_ms: found.get(4)?,
                state,
                after: unsigned(found, 6)?,
                saves: found.get(7)?,
                script: found.get(8)?,
                frame: found.get(9)?,
            };
            let row = Self {
                id: unsigned(found, 0)?,
                file,
            };
            let crc: u32 = found.get(10)?;
            Ok((row.checksum() == crc).then_some(row))
        })())
    }

    fn insert(&self, conn: &Connection) -> Result<(), Fault> {
        let file = &self.file;
        conn.prepare_cached(&insert_into::<Self>())?
            .execute(params![
                number_out(self.id)?,
                file.part.map(|part| part.to_string()),
                file.sha256,
                number_out(file.size)?,
                file.at_ms,
                file.state.name(),
                number_out(file.after)?,
                file.saves,
                file.script,
                file.frame,
                self.checksum(),
            ])?;
        Ok(())
    }

    fn size(&self) -> usize {
        let blobs = [&self.file.script, &self.file.frame].into_iter().flatten();
        200 + blobs.map(Vec::len).sum::<usize>()
    }
}

/// One sitting, from opening the project to closing it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sitting {
    pub session: SessionId,
    /// The version of Écrit.
    pub app: String,
    pub opened_ms: i64,
    /// Nothing while it is going on, and for good when it ended in a crash.
    pub closed_ms: Option<i64>,
}

impl Sitting {
    pub(super) fn checksum(&self) -> u32 {
        let closed = self.closed_ms.map(|ms| ms.to_string());
        checksum(&[
            self.session.to_string().as_bytes(),
            self.app.as_bytes(),
            self.opened_ms.to_string().as_bytes(),
            closed.unwrap_or_default().as_bytes(),
        ])
    }
}

impl Kept for Sitting {
    const TABLE: &'static str = "sessions";
    const KEY: &'static str = "rowid";
    const COLUMNS: &'static str = "session, app, opened_ms, closed_ms, crc";

    fn read(found: &rusqlite::Row<'_>) -> Found<Self> {
        or_damaged((|| {
            let session: String = found.get(0)?;
            let Ok(session) = session.parse() else {
                return Ok(None);
            };
            let sitting = Self {
                session,
                app: found.get(1)?,
                opened_ms: found.get(2)?,
                closed_ms: found.get(3)?,
            };
            let crc: u32 = found.get(4)?;
            Ok((sitting.checksum() == crc).then_some(sitting))
        })())
    }

    fn insert(&self, conn: &Connection) -> Result<(), Fault> {
        conn.prepare_cached(&insert_into::<Self>())?
            .execute(params![
                self.session.to_string(),
                self.app,
                self.opened_ms,
                self.closed_ms,
                self.checksum(),
            ])?;
        Ok(())
    }

    fn size(&self) -> usize {
        100
    }
}

/// Something the file says about itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Meta {
    pub key: String,
    pub value: String,
}

impl Kept for Meta {
    const TABLE: &'static str = "meta";
    const KEY: &'static str = "rowid";
    const COLUMNS: &'static str = "key, value, crc";

    fn read(found: &rusqlite::Row<'_>) -> Found<Self> {
        or_damaged((|| {
            let meta = Self {
                key: found.get(0)?,
                value: found.get(1)?,
            };
            let crc: u32 = found.get(2)?;
            let sum = checksum(&[meta.key.as_bytes(), meta.value.as_bytes()]);
            Ok((sum == crc).then_some(meta))
        })())
    }

    fn insert(&self, conn: &Connection) -> Result<(), Fault> {
        let crc = checksum(&[self.key.as_bytes(), self.value.as_bytes()]);
        conn.prepare_cached(&insert_into::<Self>())?
            .execute(params![self.key, self.value, crc])?;
        Ok(())
    }

    fn size(&self) -> usize {
        100
    }
}

/// A number that is written into a file.
pub(super) fn number_out(number: u64) -> Result<i64, Fault> {
    let fitting = i64::try_from(number).ok().filter(|_| number <= HIGHEST);
    fitting.ok_or(Fault::Misuse("A number is too large."))
}

/// A number that is looked for. No row has one that is too large for the file.
pub(super) fn number_to_find(number: u64) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

/// A damaged row can hold anything in any column, so a value of the wrong type is damage too.
fn or_damaged<T>(read: rusqlite::Result<Option<T>>) -> Found<T> {
    match read {
        Err(error) if is_other_value(&error) => Ok(None),
        other => other,
    }
}

/// There is a value, and it is none of those that this column can have.
pub(super) fn is_other_value(error: &rusqlite::Error) -> bool {
    matches!(
        error,
        rusqlite::Error::InvalidColumnType(..)
            | rusqlite::Error::IntegralValueOutOfRange(..)
            | rusqlite::Error::FromSqlConversionFailure(..)
            | rusqlite::Error::Utf8Error(..)
    )
}

fn unsigned(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<u64> {
    let found: i64 = row.get(column)?;
    let number = u64::try_from(found).ok().filter(|n| *n <= HIGHEST);
    number.ok_or(rusqlite::Error::IntegralValueOutOfRange(column, found))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The checksum is right, and still the pack may not be what it says. Then something went wrong before.
    #[test]
    fn a_pack_holds_just_the_edits_it_says() {
        let row = |id| Row {
            id,
            format: 1,
            session: String::new(),
            seq: 0,
            rest: 0,
            at_ms: 0,
            part: String::new(),
            base: 0,
            origin: String::new(),
            step: None,
            open: None,
            edit: "{}".to_owned(),
        };
        let holds = |first, last, ids: &[u64]| {
            let rows: Vec<Row> = ids.iter().map(|id| row(*id)).collect();
            let pack = Pack {
                first,
                last,
                session: String::new(),
                first_ms: 0,
                last_ms: 0,
                data: crate::history::format::pack(&rows).unwrap(),
            };
            pack.rows().is_ok()
        };
        assert!(holds(3, 5, &[3, 4, 5]));
        assert!(!holds(3, 5, &[3, 4]));
        assert!(!holds(3, 5, &[3, 5]));
        assert!(!holds(3, 5, &[3, 4, 5, 6]));
        assert!(!holds(3, 5, &[4, 3, 5]));
    }

    /// What an edit counts for when a project is read back is compared with the size of its pack.
    #[test]
    fn no_edit_counts_for_more_than_its_line() {
        let shortest = Row {
            id: 1,
            format: 1,
            session: "0".repeat(32),
            seq: 0,
            rest: 0,
            at_ms: 0,
            part: "0".repeat(32),
            base: 0,
            origin: "menu".to_owned(),
            step: None,
            open: None,
            edit: "{}".to_owned(),
        };
        let line = serde_json::to_string(&shortest).unwrap().len() + 1;
        assert!((line - 10..=line).contains(&shortest.size()), "{line}");
    }

    #[test]
    fn the_tables_are_as_described() {
        let described = include_str!("../../FORMAT.md").replace("\r\n", "\n");
        assert!(described.contains(&format!("```sql\n{SCHEMA}```\n")));
        for (columns, table) in [
            (Meta::COLUMNS, Meta::TABLE),
            (Sitting::COLUMNS, Sitting::TABLE),
            (Row::COLUMNS, Row::TABLE),
            (Pack::COLUMNS, Pack::TABLE),
            (PointRow::COLUMNS, PointRow::TABLE),
            (Copy::COLUMNS, Copy::TABLE),
            (FileRow::COLUMNS, FileRow::TABLE),
        ] {
            let conn = Connection::open_in_memory().unwrap();
            conn.execute_batch(SCHEMA).unwrap();
            let query = conn.prepare(&format!("SELECT * FROM {table}")).unwrap();
            let names: Vec<&str> = query.column_names().collect();
            assert_eq!(names.join(", "), columns);
        }
        for state in FileState::ALL {
            assert!(described.contains(&format!("`{}`: ", state.name())));
        }
    }
}
