// SPDX-License-Identifier: GPL-3.0-or-later
//! The files of a history and what they are called.

use std::collections::HashSet;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use super::numbers::HIGHEST;

/// No file of a history has a higher number. Nobody ever gets there by writing.
const HIGHEST_FILE: u32 = 999_999_999;
const SECOND_COPY: &str = "second-copy.db";
const MARK: &str = "flushed";
const SIGN: &str = "open";
const SET_ASIDE: &str = "set-aside-";
/// Comes after the time in the name of a file that was set aside when it is not one that was used here.
const OTHER: &str = "-other-";
const UNFINISHED: &str = ".new";
/// Comes before that in the name of a file that is written to erase something.
const ERASING: &str = ".erasing";
/// What SQLite puts beside a database, under the name of that and one of these.
const BESIDE: [&str; 3] = ["-wal", "-journal", "-shm"];

/// The folder of one history. Everything that is done to its files as a whole goes through here.
#[derive(Clone)]
pub struct Folder {
    path: PathBuf,
    watch: Option<Watch>,
    /// Whether the files of a history that is given up stay open, so that they can be written once more when somebody
    /// deletes them.
    holds: bool,
}

/// Something that is about to be done to the files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Something is written into a database.
    Commit(PathBuf),
    Flush(PathBuf),
    /// The names in the folder are made to last.
    FlushNames,
    Rename(PathBuf, PathBuf),
    Remove(PathBuf),
    /// Some more of a file that somebody has deleted is read, to be written under this name.
    ReadDeleted(PathBuf),
    /// Some more is taken over into this file from earlier ones.
    TakeOver(PathBuf),
}

/// Is asked before every step, and can refuse it as a disk would. The tests look at the files at that
/// moment, which are then what a killed app leaves behind.
pub type Watch = Arc<dyn Fn(&Step) -> io::Result<()> + Send + Sync>;

/// What lies in it.
#[derive(Debug, Default)]
pub struct Listing {
    /// The numbers of the histories, the newest first.
    pub histories: Vec<u32>,
    /// Files that were set aside, those that were used here before others, and the newest first.
    pub set_aside: Vec<SetAside>,
    /// What was interrupted before it was done, and what belongs to a database that is gone.
    pub remains: Vec<PathBuf>,
    /// The `-wal` files whose database is gone, with its number. There may be edits in one that are nowhere
    /// else, and it is of use again when somebody puts the database back. So only erasing removes them.
    pub alone: Vec<(u32, PathBuf)>,
    pub has_second_copy: bool,
    /// Erasing was interrupted before the new file was finished.
    pub was_erasing: bool,
    /// The highest number in any name, also of files that are only remains. A new file never gets a
    /// number that was used: SQLite would take an old `-wal` file for its own.
    pub highest: u32,
}

impl Listing {
    /// Whether there is anything besides a history that says that there was one.
    pub(super) fn has_anything_aside(&self) -> bool {
        !self.set_aside.is_empty() || !self.alone.is_empty() || self.has_second_copy
    }

    /// Whether the history with this number, or one that followed it, was written once more. That is set aside only
    /// because the one with this number is not whole, or not ours. All others that are set aside are older.
    pub(super) fn is_written_again(&self, number: u32) -> bool {
        let mut own = self.set_aside.iter().filter(|aside| !aside.is_other);
        own.any(|aside| aside.number >= number)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetAside {
    pub number: u32,
    pub path: PathBuf,
    /// Somebody has put it into the folder while another history was used.
    pub is_other: bool,
}

/// How far a history was flushed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reach {
    /// The number of the last edit.
    pub edit: u64,
    /// The number of the last row about a script file.
    pub file: u64,
}

/// What the file says that remembers how far the history was flushed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    /// There is no such file.
    Nothing,
    /// It is damaged, or a power cut came while it was new.
    Unreadable,
    /// The number of the history file, and how far it was flushed.
    Flushed(u32, Reach),
}

/// So many more edits than there are in the file were never flushed. A thousand edits every second would take 35 years.
const LEAP: u64 = 1 << 40;

impl Said {
    /// What it says of a history that goes this far. Whoever has written that very many more edits were flushed has not
    /// written them, and there might be no number left for the next one.
    pub(super) fn of(self, reach: Reach) -> Self {
        match self {
            Self::Flushed(_, said) if !said.can_follow(reach) => Self::Unreadable,
            said => said,
        }
    }
}

impl Reach {
    /// Whether a history that went as far as this once can be the same one that goes only that far now.
    pub(super) fn can_follow(self, now: Self) -> bool {
        self.edit <= now.edit.saturating_add(LEAP) && self.file <= now.file.saturating_add(LEAP)
    }
}

impl fmt::Debug for Folder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Folder").field(&self.path).finish()
    }
}

impl Folder {
    pub fn new(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
            watch: None,
            holds: cfg!(unix),
        }
    }

    pub fn watched(path: &Path, watch: Watch) -> Self {
        Self {
            watch: Some(watch),
            ..Self::new(path)
        }
    }

    /// The same folder as it is used on Windows. Nobody can delete a file there that is open, and nobody can rename one that
    /// SQLite had open here. So nothing stays open, and everything has to be right without that.
    pub fn as_on_windows(self) -> Self {
        Self {
            holds: false,
            ..self
        }
    }

    pub(super) fn holds(&self) -> bool {
        self.holds
    }

    pub(super) fn about_to(&self, step: impl FnOnce() -> Step) -> io::Result<()> {
        self.watch.as_ref().map_or(Ok(()), |watch| watch(&step()))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn history(&self, number: u32) -> PathBuf {
        self.path.join(format!("history-{number}.db"))
    }

    pub fn second_copy(&self) -> PathBuf {
        self.path.join(SECOND_COPY)
    }

    pub fn mark(&self) -> PathBuf {
        self.path.join(MARK)
    }

    /// Whoever may write in the history has a lock on this file. There is nothing in it.
    pub fn sign(&self) -> PathBuf {
        self.path.join(SIGN)
    }

    /// Where something is written before it gets the name that counts.
    pub fn unfinished(&self, path: &Path) -> PathBuf {
        with_ending(path, UNFINISHED)
    }

    pub fn unfinished_erasing(&self, path: &Path) -> PathBuf {
        with_ending(&with_ending(path, ERASING), UNFINISHED)
    }

    pub fn list(&self) -> io::Result<Listing> {
        let mut names = vec![];
        for entry in fs::read_dir(&self.path)? {
            // A name that is no text is none of ours.
            names.extend(entry?.file_name().into_string());
        }
        let all: HashSet<&str> = names.iter().map(String::as_str).collect();
        let mut listing = Listing::default();
        for name in &names {
            let database = BESIDE.iter().find_map(|end| name.strip_suffix(end));
            let whole = database.unwrap_or(name);
            let whole = whole.strip_suffix(UNFINISHED).unwrap_or(whole);
            let erasing = whole.strip_suffix(ERASING);
            listing.was_erasing |= erasing.is_some();
            let whole = erasing.unwrap_or(whole);
            let number = number_of(whole);
            if number.is_none() && whole != SECOND_COPY {
                continue;
            }
            listing.highest = listing.highest.max(number.unwrap_or(0));
            let path = self.path.join(name);
            let is_alone = database.is_some_and(|database| !all.contains(database));
            let is_finished = whole == database.unwrap_or(name);
            let has_edits = is_finished && name.ends_with(BESIDE[0]) && size_of(&path) > 0;
            if let Some(number) = number.filter(|_| is_alone && has_edits) {
                listing.alone.push((number, path));
            } else if is_alone || !is_finished {
                listing.remains.push(path);
            } else if database.is_some() {
                // It stands beside its database.
            } else if let Some(number) = number {
                if name.starts_with(SET_ASIDE) {
                    let is_other = name.contains(OTHER);
                    listing.set_aside.push(SetAside {
                        number,
                        path,
                        is_other,
                    });
                } else {
                    listing.histories.push(number);
                }
            } else {
                listing.has_second_copy = true;
            }
        }
        listing.histories.sort_unstable_by(|a, b| b.cmp(a));
        // Of two with one number, the later one was written once more, because the one before was not what it should be.
        listing.set_aside.sort_by_cached_key(|aside| {
            let order = (!aside.is_other, aside.number, order_of(&aside.path));
            std::cmp::Reverse(order)
        });
        listing.remains.sort_unstable();
        Ok(listing)
    }

    /// The number after one, for a new file.
    pub(super) fn number_after(number: u32) -> io::Result<u32> {
        let next = Some(number + 1).filter(|next| *next <= HIGHEST_FILE);
        next.ok_or_else(|| io::Error::other("The numbers of the files are used up."))
    }

    /// Gives a history that is not used any more a name that says so. The newest edits may be only in its
    /// `-wal` file, so that goes along, and first: a database without it would look whole.
    pub fn set_aside(&self, number: u32) -> io::Result<PathBuf> {
        self.rename_aside(number, self.name_aside(number), true)
    }

    /// The same for one that somebody has put there while another was used. The `-wal` file beside it need not
    /// be its own.
    pub(super) fn set_other_aside(&self, number: u32, has_own_wal: bool) -> io::Result<PathBuf> {
        self.rename_aside(number, self.name_other_aside(number), has_own_wal)
    }

    /// What was set aside turns out to be of another history. If its `-wal` file is not its own, that stays alone.
    pub(super) fn is_other_after_all(&self, aside: &SetAside, has_own_wal: bool) -> io::Result<()> {
        let to = self.name_other_aside(aside.number);
        self.rename_with(&aside.path, to, has_own_wal).map(|_| ())
    }

    /// Gives a database its `-wal` file back that has the name already under which both were to be set aside, because the
    /// disk had refused the rest of that. With another name for the database nobody could tell any more that the two belong
    /// together, and what is only in the `-wal` file would count as lost.
    fn take_wal_back(&self, database: &Path) -> io::Result<()> {
        let name = |path: &Path| path.file_name()?.to_str().map(str::to_owned);
        let number = name(database).and_then(|name| number_of(&name));
        if !is_there(database) || size_of(&wal_of(database)) > 0 {
            return Ok(());
        }
        // One that is set aside already only ever gets a name that says that it is of another history.
        let is_used = number.is_some_and(|number| self.history(number) == database);
        let is_its_own = |path: &Path| {
            let is_other = |name: String| name.contains(OTHER);
            name(path)
                .is_some_and(|name| name.starts_with(SET_ASIDE) && (is_used || is_other(name)))
        };
        let alone = self.list()?.alone.into_iter();
        let alone = alone.filter(|(own, path)| Some(*own) == number && is_its_own(path));
        match alone
            .map(|(_, path)| path)
            .max_by_key(|path| order_of(path))
        {
            Some(wal) => self.rename_if_there(&wal, &wal_of(database)),
            None => Ok(()),
        }
    }

    fn rename_aside(&self, number: u32, to: PathBuf, with_wal: bool) -> io::Result<PathBuf> {
        self.rename_with(&self.history(number), to, with_wal)
    }

    fn rename_with(&self, from: &Path, to: PathBuf, with_wal: bool) -> io::Result<PathBuf> {
        if with_wal {
            self.take_wal_back(from)?;
            self.rename_if_there(&wal_of(from), &wal_of(&to))?;
        }
        if let Err(error) = self.rename_if_there(from, &to) {
            // They belong together, also when something else holds on to one of them.
            self.rename_if_there(&wal_of(&to), &wal_of(from))?;
            return Err(error);
        }
        self.flush_names()?;
        Ok(to)
    }

    /// The same for the second copy, which was made from the history with this number.
    pub fn set_second_copy_aside(&self, number: u32) -> io::Result<()> {
        self.rename_second_copy(self.name_aside(number)).map(|_| ())
    }

    /// The same for one of another history.
    pub(super) fn set_other_second_copy_aside(&self, number: u32) -> io::Result<PathBuf> {
        self.rename_second_copy(self.free_name(number, OTHER))
    }

    fn rename_second_copy(&self, to: PathBuf) -> io::Result<PathBuf> {
        self.rename_if_there(&self.second_copy(), &to)?;
        self.flush_names()?;
        Ok(to)
    }

    /// A free name for a history that is set aside now.
    pub(super) fn name_aside(&self, number: u32) -> PathBuf {
        self.free_name(number, "-")
    }

    /// The same for one of somebody else.
    pub(super) fn name_other_aside(&self, number: u32) -> PathBuf {
        self.free_name(number, OTHER)
    }

    fn free_name(&self, number: u32, before: &str) -> PathBuf {
        let time = compact_time(now_ms());
        let name = |again: &str| format!("{SET_ASIDE}{time}{again}{before}history-{number}.db");
        let mut path = self.path.join(name(""));
        let mut again = 1;
        while is_there(&path) || is_there(&wal_of(&path)) {
            again += 1;
            path = self.path.join(name(&format!("-{again}")));
        }
        path
    }

    /// Finishes what was interrupted before a file that was set aside had its name: only its `-wal` file was
    /// given the new one, or both were being written once more after somebody had deleted them. A database that
    /// was only written in part is taken as it is. It is damaged, and what is in it can be read.
    pub fn finish_setting_aside(&self) -> io::Result<()> {
        let listing = self.list()?;
        let alone = listing.alone.iter().map(|(_, path)| path);
        for left in listing.remains.iter().chain(alone) {
            let name = left.file_name().and_then(|name| name.to_str());
            let name = name.map(|name| name.strip_suffix("-wal").unwrap_or(name));
            let name = name.map(|name| name.strip_suffix(UNFINISHED).unwrap_or(name));
            let Some(name) = name.filter(|name| name.starts_with(SET_ASIDE)) else {
                continue;
            };
            let to = self.path.join(name);
            let Some(number) = number_of(name).filter(|_| !is_there(&to)) else {
                continue;
            };
            let new = self.unfinished(&to);
            if is_there(&new) {
                if !is_there(&wal_of(&to)) {
                    self.rename_if_there(&wal_of(&new), &wal_of(&to))?;
                }
                self.rename_if_there(&new, &to)?;
            } else if is_there(&wal_of(&to)) && !is_there(&wal_of(&self.history(number))) {
                // It was used until then, and belongs to it.
                self.rename_if_there(&self.history(number), &to)?;
            } else {
                continue;
            }
            self.flush_names()?;
        }
        Ok(())
    }

    /// The number of a new file that was written after trouble and did not get its name any more, if it is newer
    /// than all others. It may have edits that are nowhere else.
    pub(super) fn unfinished_history(&self, listing: &Listing) -> Option<u32> {
        let names = listing
            .remains
            .iter()
            .filter_map(|path| path.file_name()?.to_str());
        let histories = names.filter_map(|name| name.strip_suffix(UNFINISHED));
        let histories = histories.filter(|name| !name.starts_with(SET_ASIDE));
        let last = histories.filter_map(number_of).max()?;
        // One that was used after it has all that is in it.
        let own = listing.set_aside.iter().filter(|aside| !aside.is_other);
        let own = own.map(|aside| &aside.number);
        let mut used = listing.histories.iter().chain(own);
        used.all(|number| *number < last).then_some(last)
    }

    /// Gives a finished file the name that counts, for good. It has to be closed.
    pub fn put_in_place(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.flush_file(from)?;
        self.about_to(|| Step::Rename(from.to_owned(), to.to_owned()))?;
        fs::rename(from, to)?;
        self.flush_names()
    }

    /// Puts a file on the disk that nothing has open. Closing it here would let go of the lock that SQLite
    /// has on it.
    pub(super) fn flush_file(&self, path: &Path) -> io::Result<()> {
        self.about_to(|| Step::Flush(path.to_owned()))?;
        // Windows flushes only what may be written.
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        file.sync_all()
    }

    /// Makes the names in the folder last through a power cut. Windows has no way to ask for that.
    pub fn flush_names(&self) -> io::Result<()> {
        self.about_to(|| Step::FlushNames)?;
        if cfg!(windows) {
            return Ok(());
        }
        File::open(&self.path)?.sync_all()
    }

    pub fn read_mark(&self) -> io::Result<Said> {
        let path = self.mark();
        if !is_plain(&path) {
            // Reading from a pipe would wait for ever.
            return Ok(Said::Unreadable);
        }
        let mut line = vec![];
        let read = File::open(&path).and_then(|file| file.take(1_000).read_to_end(&mut line));
        match read {
            Ok(_) => Ok(mark_in(&line).unwrap_or(Said::Unreadable)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Said::Nothing),
            Err(error) => Err(error),
        }
    }

    /// Opens the file that remembers how far the history was flushed.
    pub fn open_mark(&self) -> io::Result<Mark> {
        if !is_plain(&self.mark()) {
            // What a link leads to is not ours, and would be written over.
            fs::remove_file(self.mark())?;
        }
        let mut options = OpenOptions::new();
        let options = options.write(true).create(true).truncate(false);
        Ok(Mark(options.open(self.mark())?))
    }

    fn rename_if_there(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.about_to(|| Step::Rename(from.to_owned(), to.to_owned()))?;
        gone_is_fine(fs::rename(from, to))
    }

    pub fn remove(&self, path: &Path) -> io::Result<()> {
        self.about_to(|| Step::Remove(path.to_owned()))?;
        gone_is_fine(fs::remove_file(path))
    }

    /// Removes a database with everything that SQLite has put beside it. The database goes last, because
    /// it is what the rest is found by.
    pub fn remove_database(&self, path: &Path) -> io::Result<()> {
        for end in BESIDE {
            let beside = with_ending(path, end);
            if is_there(&beside) {
                self.remove(&beside)?;
            }
        }
        self.remove(path)
    }
}

/// Remembers outside the database how far that was flushed. A `-wal` file that is gone or cut short does
/// not look like a fault, only like fewer edits.
///
/// It is not flushed each time. After a power cut it may name an older edit, or nothing readable, and
/// then it says less than it could. It never says more than is there.
#[derive(Debug)]
pub struct Mark(File);

impl Mark {
    pub fn set(&mut self, number: u32, reach: Reach) -> io::Result<()> {
        self.0.seek(SeekFrom::Start(0))?;
        self.0.write_all(mark_line(number, reach).as_bytes())
    }

    pub fn flush(&self) -> io::Result<()> {
        self.0.sync_all()
    }
}

/// Always as long as before, so that it is overwritten in place.
fn mark_line(number: u32, reach: Reach) -> String {
    let Reach { edit, file } = reach;
    let said = format!("history {number} edit {edit} file {file}");
    let sum = crc32fast::hash(said.as_bytes());
    format!("{:<99}\n", format!("{said} crc32 {sum:08x}"))
}

fn mark_in(line: &[u8]) -> Option<Said> {
    let line = std::str::from_utf8(line).ok()?.lines().next()?;
    let (said, sum) = line.trim_end().rsplit_once(" crc32 ")?;
    if format!("{:08x}", crc32fast::hash(said.as_bytes())) != sum {
        return None;
    }
    let (number, said) = said.strip_prefix("history ")?.split_once(" edit ")?;
    let (edit, file) = said.split_once(" file ")?;
    let reach = Reach {
        edit: edit.parse().ok()?,
        file: file.parse().ok()?,
    };
    let number = number.parse().ok()?;
    let can_be = number <= HIGHEST_FILE && reach.edit <= HIGHEST && reach.file <= HIGHEST;
    can_be.then_some(Said::Flushed(number, reach))
}

fn size_of(path: &Path) -> u64 {
    fs::symlink_metadata(path).map_or(0, |found| found.len())
}

/// Whether there is something with this name, also a link that leads nowhere.
fn is_there(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Whether a database and everything that SQLite may read along with it are files, as far as they are there.
pub(super) fn are_plain(database: &Path) -> bool {
    let beside = BESIDE.map(|end| with_ending(database, end));
    is_plain(database) && beside.iter().all(|beside| is_plain(beside))
}

/// Whether there is a file, or nothing at all. A link, a pipe or a folder is neither.
pub(super) fn is_plain(path: &Path) -> bool {
    fs::symlink_metadata(path).map_or(true, |found| found.is_file())
}

/// The time in the name of a file that was set aside, and which one it is of those with the same time.
fn order_of(path: &Path) -> (String, u32, PathBuf) {
    let name = path.file_name().and_then(|name| name.to_str());
    let name = name.and_then(|name| name.strip_prefix(SET_ASIDE));
    let mut parts = name.unwrap_or_default().split('-');
    let time = parts.next().unwrap_or_default().to_owned();
    let again = parts.next().and_then(|again| again.parse().ok());
    (time, again.unwrap_or(1), path.to_owned())
}

/// The number in `history-3.db`, in `set-aside-20261224T153012Z-history-3.db`, and in
/// `set-aside-20261224T153012Z-other-history-3.db`.
fn number_of(name: &str) -> Option<u32> {
    let (before, number) = name.strip_suffix(".db")?.rsplit_once("history-")?;
    let number = number.parse().ok()?;
    let is_ours = before.is_empty() || before.starts_with(SET_ASIDE);
    (is_ours && number <= HIGHEST_FILE && name.ends_with(&format!("history-{number}.db")))
        .then_some(number)
}

fn with_ending(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(ending);
    name.into()
}

pub fn wal_of(database: &Path) -> PathBuf {
    with_ending(database, "-wal")
}

fn gone_is_fine(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// The time of day, in milliseconds since 1970.
pub fn now_ms() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| i64::try_from(since.as_millis()).unwrap_or(0))
}

/// A time in UTC that is fit for a file name, such as `20261224T153012Z`.
fn compact_time(ms: i64) -> String {
    let seconds = ms.div_euclid(1_000);
    let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Days since 1 March of the year 0, so that the leap day is the last of its year.
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + i64::from(month <= 2);
    let (hour, minute, second) = (rest / 3_600, rest / 60 % 60, rest % 60);
    format!("{year:04}{month:02}{day:02}T{hour:02}{minute:02}{second:02}Z")
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use super::*;

    #[test]
    fn times_are_those_of_the_calendar() {
        for (seconds, name) in [
            (0, "19700101T000000Z"),
            (951_782_400, "20000229T000000Z"),
            (1_709_251_199, "20240229T235959Z"),
            (1_709_251_200, "20240301T000000Z"),
            (1_798_126_212, "20261224T153012Z"),
            (4_102_444_799, "20991231T235959Z"),
        ] {
            assert_eq!(compact_time(seconds * 1_000), name);
        }
    }

    #[test]
    fn numbers_are_read_from_names() {
        assert_eq!(number_of("history-3.db"), Some(3));
        let aside = "set-aside-20261224T153012Z-history-12.db";
        assert_eq!(number_of(aside), Some(12));
        let other = "set-aside-20261224T153012Z-other-history-12.db";
        assert_eq!(number_of(other), Some(12));
        for name in [
            "history-3.db-wal",
            "history-.db",
            "history-03.db",
            "history-+3.db",
            "my history-3.db",
            "second-copy.db",
            "history-x.db",
            "history-1000000000.db",
            "history-4294967295.db",
            "history-4294967296.db",
        ] {
            assert_eq!(number_of(name), None, "{name}");
        }
    }

    /// The disk lets the `-wal` file have its new name, and then refuses the database and the way back.
    #[test]
    fn a_wal_file_goes_where_its_database_goes_however_often_that_is_refused() {
        let path = std::env::temp_dir().join(format!("ecrit-names-{}", std::process::id()));
        let aside = |is_other| SetAside {
            number: 1,
            path: path.join("set-aside-20261224T153012Z-history-1.db"),
            is_other,
        };
        type Way = fn(&Folder, &SetAside) -> io::Result<()>;
        let ways: [(bool, Way); 3] = [
            (true, |folder, _| folder.set_aside(1).map(|_| ())),
            (true, |folder, _| {
                folder.set_other_aside(1, true).map(|_| ())
            }),
            (false, |folder, aside| {
                folder.is_other_after_all(aside, true)
            }),
        ];
        for (n, (is_used, way)) in ways.into_iter().enumerate() {
            let _ = fs::remove_dir_all(&path);
            fs::create_dir(&path).unwrap();
            let database = if is_used {
                path.join("history-1.db")
            } else {
                aside(false).path
            };
            fs::write(&database, "one").unwrap();
            fs::write(wal_of(&database), "two").unwrap();
            let asked = std::sync::atomic::AtomicUsize::new(0);
            let folder = Folder::watched(
                &path,
                Arc::new(move |step| {
                    let is_name = matches!(step, Step::Rename(..));
                    let asked = asked.fetch_add(usize::from(is_name), Ordering::Relaxed);
                    match is_name && [1, 2, 3].contains(&asked) {
                        true => Err(io::ErrorKind::PermissionDenied.into()),
                        false => Ok(()),
                    }
                }),
            );
            // The second time it cannot even be taken back.
            for _ in 0..2 {
                assert!(way(&folder, &aside(false)).is_err(), "way {n}");
                assert!(is_there(&database) && !is_there(&wal_of(&database)));
            }
            way(&folder, &aside(false)).unwrap();
            let listing = folder.list().unwrap();
            let [now] = &listing.set_aside[..] else {
                panic!("way {n}: {listing:?}");
            };
            assert!(listing.alone.is_empty() && listing.histories.is_empty());
            assert_eq!(now.is_other, n > 0);
            assert_eq!(fs::read(&now.path).unwrap(), b"one");
            assert_eq!(fs::read(wal_of(&now.path)).unwrap(), b"two");
        }
        // One of ours that is alone never goes to a database that is set aside already.
        let folder = Folder::new(&path);
        let [now] = &folder.list().unwrap().set_aside[..] else {
            panic!("it is gone");
        };
        fs::remove_file(wal_of(&now.path)).unwrap();
        let alone = path.join("set-aside-20250101T000000Z-history-1.db-wal");
        fs::write(&alone, "ours").unwrap();
        folder.is_other_after_all(now, true).unwrap();
        assert_eq!(fs::read(&alone).unwrap(), b"ours");
        fs::remove_dir_all(&path).unwrap();
    }

    #[test]
    fn the_mark_is_one_line_as_described() {
        let reach = Reach {
            edit: 48_210,
            file: 96,
        };
        let line = mark_line(3, reach);
        assert_eq!(line.len(), 100);
        assert_eq!(mark_in(line.as_bytes()), Some(Said::Flushed(3, reach)));
        let described = include_str!("../../FORMAT.md").replace("\r\n", "\n");
        assert!(described.contains(&format!("\n{}\n", line.trim_end())));
        // Whatever byte changes, it is noticed.
        for at in 0..line.trim_end().len() {
            let mut spoiled = line.clone().into_bytes();
            spoiled[at] ^= 1;
            assert_eq!(mark_in(&spoiled), None, "byte {at}");
        }
        for cut in [0, 1, 20, 42] {
            assert_eq!(mark_in(&line.as_bytes()[..cut]), None);
        }
        let largest = Reach {
            edit: HIGHEST,
            file: HIGHEST,
        };
        let line = mark_line(HIGHEST_FILE, largest);
        assert_eq!(line.len(), 100);
        let said = Said::Flushed(HIGHEST_FILE, largest);
        assert_eq!(mark_in(line.as_bytes()), Some(said));
        // Numbers that nobody can have reached are nobody's.
        let beyond =
            |number, edit, file| mark_in(mark_line(number, Reach { edit, file }).as_bytes());
        assert_eq!(beyond(HIGHEST_FILE + 1, 1, 1), None);
        assert_eq!(beyond(1, HIGHEST + 1, 1), None);
        assert_eq!(beyond(1, 1, u64::MAX), None);
    }
}
