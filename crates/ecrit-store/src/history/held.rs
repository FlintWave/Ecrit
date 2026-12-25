// SPDX-License-Identifier: GPL-3.0-or-later
//! The files of a history that is not used any more, for as long as something in them is nowhere else.
//! Whoever deletes them only takes their names away. What is in them can be read as long as they are open,
//! and written once more.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use super::Fault;
use super::database::Database;
use super::folder::{Folder, Listing, Step, wal_of};
use super::open::make_folder;
use super::place::is_at;

/// So often it is tried to read a file that nobody finds any more, before that is given up. What is in it is
/// lost then, and new edits are kept again.
const READS: u32 = 3;
/// A program may not have many files open, and each of these counts twice.
const MOST: usize = 50;
/// So many bytes are copied at a time.
const PORTION: u64 = 1 << 20;

/// A database and its `-wal` file, open for reading.
///
/// Closing them lets go of the lock that SQLite has on the same database in this process. So this has to go
/// before anyone can open that again.
#[derive(Clone, Debug)]
pub(super) struct Held {
    number: u32,
    files: Arc<Mutex<[File; 2]>>,
    /// How often they could not be read.
    failures: u32,
}

impl Held {
    /// For a database that was just opened. `None` on Windows, where nobody can delete a file that is open.
    pub fn of(path: &Path, number: u32) -> Result<Option<Self>, Fault> {
        if !cfg!(unix) {
            return Ok(None);
        }
        let files = [File::open(path)?, File::open(wal_of(path))?];
        Ok(Some(Self {
            number,
            files: Arc::new(Mutex::new(files)),
            failures: 0,
        }))
    }

    /// Whether whoever opens the database at a path finds everything that is in these files.
    pub fn is_at(&self, path: &Path) -> bool {
        let files = self.files.lock().unwrap_or_else(PoisonError::into_inner);
        let [database, wal] = &*files;
        let wal_there = wal_of(path);
        let size = |file: io::Result<std::fs::Metadata>| file.map_or(0, |file| file.len());
        // SQLite would take any `-wal` file for that of the database beside it.
        let is_none = size(wal.metadata()) == 0 && size(std::fs::metadata(&wal_there)) == 0;
        is_at(database, path) && (is_none || is_at(wal, &wal_there))
    }

    fn is_in(&self, folder: &Folder, listing: &Listing) -> bool {
        let aside = listing.set_aside.iter();
        let mut aside = aside.filter(|aside| aside.number == self.number);
        (listing.histories.contains(&self.number) && self.is_at(&folder.history(self.number)))
            || aside.any(|aside| self.is_at(&aside.path))
    }

    /// Writes all of it into the folder as a history that was set aside, and holds that from now on.
    fn write_again(&mut self, folder: &Folder) -> Result<(), Fault> {
        let path = folder.name_aside(self.number);
        let new = folder.unfinished(&path);
        let written = self.copy_to(folder, &new).and_then(|files| {
            // The `-wal` file first: a database without it would look whole.
            folder.put_in_place(&wal_of(&new), &wal_of(&path))?;
            folder.put_in_place(&new, &path)?;
            Ok(files)
        });
        match written {
            Ok(files) => {
                self.files = Arc::new(Mutex::new(files));
                Ok(())
            }
            Err(fault) => {
                let _ = folder.remove_database(&new);
                // Alone it would be taken for the rest of another one.
                let _ = folder.remove(&wal_of(&path));
                Err(fault)
            }
        }
    }

    fn copy_to(&mut self, folder: &Folder, new: &Path) -> Result<[File; 2], Fault> {
        let files = Arc::clone(&self.files);
        let files = files.lock().unwrap_or_else(PoisonError::into_inner);
        let [database, wal] = &*files;
        Ok([
            self.copy(folder, database, new)?,
            self.copy(folder, wal, &wal_of(new))?,
        ])
    }

    fn copy(&mut self, folder: &Folder, mut from: &File, to: &Path) -> Result<File, Fault> {
        folder.about_to(|| Step::Commit(to.to_owned()))?;
        let mut options = OpenOptions::new();
        let options = options.read(true).write(true).create(true).truncate(true);
        let mut to = options.open(to)?;
        let mut portion = vec![];
        from.rewind()?;
        loop {
            portion.clear();
            let read = from.take(PORTION).read_to_end(&mut portion);
            if read.inspect_err(|_| self.failures += 1)? == 0 {
                return Ok(to);
            }
            to.write_all(&portion)?;
        }
    }
}

/// All that are held, the oldest first. Each one after the first was begun to take over those before it.
#[derive(Debug, Default)]
pub(super) struct AllHeld(Vec<Held>);

impl AllHeld {
    pub fn add(&mut self, held: Option<Held>) {
        // Those before were in the folder when this one was begun.
        if self.0.len() == MOST {
            self.0.remove(0);
        }
        self.0.extend(held);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Whether all of them are in the folder, used or set aside.
    pub fn are_in(&self, folder: &Folder) -> bool {
        let listing = folder.list();
        let all_in = |listing: Listing| self.0.iter().all(|held| held.is_in(folder, &listing));
        self.0.is_empty() || listing.is_ok_and(all_in)
    }

    /// Whether the next opening finds all of them. It opens the history with the highest number, and looks at
    /// the others only if that one takes them over, or if there is none.
    pub fn are_found(&self, folder: &Folder) -> bool {
        let Some(last) = self.0.last() else {
            return true;
        };
        let listing = folder.list();
        listing.is_ok_and(|listing| {
            let first = listing.histories.first();
            first.is_none_or(|first| *first == last.number && last.is_at(&folder.history(*first)))
                && self.0.iter().all(|held| held.is_in(folder, &listing))
        })
    }

    /// Sees to it that the next opening finds all of them.
    pub fn save(&mut self, folder: &Folder) -> Result<(), Fault> {
        if self.0.is_empty() {
            return Ok(());
        }
        make_folder(folder.path())?;
        let listing = folder.list()?;
        let mut n = 0;
        while let Some(held) = self.0.get_mut(n) {
            if !held.is_in(folder, &listing)
                && let Err(fault) = held.write_again(folder)
            {
                if held.failures < READS {
                    return Err(fault);
                }
                self.0.remove(n);
                continue;
            }
            n += 1;
        }
        for number in listing.histories {
            let path = folder.history(number);
            let last = self.0.last().filter(|last| last.number == number);
            if last.is_some_and(|last| last.is_at(&path)) {
                continue;
            }
            // Someone has put this there, and it would be opened instead of them. If it is of a newer app, or
            // another process has it open, it is not ours to touch.
            let looked = Database::look_at_remains(&path, number);
            if let Err(fault @ (Fault::Newer(_) | Fault::InUse)) = looked {
                return Err(fault);
            }
            drop(looked);
            folder.set_aside(number)?;
        }
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::super::open::{Beginning, History};
    use super::*;

    /// Something that is done to the files behind the back of the history.
    type Way = fn(&Test);

    /// A history that was given up, in a folder of its own, which goes with it.
    struct Test {
        folder: Folder,
        held: AllHeld,
    }

    impl Test {
        fn new(name: &str) -> Self {
            let name = format!("ecrit-held-{name}-{}", std::process::id());
            let path = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&path);
            let folder = Folder::new(&path);
            let mut history = History::begin(&folder, &Beginning::default()).unwrap();
            // Not all of it is in the `-wal` file.
            history.database_mut().set_meta("project", "old").unwrap();
            history.close().unwrap();
            let (mut history, _) = History::open(&folder).unwrap().unwrap();
            history.database_mut().set_meta("project", "new").unwrap();
            let mut held = AllHeld::default();
            held.add(history.hold());
            history.abandon();
            Self { folder, held }
        }

        fn file(&self) -> PathBuf {
            self.folder.history(1)
        }

        /// What the next opening reads.
        fn reads(&self) -> String {
            let (history, _) = History::open(&self.folder).unwrap().unwrap();
            history.database().project().unwrap()
        }
    }

    impl Drop for Test {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.folder.path());
        }
    }

    #[test]
    fn what_is_deleted_is_written_once_more() {
        let ways: [(&str, Way); 5] = [
            ("nothing", |_| {}),
            ("the file", |test| fs::remove_file(test.file()).unwrap()),
            ("the wal", |test| {
                fs::remove_file(wal_of(&test.file())).unwrap();
            }),
            ("all", |test| {
                fs::remove_dir_all(test.folder.path()).unwrap();
            }),
            ("another -wal", |test| {
                fs::remove_file(wal_of(&test.file())).unwrap();
                fs::write(wal_of(&test.file()), "something else").unwrap();
            }),
        ];
        for (what, way) in ways {
            let mut test = Test::new("ways");
            way(&test);
            let is_there = what == "nothing";
            assert_eq!(test.held.are_found(&test.folder), is_there, "{what}");
            assert_eq!(test.held.are_in(&test.folder), is_there, "{what}");
            // The second time what was written is deleted.
            for _ in 0..2 {
                test.held.save(&test.folder).unwrap();
                assert!(test.held.are_found(&test.folder), "{what}");
                assert!(test.held.are_in(&test.folder), "{what}");
                let listing = test.folder.list().unwrap();
                assert_eq!(listing.histories.is_empty(), !is_there, "{what}");
                // Without its database a `-wal` file is nothing, and goes with the next opening.
                let mut remains = listing.remains.iter();
                assert!(remains.all(|path| *path == wal_of(&test.file())), "{what}");
                if !is_there {
                    fs::remove_dir_all(test.folder.path()).unwrap();
                    assert!(!test.held.are_found(&test.folder), "{what}");
                }
            }
            test.held.save(&test.folder).unwrap();
            assert_eq!(test.reads(), "new", "{what}");
        }
    }

    /// An empty `-wal` file and none at all are the same to SQLite. Any other counts for the database beside it.
    #[test]
    fn a_foreign_wal_does_not_go_with_a_closed_database() {
        let test = Test::new("foreign-wal");
        let (history, _) = History::open(&test.folder).unwrap().unwrap();
        let held = history.hold().unwrap();
        history.close().unwrap();
        let wal = wal_of(&test.file());
        assert!(!wal.exists() && held.is_at(&test.file()));
        fs::write(&wal, "").unwrap();
        assert!(held.is_at(&test.file()));
        fs::write(&wal, "something else").unwrap();
        assert!(!held.is_at(&test.file()));
    }

    /// Someone puts another history there. The next opening would only look at that.
    #[test]
    fn another_history_does_not_stand_in_front() {
        let mut test = Test::new("in-front");
        let other = Test::new("other");
        drop(History::open(&other.folder).unwrap());
        let front = test.folder.history(7);
        fs::copy(other.file(), &front).unwrap();
        assert!(test.held.are_in(&test.folder));
        assert!(!test.held.are_found(&test.folder));

        // It is left alone as long as another app has it open, or if only a newer one can read it.
        let mut owner = Database::open(&front, 7).unwrap();
        assert_eq!(test.held.save(&test.folder), Err(Fault::InUse));
        owner.set_meta("format", "99").unwrap();
        owner.close().unwrap();
        assert_eq!(test.held.save(&test.folder), Err(Fault::Newer(99)));
        assert!(front.exists() && !test.held.are_found(&test.folder));

        fs::copy(other.file(), &front).unwrap();
        test.held.save(&test.folder).unwrap();
        assert!(test.held.are_found(&test.folder));
        assert_eq!(test.folder.list().unwrap().histories, [1]);
    }

    /// Nobody can keep anything any more as long as it is tried.
    #[test]
    fn what_cannot_be_read_is_given_up() {
        let mut test = Test::new("unreadable");
        fs::remove_file(test.file()).unwrap();
        let broken = || {
            let path = test.folder.path().join("only-written");
            File::create(path).unwrap()
        };
        test.held.0[0].files = Arc::new(Mutex::new([broken(), broken()]));
        for _ in 1..READS {
            assert!(matches!(test.held.save(&test.folder), Err(Fault::Disk(_))));
            assert!(!test.held.are_found(&test.folder));
        }
        assert_eq!(test.held.save(&test.folder), Ok(()));
        assert!(test.held.0.is_empty());
    }

    #[test]
    fn only_so_many_are_held() {
        let mut test = Test::new("many");
        let one = test.held.0[0].clone();
        for number in 2..MOST as u32 + 10 {
            let held = Held {
                number,
                ..one.clone()
            };
            test.held.add(Some(held));
        }
        assert_eq!(test.held.0.len(), MOST);
        assert_eq!(test.held.0[MOST - 1].number, MOST as u32 + 9);
    }
}
