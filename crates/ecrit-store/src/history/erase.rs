// SPDX-License-Identifier: GPL-3.0-or-later
//! Erasing for good. Nothing is taken out of a file, because a file remembers more than it shows. A new
//! one is written that never held the words, and all others are removed.
//!
//! Until the new file has its name, the old one is whole and counts. From then on the new one counts, and
//! it says itself that the others still have to go. So there is no moment at which neither is true.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use ecrit_core::{Command, DocumentKind, PartId, Project, SessionId};

use super::Fault;
use super::database::{Database, Made, about, damaged, damaged_row, pack_up};
use super::folder::{Folder, Step, now_ms};
use super::format::{Row, Stored, Unreadable, pack_frame, pack_point};
use super::open::History;
use super::point::{Point, Versions};
use super::rows::{Copy, FileRow, Pack, PointRow};
use super::stretch::Room;

/// So many bytes of a history are looked at before it is asked whether anybody still waits.
const PORTION: usize = 1 << 20;

/// Erasing that is under way. Nothing has changed until [`History::finish_erasing`], and to give it up it
/// is enough to call [`History::stop_erasing`].
#[derive(Debug)]
pub struct Erasure {
    /// The new file under a name that does not count.
    to: Database,
    /// The last edit to erase.
    until: u64,
    /// The project after it, if there was one then.
    first: Option<First>,
    /// Nobody waits any more after that.
    by: Option<Instant>,
    /// The next edit to bring over.
    next: u64,
    /// The sessions of which something is left.
    sessions: HashSet<String>,
    /// Drafts that are to go altogether, and may not if a later edit needs them.
    forget: BTreeSet<PartId>,
    /// Those of them that have to stay.
    stay: BTreeMap<PartId, Stays>,
}

/// Why a draft that was to be left out altogether is still there. What was in it before is erased all the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stays {
    /// Something was written in it since, or a later edit names it, or it was open later.
    IsNeeded,
    /// Nobody could open a project without any draft. This is the one that was open.
    IsLast,
}

/// What the history begins with after erasing.
#[derive(Debug)]
struct First {
    project: Project,
    /// The draft that was open.
    open: PartId,
    at_ms: i64,
    /// There are parts in it that are not as they were. Later points may say that.
    is_older: bool,
}

impl First {
    /// Without the drafts that are to go. `None` if the project cannot be without them.
    fn without(&self, forget: &BTreeSet<PartId>) -> Option<Project> {
        let project = &self.project;
        let documents = project.documents();
        let documents = documents
            .filter(|own| !forget.contains(&own.part()))
            .cloned();
        let (part, version, fields) = (project.part(), project.version(), project.fields());
        Project::restore(part, version, fields.clone(), documents.collect())
    }

    /// The point where the history begins.
    fn point(&self, after: u64, forget: &BTreeSet<PartId>) -> Result<Point, Fault> {
        let project = self.without(forget);
        let project = project.ok_or_else(|| damaged("The project has parts twice."))?;
        let drafts = project
            .documents()
            .filter(|own| own.kind() == DocumentKind::Draft);
        let mut drafts = drafts.map(|own| own.part());
        // Another one is open if that is to go.
        let open = Some(self.open).filter(|open| project.document(*open).is_some());
        let open = open.or_else(|| drafts.next()).unwrap_or(self.open);
        Point::of(&project, open, after, self.at_ms, None)
    }
}

/// What came of erasing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Erased {
    /// Files that could not be removed and still hold what was erased, for example because another program
    /// has them open. It is tried again at every opening.
    pub left: Vec<PathBuf>,
    /// The drafts that were to be left out altogether and have stayed.
    pub stay: BTreeMap<PartId, Stays>,
    /// The versions from which on every part of the project can still be undone, for
    /// [`Session::forget_before_point`](ecrit_core::Session::forget_before_point).
    pub versions: Versions,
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
    /// Begins to erase every edit up to one with this number, or up to the last record of that edit. What is left
    /// starts from the project as it was after it. A draft in `forget` is left out altogether, unless a later edit was
    /// made in it or names it. One draft always stays.
    ///
    /// The project is read back for this, which takes some tens of milliseconds. If something of it cannot be had
    /// because of damage, that has to be repaired first. What is known to be lost is not in the way.
    pub fn start_erasing(&mut self, until: u64, forget: &[PartId]) -> Result<Erasure, Fault> {
        self.start_erasing_by(until, forget, None)
    }

    /// As [`History::start_erasing`]. When the project has not been read back by some time, nothing is erased.
    pub(super) fn start_erasing_by(
        &mut self,
        until: u64,
        forget: &[PartId],
        by: Option<Instant>,
    ) -> Result<Erasure, Fault> {
        if self.database.takes_over()?.is_some() {
            return Err(Fault::Misuse("Not everything has been taken over yet."));
        }
        if until > self.database.newest() {
            return Err(Fault::Misuse("There is no edit with that number yet."));
        }
        let until = self.end_of_edit(until)?;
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
            first: None,
            next: until + 1,
            sessions: HashSet::new(),
            forget: forget.iter().copied().collect(),
            stay: BTreeMap::new(),
        };
        let started = self.start_from_project(&mut erasure);
        if let Err(fault) = started {
            self.stop_erasing(erasure);
            return Err(fault);
        }
        Ok(erasure)
    }

    /// The last record of the edit that has a record with this number. Whatever it says of itself, it ends where another one
    /// begins. Whether it is whole comes out when the project is read.
    fn end_of_edit(&self, number: u64) -> Result<u64, Fault> {
        let edit = |stored: Stored| (stored.edit(), stored.record.session);
        let own = match self
            .database
            .edit(number)?
            .map(|row| Stored::from_row(&row))
        {
            // Nobody knows how it goes on, and no repair can tell.
            None | Some(Err(Unreadable::Damaged(_))) => return Ok(number),
            Some(own) => edit(own?),
        };
        let is_own = |number: u64| -> Result<bool, Fault> {
            let row = self.database.edit(number)?;
            let stored = row.and_then(|row| Stored::from_row(&row).ok());
            Ok(stored.map(edit) == Some(own))
        };
        let (_, last) = own.0;
        let last = last.min(self.database.newest());
        let there = self.database.present(number + 1, last)?;
        match there.last() {
            Some(next) if !is_own(next.min(last))? => {}
            _ => return Ok(last),
        }
        let mut there = there.runs().iter().flat_map(|(first, last)| *first..=*last);
        let mut end = number;
        while let Some(next) = there.next().filter(|next| *next <= last) {
            if !is_own(next)? {
                break;
            }
            end = next;
        }
        Ok(end)
    }

    /// The point where the new history begins is written at the end, because only then it is clear which drafts are in it.
    fn start_from_project(&self, erasure: &mut Erasure) -> Result<(), Fault> {
        erasure.first = self.project_at_end(erasure)?;
        let next = erasure.next.to_string();
        erasure.to.at_once(|to| {
            to.set_meta(about::CLEARS, &to.number().to_string())?;
            to.set_meta(about::FIRST, &next)
        })
    }

    /// The project as it was after the last edit that is erased. `None` if it began later.
    fn project_at_end(&self, erasure: &Erasure) -> Result<Option<First>, Fault> {
        let (until, database) = (erasure.until, &self.database);
        let goes_on = || erasure.by.is_none_or(|by| Instant::now() < by);
        let Some((recalled, open)) = self.recall_at(until, &mut Room::default(), &goes_on)? else {
            return Ok(None);
        };
        // Of an edit that is lost for good nobody knows more than that it is missing. What the project was without it
        // is the best there is. Damage can be repaired first.
        let is_told = match recalled.bad {
            Some(bad) => database.lost().holds(bad.id),
            None => !recalled.is_older() || database.lost_copies().holds_any(0, until),
        };
        if !is_told {
            let what = "The project cannot be read as it was at that time.";
            return Err(damaged(what));
        }
        let is_older = recalled.is_older();
        if recalled.bad.is_some() || is_older || recalled.is_damaged {
            // Only the first edit that is missing is named. There may be more, of which nobody knows yet.
            let mut check = database.start_check();
            while database.check_some(&mut check, PORTION)? {
                if !goes_on() {
                    return Err(Fault::Interrupted);
                }
            }
        }
        let project = recalled.past.project().clone();
        let last = database.point_until(until)?.and_then(|(_, point)| point);
        let is_draft = |open: &PartId| {
            let own = project.document(*open);
            own.is_some_and(|own| own.kind() == DocumentKind::Draft)
        };
        Ok(Some(First {
            open: Some(open)
                .filter(is_draft)
                .unwrap_or(recalled.past.document().part()),
            at_ms: last.map_or_else(now_ms, |point| point.at_ms),
            project,
            is_older,
        }))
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
        // If edits are lost behind these, that can be more numbers than anybody can count, in a file that somebody has made up.
        let next = self.database.next_present(last)?;
        last = next.map_or(newest, |next| newest.min(next - 1));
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
            let mut named = parts_in(&rows)?;
            for pack in &taken {
                named.extend(parts_in(&pack.rows()?)?);
            }
            keep_after_all(erasure, &named);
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
        if let Err(fault) = written {
            self.stop_erasing(erasure);
            return Err(fault);
        }
        let first = erasure.first.as_ref();
        let first = first.and_then(|first| first.without(&erasure.forget));
        let versions = first.map_or_else(Versions::new, |first| first.versions());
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
        Ok(Erased {
            left,
            stay: erasure.stay,
            versions,
        })
    }

    fn change_to(&mut self, path: &std::path::Path, number: u32) -> Result<(), Fault> {
        let new = Self::with(&self.folder, Database::open(path, number)?)?;
        let old = std::mem::replace(self, new);
        old.abandon();
        Ok(())
    }

    /// The points and full copies after the erased part, the sessions, and what is known about script files.
    ///
    /// All other files go when this is done, and one of them may be the only one that still has what is missing here. The app
    /// looks for that in a quiet moment, and there may have been none yet. So whatever that look would find in what
    /// stays has to be repaired first. Rows that cannot be read and edits that are missing are found while they are brought
    /// over.
    fn bring_the_rest(&self, erasure: &mut Erasure, open: &[SessionId]) -> Result<(), Fault> {
        let until = erasure.until;
        let mut points = self.database.all::<PointRow>(until + 1, u64::MAX)?;
        for point in &points {
            self.database.look_for_copies(point)?;
        }
        if !erasure.forget.is_empty() {
            // The one that was open then has not changed any more.
            let open = points.iter().map(|point| point.open).collect();
            keep_after_all(erasure, &open);
            keep_the_last(erasure);
            for point in &mut points {
                let mut overview = point.overview()?;
                let documents = &mut overview.documents;
                documents.retain(|listed| !erasure.forget.contains(&listed.part));
                point.data = pack_point(&overview)?;
            }
        }
        let forget = &erasure.forget;
        let first = erasure.first.as_ref();
        let first = first.map(|first| first.point(until, forget)).transpose()?;
        let mut copies = vec![];
        let (keys, is_whole) = self.database.keys::<Copy>("after_id")?;
        let mut indexed = self.database.indexed_copies()?;
        for (key, after) in keys {
            // A number that is not to be believed may be too low.
            let is_certain = indexed.remove(&key).is_some_and(|(_, own)| own == after);
            if after > until || !is_certain {
                let found = self.database.all::<Copy>(key, key)?;
                let stays = |copy: &Copy| copy.after > until && !forget.contains(&copy.part);
                copies.extend(found.into_iter().filter(stays));
            }
        }
        if !is_whole || !indexed.is_empty() {
            return Err(damaged_row::<Copy>());
        }
        for copy in &copies {
            self.database.look_for_point(copy)?;
        }
        let mut sessions = self.database.sessions()?;
        sessions.retain(|sitting| {
            open.contains(&sitting.session)
                || erasure.sessions.contains(&sitting.session.to_string())
        });
        let files = self.files_without_words(until, forget)?;
        let lost = self.database.lost().after(until);
        let lost_files = self.database.numbers_in(about::LOST_FILES)?;
        let mut lost_copies = self.database.lost_copies().after(until);
        lost_copies.copies.retain(|part, _| !forget.contains(part));
        let found = self.database.found()?;
        let is_older = erasure.first.as_ref().is_some_and(|first| first.is_older);
        self.folder
            .about_to(|| Step::Commit(erasure.to.path().to_owned()))?;
        erasure.to.at_once(|to| {
            first.iter().try_for_each(|point| to.put(point))?;
            points.iter().try_for_each(|point| to.insert_point(point))?;
            copies.iter().try_for_each(|copy| to.insert(copy))?;
            to.set_sessions(&sessions)?;
            files.iter().try_for_each(|row| to.insert(row))?;
            to.add_lost(&lost)?;
            to.add_numbers(about::LOST_FILES, &lost_files)?;
            to.add_lost_copies(&lost_copies)?;
            if is_older {
                // The copy that a later point lists may be one that is lost, from before the erased part.
                to.note_missing_copies(until, &|| true)?;
            }
            to.set_found(&found)
        })
    }

    /// The rows about script files. A title page can hold erased words too, so only the newest frame of
    /// each document stays.
    fn files_without_words(
        &self,
        until: u64,
        forget: &BTreeSet<PartId>,
    ) -> Result<Vec<FileRow>, Fault> {
        let mut rows = self.database.all::<FileRow>(0, u64::MAX)?;
        let mut newest = HashMap::new();
        for row in &mut rows {
            row.file.frame = None;
            let is_left_out = row.file.part.is_some_and(|part| forget.contains(&part));
            if row.file.after <= until || is_left_out {
                row.file.script = None;
            }
            newest.extend(row.file.part.map(|part| (part, row.id)));
        }
        for (part, id) in newest {
            // One that cannot be read any more is written again with the next file.
            let frame = self.database.frame_of(part, id);
            if let Ok(Some((frame, _))) = frame
                && !forget.contains(&part)
                && let Some(row) = rows.iter_mut().find(|row| row.id == id)
            {
                row.file.frame = Some(pack_frame(&frame)?);
            }
        }
        Ok(rows)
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

/// Every part that an edit was made in, or that it names in any way.
fn parts_in(rows: &[Row]) -> Result<BTreeSet<PartId>, Fault> {
    let mut named = BTreeSet::new();
    for row in rows {
        let stored = Stored::from_row(row)?;
        named.extend(stored.changes());
        let record = &stored.record;
        named.extend([record.open, record.before.part, record.after.part]);
        named.extend(record.commands.iter().filter_map(|command| match command {
            Command::AddPart { copied_from, .. } => *copied_from,
            _ => None,
        }));
    }
    Ok(named)
}

/// A later edit needs some of the drafts that were to be left out.
fn keep_after_all(erasure: &mut Erasure, named: &BTreeSet<PartId>) {
    for part in named {
        if erasure.forget.remove(part) {
            erasure.stay.insert(*part, Stays::IsNeeded);
        }
    }
}

/// If no draft at all would be there where the new history begins, the one that was open then stays.
fn keep_the_last(erasure: &mut Erasure) {
    let Some(first) = &erasure.first else {
        return;
    };
    let mut drafts = first.project.documents();
    let is_gone =
        drafts.all(|own| own.kind() != DocumentKind::Draft || erasure.forget.contains(&own.part()));
    if is_gone && erasure.forget.remove(&first.open) {
        erasure.stay.insert(first.open, Stays::IsLast);
    }
}
