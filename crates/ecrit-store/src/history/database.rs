// SPDX-License-Identifier: GPL-3.0-or-later
//! One history file. All of this is used by one thread at a time, and none of it by the thread that the
//! writer types on.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ecrit_core::{Document, DraftId, Misfit, Past, SessionId};
use rusqlite::config::DbConfig;
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension, params};

use super::Fault;
use super::format::{
    FORMAT, Row, Stored, Unreadable, checksum, pack, pack_copy, unpack, unpack_copy,
};

const APPLICATION: i32 = 0x4563_7274;

/// Described in `FORMAT.md`.
const SCHEMA: &str = "
CREATE TABLE meta(
  key TEXT PRIMARY KEY, value TEXT NOT NULL, crc INTEGER NOT NULL);
CREATE TABLE records(
  id INTEGER PRIMARY KEY, format INTEGER NOT NULL, session TEXT NOT NULL, seq INTEGER NOT NULL,
  at_ms INTEGER NOT NULL, draft TEXT NOT NULL, base INTEGER NOT NULL, origin TEXT NOT NULL,
  step_session TEXT, step INTEGER, edit TEXT NOT NULL, crc INTEGER NOT NULL);
CREATE TABLE packs(
  first_id INTEGER PRIMARY KEY, last_id INTEGER NOT NULL, session TEXT NOT NULL,
  first_ms INTEGER NOT NULL, last_ms INTEGER NOT NULL, data BLOB NOT NULL, crc INTEGER NOT NULL);
CREATE TABLE copies(
  after_id INTEGER NOT NULL, draft TEXT NOT NULL, at_ms INTEGER NOT NULL, starts INTEGER NOT NULL,
  data BLOB NOT NULL, crc INTEGER NOT NULL, PRIMARY KEY(after_id, draft));
CREATE TABLE files(
  id INTEGER PRIMARY KEY, draft TEXT NOT NULL, sha256 BLOB NOT NULL, size INTEGER NOT NULL,
  at_ms INTEGER NOT NULL, state TEXT NOT NULL, after_id INTEGER NOT NULL, saves TEXT NOT NULL,
  data BLOB, crc INTEGER NOT NULL);
CREATE INDEX files_by_hash ON files(sha256);
";

/// Why a file was begun.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    New,
    Trouble,
    Erased,
}

impl Made {
    fn name(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Trouble => "trouble",
            Self::Erased => "erased",
        }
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

    fn name(self) -> &'static str {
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
    pub draft: DraftId,
    pub sha256: [u8; 32],
    pub size: u64,
    pub at_ms: i64,
    pub state: FileState,
    /// The number of the last edit that is in it.
    pub after: u64,
    /// The save counts of other computers, as a JSON object.
    pub saves: String,
    /// The script in the file, when it is not exactly the draft after that edit.
    pub script: Option<Vec<u8>>,
}

impl KnownFile {
    fn checksum(&self, id: u64) -> u32 {
        checksum(&[
            id.to_string().as_bytes(),
            self.draft.to_string().as_bytes(),
            &self.sha256,
            self.size.to_string().as_bytes(),
            self.at_ms.to_string().as_bytes(),
            self.state.name().as_bytes(),
            self.after.to_string().as_bytes(),
            self.saves.as_bytes(),
            self.script.as_deref().unwrap_or_default(),
        ])
    }
}

/// A full copy as it lies in the file.
#[derive(Clone, Debug)]
pub struct Copy {
    pub after: u64,
    pub draft: String,
    pub at_ms: i64,
    pub starts: bool,
    pub data: Vec<u8>,
}

impl Copy {
    fn checksum(&self) -> u32 {
        checksum(&[
            self.after.to_string().as_bytes(),
            self.draft.as_bytes(),
            self.at_ms.to_string().as_bytes(),
            u8::from(self.starts).to_string().as_bytes(),
            &self.data,
        ])
    }
}

/// A pack as it lies in the file.
#[derive(Clone, Debug)]
pub struct Pack {
    pub first: u64,
    pub last: u64,
    pub session: String,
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
        let rows = unpack(&self.data)?;
        let numbers = self.first..=self.last;
        let is_whole = rows.iter().map(|row| row.id).eq(numbers);
        is_whole
            .then_some(rows)
            .ok_or(Unreadable("A pack does not hold the edits it should."))
    }
}

/// A full copy and the edits after it, taken out of the file but not looked at yet. Going through them
/// takes longer than fetching them, and can be done on another thread.
#[derive(Debug)]
pub struct Stretch {
    pub copy: Copy,
    /// The number of the last edit in it.
    pub to: u64,
    packs: Vec<Pack>,
    rows: Vec<Row>,
}

/// An edit that is missing, damaged, or does not fit to the ones before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadEdit {
    pub id: u64,
    pub misfit: Option<Misfit>,
}

impl Stretch {
    /// Goes through it. When an edit is bad, the stretch up to the one before it is still good and comes
    /// back too. `Err` means that the full copy itself cannot be read.
    pub fn read(self) -> Result<(Past, Option<BadEdit>), Unreadable> {
        let document = unpack_copy(&self.copy.data)?;
        let draft = document.draft().to_string();
        if draft != self.copy.draft {
            return Err(Unreadable("A full copy is of another draft."));
        }
        let mut past = Past::new(document, self.copy.starts);
        let mut next = self.copy.after + 1;
        let mut rows = self.rows;
        for pack in &self.packs {
            // A pack that cannot be read leaves a gap, which is found below.
            rows.extend(pack.rows().unwrap_or_default());
        }
        rows.retain(|row| (next..=self.to).contains(&row.id));
        rows.sort_unstable_by_key(|row| row.id);
        for row in &rows {
            let mut bad = BadEdit {
                id: next,
                misfit: None,
            };
            if row.id != next {
                return Ok((past, Some(bad)));
            }
            next += 1;
            if row.draft != draft {
                continue;
            }
            let Ok(stored) = Stored::from_row(row) else {
                return Ok((past, Some(bad)));
            };
            if let Err(misfit) = past.add(stored.record) {
                bad.misfit = Some(misfit);
                return Ok((past, Some(bad)));
            }
        }
        let missing = (next <= self.to).then_some(BadEdit {
            id: next,
            misfit: None,
        });
        Ok((past, missing))
    }
}

/// An open history file.
#[derive(Debug)]
pub struct Database {
    conn: Connection,
    path: PathBuf,
    number: u32,
    /// The number of the last edit, or of the last full copy if that is later.
    newest: u64,
    /// The number that the next script file gets.
    next_file: u64,
    /// Something more urgent than what the database is doing.
    hurry: Arc<AtomicBool>,
}

impl Database {
    /// Makes a new history file. Everything that `fill` does is in one write with the tables, so the file
    /// is either complete or none.
    pub fn create(
        path: &Path,
        number: u32,
        project: &str,
        made: Made,
        follows: Option<u32>,
        fill: impl FnOnce(&mut Self) -> Result<(), Fault>,
    ) -> Result<Self, Fault> {
        let conn = connect(path, true)?;
        let mut database = Self::with(conn, path, number);
        database.conn.execute_batch("BEGIN IMMEDIATE")?;
        database.conn.execute_batch(SCHEMA)?;
        let versions =
            format!("PRAGMA application_id={APPLICATION}; PRAGMA user_version={FORMAT};");
        database.conn.execute_batch(&versions)?;
        database.set_meta("format", &FORMAT.to_string())?;
        database.set_meta("project", project)?;
        database.set_meta("made", made.name())?;
        let follows = follows.map(|number| number.to_string());
        database.set_meta("follows", &follows.unwrap_or_default())?;
        fill(&mut database)?;
        database.conn.execute_batch("COMMIT")?;
        Ok(database)
    }

    /// Opens a history file. `None` if it was never finished.
    pub fn open(path: &Path, number: u32) -> Result<Option<Self>, Fault> {
        let conn = connect(path, false)?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version == 0 {
            return Ok(None);
        }
        if version != i64::from(FORMAT) {
            return Err(Fault::Newer(version));
        }
        let mut database = Self::with(conn, path, number);
        let newest = "SELECT max(
            ifnull((SELECT max(id) FROM records), 0),
            ifnull((SELECT max(last_id) FROM packs), 0),
            ifnull((SELECT max(after_id) FROM copies), 0))";
        database.newest = database.number_of(newest)?;
        database.next_file = database.number_of("SELECT ifnull(max(id), 0) + 1 FROM files")?;
        Ok(Some(database))
    }

    fn with(conn: Connection, path: &Path, number: u32) -> Self {
        Self {
            conn,
            path: path.to_owned(),
            number,
            newest: 0,
            next_file: 1,
            hurry: Arc::default(),
        }
    }

    fn number_of(&self, query: &str) -> Result<u64, Fault> {
        let number: i64 = self.conn.query_row(query, [], |row| row.get(0))?;
        u64::try_from(number).map_err(|_| Fault::Damaged("A number is negative.".to_owned()))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn number(&self) -> u32 {
        self.number
    }

    pub fn newest(&self) -> u64 {
        self.newest
    }

    pub fn next_file(&self) -> u64 {
        self.next_file
    }

    pub fn set_next_file(&mut self, id: u64) {
        self.next_file = self.next_file.max(id);
    }

    /// Lets long work give way as soon as this is set. That work then ends with [`Fault::Interrupted`].
    pub fn give_way_to(&mut self, hurry: Arc<AtomicBool>) -> Result<(), Fault> {
        self.hurry = Arc::clone(&hurry);
        let asked = move || hurry.load(Ordering::Relaxed);
        self.conn.progress_handler(10_000, Some(asked))?;
        Ok(())
    }

    /// Never gives way any more.
    pub fn take_time(&mut self) -> Result<(), Fault> {
        self.conn.progress_handler(0, None::<fn() -> bool>)?;
        Ok(())
    }

    /// Closes the file without touching it once more. After a failed flush nobody knows what of it is on
    /// the disk, and moving that from one file into the other could only do harm.
    pub fn abandon(self) {
        let _ = self
            .conn
            .set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true);
    }

    /// Puts everything into the one file and closes it.
    pub fn close(self) -> Result<(), Fault> {
        self.checkpoint()?;
        self.conn.close().map_err(|(_, error)| error)?;
        Ok(())
    }

    pub fn checkpoint(&self) -> Result<(), Fault> {
        let busy = self
            .conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
                row.get::<_, i64>(0)
            })?;
        if busy != 0 {
            return Err(Fault::Disk("The history is busy.".to_owned()));
        }
        Ok(())
    }

    /// Does several writes as one.
    pub fn at_once<T>(
        &mut self,
        work: impl FnOnce(&mut Self) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        let (newest, next_file) = (self.newest, self.next_file);
        let done = work(self).and_then(|done| {
            self.conn.execute_batch("COMMIT")?;
            Ok(done)
        });
        if done.is_err() {
            // After some faults SQLite has rolled back by itself, and then this only says so.
            let _ = self.conn.execute_batch("ROLLBACK");
            (self.newest, self.next_file) = (newest, next_file);
        }
        done
    }

    pub fn meta(&self, key: &str) -> Result<Option<String>, Fault> {
        let mut query = self
            .conn
            .prepare_cached("SELECT value, crc FROM meta WHERE key = ?1")?;
        let found = query
            .query_row([key], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()?;
        let Some((value, crc)): Option<(String, u32)> = found else {
            return Ok(None);
        };
        if checksum(&[key.as_bytes(), value.as_bytes()]) != crc {
            return Err(damaged("What the history says about itself is damaged."));
        }
        Ok(Some(value))
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<(), Fault> {
        let crc = checksum(&[key.as_bytes(), value.as_bytes()]);
        self.conn.execute(
            "INSERT OR REPLACE INTO meta VALUES(?1, ?2, ?3)",
            params![key, value, crc],
        )?;
        Ok(())
    }

    pub fn remove_meta(&self, key: &str) -> Result<(), Fault> {
        self.conn
            .execute("DELETE FROM meta WHERE key = ?1", [key])?;
        Ok(())
    }

    /// Writes one edit. When this returns, a crash of the app does not lose it any more.
    pub fn append(&mut self, stored: &Stored) -> Result<(), Fault> {
        let row = stored.to_row();
        let row = row.ok_or_else(|| Fault::Disk("An edit cannot be written down.".to_owned()))?;
        self.insert_row(&row)
    }

    pub(super) fn insert_row(&mut self, row: &Row) -> Result<(), Fault> {
        let (session, step) = match &row.step {
            Some((session, step)) => (Some(session), Some(number_out(*step)?)),
            None => (None, None),
        };
        let mut insert = self.conn.prepare_cached(
            "INSERT INTO records VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        )?;
        insert.execute(params![
            number_out(row.id)?,
            row.format,
            row.session,
            number_out(row.seq)?,
            row.at_ms,
            row.draft,
            number_out(row.base)?,
            row.origin,
            session,
            step,
            row.edit,
            row.checksum(),
        ])?;
        self.newest = self.newest.max(row.id);
        Ok(())
    }

    /// Keeps a full copy of the script as it is after an edit.
    pub fn put_copy(
        &mut self,
        document: &Document,
        after: u64,
        at_ms: i64,
        starts: bool,
    ) -> Result<(), Fault> {
        self.insert_copy(&Copy {
            after,
            draft: document.draft().to_string(),
            at_ms,
            starts,
            data: pack_copy(document)?,
        })
    }

    pub(super) fn insert_copy(&mut self, copy: &Copy) -> Result<(), Fault> {
        self.conn.execute(
            "INSERT OR REPLACE INTO copies VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                number_out(copy.after)?,
                copy.draft,
                copy.at_ms,
                copy.starts,
                copy.data,
                copy.checksum(),
            ],
        )?;
        self.newest = self.newest.max(copy.after);
        Ok(())
    }

    pub(super) fn insert_pack(&mut self, pack: &Pack) -> Result<(), Fault> {
        self.conn.execute(
            "INSERT INTO packs VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                number_out(pack.first)?,
                number_out(pack.last)?,
                pack.session,
                pack.first_ms,
                pack.last_ms,
                pack.data,
                pack.checksum(),
            ],
        )?;
        self.newest = self.newest.max(pack.last);
        Ok(())
    }

    /// The edits with numbers in a range that lie there one by one, with their checksums compared.
    pub(super) fn rows(&self, from: u64, to: u64) -> Result<Vec<Row>, Fault> {
        let mut query = self
            .conn
            .prepare_cached("SELECT * FROM records WHERE id BETWEEN ?1 AND ?2 ORDER BY id")?;
        let rows = query.query_map([number_out(from)?, number_out(to)?], row_in)?;
        rows.map(|row| row?.ok_or_else(|| damaged("An edit is damaged.")))
            .collect()
    }

    /// Every edit there is, in order.
    pub fn all_rows(&self) -> Result<Vec<Row>, Fault> {
        let mut rows = vec![];
        for pack in self.packs_with(0, self.newest)? {
            rows.extend(pack.rows()?);
        }
        rows.extend(self.rows(0, self.newest)?);
        rows.sort_unstable_by_key(|row| row.id);
        Ok(rows)
    }

    pub(super) fn packs_with(&self, from: u64, to: u64) -> Result<Vec<Pack>, Fault> {
        let mut query = self.conn.prepare_cached(
            "SELECT * FROM packs WHERE last_id >= ?1 AND first_id <= ?2 ORDER BY first_id",
        )?;
        let packs = query.query_map([number_out(from)?, number_out(to)?], pack_in)?;
        packs
            .map(|pack| pack?.ok_or_else(|| damaged("A pack of edits is damaged.")))
            .collect()
    }

    /// The last full copy of a draft that was made after an edit or before it.
    pub(super) fn copy_until(&self, draft: DraftId, after: u64) -> Result<Option<Copy>, Fault> {
        let mut query = self.conn.prepare_cached(
            "SELECT * FROM copies WHERE after_id <= ?1 AND draft = ?2 ORDER BY after_id DESC LIMIT 1",
        )?;
        let copy = query
            .query_row(params![number_out(after)?, draft.to_string()], copy_in)
            .optional()?;
        copy.map(|copy| copy.ok_or_else(|| damaged("A full copy is damaged.")))
            .transpose()
    }

    /// The draft that was written to last.
    pub fn newest_draft(&self) -> Result<Option<DraftId>, Fault> {
        let query = "SELECT draft FROM copies ORDER BY after_id DESC, rowid DESC LIMIT 1";
        let draft: Option<String> = self
            .conn
            .query_row(query, [], |row| row.get(0))
            .optional()?;
        let draft = draft.map(|draft| draft.parse().map_err(|_| damaged("A draft has no ID.")));
        draft.transpose()
    }

    /// What leads to the script after an edit: the last full copy before it and the edits since. `None`
    /// if there is no copy, because all of that was erased or lost.
    ///
    /// Bad rows are left out. That leaves a gap, and [`Stretch::read`] says where.
    pub fn stretch(&self, draft: DraftId, to: u64) -> Result<Option<Stretch>, Fault> {
        let Some(copy) = self.copy_until(draft, to)? else {
            return Ok(None);
        };
        let from = copy.after + 1;
        Ok(Some(Stretch {
            packs: self.packs_with(from, to).or_else(forgive_damage)?,
            rows: self.good_rows(from, to)?,
            copy,
            to,
        }))
    }

    /// As [`Database::rows`], up to the first one that is damaged.
    fn good_rows(&self, from: u64, to: u64) -> Result<Vec<Row>, Fault> {
        let mut query = self
            .conn
            .prepare_cached("SELECT * FROM records WHERE id BETWEEN ?1 AND ?2 ORDER BY id")?;
        let mut found = query.query([number_out(from)?, number_out(to)?])?;
        let mut rows = vec![];
        loop {
            match found.next().and_then(|row| row.map(row_in).transpose()) {
                Ok(Some(Some(row))) => rows.push(row),
                Ok(_) => return Ok(rows),
                Err(error) => {
                    forgive_damage::<Row>(error.into())?;
                    return Ok(rows);
                }
            }
        }
    }

    /// Packs edits of sessions that are closed: the oldest ones that still lie there one by one, `most`
    /// at a time. Says whether it found any.
    pub fn pack_some(&mut self, open: Option<SessionId>, most: u64) -> Result<bool, Fault> {
        let open = open.map(|session| session.to_string());
        let query = "SELECT id, session FROM records ORDER BY id LIMIT 1";
        let oldest: Option<(i64, String)> = self
            .conn
            .query_row(query, [], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()?;
        let Some((first, session)) = oldest.filter(|(_, session)| Some(session) != open.as_ref())
        else {
            return Ok(false);
        };
        let first = number_in(first)?;
        let mut rows = self.rows(first, first + most - 1)?;
        let is_next =
            |(n, row): (usize, &Row)| row.id == first + n as u64 && row.session == session;
        let same = rows.iter().enumerate().take_while(|&row| is_next(row));
        let same = same.count();
        rows.truncate(same);
        let (Some(oldest), Some(newest)) = (rows.first(), rows.last()) else {
            return Ok(false);
        };
        let packed = Pack {
            first,
            last: newest.id,
            session,
            first_ms: oldest.at_ms,
            last_ms: newest.at_ms,
            data: pack(&rows)?,
        };
        // The rows go for good, so it is worth looking whether they are really in there.
        if packed.rows()? != rows {
            return Err(Fault::Disk("Packing edits failed.".to_owned()));
        }
        self.at_once(|database| {
            database.insert_pack(&packed)?;
            database.conn.execute(
                "DELETE FROM records WHERE id BETWEEN ?1 AND ?2",
                [number_out(packed.first)?, number_out(packed.last)?],
            )?;
            Ok(true)
        })
    }

    /// Remembers a script file and gives the number of the row.
    pub fn add_file(&mut self, file: &KnownFile) -> Result<u64, Fault> {
        let id = self.next_file;
        self.insert_file(id, file)?;
        self.next_file = id + 1;
        Ok(id)
    }

    pub(super) fn insert_file(&self, id: u64, file: &KnownFile) -> Result<(), Fault> {
        self.conn.execute(
            "INSERT OR REPLACE INTO files VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                number_out(id)?,
                file.draft.to_string(),
                file.sha256,
                number_out(file.size)?,
                file.at_ms,
                file.state.name(),
                number_out(file.after)?,
                file.saves,
                file.script,
                file.checksum(id),
            ],
        )?;
        Ok(())
    }

    /// Turns a save that was started into one that is finished. Says whether there was such a save.
    pub fn finish_file(&mut self, id: u64) -> Result<bool, Fault> {
        let Some(mut file) = self.file(id)?.filter(|f| f.state == FileState::Started) else {
            return Ok(false);
        };
        file.state = FileState::Finished;
        self.conn.execute(
            "UPDATE files SET state = ?2, crc = ?3 WHERE id = ?1",
            params![number_out(id)?, file.state.name(), file.checksum(id)],
        )?;
        Ok(true)
    }

    pub fn file(&self, id: u64) -> Result<Option<KnownFile>, Fault> {
        let files = self.files("WHERE id = ?1", params![number_out(id)?])?;
        Ok(files.into_iter().next().map(|(_, file)| file))
    }

    /// Every file with this hash, the newest first, each with the number of its row.
    pub fn files_with_hash(&self, sha256: &[u8; 32]) -> Result<Vec<(u64, KnownFile)>, Fault> {
        self.files("WHERE sha256 = ?1 ORDER BY id DESC", params![sha256])
    }

    /// The files of a draft from the newest down, `most` at a time, starting below a row.
    pub fn files_of(
        &self,
        draft: DraftId,
        below: Option<u64>,
        most: u32,
    ) -> Result<Vec<(u64, KnownFile)>, Fault> {
        self.files(
            "WHERE draft = ?1 AND id < ?2 ORDER BY id DESC LIMIT ?3",
            params![
                draft.to_string(),
                below.map_or(Ok(i64::MAX), number_out)?,
                most
            ],
        )
    }

    fn files(
        &self,
        which: &str,
        values: &[&dyn rusqlite::ToSql],
    ) -> Result<Vec<(u64, KnownFile)>, Fault> {
        let mut query = self
            .conn
            .prepare_cached(&format!("SELECT * FROM files {which}"))?;
        let files = query.query_map(values, file_in)?;
        files
            .map(|file| file?.ok_or_else(|| damaged("What is known of a script file is damaged.")))
            .collect()
    }
}

fn connect(path: &Path, create: bool) -> Result<Connection, Fault> {
    let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    if create {
        flags |= OpenFlags::SQLITE_OPEN_CREATE;
    }
    let conn = Connection::open_with_flags(path, flags)?;
    conn.set_prepared_statement_cache_capacity(32);
    // First of all, before anything is read: with it there is no `-shm` file, which SQLite would map into
    // memory, and a full disk under such a file ends the process.
    conn.execute_batch("PRAGMA locking_mode=EXCLUSIVE")?;
    let mode: String = conn.query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))?;
    if mode != "wal" {
        return Err(Fault::Disk(
            "The disk cannot keep a history safely.".to_owned(),
        ));
    }
    conn.execute_batch(
        "PRAGMA synchronous=NORMAL; PRAGMA fullfsync=ON; PRAGMA checkpoint_fullfsync=ON;
         PRAGMA secure_delete=ON; PRAGMA cell_size_check=ON; PRAGMA trusted_schema=OFF;
         PRAGMA temp_store=MEMORY;",
    )?;
    Ok(conn)
}

pub(super) fn damaged(what: &str) -> Fault {
    Fault::Damaged(what.to_owned())
}

/// Damage leaves something out. Anything else is still a fault.
fn forgive_damage<T>(fault: Fault) -> Result<Vec<T>, Fault> {
    match fault {
        Fault::Damaged(_) => Ok(vec![]),
        other => Err(other),
    }
}

pub(super) fn number_out(number: u64) -> Result<i64, Fault> {
    i64::try_from(number).map_err(|_| Fault::Disk("A number is too large.".to_owned()))
}

fn number_in(number: i64) -> Result<u64, Fault> {
    u64::try_from(number).map_err(|_| damaged("A number is negative."))
}

/// Reads a row, or `None` if it is not what was written.
type Found<T> = rusqlite::Result<Option<T>>;

/// A damaged row can hold anything in any column, so a value of the wrong type is damage too.
fn or_damaged<T>(read: rusqlite::Result<Option<T>>) -> Found<T> {
    match read {
        Err(
            rusqlite::Error::InvalidColumnType(..)
            | rusqlite::Error::IntegralValueOutOfRange(..)
            | rusqlite::Error::FromSqlConversionFailure(..)
            | rusqlite::Error::Utf8Error(..),
        ) => Ok(None),
        other => other,
    }
}

fn unsigned(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<u64> {
    let number: i64 = row.get(column)?;
    u64::try_from(number).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(column, number))
}

pub(super) fn row_in(found: &rusqlite::Row<'_>) -> Found<Row> {
    or_damaged((|| {
        let session: Option<String> = found.get(8)?;
        let step = match session {
            Some(session) => Some((session, unsigned(found, 9)?)),
            None => None,
        };
        let row = Row {
            id: unsigned(found, 0)?,
            format: found.get(1)?,
            session: found.get(2)?,
            seq: unsigned(found, 3)?,
            at_ms: found.get(4)?,
            draft: found.get(5)?,
            base: unsigned(found, 6)?,
            origin: found.get(7)?,
            step,
            edit: found.get(10)?,
        };
        let crc: u32 = found.get(11)?;
        Ok((row.checksum() == crc).then_some(row))
    })())
}

pub(super) fn pack_in(found: &rusqlite::Row<'_>) -> Found<Pack> {
    or_damaged((|| {
        let pack = Pack {
            first: unsigned(found, 0)?,
            last: unsigned(found, 1)?,
            session: found.get(2)?,
            first_ms: found.get(3)?,
            last_ms: found.get(4)?,
            data: found.get(5)?,
        };
        let crc: u32 = found.get(6)?;
        Ok((pack.checksum() == crc).then_some(pack))
    })())
}

pub(super) fn copy_in(found: &rusqlite::Row<'_>) -> Found<Copy> {
    or_damaged((|| {
        let copy = Copy {
            after: unsigned(found, 0)?,
            draft: found.get(1)?,
            at_ms: found.get(2)?,
            starts: found.get(3)?,
            data: found.get(4)?,
        };
        let crc: u32 = found.get(5)?;
        Ok((copy.checksum() == crc).then_some(copy))
    })())
}

pub(super) fn file_in(found: &rusqlite::Row<'_>) -> Found<(u64, KnownFile)> {
    or_damaged((|| {
        let id = unsigned(found, 0)?;
        let draft: String = found.get(1)?;
        let state: String = found.get(5)?;
        let state = FileState::ALL.into_iter().find(|s| s.name() == state);
        let (Ok(draft), Some(state)) = (draft.parse(), state) else {
            return Ok(None);
        };
        let file = KnownFile {
            draft,
            sha256: found.get(2)?,
            size: unsigned(found, 3)?,
            at_ms: found.get(4)?,
            state,
            after: unsigned(found, 6)?,
            saves: found.get(7)?,
            script: found.get(8)?,
        };
        let crc: u32 = found.get(9)?;
        Ok((file.checksum(id) == crc).then_some((id, file)))
    })())
}

impl From<rusqlite::Error> for Fault {
    fn from(error: rusqlite::Error) -> Self {
        let words = error.to_string();
        match error.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Self::InUse,
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => Self::Damaged(words),
            Some(ErrorCode::OperationInterrupted) => Self::Interrupted,
            Some(ErrorCode::DiskFull) => Self::Full,
            _ => Self::Disk(words),
        }
    }
}

impl From<Unreadable> for Fault {
    fn from(unreadable: Unreadable) -> Self {
        Self::Damaged(unreadable.0.to_owned())
    }
}
