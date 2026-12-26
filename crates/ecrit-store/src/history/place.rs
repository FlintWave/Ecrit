// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether the files of a history are still where they were opened. If someone has deleted or replaced them,
//! everything seems to go on, and nothing of it would be there afterwards.

use std::fs::{self, File};
use std::io::{self, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use super::folder::{is_plain, wal_of};

/// It is looked so many times, a millisecond apart, whether something has arrived that is written just now.
const LOOKS: u32 = 20;

/// A database and its `-wal` file as they were when they were opened.
#[derive(Clone, Debug)]
pub(super) struct Place {
    path: PathBuf,
    opened: [Option<Identity>; 2],
    /// Not the database: closing that would let go of the lock that SQLite has on it.
    wal: Option<Arc<Mutex<File>>>,
}

/// What tells one file from another, whatever it is called.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity {
    number: (u64, u64),
    size: u64,
    changed: Option<SystemTime>,
}

impl Place {
    /// For a database that was just opened.
    pub fn of(path: &Path) -> Self {
        // On Windows SQLite could not remove it while it is open here.
        let wal = if cfg!(unix) {
            File::open(wal_of(path)).ok()
        } else {
            None
        };
        Self {
            path: path.to_owned(),
            opened: identities(path),
            wal: wal.map(|wal| Arc::new(Mutex::new(wal))),
        }
    }

    pub fn is_the_same(&self) -> bool {
        let [Some(old_database), Some(old_wal)] = self.opened else {
            return false;
        };
        let [Some(database), Some(wal)] = identities(&self.path) else {
            return false;
        };
        if wal.number == old_wal.number {
            return database.number == old_database.number;
        }
        // On a network share the numbers of files can change while they are open. What is written here still
        // arrives there then. It does not in copies that somebody has put in their place, which shows at the
        // latest after the next edit. Before the first one only the database can tell.
        self.arrives() && (wal.size > 0 || database.is_unchanged(&old_database))
    }

    /// Whether the `-wal` file that is there now holds everything that was written into the one that is open.
    fn arrives(&self) -> bool {
        let path = wal_of(&self.path);
        let Some(own) = self.wal.as_ref() else {
            return false;
        };
        let own = own.lock().unwrap_or_else(PoisonError::into_inner);
        has_arrived(&own, &path)
    }
}

/// Whether an open file is the one at a path, or everything in it is there too.
pub(super) fn is_at(own: &File, path: &Path) -> bool {
    let number = |file: io::Result<fs::Metadata>| file.ok().map(|file| number_of(&file));
    let there = number(fs::symlink_metadata(path));
    (there.is_some() && there == number(own.metadata())) || has_arrived(own, path)
}

fn has_arrived(own: &File, path: &Path) -> bool {
    if !is_plain(path) {
        return false;
    }
    let is_there = || -> io::Result<bool> {
        // It may still be on its way to another computer.
        own.sync_data()?;
        hold_the_same(own, &File::open(path)?)
    };
    for _ in 0..LOOKS {
        match is_there() {
            Ok(true) => return true,
            Ok(false) => std::thread::sleep(Duration::from_millis(1)),
            Err(_) => return false,
        }
    }
    false
}

impl Identity {
    fn of(path: &Path) -> Option<Self> {
        let file = fs::metadata(path).ok()?;
        Some(Self {
            number: number_of(&file),
            size: file.len(),
            changed: file.modified().ok(),
        })
    }

    fn is_unchanged(&self, before: &Self) -> bool {
        (self.size, self.changed) == (before.size, before.changed)
    }
}

fn identities(path: &Path) -> [Option<Identity>; 2] {
    [Identity::of(path), Identity::of(&wal_of(path))]
}

#[cfg(unix)]
fn number_of(file: &fs::Metadata) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt;
    (file.dev(), file.ino())
}

/// Windows does not let anyone delete or replace a file that SQLite has open.
#[cfg(not(unix))]
fn number_of(_: &fs::Metadata) -> (u64, u64) {
    (0, 0)
}

/// Compares two files from their start on.
fn hold_the_same(mut one: &File, mut other: &File) -> io::Result<bool> {
    let (mut here, mut there) = (vec![0; 1 << 16], vec![0; 1 << 16]);
    one.rewind()?;
    loop {
        let count = one.read(&mut here)?;
        if other.read(&mut there)? != count || here[..count] != there[..count] {
            return Ok(false);
        }
        if count == 0 {
            return Ok(true);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::folder::Folder;
    use super::super::open::{Beginning, History};
    use super::*;

    /// A history in a folder of its own, which goes with it.
    struct Test {
        path: PathBuf,
        history: Option<History>,
    }

    impl Test {
        fn new(name: &str) -> Self {
            let name = format!("ecrit-place-{name}-{}", std::process::id());
            let path = std::env::temp_dir().join(name);
            fs::create_dir_all(&path).unwrap();
            let history = History::begin(&Folder::new(&path), &Beginning::default()).unwrap();
            let history = Some(history);
            Self { path, history }
        }

        fn writes(&mut self, what: &str) {
            let database = self.history.as_mut().unwrap().database_mut();
            database.set_meta("project", what).unwrap();
        }

        fn file(&self, number: usize) -> PathBuf {
            self.path.join(["history-1.db", "history-1.db-wal"][number])
        }

        /// The files as a share shows them that has given some of them other numbers.
        fn place(&self, others: &[usize]) -> Place {
            let mut place = Place::of(&self.file(0));
            for &file in others {
                place.opened[file].as_mut().unwrap().number.1 += 1;
            }
            place
        }

        /// A file is replaced by a copy that does not differ from it in anything but its number.
        fn is_replaced(&self, number: usize) {
            let (path, copy) = (self.file(number), self.path.join("copy"));
            fs::copy(&path, &copy).unwrap();
            let changed = fs::metadata(&path).unwrap().modified().unwrap();
            File::options()
                .write(true)
                .open(&copy)
                .unwrap()
                .set_modified(changed)
                .unwrap();
            fs::rename(copy, path).unwrap();
        }
    }

    impl Drop for Test {
        fn drop(&mut self) {
            drop(self.history.take());
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn files_that_get_other_numbers_are_the_same() {
        let mut test = Test::new("numbers");
        for is_written in [false, true] {
            let size = fs::metadata(test.file(1)).unwrap().len();
            assert_eq!(size > 0, is_written);
            assert!(test.place(&[]).is_the_same());
            let place = test.place(&[0, 1]);
            assert!(place.is_the_same());
            test.writes("one more");
            assert!(place.is_the_same(), "what is written arrives there");
        }
        // Nothing that happens to a share changes only this one.
        assert!(!test.place(&[0]).is_the_same());
    }

    /// Something is written all the time while it is looked.
    #[test]
    fn what_is_just_being_written_does_not_look_like_another_file() {
        let mut test = Test::new("busy");
        test.writes("first");
        let place = test.place(&[0, 1]);
        std::thread::scope(|scope| {
            let looks = scope.spawn(|| (0..200).all(|_| place.is_the_same()));
            let mut n = 0;
            while !looks.is_finished() {
                n += 1;
                test.writes(&format!("{n}"));
            }
            assert!(looks.join().unwrap());
        });
    }

    #[test]
    fn copies_in_their_place_are_not_the_same() {
        let mut test = Test::new("copies");
        test.writes("something");
        let place = test.place(&[]);
        test.is_replaced(0);
        assert!(!place.is_the_same(), "only the database");
        test.is_replaced(1);
        test.writes("this goes into a file that nobody finds");
        assert!(!place.is_the_same(), "both");
        fs::remove_file(test.file(1)).unwrap();
        assert!(!place.is_the_same(), "one of them is gone");
    }

    /// Nothing has been written yet, and an older file is put back.
    #[test]
    fn an_older_file_is_noticed_before_the_first_edit() {
        let test = Test::new("older");
        let place = test.place(&[]);
        test.is_replaced(0);
        test.is_replaced(1);
        let hour_ago = SystemTime::now() - Duration::from_secs(3_600);
        let older = File::options().write(true).open(test.file(0)).unwrap();
        older.set_modified(hour_ago).unwrap();
        assert!(!place.is_the_same());
    }
}
