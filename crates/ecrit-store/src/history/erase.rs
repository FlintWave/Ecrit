// SPDX-License-Identifier: GPL-3.0-or-later
//! Erasing for good. Nothing is taken out of a file, because a file remembers more than it shows. A new
//! one is written that never held the words, and all others are removed.
//!
//! Until the new file has its name, the old one is whole and counts. From then on the new one counts, and
//! it says itself that the others still have to go. So there is no moment at which neither is true.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use ecrit_core::{DraftId, SessionId};

use super::Fault;
use super::database::{Database, Made, about, damaged, damaged_row, pack_up};
use super::folder::{Folder, Step};
use super::format::{Row, pack_frame};
use super::open::{History, read};
use super::rows::{Copy, FileRow, Pack};
use super::stretch::Room;

/// Erasing that is under way. Nothing has changed until [`History::finish_erasing`], and to give it up it
/// is enough to call [`History::stop_erasing`].
#[derive(Debug)]
pub struct Erasure {
    /// The new file under a name that does not count.
    to: Database,
    /// The last edit to erase.
    until: u64,
    /// Nobody waits any more after that.
    by: Option<Instant>,
    /// The next edit to bring over.
    next: u64,
    /// The sessions of which something is left.
    sessions: HashSet<String>,
    /// Drafts that are to go altogether, and may not because something was written in them since.
    forget: Vec<DraftId>,
}

/// What came of erasing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Erased {
    /// Files that could not be removed and still hold what was erased, for example because another program
    /// has them open. It is tried again at every opening.
    pub left: Vec<PathBuf>,
    /// The version from which on each draft can still be undone, for
    /// [`Session::forget_before`](ecrit_core::Session::forget_before).
    pub versions: Vec<(DraftId, u64)>,
}

impl Database {
    /// The number of the last edit that was made before a time, and 0 if there is none. Clocks can be set
    /// back, so there may be edits before it that claim to be later. They are erased too.
    pub fn last_before(&self, at_ms: i64) -> Result<u64, Fault> {
        let (mut found, mut is_whole) = (0, true);
        self.walk::<Row>(0, u64::MAX, |id, row| {
            is_whole &= row.is_some();
            if row.is_some_and(|row| row.at_ms < at_ms) {
                found = id;
            }
            is_whole
        })?;
        if !is_whole {
            return Err(damaged_row::<Row>());
        }
        let (mut keys, is_whole) = self.keys::<Pack>("last_id")?;
        if !is_whole {
            return Err(damaged_row::<Pack>());
        }
        while let Some((first, _)) = keys.pop() {
            for pack in self.all::<Pack>(first, first)? {
                if pack.last < found {
                    return Ok(found);
                }
                if pack.first_ms >= at_ms {
                    continue;
                }
                let rows = pack.rows()?;
                let before = rows.iter().filter(|row| row.at_ms < at_ms);
                if let Some(last) = before.map(|row| row.id).max() {
                    return Ok(last);
                }
            }
        }
        Ok(found)
    }
}

impl History {
    /// Begins to erase every edit up to one with this number. What is left starts from the scripts as they
    /// were after it. A draft in `forget` is left out altogether, unless something was written in it since.
    ///
    /// The drafts are read back for this, which takes some tens of milliseconds each. If the script of one
    /// cannot be had because of damage, a new full copy of it has to be put in first.
    pub fn start_erasing(&mut self, until: u64, forget: &[DraftId]) -> Result<Erasure, Fault> {
        self.start_erasing_by(until, forget, None)
    }

    /// As [`History::start_erasing`]. When the scripts have not been read back by some time, nothing is erased.
    pub(super) fn start_erasing_by(
        &mut self,
        until: u64,
        forget: &[DraftId],
        by: Option<Instant>,
    ) -> Result<Erasure, Fault> {
        if self.database.takes_over()?.is_some() {
            return Err(Fault::Misuse("Not everything has been taken over yet."));
        }
        if until > self.database.newest() {
            return Err(Fault::Misuse("There is no edit with that number yet."));
        }
        let highest = self.folder.list()?.highest;
        let number = Folder::number_after(highest.max(self.database.number()))?;
        let new = self.folder.unfinished_erasing(&self.folder.history(number));
        let project = self.database.project()?;
        let follows = Some(self.database.number());
        let to = Database::create(&new, number, &project, Made::Erased, follows);
        let to = to.inspect_err(|_| {
            let _ = self.folder.remove_database(&new);
        })?;
        let mut erasure = Erasure {
            to,
            by,
            until,
            next: until + 1,
            sessions: HashSet::new(),
            forget: forget.to_vec(),
        };
        let started = self.start_from_copies(&mut erasure);
        if let Err(fault) = started {
            self.stop_erasing(erasure);
            return Err(fault);
        }
        Ok(erasure)
    }

    fn start_from_copies(&self, erasure: &mut Erasure) -> Result<(), Fault> {
        let mut copies = vec![];
        for draft in self.database.drafts()? {
            if !erasure.forget.contains(&draft) {
                copies.extend(self.copy_at_end(draft, erasure)?);
            }
        }
        erasure.to.at_once(|to| {
            to.set_meta(about::CLEARS, &to.number().to_string())?;
            to.set_meta(about::FIRST, &erasure.next.to_string())?;
            copies.iter().try_for_each(|copy| to.put(copy))
        })
    }

    /// A draft as it was after the last edit that is erased. `None` if it began later.
    fn copy_at_end(&self, draft: DraftId, erasure: &Erasure) -> Result<Option<Copy>, Fault> {
        let after = erasure.until;
        let Some(mut stretch) = self.database.stretch(draft, after)? else {
            return Ok(None);
        };
        while self.database.fetch(&mut stretch, 5_000)? {}
        let at_ms = stretch.copied_ms();
        let goes_on = || erasure.by.is_none_or(|by| Instant::now() < by);
        let (past, bad) = read(stretch, &mut Room::default(), &goes_on)?;
        // Of an edit that is lost for good nobody knows more than that it is missing. What the draft was
        // before it is the best there is. Damage can be repaired first.
        if bad.is_some_and(|bad| !self.database.lost().holds(bad.id)) {
            return Err(Fault::Damaged(
                "A script cannot be read as it was at that time.".to_owned(),
            ));
        }
        Copy::of(past.document(), after, at_ms, true).map(Some)
    }

    /// Brings over about so many of the edits that stay, and says whether there are more. A thousand take
    /// some milliseconds. Edits can be written and packed meanwhile.
    pub fn erase_some(&mut self, erasure: &mut Erasure, most: u64) -> Result<bool, Fault> {
        let newest = self.database.newest();
        let first = erasure.next;
        if first > newest {
            return Ok(false);
        }
        let mut last = newest.min(first.saturating_add(most.max(1) - 1));
        let packs = self.database.packs_with(first, last)?;
        last = packs.iter().fold(last, |last, pack| last.max(pack.1));
        let mut taken: Vec<Pack> = vec![];
        for (key, _) in packs {
            for pack in self.database.all::<Pack>(key, key)? {
                // If it was packed since, some of it is over there already.
                taken.extend(rest_of(pack, first - 1)?);
            }
        }
        let rows = self.database.all::<Row>(first, last)?;
        let sessions = taken.iter().map(|pack| &pack.session);
        let sessions = sessions.chain(rows.iter().map(|row| &row.session));
        erasure.sessions.extend(sessions.cloned());
        if !erasure.forget.is_empty() {
            let mut written = drafts_in(&rows);
            for pack in &taken {
                written.extend(drafts_in(&pack.rows()?));
            }
            self.keep_after_all(erasure, &written)?;
        }
        erasure.to.at_once(|to| {
            taken.iter().try_for_each(|pack| to.insert(pack))?;
            rows.iter().try_for_each(|row| to.insert(row))
        })?;
        // Someone may still find in the old file what is missing, so it has to be told before that goes.
        let missing = erasure.to.present(first, last)?.missing(first, last);
        if !missing.without(self.database.lost()).is_empty() {
            return Err(damaged("Edits are missing."));
        }
        erasure.next = last + 1;
        Ok(last < newest)
    }

    /// Something was written in a draft after the erased part, so it cannot be left out.
    fn keep_after_all(
        &self,
        erasure: &mut Erasure,
        written: &HashSet<String>,
    ) -> Result<(), Fault> {
        let is_written = |draft: &DraftId| written.contains(&draft.to_string());
        let kept: Vec<DraftId> = erasure.forget.iter().copied().filter(is_written).collect();
        for draft in kept {
            if let Some(copy) = self.copy_at_end(draft, erasure)? {
                erasure.to.put(&copy)?;
            }
            erasure.forget.retain(|forgotten| *forgotten != draft);
        }
        Ok(())
    }

    /// Gives up erasing. Everything is as before.
    pub fn stop_erasing(&self, erasure: Erasure) {
        let path = erasure.to.path().to_owned();
        erasure.to.abandon();
        let _ = self.folder.remove_database(&path);
    }

    /// Finishes erasing: puts the new file in the place of the old one and removes every other. `open`
    /// names the sessions that are open. Flushers have to be dropped before, and a second copy should be
    /// made soon after.
    ///
    /// After [`Fault::Disk`] nobody knows which file counts, and the history has to be begun again from
    /// memory. After any other fault everything is as before.
    pub fn finish_erasing(
        &mut self,
        mut erasure: Erasure,
        open: &[SessionId],
    ) -> Result<Erased, Fault> {
        let brought = loop {
            match self.erase_some(&mut erasure, 5_000) {
                Ok(true) => {}
                Ok(false) => break Ok(()),
                Err(fault) => break Err(fault),
            }
        };
        let written = brought.and_then(|()| self.bring_the_rest(&mut erasure, open));
        let versions = written.and_then(|()| self.versions_in(&erasure));
        let versions = match versions {
            Ok(versions) => versions,
            Err(fault) => {
                self.stop_erasing(erasure);
                return Err(fault);
            }
        };
        let reach = self.database.reach();
        let number = erasure.to.number();
        let (new, path) = (erasure.to.path().to_owned(), self.folder.history(number));
        let placed = erasure
            .to
            .close()
            .and_then(|()| Ok(self.folder.put_in_place(&new, &path)?));
        if let Err(fault) = placed {
            let removed = self.folder.remove_database(&new);
            let removed = removed.and_then(|()| self.folder.remove_database(&path));
            // If it cannot be taken back, there are two files now, and the new one counts.
            removed.map_err(|error| Fault::Disk(error.to_string()))?;
            return Err(fault);
        }
        let changed = self.change_to(&path, number);
        changed.map_err(|fault| Fault::Disk(fault.to_string()))?;
        self.database.go_on_after(reach);
        self.flusher()?.finish(self.database.reach())?;
        let left = self.clear()?;
        Ok(Erased { left, versions })
    }

    fn change_to(&mut self, path: &std::path::Path, number: u32) -> Result<(), Fault> {
        let new = Self::with(&self.folder, Database::open(path, number)?)?;
        let old = std::mem::replace(self, new);
        old.abandon();
        Ok(())
    }

    /// The full copies after the erased part, the sessions, and what is known about script files.
    fn bring_the_rest(&self, erasure: &mut Erasure, open: &[SessionId]) -> Result<(), Fault> {
        let until = erasure.until;
        let is_left_out = |draft: &Option<String>| {
            let mut forget = erasure.forget.iter().map(DraftId::to_string);
            forget.any(|forgotten| Some(forgotten) == *draft)
        };
        let mut copies = vec![];
        let (keys, is_whole) = self.database.keys::<Copy>("after_id")?;
        let mut indexed = self.database.indexed_copies()?;
        for (key, after) in keys {
            // A number that is not to be believed may be too low.
            let is_certain = indexed.remove(&key).is_some_and(|(own, _)| own == after);
            if after > until || !is_certain {
                let found = self.database.all::<Copy>(key, key)?;
                // A draft that is to go altogether may have been opened since, and copied.
                let stays = |copy: &Copy| copy.after > until && !is_left_out(&copy.draft);
                copies.extend(found.into_iter().filter(stays));
            }
        }
        if !is_whole || !indexed.is_empty() {
            return Err(damaged_row::<Copy>());
        }
        let mut sessions = self.database.sessions()?;
        sessions.retain(|sitting| {
            open.contains(&sitting.session)
                || erasure.sessions.contains(&sitting.session.to_string())
        });
        let files = self.files_without_words(until, &erasure.forget)?;
        let lost = self.database.lost().after(until);
        let lost_files = self.database.numbers_in(about::LOST_FILES)?;
        let lost_copies = self.database.numbers_in(about::LOST_COPIES)?;
        let found = self.database.found()?;
        self.folder
            .about_to(|| Step::Commit(erasure.to.path().to_owned()))?;
        erasure.to.at_once(|to| {
            copies.iter().try_for_each(|copy| to.insert(copy))?;
            to.set_sessions(&sessions)?;
            files.iter().try_for_each(|row| to.insert(row))?;
            to.add_lost(&lost)?;
            to.add_numbers(about::LOST_FILES, &lost_files)?;
            to.add_numbers(about::LOST_COPIES, &lost_copies.after(until))?;
            to.set_found(&found)
        })
    }

    /// The rows about script files. A title page can hold erased words too, so only the newest frame of
    /// each draft stays.
    fn files_without_words(&self, until: u64, forget: &[DraftId]) -> Result<Vec<FileRow>, Fault> {
        let mut rows = self.database.all::<FileRow>(0, u64::MAX)?;
        let mut newest = HashMap::new();
        for row in &mut rows {
            row.file.frame = None;
            let is_left_out = row.file.draft.is_some_and(|draft| forget.contains(&draft));
            if row.file.after <= until || is_left_out {
                row.file.script = None;
            }
            newest.extend(row.file.draft.map(|draft| (draft, row.id)));
        }
        for (draft, id) in newest {
            // One that cannot be read any more is written again with the next file.
            let frame = self.database.frame_of(draft, id);
            if let Ok(Some((frame, _))) = frame
                && !forget.contains(&draft)
                && let Some(row) = rows.iter_mut().find(|row| row.id == id)
            {
                row.file.frame = Some(pack_frame(&frame)?);
            }
        }
        Ok(rows)
    }

    fn versions_in(&self, erasure: &Erasure) -> Result<Vec<(DraftId, u64)>, Fault> {
        let mut versions = vec![];
        for draft in erasure.to.drafts()? {
            if let Some(stretch) = erasure.to.stretch(draft, erasure.until)? {
                let (past, _) = stretch.read()?;
                versions.push((draft, past.document().version()));
            }
        }
        Ok(versions)
    }

    /// Removes every file from before the last erasing, and returns those that could not be removed. When
    /// none is left, the file does not say any more that it has to be done.
    pub(super) fn clear(&mut self) -> Result<Vec<PathBuf>, Fault> {
        let Some(first) = self.database.clears()? else {
            return Ok(vec![]);
        };
        let listing = self.folder.list()?;
        let is_old = |number: &u32| u64::from(*number) < first;
        let others = listing.histories.into_iter().filter(is_old);
        let mut databases: Vec<PathBuf> = others.map(|n| self.folder.history(n)).collect();
        let aside = listing.set_aside.into_iter();
        databases.extend(aside.filter(|a| is_old(&a.number)).map(|aside| aside.path));
        if listing.has_second_copy {
            let path = self.folder.second_copy();
            let copy = Database::look_at_remains(&path, 0);
            let number = copy.and_then(|copy| copy.number_in(about::NUMBER));
            if !number.is_ok_and(|number| number.is_some_and(|number| number >= first)) {
                databases.push(path);
            }
        }
        let mut left = vec![];
        for path in databases {
            if self.folder.remove_database(&path).is_err() {
                left.push(path);
            }
        }
        let alone = listing.alone.into_iter().filter(|(n, _)| is_old(n));
        let alone = alone.map(|(_, path)| path);
        for path in listing.remains.into_iter().chain(alone) {
            if self.folder.remove(&path).is_err() {
                left.push(path);
            }
        }
        self.folder.flush_names()?;
        if left.is_empty() {
            let removed = self.database.at_once(|database| {
                database.remove_meta(about::CLEARS_TOLD)?;
                database.remove_meta(about::CLEARS)
            });
            match removed {
                // Then it is done once more at the next opening.
                Err(Fault::Full) => return Ok(left),
                removed => removed?,
            }
            self.flusher()?.flush()?;
        }
        Ok(left)
    }
}

/// The edits of a pack after one with a number.
fn rest_of(pack: Pack, until: u64) -> Result<Option<Pack>, Fault> {
    if pack.first > until {
        return Ok(Some(pack));
    }
    let mut rows = pack.rows()?;
    rows.retain(|row| row.id > until);
    pack_up(&rows)
}

fn drafts_in(rows: &[Row]) -> HashSet<String> {
    rows.iter().filter_map(|row| row.draft.clone()).collect()
}
