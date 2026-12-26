// SPDX-License-Identifier: GPL-3.0-or-later
//! After trouble a new file is begun at once, and what is in the old one comes over a little at a time,
//! the newest first. What is damaged there may still be in the second copy.

use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ecrit_core::{Document, Project};

use super::Fault;
use super::database::{Database, about};
use super::findings::{Findings, LostCopies, OTHERS, SPOILED};
use super::folder::{Folder, Listing, Reach, SetAside, Step, is_plain};
use super::format::{Row, Stored, Unreadable};
use super::numbers::{HIGHEST, Numbers};
use super::open::{History, is_same_project};
use super::point::Point;
use super::rows::{Copy, FileRow, Kept, Meta, Pack, PointRow, Sitting};
use super::stretch::{Reading, Room, Stretch, WORK, work_of_noting};

/// So many edits are looked at to find one that two files have and that can be read in both.
const TRIES: usize = 1_000;

/// The files that there is something to take over from, and how far that is.
#[derive(Debug)]
pub(super) struct TakingOver {
    /// The newest comes first. Where two have the same edit, it is taken from the first.
    remains: Vec<Remains>,
    /// There is a file that has other edits than these under the same numbers, or edits that nobody here has made.
    /// Nothing is taken from it that is not in both, and all files stay.
    has_others: bool,
    /// The files that nothing is taken from because of that.
    others: Vec<PathBuf>,
    /// The files with their numbers. Those that need not stay go when everything has come over.
    old: Vec<(u32, PathBuf)>,
    /// The number of the second copy, if there is one.
    second_copy: Option<u32>,
    /// The files that stay because one of them, or a table in it, cannot be read at all. It might have said
    /// that earlier ones have to stay, so all of those do.
    unusable: Numbers,
    /// The ID of our project, if anything says it.
    project: Option<String>,
    /// The number of the first edit that has to be somewhere. Earlier ones were erased.
    first: u64,
    /// The first file since something was erased. What is in older ones must not come back.
    clears: Option<u64>,
    /// The erasing that the app was told about.
    clears_told: Option<u64>,
    /// The highest number that an edit from there can have.
    newest: u64,
    known: Known,
    has_begun: bool,
    /// So many portions one after another had nothing in them. Each one is twice as wide as the one before,
    /// or a number that makes no sense would keep this busy for ever.
    empty: u32,
    /// What is still to be looked at when everything is here.
    last_look: Option<LastLook>,
    settling: Option<Settling>,
}

/// What is looked at when everything has come over, one after another.
#[derive(Debug)]
struct LastLook {
    /// The runs of edits that are lost. Something of a torn edit may stand beside one of them.
    gaps: Vec<(u64, u64)>,
    /// The next point of which it is looked whether it has all its copies.
    next_point: Option<u64>,
    /// The points of which it has to be found out whether the edits before them lead to them.
    doubtful: Option<Vec<u64>>,
    effort: Effort,
}

/// What may still be done to find out which points the edits lead to. It grows with the size of the file, because in one
/// that someone has made to do harm a hundred bytes are a point, and a project of any size may be read for it and get a
/// copy.
#[derive(Debug)]
struct Effort {
    /// See [`Document::work`](ecrit_core::Document::work).
    work: u64,
    /// The bytes of the copies that may still be written.
    copies: u64,
}

impl Effort {
    /// A point where the history begins anew has a copy of everything, of 16 bytes for each paragraph at the least, because
    /// so much of its ID cannot be packed. Reading it back is some 10,000 for each of them. So for every such point that
    /// Écrit has written there is far more than it takes.
    fn for_file(size: u64) -> Self {
        Self {
            work: WORK + size.saturating_mul(20_000),
            copies: (64 << 20) + size.saturating_mul(8),
        }
    }

    fn takes(&mut self, work: u64) {
        self.work = self.work.saturating_sub(work);
    }

    /// What it takes to read a project from its copies, and to make them anew. That goes by its text too.
    fn copies(&mut self, project: &Project) {
        let paras = project.documents().flat_map(Document::paragraphs);
        let text = paras.map(|para| para.text.len()).sum::<usize>();
        self.takes(COPYING * (work_of_noting(project) + text as u64));
    }

    fn reads(&mut self, room: &Room) {
        self.takes(room.work + COPYING * room.taken);
    }
}

/// To read a byte from the file, or a paragraph, is so many times the work of moving it.
const COPYING: u64 = 50;

/// A point of which it is being found out whether the edits before it lead to it.
#[derive(Debug)]
struct Settling {
    row: PointRow,
    project: Project,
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
    lost_copies: LostCopies,
    keeps: Numbers,
}

/// One file that is not used any more.
#[derive(Debug)]
struct Remains {
    database: Database,
    /// Its number, if it is not the second copy.
    number: Option<u32>,
    /// Nothing that comes after this edit is taken from it.
    newest: u64,
    /// Everything that was looked at could be read.
    is_whole: Cell<bool>,
    /// The first edit of every pack.
    packs: Vec<u64>,
    /// The edits that it says it has, whether they can be read or not.
    edits: Numbers,
    /// The key of every full copy, and the edit after which it is.
    copies: Vec<(u64, u64)>,
    /// Those that cannot be read, where that number is not to be believed.
    doubtful: Vec<(u64, u64)>,
    /// The document of each, by its key, if the index says it.
    parts: HashMap<u64, String>,
    /// The edit after which each point is.
    points: Vec<u64>,
}

/// Edits with their numbers, in a file of which it is to be found out whether it is of the same history.
trait Edits {
    /// The edits that it says it has.
    fn numbers(&self) -> &Numbers;

    /// The edit with a number. If it cannot be read, the number up to which to look for another one.
    fn edit(&self, number: u64) -> Result<Result<Row, u64>, Fault>;
}

fn is_same_edit(one: &Row, other: &Row) -> bool {
    let who = |row: &Row| (row.session.clone(), row.seq, row.at_ms);
    who(one) == who(other)
}

/// Compares two files under the highest number that an edit has in both, and says which that is and whether it is
/// the same edit. A session has a random ID, and only one history goes on with it. So when two copies of a history
/// have gone different ways, they never have the same edit again: what is before one that both have is the same,
/// and nobody knows about what is behind it. `None` if they have no edit with the same number.
fn compare(one: &dyn Edits, other: &dyn Edits) -> Result<Option<(u64, bool)>, Fault> {
    let mut to = HIGHEST;
    for _ in 0..TRIES {
        let Some(number) = one.numbers().last_in_both(other.numbers(), to) else {
            return Ok(None);
        };
        to = match (one.edit(number)?, other.edit(number)?) {
            (Ok(one), Ok(other)) => {
                return Ok(Some((number, is_same_edit(&one, &other))));
            }
            (Err(to), Ok(_)) | (Ok(_), Err(to)) => to,
            (Err(one), Err(other)) => one.min(other),
        };
    }
    Ok(None)
}

/// The file that they are taken over into.
struct Here<'a> {
    database: &'a Database,
    edits: Numbers,
}

impl<'a> Here<'a> {
    fn of(database: &'a Database) -> Result<Self, Fault> {
        let edits = database.present(0, HIGHEST)?;
        Ok(Self { database, edits })
    }

    /// Whether nobody has written anything into it.
    fn is_empty(&self) -> bool {
        self.edits.is_empty() && self.database.has_anything() == Ok(false)
    }

    /// Whether there is a full copy of the same document after the same edit as one with this key in a file.
    fn has_copy(&self, of: &Remains, key: u64, after: u64) -> Result<bool, Fault> {
        let part = of.parts.get(&key);
        part.map_or(Ok(false), |part| self.database.has_copy(part, after))
    }
}

impl Here<'_> {
    /// Whether all edits, points and full copies of a file are here too.
    fn has_all_of(&self, remains: &Remains) -> Result<bool, Fault> {
        let is_same =
            remains.edits.is_empty() || matches!(compare(remains, self)?, Some((_, true)));
        if !remains.is_whole.get() || !is_same || !remains.edits.without(&self.edits).is_empty() {
            return Ok(false);
        }
        for (key, after) in &remains.copies {
            if !self.has_copy(remains, *key, *after)? {
                return Ok(false);
            }
        }
        for after in &remains.points {
            if !self.database.has_point(*after)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

impl Edits for Here<'_> {
    fn numbers(&self) -> &Numbers {
        &self.edits
    }

    fn edit(&self, number: u64) -> Result<Result<Row, u64>, Fault> {
        let found = self.database.edit(number)?;
        Ok(found.ok_or(number.saturating_sub(1)))
    }
}

impl Edits for Remains {
    fn numbers(&self) -> &Numbers {
        &self.edits
    }

    fn edit(&self, number: u64) -> Result<Result<Row, u64>, Fault> {
        if let Some(row) = self.database.readable::<Row>(number)? {
            return Ok(Ok(row));
        }
        let behind = self.packs.partition_point(|first| *first <= number);
        let Some(first) = behind.checked_sub(1).map(|at| self.packs[at]) else {
            return Ok(Err(number.saturating_sub(1)));
        };
        let Some(rows) = self.pack(first)?.and_then(|pack| pack.rows().ok()) else {
            // None of the others in it can be read either.
            return Ok(Err(first.saturating_sub(1)));
        };
        let found = rows.into_iter().find(|row| row.id == number);
        Ok(found.ok_or(number.saturating_sub(1)))
    }
}

/// The numbers of the files that led to a history: the one whose place it took, the one before that, and so on.
pub(super) struct Led {
    numbers: Vec<u32>,
    /// Below this nothing is known, because the file with this number is gone or does not say what was before it.
    known_from: u32,
}

impl Led {
    pub fn to(folder: &Folder, listing: &Listing, to: &Database) -> Self {
        let before = |database: &Database| {
            let said = database.meta(about::FOLLOWS).ok().flatten()?;
            Some(said.parse::<u32>().ok())
        };
        let mut led = Self {
            numbers: vec![],
            known_from: to.number(),
        };
        let mut next = before(to);
        while let Some(Some(number)) = next {
            led.numbers.push(number);
            led.known_from = number;
            let mut aside = listing.set_aside.iter().filter(|aside| !aside.is_other);
            let aside = aside.find(|aside| aside.number == number);
            let path = aside.map_or_else(|| folder.history(number), |aside| aside.path.clone());
            let looked = path
                .exists()
                .then(|| Database::look_at_remains(&path, number).ok());
            next = looked.flatten().and_then(|database| before(&database));
            // Each of them has a lower number than the next. Anything else could go round for ever.
            next = next.filter(|before| before.is_none_or(|before| before < number));
        }
        if next.is_some() {
            // There was nothing before the last one.
            led.known_from = 0;
        }
        led
    }

    /// Whether somebody has put the history with this number there, which stands in the folder as if it were used.
    pub fn is_other(&self, number: u32) -> bool {
        number >= self.known_from && !self.numbers.contains(&number)
    }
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
    /// highest number that an edit can have. `to` is what they are to be taken over into, if it is there yet.
    pub fn find(
        folder: &Folder,
        below: u32,
        newest: u64,
        to: Option<&Database>,
    ) -> Result<Self, Fault> {
        folder.finish_setting_aside()?;
        let listing = folder.list()?;
        let led = to.map(|to| Led::to(folder, &listing, to));
        let is_other = |number| led.as_ref().is_some_and(|led| led.is_other(number));
        let aside = listing.set_aside.into_iter();
        let mut old: Vec<_> = aside
            .map(|aside| (aside.is_other, aside.number, aside.path))
            .collect();
        let others = listing.histories.into_iter().filter(|n| *n < below);
        old.extend(others.map(|number| (is_other(number), number, folder.history(number))));
        // Those that somebody has put there come last, so that everything is taken from our own if it can be.
        // One that was written once more has its place before the one that it was written for.
        old.sort_by_key(|(is_other, number, _)| (*is_other, Reverse(*number)));
        let ids = old.iter().filter(|(is_other, ..)| !is_other);
        let mut ids: Vec<_> = ids
            .map(|(_, number, path)| (path.clone(), *number))
            .collect();
        if listing.has_second_copy {
            // It is a copy of the newest one, and says more than an older one.
            ids.insert(ids.len().min(1), (folder.second_copy(), 0));
        }
        let mut ids = ids.iter().filter_map(|(path, number)| {
            Database::look_at_remains(path, *number)
                .ok()?
                .known_project()
        });
        let mut taking = Self {
            project: to.and_then(Database::known_project).or_else(|| ids.next()),
            remains: vec![],
            has_others: false,
            others: vec![],
            old: vec![],
            second_copy: None,
            unusable: Numbers::default(),
            first: 1,
            clears: None,
            clears_told: None,
            newest,
            known: Known::default(),
            has_begun: false,
            empty: 0,
            last_look: None,
            settling: None,
        };
        let to = to.map(Here::of).transpose()?;
        for (is_other, number, path) in old {
            taking.old.push((number, path.clone()));
            let is_erased = taking.clears.is_some_and(|first| u64::from(number) < first);
            if is_erased && !is_other {
                continue;
            }
            let remains = Remains::of(&path, Some(number), newest)?;
            let is_usable = |remains: &Remains| remains.database.has_all_tables();
            if !remains.as_ref().is_some_and(is_usable) {
                taking.unusable.add(1, u64::from(number));
            }
            let Some(remains) = remains else {
                continue;
            };
            let clears = remains.database.clears().ok().flatten();
            let told = remains.database.number_in(about::CLEARS_TOLD);
            if taking.add(remains, is_other, to.as_ref())? && !is_other {
                taking.clears = taking.clears.max(clears);
                taking.clears_told = taking.clears_told.max(told.ok().flatten());
            }
        }
        if listing.has_second_copy {
            let remains = Remains::of(&folder.second_copy(), None, newest)?;
            let number = |remains: &Remains| remains.database.number_in(about::NUMBER).ok()?;
            let own = remains.as_ref().and_then(number);
            if own >= taking.clears {
                let own = own.and_then(|own| u32::try_from(own).ok());
                taking.second_copy = Some(own.unwrap_or(1).max(1));
                if let Some(remains) = remains {
                    taking.add(remains, false, to.as_ref())?;
                }
            }
        }
        taking.first = taking.first_of_all()?;
        Ok(taking)
    }

    /// Takes a file in, unless it is of another history. Says whether it was taken in.
    fn add(
        &mut self,
        remains: Remains,
        is_other: bool,
        to: Option<&Here<'_>>,
    ) -> Result<bool, Fault> {
        // Up to there it is the same as the others.
        let mut same_to = None;
        let others = self.remains.iter().map(|known| known as &dyn Edits);
        for known in others.chain(to.map(|to| to as &dyn Edits)) {
            match compare(&remains, known)? {
                Some((number, true)) => same_to = same_to.max(Some(number)),
                Some((_, false)) => return Ok(self.leaves_out(&remains)),
                None => {}
            }
        }
        // One that has an edit of ours is ours, whatever else it says.
        if same_to.is_none() && is_of_another_project(self.project.as_deref(), &remains.database) {
            return Ok(self.leaves_out(&remains));
        }
        let last = remains.edits.last().unwrap_or(0);
        // Without anything else it is all that there is.
        let is_first = self.remains.is_empty() && to.is_none_or(Here::is_empty);
        if !is_other || is_first {
            // Nobody has given out a number that is higher.
            let newest = self.newest.max(to.map_or(0, |to| to.database.newest()));
            self.has_others |= last > newest && remains.edit(last)?.is_ok();
            self.remains.push(remains);
            return Ok(true);
        }
        match same_to {
            // Somebody has gone on writing in a copy of the history, or the rest is missing here. It stays there.
            Some(same_to) if same_to < last => {
                self.has_others = true;
                let (path, number) = (remains.database.path().to_owned(), remains.number);
                drop(remains);
                self.remains.extend(Remains::of(&path, number, same_to)?);
            }
            Some(_) => self.remains.push(remains),
            None if self.knows_all_of(&remains, to)? => self.remains.push(remains),
            None => return Ok(self.leaves_out(&remains)),
        }
        Ok(true)
    }

    fn leaves_out(&mut self, remains: &Remains) -> bool {
        self.has_others = true;
        self.others.push(remains.database.path().to_owned());
        false
    }

    /// Whether a file has no edits, and no point and no full copy that is not in another one too.
    fn knows_all_of(&self, remains: &Remains, to: Option<&Here<'_>>) -> Result<bool, Fault> {
        if !remains.edits.is_empty() {
            return Ok(false);
        }
        for (key, after) in &remains.copies {
            let is_here = to.map(|to| to.has_copy(remains, *key, *after));
            let part = remains.parts.get(key);
            let mut others = self.remains.iter();
            if !is_here.transpose()?.unwrap_or(false)
                && !others.any(|known| known.says_copy(*after, part))
            {
                return Ok(false);
            }
        }
        for after in &remains.points {
            let is_here = to.map(|to| to.database.has_point(*after));
            let mut others = self.remains.iter();
            if !is_here.transpose()?.unwrap_or(false)
                && !others.any(|known| known.points.contains(after))
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub fn has_others(&self) -> bool {
        self.has_others
    }

    /// Whether the file at a path is of another history.
    pub fn is_other(&self, path: &Path) -> bool {
        self.others.iter().any(|other| other == path)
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
            let copied = remains.copies.iter().map(|(_, after)| *after);
            let copied = copied.chain(remains.points.iter().copied()).max();
            let packed = remains.last_packed()?.max(copied.unwrap_or(0));
            let (row, damaged) = remains.database.last_whole::<Row>()?;
            // Those that are known to be lost had their numbers too.
            let lost = remains.numbers_in(about::LOST)?.last().unwrap_or(0);
            let edit = packed.max(row.unwrap_or(packed) + damaged).max(lost);
            let (row, damaged) = remains.database.last_whole::<FileRow>()?;
            reach.edit = reach.edit.max(edit.min(HIGHEST));
            reach.file = reach.file.max((row.unwrap_or(0) + damaged).min(HIGHEST));
        }
        Ok(reach)
    }

    pub fn project(&self) -> String {
        self.project.clone().unwrap_or_default()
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
                    found.lost_copies.add_all(&remains.lost_copies()?);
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
                (about::KEEPS, &mut known.keeps),
            ] {
                known.add_all(&remains.numbers_in(key)?);
            }
            known.lost_copies.add_all(&remains.lost_copies()?);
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
            remains.look_around(self.first)?;
        }
        let here = to.sessions()?;
        sessions.retain(|old| here.iter().all(|sitting| sitting.session != old.session));
        sessions.extend(here);
        to.set_sessions(&sessions)?;
        if to.project()?.is_empty() {
            to.set_project(&self.project())?;
        }
        if let Some(first) = self.clears {
            to.set_meta(about::CLEARS, &first.to_string())?;
            if self.clears_told == self.clears {
                to.set_meta(about::CLEARS_TOLD, &first.to_string())?;
            }
        }
        if self.first > 1 {
            to.set_meta(about::FIRST, &self.first.to_string())?;
        }
        to.add_lost(&self.known.lost)?;
        to.add_lost_copies(&self.known.lost_copies)?;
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

    /// Takes the points and the full copies that the edits from one on may need, and all later ones.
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
                let copy = remains.database.readable::<Copy>(key)?.filter(is_document);
                remains.notes(copy.is_some());
                match copy {
                    Some(copy) if !to.has_copy(&copy.part.to_string(), copy.after)? => {
                        to.insert(&copy)?;
                    }
                    Some(_) => {}
                    None => unreadable.push((after, Some(remains.parts.remove(&key)))),
                }
            }
            if first == 0 {
                for (key, after) in std::mem::take(&mut remains.doubtful) {
                    unreadable.push((after, Some(remains.parts.remove(&key))));
                }
            }
            let points = std::mem::take(&mut remains.points);
            let (now, later) = points.into_iter().partition(|after| after + 1 >= first);
            remains.points = later;
            for after in now {
                let point = remains.database.readable::<PointRow>(after)?;
                let point = point.filter(is_overview);
                remains.notes(point.is_some());
                match point {
                    Some(point) if !to.has_point(after)? => to.insert_point(&point)?,
                    Some(_) => {}
                    None => unreadable.push((after, None)),
                }
            }
        }
        // Another file may have had it.
        for (after, copied) in unreadable {
            let lost = &mut found.lost_copies;
            match copied {
                Some(Some(part)) if to.has_copy(&part, after)? => {}
                Some(part) => lost.add_copy(part.and_then(|part| part.parse().ok()), after),
                None if to.has_point(after)? => {}
                None => {
                    lost.points.add(after, after);
                    if self.remains.iter().any(|remains| remains.began_anew(after)) {
                        lost.starts.add(after, after);
                    }
                }
            }
        }
        found.lost_copies = found.lost_copies.without(to.lost_copies());
        to.add_lost_copies(&found.lost_copies)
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
                remains.take_packs(to, first, last)?;
                remains.take_rows(to, first, last)?;
            }
        }
        let present = to.present(first, last)?;
        self.empty = if present.is_empty() {
            self.empty + 1
        } else {
            0
        };
        found.lost = present.missing(first, last);
        // Nothing may follow that is in a gap, and then nobody would look there.
        found.lost.add_all(&torn_at(to, last)?);
        found.lost = found.lost.without(&self.known.lost);
        to.add_lost(&found.lost)
    }

    /// Writes down what was found, and which files stay because of that. This has to be there as soon as what
    /// came over, or it would be forgotten when the app is killed.
    ///
    /// A file stays for good if something in it cannot be read. If something is missing, all of them do, because
    /// it may have vanished from any of them without a sign. All of them do too when one is of another history.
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
        let is_new = |number: &u64| !known.holds(*number);
        if numbers.clone().filter(is_new).any(|n| keeps.holds(n)) {
            found.add(told(SPOILED));
        }
        if self.has_others && numbers.clone().any(|n| is_new(&n)) {
            found.add(told(OTHERS));
        }
        if self.has_others || found.is_missing_something() {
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
    fn of(path: &Path, number: Option<u32>, newest: u64) -> Result<Option<Self>, Fault> {
        let looked = Database::look_at_remains(path, number.unwrap_or(0)).and_then(|database| {
            let (packs, has_all_packs) = database.keys::<Pack>("last_id")?;
            let mut edits = Numbers::default();
            for (id, _) in database.keys::<Row>("id")?.0 {
                edits.add(id, id);
            }
            for (first, last) in &packs {
                edits.add(*first, (*last).min(HIGHEST));
            }
            let (copies, has_all_copies) = database.keys::<Copy>("after_id")?;
            let mut indexed = database.indexed_copies()?;
            let (points, has_all_points) = database.keys::<PointRow>(PointRow::KEY)?;
            let points = points.into_iter().map(|(after, _)| after);
            let mut remains = Self {
                number,
                newest,
                is_whole: Cell::new(has_all_packs && has_all_copies && has_all_points),
                packs: packs.into_iter().map(|(first, _)| first).collect(),
                edits,
                copies: vec![],
                doubtful: vec![],
                parts: HashMap::new(),
                points: points.filter(|after| *after <= newest).collect(),
                database,
            };
            for (key, after) in copies {
                let known = indexed.remove(&key);
                let known_after = known.as_ref().map(|(_, after)| *after);
                let is_right = known_after == Some(after) || remains.is_after(key, after)?;
                if !is_right {
                    remains.doubtful.push((key, known_after.unwrap_or(after)));
                } else if after <= newest {
                    remains.copies.push((key, after));
                } else if !matches!(remains.database.readable::<Copy>(key)?, Some(copy) if is_document(&copy)) {
                    remains.doubtful.push((key, after));
                }
                remains.parts.extend(known.map(|(part, _)| (key, part)));
            }
            // Their rows are on a page that cannot be read.
            for (key, (part, after)) in indexed {
                remains.doubtful.push((key, after));
                remains.parts.insert(key, part);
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

    /// The number of the first edit that is there, or that a point or a full copy says there was. The edits after one
    /// are all there.
    fn lowest(&self) -> Result<Option<u64>, Fault> {
        let copied = self.copies.iter().map(|(_, after)| after);
        let mut first = copied.chain(&self.points).map(|after| after + 1).min();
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
        let copy = self.database.readable::<Copy>(key)?;
        Ok(copy.is_some_and(|copy| copy.after == after))
    }

    /// Whether it says that there is a full copy of a document after an edit.
    fn says_copy(&self, after: u64, part: Option<&String>) -> bool {
        let mut copies = self.copies.iter();
        part.is_some() && copies.any(|(key, own)| *own == after && self.parts.get(key) == part)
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

    /// The same for points and full copies.
    fn lost_copies(&self) -> Result<LostCopies, Fault> {
        match self.database.read_lost_copies() {
            Err(Fault::Damaged(_)) => {
                self.notes(false);
                Ok(LostCopies::default())
            }
            lost => lost,
        }
    }

    /// Whether the history began anew at a point that cannot be read. What it says of that may be wrong too, and then more is
    /// told than is gone.
    fn began_anew(&self, after: u64) -> bool {
        self.database.begins(after) == Ok(after)
    }

    /// Looks at the edits from which nothing is taken: those before the first, where only damaged ones can be,
    /// and those behind the last, which are still in memory.
    fn look_around(&self, first: u64) -> Result<(), Fault> {
        let newest = self.newest;
        let is_outside = |key: &&u64| **key < first || **key > newest;
        for &key in self.packs.iter().filter(is_outside) {
            self.pack(key)?;
        }
        let rows = |from, to| self.database.walk_rest::<Row>(from, to, |_, _| {});
        self.notes(first == 0 || rows(0, first - 1)?);
        let points = |from| {
            self.database
                .walk_rest::<PointRow>(from, u64::MAX, |_, _| {})
        };
        self.notes(newest == u64::MAX || (rows(newest + 1, u64::MAX)? && points(newest + 1)?));
        Ok(())
    }

    /// A pack, if it can be read.
    fn pack(&self, key: u64) -> Result<Option<Pack>, Fault> {
        let found = self.database.readable::<Pack>(key)?;
        self.notes(found.is_some());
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

    fn take_packs(&self, to: &Database, first: u64, last: u64) -> Result<(), Fault> {
        let newest = self.newest;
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
            .walk_rest::<Row>(first, last.min(self.newest), |_, row| rows.extend(row))?;
        self.notes(is_whole && rows.iter().all(is_edit));
        take_missing(to, &rows)
    }
}

fn told(what: &str) -> Findings {
    Findings {
        damaged: Some(what.to_owned()),
        ..Findings::default()
    }
}

fn is_document(copy: &Copy) -> bool {
    !matches!(copy.document(), Err(Unreadable::Damaged(_)))
}

fn is_overview(point: &PointRow) -> bool {
    !matches!(point.overview(), Err(Unreadable::Damaged(_)))
}

fn is_edit(row: &Row) -> bool {
    !matches!(Stored::from_row(row), Err(Unreadable::Damaged(_)))
}

/// Puts in those edits that are not there yet.
pub(super) fn take_missing(to: &Database, rows: &[Row]) -> Result<(), Fault> {
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
        return Ok(());
    };
    let present = to.present(first.id, last.id)?;
    let missing = rows.iter().filter(|row| !present.holds(row.id));
    let mut missing = missing.filter(|row| is_edit(row));
    missing.try_for_each(|row| to.insert_edit(row))
}

/// Whether a file says that it is of another project than one with this ID. If one of them does not say it, nobody knows.
fn is_of_another_project(project: Option<&str>, other: &Database) -> bool {
    project.is_some_and(|own| other.known_project().is_some_and(|other| own != other))
}

/// Whether a file has edits that a history would have too if it had come from that, or says that it is of another project.
pub(super) fn is_of_another(history: &Database, path: &Path) -> Result<bool, Fault> {
    let Some(remains) = Remains::of(path, None, HIGHEST)? else {
        return Ok(false);
    };
    let compared = compare(&remains, &Here::of(history)?)?;
    let is_another = || {
        let project = history.known_project();
        !remains.edits.is_empty() || is_of_another_project(project.as_deref(), &remains.database)
    };
    Ok(compared.map_or_else(is_another, |(_, is_same)| !is_same))
}

/// What the second copy is to the history beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SecondCopy {
    /// It is of the same history, or nothing can be said about it. The next one takes its place.
    Fine,
    /// It has edits that are not in the history any more.
    HasMore,
    /// It is of another history, and says that this is the number of that.
    IsOther(u32),
}

impl History {
    /// Compares the second copy with the history by the newest edit in it. That reads one pack of each, and takes about
    /// two milliseconds with 600,000 edits. Somebody may have put another history in the place of ours, or an older
    /// one, and what is left of ours would go with the next second copy.
    pub(super) fn look_at_second_copy(&self) -> Result<SecondCopy, Fault> {
        let copy = Database::look_at_remains(&self.folder.second_copy(), self.database.number());
        let newest = copy.and_then(|copy| {
            let packed = copy.last::<Pack>("first_id")?;
            let packed = packed.map_or(Ok(vec![]), |pack| pack.rows())?;
            let row = copy.last::<Row>("id")?.into_iter().chain(packed);
            let newest = row.max_by_key(|row| row.id);
            let project = self.database.known_project();
            let is_other = is_of_another_project(project.as_deref(), &copy);
            Ok((newest, copy.number_in(about::NUMBER)?, is_other))
        });
        let Ok((Some(newest), number, is_other)) = newest else {
            return Ok(SecondCopy::Fine);
        };
        if newest.id > self.database.newest() && !is_other {
            return Ok(SecondCopy::HasMore);
        }
        let own = self.database.edit(newest.id)?;
        let is_own = own.map_or(!is_other, |own| is_same_edit(&own, &newest));
        let number = number.and_then(|number| u32::try_from(number).ok());
        Ok(if is_own {
            SecondCopy::Fine
        } else {
            SecondCopy::IsOther(number.unwrap_or(self.database.number()))
        })
    }

    /// Looks at the files that were set aside and are not taken over: somebody has put them into the folder, or they
    /// were left behind. `new` are those that were found there just now. All others were looked at before if they
    /// are among those that stay. If there is anything in one that is not here, it is told. It stays in any case.
    pub(super) fn look_at_others(
        &mut self,
        new: &[PathBuf],
        findings: &mut Findings,
    ) -> Result<(), Fault> {
        let keeps = self.database.numbers_in(about::KEEPS)?;
        let mut looked = Numbers::default();
        let mut has_others = false;
        for SetAside { number, path, .. } in self.folder.list()?.set_aside {
            let number = u64::from(number);
            // There is nothing to lose in what is no file.
            if keeps.holds(number) && !new.contains(&path) || !is_plain(&path) {
                continue;
            }
            looked.add(number, number);
            if !has_others {
                let remains = Remains::of(&path, None, HIGHEST)?;
                let here = Here::of(&self.database)?;
                has_others = !remains.is_some_and(|remains| here.has_all_of(&remains) == Ok(true));
            }
        }
        if looked.is_empty() {
            return Ok(());
        }
        let found = if has_others {
            told(OTHERS)
        } else {
            Findings::default()
        };
        findings.add(found.clone());
        let written = self.database.at_once(|database| {
            database.add_numbers(about::KEEPS, &looked)?;
            database.add_found(&found)
        });
        match written {
            // On a full disk it is found once more at the next opening.
            Err(Fault::Full) => Ok(()),
            written => written,
        }
    }

    /// Takes over about so many edits from the file that was set aside, and returns what came to light: what is
    /// lost because it is nowhere to be read. `None` when all is done. A thousand take some milliseconds.
    /// The first portion takes longer, because all rows about files come with it, and so do those at the end,
    /// which look whether anything is torn or missing, and whether the edits between two points lead from one to the
    /// other. That is interrupted after a tenth of a second.
    pub fn take_over_some(&mut self, most: u64) -> Result<Option<Findings>, Fault> {
        self.open_old_files()?;
        let Some(before) = self.database.takes_over()? else {
            return Ok(None);
        };
        let Some(mut taking) = self.taking_over.take() else {
            return Ok(None);
        };
        let path = || Step::TakeOver(self.database.path().to_owned());
        self.folder.about_to(path)?;
        let done = self.take_portion(&mut taking, before, most);
        // After a fault the files are looked at again from the start. What came over is not taken twice.
        if matches!(done, Ok(Some(_))) {
            self.taking_over = Some(taking);
        }
        done
    }

    /// Leaves out what cannot be taken over, because nothing can be made of it a second time either. What is not here of the
    /// last `most` edits that were to come next counts as lost. All earlier files stay, because it may still be in them.
    /// When the edits are here already, that was all.
    pub(super) fn pass_over(&mut self, most: u64) -> Result<Findings, Fault> {
        self.taking_over = None;
        let Some(before) = self.database.takes_over()? else {
            return Ok(Findings::default());
        };
        let mut keeps = second_copy();
        keeps.add(1, u64::from(self.database.number()).saturating_sub(1));
        self.database.at_once(|database| {
            let mut found = told(SPOILED);
            let lowest = database.first()?;
            let first = before.saturating_sub(most).max(lowest);
            if let Some(last) = before.checked_sub(1).filter(|last| *last >= first) {
                let missing = database.present(first, last)?.missing(first, last);
                found.lost = missing.without(database.lost());
            }
            database.add_lost(&found.lost)?;
            database.add_numbers(about::KEEPS, &keeps)?;
            match before {
                0 => database.remove_meta(about::TAKES_OVER)?,
                _ => {
                    let next = if first == lowest { 0 } else { first };
                    database.set_meta(about::TAKES_OVER, &next.to_string())?;
                }
            }
            database.add_found(&found)?;
            Ok(found)
        })
    }

    /// Opens the files that something is still to come over from, unless they are open. From then on it does
    /// not matter if somebody deletes them.
    pub(super) fn open_old_files(&mut self) -> Result<(), Fault> {
        if self.taking_over.is_none()
            && let Some(before) = self.database.takes_over()?
        {
            let (number, newest) = (self.database.number(), before.saturating_sub(1));
            let into = Some(&self.database);
            self.taking_over = Some(TakingOver::find(&self.folder, number, newest, into)?);
        }
        Ok(())
    }

    fn take_portion(
        &mut self,
        taking: &mut TakingOver,
        before: u64,
        most: u64,
    ) -> Result<Option<Findings>, Fault> {
        // Even without any edits there may be files, sessions and a project.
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
        if let (Some(mut settling), Some(look)) = (taking.settling.take(), &mut taking.last_look) {
            if settling.go_on(&mut self.database, &mut look.effort)? {
                taking.settling = Some(settling);
            }
            return Ok(Some(Findings::default()));
        }
        if let Some(found) = self.take_last_look(taking)? {
            return Ok(Some(found));
        }
        self.end_taking_over(taking)?;
        Ok(None)
    }

    /// Everything is here. Goes on with looking at what fits together, and says what came to light. `None` when that is
    /// done.
    fn take_last_look(&mut self, taking: &mut TakingOver) -> Result<Option<Findings>, Fault> {
        let database = &mut self.database;
        let until = Instant::now() + A_WHILE;
        let goes_on = || Instant::now() < until;
        let mut look = taking.last_look.take().unwrap_or_else(|| LastLook {
            gaps: database.lost().runs().to_vec(),
            next_point: Some(0),
            doubtful: None,
            effort: Effort::for_file(database.size()),
        });
        if !look.gaps.is_empty() || look.next_point.is_some() {
            let mut found = Findings::default();
            database.at_once(|database| {
                while goes_on()
                    && let Some(gap) = look.gaps.pop()
                {
                    found.lost.add_all(&torn_beside(database, gap)?);
                }
                database.add_lost(&found.lost)?;
                if let Some(next) = look.next_point.filter(|_| look.gaps.is_empty()) {
                    (found.lost_copies, look.next_point) =
                        database.note_missing_copies(next, &goes_on)?;
                }
                taking.write_down(database, &mut found)
            })?;
            taking.last_look = Some(look);
            return Ok(Some(found));
        }
        if look.doubtful.is_none() {
            look.doubtful = Some(doubtful_points(database)?);
        }
        // The last one comes first, because undo comes through it first.
        let next = look.doubtful.as_mut().and_then(Vec::pop);
        let next = next.filter(|_| look.effort.work > 0);
        if let Some(after) = next
            && let Some((row, project)) = whole_point(database, after)?
        {
            look.effort.copies(&project);
            taking.settling = Settling::begin(database, row, project, &mut look.effort)?;
        }
        taking.last_look = Some(look);
        Ok(next.map(|_| Findings::default()))
    }

    /// Everything is here, and it is only looked at whether the edits lead from one point to the next.
    pub(super) fn is_settling(&self) -> bool {
        let look = self
            .taking_over
            .as_ref()
            .and_then(|taking| taking.last_look.as_ref());
        look.is_some_and(|look| look.doubtful.is_some())
    }

    fn end_taking_over(&mut self, taking: &mut TakingOver) -> Result<(), Fault> {
        let keeps = self.database.numbers_in(about::KEEPS)?;
        // The old files have to be closed before they can go, and what came from them has to be on the
        // disk.
        taking.remains.clear();
        self.flusher()?.finish(self.database.reach())?;
        // The next one would take its place.
        if let Some(number) = taking.second_copy.filter(|_| keeps.holds(SECOND_COPY)) {
            if taking.is_other(&self.folder.second_copy()) {
                self.folder.set_other_second_copy_aside(number)?;
            } else {
                self.folder.set_second_copy_aside(number)?;
            }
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

/// The records of an edit up to this one, if it should go on behind it and does not.
fn torn_at(database: &Database, number: u64) -> Result<Numbers, Fault> {
    let edit = |number: u64| -> Result<_, Fault> {
        let row = database.edit(number)?;
        let stored = row.and_then(|row| Stored::from_row(&row).ok());
        Ok(stored.map(|stored| (stored.edit(), stored.record.session)))
    };
    let mut torn = Numbers::default();
    if let Some(((first, last), session)) = edit(number)?
        && last > number
        && edit(number + 1)? != Some(((first, last), session))
    {
        torn.add(first, number);
    }
    Ok(torn)
}

/// What is left of an edit of several parts when other records of it are in a gap. That is no whole edit any more, but it
/// still counts for the parts that it changes.
fn torn_beside(database: &Database, (first, last): (u64, u64)) -> Result<Numbers, Fault> {
    let mut torn = Numbers::default();
    let edit = |number: u64| -> Result<Option<(u64, u64)>, Fault> {
        let row = database.edit(number)?;
        // What a later version has written is not to be judged here.
        let stored = row.and_then(|row| Stored::from_row(&row).ok());
        Ok(stored.map(|stored| stored.edit()))
    };
    if let Some(before) = first.checked_sub(1)
        && let Some((begin, end)) = edit(before)?
        && end >= first
    {
        torn.add(begin, before);
    }
    if let Some((begin, end)) = edit(last + 1)?
        && begin <= last
    {
        torn.add(last + 1, end);
    }
    Ok(torn.without(database.lost()))
}

/// The points of which it has to be found out whether the edits before them lead to them: where a history began anew
/// because of the trouble, behind every gap, and where one before them is lost or has lost a copy.
fn doubtful_points(database: &Database) -> Result<Vec<u64>, Fault> {
    let lost = database.lost();
    let lost_copies = database.lost_copies();
    let mut doubtful = vec![];
    let mut before = None;
    for (after, starts) in database.points()? {
        let is_doubtful = match before.replace(after) {
            Some(older) => {
                starts || lost.holds_any(older + 1, after) || lost_copies.holds_any(older, after)
            }
            None => !starts,
        };
        if is_doubtful {
            doubtful.push(after);
        }
    }
    Ok(doubtful)
}

impl Settling {
    /// `None` if it is known already.
    fn begin(
        database: &mut Database,
        row: PointRow,
        project: Project,
        effort: &mut Effort,
    ) -> Result<Option<Self>, Fault> {
        let mut room = Room::default();
        let reading = stretch_before(database, row.after, &project).and_then(|stretch| {
            let reading = stretch.map(|stretch| stretch.begin(&mut room));
            Ok(reading.transpose()?)
        });
        match reading {
            Ok(Some(reading)) => Ok(Some(Self {
                row,
                project,
                reading,
                room,
            })),
            Ok(None) => {
                settle_point(database, &row, &project, Ok(false), effort)?;
                Ok(None)
            }
            Err(fault) => {
                settle_point(database, &row, &project, Err(fault), effort)?;
                Ok(None)
            }
        }
    }

    /// Goes through some more of the edits, and says whether there are any left.
    fn go_on(&mut self, database: &mut Database, effort: &mut Effort) -> Result<bool, Fault> {
        let until = Instant::now() + A_WHILE;
        let is_early = || Instant::now() < until;
        let is_more = self.reading.go_on(&mut self.room, &is_early);
        if let Ok(true) = is_more {
            return Ok(true);
        }
        // It is the same project and as many commands have led to it. Then nothing is missing, whatever numbers
        // are.
        let leads_to_it = is_more.map(|_| is_same_project(self.reading.project(), &self.project));
        let leads_to_it = leads_to_it.map_err(Fault::from);
        effort.reads(&self.room);
        settle_point(database, &self.row, &self.project, leads_to_it, effort)?;
        Ok(false)
    }
}

/// A point and the project there. `None` if not all of it can be read.
fn whole_point(database: &Database, after: u64) -> Result<Option<(PointRow, Project)>, Fault> {
    let row = database.readable::<PointRow>(after)?;
    let read = database.stretch_at(after).and_then(|stretch| {
        let reading = stretch.map(|own| own.begin(&mut Room::default()));
        Ok(reading.transpose()?)
    });
    match read {
        // Whatever an app of a later version has written there, it knows better.
        Err(Fault::Damaged(_) | Fault::Newer(_)) => Ok(None),
        read => Ok(row.zip(read?.map(|reading| reading.first().clone()))),
    }
}

/// Writes down whether the edits before a point lead to it.
fn settle_point(
    database: &mut Database,
    row: &PointRow,
    project: &Project,
    leads_to_it: Result<bool, Fault>,
    effort: &mut Effort,
) -> Result<(), Fault> {
    let leads_to_it = match leads_to_it {
        Err(Fault::Newer(_)) => return Ok(()),
        // Nobody could go on from there.
        Err(Fault::Damaged(_)) => false,
        leads_to_it => leads_to_it?,
    };
    if row.starts != leads_to_it {
        return Ok(());
    }
    if leads_to_it {
        let row = PointRow {
            starts: false,
            ..row.clone()
        };
        return database.put_row(&row);
    }
    // It has a copy of everything, because nobody may look for one before it.
    let point = Point::of(project, row.open, row.after, row.at_ms, None)?;
    let size = point.copies.iter().map(|copy| copy.data.len() as u64);
    // Without that nothing is told to be there that is not. Whoever comes to it only has to find out once more that no
    // edits lead there.
    let Some(left) = effort.copies.checked_sub(size.sum()) else {
        return Ok(());
    };
    effort.copies = left;
    database.put(&point)
}

fn stretch_before(
    database: &Database,
    after: u64,
    project: &Project,
) -> Result<Option<Stretch>, Fault> {
    let Some(before) = after.checked_sub(1) else {
        return Ok(None);
    };
    let stretch = database.stretch(before, Some(project))?;
    let Some(mut stretch) = stretch.map(|stretch| stretch.leading_to(after, false)) else {
        return Ok(None);
    };
    while database.fetch(&mut stretch, 5_000)? {}
    Ok(Some(stretch))
}
