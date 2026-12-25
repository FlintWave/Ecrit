// SPDX-License-Identifier: GPL-3.0-or-later
//! The history of one project as a whole: the file that counts, what stands beside it in the folder, and
//! what was found when it was opened.

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ecrit_core::{DraftId, NEAR_THE_OLDEST, Past};

use super::Fault;
use super::database::{Database, Made, about};
use super::findings::SPOILED;
pub use super::findings::{Erasing, Findings};
use super::folder::{Folder, Listing, Mark, Reach, Said, Step, is_plain, wal_of};
use super::format::Stored;
use super::numbers::Numbers;
use super::rows::{Copy, Sitting};
use super::stretch::{BadEdit, Room, Stretch};
use super::take_over::TakingOver;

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
    /// The files as they were when they were opened.
    opened: [Option<Identity>; 2],
    pub(super) taking_over: Option<TakingOver>,
}

/// What a history begins with.
#[derive(Debug, Default)]
pub struct Beginning<'a> {
    /// The ID of the project, or nothing.
    pub project: &'a str,
    /// Every open draft as it is now. All of them are from after the last edit.
    pub scripts: &'a [Copy],
    /// After trouble: the edits of which nobody knows whether the old file has them, without a gap.
    pub waiting: &'a [Stored],
    /// The sessions that are open.
    pub sittings: &'a [Sitting],
    /// After trouble: the numbers of the last edit and of the last row about a file that were handed out.
    pub reach: Reach,
    /// After trouble: what the app has not shown yet. The old file is not asked for it, because the app may have
    /// shown it since.
    pub found: Findings,
}

/// A script read back, ready for [`Session::resume`](ecrit_core::Session::resume).
#[derive(Debug)]
pub struct Recalled {
    pub past: Past,
    /// The number of the last edit before the known part, for [`Database::older`].
    pub start: u64,
    /// The first edit that is missing or does not fit. The script is that from before it, and what was
    /// written since is not in it.
    pub bad: Option<BadEdit>,
    /// Something in the file is damaged, and [`History::repair`] may bring it back.
    pub is_damaged: bool,
    /// Undo or redo would need even older edits, and all of that is more text than is read back at once.
    pub is_cut_short: bool,
}

impl History {
    /// Opens the history in a folder. `None` if there has never been one.
    ///
    /// Nothing is read but the newest rows, so it is quick. If the file is damaged, or trouble was not over
    /// when the app ended, all that can still be read is taken over first. That can take seconds.
    pub fn open(folder: &Folder) -> Result<Option<(Self, Findings)>, Fault> {
        let listing = match folder.list() {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            listing => listing?,
        };
        let said = folder.read_mark()?;
        let Some(&number) = listing.histories.first() else {
            let was_there = matches!(said, Said::Flushed(_, reach) if reach != Reach::default());
            if !was_there && listing.set_aside.is_empty() && !listing.has_second_copy {
                return Ok(None);
            }
            let what = "The file is gone.".to_owned();
            return Self::rebuild(folder, what).map(Some);
        };
        let path = folder.history(number);
        let mut opened = Database::open(&path, number);
        // SQLite cannot even read a file in this mode that may not be written.
        if matches!(opened, Err(Fault::Disk(_))) && is_plain(&path) && make_writable(&path) {
            opened = Database::open(&path, number);
        }
        match opened {
            Ok(database) => Self::settle(folder, database, &listing, said).map(Some),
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
    ) -> Result<(Self, Findings), Fault> {
        let mut history = Self::with(folder, database);
        let asked = history.database.clears();
        let asked = asked.and_then(|clears| Ok((clears.is_some(), history.database.found()?)));
        let (clears, mut findings) = match asked {
            Err(Fault::Damaged(what)) => return history.rebuild_after(what),
            asked => asked?,
        };
        findings.is_mark_lost |= !matches!(said, Said::Flushed(..));
        if clears {
            findings.erasing = Some(Erasing::Finished);
        } else if listing.was_erasing {
            findings.erasing = Some(Erasing::NotDone);
        }
        // Before anything goes that says the same.
        let is_written = match history.remember(&findings) {
            Err(Fault::Damaged(what)) => return history.rebuild_later(what, findings),
            is_written => is_written?,
        };
        if clears {
            // There may be something to take over first from a file that was begun since.
            history.finish_taking_over(&mut findings);
            findings.left = history.clear()?;
        } else {
            // What does not work now is tried again when something is taken over.
            let _ = folder.finish_setting_aside();
            let remains = folder.list()?.remains.into_iter();
            for path in remains.filter(|_| is_written) {
                if folder.remove(&path).is_err() {
                    findings.left.push(path);
                }
            }
            history.set_others_aside();
        }
        history.finish_taking_over(&mut findings);
        if let Said::Flushed(_, reach) = said {
            if findings.unfinished.is_some() {
                history.database.go_on_after(reach);
            } else {
                match history.look_for_missing(reach, &mut findings) {
                    Err(Fault::Damaged(what)) => return history.rebuild_later(what, findings),
                    looked => looked?,
                }
            }
        }
        Ok((history, findings))
    }

    /// Writes down what was found, until the app has shown it. Says whether there was room for that. On a full
    /// disk it is found once more at the next opening.
    fn remember(&mut self, findings: &Findings) -> Result<bool, Fault> {
        let written = self
            .database
            .at_once(|database| database.add_found(findings));
        match written {
            Err(Fault::Full) => Ok(false),
            written => written.map(|()| true),
        }
    }

    /// Everything up to the mark was on the disk once.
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

    pub(super) fn with(folder: &Folder, database: Database) -> Self {
        let path = database.path();
        let opened = [identity(path), identity(&wal_of(path))];
        Self {
            folder: folder.clone(),
            database,
            opened,
            taking_over: None,
        }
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
        let follows = listing.histories.first().copied();
        if let Some(old) = follows {
            // Trouble is no reason to touch a file of a newer app, or one that another process has open.
            let looked = Database::look_at_remains(&folder.history(old), old);
            if let Err(fault @ (Fault::Newer(_) | Fault::InUse)) = looked {
                return Err(fault);
            }
        }
        let mut highest = listing.highest;
        if let Said::Flushed(marked, _) = folder.read_mark()? {
            highest = highest.max(marked);
        }
        let number = Folder::number_after(highest)?;
        let mut keeps = Numbers::default();
        if keeps_old {
            keeps.add(0, u64::from(number) - 1);
        }
        let history = Self::make(folder, number, Made::Trouble, follows, beginning, &keeps)?;
        history.set_others_aside();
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
        let mut database = Database::open(&path, number)?;
        database.go_on_after(beginning.reach);
        let history = Self::with(folder, database);
        history.flusher()?.finish(history.database.reach())?;
        Ok(history)
    }

    /// Takes every other history file out of the way. One that cannot be renamed is as good a source under
    /// its old name, and it is tried again at the next opening.
    fn set_others_aside(&self) {
        let others = self.folder.list().unwrap_or_default().histories;
        for number in others.into_iter().filter(|n| *n < self.database.number()) {
            let _ = self.folder.set_aside(number);
        }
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
        let said = folder.read_mark()?;
        let marked = match said {
            Said::Flushed(_, reach) => Some(reach),
            Said::Nothing | Said::Unreadable => None,
        };
        let remains = TakingOver::find(folder, u32::MAX, u64::MAX)?;
        let mut reach = remains.reach()?;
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
        // They are opened again under the names that they get now.
        drop(remains);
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
                self.take_over_some(EDITS)
            };
            match taken {
                Ok(Some(found)) => findings.add(found),
                Ok(None) => return,
                Err(fault) => {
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
            path: self.database.path().to_owned(),
            opened: self.opened,
        })
    }

    /// Whether the files are still where they were opened. If someone has deleted or replaced them,
    /// everything seems to go on, and nothing of it would be there afterwards.
    pub fn is_in_place(&self) -> bool {
        is_in_place(self.database.path(), self.opened)
    }

    /// Writes all of a file once more that was deleted or replaced while it was open, as one that was set
    /// aside. It can still be read here, and nowhere else.
    pub fn rescue(&mut self) -> Result<(), Fault> {
        make_folder(self.folder.path())?;
        let path = self.folder.name_aside(self.database.number());
        let new = self.folder.unfinished(&path);
        let written = self
            .database
            .copy_into(&new, &Arc::default())
            .and_then(|()| Ok(self.folder.put_in_place(&new, &path)?));
        if written.is_err() {
            let _ = self.folder.remove_database(&new);
        }
        written
    }

    /// Reads a script as it is after the last edit, with at least so many edits to undo and all that redo
    /// needs. `None` if the draft is not known, or if nothing leads to it any more.
    ///
    /// Ten thousand edits take some tens of milliseconds. In a paragraph as long as a novel it can be a second, and
    /// then no older ones are read than undo and redo need next.
    pub fn recall(&self, draft: DraftId, least: usize) -> Result<Option<Recalled>, Fault> {
        self.recall_while(draft, least, &|| true)
    }

    /// As [`History::recall`]. When `goes_on` says no, this ends with [`Fault::Interrupted`]: a file that somebody
    /// has made to do harm can keep a computer busy for days.
    pub(super) fn recall_while(
        &self,
        draft: DraftId,
        least: usize,
        goes_on: &dyn Fn() -> bool,
    ) -> Result<Option<Recalled>, Fault> {
        let newest = self.database.newest();
        let Some(mut stretch) = self.database.stretch(draft, newest)? else {
            return Ok(None);
        };
        while self.database.fetch(&mut stretch, EDITS)? {}
        let (mut start, is_damaged) = (stretch.copy_after(), stretch.is_damaged());
        let mut room = Room::default();
        let (past, bad) = read(stretch, &mut room, goes_on)?;
        let mut recalled = Recalled {
            past,
            start,
            bad,
            is_damaged,
            is_cut_short: false,
        };
        recalled.past.set_near(least);
        while !recalled.past.is_settled() {
            if room.is_enough() {
                // What is left is read when somebody undoes that far, unless the next undo or redo needs it.
                recalled.past.set_near(0);
                if recalled.past.is_settled() {
                    break;
                }
            }
            let is_damaged = &mut recalled.is_damaged;
            let older = self.older(draft, start, is_damaged, &mut room, goes_on)?;
            if room.is_full() {
                recalled.is_cut_short = true;
                recalled.past.set_first();
                break;
            }
            let Some((past, before)) = older else {
                recalled.past.set_first();
                break;
            };
            if recalled.past.put_before(past).is_err() {
                recalled.past.set_first();
                break;
            }
            start = before;
            recalled.start = start;
        }
        recalled.past.set_near(NEAR_THE_OLDEST);
        Ok(Some(recalled))
    }

    /// The stretch before a full copy, and where it starts. `None` if there is none that leads up to it.
    fn older(
        &self,
        draft: DraftId,
        start: u64,
        is_damaged: &mut bool,
        room: &mut Room,
        goes_on: &dyn Fn() -> bool,
    ) -> Result<Option<(Past, u64)>, Fault> {
        let mut stretch = match self.database.older(draft, start) {
            Ok(Some(stretch)) => stretch,
            Ok(None) => return Ok(None),
            Err(Fault::Damaged(_)) => {
                *is_damaged = true;
                return Ok(None);
            }
            Err(fault) => return Err(fault),
        };
        while self.database.fetch(&mut stretch, EDITS)? {}
        *is_damaged |= stretch.is_damaged();
        let before = stretch.copy_after();
        // Whether it leads up to the copy is seen when it is put before the rest.
        let (past, bad) = read(stretch, room, goes_on)?;
        // An edit that is lost was told when that was found. Any other that is not good is damage.
        let is_bad = bad.is_some_and(|bad| !self.database.lost().holds(bad.id));
        *is_damaged |= is_bad && !room.is_full();
        Ok(Some((past, before)))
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
    pub fn close(self) -> Result<(), Fault> {
        let (number, reach) = (self.database.number(), self.database.reach());
        self.database.close()?;
        let mut mark = self.folder.open_mark()?;
        mark.set(number, reach)?;
        Ok(mark.flush()?)
    }
}

/// Goes through all of a stretch, unless `goes_on` says no before the end.
pub(super) fn read(
    stretch: Stretch,
    room: &mut Room,
    goes_on: &dyn Fn() -> bool,
) -> Result<(Past, Option<BadEdit>), Fault> {
    let mut reading = stretch.start(room)?;
    if reading.go_on(room, goes_on)? {
        return Err(Fault::Interrupted);
    }
    Ok(reading.end())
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
    for script in beginning.scripts {
        database.put(script)?;
    }
    if made == Made::Trouble {
        let first = beginning.waiting.first().map(|stored| stored.id);
        let first = first.unwrap_or(beginning.reach.edit + 1);
        database.set_meta(about::TAKES_OVER, &first.to_string())?;
    }
    database.set_found(&beginning.found)
}

/// Makes a folder if there is none, for good. It holds every deleted line, so nobody else may look into it.
fn make_folder(path: &Path) -> Result<(), Fault> {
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
    path: PathBuf,
    opened: [Option<Identity>; 2],
}

impl Flusher {
    /// As [`History::is_in_place`]. What was flushed into a file that is deleted is gone all the same.
    pub fn is_in_place(&self) -> bool {
        is_in_place(&self.path, self.opened)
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

fn is_in_place(path: &Path, opened: [Option<Identity>; 2]) -> bool {
    [identity(path), identity(&wal_of(path))] == opened
}

/// What tells one file from another, whatever it is called.
#[cfg(unix)]
type Identity = (u64, u64);

#[cfg(unix)]
fn identity(path: &Path) -> Option<Identity> {
    use std::os::unix::fs::MetadataExt;
    let file = fs::metadata(path).ok()?;
    Some((file.dev(), file.ino()))
}

/// Windows does not let anyone delete or replace a file that SQLite has open.
#[cfg(not(unix))]
type Identity = ();

#[cfg(not(unix))]
fn identity(path: &Path) -> Option<Identity> {
    path.exists().then_some(())
}
