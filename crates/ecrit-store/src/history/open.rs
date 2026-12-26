// SPDX-License-Identifier: GPL-3.0-or-later
//! The history of one project as a whole: the file that counts, what stands beside it in the folder, and
//! what was found when it was opened.

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ecrit_core::{DocumentKind, NEAR_THE_OLDEST, PartId, Past, Project};

use super::database::{Database, Made, about};
pub use super::findings::{Erasing, Findings};
use super::findings::{OTHERS, SPOILED};
use super::folder::{Folder, Listing, Mark, Reach, Said, SetAside, Step, is_plain, wal_of};
use super::format::Stored;
use super::held::Held;
use super::numbers::Numbers;
use super::place::Place;
use super::point::Point;
use super::rows::Sitting;
use super::salvage::salvage;
use super::stretch::{BadEdit, Reading, Room, Stretch};
use super::take_over::{Led, SecondCopy, TakingOver, is_of_another};
use super::{Fault, without_panic};

/// Looking through a file goes on in portions of this many bytes.
const PORTION: usize = 1 << 20;
/// So many edits are taken over in one portion when nobody is waiting.
const EDITS: u64 = 5_000;
/// So long it is looked on opening whether the edits that came over lead from one full copy to the next.
const SETTLING: Duration = Duration::from_secs(10);

/// The history of a project, open for writing. After [`Fault::Disk`], [`Fault::Full`] and
/// [`Fault::Damaged`] from anything that writes, its file is not to be used any more: see
/// [`History::begin_again`].
#[derive(Debug)]
pub struct History {
    pub(super) folder: Folder,
    pub(super) database: Database,
    place: Place,
    /// Nothing on Windows. It is closed after the database.
    held: Option<Held>,
    pub(super) taking_over: Option<TakingOver>,
}

/// What a history begins with.
#[derive(Debug, Default)]
pub struct Beginning<'a> {
    /// The ID of the project, or nothing.
    pub project: &'a str,
    /// Where the project is known, as at the beginning of `waiting` and at its end.
    pub points: &'a [Point],
    /// After trouble: the edits of which nobody knows whether the old file has them, without a gap.
    pub waiting: &'a [Stored],
    /// The sessions that are open.
    pub sittings: &'a [Sitting],
    /// After trouble: the numbers of the last edit and of the last row about a file that were handed out.
    pub reach: Reach,
    /// After trouble: the new file gets a higher number than this, also when there is no old file any more that has it.
    pub above: u32,
    /// After trouble: the numbers of all files that are ours, if that is known. Any other history that stands there
    /// was put there by somebody.
    pub own: Option<&'a [u32]>,
    /// After trouble: what the app has not shown yet. The old file is not asked for it, because the app may have
    /// shown it since.
    pub found: Findings,
}

/// A project read back, ready for [`Session::resume`](ecrit_core::Session::resume).
#[derive(Debug)]
pub struct Recalled {
    pub past: Past,
    /// The number of the last edit before the known part, and the project there, for [`Database::older`].
    pub start: u64,
    pub first: Project,
    /// The first edit that is missing or does not fit. What it changed is as it was before that, and so is
    /// everything that was changed together with it later.
    pub bad: Option<BadEdit>,
    /// The parts that are known to be older than they were, and those of which nothing can be read. If no draft can
    /// be read, there is an empty one with the ID of the one that was open, which is among the second.
    pub older: Vec<PartId>,
    pub missing: Vec<PartId>,
    /// Something in the file is damaged, and [`History::repair`] may bring it back.
    pub is_damaged: bool,
}

impl Recalled {
    /// Whether anything was there once that is not in the project.
    pub fn is_older(&self) -> bool {
        self.bad.is_some() || !self.older.is_empty() || !self.missing.is_empty()
    }
}

impl History {
    /// Opens the history in a folder. `None` if there has never been one.
    ///
    /// Nothing is read but the newest rows, so it is quick. If the file is damaged, or trouble was not over
    /// when the app ended, all that can still be read is taken over first. That can take seconds.
    pub fn open(folder: &Folder) -> Result<Option<(Self, Findings)>, Fault> {
        let mut listing = match folder.list() {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            listing => listing?,
        };
        if !listing.remains.is_empty() || !listing.alone.is_empty() {
            finish_files(folder, &listing)?;
            listing = folder.list()?;
        }
        let said = folder.read_mark()?;
        let others = set_others_in_front_aside(folder, &listing, said)?;
        if !others.is_empty() {
            listing = folder.list()?;
        }
        let Some(&number) = listing.histories.first() else {
            let was_there = matches!(said, Said::Flushed(_, reach) if reach != Reach::default());
            if !was_there && !listing.has_anything_aside() {
                return Ok(None);
            }
            let what = "The file is gone.".to_owned();
            return Self::rebuild(folder, what).map(Some);
        };
        if listing.is_written_again(number) {
            // The app was killed before it had taken this one out of the way.
            let what = "Some of its files were deleted.".to_owned();
            return Self::rebuild(folder, what).map(Some);
        }
        let path = folder.history(number);
        let mut opened = Database::open(&path, number);
        // SQLite cannot even read a file in this mode that may not be written.
        if matches!(opened, Err(Fault::Disk(_))) && is_plain(&path) && make_writable(&path) {
            opened = Database::open(&path, number);
        }
        match opened {
            Ok(database) => Self::settle(folder, database, &listing, said, others).map(Some),
            Err(Fault::Damaged(what)) => Self::rebuild(folder, what).map(Some),
            Err(fault) => Err(fault),
        }
    }

    /// Finishes what was interrupted, and looks whether anything is missing.
    fn settle(
        folder: &Folder,
        database: Database,
        listing: &Listing,
        said: Said,
        mut others: Vec<PathBuf>,
    ) -> Result<(Self, Findings), Fault> {
        let mut history = Self::with(folder, database)?;
        let said = said.of(history.database.reach());
        // Otherwise it is looked at with all the others, or goes with them.
        let is_beside = listing.has_second_copy
            && history.database.takes_over() == Ok(None)
            && history.database.clears() == Ok(None);
        if is_beside {
            match history.look_at_second_copy() {
                Err(Fault::Damaged(what)) => return history.rebuild_after(what),
                Ok(SecondCopy::HasMore) => {
                    return history.rebuild_after("Edits were missing in it.".to_owned());
                }
                Ok(SecondCopy::IsOther(number)) => {
                    others.push(folder.set_other_second_copy_aside(number)?);
                }
                looked => drop(looked?),
            }
        }
        let asked = history.database.clears();
        let asked = asked.and_then(|clears| {
            let told = history.database.number_in(about::CLEARS_TOLD)?;
            Ok((clears, told, history.database.found()?))
        });
        let (clears, told, mut findings) = match asked {
            Err(Fault::Damaged(what)) => return history.rebuild_after(what),
            asked => asked?,
        };
        findings.is_mark_lost |= !matches!(said, Said::Flushed(..));
        // It is no news any more when only a file is left that cannot be removed.
        if clears.is_some() && told != clears {
            findings.erasing = Some(Erasing::Finished);
        } else if listing.was_erasing {
            findings.erasing = Some(Erasing::NotDone);
        }
        // Before anything goes that says the same.
        let is_written = match history.remember(&findings, clears) {
            Err(Fault::Damaged(what)) => return history.rebuild_later(what, findings),
            is_written => is_written?,
        };
        if clears.is_some() {
            // There may be something to take over first from a file that was begun since.
            history.finish_taking_over(&mut findings);
            findings.left = history.clear()?;
        } else {
            for path in listing.remains.iter().filter(|_| is_written) {
                if folder.remove(path).is_err() {
                    findings.left.push(path.clone());
                }
            }
            match history.set_others_aside(None) {
                Err(Fault::Damaged(what)) => return history.rebuild_later(what, findings),
                aside => others.extend(aside?),
            }
        }
        history.finish_taking_over(&mut findings);
        if findings.unfinished.is_none() {
            match history.look_at_others(&others, &mut findings) {
                Err(Fault::Damaged(what)) => return history.rebuild_later(what, findings),
                looked => looked?,
            }
        }
        let looked = history.look_for_the_end(said, &mut findings);
        match looked {
            Err(Fault::Damaged(what)) => history.rebuild_later(what, findings),
            looked => looked.map(|()| (history, findings)),
        }
    }

    /// Writes down what was found, until the app has shown it, and which erasing that is about. Says whether there
    /// was room for that. On a full disk it is found once more at the next opening.
    fn remember(&mut self, findings: &Findings, clears: Option<u64>) -> Result<bool, Fault> {
        let written = self.database.at_once(|database| {
            if let Some(first) = clears {
                database.set_meta(about::CLEARS_TOLD, &first.to_string())?;
            }
            database.add_found(findings)
        });
        match written {
            Err(Fault::Full) => Ok(false),
            written => written.map(|()| true),
        }
    }

    /// Finds out how far the history went once, from the mark, or from the last full copy if there is none.
    fn look_for_the_end(&mut self, said: Said, findings: &mut Findings) -> Result<(), Fault> {
        let reach = match said {
            Said::Flushed(_, reach) => reach,
            _ => {
                let now = self.database.reach();
                let edit = self.database.last_with_a_copy()?;
                let copied = Reach { edit, file: 0 };
                if copied.can_follow(now) { copied } else { now }
            }
        };
        if findings.unfinished.is_some() {
            self.database.go_on_after(reach);
            return Ok(());
        }
        self.look_for_missing(reach, findings)
    }

    /// Everything up to there was on the disk once.
    fn look_for_missing(&mut self, reach: Reach, findings: &mut Findings) -> Result<(), Fault> {
        let mut new = Findings::default();
        new.lost.add(self.database.newest() + 1, reach.edit);
        new.lost_files
            .add(self.database.newest_file() + 1, reach.file);
        if !new.is_missing_something() {
            return Ok(());
        }
        findings.add(new.clone());
        // Edits never get the number of a lost one. Rows about files do: nothing names them, and without
        // a gap it stays certain what surrounds a script.
        self.database.go_on_after(Reach {
            edit: reach.edit,
            file: 0,
        });
        let written = self.database.at_once(|database| {
            database.add_lost(&new.lost)?;
            database.add_found(&new)
        });
        let written = written.and_then(|()| self.flusher()?.finish(self.database.reach()));
        match written {
            // On a full disk it is said again at the next opening.
            Err(Fault::Full) => Ok(()),
            other => other,
        }
    }

    /// For a database that was just opened. If its files are gone already, nobody could save them later.
    pub(super) fn with(folder: &Folder, database: Database) -> Result<Self, Fault> {
        let place = Place::of(database.path());
        let held = Held::of(database.path(), database.number())?;
        Ok(Self {
            folder: folder.clone(),
            database,
            place,
            held,
            taking_over: None,
        })
    }

    /// Begins the history of a project that has none yet.
    pub fn begin(folder: &Folder, beginning: &Beginning<'_>) -> Result<Self, Fault> {
        make_folder(folder.path())?;
        let listing = folder.list()?;
        if !listing.histories.is_empty() {
            return Err(Fault::Misuse("There is already a history."));
        }
        // Before there is a file that could lose something.
        let number = Folder::number_after(listing.highest)?;
        let mut mark = folder.open_mark()?;
        mark.set(number, Reach::default())?;
        mark.flush()?;
        Self::make(
            folder,
            number,
            Made::New,
            None,
            beginning,
            &Numbers::default(),
        )
    }

    /// Begins a new file after trouble with the old one, from what is in memory. It is quick. The old file
    /// must have been given up with [`History::abandon`]. It is set aside, and
    /// [`History::take_over_some`] brings over what is in it.
    ///
    /// When this fails, the old file is where it was, and it can be tried again.
    pub fn begin_again(folder: &Folder, beginning: &Beginning<'_>) -> Result<Self, Fault> {
        Self::begin_after(folder, beginning, false)
    }

    /// With `keeps_old` something is missing from the files that are there, or nobody knows. Then none of them
    /// is removed.
    fn begin_after(
        folder: &Folder,
        beginning: &Beginning<'_>,
        keeps_old: bool,
    ) -> Result<Self, Fault> {
        make_folder(folder.path())?;
        let listing = folder.list()?;
        let mut aside = listing.set_aside.iter().filter(|aside| !aside.is_other);
        let aside = || aside.next().map(|aside| aside.number);
        // The last one of ours may be gone from the folder, and somebody may put it back.
        let own = beginning.own.and_then(|own| own.iter().copied().max());
        let follows = own.or(listing.histories.first().copied()).or_else(aside);
        if let Some(&old) = listing.histories.first() {
            // Trouble is no reason to touch a file of a newer app, or one that another process has open.
            let looked = Database::look_at_remains(&folder.history(old), old);
            if let Err(fault @ (Fault::Newer(_) | Fault::InUse)) = looked {
                return Err(fault);
            }
        }
        let mut highest = listing.highest.max(beginning.above);
        if let Said::Flushed(marked, _) = folder.read_mark()? {
            highest = highest.max(marked);
        }
        let number = Folder::number_after(highest)?;
        let mut keeps = Numbers::default();
        if keeps_old {
            keeps.add(0, u64::from(number) - 1);
        }
        let history = Self::make(folder, number, Made::Trouble, follows, beginning, &keeps)?;
        history.set_others_aside(beginning.own)?;
        Ok(history)
    }

    /// Writes a new file and gives it its name when it is whole and on the disk.
    fn make(
        folder: &Folder,
        number: u32,
        made: Made,
        follows: Option<u32>,
        beginning: &Beginning<'_>,
        keeps: &Numbers,
    ) -> Result<Self, Fault> {
        let path = folder.history(number);
        let new = folder.unfinished(&path);
        folder.remove_database(&new)?;
        let made = Database::create(&new, number, beginning.project, made, follows)
            .and_then(|mut database| {
                folder.about_to(|| Step::Commit(new.clone()))?;
                database.at_once(|database| {
                    database.add_numbers(about::KEEPS, keeps)?;
                    write_beginning(database, made, beginning)
                })?;
                database.close()
            })
            .and_then(|()| Ok(folder.put_in_place(&new, &path)?));
        if let Err(fault) = made {
            let _ = folder.remove_database(&new);
            return Err(fault);
        }
        let mut database = match Database::open(&path, number) {
            Err(_) if !path.exists() => return Err(Fault::Gone),
            opened => opened?,
        };
        database.go_on_after(beginning.reach);
        let history = Self::with(folder, database)?;
        history.flusher()?.finish(history.database.reach())?;
        Ok(history)
    }

    /// Takes every other history file out of the way. One that cannot be renamed is as good a source under
    /// its old name, and it is tried again at the next opening.
    ///
    /// When everything has come over, only those are still there that have to stay, and there is only one with each
    /// number. All others are of somebody else, or were left behind when they were removed. Their new names are
    /// returned.
    fn set_others_aside(&self, own: Option<&[u32]>) -> Result<Vec<PathBuf>, Fault> {
        let is_done = self.database.takes_over()?.is_none();
        let keeps = self.database.numbers_in(about::KEEPS)?;
        let listing = self.folder.list().unwrap_or_default();
        let aside: Vec<u32> = listing.set_aside.iter().map(|a| a.number).collect();
        let is_older = |number: &u32| *number < self.database.number();
        let older: Vec<u32> = listing.histories.iter().copied().filter(is_older).collect();
        if older.is_empty() {
            return Ok(vec![]);
        }
        let led = Led::to(&self.folder, &listing, &self.database);
        let is_other =
            |number| own.map_or_else(|| led.is_other(number), |own| !own.contains(&number));
        let mut others = vec![];
        for number in older {
            let is_ours = !aside.contains(&number)
                && !is_other(number)
                && (!is_done || keeps.holds(u64::from(number)));
            if !is_ours {
                others.extend(self.folder.set_other_aside(number, true));
            } else {
                let _ = self.folder.set_aside(number);
            }
        }
        Ok(others)
    }

    /// Gives up a file that has made trouble, without touching it once more.
    pub fn abandon(self) -> Folder {
        self.database.abandon();
        self.folder
    }

    /// Takes all that can be read of a damaged file into a new one. That can take seconds.
    pub fn repair(self) -> Result<(Self, Findings), Fault> {
        self.rebuild_after(SPOILED.to_owned())
    }

    fn rebuild_after(self, what: String) -> Result<(Self, Findings), Fault> {
        let folder = self.abandon();
        Self::rebuild(&folder, what)
    }

    /// For damage that was only met when something had to be written.
    fn rebuild_later(self, what: String, findings: Findings) -> Result<(Self, Findings), Fault> {
        let (history, later) = self.rebuild_after(what)?;
        Ok((history, findings.and(later)))
    }

    fn rebuild(folder: &Folder, what: String) -> Result<(Self, Findings), Fault> {
        let remains = TakingOver::find(folder, u32::MAX, u64::MAX, None)?;
        let mut reach = remains.reach()?;
        let marked = match folder.read_mark()?.of(reach) {
            Said::Flushed(_, reach) => Some(reach),
            Said::Nothing | Said::Unreadable => None,
        };
        let marked_reach = marked.unwrap_or_default();
        reach.edit = reach.edit.max(marked_reach.edit);
        let project = remains.project();
        let mut new = Findings {
            damaged: Some(what),
            is_mark_lost: marked.is_none(),
            ..Findings::default()
        };
        new.lost_files.add(reach.file + 1, marked_reach.file);
        let keeps_old = new.is_mark_lost || new.is_missing_something();
        let mut findings = remains.found()?;
        findings.add(new);
        if remains.has_others() {
            // Its number may be among those that stay anyway, and then nobody would tell it later.
            findings.add(Findings {
                damaged: Some(OTHERS.to_owned()),
                ..Findings::default()
            });
        }
        let histories = folder.list()?.histories.into_iter();
        let others: Vec<u32> = histories
            .filter(|number| remains.is_other(&folder.history(*number)))
            .collect();
        // They are opened again under the names that they get now.
        drop(remains);
        for number in others {
            folder.set_other_aside(number, true)?;
        }
        let beginning = Beginning {
            project: &project,
            reach,
            found: findings.clone(),
            ..Beginning::default()
        };
        let mut history = Self::begin_after(folder, &beginning, keeps_old)?;
        history.finish_taking_over(&mut findings);
        Ok((history, findings))
    }

    fn finish_taking_over(&mut self, findings: &mut Findings) {
        let mut settles_until = None;
        loop {
            // All that can be read is here by then. What somebody has made to do harm can take days to go through,
            // so the rest is done while the app is used.
            let is_late = self.is_settling()
                && *settles_until.get_or_insert(Instant::now() + SETTLING) < Instant::now();
            let taken = if is_late {
                Err(Fault::Interrupted)
            } else {
                without_panic(|| self.take_over_some(EDITS))
            };
            match taken {
                Ok(Some(found)) => findings.add(found),
                Ok(None) => return,
                Err(fault) => {
                    self.database.roll_back();
                    findings.unfinished = Some(fault);
                    return;
                }
            }
        }
    }

    pub fn database(&self) -> &Database {
        &self.database
    }

    pub fn database_mut(&mut self) -> &mut Database {
        &mut self.database
    }

    pub fn folder(&self) -> &Folder {
        &self.folder
    }

    /// What flushes this file, for a thread of its own. Before the history is closed, repaired or erased
    /// it has to be dropped, and afterwards there is a new one to get.
    pub fn flusher(&self) -> Result<Flusher, Fault> {
        let mut options = OpenOptions::new();
        let wal = options
            .read(true)
            .write(true)
            .open(wal_of(self.database.path()))?;
        Ok(Flusher {
            folder: self.folder.clone(),
            wal,
            number: self.database.number(),
            mark: self.folder.open_mark()?,
            place: self.place.clone(),
        })
    }

    /// Whether the files are still where they were opened. If someone has deleted or replaced them,
    /// everything seems to go on, and nothing of it would be there afterwards.
    pub fn is_in_place(&self) -> bool {
        self.place.is_the_same()
    }

    /// What can still be read of the files when they are deleted, also after the history is closed.
    pub(super) fn hold(&self) -> Option<Held> {
        self.held.clone()
    }

    /// Reads the project as it is after the last edit, with at least so many edits to undo and all that redo needs.
    /// `open` is the draft to go on with, and without it that is the one that was open last. `None` if there is no
    /// project, or no such draft in it.
    ///
    /// What is damaged or missing never keeps the rest back: see [`Recalled::is_older`]. If the draft to go on with
    /// cannot be read, another one is open.
    ///
    /// Ten thousand edits take some tens of milliseconds. In a paragraph as long as a novel it can be a second, and
    /// then older ones are left for later. The session says that it wants them.
    pub fn recall(
        &self,
        open: impl Into<Option<PartId>>,
        least: usize,
    ) -> Result<Option<Recalled>, Fault> {
        self.recall_while(open.into(), least, &|| true)
    }

    /// As [`History::recall`]. When `goes_on` says no, this ends with [`Fault::Interrupted`]: a file that somebody
    /// has made to do harm can keep a computer busy for days.
    pub(super) fn recall_while(
        &self,
        open: Option<PartId>,
        least: usize,
        goes_on: &dyn Fn() -> bool,
    ) -> Result<Option<Recalled>, Fault> {
        let mut room = Room::default();
        let newest = self.database.newest();
        let Some(recalled) = self.recall_at(newest, &mut room, goes_on)? else {
            return Ok(None);
        };
        let (mut recalled, last_open) = recalled;
        let open = open.unwrap_or(last_open);
        if recalled.past.open_draft(open).is_err() {
            let is_lost = recalled.missing.contains(&open) || open == last_open;
            if !is_lost {
                return Ok(None);
            }
        }
        recalled.past.set_near(least);
        // What is left then is read when somebody undoes that far.
        while !recalled.past.is_settled() && !room.is_enough() {
            let (start, is_damaged) = (recalled.start, &mut recalled.is_damaged);
            let older = self.older(start, &recalled.first, is_damaged, &mut room, goes_on);
            if matches!(older, Err(Fault::Newer(_))) {
                // The project is whole without that. Whoever undoes so far hears why it ends there.
                break;
            }
            let older = older?;
            let older = older.filter(|(past, ..)| is_same_project(past.project(), &recalled.first));
            let put = older.map(|(past, start, first)| {
                let put = recalled.past.put_before(past);
                put.map(|()| (recalled.start, recalled.first) = (start, first))
            });
            if !matches!(put, Some(Ok(()))) {
                recalled.past.set_first();
            }
        }
        recalled.past.set_near(NEAR_THE_OLDEST);
        Ok(Some(recalled))
    }

    /// The project after an edit, with the steps since the last point before that, and the draft that was open.
    pub(super) fn recall_at(
        &self,
        to: u64,
        room: &mut Room,
        goes_on: &dyn Fn() -> bool,
    ) -> Result<Option<(Recalled, PartId)>, Fault> {
        let database = &self.database;
        let read = match database.stretch(to, None) {
            Ok(Some(stretch)) => {
                let (start, is_damaged) = (stretch.start(), stretch.is_damaged());
                let has_passed = stretch.has_passed_a_point();
                let read = self.read(stretch, room, goes_on);
                read.map(|reading| Some((start, is_damaged, has_passed, reading)))
            }
            Ok(None) => Ok(None),
            Err(fault) => Err(fault),
        };
        let (from, is_damaged) = match read {
            Ok(Some((start, is_damaged, has_passed, reading))) => {
                let (first, open) = (reading.first().clone(), reading.open());
                match reading.end() {
                    (past, None) if !has_passed => {
                        let recalled = Recalled {
                            past,
                            start,
                            first,
                            bad: None,
                            older: vec![],
                            missing: vec![],
                            is_damaged,
                        };
                        return Ok(Some((recalled, open)));
                    }
                    // What the later points list is compared on the way.
                    (past, bad) => {
                        let open = past.document().part();
                        (Some((start, first, open)), is_damaged || bad.is_some())
                    }
                }
            }
            Ok(None) | Err(Fault::Damaged(_)) => (None, true),
            Err(fault) => return Err(fault),
        };
        *room = Room::default();
        let Some(mut salvaged) = salvage(database, from, to, room, goes_on)? else {
            return Ok(None);
        };
        if !salvaged.is_first_right {
            salvaged.past.set_first();
        }
        let open = salvaged.open;
        let recalled = Recalled {
            past: salvaged.past,
            start: salvaged.start,
            first: salvaged.first,
            bad: salvaged.bad,
            older: salvaged.older,
            missing: salvaged.missing,
            is_damaged,
        };
        let open = open.unwrap_or_else(|| recalled.past.document().part());
        Ok(Some((recalled, open)))
    }

    /// Fetches a stretch and goes through it.
    fn read(
        &self,
        mut stretch: Stretch,
        room: &mut Room,
        goes_on: &dyn Fn() -> bool,
    ) -> Result<Reading, Fault> {
        while self.database.fetch(&mut stretch, EDITS)? {}
        let mut reading = stretch.begin(room)?;
        if reading.go_on(room, goes_on)? {
            return Err(Fault::Interrupted);
        }
        Ok(reading)
    }

    /// The stretch before a point, where it starts, and the project there. `None` if there is none that leads up to it.
    fn older(
        &self,
        start: u64,
        known: &Project,
        is_damaged: &mut bool,
        room: &mut Room,
        goes_on: &dyn Fn() -> bool,
    ) -> Result<Option<(Past, u64, Project)>, Fault> {
        let read = match self.database.older(start, known) {
            Ok(Some(stretch)) => {
                *is_damaged |= stretch.is_damaged();
                let before = stretch.start();
                let read = self.read(stretch, room, goes_on);
                read.map(|reading| Some((before, reading)))
            }
            Ok(None) => Ok(None),
            Err(fault) => Err(fault),
        };
        let (before, reading) = match read {
            Ok(Some(read)) => read,
            Ok(None) => return Ok(None),
            Err(Fault::Damaged(_)) => {
                *is_damaged = true;
                return Ok(None);
            }
            Err(fault) => return Err(fault),
        };
        let first = reading.first().clone();
        // Whether it leads up to the point is seen when it is put before the rest.
        let (past, bad) = reading.end();
        // An edit that is lost was told when that was found. Any other that is not good is damage.
        let is_bad = bad.is_some_and(|bad| !self.database.lost().holds(bad.id));
        *is_damaged |= is_bad && !room.is_full();
        Ok(Some((past, before, first)))
    }

    /// Every draft in the project as it can be read, beginning with the one that was open last.
    pub fn drafts(&self) -> Result<Vec<PartId>, Fault> {
        let Some(recalled) = self.recall(None, 0)? else {
            return Ok(vec![]);
        };
        let open = recalled.past.document().part();
        let documents = recalled.past.project().documents();
        let drafts = documents.filter(|own| own.kind() == DocumentKind::Draft);
        let others = drafts.map(|own| own.part()).filter(|part| *part != open);
        Ok([open].into_iter().chain(others).collect())
    }

    /// Makes the second copy anew, for when a session is closed and after erasing. It gives way as soon as
    /// something more urgent comes up, and then the old copy stays. After a year of writing it takes
    /// well under a second.
    ///
    /// The new one is looked through before it takes the place of the old. A byte that has changed
    /// unnoticed must not get into both.
    pub fn second_copy(&mut self, hurry: &Arc<AtomicBool>) -> Result<(), Fault> {
        if self.database.takes_over()?.is_some() {
            return Err(Fault::Misuse("Not everything has been taken over yet."));
        }
        let path = self.folder.second_copy();
        let new = self.folder.unfinished(&path);
        self.folder.remove_database(&new)?;
        let made = self
            .database
            .copy_into(&new, hurry)
            .and_then(|()| look_through(&new, self.database.number(), hurry))
            .and_then(|()| {
                // A `-wal` file of the old copy would be taken for one of the new.
                self.folder.remove(&wal_of(&path))?;
                Ok(self.folder.put_in_place(&new, &path)?)
            });
        if made.is_err() {
            let _ = self.folder.remove_database(&new);
        }
        made
    }

    /// Puts everything on the disk and closes the history. Flushers have to be dropped before.
    ///
    /// [`Fault::Gone`] says that the file is closed, and that the next opening would not find it.
    pub fn close(self) -> Result<(), Fault> {
        let (number, reach) = (self.database.number(), self.database.reach());
        let path = self.database.path().to_owned();
        if let Err(error) = self.folder.about_to(|| Step::Commit(path.clone())) {
            self.abandon();
            return Err(error.into());
        }
        self.database.close()?;
        // The mark must not say of another file what was so in this one.
        if self.held.is_some_and(|held| !held.is_at(&path)) {
            return Err(Fault::Gone);
        }
        self.folder.about_to(|| Step::Flush(self.folder.mark()))?;
        let mut mark = self.folder.open_mark()?;
        mark.set(number, reach)?;
        Ok(mark.flush()?)
    }
}

/// Whether both are the same project after as many commands. Then the edits that led to one of them lead to the other.
pub(super) fn is_same_project(one: &Project, other: &Project) -> bool {
    one.versions() == other.versions() && one == other
}

/// Finishes what was interrupted before the files had the names that count. Nothing is touched if the history is
/// of a newer app, or another process has it open.
fn finish_files(folder: &Folder, listing: &Listing) -> Result<(), Fault> {
    let look = |path: &Path, number| match Database::look_at_remains(path, number) {
        Err(fault @ (Fault::Newer(_) | Fault::InUse)) => Err(fault),
        looked => Ok(looked.ok()),
    };
    if let Some(&number) = listing.histories.first() {
        look(&folder.history(number), number)?;
    }
    // This comes before SQLite makes a `-wal` file again for a database that has lost its own.
    folder.finish_setting_aside()?;
    if let Some(number) = folder.unfinished_history(listing) {
        let path = folder.history(number);
        let new = folder.unfinished(&path);
        // It was written at once, so all of it is there or nothing.
        let takes_over = look(&new, number)?.and_then(|new| new.takes_over().ok()?);
        if takes_over.is_some() {
            // All of it may still be in the `-wal` file. Closing brings it into the database.
            match Database::open(&new, number).and_then(Database::close) {
                // Without room it is left where it is, and the one before is used.
                Err(Fault::Damaged(_) | Fault::Full) => {}
                closed => {
                    closed?;
                    folder.put_in_place(&new, &path)?;
                }
            }
        }
    }
    Ok(())
}

/// Somebody may have put another history into the folder, with a higher number than ours. The mark says which one was
/// used last, and one of ours may have been set aside for it. If the other one was begun to take their place, it
/// says so itself, or which of them have to stay. All others are set aside, and their new names are returned.
fn set_others_in_front_aside(
    folder: &Folder,
    listing: &Listing,
    said: Said,
) -> Result<Vec<PathBuf>, Fault> {
    let own = || listing.set_aside.iter().filter(|aside| !aside.is_other);
    let marked = match said {
        Said::Flushed(marked, _) => Some(marked),
        Said::Nothing | Said::Unreadable => None,
    };
    let is_there = |marked: &u32| {
        listing.histories.contains(marked) || own().any(|aside| aside.number == *marked)
    };
    let marked = marked.filter(is_there);
    let mut others = vec![];
    for &number in &listing.histories {
        let is_behind = marked.is_some_and(|marked| marked < number);
        if !is_behind && own().all(|aside| aside.number >= number) {
            break;
        }
        // Whatever else is wrong with it is told when it is opened.
        let is_other =
            Database::look_at_remains(&folder.history(number), number).and_then(|front| {
                if front.takes_over()?.is_some() || front.clears()?.is_some() {
                    return Ok(false);
                }
                let keeps = front.numbers_in(about::KEEPS)?;
                let is_left = |aside: &&SetAside| {
                    aside.number < number && !keeps.holds(u64::from(aside.number))
                };
                let mut left = own().filter(is_left);
                Ok(is_behind || left.any(|aside| is_of_another(&front, &aside.path) == Ok(true)))
            });
        if is_other != Ok(true) {
            break;
        }
        others.push(folder.set_other_aside(number, true)?);
    }
    Ok(others)
}

/// Reads a whole file again, a portion at a time.
fn look_through(path: &Path, number: u32, hurry: &AtomicBool) -> Result<(), Fault> {
    let copy = Database::open(path, number)?;
    let mut check = copy.start_check();
    while copy.check_some(&mut check, PORTION)? {
        if hurry.load(Ordering::Relaxed) {
            return Err(Fault::Interrupted);
        }
    }
    copy.close()
}

fn write_beginning(
    database: &mut Database,
    made: Made,
    beginning: &Beginning<'_>,
) -> Result<(), Fault> {
    for sitting in beginning.sittings {
        database.open_session(sitting)?;
    }
    if let Some(first) = beginning.waiting.first() {
        database.go_on_after(Reach {
            edit: first.id.saturating_sub(1),
            file: 0,
        });
    }
    for stored in beginning.waiting {
        database.append(stored)?;
    }
    for point in beginning.points {
        database.put(point)?;
    }
    if made == Made::Trouble {
        let first = beginning.waiting.first().map(|stored| stored.id);
        let first = first.unwrap_or(beginning.reach.edit + 1);
        database.set_meta(about::TAKES_OVER, &first.to_string())?;
    }
    database.set_found(&beginning.found)
}

/// Makes a folder if there is none, for good. It holds every deleted line, so nobody else may look into it.
pub(super) fn make_folder(path: &Path) -> Result<(), Fault> {
    if path.is_dir() {
        return Ok(());
    }
    let above = path.parent().filter(|above| !above.as_os_str().is_empty());
    if let Some(above) = above {
        make_folder(above)?;
    }
    match make_private(path) {
        // Something else was faster.
        Err(_) if path.is_dir() => Ok(()),
        Err(error) => Err(error.into()),
        Ok(()) => Ok(Folder::new(above.unwrap_or(Path::new("."))).flush_names()?),
    }
}

#[cfg(unix)]
fn make_private(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().mode(0o700).create(path)
}

/// Lets the owner write a file again that has become read-only, as one from a backup may be. Says whether
/// that has changed anything.
#[cfg(unix)]
fn make_writable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(path).map(|file| file.permissions().mode());
    mode.is_ok_and(|mode| {
        let writable = fs::Permissions::from_mode(mode | 0o600);
        mode & 0o600 != 0o600 && fs::set_permissions(path, writable).is_ok()
    })
}

#[cfg(not(unix))]
#[allow(clippy::permissions_set_readonly_false)]
fn make_writable(path: &Path) -> bool {
    let permissions = fs::metadata(path).map(|file| file.permissions());
    permissions.is_ok_and(|mut permissions| {
        let was_readonly = permissions.readonly();
        permissions.set_readonly(false);
        was_readonly && fs::set_permissions(path, permissions).is_ok()
    })
}

/// On Windows the folder belongs to the owner of the one above it.
#[cfg(not(unix))]
fn make_private(path: &Path) -> std::io::Result<()> {
    fs::create_dir(path)
}

/// Puts what was written on the disk, on a thread of its own.
#[derive(Debug)]
pub struct Flusher {
    folder: Folder,
    wal: File,
    number: u32,
    mark: Mark,
    place: Place,
}

impl Flusher {
    /// As [`History::is_in_place`]. What was flushed into a file that is deleted is gone all the same.
    pub fn is_in_place(&self) -> bool {
        self.place.is_the_same()
    }

    /// Puts everything on the disk that was written before this was called. It takes as long as the disk
    /// takes, from less than a millisecond to seconds. After a fault nobody knows what is on the disk, and
    /// the file is not to be used any more.
    pub fn flush(&mut self) -> Result<(), Fault> {
        self.folder.about_to(|| Step::Flush("-wal".into()))?;
        Ok(self.wal.sync_data()?)
    }

    /// Remembers how far everything is flushed: as far as [`Database::reach`] said before the flush. If this
    /// fails, nothing is lost, but what gets lost later may not be noticed.
    pub fn remember(&mut self, reach: Reach) -> Result<(), Fault> {
        Ok(self.mark.set(self.number, reach)?)
    }

    /// Both, and the mark goes on the disk too.
    pub(super) fn finish(&mut self, reach: Reach) -> Result<(), Fault> {
        self.flush()?;
        self.remember(reach)?;
        Ok(self.mark.flush()?)
    }
}
