// SPDX-License-Identifier: GPL-3.0-or-later
//! After trouble a new file is begun at once, and what is in the old one comes over a little at a time,
//! the newest first. What is damaged there may still be in the second copy.

use std::cmp::Reverse;
use std::path::PathBuf;

use ecrit_core::DraftId;

use super::Fault;
use super::database::{Database, about, forgive_damage};
use super::folder::{Folder, Reach};
use super::format::{Row, Stored, Unreadable, unpack_copy};
use super::numbers::{HIGHEST, Numbers};
use super::open::History;
use super::rows::{Copy, FileRow, Pack, Sitting};

/// What came of taking over one portion.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Taken {
    /// Edits that are nowhere to be read.
    pub lost: Numbers,
    /// How many rows about script files are nowhere to be read.
    pub lost_files: u64,
}

/// The files that there is something to take over from, and how far that is.
#[derive(Debug)]
pub(super) struct TakingOver {
    /// The newest comes first. Where two have the same edit, it is taken from the first.
    remains: Vec<Remains>,
    /// The files that are not needed any more when everything has come over.
    old: Vec<PathBuf>,
    /// A file is there of which a whole table cannot be read, or nothing at all.
    has_unusable: bool,
    /// The number of the first edit that has to be somewhere. Earlier ones were erased.
    first: u64,
    /// The first file since something was erased. What is in older ones must not come back.
    clears: Option<u64>,
    /// The highest number that an edit from there can have.
    newest: u64,
    /// The edits that were known to be lost before.
    known_lost: Numbers,
    /// How many rows about files are missing.
    lost_files: u64,
    has_begun: bool,
    /// So many portions one after another had nothing in them. Each one is twice as wide as the one before,
    /// or a number that makes no sense would keep this busy for ever.
    empty: u32,
    /// The full copies that are still to be looked at when all edits are here.
    doubtful: Option<Vec<(DraftId, u64)>>,
}

/// One file that is not used any more.
#[derive(Debug)]
struct Remains {
    database: Database,
    /// The first edit of every pack.
    packs: Vec<u64>,
    /// The key of every full copy, and the edit after which it is.
    copies: Vec<(u64, u64)>,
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
            old: old.iter().map(|(_, path)| path.clone()).collect(),
            has_unusable: false,
            first: 1,
            clears: None,
            newest,
            known_lost: Numbers::default(),
            lost_files: 0,
            has_begun: false,
            empty: 0,
            doubtful: None,
        };
        for (number, path) in &old {
            if taking
                .clears
                .is_some_and(|first| u64::from(*number) < first)
            {
                continue;
            }
            let remains = Remains::of(path, *number, newest)?;
            if let Some(remains) = &remains {
                let clears = remains.database.clears().ok().flatten();
                taking.clears = taking.clears.max(clears);
            }

            let is_whole = |remains: &Remains| remains.database.has_all_tables();
            taking.has_unusable |= !remains.as_ref().is_some_and(is_whole);
            taking.remains.extend(remains);
        }
        if listing.has_second_copy {
            let remains = Remains::of(&folder.second_copy(), 0, newest)?;
            let number = |remains: &Remains| remains.database.number_in(about::NUMBER).ok()?;
            let is_newer = |remains: &Remains| number(remains) >= taking.clears;
            taking.remains.extend(remains.filter(is_newer));
        }
        let mut first = None;
        for remains in &taking.remains {
            first = first.into_iter().chain(remains.first()?).min();
        }
        taking.first = first.unwrap_or(1);
        Ok(taking)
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

    /// Sessions, files and what is known to be lost. That is little, and it is needed soon.
    fn begin(&mut self, to: &mut Database) -> Result<(), Fault> {
        let mut sessions: Vec<Sitting> = vec![];
        for remains in &self.remains {
            let from = &remains.database;
            if let Ok(Some(lost)) = from.meta(about::LOST) {
                let lost: Numbers = lost.parse().unwrap_or_default();
                lost.runs()
                    .iter()
                    .for_each(|(first, last)| self.known_lost.add(*first, *last));
            }
            from.walk_rest::<Sitting>(0, u64::MAX, |_, sitting| {
                let is_known = |s: &Sitting| sessions.iter().any(|k| k.session == s.session);
                sessions.extend(sitting.filter(|sitting| !is_known(sitting)));
            })?;
        }
        let here = to.sessions()?;
        sessions.retain(|old| here.iter().all(|sitting| sitting.session != old.session));
        sessions.extend(here);
        to.set_sessions(&sessions)?;
        if let Some(first) = self.clears {
            to.set_meta(about::CLEARS, &first.to_string())?;
        }
        to.add_lost(&self.known_lost)?;
        self.take_files(to)
    }

    fn take_files(&mut self, to: &mut Database) -> Result<(), Fault> {
        let here = |to: &Database| -> Result<Numbers, Fault> {
            let mut here = Numbers::default();
            for (id, _) in to.keys::<FileRow>("id", u64::MAX)? {
                here.add(id, id);
            }
            Ok(here)
        };
        for remains in &self.remains {
            let known = here(to)?;
            let mut taken = Ok(());
            let is_new = |row: &FileRow| !known.holds(row.id);
            remains
                .database
                .walk_rest::<FileRow>(0, u64::MAX, |_, row| {
                    if let (Some(row), Ok(())) = (row.filter(is_new), &taken) {
                        taken = to.insert(&row);
                    }
                })?;
            taken?;
        }
        let here = here(to)?;
        let last = here.last().unwrap_or(0).max(to.newest_file());
        self.lost_files = here.missing(1, last).count();
        to.look_again()
    }

    /// Takes the full copies that the edits from one on may need, and all later ones.
    fn take_copies(&mut self, to: &Database, first: u64) -> Result<(), Fault> {
        for remains in &mut self.remains {
            let copies = std::mem::take(&mut remains.copies);
            let (now, later): (Vec<_>, Vec<_>) = copies
                .into_iter()
                .partition(|(_, after)| after + 1 >= first);
            remains.copies = later;
            for (key, _) in now {
                let Some(copy) = remains.copy(key)? else {
                    continue;
                };
                // One that nobody can read would only be in the way of an earlier one.
                let is_none = matches!(unpack_copy(&copy.data), Err(Unreadable::Damaged(_)));
                if !is_none && !to.has_copy(&copy)? {
                    to.insert(&copy)?;
                }
            }
        }
        Ok(())
    }

    /// Takes the edits of a range, and returns those that are nowhere. Takes note of whether there were any.
    fn take_edits(&mut self, to: &mut Database, first: u64, last: u64) -> Result<Numbers, Fault> {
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
        let lost = present.missing(first, last).without(&self.known_lost);
        to.add_lost(&lost)?;
        Ok(lost)
    }
}

impl Remains {
    /// `None` if nothing can be read of a file.
    fn of(path: &std::path::Path, number: u32, newest: u64) -> Result<Option<Self>, Fault> {
        let looked = Database::look_at_remains(path, number).and_then(|database| {
            let packs = database.keys::<Pack>("first_id", newest)?;
            let copies = database.keys::<Copy>("after_id", u64::MAX)?;
            let mut remains = Self {
                packs: packs.into_iter().map(|(first, _)| first).collect(),
                copies: vec![],
                database,
            };
            for (key, after) in copies {
                if after <= newest && remains.is_after(key, after)? {
                    remains.copies.push((key, after));
                }
            }
            Ok(remains)
        });
        match looked {
            Err(Fault::Damaged(_) | Fault::Newer(_)) => Ok(None),
            looked => looked.map(Some),
        }
    }

    /// The number of the first edit. A history that was erased begins with a full copy, and the edits after
    /// it are all there.
    fn first(&self) -> Result<Option<u64>, Fault> {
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
        match self.database.is_indexed(key, after) {
            Ok(true) => return Ok(true),
            other => forgive_damage(other.map(|_| ()))?,
        }
        Ok(self.copy(key)?.is_some_and(|copy| copy.after == after))
    }

    /// A pack, if it can be read.
    fn pack(&self, key: u64) -> Result<Option<Pack>, Fault> {
        let mut found = None;
        let walked = self.database.walk::<Pack>(key, key, |_, pack| {
            found = pack;
            false
        });
        forgive_damage(walked)?;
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
                None => self.database.rest_of_pack(key)?,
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
        self.database
            .walk_rest::<Row>(first, last, |_, row| rows.extend(row))?;
        take_missing(to, &rows)
    }
}

/// Puts in those edits that are not there yet.
fn take_missing(to: &Database, rows: &[Row]) -> Result<(), Fault> {
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
        return Ok(());
    };
    let present = to.present(first.id, last.id)?;
    let is_edit = |row: &Row| !matches!(Stored::from_row(row), Err(Unreadable::Damaged(_)));
    let missing = rows.iter().filter(|row| !present.holds(row.id));
    let mut missing = missing.filter(|row| is_edit(row));
    missing.try_for_each(|row| to.insert(row))
}

impl History {
    /// Takes over about so many edits from the file that was set aside, and returns what is lost because it
    /// is nowhere to be read. `None` when all is done. A thousand take some milliseconds.
    /// The first portion takes longer, because all rows about files come with it, and so do some at the end,
    /// which look whether the edits between two full copies lead from one to the other.
    pub fn take_over_some(&mut self, most: u64) -> Result<Option<Taken>, Fault> {
        let Some(before) = self.database.takes_over()? else {
            return Ok(None);
        };
        let mut taking = match self.taking_over.take() {
            Some(taking) => taking,
            None => {
                let newest = before.saturating_sub(1);
                TakingOver::find(&self.folder, self.database.number(), newest)?
            }
        };
        let done = self.take_portion(&mut taking, before, most);
        // After a fault the files are looked at again from the start. What came over is not taken twice.
        if matches!(done, Ok(Some(_))) {
            self.taking_over = Some(taking);
        }
        done
    }

    fn take_portion(
        &mut self,
        taking: &mut TakingOver,
        before: u64,
        most: u64,
    ) -> Result<Option<Taken>, Fault> {
        // Even without any edits there may be files, sessions and other drafts.
        if before > taking.first || !taking.has_begun {
            // Without anything to take from, all of it is lost.
            let most = if taking.remains.is_empty() {
                before
            } else {
                most.clamp(1, HIGHEST >> 32) << taking.empty.min(32)
            };
            let first = before.saturating_sub(most).max(taking.first);
            let lost = self.database.at_once(|database| {
                if !taking.has_begun {
                    taking.begin(database)?;
                }
                let is_last = first == taking.first;
                taking.take_copies(database, if is_last { 0 } else { first })?;
                let lost = match before.checked_sub(1) {
                    Some(last) if last >= first => taking.take_edits(database, first, last)?,
                    _ => Numbers::default(),
                };
                let next = if is_last { 0 } else { first };
                database.set_meta(about::TAKES_OVER, &next.to_string())?;
                Ok(lost)
            })?;
            // They come with the first portion.
            let is_first = !std::mem::replace(&mut taking.has_begun, true);
            let lost_files = if is_first { taking.lost_files } else { 0 };
            return Ok(Some(Taken { lost, lost_files }));
        }
        if taking.doubtful.is_none() {
            taking.doubtful = Some(doubtful_copies(&self.database)?);
        }
        if let Some((draft, after)) = taking.doubtful.as_mut().and_then(Vec::pop) {
            settle_copy(&mut self.database, draft, after)?;
            return Ok(Some(Taken::default()));
        }
        self.end_taking_over(taking)?;
        Ok(None)
    }

    fn end_taking_over(&mut self, taking: &mut TakingOver) -> Result<(), Fault> {
        let is_whole = self.database.lost().without(&taking.known_lost).is_empty()
            && taking.lost_files == 0
            && !self.keeps_old
            && !taking.has_unusable;
        // The old files have to be closed before they can go, and what came from them has to be on the
        // disk.
        taking.remains.clear();
        self.flusher()?.finish(self.database.reach())?;
        if is_whole {
            for path in &taking.old {
                // What stays behind does no harm, and erasing removes it.
                let _ = self.folder.remove_database(path);
            }
            self.folder.flush_names()?;
        }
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

/// Finds out whether the edits before a full copy lead to it, and writes that down.
fn settle_copy(database: &mut Database, draft: DraftId, after: u64) -> Result<(), Fault> {
    let copy = database.copy_at(draft, after)?;
    let leads_to_it = match leads_to(database, draft, &copy) {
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

fn leads_to(database: &Database, draft: DraftId, copy: &Copy) -> Result<bool, Fault> {
    let before = copy.after.checked_sub(1);
    let stretch = before.map(|before| database.stretch(draft, before));
    let Some(stretch) = stretch.transpose()?.flatten() else {
        return Ok(false);
    };
    let mut stretch = stretch.up_to(copy.after);
    while database.fetch(&mut stretch, 5_000)? {}
    let document = unpack_copy(&copy.data)?;
    let (past, _) = stretch.read()?;
    // It is the same script and as many commands have led to it. Then nothing is missing, whatever numbers
    // are.
    let last = past.document();
    Ok(last == &document && last.version() == document.version())
}
