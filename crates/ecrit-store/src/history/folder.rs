// SPDX-License-Identifier: GPL-3.0-or-later
//! The files of a history and what they are called.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const SECOND_COPY: &str = "second-copy.db";
const MARK: &str = "flushed";
const SET_ASIDE: &str = "set-aside-";
const UNFINISHED: &str = ".new";

/// The folder of one history.
#[derive(Clone, Debug)]
pub struct Folder(PathBuf);

/// What lies in it.
#[derive(Debug, Default)]
pub struct Listing {
    /// The numbers of the histories, the newest first.
    pub histories: Vec<u32>,
    /// Files that were set aside, the newest first.
    pub set_aside: Vec<SetAside>,
    /// What was interrupted before it was done.
    pub unfinished: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SetAside {
    pub number: u32,
    pub path: PathBuf,
}

impl Folder {
    pub fn new(path: &Path) -> Self {
        Self(path.to_owned())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn history(&self, number: u32) -> PathBuf {
        self.0.join(format!("history-{number}.db"))
    }

    pub fn second_copy(&self) -> PathBuf {
        self.0.join(SECOND_COPY)
    }

    /// Where something is written before it gets the name that counts.
    pub fn unfinished(&self, what: &str) -> PathBuf {
        self.0.join(format!("{what}{UNFINISHED}"))
    }

    pub fn list(&self) -> io::Result<Listing> {
        let mut listing = Listing::default();
        for entry in fs::read_dir(&self.0)? {
            let path = entry?.path();
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if name.ends_with(UNFINISHED) || name.contains(&format!("{UNFINISHED}-")) {
                listing.unfinished.push(path);
            } else if let Some(number) = number_of(name) {
                if name.starts_with(SET_ASIDE) {
                    listing.set_aside.push(SetAside { number, path });
                } else if name == format!("history-{number}.db") {
                    listing.histories.push(number);
                }
            }
        }
        listing.histories.sort_unstable_by(|a, b| b.cmp(a));
        listing.set_aside.sort_unstable_by(|a, b| b.cmp(a));
        Ok(listing)
    }

    /// Gives a history that is not used any more a name that says so. The newest edits may be only in its
    /// `-wal` file, so that goes along, and first: a database without it would look whole.
    pub fn set_aside(&self, number: u32) -> io::Result<PathBuf> {
        let from = self.history(number);
        let time = compact_time(now_ms());
        let mut to = self
            .0
            .join(format!("{SET_ASIDE}{time}-history-{number}.db"));
        let mut again = 1;
        while to.exists() {
            again += 1;
            to = self
                .0
                .join(format!("{SET_ASIDE}{time}-{again}-history-{number}.db"));
        }
        rename_if_there(&wal_of(&from), &wal_of(&to))?;
        rename_if_there(&from, &to)?;
        self.sync()?;
        Ok(to)
    }

    /// Finishes setting aside that was interrupted between the two files. The `-wal` file has its new name
    /// then, and the database belongs to it.
    pub fn finish_setting_aside(&self) -> io::Result<()> {
        for entry in fs::read_dir(&self.0)? {
            let wal = entry?.path();
            let name = wal.file_name().and_then(|name| name.to_str());
            let Some(name) = name.and_then(|name| name.strip_suffix("-wal")) else {
                continue;
            };
            let to = self.0.join(name);
            if let Some(number) = number_of(name).filter(|_| name.starts_with(SET_ASIDE)) {
                let from = self.history(number);
                if !to.exists() && !wal_of(&from).exists() {
                    rename_if_there(&from, &to)?;
                }
            }
        }
        Ok(())
    }

    /// Makes the names in the folder last through a power cut. Windows has no way to ask for that.
    pub fn sync(&self) -> io::Result<()> {
        if cfg!(windows) {
            return Ok(());
        }
        File::open(&self.0)?.sync_all()
    }

    /// The history and the edit up to which everything was flushed, if that was written down whole.
    pub fn read_mark(&self) -> Option<(u32, u64)> {
        let text = fs::read_to_string(self.0.join(MARK)).ok()?;
        let (said, sum) = text.trim_end().rsplit_once(" crc32 ")?;
        if format!("{:08x}", crc32fast::hash(said.as_bytes())) != sum {
            return None;
        }
        let (number, edit) = said.strip_prefix("history ")?.split_once(" edit ")?;
        Some((number.parse().ok()?, edit.parse().ok()?))
    }

    /// Opens the file that remembers how far the history was flushed.
    pub fn open_mark(&self) -> io::Result<Mark> {
        let mut options = OpenOptions::new();
        let options = options.write(true).create(true).truncate(false);
        Ok(Mark(options.open(self.0.join(MARK))?))
    }
}

/// Remembers outside the database how far that was flushed. A `-wal` file that is gone or cut short does
/// not look like a fault, only like fewer edits.
///
/// It is not flushed itself. After a power cut it may name an older edit, or nothing readable, and then
/// it says less than it could. It never says more than is there.
#[derive(Debug)]
pub struct Mark(File);

impl Mark {
    pub fn set(&mut self, number: u32, edit: u64) -> io::Result<()> {
        let said = format!("history {number} edit {edit}");
        let sum = crc32fast::hash(said.as_bytes());
        // Always as long as before, so that it is overwritten in place.
        let line = format!("{:<79}\n", format!("{said} crc32 {sum:08x}"));
        self.0.seek(SeekFrom::Start(0))?;
        self.0.write_all(line.as_bytes())
    }
}

/// The number in `history-3.db` at the end of a name.
fn number_of(name: &str) -> Option<u32> {
    let (_, number) = name.strip_suffix(".db")?.rsplit_once("history-")?;
    number.parse().ok()
}

pub fn wal_of(database: &Path) -> PathBuf {
    let mut name = database.as_os_str().to_owned();
    name.push("-wal");
    name.into()
}

fn rename_if_there(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

pub fn remove_if_there(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Removes a database with everything that belongs to it.
pub fn remove_database(path: &Path) -> io::Result<()> {
    remove_if_there(&wal_of(path))?;
    remove_if_there(path)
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
        assert_eq!(
            number_of("set-aside-20261224T153012Z-history-12.db"),
            Some(12)
        );
        for name in [
            "history-3.db-wal",
            "history-.db",
            "second-copy.db",
            "history-x.db",
        ] {
            assert_eq!(number_of(name), None);
        }
    }
}
