// SPDX-License-Identifier: GPL-3.0-or-later
//! One history file. All of this is used by one thread at a time, and none of it by the thread that the
//! writer types on.

use std::cell::Cell;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ecrit_core::fountain::Frame;
use ecrit_core::{Document, PartId, SessionId};
use rusqlite::config::DbConfig;
use rusqlite::{
    CachedStatement, Connection, ErrorCode, MAIN_DB, OpenFlags, OptionalExtension, Params, ToSql,
    ffi, params,
};

use super::Fault;
use super::findings::LostCopies;
use super::folder::{Reach, are_plain, wal_of};
use super::format::{
    FORMAT, Row, Stored, Unreadable, pack, unpack_copy, unpack_frame, unpack_rest,
};
use super::numbers::{HIGHEST, Numbers};
use super::rows::{
    Copy, FileRow, FileState, Kept, KnownFile, Meta, Pack, PointRow, SCHEMA, Sitting,
    is_other_value, number_out, number_to_find,
};
use super::stretch::Stretch;

const APPLICATION: i32 = 0x4563_7274;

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

/// The keys of what a file says about itself.
pub(super) mod about {
    pub const FORMAT: &str = "format";
    pub const NUMBER: &str = "number";
    pub const PROJECT: &str = "project";
    pub const MADE: &str = "made";
    pub const FOLLOWS: &str = "follows";
    pub const TAKES_OVER: &str = "takes_over";
    pub const CLEARS: &str = "clears";
    pub const CLEARS_TOLD: &str = "clears_told";
    pub const FIRST: &str = "first";
    pub const LOST: &str = "lost";
    pub const LOST_FILES: &str = "lost_files";
    pub const LOST_COPIES: &str = "lost_copies";
    pub const KEEPS: &str = "keeps";
    pub const FOUND: &str = "found";
}

/// What SQLite reports when the disk does not give back what is on it.
const UNREADABLE: [i32; 4] = [
    ffi::SQLITE_IOERR_READ,
    ffi::SQLITE_IOERR_SHORT_READ,
    ffi::SQLITE_IOERR_DATA,
    ffi::SQLITE_IOERR_CORRUPTFS,
];

/// After so many rows about files the frame is written again, even when it is the same. Then it is found
/// quickly, and damage to one row does not reach far.
const FRAME_AGAIN: u64 = 500;

/// So many numbers in a row are tried one by one behind a damaged page, and then ever fewer. One page of the tree
/// above the edits leads to about so many of them, and one above the packs to millions.
/// With a million edits and half of all pages damaged, opening took two seconds when they were packed, and six when not.
const ONE_BY_ONE: u64 = 5_000;

/// After so many steps SQLite asks whether to go on.
const STEPS: u32 = 1_000;
/// It may ask so many times about one row, and once more for so many bytes of the file. To look at every row
/// of a file takes far fewer.
const ASKS: u64 = 20_000;
const BYTES_AN_ASK: u64 = 500;
/// To find a note about the file itself. There are never more than some twenty, and none is looked for with an index.
const ASKS_FOR_A_NOTE: u64 = 50;

/// Packing stops at this many bytes. A few edits can be very large. One that is larger than that alone is never written
/// in any other way.
const PACK_BYTES: usize = 8 << 20;

/// Sees to it that SQLite comes to an end. The pages of a damaged file can lead to each other in a circle.
#[derive(Debug, Default)]
struct Patience {
    /// How often it has asked since the last row.
    asked: AtomicU64,
    most: AtomicU64,
}

impl Patience {
    fn begins_anew(&self) {
        self.asked.store(0, Ordering::Relaxed);
    }

    /// For something that takes hardly any time.
    fn is_short(&self) {
        let most = self.most.load(Ordering::Relaxed);
        self.asked
            .store(most.saturating_sub(ASKS_FOR_A_NOTE), Ordering::Relaxed);
    }

    /// Says how large the file is now.
    fn measures(&self, path: &Path) {
        self.most
            .store(ASKS + size_of(path) / BYTES_AN_ASK, Ordering::Relaxed);
    }

    fn is_over(&self) -> bool {
        self.asked.fetch_add(1, Ordering::Relaxed) >= self.most.load(Ordering::Relaxed)
    }
}

/// Where the script in a known file is.
#[derive(Debug)]
pub enum Script {
    /// It is not exactly what the document was after any edit.
    Own(Box<Document>),
    /// It is the document of the file in the project at the end of this, which is ready to be read or fetched.
    At(Box<Stretch>),
}

/// The key and one other number of rows.
type Keys = Vec<(u64, u64)>;

/// Everything that a file consists of by its own account: the kind, the name, and how it was made.
type Parts = Vec<(String, String, Option<String>)>;

/// An open history file.
#[derive(Debug)]
pub struct Database {
    conn: Connection,
    patience: Arc<Patience>,
    path: PathBuf,
    number: u32,
    /// The number of the last edit, or of the last point or lost edit if that is later.
    newest: u64,
    /// The number of the last row about a script file.
    last_file: u64,
    /// The number that the next one gets. After losses it is higher by more than one, because the app may
    /// still know the numbers of rows that are gone.
    next_file: u64,
    /// The edits that are missing for good.
    lost: Numbers,
    /// The points and full copies that are.
    lost_copies: Arc<LostCopies>,
    /// Where the history last began anew: the number of that point, or 0, and up to which edit that is known.
    begins: Cell<(u64, u64)>,
    /// The last known frame of each document, and the row in which it is written.
    frames: HashMap<PartId, (Frame, u64)>,
    /// The tables of a damaged file that are not to be found.
    gone: Vec<&'static str>,
}

impl Database {
    /// Makes a new history file with nothing in it but what it says about itself.
    pub fn create(
        path: &Path,
        number: u32,
        project: &str,
        made: Made,
        follows: Option<u32>,
    ) -> Result<Self, Fault> {
        let (conn, patience) = connect(path, To::Create)?;
        settle_in(&conn)?;
        let mut database = Self::with(conn, patience, path, number);
        database.at_once(|database| {
            database.conn().execute_batch(SCHEMA)?;
            database.conn().execute_batch(&format!(
                "PRAGMA application_id={APPLICATION}; PRAGMA user_version={FORMAT};"
            ))?;
            let follows = follows.map(|number| number.to_string());
            for (key, value) in [
                (about::FORMAT, FORMAT.to_string()),
                (about::NUMBER, number.to_string()),
                (about::PROJECT, project.to_owned()),
                (about::MADE, made.name().to_owned()),
                (about::FOLLOWS, follows.unwrap_or_default()),
            ] {
                database.set_meta(key, &value)?;
            }
            Ok(())
        })?;
        Ok(database)
    }

    /// Opens a history file. One of a later version of Écrit is refused, and nothing about it changes.
    /// So is a damaged one, as far as the first looks tell.
    pub fn open(path: &Path, number: u32) -> Result<Self, Fault> {
        if !are_plain(path) {
            // Whoever put a link there may have had a reason. So nothing is done about it, and it is told.
            return Err(Fault::Disk(format!(
                "{} is a link or no file at all.",
                path.display()
            )));
        }
        let (conn, patience) = look_into(path)?;
        settle_in(&conn)?;
        let mut database = Self::with(conn, patience, path, number);
        if let Some(lost) = database.meta(about::LOST)? {
            let lost = lost.parse();
            database.lost = lost.map_err(|_| damaged("The list of lost edits is damaged."))?;
        }
        database.lost_copies = Arc::new(database.read_lost_copies()?);
        // The newest of everything is read with its checksum. What follows is built on it.
        let last = [
            database.last::<Row>("id")?.map(|row| row.id),
            database.last::<Pack>("first_id")?.map(|pack| pack.last),
            database
                .last::<PointRow>("after_id")?
                .map(|point| point.after),
            database.lost.last(),
        ];
        database.newest = last.into_iter().flatten().max().unwrap_or(0);
        if let Some(before) = database.takes_over()? {
            // Those that have not come over yet have their numbers all the same.
            database.newest = database.newest.max(before.saturating_sub(1));
        }
        let last = database.last::<FileRow>("id")?;
        database.last_file = last.map_or(0, |row| row.id);
        database.next_file = database.last_file + 1;
        database.set_writing(true)?;
        Ok(database)
    }

    /// Opens a file only to take over what can be read of it. It may be damaged, and nothing about it
    /// changes. Its newest numbers are not known.
    pub(super) fn look_at_remains(path: &Path, number: u32) -> Result<Self, Fault> {
        if !are_plain(path) {
            return Err(damaged("It is no plain file."));
        }
        let (conn, patience) = connect(path, To::LookAt)?;
        version_of(&conn, path)?;
        let mut database = Self::with(conn, patience, path, number);
        for (table, columns, key) in [
            (Meta::TABLE, Meta::COLUMNS, Meta::KEY),
            (Sitting::TABLE, Sitting::COLUMNS, Sitting::KEY),
            (FileRow::TABLE, FileRow::COLUMNS, FileRow::KEY),
            (PointRow::TABLE, PointRow::COLUMNS, PointRow::KEY),
            (Copy::TABLE, Copy::COLUMNS, Copy::KEY),
            (Row::TABLE, Row::COLUMNS, Row::KEY),
            (Pack::TABLE, Pack::COLUMNS, Pack::KEY),
        ] {
            let query = format!("SELECT {columns}, {key} FROM {table}");
            let conn = database.conn();
            if !is_plain_table(conn, table)? || conn.prepare(&query).is_err() {
                database.gone.push(table);
            }
        }
        Ok(database)
    }

    fn with(conn: Connection, patience: Arc<Patience>, path: &Path, number: u32) -> Self {
        Self {
            conn,
            patience,
            path: path.to_owned(),
            number,
            newest: 0,
            last_file: 0,
            next_file: 1,
            lost: Numbers::default(),
            lost_copies: Arc::default(),
            begins: Cell::default(),
            frames: HashMap::new(),
            gone: vec![],
        }
    }

    /// For the next thing to ask SQLite for.
    fn conn(&self) -> &Connection {
        self.patience.begins_anew();
        &self.conn
    }

    pub(super) fn prepare(&self, query: &str) -> Result<CachedStatement<'_>, Fault> {
        Ok(self.conn().prepare_cached(query)?)
    }

    /// Asks a question that is answered with yes or no.
    pub(super) fn asks(&self, query: &str, values: impl Params) -> Result<bool, Fault> {
        Ok(self.prepare(query)?.query_row(values, |row| row.get(0))?)
    }

    pub(super) fn run(&self, query: &str, values: impl Params) -> Result<(), Fault> {
        self.prepare(query)?.execute(values)?;
        Ok(())
    }

    /// Whether nothing holds several writes together.
    pub(super) fn is_alone(&self) -> bool {
        self.conn().is_autocommit()
    }

    /// Whether closing puts everything into the one file. It is off until the file is known to be good.
    fn set_writing(&self, writing: bool) -> Result<(), Fault> {
        keep_wal(&self.conn, !writing)
    }

    pub(super) fn last<T: Kept>(&self, by: &str) -> Result<Option<T>, Fault> {
        let (table, columns) = (T::TABLE, T::COLUMNS);
        let query = format!("SELECT {columns} FROM {table} ORDER BY {by} DESC LIMIT 1");
        let row = self.conn().query_row(&query, [], T::read).optional()?;
        row.map(|row| row.ok_or_else(damaged_row::<T>)).transpose()
    }

    /// Whether all tables of a file that was opened with [`Database::look_at_remains`] are there.
    pub(super) fn has_all_tables(&self) -> bool {
        self.gone.is_empty()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// How many bytes the file has now.
    pub(super) fn size(&self) -> u64 {
        size_of(&self.path)
    }

    pub fn number(&self) -> u32 {
        self.number
    }

    /// The number of the last edit. The next one gets a higher one.
    pub fn newest(&self) -> u64 {
        self.newest
    }

    /// The number of the last row about a script file.
    pub fn newest_file(&self) -> u64 {
        self.last_file
    }

    /// How far everything is written that was handed over so far.
    pub fn reach(&self) -> Reach {
        Reach {
            edit: self.newest,
            file: self.newest_file(),
        }
    }

    /// The number of the edit after which the last full copy was made, or 0. There were edits up to there once.
    pub(super) fn last_with_a_copy(&self) -> Result<u64, Fault> {
        let query = "SELECT rowid FROM copies ORDER BY after_id DESC LIMIT 1";
        let mut query = self.prepare(query)?;
        let key = query.query_row([], |row| row.get::<_, i64>(0)).optional()?;
        let Some(key) = key.and_then(|key| u64::try_from(key).ok()) else {
            return Ok(0);
        };
        let copies = self.all::<Copy>(key, key)?;
        Ok(copies.first().map_or(0, |copy| copy.after))
    }

    /// Goes on with higher numbers than these.
    pub fn go_on_after(&mut self, reach: Reach) {
        self.newest = self.newest.max(reach.edit);
        self.last_file = self.last_file.max(reach.file);
        self.next_file = self.next_file.max(reach.file + 1);
    }

    /// Closes the file without touching it once more. After a failed flush nobody knows what of it is on
    /// the disk, and moving that from one file into the other could only do harm.
    pub fn abandon(self) {
        let _ = self.set_writing(false);
    }

    /// Puts everything into the one file, onto the disk, and closes it.
    pub fn close(self) -> Result<(), Fault> {
        let done = self.checkpoint();
        if let Err(fault) = done {
            self.abandon();
            return Err(fault);
        }
        self.conn.close().map_err(|(_, error)| error)?;
        Ok(())
    }

    fn checkpoint(&self) -> Result<(), Fault> {
        let query = "PRAGMA wal_checkpoint(TRUNCATE)";
        let busy: i64 = self.conn().query_row(query, [], |row| row.get(0))?;
        if busy != 0 {
            return Err(Fault::Disk("The history is busy.".to_owned()));
        }
        Ok(())
    }

    /// Does several writes as one: all of them are there afterwards, or none. That goes for a panic too.
    pub fn at_once<T>(
        &mut self,
        work: impl FnOnce(&mut Self) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        if !self.is_alone() {
            // SQLite would refuse it too, and that would look like trouble with the disk.
            return Err(Fault::Misuse("Several writes are held together already."));
        }
        self.conn().execute_batch("BEGIN IMMEDIATE")?;
        let (newest, lost) = (self.newest, self.lost.clone());
        let lost_copies = Arc::clone(&self.lost_copies);
        let files = (self.last_file, self.next_file);
        let done = catch_unwind(AssertUnwindSafe(|| work(self)));
        let done = done.map(|done| {
            done.and_then(|done| {
                self.conn().execute_batch("COMMIT")?;
                Ok(done)
            })
        });
        if !matches!(done, Ok(Ok(_))) {
            // After some faults SQLite has rolled back by itself, and then this only says so.
            let _ = self.conn().execute_batch("ROLLBACK");
            (self.newest, self.lost) = (newest, lost);
            self.lost_copies = lost_copies;
            (self.last_file, self.next_file) = files;
            self.begins.take();
            self.frames.clear();
        }
        done.unwrap_or_else(|panic| resume_unwind(panic))
    }

    /// What the file says about itself.
    pub fn meta(&self, key: &str) -> Result<Option<String>, Fault> {
        let query = "SELECT key, value, crc FROM meta NOT INDEXED WHERE key = ?1";
        let mut query = self.conn().prepare_cached(query)?;
        self.patience.is_short();
        let found = query.query_row([key], Meta::read).optional();
        self.patience.begins_anew();
        let found = found?;
        found
            .map(|meta| meta.ok_or_else(damaged_row::<Meta>))
            .transpose()
            .map(|meta| meta.map(|meta| meta.value))
    }

    /// The ID of the project, or nothing.
    pub fn project(&self) -> Result<String, Fault> {
        Ok(self.meta(about::PROJECT)?.unwrap_or_default())
    }

    pub fn set_project(&mut self, project: &str) -> Result<(), Fault> {
        self.set_meta(about::PROJECT, project)
    }

    pub(super) fn set_meta(&mut self, key: &str, value: &str) -> Result<(), Fault> {
        if self.is_alone() {
            return self.at_once(|database| database.set_meta(key, value));
        }
        self.remove_meta(key)?;
        self.insert(&Meta {
            key: key.to_owned(),
            value: value.to_owned(),
        })
    }

    pub(super) fn remove_meta(&self, key: &str) -> Result<(), Fault> {
        self.run("DELETE FROM meta WHERE key = ?1", [key])
    }

    /// The number of the first edit after those that are still to be taken over from an earlier file.
    /// `None` when that is done, and 0 when only the end of it is left to do.
    pub fn takes_over(&self) -> Result<Option<u64>, Fault> {
        // Behind the highest edit that there can be stands none any more.
        self.number_up_to(about::TAKES_OVER, HIGHEST + 1)
    }

    /// The number of the first file that was begun after something was erased. All files with lower numbers
    /// are still to be removed. `None` when that is done.
    pub(super) fn clears(&self) -> Result<Option<u64>, Fault> {
        let first = self.number_in(about::CLEARS)?;
        if first.is_some_and(|first| first > u64::from(self.number)) {
            // This file would have to go as well.
            return Err(damaged(SENSELESS));
        }
        Ok(first)
    }

    /// The number of the first edit that has to be there. Those before it were erased.
    pub(super) fn first(&self) -> Result<u64, Fault> {
        Ok(self.number_in(about::FIRST)?.unwrap_or(1).max(1))
    }

    pub(super) fn number_in(&self, key: &str) -> Result<Option<u64>, Fault> {
        self.number_up_to(key, HIGHEST)
    }

    fn number_up_to(&self, key: &str, highest: u64) -> Result<Option<u64>, Fault> {
        let number = self.meta(key)?.map(|number| number.parse::<u64>());
        let number = number.map(|number| number.ok().filter(|n| *n <= highest));
        number
            .map(|number| number.ok_or_else(|| damaged(SENSELESS)))
            .transpose()
    }

    /// A list of numbers that the file has about itself.
    pub(super) fn numbers_in(&self, key: &str) -> Result<Numbers, Fault> {
        let numbers = self.meta(key)?.map(|text| text.parse());
        let numbers = numbers.transpose().map_err(|_| damaged(SENSELESS))?;
        Ok(numbers.unwrap_or_default())
    }

    pub(super) fn add_numbers(&mut self, key: &str, new: &Numbers) -> Result<(), Fault> {
        let known = self.numbers_in(key)?;
        let mut all = known.clone();
        all.add_all(new);
        if all == known {
            return Ok(());
        }
        self.set_meta(key, &all.to_string())
    }

    /// The edits that are missing for good.
    pub fn lost(&self) -> &Numbers {
        &self.lost
    }

    /// Writes down that edits are missing for good. Any other number that is missing means damage.
    pub fn add_lost(&mut self, lost: &Numbers) -> Result<(), Fault> {
        if lost.is_empty() {
            return Ok(());
        }
        let mut all = self.lost.clone();
        all.add_all(lost);
        self.set_meta(about::LOST, &all.to_string())?;
        self.newest = self.newest.max(all.last().unwrap_or(0));
        self.lost = all;
        Ok(())
    }

    /// The points and full copies that are missing for good.
    pub(super) fn lost_copies(&self) -> &LostCopies {
        &self.lost_copies
    }

    /// The same as the file says it now.
    pub(super) fn read_lost_copies(&self) -> Result<LostCopies, Fault> {
        let lost = self.meta(about::LOST_COPIES)?;
        let lost = lost.map(|text| LostCopies::from_text(&text));
        let lost = lost.map(|lost| lost.ok_or_else(|| damaged(SENSELESS)));
        Ok(lost.transpose()?.unwrap_or_default())
    }

    /// Writes down that points or full copies are missing for good.
    pub(super) fn add_lost_copies(&mut self, new: &LostCopies) -> Result<(), Fault> {
        if new.without(&self.lost_copies).is_empty() {
            return Ok(());
        }
        let mut all = LostCopies::clone(&self.lost_copies);
        all.add_all(new);
        self.set_meta(about::LOST_COPIES, &all.to_text())?;
        self.lost_copies = Arc::new(all);
        Ok(())
    }

    /// The last point up to an edit where the history begins anew, or 0. What is before it says nothing about what comes
    /// after it. That goes for a point that is damaged or known to be gone too, because its number is all that is needed.
    pub(super) fn begins(&self, to: u64) -> Result<u64, Fault> {
        let starts = &self.lost_copies.starts;
        let gone = starts.last_in_both(starts, to).unwrap_or(0);
        Ok(self.last_that_starts(to)?.max(gone))
    }

    fn last_that_starts(&self, to: u64) -> Result<u64, Fault> {
        let (known, known_to) = self.begins.get();
        if (known..=known_to).contains(&to) {
            return Ok(known);
        }
        // There can be many points. Nearly always this is asked for the last one, or for one after the other.
        let (known, after) = if to > known_to {
            (known, known_to)
        } else {
            (0, 0)
        };
        let query = "SELECT after_id FROM points
                     WHERE after_id BETWEEN ?1 AND ?2 AND starts <> 0 ORDER BY after_id DESC LIMIT 1";
        let mut query = self.prepare(query)?;
        let found = query.query_row([number_to_find(after), number_to_find(to)], |row| {
            row.get::<_, i64>(0)
        });
        let found = found
            .optional()?
            .map(|found| u64::try_from(found).unwrap_or(0));
        let begins = found.unwrap_or(known).min(to);
        self.begins.set((begins, to));
        Ok(begins)
    }

    pub(super) fn insert<T: Kept>(&self, row: &T) -> Result<(), Fault> {
        row.insert(self.conn())
    }

    /// As [`Database::insert`], for a point.
    pub(super) fn insert_point(&self, point: &PointRow) -> Result<(), Fault> {
        if point.after <= self.begins.get().1 {
            self.begins.take();
        }
        self.insert(point)
    }

    /// Writes a record. When this returns, a crash of the app does not lose it any more, and after the next flush a
    /// power cut does not either. The records of one edit belong together: they are written with
    /// [`Database::at_once`].
    pub fn append(&mut self, stored: &Stored) -> Result<(), Fault> {
        let row = stored.to_row();
        self.append_row(&row.ok_or(Fault::Misuse("No session makes such a record."))?)
    }

    /// As [`Database::append`], for an edit that another thread has already written as JSON.
    pub fn append_row(&mut self, row: &Row) -> Result<(), Fault> {
        if row.id != self.newest + 1 {
            return Err(Fault::Misuse("Edits have numbers that follow each other."));
        }
        self.insert_edit(row)?;
        self.newest = row.id;
        Ok(())
    }

    /// Puts in a record, wherever its number is. SQLite takes no value of more than a gigabyte, and something that is
    /// replaced everywhere in a very long script can be more than that as JSON. So a large record becomes a pack of its own
    /// at once, and not only when the session is closed. Packed it is a tenth of that.
    pub(super) fn insert_edit(&self, row: &Row) -> Result<(), Fault> {
        if row.size() > PACK_BYTES
            && let Some(pack) = pack_up(std::slice::from_ref(row))?
        {
            return self.insert(&pack);
        }
        self.insert(row)
    }

    /// Goes through the rows of a table whose keys are in a range. A row that is not what was written
    /// comes as `None`. It ends when `each` says so.
    pub(super) fn walk<T: Kept>(
        &self,
        from: u64,
        to: u64,
        mut each: impl FnMut(u64, Option<T>) -> bool,
    ) -> Result<(), Fault> {
        if self.gone.contains(&T::TABLE) {
            return Ok(());
        }
        let (table, columns, key) = (T::TABLE, T::COLUMNS, T::KEY);
        let mut query = self.conn().prepare_cached(&format!(
            "SELECT {columns}, {key} FROM {table} WHERE {key} BETWEEN ?1 AND ?2 ORDER BY {key}"
        ))?;
        let last = query.column_count() - 1;
        let mut rows = query.query([number_to_find(from), number_to_find(to)])?;
        let mut next = from;
        while let Some(row) = rows.next()? {
            self.patience.begins_anew();
            let number = in_order(row, last, &mut next)?;
            if !each(number, T::read(row)?) {
                break;
            }
        }
        Ok(())
    }

    /// The row with a key, if it can be read.
    pub(super) fn readable<T: Kept>(&self, key: u64) -> Result<Option<T>, Fault> {
        let mut found = None;
        let walked = self.walk::<T>(key, key, |_, row| {
            found = row;
            false
        });
        forgive_damage(walked)?;
        Ok(found)
    }

    /// The key of the first row in a range, whatever else can be read of it.
    fn first_key<T: Kept>(&self, from: u64, to: u64) -> Result<Option<u64>, Fault> {
        let (table, key) = (T::TABLE, T::KEY);
        let mut query = self.conn().prepare_cached(&format!(
            "SELECT {key} FROM {table} WHERE {key} BETWEEN ?1 AND ?2 ORDER BY {key} LIMIT 1"
        ))?;
        let mut rows = query.query([number_to_find(from), number_to_find(to)])?;
        let row = rows.next()?;
        row.map(|row| in_order(row, 0, &mut { from })).transpose()
    }

    /// As [`Database::walk`], but goes on behind everything that cannot be read, and says whether there was
    /// such a thing.
    pub(super) fn walk_rest<T: Kept>(
        &self,
        from: u64,
        to: u64,
        mut each: impl FnMut(u64, Option<T>),
    ) -> Result<bool, Fault> {
        let mut is_whole = true;
        let first_key = |from| self.first_key::<T>(from, to);
        let walked = behind_damage(from, to, first_key, |from, last| {
            self.walk(from, to, |key, row| {
                is_whole &= row.is_some();
                *last = Some(key);
                each(key, row);
                true
            })
        })?;
        Ok(walked && is_whole)
    }

    /// The key and one other number of every row, as far as they can be read. The rows are not looked at,
    /// so this is quick, and the numbers may be damaged. Also says whether no part of the table is
    /// unreadable.
    pub(super) fn keys<T: Kept>(&self, column: &str) -> Result<(Keys, bool), Fault> {
        if self.gone.contains(&T::TABLE) {
            return Ok((vec![], false));
        }
        let (table, key) = (T::TABLE, T::KEY);
        let mut query = self.conn().prepare(&format!(
            "SELECT {key}, {column} FROM {table} WHERE {key} BETWEEN ?1 AND ?2 ORDER BY {key}"
        ))?;
        let mut keys = vec![];
        let first_key = |from| self.first_key::<T>(from, u64::MAX);
        let is_whole = behind_damage(0, u64::MAX, first_key, |from, last| {
            let mut rows = query.query([number_to_find(from), i64::MAX])?;
            let mut next = from;
            while let Some(row) = rows.next()? {
                self.patience.begins_anew();
                let key = in_order(row, 0, &mut next)?;
                *last = Some(key);
                let other = row.get::<_, i64>(1).ok();
                keys.push((key, other.and_then(|n| u64::try_from(n).ok()).unwrap_or(0)));
            }
            Ok(())
        })?;
        Ok((keys, is_whole))
    }

    /// The key of the first row of a table up to a number that is whole.
    pub(super) fn first_whole<T: Kept>(&self, to: u64) -> Result<Option<u64>, Fault> {
        let mut first = None;
        let first_key = |from| self.first_key::<T>(from, to);
        behind_damage(0, to, first_key, |from, last| {
            self.walk::<T>(from, to, |key, row| {
                *last = Some(key);
                first = row.map(|_| key);
                first.is_none()
            })
        })?;
        Ok(first)
    }

    /// The key of the last row of a table that is whole, and how many damaged ones stand behind it. What
    /// those say of themselves is not to be believed, but each of them was one once.
    pub(super) fn last_whole<T: Kept>(&self) -> Result<(Option<u64>, u64), Fault> {
        let mut damaged = 0;
        for (key, _) in self.keys::<T>(T::KEY)?.0.into_iter().rev() {
            let mut is_whole = false;
            let walked = self.walk::<T>(key, key, |_, row| {
                is_whole = row.is_some();
                false
            });
            forgive_damage(walked)?;
            if is_whole {
                return Ok((Some(key), damaged));
            }
            damaged += 1;
        }
        Ok((None, damaged))
    }

    /// What the index of the full copies knows of each row, as far as it can be read: the document, and the edit
    /// before the copy. Both stand there a second time, so they are right even if the row is damaged.
    pub(super) fn indexed_copies(&self) -> Result<HashMap<u64, (String, u64)>, Fault> {
        let mut known = HashMap::new();
        if self.gone.contains(&Copy::TABLE) {
            return Ok(known);
        }
        let walked = (|| {
            let mut query = self.conn().prepare(
                "SELECT rowid, part, after_id FROM copies INDEXED BY sqlite_autoindex_copies_1
                 ORDER BY part, after_id",
            )?;
            let mut rows = query.query([])?;
            let mut before = None;
            while let Some(row) = rows.next()? {
                self.patience.begins_anew();
                let number =
                    |column| Ok::<_, Fault>(u64::try_from(row.get::<_, i64>(column)?).ok());
                let part: String = row.get(1)?;
                if let (Some(key), Some(after)) = (number(0)?, number(2)?) {
                    let now = Some((part.clone(), after, key));
                    // Damaged pages can give the same entries again and again.
                    if now <= before {
                        return Err(damaged("Rows do not stand in their order."));
                    }
                    before = now;
                    known.insert(key, (part, after));
                }
            }
            Ok(())
        })();
        forgive_damage(walked)?;
        Ok(known)
    }

    /// Whether an edit, a point or a copy was ever written here.
    pub(super) fn has_anything(&self) -> Result<bool, Fault> {
        self.asks(
            "SELECT EXISTS(SELECT 1 FROM points) OR EXISTS(SELECT 1 FROM records)
                 OR EXISTS(SELECT 1 FROM packs) OR EXISTS(SELECT 1 FROM copies)",
            [],
        )
    }

    /// The row of an edit with a number, packed or not.
    pub(super) fn edit(&self, number: u64) -> Result<Option<Row>, Fault> {
        let mut rows = self.all::<Row>(number, number)?;
        for (first, _) in self.packs_with(number, number)? {
            for pack in self.all::<Pack>(first, first)? {
                rows.extend(pack.rows()?);
            }
        }
        Ok(rows.into_iter().find(|row| row.id == number))
    }

    /// The edits in a range that are here, packed or not.
    pub(super) fn present(&self, from: u64, to: u64) -> Result<Numbers, Fault> {
        let mut present = Numbers::default();
        for (first, last) in self.packs_with(from, to)? {
            present.add(first, last);
        }
        let query = "SELECT id FROM records WHERE id BETWEEN ?1 AND ?2 ORDER BY id";
        let mut query = self.conn().prepare_cached(query)?;
        let mut rows = query.query([number_to_find(from), number_to_find(to)])?;
        let mut next = from;
        while let Some(row) = rows.next()? {
            self.patience.begins_anew();
            let id = in_order(row, 0, &mut next)?;
            present.add(id, id);
        }
        Ok(present)
    }

    /// The first edit after one that is here, packed or not.
    pub(super) fn next_present(&self, after: u64) -> Result<Option<u64>, Fault> {
        let mut next = None;
        for query in [
            "SELECT id FROM records WHERE id > ?1 ORDER BY id LIMIT 1",
            "SELECT first_id FROM packs WHERE first_id > ?1 ORDER BY first_id LIMIT 1",
        ] {
            let mut query = self.prepare(query)?;
            let id = query.query_row([number_to_find(after)], |row| row.get::<_, i64>(0));
            next = next.into_iter().chain(id.optional()?).min();
        }
        let number = |next| u64::try_from(next).map_err(|_| damaged("A number is negative."));
        next.map(number).transpose()
    }

    /// Takes the place of every row about sessions.
    pub(super) fn set_sessions(&self, sessions: &[Sitting]) -> Result<(), Fault> {
        self.conn().execute_batch("DELETE FROM sessions")?;
        sessions.iter().try_for_each(|sitting| self.insert(sitting))
    }

    /// The numbers of the newest rows after others have been put in, and nothing remembered of before.
    pub(super) fn look_again(&mut self) -> Result<(), Fault> {
        self.last_file = self.last::<FileRow>("id")?.map_or(0, |row| row.id);
        self.next_file = self.next_file.max(self.last_file + 1);
        self.frames.clear();
        Ok(())
    }

    /// The rows with keys in a range. One that is damaged is a fault.
    pub(super) fn all<T: Kept>(&self, from: u64, to: u64) -> Result<Vec<T>, Fault> {
        let (mut all, mut is_whole) = (vec![], true);
        self.walk(from, to, |_, row| {
            is_whole = row.is_some();
            all.extend(row);
            is_whole
        })?;
        is_whole.then_some(all).ok_or_else(damaged_row::<T>)
    }

    /// The first and last edits of the packs that hold any of these edits.
    pub(super) fn packs_with(&self, from: u64, to: u64) -> Result<Vec<(u64, u64)>, Fault> {
        let mut query = self.conn().prepare_cached(
            "SELECT first_id, last_id FROM packs WHERE first_id <= ?2 AND last_id >= ?1
             ORDER BY first_id",
        )?;
        let packs = query.query_map([number_to_find(from), number_to_find(to)], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
        })?;
        packs
            .map(|pack| {
                let (first, last) = pack?;
                let number = |n| u64::try_from(n).map_err(|_| damaged("A number is negative."));
                Ok((number(first)?, number(last)?))
            })
            .collect()
    }

    /// Every edit there is, in order. For tests and tools: it holds all of it in memory.
    pub fn all_rows(&self) -> Result<Vec<Row>, Fault> {
        let mut rows = vec![];
        for pack in self.all::<Pack>(0, u64::MAX)? {
            rows.extend(pack.rows()?);
        }
        rows.extend(self.all::<Row>(0, u64::MAX)?);
        rows.sort_unstable_by_key(|row| row.id);
        Ok(rows)
    }

    /// Gives the stretch about as many more edits as asked for, and says whether there are more. Damage
    /// leaves something out, and [`Stretch::read`] says where.
    pub fn fetch(&self, stretch: &mut Stretch, most: u64) -> Result<bool, Fault> {
        let Some((from, mut to)) = stretch.next(most) else {
            return Ok(false);
        };
        match self.packs_with(from, to) {
            Ok(packs) => {
                for (first, last) in packs {
                    // A pack is taken whole. The next edits are those after it.
                    to = to.max(last.min(stretch.to()));
                    let taken = self.walk::<Pack>(first, first, |_, pack| {
                        if let Some(pack) = pack {
                            stretch.add_pack(pack);
                        }
                        false
                    });
                    forgive_damage(taken)?;
                    if !stretch.has_pack(first) {
                        stretch.add_damaged(self.rest_of_pack(first)?);
                    }
                }
            }
            damaged => {
                forgive_damage(damaged.map(|_| ()))?;
                stretch.add_damaged(vec![]);
            }
        }
        let mut is_whole = true;
        let taken = self.walk::<Row>(from, to, |_, row| {
            is_whole &= row.is_some();
            if let Some(row) = row {
                stretch.add_row(row);
            }
            true
        });
        if !is_whole || taken.is_err() {
            stretch.add_damaged(vec![]);
        }
        forgive_damage(taken)?;
        Ok(stretch.fetched_up_to(to))
    }

    /// The edits of a damaged pack that can still be read.
    pub(super) fn rest_of_pack(&self, first: u64) -> Result<Vec<Row>, Fault> {
        let query = "SELECT data FROM packs WHERE first_id = ?1";
        let data = self
            .conn()
            .query_row(query, [number_to_find(first)], |row| {
                row.get::<_, Vec<u8>>(0)
            });
        match data {
            Ok(data) => Ok(unpack_rest(&data)),
            Err(error) => {
                let nothing = matches!(
                    error,
                    rusqlite::Error::InvalidColumnType(..) | rusqlite::Error::QueryReturnedNoRows
                );
                if nothing {
                    return Ok(vec![]);
                }
                forgive_damage(Err(error.into()))?;
                Ok(unpack_rest(&self.start_of_pack(first)?))
            }
        }
    }

    /// What a pack holds, up to the first page of it that cannot be read. A query gives back all of it or
    /// nothing.
    fn start_of_pack(&self, first: u64) -> Result<Vec<u8>, Fault> {
        let mut data = vec![];
        let blob = self
            .conn()
            .blob_open(MAIN_DB, Pack::TABLE, "data", number_to_find(first), true);
        let blob = match blob {
            Ok(blob) => blob,
            Err(error) => return forgive_damage(Err(error.into())).map(|()| data),
        };
        // Its pages can lead to each other in a circle.
        let most = usize::try_from(size_of(&self.path)).unwrap_or(usize::MAX);
        let mut part = [0; 1_024];
        let mut step = part.len();
        while step > 0 && data.len() < most {
            match blob.read_at(&mut part[..step], data.len()) {
                Ok(0) => break,
                Ok(count) => data.extend_from_slice(&part[..count]),
                Err(error) => {
                    forgive_damage(Err(error.into()))?;
                    step /= 2;
                }
            }
        }
        Ok(data)
    }

    /// The number of the last edit that is packed.
    pub fn packed(&self) -> Result<u64, Fault> {
        Ok(self.last::<Pack>("first_id")?.map_or(0, |pack| pack.last))
    }

    /// Packs edits of sessions that are closed: the oldest ones that still lie there one by one, `most`
    /// at a time. Says whether it found any. A thousand take a few milliseconds.
    pub fn pack_some(&mut self, open: &[SessionId], most: u64) -> Result<bool, Fault> {
        let mut rows: Vec<Row> = vec![];
        let (mut is_whole, mut size) = (true, 0);
        let open: Vec<String> = open.iter().map(SessionId::to_string).collect();
        self.walk::<Row>(0, u64::MAX, |_, row| {
            is_whole = row.is_some();
            let Some(row) = row else {
                return false;
            };
            size += row.size();
            let belongs = match rows.last() {
                None => !open.contains(&row.session),
                Some(last) => {
                    let follows = last.id + 1 == row.id && last.session == row.session;
                    follows && size <= PACK_BYTES
                }
            };
            if belongs {
                rows.push(row);
            }
            belongs && (rows.len() as u64) < most
        })?;
        if !is_whole {
            return Err(damaged_row::<Row>());
        }
        let Some(packed) = pack_up(&rows)? else {
            return Ok(false);
        };
        self.at_once(|database| {
            database.insert(&packed)?;
            database.conn().execute(
                "DELETE FROM records WHERE id BETWEEN ?1 AND ?2",
                [number_out(packed.first)?, number_out(packed.last)?],
            )?;
            Ok(true)
        })
    }

    /// Remembers a script file and gives the number of the row. The frame always has to come along. It is
    /// left out here when it has not changed.
    pub fn add_file(&mut self, file: &KnownFile) -> Result<u64, Fault> {
        let id = self.next_file;
        let mut row = FileRow {
            id,
            file: file.clone(),
        };
        let (Some(part), Some(frame)) = (file.part, &file.frame) else {
            return Err(Fault::Misuse(
                "A file comes with its document and its frame.",
            ));
        };
        let frame = unpack_frame(frame)?;
        if !self.frames.contains_key(&part) {
            // What cannot be read is written again.
            if let Ok(Some(known)) = self.frame_of(part, id - 1) {
                self.frames.insert(part, known);
            }
        }
        let known = self.frames.get(&part);
        if known.is_some_and(|(known, at)| *known == frame && id - at < FRAME_AGAIN) {
            row.file.frame = None;
        }
        self.insert(&row)?;
        if row.file.frame.is_some() {
            self.frames.insert(part, (frame, id));
        }
        self.last_file = id;
        self.next_file = id + 1;
        Ok(id)
    }

    /// What surrounds the script in the files of a document, as of the row with this number, and the row
    /// that says so. `None` if that was erased or never known. If a row in between is damaged or missing,
    /// it might have said something else, and that is a fault.
    pub fn frame_of(&self, part: PartId, id: u64) -> Result<Option<(Frame, u64)>, Fault> {
        let query = format!(
            "SELECT {} FROM files WHERE id <= ?1 ORDER BY id DESC",
            FileRow::COLUMNS
        );
        let mut query = self.conn().prepare_cached(&query)?;
        let mut found = query.query([number_to_find(id)])?;
        let mut next = id;
        while let Some(row) = found.next()? {
            let row = FileRow::read(row)?.ok_or_else(damaged_row::<FileRow>)?;
            if row.id != next {
                return Err(damaged("A row about a script file is missing."));
            }
            next = row.id.saturating_sub(1);
            if let Some(frame) = row.file.frame.filter(|_| row.file.part == Some(part)) {
                return Ok(Some((unpack_frame(&frame)?, row.id)));
            }
        }
        Ok(None)
    }

    /// The script in a known file, or what leads to it. `None` if it was erased.
    pub fn script_in(&self, file: &KnownFile) -> Result<Option<Script>, Fault> {
        let Some(part) = file.part else {
            return Ok(None);
        };
        let Some(script) = &file.script else {
            let stretch = self.stretch(file.after, None)?;
            let stretch = stretch.filter(|_| file.after <= self.newest);
            return Ok(stretch.map(|stretch| Script::At(Box::new(stretch))));
        };
        let script = unpack_copy(script)?;
        if script.part() != part {
            return Err(damaged("A file holds another document than it says."));
        }
        Ok(Some(Script::Own(Box::new(script))))
    }

    /// As [`Database::add_file`], with a number that the row was given before. If it is there already,
    /// only its state changes.
    pub fn put_file(&mut self, id: u64, file: &KnownFile) -> Result<(), Fault> {
        if id >= self.next_file {
            self.next_file = id;
            return self.add_file(file).map(|_| ());
        }
        match self.all::<FileRow>(id, id)?.pop() {
            Some(row) => self.set_state(row, file.state),
            None => self.insert(&FileRow {
                id,
                file: file.clone(),
            }),
        }
    }

    /// Turns a save that was started into one that is finished. Says whether there was such a save.
    pub fn finish_file(&mut self, id: u64) -> Result<bool, Fault> {
        let row = self.all::<FileRow>(id, id)?.pop();
        let started = row.filter(|row| row.file.state == FileState::Started);
        let done = started.map(|row| self.set_state(row, FileState::Finished));
        Ok(done.transpose()?.is_some())
    }

    fn set_state(&self, mut row: FileRow, state: FileState) -> Result<(), Fault> {
        row.file.state = state;
        self.conn().execute(
            "UPDATE files SET state = ?2, crc = ?3 WHERE id = ?1",
            params![number_out(row.id)?, state.name(), row.checksum()],
        )?;
        Ok(())
    }

    pub fn file(&self, id: u64) -> Result<Option<KnownFile>, Fault> {
        Ok(self.all::<FileRow>(id, id)?.pop().map(|row| row.file))
    }

    /// Every file with this hash, the newest first.
    pub fn files_with_hash(&self, sha256: &[u8; 32]) -> Result<Vec<FileRow>, Fault> {
        self.files("WHERE sha256 = ?1 ORDER BY id DESC", params![sha256])
    }

    /// The files of a document from the newest down, `most` at a time, starting below a row.
    pub fn files_of(
        &self,
        part: PartId,
        below: Option<u64>,
        most: u32,
    ) -> Result<Vec<FileRow>, Fault> {
        self.files(
            "WHERE part = ?1 AND id < ?2 ORDER BY id DESC LIMIT ?3",
            params![
                part.to_string(),
                below.map_or(i64::MAX, number_to_find),
                most
            ],
        )
    }

    fn files(&self, which: &str, values: &[&dyn ToSql]) -> Result<Vec<FileRow>, Fault> {
        let query = format!("SELECT {} FROM files {which}", FileRow::COLUMNS);
        let mut query = self.conn().prepare_cached(&query)?;
        let files = query.query_map(values, FileRow::read)?;
        files
            .map(|file| file?.ok_or_else(damaged_row::<FileRow>))
            .collect()
    }

    /// Writes down that a session has begun.
    pub fn open_session(&self, sitting: &Sitting) -> Result<(), Fault> {
        self.insert(sitting)
    }

    /// Writes down that a session has ended. Says whether it was known and open.
    pub fn close_session(&self, session: SessionId, at_ms: i64) -> Result<bool, Fault> {
        let known = self.sessions()?;
        let known = known.into_iter().find(|known| known.session == session);
        let Some(mut sitting) = known.filter(|known| known.closed_ms.is_none()) else {
            return Ok(false);
        };
        sitting.closed_ms = Some(at_ms);
        self.conn().execute(
            "UPDATE sessions SET closed_ms = ?2, crc = ?3 WHERE session = ?1",
            params![session.to_string(), at_ms, sitting.checksum()],
        )?;
        Ok(true)
    }

    /// Whether the app ended in a crash the last time it was used: the last session was not closed, or not
    /// the one of the last edit.
    pub fn ended_in_crash(&self) -> Result<bool, Fault> {
        let sessions = self.sessions()?;
        let is_open = |sitting: &Sitting| sitting.closed_ms.is_none();
        let row = self.last::<Row>("id")?.map(|row| (row.id, row.session));
        // A very large one is packed while the session is open.
        let pack = self.last::<Pack>("first_id")?;
        let last_edit = row.max(pack.map(|pack| (pack.last, pack.session)));
        let last_edit = last_edit.map(|(_, session)| session);
        let is_last = |s: &&Sitting| Some(s.session.to_string()) == last_edit;
        Ok(sessions.last().is_some_and(is_open)
            || sessions.iter().find(is_last).is_some_and(is_open))
    }

    /// Every session, in the order in which they began.
    pub fn sessions(&self) -> Result<Vec<Sitting>, Fault> {
        self.all(0, u64::MAX)
    }

    /// Runs one long piece of work in SQLite that ends as soon as something more urgent comes up. Then
    /// nothing has changed, and it ends with [`Fault::Interrupted`].
    fn giving_way(&mut self, hurry: &Arc<AtomicBool>, work: &str, values: &[&dyn ToSql]) -> Work {
        let (asked, patience) = (Arc::clone(hurry), Arc::clone(&self.patience));
        let asked = move || asked.load(Ordering::Relaxed) || patience.is_over();
        self.patience.measures(&self.path);
        self.conn.progress_handler(STEPS as i32, Some(asked))?;
        let said = self
            .conn()
            .query_row(work, values, |row| row.get::<_, String>(0));
        be_patient(&mut self.conn, &self.patience)?;
        match said.optional() {
            Err(error) if hurry.load(Ordering::Relaxed) && is_interrupted(&error) => {
                Err(Fault::Interrupted)
            }
            said => Ok(said?),
        }
    }

    /// Looks through the structure of the whole file. This can take seconds, but it gives way.
    pub fn check_structure(&mut self, hurry: &Arc<AtomicBool>) -> Result<(), Fault> {
        match self.giving_way(hurry, "PRAGMA integrity_check(1)", &[])? {
            Some(said) if said != "ok" => Err(Fault::Damaged(said)),
            _ => Ok(()),
        }
    }

    /// Writes all of it into a new file. This can take a second, but it gives way.
    pub fn copy_into(&mut self, path: &Path, hurry: &Arc<AtomicBool>) -> Result<(), Fault> {
        #[cfg(unix)]
        let name = {
            use std::os::unix::ffi::OsStrExt;
            rusqlite::types::ValueRef::Text(path.as_os_str().as_bytes())
        };
        #[cfg(not(unix))]
        let name = path.to_str().ok_or(Fault::Misuse("The path is no text."))?;
        self.giving_way(hurry, "VACUUM INTO ?1", &[&name])?;
        Ok(())
    }
}

/// Reads a range of rows, and after each fault goes on behind the last good one. Says whether there was no
/// damage. `first_key` finds the first row from a number on, which may be a damaged one.
fn behind_damage(
    from: u64,
    to: u64,
    first_key: impl Fn(u64) -> Result<Option<u64>, Fault>,
    mut read: impl FnMut(u64, &mut Option<u64>) -> Result<(), Fault>,
) -> Result<bool, Fault> {
    let to = to.min(i64::MAX as u64);
    let (mut next, mut is_whole) = (from, true);
    while next <= to {
        let mut last = None;
        match read(next, &mut last) {
            Ok(()) => return Ok(is_whole),
            Err(Fault::Damaged(_)) => is_whole = false,
            Err(other) => return Err(other),
        }
        // Never back again, whatever the damage has made of the numbers.
        next = match last {
            Some(last) => last.max(next) + 1,
            None => match behind_page(next, to, &first_key)? {
                Some(next) => next,
                None => break,
            },
        };
    }
    Ok(is_whole)
}

/// Where to go on when nothing can be read from a number on: behind the row that stands there, or behind the page
/// on which it would. That hides all of its rows, and nobody says up to where. `None` if nothing else comes.
fn behind_page(
    from: u64,
    to: u64,
    first_key: &impl Fn(u64) -> Result<Option<u64>, Fault>,
) -> Result<Option<u64>, Fault> {
    let is_page_good = |number| match first_key(number) {
        Ok(_) => Ok(true),
        Err(Fault::Damaged(_)) => Ok(false),
        Err(other) => Err(other),
    };
    match first_key(from) {
        Ok(key) => return Ok(key.map(|key| key + 1)),
        Err(Fault::Damaged(_)) => {}
        Err(other) => return Err(other),
    }
    let (mut bad, mut good) = (from, from);
    while bad == good {
        let hidden = bad - from;
        // A good page between two damaged ones is only passed over when it is far narrower than the first.
        let step = if hidden < ONE_BY_ONE { 1 } else { hidden / 8 };
        good = bad.saturating_add(step).min(to);
        if good == bad {
            return Ok(None);
        }
        if !is_page_good(good)? {
            bad = good;
        }
    }
    while good - bad > 1 {
        let middle = bad + (good - bad) / 2;
        if is_page_good(middle)? {
            good = middle;
        } else {
            bad = middle;
        }
    }
    Ok(Some(good))
}

/// The key of the next row, which has to be higher than all before it. Damaged pages can give the same rows
/// again and again.
fn in_order(row: &rusqlite::Row<'_>, column: usize, next: &mut u64) -> Result<u64, Fault> {
    let key: i64 = row.get(column)?;
    let key = u64::try_from(key).ok().filter(|key| key >= next);
    let key = key.ok_or_else(|| damaged("Rows do not stand in their order."))?;
    *next = key + 1;
    Ok(key)
}

type Work = Result<Option<String>, Fault>;

/// One pack of edits that follow each other. `None` if there are none.
pub(super) fn pack_up(rows: &[Row]) -> Result<Option<Pack>, Fault> {
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
        return Ok(None);
    };
    let times = rows.iter().map(|row| row.at_ms);
    let packed = Pack {
        first: first.id,
        last: last.id,
        session: first.session.clone(),
        first_ms: times.clone().min().unwrap_or_default(),
        last_ms: times.max().unwrap_or_default(),
        data: pack(rows)?,
    };
    // The rows go for good, so it is worth looking whether they are really in there.
    if packed.rows()? != rows {
        return Err(Fault::Disk("Packing edits failed.".to_owned()));
    }
    Ok(Some(packed))
}

/// Opens a file of this version of Écrit, without changing anything about it yet.
fn look_into(path: &Path) -> Result<(Connection, Arc<Patience>), Fault> {
    let (conn, patience) = connect(path, To::Use)?;
    let version = version_of(&conn, path)?;
    let app: i64 = conn.query_row("PRAGMA application_id", [], |row| row.get(0))?;
    if version != i64::from(FORMAT) || app != i64::from(APPLICATION) {
        return Err(damaged("This is no history."));
    }
    // A trigger or a view would do what someone else wants whenever a table is used.
    if parts_of(&conn)? != *own_parts()? {
        return Err(damaged(
            "It does not consist of the tables that Écrit makes.",
        ));
    }
    patience.begins_anew();
    Ok((conn, patience))
}

fn parts_of(conn: &Connection) -> Result<Parts, Fault> {
    let mut parts = conn.prepare("SELECT type, name, sql FROM sqlite_schema LIMIT 100")?;
    let parts = parts.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
    let mut parts = parts.collect::<rusqlite::Result<Parts>>()?;
    parts.sort_unstable();
    Ok(parts)
}

/// What a file consists of that was made here.
fn own_parts() -> Result<&'static Parts, Fault> {
    static OWN: OnceLock<Parts> = OnceLock::new();
    if let Some(parts) = OWN.get() {
        return Ok(parts);
    }
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(SCHEMA)?;
    let parts = parts_of(&conn)?;
    Ok(OWN.get_or_init(|| parts))
}

/// Whether a table is one, so that reading it does nothing but read. A view, a virtual table and a column
/// that is worked out on reading can do anything.
fn is_plain_table(conn: &Connection, table: &str) -> Result<bool, Fault> {
    let query = "SELECT count(*) = 1 AND min(type = 'table' AND sql LIKE 'CREATE TABLE %')
                 FROM (SELECT type, sql FROM sqlite_schema WHERE name = ?1 COLLATE NOCASE LIMIT 2)";
    let is_table = conn.query_row(query, [table], |row| row.get::<_, Option<bool>>(0));
    let is_worked_out = "SELECT count(*) FROM pragma_table_xinfo(?1) WHERE hidden != 0";
    let is_table = match is_table {
        Ok(is_table) => is_table.unwrap_or(false),
        Err(error) => return forgive_damage(Err(error.into())).map(|()| false),
    };
    if !is_table {
        return Ok(false);
    }
    match conn.query_row(is_worked_out, [table], |row| row.get::<_, i64>(0)) {
        Ok(count) => Ok(count == 0),
        Err(error) => forgive_damage(Err(error.into())).map(|()| false),
    }
}

/// The version that a file has by its first page. This is what is read first of all, and nothing changes by
/// it. A file of a later version of Écrit is refused.
///
/// That is for good, and the first page has no checksum. So `meta` decides, where what it says is whole.
/// Only when there is nothing to be read there at all, a later version may have changed even that.
fn version_of(conn: &Connection, path: &Path) -> Result<i64, Fault> {
    // SQLite makes an empty `-wal` file if there is none, and takes only that away again.
    let has_wal = std::fs::metadata(wal_of(path)).is_ok_and(|wal| wal.len() > 0);
    keep_wal(conn, has_wal)?;
    let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if !is_plain_table(conn, Meta::TABLE)? {
        // There is nothing that could say more than that number.
        return match version > i64::from(FORMAT) {
            true => Err(Fault::Newer(version)),
            false => Ok(version),
        };
    }
    let query = "SELECT key, value, crc FROM meta NOT INDEXED WHERE key = ?1";
    let said = conn.query_row(query, [about::FORMAT], Meta::read);
    let said = match said.optional().map_err(Fault::from) {
        Ok(meta) => meta.flatten().and_then(|meta| meta.value.parse().ok()),
        Err(Fault::Damaged(_)) => Some(version),
        Err(fault) => return Err(fault),
    };
    match said {
        Some(format) if format > i64::from(FORMAT) => Err(Fault::Newer(format)),
        _ => Ok(version),
    }
}

/// What a file is opened for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum To {
    Create,
    Use,
    /// Nothing is written then.
    LookAt,
}

fn connect(path: &Path, to: To) -> Result<(Connection, Arc<Patience>), Fault> {
    let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    if to == To::Create {
        flags |= OpenFlags::SQLITE_OPEN_CREATE;
    }
    let mut conn = Connection::open_with_flags(path, flags)?;
    if to == To::LookAt {
        // Made for repairing. With it SQLite does not refuse a file that ends too early, and reads it up to
        // there.
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_WRITABLE_SCHEMA, true)?;
    }
    // Another app that is just closing gets a moment. Nobody waits for one that stays.
    conn.busy_timeout(Duration::from_millis(100))?;
    conn.set_prepared_statement_cache_capacity(48);
    let patience = Arc::new(Patience::default());
    patience.measures(path);
    be_patient(&mut conn, &patience)?;
    // First of all, before anything is read: with it there is no `-shm` file, which SQLite would map into
    // memory, and a full disk under such a file ends the process.
    //
    // How much SQLite keeps in memory would otherwise be decided by a number in the file.
    conn.execute_batch(
        "PRAGMA locking_mode=EXCLUSIVE; PRAGMA temp_store=MEMORY; PRAGMA cache_size=-2000;",
    )?;
    Ok((conn, patience))
}

/// How many bytes a file has with its `-wal` file.
fn size_of(path: &Path) -> u64 {
    let size = |path: &Path| std::fs::metadata(path).map_or(0, |file| file.len());
    size(path) + size(&wal_of(path))
}

/// Ends whatever goes round in a circle.
fn be_patient(conn: &mut Connection, patience: &Arc<Patience>) -> Result<(), Fault> {
    let patience = Arc::clone(patience);
    Ok(conn.progress_handler(STEPS as i32, Some(move || patience.is_over()))?)
}

/// The settings for a file that is written to.
fn settle_in(conn: &Connection) -> Result<(), Fault> {
    let mode: String = conn.query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))?;
    if mode != "wal" {
        return Err(Fault::Disk(
            "The disk cannot keep a history safely.".to_owned(),
        ));
    }
    conn.execute_batch(
        "PRAGMA synchronous=NORMAL; PRAGMA fullfsync=ON; PRAGMA checkpoint_fullfsync=ON;
         PRAGMA secure_delete=ON; PRAGMA cell_size_check=ON; PRAGMA trusted_schema=OFF;",
    )?;
    Ok(())
}

/// Whether closing leaves the `-wal` file as it is.
fn keep_wal(conn: &Connection, keep: bool) -> Result<(), Fault> {
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, keep)?;
    Ok(())
}

fn is_interrupted(error: &rusqlite::Error) -> bool {
    error.sqlite_error_code() == Some(ErrorCode::OperationInterrupted)
}

const SENSELESS: &str = "What the file says about itself makes no sense.";

pub(super) fn damaged(what: &str) -> Fault {
    Fault::Damaged(what.to_owned())
}

pub(super) fn damaged_row<T: Kept>() -> Fault {
    Fault::Damaged(format!("A row of the table {} is damaged.", T::TABLE))
}

/// Damage leaves something out. Anything else is still a fault.
pub(super) fn forgive_damage(result: Result<(), Fault>) -> Result<(), Fault> {
    match result {
        Err(Fault::Damaged(_)) => Ok(()),
        other => other,
    }
}

impl From<rusqlite::Error> for Fault {
    fn from(error: rusqlite::Error) -> Self {
        let words = error.to_string();
        // All tables and columns that are asked for were made with the file, and so was its format.
        let is_unknown = [
            "no such table",
            "no such column",
            "no such index",
            "no such rowid",
            "has no column",
            "unsupported file format",
        ];
        if is_unknown.iter().any(|unknown| words.contains(unknown)) || is_other_value(&error) {
            return Self::Damaged(words);
        }
        // The disk cannot read some part of the file. The rest may be good, as after any other damage.
        let extended = error.sqlite_extended_error_code();
        if extended.is_some_and(|code| UNREADABLE.contains(&code)) {
            return Self::Damaged(words);
        }
        match error.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Self::InUse,
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => Self::Damaged(words),
            // Only a file whose pages lead nowhere takes so long. See `Patience`.
            Some(ErrorCode::OperationInterrupted) => damaged("There is no end to it."),
            Some(ErrorCode::DiskFull) => Self::Full,
            _ => Self::Disk(words),
        }
    }
}

impl From<Unreadable> for Fault {
    fn from(unreadable: Unreadable) -> Self {
        match unreadable {
            Unreadable::Newer(format) => Self::Newer(i64::from(format)),
            Unreadable::Damaged(what) => Self::Damaged(what.to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::super::point::{POINTS, Point};
    use super::*;

    /// A sector that the disk cannot read must not keep the rest from being taken over.
    #[test]
    fn what_sqlite_reports_is_told_apart() {
        let fault = |code| Fault::from(rusqlite::Error::SqliteFailure(ffi::Error::new(code), None));
        for code in [
            ffi::SQLITE_CORRUPT,
            ffi::SQLITE_NOTADB,
            ffi::SQLITE_IOERR_READ,
            ffi::SQLITE_IOERR_SHORT_READ,
            ffi::SQLITE_IOERR_DATA,
            ffi::SQLITE_IOERR_CORRUPTFS,
            ffi::SQLITE_INTERRUPT,
        ] {
            assert!(matches!(fault(code), Fault::Damaged(_)), "{code}");
        }
        assert_eq!(fault(ffi::SQLITE_FULL), Fault::Full);
        assert_eq!(fault(ffi::SQLITE_BUSY), Fault::InUse);
        for code in [
            ffi::SQLITE_IOERR_WRITE,
            ffi::SQLITE_IOERR_FSYNC,
            ffi::SQLITE_READONLY,
        ] {
            assert!(matches!(fault(code), Fault::Disk(_)), "{code}");
        }
    }

    /// A folder of a test, which goes with it.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("{name}-{}", std::process::id());
            let path = std::env::temp_dir().join(name);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The row of a point takes the place of another one altogether or not at all, whoever asks for it.
    #[test]
    fn a_point_is_never_gone_while_its_row_is_changed() {
        let folder = Folder::new("ecrit-row");
        let script = ecrit_core::Session::new(vec![]);
        let point = Point::of(script.project(), script.draft(), 0, 0, None).unwrap();
        let path = folder.0.join("history-1.db");
        let mut database = Database::create(&path, 1, "", Made::New, None).unwrap();
        database.put(&point).unwrap();
        let refuses = "CREATE TEMP TRIGGER refuses BEFORE INSERT ON points
                       BEGIN SELECT RAISE(FAIL, 'no'); END";
        database.run(refuses, []).unwrap();
        assert!(database.put_row(&point.row).is_err());
        assert_eq!(database.has_point(0), Ok(true));
    }

    /// Only so many points that say nothing are passed over one after another. Behind more of them it is damage, and
    /// everything is gone through once, not again for every older step.
    #[test]
    fn only_so_many_points_are_passed_over() {
        let folder = Folder::new("ecrit-points");
        let script = ecrit_core::Session::new(vec![]);
        let point = Point::of(script.project(), script.draft(), 0, 0, None).unwrap();
        let path = folder.0.join("history-1.db");
        let mut database = Database::create(&path, 1, "", Made::New, None).unwrap();
        database.put(&point).unwrap();
        for after in 1..=POINTS as u64 {
            let data = vec![];
            let row = PointRow {
                after,
                data,
                ..point.row.clone()
            };
            database.put_row(&row).unwrap();
            let found = database.stretch(after, None);
            if after < POINTS as u64 {
                assert!(matches!(found, Ok(Some(_))), "{after}");
            } else {
                assert!(matches!(found, Err(Fault::Damaged(_))), "{after}");
            }
        }
    }

    fn shortest_row(id: u64) -> Row {
        Row {
            id,
            format: FORMAT,
            session: SessionId::from_u128(1).to_string(),
            seq: id,
            rest: 0,
            at_ms: 0,
            part: PartId::from_u128(1).to_string(),
            base: id,
            origin: "menu".to_owned(),
            step: None,
            open: None,
            edit: "{}".to_owned(),
        }
    }

    /// Pages with rows on them, of which some cannot be read. Each hides all numbers after the page before it.
    struct Pages(Vec<(Vec<u64>, bool)>);

    impl Pages {
        /// The rows from a number on, up to the first page that cannot be read.
        fn read(&self, from: u64, mut each: impl FnMut(u64)) -> Result<(), Fault> {
            let last = self.0.len() - 1;
            let is_before = |(rows, _): &&(Vec<u64>, bool)| rows[rows.len() - 1] < from;
            let first = self.0.iter().take_while(is_before).count().min(last);
            for (rows, is_good) in &self.0[first..] {
                if !is_good {
                    return Err(Fault::Damaged(String::new()));
                }
                rows.iter()
                    .filter(|row| **row >= from)
                    .for_each(|row| each(*row));
            }
            Ok(())
        }

        /// What is found of them, and how often it was asked for something.
        fn found(&self) -> (Vec<u64>, usize) {
            let (mut found, asked) = (vec![], Cell::new(0));
            let first_key = |from| {
                asked.set(asked.get() + 1);
                let mut first = None;
                let read = self.read(from, |row| {
                    first.get_or_insert(row);
                });
                first.map_or(read.map(|()| None), |first| Ok(Some(first)))
            };
            let is_whole = behind_damage(0, u64::MAX, first_key, |from, last| {
                asked.set(asked.get() + 1);
                self.read(from, |row| {
                    *last = Some(row);
                    found.push(row);
                })
            });
            assert_eq!(is_whole, Ok(self.0.iter().all(|(_, is_good)| *is_good)));
            (found, asked.get())
        }
    }

    /// Packs have numbers that are a thousand apart, so a page that leads to many of them hides millions.
    #[test]
    fn every_row_on_a_good_page_is_found_soon() {
        for far in [1, 7, 1_000] {
            // Which of the pages are damaged, and how many rows are on each.
            for (damaged, rows) in [
                (vec![], 10),
                (vec![0], 10),
                (vec![9], 10),
                (vec![4], 400),
                (vec![0, 9], 400),
                (vec![2, 3, 5], 10),
                (vec![1, 3, 5, 7, 9], 300),
                ((0..10).collect(), 10),
            ] {
                let page = |n: u64| {
                    let rows = (n * rows..(n + 1) * rows).map(|row| (row + 1) * far);
                    (rows.collect(), !damaged.contains(&n))
                };
                let pages = Pages((0..10).map(page).collect());
                let good = pages.0.iter().filter(|(_, is_good)| *is_good);
                let good: Vec<u64> = good.flat_map(|(rows, _)| rows.clone()).collect();
                let (found, asked) = pages.found();
                let what = format!("{damaged:?} of {rows} rows, {far} apart");
                assert_eq!(found, good, "{what}");
                assert!(asked <= 1 + 6_000 * damaged.len(), "{what}: {asked}");
            }
        }
    }

    /// The same with a real file, in which a page that leads to many others is gone.
    #[test]
    fn what_comes_after_a_page_full_of_pages_is_found() {
        let folder = Folder::new("ecrit-pages");
        let path = folder.0.join("history-1.db");
        let mut database = Database::create(&path, 1, "", Made::New, None).unwrap();
        let written = database.at_once(|database| {
            let mut rows = (1..=40_000).map(|n| shortest_row(n * 100));
            rows.try_for_each(|row| database.insert(&row))
        });
        written.unwrap();
        database.close().unwrap();
        let good = std::fs::read(&path).unwrap();
        // The kind of a page is in its first byte. One of them leads to the others.
        let pages = 1..good.len() / 4096;
        let above: Vec<usize> = pages.filter(|page| good[page * 4096] == 5).collect();
        assert!(above.len() > 3, "{above:?}");
        let mut unreadable = 0;
        for page in above {
            let mut bad = good.clone();
            bad[page * 4096..(page + 1) * 4096].fill(0);
            std::fs::write(&path, bad).unwrap();
            let database = Database::look_at_remains(&path, 1).unwrap();
            let (keys, is_whole) = database.keys::<Row>("seq").unwrap();
            database.abandon();
            assert!(!is_whole);
            if keys.is_empty() {
                unreadable += 1;
                continue;
            }
            // Only what it leads to is missing, all of that is in one place, and that is far.
            let ends = keys.iter().map(|key| key.0).chain([4_000_100]);
            let gaps = std::iter::once(0)
                .chain(keys.iter().map(|key| key.0))
                .zip(ends);
            let gaps: Vec<u64> = gaps
                .map(|(from, to)| to - from)
                .filter(|gap| *gap > 100)
                .collect();
            assert!(
                gaps.len() == 1 && gaps[0] > 200_000,
                "page {page}: {gaps:?}"
            );
        }
        assert_eq!(unreadable, 1);
    }

    /// SQLite takes no value of more than a gigabyte. Here it takes far less, so that the edit need not be that large.
    #[test]
    fn an_edit_that_is_too_large_for_sqlite_is_written_all_the_same() {
        let folder = Folder::new("ecrit-large-edit");
        let path = folder.0.join("history-1.db");
        let mut database = Database::create(&path, 1, "", Made::New, None).unwrap();
        let length = rusqlite::limits::Limit::SQLITE_LIMIT_LENGTH;
        database.conn().set_limit(length, 10 << 20).unwrap();
        let sitting = |n, closed_ms| Sitting {
            session: SessionId::from_u128(n),
            app: String::new(),
            opened_ms: 0,
            closed_ms,
        };
        database.open_session(&sitting(1, Some(1))).unwrap();
        database.open_session(&sitting(2, None)).unwrap();
        let with = |session, id, text: &str| {
            let at = format!(r#"["{}",0]"#, SessionId::from_u128(10));
            let puts = format!(r#"{{"insert_text":{{"at":{at},"text":"{text}"}}}}"#);
            Row {
                session: SessionId::from_u128(session).to_string(),
                edit: format!(r#"{{"before":{at},"after":{at},"commands":[{puts}]}}"#),
                ..shortest_row(id)
            }
        };
        let rows = [with(1, 1, "It"), with(2, 2, &"turns ".repeat(2 << 20))];
        assert!(database.insert(&rows[1]).is_err());
        for row in &rows {
            database.append_row(row).unwrap();
        }
        assert_eq!(database.all_rows().unwrap(), rows);
        assert_eq!(database.edit(2).unwrap().as_ref(), Some(&rows[1]));
        // The app crashed in the session of that edit, and nothing was written in the next.
        database.open_session(&sitting(3, Some(1))).unwrap();
        assert_eq!(database.ended_in_crash(), Ok(true));

        // What others have packed is taken over in the same way.
        let mut later = Database::create(&folder.0.join("history-2.db"), 2, "", Made::New, None);
        let later = later.as_mut().unwrap();
        later.conn().set_limit(length, 10 << 20).unwrap();
        super::super::take_over::take_missing(later, &rows).unwrap();
        assert_eq!(later.all_rows().unwrap(), rows);

        while database.pack_some(&[], 1_000).unwrap() {}
        let packs = database.packs_with(1, 2).unwrap();
        assert_eq!(packs, [(1, 1), (2, 2)]);
        database.append_row(&with(3, 3, "on.")).unwrap();
        database.close().unwrap();
        let database = Database::open(&path, 1).unwrap();
        assert_eq!(database.newest(), 3);
        assert_eq!(database.all_rows().unwrap()[..2], rows);
        database.close().unwrap();
    }

    /// The more rows there are in so many bytes, the more steps they take. No history has shorter ones than these.
    #[test]
    fn looking_at_every_row_takes_far_fewer_steps_than_allowed() {
        let folder = Folder::new("ecrit-steps");
        let path = folder.0.join("history-1.db");
        for what in ["sessions", "edits"] {
            let mut database = Database::create(&path, 1, "", Made::New, None).unwrap();
            let written = database.at_once(|database| {
                if what == "edits" {
                    let mut rows = (1..=20_000).map(shortest_row);
                    return rows.try_for_each(|row| database.append_row(&row));
                }
                (1..=20_000).try_for_each(|n| {
                    database.open_session(&Sitting {
                        session: SessionId::from_u128(n),
                        app: String::new(),
                        opened_ms: 0,
                        closed_ms: None,
                    })
                })
            });
            written.unwrap();
            let hurry = Arc::default();
            for work in ["check", "copy"] {
                if work == "check" {
                    database.check_structure(&hurry).unwrap();
                } else {
                    database.copy_into(&folder.0.join("copy"), &hurry).unwrap();
                }
                let asked = database.patience.asked.load(Ordering::Relaxed);
                let by_size = database.patience.most.load(Ordering::Relaxed) - ASKS;
                println!("{what}, {work}: {asked} of {by_size}");
                assert!(asked * 5 < by_size, "{what}, {work}: {asked} of {by_size}");
            }
            database.close().unwrap();
            for file in std::fs::read_dir(&folder.0).unwrap() {
                std::fs::remove_file(file.unwrap().path()).unwrap();
            }
        }
    }
}
