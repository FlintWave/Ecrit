// SPDX-License-Identifier: GPL-3.0-or-later
//! One history file. All of this is used by one thread at a time, and none of it by the thread that the
//! writer types on.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ecrit_core::fountain::Frame;
use ecrit_core::{Document, DraftId, SessionId};
use rusqlite::config::DbConfig;
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension, ToSql, ffi, params};

use super::Fault;
use super::folder::{Reach, wal_of};
use super::format::{FORMAT, Row, Stored, Unreadable, pack, pack_copy, unpack_frame, unpack_rest};
use super::numbers::Numbers;
use super::rows::{
    Copy, FileRow, FileState, Kept, KnownFile, Meta, Pack, SCHEMA, Sitting, is_other_value,
    number_out,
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
    pub const LOST: &str = "lost";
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

/// So many numbers in a row are tried behind a damaged page when nobody knows where the numbers end. One
/// page of the tree above the edits leads to a few thousand of them.
const TRIES: u32 = 200_000;

/// Packing stops at this many bytes. A few edits can be very large.
const PACK_BYTES: usize = 8 << 20;

/// An open history file.
#[derive(Debug)]
pub struct Database {
    conn: Connection,
    path: PathBuf,
    number: u32,
    /// The number of the last edit, or of the last full copy or lost edit if that is later.
    newest: u64,
    /// The number of the last row about a script file.
    last_file: u64,
    /// The number that the next one gets. After losses it is higher by more than one, because the app may
    /// still know the numbers of rows that are gone.
    next_file: u64,
    /// The edits that are missing for good.
    lost: Numbers,
    /// The last known frame of each draft, and the row in which it is written.
    frames: HashMap<DraftId, (Frame, u64)>,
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
        let conn = connect(path, true)?;
        settle_in(&conn)?;
        let mut database = Self::with(conn, path, number);
        database.at_once(|database| {
            database.conn.execute_batch(SCHEMA)?;
            database.conn.execute_batch(&format!(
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
        let conn = look_into(path)?;
        settle_in(&conn)?;
        let mut database = Self::with(conn, path, number);
        if let Some(lost) = database.meta(about::LOST)? {
            let lost = lost.parse();
            database.lost = lost.map_err(|_| damaged("The list of lost edits is damaged."))?;
        }
        // The newest of everything is read with its checksum. What follows is built on it.
        let last = [
            database.last::<Row>("id")?.map(|row| row.id),
            database.last::<Pack>("first_id")?.map(|pack| pack.last),
            database.last::<Copy>("after_id")?.map(|copy| copy.after),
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
        let conn = connect(path, false)?;
        version_of(&conn, path)?;
        let mut database = Self::with(conn, path, number);
        for (table, columns) in [
            (Meta::TABLE, Meta::COLUMNS),
            (Sitting::TABLE, Sitting::COLUMNS),
            (FileRow::TABLE, FileRow::COLUMNS),
            (Copy::TABLE, Copy::COLUMNS),
            (Row::TABLE, Row::COLUMNS),
            (Pack::TABLE, Pack::COLUMNS),
        ] {
            let query = format!("SELECT {columns} FROM {table}");
            if database.conn.prepare(&query).is_err() {
                database.gone.push(table);
            }
        }
        Ok(database)
    }

    fn with(conn: Connection, path: &Path, number: u32) -> Self {
        Self {
            conn,
            path: path.to_owned(),
            number,
            newest: 0,
            last_file: 0,
            next_file: 1,
            lost: Numbers::default(),
            frames: HashMap::new(),
            gone: vec![],
        }
    }

    /// Whether closing puts everything into the one file. It is off until the file is known to be good.
    fn set_writing(&self, writing: bool) -> Result<(), Fault> {
        keep_wal(&self.conn, !writing)
    }

    fn last<T: Kept>(&self, by: &str) -> Result<Option<T>, Fault> {
        let (table, columns) = (T::TABLE, T::COLUMNS);
        let query = format!("SELECT {columns} FROM {table} ORDER BY {by} DESC LIMIT 1");
        let row = self.conn.query_row(&query, [], T::read).optional()?;
        row.map(|row| row.ok_or_else(damaged_row::<T>)).transpose()
    }

    /// Whether all tables of a file that was opened with [`Database::look_at_remains`] are there.
    pub(super) fn has_all_tables(&self) -> bool {
        self.gone.is_empty()
    }

    pub fn path(&self) -> &Path {
        &self.path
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
        let busy: i64 = self.conn.query_row(query, [], |row| row.get(0))?;
        if busy != 0 {
            return Err(Fault::Disk("The history is busy.".to_owned()));
        }
        Ok(())
    }

    /// Does several writes as one: all of them are there afterwards, or none.
    pub fn at_once<T>(
        &mut self,
        work: impl FnOnce(&mut Self) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        let (newest, lost) = (self.newest, self.lost.clone());
        let files = (self.last_file, self.next_file);
        let done = work(self).and_then(|done| {
            self.conn.execute_batch("COMMIT")?;
            Ok(done)
        });
        if done.is_err() {
            // After some faults SQLite has rolled back by itself, and then this only says so.
            let _ = self.conn.execute_batch("ROLLBACK");
            (self.newest, self.lost) = (newest, lost);
            (self.last_file, self.next_file) = files;
            self.frames.clear();
        }
        done
    }

    /// What the file says about itself.
    pub fn meta(&self, key: &str) -> Result<Option<String>, Fault> {
        let query = "SELECT key, value, crc FROM meta WHERE key = ?1";
        let mut query = self.conn.prepare_cached(query)?;
        let found = query.query_row([key], Meta::read).optional()?;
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
        if self.conn.is_autocommit() {
            return self.at_once(|database| database.set_meta(key, value));
        }
        self.remove_meta(key)?;
        self.insert(&Meta {
            key: key.to_owned(),
            value: value.to_owned(),
        })
    }

    pub(super) fn remove_meta(&self, key: &str) -> Result<(), Fault> {
        let mut query = self
            .conn
            .prepare_cached("DELETE FROM meta WHERE key = ?1")?;
        query.execute([key])?;
        Ok(())
    }

    /// The number of the first edit after those that are still to be taken over from an earlier file.
    /// `None` when that is done, and 0 when only the end of it is left to do.
    pub fn takes_over(&self) -> Result<Option<u64>, Fault> {
        self.number_in(about::TAKES_OVER)
    }

    /// The number of the first file that was begun after something was erased. All files with lower numbers
    /// are still to be removed. `None` when that is done.
    pub(super) fn clears(&self) -> Result<Option<u64>, Fault> {
        self.number_in(about::CLEARS)
    }

    pub(super) fn number_in(&self, key: &str) -> Result<Option<u64>, Fault> {
        let number = self.meta(key)?.map(|number| number.parse());
        let number = number.transpose();
        number.map_err(|_| damaged("What the file says about itself makes no sense."))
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
        for &(first, last) in lost.runs() {
            all.add(first, last);
        }
        self.set_meta(about::LOST, &all.to_string())?;
        self.newest = self.newest.max(all.last().unwrap_or(0));
        self.lost = all;
        Ok(())
    }

    pub(super) fn insert<T: Kept>(&self, row: &T) -> Result<(), Fault> {
        row.insert(&self.conn)
    }

    /// Writes one edit. When this returns, a crash of the app does not lose it any more, and after the
    /// next flush a power cut does not either.
    pub fn append(&mut self, stored: &Stored) -> Result<(), Fault> {
        let row = stored.to_row();
        self.append_row(&row.ok_or(Fault::Misuse("An edit is of several drafts, or of none."))?)
    }

    /// As [`Database::append`], for an edit that another thread has already written as JSON.
    pub fn append_row(&mut self, row: &Row) -> Result<(), Fault> {
        if row.id != self.newest + 1 {
            return Err(Fault::Misuse("Edits have numbers that follow each other."));
        }
        self.insert(row)?;
        self.newest = row.id;
        Ok(())
    }

    /// Keeps a full copy. It takes the place of one of the same draft after the same edit.
    pub fn put(&mut self, copy: &Copy) -> Result<(), Fault> {
        if self.conn.is_autocommit() {
            return self.at_once(|database| database.put(copy));
        }
        let query = "DELETE FROM copies WHERE after_id = ?1 AND draft IS ?2";
        let mut remove = self.conn.prepare_cached(query)?;
        remove.execute(params![number_out(copy.after)?, copy.draft])?;
        drop(remove);
        self.insert(copy)?;
        self.newest = self.newest.max(copy.after);
        Ok(())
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
        let mut query = self.conn.prepare_cached(&format!(
            "SELECT {columns}, {key} FROM {table} WHERE {key} BETWEEN ?1 AND ?2 ORDER BY {key}"
        ))?;
        let last = query.column_count() - 1;
        let highest = |number: u64| i64::try_from(number).unwrap_or(i64::MAX);
        let mut rows = query.query([highest(from), highest(to)])?;
        while let Some(row) = rows.next()? {
            let number: i64 = row.get(last)?;
            let number = u64::try_from(number).map_err(|_| damaged("A number is negative."))?;
            if !each(number, T::read(row)?) {
                break;
            }
        }
        Ok(())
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
        let walked = behind_damage(from, to, |from, last| {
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
    /// so this is quick, and the numbers may be damaged.
    pub(super) fn keys<T: Kept>(&self, column: &str, to: u64) -> Result<Vec<(u64, u64)>, Fault> {
        if self.gone.contains(&T::TABLE) {
            return Ok(vec![]);
        }
        let (table, key) = (T::TABLE, T::KEY);
        let mut query = self.conn.prepare(&format!(
            "SELECT {key}, {column} FROM {table} WHERE {key} BETWEEN ?1 AND ?2 ORDER BY {key}"
        ))?;
        let highest = |number: u64| i64::try_from(number).unwrap_or(i64::MAX);
        let mut keys = vec![];
        behind_damage(0, to, |from, last| {
            let mut rows = query.query([highest(from), highest(to)])?;
            while let Some(row) = rows.next()? {
                let number = |n| row.get::<_, i64>(n).map(|n| u64::try_from(n).unwrap_or(0));
                let key = number(0)?;
                *last = Some(key);
                keys.push((key, number(1).unwrap_or(0)));
            }
            Ok(())
        })?;
        Ok(keys)
    }

    /// The lowest key of a table up to a number, as far as it can be read.
    pub(super) fn first_key<T: Kept>(&self, to: u64) -> Result<Option<u64>, Fault> {
        if self.gone.contains(&T::TABLE) {
            return Ok(None);
        }
        let (table, key) = (T::TABLE, T::KEY);
        let mut query = self.conn.prepare(&format!(
            "SELECT {key} FROM {table} WHERE {key} BETWEEN ?1 AND ?2 ORDER BY {key} LIMIT 1"
        ))?;
        let highest = |number: u64| i64::try_from(number).unwrap_or(i64::MAX);
        let mut first = None;
        behind_damage(0, to, |from, _| {
            let values = [highest(from), highest(to)];
            let key = query.query_row(values, |row| row.get::<_, i64>(0));
            first = key.optional()?.and_then(|key| u64::try_from(key).ok());
            Ok(())
        })?;
        Ok(first)
    }

    /// The edits in a range that are here, packed or not.
    pub(super) fn present(&self, from: u64, to: u64) -> Result<Numbers, Fault> {
        let mut present = Numbers::default();
        for (first, last) in self.packs_with(from, to)? {
            present.add(first, last);
        }
        let query = "SELECT id FROM records WHERE id BETWEEN ?1 AND ?2 ORDER BY id";
        let mut query = self.conn.prepare_cached(query)?;
        let mut rows = query.query([number_out(from)?, number_out(to)?])?;
        while let Some(row) = rows.next()? {
            let id = u64::try_from(row.get::<_, i64>(0)?).unwrap_or(0);
            present.add(id, id);
        }
        Ok(present)
    }

    /// Whether there is a full copy like this one, damaged or not.
    pub(super) fn has_copy(&self, copy: &Copy) -> Result<bool, Fault> {
        let query = "SELECT EXISTS(SELECT 1 FROM copies WHERE after_id = ?1 AND draft IS ?2)";
        let mut query = self.conn.prepare_cached(query)?;
        let values = params![number_out(copy.after)?, copy.draft];
        Ok(query.query_row(values, |row| row.get(0))?)
    }

    pub(super) fn copy_at(&self, draft: DraftId, after: u64) -> Result<Copy, Fault> {
        let (copy, _) = self.copy_until(draft, after)?;
        let copy = copy.filter(|copy| copy.after == after);
        copy.ok_or_else(damaged_row::<Copy>)
    }

    /// Every full copy of a draft: the draft, the edit after which it is, and whether the history begins
    /// anew there. Those of one draft follow each other from the oldest.
    pub(super) fn beginnings(&self) -> Result<Vec<(DraftId, u64, bool)>, Fault> {
        let query = "SELECT draft, after_id, starts FROM copies WHERE draft IS NOT NULL
                     ORDER BY draft, after_id";
        let mut query = self.conn.prepare(query)?;
        let mut rows = query.query([])?;
        let mut all = vec![];
        while let Some(row) = rows.next()? {
            let draft: String = row.get(0)?;
            let draft = draft.parse().map_err(|_| damaged("A draft has no ID."))?;
            let after = u64::try_from(row.get::<_, i64>(1)?).unwrap_or(0);
            all.push((draft, after, row.get(2)?));
        }
        Ok(all)
    }

    /// Takes the place of every row about sessions.
    pub(super) fn set_sessions(&self, sessions: &[Sitting]) -> Result<(), Fault> {
        self.conn.execute_batch("DELETE FROM sessions")?;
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
        let mut query = self.conn.prepare_cached(
            "SELECT first_id, last_id FROM packs WHERE first_id <= ?2 AND last_id >= ?1
             ORDER BY first_id",
        )?;
        let packs = query.query_map([number_out(from)?, number_out(to)?], |row| {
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

    /// Every draft there is a full copy of, the one that was copied last coming first.
    pub fn drafts(&self) -> Result<Vec<DraftId>, Fault> {
        let query = "SELECT draft FROM copies WHERE draft IS NOT NULL GROUP BY draft
                     ORDER BY max(after_id) DESC, max(rowid) DESC";
        let mut query = self.conn.prepare_cached(query)?;
        let drafts = query.query_map([], |row| row.get::<_, String>(0))?;
        drafts
            .map(|draft| draft?.parse().map_err(|_| damaged("A draft has no ID.")))
            .collect()
    }

    /// The last full copy of a draft up to an edit that is not damaged, whether there is one before it,
    /// and how many damaged ones were passed over.
    fn copy_until(&self, draft: DraftId, after: u64) -> Result<(Option<Copy>, usize), Fault> {
        let query = format!(
            "SELECT {} FROM copies WHERE after_id <= ?1 AND draft = ?2 ORDER BY after_id DESC",
            Copy::COLUMNS
        );
        let mut query = self.conn.prepare_cached(&query)?;
        let mut found = query.query(params![number_out(after)?, draft.to_string()])?;
        let mut damaged = 0;
        while let Some(row) = found.next()? {
            if let Some(copy) = Copy::read(row)? {
                return Ok((Some(copy), damaged));
            }
            damaged += 1;
        }
        Ok((None, damaged))
    }

    /// What leads to the script after an edit: the last full copy up to there, and room for the edits
    /// since, which [`Database::fetch`] brings. `None` if there is no copy, because all of that was
    /// erased, or because the draft is not known.
    pub fn stretch(&self, draft: DraftId, to: u64) -> Result<Option<Stretch>, Fault> {
        let (copy, damaged_copies) = self.copy_until(draft, to)?;
        let Some(copy) = copy else {
            return if damaged_copies > 0 {
                Err(damaged_row::<Copy>())
            } else {
                Ok(None)
            };
        };
        Ok(Some(Stretch::new(copy, to, damaged_copies)))
    }

    /// What comes before a full copy: the stretch that leads to it. `None` if the history begins there.
    pub fn older(&self, draft: DraftId, copy_after: u64) -> Result<Option<Stretch>, Fault> {
        let (copy, _) = self.copy_until(draft, copy_after)?;
        if copy.is_some_and(|copy| copy.after == copy_after && copy.starts) {
            return Ok(None);
        }
        let Some(before) = copy_after.checked_sub(1) else {
            return Ok(None);
        };
        let stretch = self.stretch(draft, before)?;
        Ok(stretch.map(|stretch| stretch.up_to(copy_after)))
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
            .conn
            .query_row(query, [number_out(first)?], |row| row.get::<_, Vec<u8>>(0));
        match data {
            Ok(data) => Ok(unpack_rest(&data)),
            Err(error) => {
                let nothing = matches!(
                    error,
                    rusqlite::Error::InvalidColumnType(..) | rusqlite::Error::QueryReturnedNoRows
                );
                if !nothing {
                    forgive_damage(Err(error.into()))?;
                }
                Ok(vec![])
            }
        }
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
            database.conn.execute(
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
        let (Some(draft), Some(frame)) = (file.draft, &file.frame) else {
            return Err(Fault::Misuse("A file comes with its draft and its frame."));
        };
        let frame = unpack_frame(frame)?;
        if !self.frames.contains_key(&draft) {
            // What cannot be read is written again.
            if let Ok(Some(known)) = self.frame_of(draft, id - 1) {
                self.frames.insert(draft, known);
            }
        }
        let known = self.frames.get(&draft);
        if known.is_some_and(|(known, at)| *known == frame && id - at < FRAME_AGAIN) {
            row.file.frame = None;
        }
        self.insert(&row)?;
        if row.file.frame.is_some() {
            self.frames.insert(draft, (frame, id));
        }
        self.last_file = id;
        self.next_file = id + 1;
        Ok(id)
    }

    /// What surrounds the script in the files of a draft, as of the row with this number, and the row
    /// that says so. `None` if that was erased or never known. If a row in between is damaged or missing,
    /// it might have said something else, and that is a fault.
    pub fn frame_of(&self, draft: DraftId, id: u64) -> Result<Option<(Frame, u64)>, Fault> {
        let query = format!(
            "SELECT {} FROM files WHERE id <= ?1 ORDER BY id DESC",
            FileRow::COLUMNS
        );
        let mut query = self.conn.prepare_cached(&query)?;
        let mut found = query.query([number_out(id)?])?;
        let mut next = id;
        while let Some(row) = found.next()? {
            let row = FileRow::read(row)?.ok_or_else(damaged_row::<FileRow>)?;
            if row.id != next {
                return Err(damaged("A row about a script file is missing."));
            }
            next = row.id.saturating_sub(1);
            if let Some(frame) = row.file.frame.filter(|_| row.file.draft == Some(draft)) {
                return Ok(Some((unpack_frame(&frame)?, row.id)));
            }
        }
        Ok(None)
    }

    /// What leads to the script in a known file, ready to be read or fetched. `None` if it was erased.
    pub fn script_in(&self, file: &KnownFile) -> Result<Option<Stretch>, Fault> {
        let Some(draft) = file.draft else {
            return Ok(None);
        };
        let Some(script) = &file.script else {
            let stretch = self.stretch(draft, file.after)?;
            return Ok(stretch.filter(|_| file.after <= self.newest));
        };
        let copy = Copy {
            after: file.after,
            draft: Some(draft.to_string()),
            at_ms: file.at_ms,
            starts: true,
            data: script.clone(),
        };
        Ok(Some(Stretch::new(copy, file.after, 0)))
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
        self.conn.execute(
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

    /// The files of a draft from the newest down, `most` at a time, starting below a row.
    pub fn files_of(
        &self,
        draft: DraftId,
        below: Option<u64>,
        most: u32,
    ) -> Result<Vec<FileRow>, Fault> {
        self.files(
            "WHERE draft = ?1 AND id < ?2 ORDER BY id DESC LIMIT ?3",
            params![
                draft.to_string(),
                below.map_or(Ok(i64::MAX), number_out)?,
                most
            ],
        )
    }

    fn files(&self, which: &str, values: &[&dyn ToSql]) -> Result<Vec<FileRow>, Fault> {
        let query = format!("SELECT {} FROM files {which}", FileRow::COLUMNS);
        let mut query = self.conn.prepare_cached(&query)?;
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
        self.conn.execute(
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
        let last_edit = self.last::<Row>("id")?.map(|row| row.session);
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
        let asked = Arc::clone(hurry);
        let asked = move || asked.load(Ordering::Relaxed);
        self.conn.progress_handler(2_000, Some(asked))?;
        let said = self
            .conn
            .query_row(work, values, |row| row.get::<_, String>(0));
        self.conn.progress_handler(0, None::<fn() -> bool>)?;
        Ok(said.optional()?)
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

/// Reads a range of rows, and after each fault goes on behind the last good one. A damaged page hides
/// several rows, so the numbers behind it are tried one by one. Says whether there was no damage.
fn behind_damage(
    from: u64,
    to: u64,
    mut read: impl FnMut(u64, &mut Option<u64>) -> Result<(), Fault>,
) -> Result<bool, Fault> {
    let (mut next, mut is_whole, mut in_vain) = (from, true, 0);
    while next <= to {
        let mut last = None;
        match read(next, &mut last) {
            Ok(()) => return Ok(is_whole),
            Err(Fault::Damaged(_)) => is_whole = false,
            Err(other) => return Err(other),
        }
        in_vain = if last.is_some() { 0 } else { in_vain + 1 };
        if to == u64::MAX && in_vain > TRIES {
            break;
        }
        next = last.unwrap_or(next) + 1;
    }
    Ok(is_whole)
}

type Work = Result<Option<String>, Fault>;

impl Copy {
    /// A full copy of a script after an edit. Packing takes some milliseconds for a long script, and can
    /// be done on any thread.
    pub fn of(document: &Document, after: u64, at_ms: i64, starts: bool) -> Result<Self, Fault> {
        Ok(Self {
            after,
            draft: Some(document.draft().to_string()),
            at_ms,
            starts,
            data: pack_copy(document)?,
        })
    }
}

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
fn look_into(path: &Path) -> Result<Connection, Fault> {
    let conn = connect(path, false)?;
    let version = version_of(&conn, path)?;
    let app: i64 = conn.query_row("PRAGMA application_id", [], |row| row.get(0))?;
    if version != i64::from(FORMAT) || app != i64::from(APPLICATION) {
        return Err(damaged("This is no history."));
    }
    Ok(conn)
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
    let query = "SELECT key, value, crc FROM meta WHERE key = ?1";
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

fn connect(path: &Path, create: bool) -> Result<Connection, Fault> {
    let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    if create {
        flags |= OpenFlags::SQLITE_OPEN_CREATE;
    }
    let conn = Connection::open_with_flags(path, flags)?;
    // Another app that is just closing gets a moment. Nobody waits for one that stays.
    conn.busy_timeout(Duration::from_millis(100))?;
    conn.set_prepared_statement_cache_capacity(48);
    // First of all, before anything is read: with it there is no `-shm` file, which SQLite would map into
    // memory, and a full disk under such a file ends the process.
    conn.execute_batch("PRAGMA locking_mode=EXCLUSIVE; PRAGMA temp_store=MEMORY;")?;
    Ok(conn)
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
            Some(ErrorCode::OperationInterrupted) => Self::Interrupted,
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
        ] {
            assert!(matches!(fault(code), Fault::Damaged(_)), "{code}");
        }
        assert_eq!(fault(ffi::SQLITE_FULL), Fault::Full);
        assert_eq!(fault(ffi::SQLITE_BUSY), Fault::InUse);
        assert_eq!(fault(ffi::SQLITE_INTERRUPT), Fault::Interrupted);
        for code in [
            ffi::SQLITE_IOERR_WRITE,
            ffi::SQLITE_IOERR_FSYNC,
            ffi::SQLITE_READONLY,
        ] {
            assert!(matches!(fault(code), Fault::Disk(_)), "{code}");
        }
    }
}
