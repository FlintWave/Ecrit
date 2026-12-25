// SPDX-License-Identifier: GPL-3.0-or-later
//! After trouble a new file is begun at once, and what is in the old one comes over a little at a time,
//! the newest first. What is damaged there may still be in the second copy.

use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use ecrit_core::DraftId;

use super::Fault;
use super::database::{Database, about, forgive_damage};
use super::findings::{Findings, SPOILED};
use super::folder::{Folder, Reach};
use super::format::{Row, Stored, Unreadable, unpack_copy};
use super::numbers::{HIGHEST, Numbers};
use super::open::History;
use super::rows::{Copy, FileRow, Meta, Pack, Sitting};
use super::stretch::{Reading, Room, Stretch};

/// The files that there is something to take over from, and how far that is.
#[derive(Debug)]
pub(super) struct TakingOver {
    /// The newest comes first. Where two have the same edit, it is taken from the first.
    remains: Vec<Remains>,
    /// The files with their numbers. Those that need not stay go when everything has come over.
    old: Vec<(u32, PathBuf)>,
    /// The number of the second copy, if there is one.
    second_copy: Option<u32>,
    /// The files that stay because one of them, or a table in it, cannot be read at all. It might have said
    /// that earlier ones have to stay, so all of those do.
    unusable: Numbers,
    /// The number of the first edit that has to be somewhere. Earlier ones were erased.
    first: u64,
    /// The first file since something was erased. What is in older ones must not come back.
    clears: Option<u64>,
    /// The highest number that an edit from there can have.
    newest: u64,
    known: Known,
    has_begun: bool,
    /// So many portions one after another had nothing in them. Each one is twice as wide as the one before,
    /// or a number that makes no sense would keep this busy for ever.
    empty: u32,
    /// The full copies that are still to be looked at when all edits are here.
    doubtful: Option<Vec<(DraftId, u64)>>,
    settling: Option<Settling>,
}

/// A full copy of which it is being found out whether the edits before it lead to it.
#[derive(Debug)]
struct Settling {
    copy: Copy,
    reading: Reading,
    room: Room,
}

/// Edits that are handed over meanwhile do not wait longer than this for it.
const A_WHILE: Duration = Duration::from_millis(100);

/// What was known before to be lost, and which files stay because of that. It was told when it was found.
#[derive(Debug, Default)]
struct Known {
    lost: Numbers,
    lost_files: Numbers,
    lost_copies: Numbers,
    keeps: Numbers,
}

/// One file that is not used any more.
#[derive(Debug)]
struct Remains {
    database: Database,
    /// Its number, if it is not the second copy.
    number: Option<u32>,
    /// Everything that was looked at could be read.
    is_whole: Cell<bool>,
    /// The first edit of every pack.
    packs: Vec<u64>,
    /// The key of every full copy, and the edit after which it is.
    copies: Vec<(u64, u64)>,
    /// Those that cannot be read, where that number is not to be believed.
    doubtful: Vec<(u64, u64)>,
    /// The draft of each, by its key.
    drafts: HashMap<u64, Option<String>>,
}

/// No file has this number. Among the files that stay it means the second copy, which has none in its name.
const SECOND_COPY: u64 = 0;

fn second_copy() -> Numbers {
    let mut number = Numbers::default();
    number.add(SECOND_COPY, SECOND_COPY);
    number
}

impl TakingOver {
    /// Looks at all files older than one with this number, and at the second copy. `newest` is the
    /// highest number that an edit can have.
    pub fn find(folder: &Folder, below: u32, newest: u64) -> Result<Self, Fault> {
        folder.finish_setting_aside()?;
        let listing = folder.list()?;
        let aside = listing.set_aside.into_iter();
        let mut old: Vec<(u32, PathBuf)> = aside.map(|aside| (aside.number, aside.path)).collect();
        let others = listing.histories.into_iter().filter(|n| *n < below);
        old.extend(others.map(|number| (number, folder.history(number))));
        old.sort_by_key(|(number, _)| Reverse(*number));
        let mut taking = Self {
            remains: vec![],
            old: old.clone(),
            second_copy: None,
            unusable: Numbers::default(),
            first: 1,
            clears: None,
            newest,
            known: Known::default(),
            has_begun: false,
            empty: 0,
            doubtful: None,
            settling: None,
        };
        for (number, path) in &old {
            if taking
                .clears
                .is_some_and(|first| u64::from(*number) < first)
            {
                continue;
            }
            let remains = Remains::of(path, Some(*number), newest)?;
            if let Some(remains) = &remains {
                let clears = remains.database.clears().ok().flatten();
                taking.clears = taking.clears.max(clears);
            }

            let is_usable = |remains: &Remains| remains.database.has_all_tables();
            if !remains.as_ref().is_some_and(is_usable) {
                taking.unusable.add(1, u64::from(*number));
            }
            taking.remains.extend(remains);
        }
        if listing.has_second_copy {
            let remains = Remains::of(&folder.second_copy(), None, newest)?;
            let number = |remains: &Remains| remains.database.number_in(about::NUMBER).ok()?;
            let own = remains.as_ref().and_then(number);
            if own >= taking.clears {
                let own = own.and_then(|own| u32::try_from(own).ok());
                taking.second_copy = Some(own.unwrap_or(1).max(1));
                taking.remains.extend(remains);
            }
        }
        taking.first = taking.first_of_all()?;
        Ok(taking)
    }

    /// The number of the first edit that has to be there. What was before it was erased.
    fn first_of_all(&self) -> Result<u64, Fault> {
        let (mut lowest, mut said, mut is_certain) = (None, 1, true);
        for remains in &self.remains {
            lowest = lowest.into_iter().chain(remains.lowest()?).min();
            let own = remains.says_first()?;
            is_certain &= own.is_some();
            said = said.max(own.unwrap_or(1));
        }
        // If nobody can tell, and something cannot be read, rather too much is told than too little.
        let is_whole = self.remains.iter().all(|remains| remains.is_whole.get());
        let is_found = !is_certain && said == 1 && is_whole;
        let lowest = lowest.unwrap_or(1);
        Ok(if is_found { lowest } else { said.min(lowest) })
    }

    /// The newest numbers in any of the files. This may have to look at all rows.
    pub fn reach(&self) -> Result<Reach, Fault> {
        let mut reach = Reach::default();
        for remains in &self.remains {
            let copied = remains.copies.iter().map(|(_, after)| *after).max();
            let packed = remains.last_packed()?.max(copied.unwrap_or(0));
            let (row, damaged) = remains.database.last_whole::<Row>()?;
            let edit = packed.max(row.unwrap_or(packed) + damaged);
            let (row, damaged) = remains.database.last_whole::<FileRow>()?;
            reach.edit = reach.edit.max(edit.min(HIGHEST));
            reach.file = reach.file.max((row.unwrap_or(0) + damaged).min(HIGHEST));
        }
        Ok(reach)
    }

    pub fn project(&self) -> String {
        let projects = self
            .remains
            .iter()
            .map(|remains| remains.database.project());
        let mut known = projects.flatten().filter(|project| !project.is_empty());
        known.next().unwrap_or_default()
    }

    /// What the app has not shown yet. The newest file that can still say so knows all of it. If one cannot,
    /// everything that is lost is told again.
    pub fn found(&self) -> Result<Findings, Fault> {
        let mut found = Findings::default();
        for remains in &self.remains {
            let from = &remains.database;
            match from.found() {
                Err(Fault::Damaged(_)) => {
                    let known = |key| remains.numbers_in(key);
                    found.lost.add_all(&known(about::LOST)?);
                    found.lost_files.add_all(&known(about::LOST_FILES)?);
                    found.lost_copies.add_all(&known(about::LOST_COPIES)?);
                }
                untold => {
                    found.add(untold?);
                    break;
                }
            }
        }
        Ok(found)
    }

    /// Sessions, files and what is known to be lost. That is little, and it is needed soon.
    fn begin(&mut self, to: &mut Database, found: &mut Findings) -> Result<(), Fault> {
        let mut sessions: Vec<Sitting> = vec![];
        for remains in &self.remains {
            let from = &remains.database;
            let known = &mut self.known;
            for (key, known) in [
                (about::LOST, &mut known.lost),
                (about::LOST_FILES, &mut known.lost_files),
                (about::LOST_COPIES, &mut known.lost_copies),
                (about::KEEPS, &mut known.keeps),
            ] {
                known.add_all(&remains.numbers_in(key)?);
            }
            // That was another second copy.
            known.keeps = known.keeps.without(&second_copy());
            let is_whole = from.walk_rest::<Meta>(0, u64::MAX, |_, _| {})?;
            remains.notes(is_whole);
            if let Some(number) = remains.number.filter(|_| !is_whole) {
                self.unusable.add(1, u64::from(number));
            }
            let is_whole = from.walk_rest::<Sitting>(0, u64::MAX, |_, sitting| {
                let is_known = |s: &Sitting| sessions.iter().any(|k| k.session == s.session);
                sessions.extend(sitting.filter(|sitting| !is_known(sitting)));
            })?;
            remains.notes(is_whole);
            remains.look_around(self.first, self.newest)?;
        }
        let here = to.sessions()?;
        sessions.retain(|old| here.iter().all(|sitting| sitting.session != old.session));
        sessions.extend(here);
        to.set_sessions(&sessions)?;
        if let Some(first) = self.clears {
            to.set_meta(about::CLEARS, &first.to_string())?;
        }
        if self.first > 1 {
            to.set_meta(about::FIRST, &self.first.to_string())?;
        }
        to.add_lost(&self.known.lost)?;
        to.add_numbers(about::LOST_COPIES, &self.known.lost_copies)?;
        self.take_files(to, found)
    }

    fn take_files(&self, to: &mut Database, found: &mut Findings) -> Result<(), Fault> {
        let here = |to: &Database| -> Result<Numbers, Fault> {
            let mut here = Numbers::default();
            for (id, _) in to.keys::<FileRow>("id")?.0 {
                here.add(id, id);
            }
            Ok(here)
        };
        for remains in &self.remains {
            let known = here(to)?;
            let mut taken = Ok(());
            let is_new = |row: &FileRow| !known.holds(row.id);
            let is_whole = remains
                .database
                .walk_rest::<FileRow>(0, u64::MAX, |_, row| {
                    if let (Some(row), Ok(())) = (row.filter(is_new), &taken) {
                        taken = to.insert(&row);
                    }
                })?;
            taken?;
            remains.notes(is_whole);
        }
        // The app may have been killed after the first portion. Then this was found before.
        to.add_numbers(about::LOST_FILES, &self.known.lost_files)?;
        let known = to.numbers_in(about::LOST_FILES)?;
        let here = here(to)?;
        let last = here.last().unwrap_or(0).max(to.newest_file());
        found.lost_files = here.missing(1, last).without(&known);
        to.add_numbers(about::LOST_FILES, &found.lost_files)?;
        to.look_again()
    }

    /// Takes the full copies that the edits from one on may need, and all later ones.
    fn take_copies(
        &mut self,
        to: &mut Database,
        first: u64,
        found: &mut Findings,
    ) -> Result<(), Fault> {
        let mut unreadable = vec![];
        for remains in &mut self.remains {
            let copies = std::mem::take(&mut remains.copies);
            let (now, later): (Vec<_>, Vec<_>) = copies
                .into_iter()
                .partition(|(_, after)| after + 1 >= first);
            remains.copies = later;
            for (key, after) in now {
                // One that nobody can read would only be in the way of an earlier one.
                let copy = remains.copy(key)?.filter(is_script);
                remains.notes(copy.is_some());
                match copy {
                    Some(copy) if !to.has_copy(copy.after, &copy.draft)? => to.insert(&copy)?,
                    Some(_) => {}
                    None => unreadable.push((after, remains.drafts.remove(&key).flatten())),
                }
            }
            if first == 0 {
                for (key, after) in std::mem::take(&mut remains.doubtful) {
                    unreadable.push((after, remains.drafts.remove(&key).flatten()));
                }
            }
        }
        // Another file may have had it.
        for (after, draft) in unreadable {
            if !to.has_copy(after, &draft)? {
                found.lost_copies.add(after, after);
            }
        }
        let known = to.numbers_in(about::LOST_COPIES)?;
        found.lost_copies = found.lost_copies.without(&known);
        to.add_numbers(about::LOST_COPIES, &found.lost_copies)
    }

    /// Takes the edits of a range, and finds out which are nowhere. Takes note of whether there were any.
    fn take_edits(
        &mut self,
        to: &mut Database,
        first: u64,
        last: u64,
        found: &mut Findings,
    ) -> Result<(), Fault> {
        for remains in &self.remains {
            if !to.present(first, last)?.missing(first, last).is_empty() {
                remains.take_packs(to, first, last, self.newest)?;
                remains.take_rows(to, first, last)?;
            }
        }
        let present = to.present(first, last)?;
        self.empty = if present.is_empty() {
            self.empty + 1
        } else {
            0
        };
        found.lost = present.missing(first, last).without(&self.known.lost);
        to.add_lost(&found.lost)
    }

    /// Writes down what was found, and which files stay because of that. This has to be there as soon as what
    /// came over, or it would be forgotten when the app is killed.
    ///
    /// A file stays for good if something in it cannot be read. If something is missing, all of them do, because
    /// it may have vanished from any of them without a sign.
    fn write_down(&self, to: &mut Database, found: &mut Findings) -> Result<(), Fault> {
        let mut known = to.numbers_in(about::KEEPS)?;
        known.add_all(&self.known.keeps);
        let mut keeps = self.unusable.clone();
        for remains in self
            .remains
            .iter()
            .filter(|remains| !remains.is_whole.get())
        {
            if let Some(number) = remains.number.map(u64::from) {
                keeps.add(number, number);
            }
        }
        let numbers = self.old.iter().map(|(number, _)| u64::from(*number));
        if numbers.clone().any(|n| keeps.holds(n) && !known.holds(n)) {
            found.damaged = Some(SPOILED.to_owned());
        }
        if found.is_missing_something() {
            let numbers = numbers.chain(self.second_copy.map(u64::from));
            numbers.for_each(|number| keeps.add(number, number));
            keeps.add_all(&second_copy());
        }
        keeps.add_all(&known);
        to.add_numbers(about::KEEPS, &keeps)?;
        to.add_found(found)
    }
}

impl Remains {
    /// `None` if nothing can be read of a file.
    fn of(path: &std::path::Path, number: Option<u32>, newest: u64) -> Result<Option<Self>, Fault> {
        let looked = Database::look_at_remains(path, number.unwrap_or(0)).and_then(|database| {
            let (packs, has_all_packs) = database.keys::<Pack>("first_id")?;
            let (copies, has_all_copies) = database.keys::<Copy>("after_id")?;
            let mut indexed = database.indexed_copies()?;
            let mut remains = Self {
                number,
                is_whole: Cell::new(has_all_packs && has_all_copies),
                packs: packs.into_iter().map(|(first, _)| first).collect(),
                copies: vec![],
                doubtful: vec![],
                drafts: HashMap::new(),
                database,
            };
            for (key, after) in copies {
                let known = indexed.remove(&key);
                let known_after = known.as_ref().map(|(after, _)| *after);
                let is_right = known_after == Some(after) || remains.is_after(key, after)?;
                if !is_right {
                    remains.doubtful.push((key, known_after.unwrap_or(after)));
                } else if after <= newest {
                    remains.copies.push((key, after));
                } else if !remains.copy(key)?.is_some_and(|copy| is_script(&copy)) {
                    remains.doubtful.push((key, after));
                }
                let draft = known.and_then(|(_, draft)| draft);
                remains.drafts.insert(key, draft);
            }
            // Their rows are on a page that cannot be read.
            for (key, (after, draft)) in indexed {
                remains.doubtful.push((key, after));
                remains.drafts.insert(key, draft);
            }
            for (_, after) in &mut remains.doubtful {
                *after = (*after).min(HIGHEST);
            }
            remains.notes(remains.doubtful.is_empty());
            Ok(remains)
        });
        match looked {
            Err(Fault::Damaged(_) | Fault::Newer(_)) => Ok(None),
            looked => looked.map(Some),
        }
    }

    /// The first edit that has to be there, as the file says. `None` if it cannot say anything for certain.
    fn says_first(&self) -> Result<Option<u64>, Fault> {
        let first = match self.database.first() {
            Err(Fault::Damaged(_)) => return Ok(None),
            first => first?,
        };
        // The row that says so may be one that cannot be read.
        let is_certain = first > 1
            || self.database.has_all_tables()
                && self.database.walk_rest::<Meta>(0, u64::MAX, |_, _| {})?;
        Ok(is_certain.then_some(first))
    }

    /// The number of the first edit that is there, or that a full copy says there was. The edits after a full
    /// copy are all there.
    fn lowest(&self) -> Result<Option<u64>, Fault> {
        let mut first = self.copies.iter().map(|(_, after)| after + 1).min();
        // What a damaged pack says of itself is not to be believed.
        for &key in &self.packs {
            let whole = self.pack(key)?.map(|pack| pack.first);
            let rest = || Ok(self.database.rest_of_pack(key)?.first().map(|row| row.id));
            let packed = whole.map_or_else(rest, |first| Ok::<_, Fault>(Some(first)))?;
            if packed.is_some() {
                first = first.into_iter().chain(packed).min();
                break;
            }
        }
        // Behind the first good row there is no lower one.
        let highest = first.unwrap_or(u64::MAX);
        let row = self.database.first_whole::<Row>(highest)?;
        Ok(first.into_iter().chain(row).min())
    }

    /// Whether a full copy is really after this edit.
    fn is_after(&self, key: u64, after: u64) -> Result<bool, Fault> {
        Ok(self.copy(key)?.is_some_and(|copy| copy.after == after))
    }

    /// Takes note of whether something could be read.
    fn notes(&self, is_whole: bool) {
        self.is_whole.set(self.is_whole.get() && is_whole);
    }

    /// Numbers that the file has about itself. Without those that cannot be read something is told again, or a
    /// file stays.
    fn numbers_in(&self, key: &str) -> Result<Numbers, Fault> {
        match self.database.numbers_in(key) {
            Err(Fault::Damaged(_)) => {
                self.notes(false);
                Ok(Numbers::default())
            }
            numbers => numbers,
        }
    }

    /// Looks at the edits from which nothing is taken: those before the first, where only damaged ones can be,
    /// and those behind the last, which are still in memory.
    fn look_around(&self, first: u64, newest: u64) -> Result<(), Fault> {
        let is_outside = |key: &&u64| **key < first || **key > newest;
        for &key in self.packs.iter().filter(is_outside) {
            self.pack(key)?;
        }
        let rows = |from, to| self.database.walk_rest::<Row>(from, to, |_, _| {});
        self.notes(first == 0 || rows(0, first - 1)?);
        self.notes(newest == u64::MAX || rows(newest + 1, u64::MAX)?);
        Ok(())
    }

    /// A pack, if it can be read.
    fn pack(&self, key: u64) -> Result<Option<Pack>, Fault> {
        let mut found = None;
        let walked = self.database.walk::<Pack>(key, key, |_, pack| {
            found = pack;
            false
        });
        forgive_damage(walked)?;
        self.notes(found.is_some());
        Ok(found)
    }

    /// A full copy, if it can be read.
    fn copy(&self, key: u64) -> Result<Option<Copy>, Fault> {
        let mut found = None;
        let walked = self.database.walk::<Copy>(key, key, |_, copy| {
            found = copy;
            false
        });
        forgive_damage(walked)?;
        Ok(found)
    }

    fn last_packed(&self) -> Result<u64, Fault> {
        // Of a pack of which nothing can be read, it is certain that it held an edit.
        let mut damaged = 0;
        for &key in self.packs.iter().rev() {
            if let Some(pack) = self.pack(key)? {
                return Ok(pack.last + damaged);
            }
            let rest = self.database.rest_of_pack(key)?;
            if let Some(last) = rest.iter().map(|row| row.id).max() {
                return Ok(last + damaged);
            }
            damaged += 1;
        }
        Ok(damaged)
    }

    fn take_packs(&self, to: &Database, first: u64, last: u64, newest: u64) -> Result<(), Fault> {
        // The one before the first edit may reach into the range.
        let from = self.packs.partition_point(|pack| *pack <= first);
        let packs = self.packs[from.saturating_sub(1)..].iter();
        for &key in packs.take_while(|pack| **pack <= last) {
            let pack = self.pack(key)?;
            if pack.as_ref().is_some_and(|pack| pack.last < first) {
                continue;
            }
            // What is in it has to be what it says, or it would hide that edits are missing.
            let whole = pack.and_then(|pack| Some((pack.rows().ok()?, pack)));
            let mut rows = match whole {
                Some((rows, pack)) => {
                    if pack.last <= newest && to.present(pack.first, pack.last)?.is_empty() {
                        to.insert(&pack)?;
                        continue;
                    }
                    rows
                }
                None => {
                    self.notes(false);
                    self.database.rest_of_pack(key)?
                }
            };
            rows.retain(|row| row.id <= newest);
            rows.sort_unstable_by_key(|row| row.id);
            rows.dedup_by_key(|row| row.id);
            take_missing(to, &rows)?;
        }
        Ok(())
    }

    fn take_rows(&self, to: &Database, first: u64, last: u64) -> Result<(), Fault> {
        let mut rows = vec![];
        let is_whole = self
            .database
            .walk_rest::<Row>(first, last, |_, row| rows.extend(row))?;
        self.notes(is_whole && rows.iter().all(is_edit));
        take_missing(to, &rows)
    }
}

fn is_script(copy: &Copy) -> bool {
    !matches!(unpack_copy(&copy.data), Err(Unreadable::Damaged(_)))
}

fn is_edit(row: &Row) -> bool {
    !matches!(Stored::from_row(row), Err(Unreadable::Damaged(_)))
}

/// Puts in those edits that are not there yet.
fn take_missing(to: &Database, rows: &[Row]) -> Result<(), Fault> {
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
        return Ok(());
    };
    let present = to.present(first.id, last.id)?;
    let missing = rows.iter().filter(|row| !present.holds(row.id));
    let mut missing = missing.filter(|row| is_edit(row));
    missing.try_for_each(|row| to.insert(row))
}

impl History {
    /// Takes over about so many edits from the file that was set aside, and returns what came to light: what is
    /// lost because it is nowhere to be read. `None` when all is done. A thousand take some milliseconds.
    /// The first portion takes longer, because all rows about files come with it, and so do those at the end,
    /// which look whether the edits between two full copies lead from one to the other. That is interrupted after
    /// a tenth of a second.
    pub fn take_over_some(&mut self, most: u64) -> Result<Option<Findings>, Fault> {
        self.open_old_files()?;
        let Some(before) = self.database.takes_over()? else {
            return Ok(None);
        };
        let Some(mut taking) = self.taking_over.take() else {
            return Ok(None);
        };
        let done = self.take_portion(&mut taking, before, most);
        // After a fault the files are looked at again from the start. What came over is not taken twice.
        if matches!(done, Ok(Some(_))) {
            self.taking_over = Some(taking);
        }
        done
    }

    /// Opens the files that something is still to come over from, unless they are open. From then on it does
    /// not matter if somebody deletes them.
    pub(super) fn open_old_files(&mut self) -> Result<(), Fault> {
        if self.taking_over.is_none()
            && let Some(before) = self.database.takes_over()?
        {
            let (number, newest) = (self.database.number(), before.saturating_sub(1));
            self.taking_over = Some(TakingOver::find(&self.folder, number, newest)?);
        }
        Ok(())
    }

    fn take_portion(
        &mut self,
        taking: &mut TakingOver,
        before: u64,
        most: u64,
    ) -> Result<Option<Findings>, Fault> {
        // Even without any edits there may be files, sessions and other drafts.
        if before > taking.first || !taking.has_begun {
            // Without anything to take from, all of it is lost.
            let most = if taking.remains.is_empty() {
                before
            } else {
                most.clamp(1, HIGHEST >> 32) << taking.empty.min(32)
            };
            let first = before.saturating_sub(most).max(taking.first);
            let found = self.database.at_once(|database| {
                let mut found = Findings::default();
                if !taking.has_begun {
                    taking.begin(database, &mut found)?;
                }
                let is_last = first == taking.first;
                let next = if is_last { 0 } else { first };
                taking.take_copies(database, next, &mut found)?;
                if let Some(last) = before.checked_sub(1).filter(|last| *last >= first) {
                    taking.take_edits(database, first, last, &mut found)?;
                }
                taking.write_down(database, &mut found)?;
                database.set_meta(about::TAKES_OVER, &next.to_string())?;
                Ok(found)
            })?;
            taking.has_begun = true;
            return Ok(Some(found));
        }
        if taking.doubtful.is_none() {
            taking.doubtful = Some(doubtful_copies(&self.database)?);
        }
        if let Some(mut settling) = taking.settling.take() {
            if settling.go_on(&mut self.database)? {
                taking.settling = Some(settling);
            }
            return Ok(Some(Findings::default()));
        }
        if let Some((draft, after)) = taking.doubtful.as_mut().and_then(Vec::pop) {
            taking.settling = Settling::begin(&mut self.database, draft, after)?;
            return Ok(Some(Findings::default()));
        }
        self.end_taking_over(taking)?;
        Ok(None)
    }

    /// All edits are here, and it is only looked at whether they lead from one full copy to the next.
    pub(super) fn is_settling(&self) -> bool {
        let taking = self.taking_over.as_ref();
        taking.is_some_and(|taking| taking.doubtful.is_some())
    }

    fn end_taking_over(&mut self, taking: &mut TakingOver) -> Result<(), Fault> {
        let keeps = self.database.numbers_in(about::KEEPS)?;
        // The old files have to be closed before they can go, and what came from them has to be on the
        // disk.
        taking.remains.clear();
        self.flusher()?.finish(self.database.reach())?;
        // The next one would take its place.
        if let Some(number) = taking.second_copy.filter(|_| keeps.holds(SECOND_COPY)) {
            self.folder.set_second_copy_aside(number)?;
        }
        let old = taking.old.iter();
        for (_, path) in old.filter(|(number, _)| !keeps.holds(u64::from(*number))) {
            // What stays behind does no harm, and erasing removes it.
            let _ = self.folder.remove_database(path);
        }
        self.folder.flush_names()?;
        // What does not work now is tried again at every opening.
        self.clear()?;
        self.database.remove_meta(about::TAKES_OVER)
    }
}

/// The full copies of which it has to be found out whether the edits before them lead to them: where a
/// history began anew because of the trouble, behind every gap, and where the one before is lost.
fn doubtful_copies(database: &Database) -> Result<Vec<(DraftId, u64)>, Fault> {
    let lost = database.lost();
    let is_gap = |from: u64, to: u64| lost.missing(from, to).count() < to + 1 - from;
    let mut doubtful = vec![];
    let mut before = None;
    for (draft, after, starts) in database.beginnings()? {
        let older = before
            .replace((draft, after))
            .filter(|(own, _)| *own == draft);
        let is_doubtful = match older {
            Some((_, older)) => starts || is_gap(older + 1, after),
            None => !starts,
        };
        if is_doubtful {
            doubtful.push((draft, after));
        }
    }
    Ok(doubtful)
}

impl Settling {
    /// `None` if it is known already.
    fn begin(database: &mut Database, draft: DraftId, after: u64) -> Result<Option<Self>, Fault> {
        let copy = database.copy_at(draft, after)?;
        let mut room = Room::default();
        let reading = stretch_before(database, draft, &copy).and_then(|stretch| {
            Ok(stretch
                .map(|stretch| stretch.start(&mut room))
                .transpose()?)
        });
        match reading {
            Ok(Some(reading)) => Ok(Some(Self {
                copy,
                reading,
                room,
            })),
            Ok(None) => settle_copy(database, copy, Ok(false)).map(|()| None),
            Err(fault) => settle_copy(database, copy, Err(fault)).map(|()| None),
        }
    }

    /// Goes through some more of the edits, and says whether there are any left.
    fn go_on(&mut self, database: &mut Database) -> Result<bool, Fault> {
        let until = Instant::now() + A_WHILE;
        let is_early = || Instant::now() < until;
        let is_more = self.reading.go_on(&mut self.room, &is_early);
        if let Ok(true) = is_more {
            return Ok(true);
        }
        // It is the same script and as many commands have led to it. Then nothing is missing, whatever numbers
        // are.
        let leads_to_it = is_more.and_then(|_| {
            let (last, copied) = (self.reading.document(), unpack_copy(&self.copy.data)?);
            Ok(last == &copied && last.version() == copied.version())
        });
        let leads_to_it = leads_to_it.map_err(Fault::from);
        settle_copy(database, self.copy.clone(), leads_to_it).map(|()| false)
    }
}

/// Writes down whether the edits before a full copy lead to it.
fn settle_copy(
    database: &mut Database,
    copy: Copy,
    leads_to_it: Result<bool, Fault>,
) -> Result<(), Fault> {
    let leads_to_it = match leads_to_it {
        // Whatever an app of a later version has written there, it knows better.
        Err(Fault::Newer(_)) => return Ok(()),
        // Nobody could go on from there.
        Err(Fault::Damaged(_)) => false,
        leads_to_it => leads_to_it?,
    };
    if copy.starts == leads_to_it {
        database.put(&Copy {
            starts: !leads_to_it,
            ..copy
        })?;
    }
    Ok(())
}

fn stretch_before(
    database: &Database,
    draft: DraftId,
    copy: &Copy,
) -> Result<Option<Stretch>, Fault> {
    let Some(before) = copy.after.checked_sub(1) else {
        return Ok(None);
    };
    let stretch = database.stretch(draft, before)?;
    let Some(mut stretch) = stretch.map(|stretch| stretch.up_to(copy.after)) else {
        return Ok(None);
    };
    while database.fetch(&mut stretch, 5_000)? {}
    Ok(Some(stretch))
}
