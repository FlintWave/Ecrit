// SPDX-License-Identifier: GPL-3.0-or-later
//! The files of a history that is not used any more, for as long as something in them is nowhere else.
//! Whoever deletes them only takes their names away. What is in them can be read as long as they are open,
//! and written once more.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::Fault;
use super::database::{Database, about};
use super::folder::{Folder, Listing, Step, are_plain, wal_of};
use super::open::make_folder;
use super::place::is_at;

/// So often it is tried to read a file that nobody finds any more, before that is given up. What is in it is
/// lost then, and new edits are kept again.
const READS: u32 = 3;
/// A program may not have many files open, and each of these counts twice.
const MOST: usize = 50;
/// So many bytes are copied at a time.
const PORTION: u64 = 1 << 20;

/// A database and its `-wal` file, if it has one, open for reading.
///
/// Closing them lets go of the lock that SQLite has on the same database in this process. So this has to go
/// before anyone can open that again.
#[derive(Clone, Debug)]
pub(super) struct Held {
    number: u32,
    is_second_copy: bool,
    /// It is known to be of another history. Edits that both have can come from it.
    is_other: bool,
    files: Arc<Mutex<Files>>,
    /// How often they could not be read.
    failures: u32,
}

#[derive(Debug)]
struct Files {
    database: File,
    wal: Option<File>,
}

impl Files {
    /// Whether the `-wal` file at a path says the same as this one. Without one it is as with an empty one.
    fn has_wal_at(&self, path: &Path) -> bool {
        let size = |file: io::Result<std::fs::Metadata>| file.map_or(0, |file| file.len());
        let is_none = |file: &&File| size(file.metadata()) == 0;
        match self.wal.as_ref().filter(|wal| !is_none(wal)) {
            Some(wal) => is_at(wal, path),
            None => size(std::fs::metadata(path)) == 0,
        }
    }
}

impl Held {
    /// For a database that is there. `None` on Windows, where nobody can delete a file that is open, and for
    /// something that is no file: opening a pipe would wait for ever.
    pub fn of(folder: &Folder, path: &Path, number: u32) -> Result<Option<Self>, Fault> {
        if !folder.holds() || !are_plain(path) {
            return Ok(None);
        }
        let wal = match File::open(wal_of(path)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            wal => Some(wal?),
        };
        let files = Files {
            database: File::open(path)?,
            wal,
        };
        Ok(Some(Self {
            number,
            is_second_copy: false,
            is_other: false,
            files: Arc::new(Mutex::new(files)),
            failures: 0,
        }))
    }

    /// The number of a second copy is only in itself. If that cannot be read, it counts as the oldest.
    fn of_second_copy(folder: &Folder) -> Result<Option<Self>, Fault> {
        let path = folder.second_copy();
        let number = Database::look_at_remains(&path, 0)
            .and_then(|database| database.number_in(about::NUMBER))
            .ok()
            .flatten();
        let number = number.and_then(|number| u32::try_from(number).ok());
        let held = Self::of(folder, &path, number.unwrap_or(1).max(1))?;
        Ok(held.map(|held| Self {
            is_second_copy: true,
            ..held
        }))
    }

    /// Whether it was used as the history of this folder.
    fn is_own(&self) -> bool {
        !self.is_second_copy && !self.is_other
    }

    fn files(&self) -> MutexGuard<'_, Files> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether whoever opens the database at a path finds everything that is in these files.
    pub fn is_at(&self, path: &Path) -> bool {
        // SQLite would take any `-wal` file for that of the database beside it.
        let files = self.files();
        is_at(&files.database, path) && files.has_wal_at(&wal_of(path))
    }

    fn is_in(&self, folder: &Folder, listing: &Listing) -> bool {
        let aside = listing.set_aside.iter();
        let mut aside = aside.filter(|aside| aside.number == self.number);
        let is_used = || {
            if self.is_second_copy {
                listing.has_second_copy && self.is_at(&folder.second_copy())
            } else {
                listing.histories.contains(&self.number) && self.is_at(&folder.history(self.number))
            }
        };
        is_used() || aside.any(|aside| self.is_at(&aside.path))
    }

    /// Whether the history that has this number in the folder is this one. Only its `-wal` file may be gone.
    fn is_known_at(&self, path: &Path) -> bool {
        let files = self.files();
        let has_none = std::fs::metadata(wal_of(path)).map_or(0, |wal| wal.len()) == 0;
        is_at(&files.database, path) && (has_none || files.has_wal_at(&wal_of(path)))
    }

    /// Whether the `-wal` file of these is still where they were, without their database.
    fn has_left_wal(&self, folder: &Folder) -> bool {
        self.has_left_wal_at(&folder.history(self.number))
    }

    /// Whether the `-wal` file of these stands beside a path where their database is not.
    fn has_left_wal_at(&self, path: &Path) -> bool {
        let files = self.files();
        let is_own = files.wal.is_some() && files.has_wal_at(&wal_of(path));
        is_own && self.is_own() && !is_at(&files.database, path)
    }

    /// Writes all of it into the folder as a history that was set aside, and holds that from now on.
    fn write_again(&mut self, folder: &Folder) -> Result<(), Fault> {
        let path = if self.is_other {
            folder.name_other_aside(self.number)
        } else {
            folder.name_aside(self.number)
        };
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
                // First of all this, because alone it would be taken for the rest of another one.
                let _ = folder.remove(&wal_of(&path));
                let _ = folder.remove_database(&new);
                Err(fault)
            }
        }
    }

    /// There is a `-wal` file in any case. As soon as it is there, the database is whole, and the next opening
    /// takes both, whatever happens before they have their names.
    fn copy_to(&mut self, folder: &Folder, new: &Path) -> Result<Files, Fault> {
        let files = Arc::clone(&self.files);
        let files = files.lock().unwrap_or_else(PoisonError::into_inner);
        let database = self.copy(folder, Some(&files.database), new)?;
        folder.flush_file(new)?;
        let wal = self.copy(folder, files.wal.as_ref(), &wal_of(new))?;
        Ok(Files {
            database,
            wal: Some(wal),
        })
    }

    fn copy(&mut self, folder: &Folder, from: Option<&File>, path: &Path) -> Result<File, Fault> {
        folder.about_to(|| Step::Commit(path.to_owned()))?;
        let mut options = OpenOptions::new();
        let options = options.read(true).write(true).create(true).truncate(true);
        let mut to = options.open(path)?;
        let Some(mut from) = from else {
            return Ok(to);
        };
        let mut portion = vec![];
        from.rewind()?;
        loop {
            portion.clear();
            let read = folder.about_to(|| Step::ReadDeleted(path.to_owned()));
            let read = read.and_then(|()| from.take(PORTION).read_to_end(&mut portion));
            if read.inspect_err(|_| self.failures += 1)? == 0 {
                return Ok(to);
            }
            to.write_all(&portion)?;
        }
    }
}

/// All that are held, the oldest first. Each one after the first was begun to take over those before it.
#[derive(Debug, Default)]
pub(super) struct AllHeld {
    all: Vec<Held>,
    /// The number of the history that was given up last. On Windows nothing is held, and this is all that tells
    /// it from another one that somebody has put there.
    last: Option<u32>,
    /// The numbers of all that are ours, also of those that could not be held.
    numbers: Vec<u32>,
    /// Why some of them could not be read any more, until somebody asks.
    given_up: Option<Fault>,
}

impl AllHeld {
    /// Adds the history with this number, which was used until now.
    pub fn add(&mut self, number: u32, held: Option<Held>) {
        self.last = Some(number);
        self.numbers.push(number);
        self.hold(held);
    }

    fn hold(&mut self, held: Option<Held>) {
        let Some(held) = held else {
            return;
        };
        // Those before were in the folder when this one was begun.
        if self.all.len() == MOST {
            self.all.remove(0);
        }
        self.all.push(held);
    }

    /// Holds everything that something is still to come over from into the history with this number. A file that
    /// cannot even be opened is told when something is to come over from it.
    pub fn add_older(&mut self, folder: &Folder, below: u32) {
        self.add_second_copy(folder);
        let listing = folder.list().unwrap_or_default();
        let histories = listing.histories.iter().filter(|number| **number < below);
        let histories = histories.map(|number| (*number, folder.history(*number), false));
        let aside = listing.set_aside.iter();
        let aside = aside.map(|aside| (aside.number, aside.path.clone(), aside.is_other));
        let mut old: Vec<_> = aside.collect();
        old.extend(histories);
        old.sort();
        for (number, path, is_other) in old {
            if !is_other {
                self.numbers.push(number);
            }
            let held = Held::of(folder, &path, number).ok().flatten();
            self.hold(held.map(|held| Held { is_other, ..held }));
        }
    }

    /// Holds the second copy too, unless it is held. What is damaged in the others may still be in it.
    pub fn add_second_copy(&mut self, folder: &Folder) {
        let is_known = self.all.iter().any(|held| held.is_second_copy);
        let is_there = folder.list().is_ok_and(|listing| listing.has_second_copy);
        if is_there && !is_known {
            let held = Held::of_second_copy(folder).ok().flatten();
            self.all.splice(0..0, held);
        }
    }

    pub fn clear(&mut self) {
        self.all.clear();
        self.numbers.clear();
    }

    /// The numbers of all files of ours that something may still have to come over from.
    pub fn numbers(&self) -> Vec<u32> {
        self.numbers.iter().copied().chain(self.last).collect()
    }

    /// Why something was given up since this was asked the last time.
    pub fn given_up(&mut self) -> Option<Fault> {
        self.given_up.take()
    }

    /// The highest number that one of them has. No new file may get it, even when nothing in the folder has it.
    pub fn highest(&self) -> u32 {
        let numbers = self.all.iter().map(|held| held.number);
        numbers.chain(self.last).max().unwrap_or(0)
    }

    /// The history that was given up last. A second copy has the number of one too.
    fn newest(&self) -> Option<&Held> {
        self.all.iter().rev().find(|held| held.is_own())
    }

    fn has_left_wal(&self, folder: &Folder, number: u32) -> bool {
        let mut own = self.all.iter().filter(|held| held.number == number);
        own.any(|held| held.has_left_wal(folder))
    }

    /// Whether all of them are in the folder, used or set aside.
    pub fn are_in(&self, folder: &Folder) -> bool {
        let listing = folder.list();
        let all_in = |listing: Listing| self.all.iter().all(|held| held.is_in(folder, &listing));
        self.all.is_empty() || listing.is_ok_and(all_in)
    }

    /// Whether the next opening finds all of them. It opens the history with the highest number, and looks at
    /// the others only if that one takes them over, or if there is none.
    pub fn are_found(&self, folder: &Folder) -> bool {
        let Some(newest) = self.newest() else {
            return self.are_in(folder);
        };
        let listing = folder.list();
        listing.is_ok_and(|listing| {
            let is_newest = |first: &u32| {
                *first == newest.number && newest.is_at(&folder.history(newest.number))
            };
            listing.histories.first().is_none_or(is_newest)
                && self.all.iter().all(|held| held.is_in(folder, &listing))
        })
    }

    /// Whether something else than ours has a number of ours. Without one of ours with this number nobody can tell.
    fn is_of_another(&self, number: u32, path: &Path) -> bool {
        let own = self.all.iter().filter(|held| held.is_own());
        let mut own = own.filter(|held| held.number == number).peekable();
        own.peek().is_some() && !own.any(|held| held.is_known_at(path))
    }

    /// Somebody can put another history in the place of one of these right before that is set aside. Then it has a name
    /// as if it were ours, and our `-wal` file if there is one. It gets a name that says what it is. Otherwise it would
    /// come before our older ones, and what is in them would not be taken over because it says something else.
    pub fn part_from_others(&self, folder: &Folder) -> Result<(), Fault> {
        if self.all.is_empty() || !folder.path().exists() {
            return Ok(());
        }
        for aside in folder.list()?.set_aside {
            let mut own = self.all.iter().filter(|held| held.number == aside.number);
            let has_wal = std::fs::metadata(wal_of(&aside.path)).is_ok_and(|wal| wal.len() > 0);
            let is_wal_ours = has_wal && own.any(|held| held.has_left_wal_at(&aside.path));
            if is_wal_ours || (!aside.is_other && self.is_of_another(aside.number, &aside.path)) {
                folder.is_other_after_all(&aside, !is_wal_ours)?;
            }
        }
        Ok(())
    }

    /// The same for one that the disk refused to set aside when the new history was begun, which has a higher number
    /// than all of these. Before that, ours have to be in the folder again: see [`AllHeld::write_missing`].
    pub fn set_others_aside(&self, folder: &Folder) -> Result<(), Fault> {
        if self.all.is_empty() {
            return Ok(());
        }
        for number in folder.list()?.histories {
            let path = folder.history(number);
            if !self.is_of_another(number, &path) {
                continue;
            }
            let looked = Database::look_at_remains(&path, number);
            if !matches!(looked, Err(Fault::Newer(_) | Fault::InUse)) {
                drop(looked);
                folder.set_other_aside(number, !self.has_left_wal(folder, number))?;
            }
        }
        Ok(())
    }

    /// Writes those once more that are not in the folder. One that cannot be written does not hold up the others,
    /// and is held until it can be. The fault says why.
    pub fn write_missing(&mut self, folder: &Folder) -> Result<(), Fault> {
        if self.all.is_empty() {
            return Ok(());
        }
        make_folder(folder.path())?;
        let listing = folder.list()?;
        let mut done = Ok(());
        let given_up = &mut self.given_up;
        self.all.retain_mut(|held| {
            if held.is_in(folder, &listing) {
                return true;
            }
            let Err(fault) = held.write_again(folder) else {
                return true;
            };
            let stays = held.failures < READS;
            if stays {
                done = done.clone().and(Err(fault));
            } else {
                *given_up = Some(fault);
            }
            stays
        });
        done
    }

    /// Takes every history out of the way that would be opened instead of them. If one is of a newer app, or
    /// another process has it open, it is not ours to touch.
    pub fn clear_the_way(&self, folder: &Folder) -> Result<(), Fault> {
        let Some(last) = self.last else {
            return Ok(());
        };
        let listing = folder.list()?;
        for &number in &listing.histories {
            let path = folder.history(number);
            let own = self.all.iter().filter(|held| held.is_own());
            let mut own = own.filter(|held| held.number == number);
            let is_last = number == last;
            if is_last && (self.all.is_empty() || own.clone().any(|held| held.is_at(&path))) {
                continue;
            }
            let looked = Database::look_at_remains(&path, number);
            if let Err(fault @ (Fault::Newer(_) | Fault::InUse)) = looked {
                return Err(fault);
            }
            drop(looked);
            if own.any(|held| held.is_known_at(&path)) || (self.all.is_empty() && number < last) {
                folder.set_aside(number)?;
            } else {
                // SQLite would take our `-wal` file for one of the other database.
                let is_wal_ours = self.has_left_wal(folder, number);
                folder.set_other_aside(number, !is_wal_ours)?;
            }
        }
        self.remove_left_wals(folder)
    }

    /// Removes the `-wal` files that are still where the databases were, once both are in the folder again.
    pub fn remove_left_wals(&self, folder: &Folder) -> Result<(), Fault> {
        let listing = folder.list()?;
        for held in &self.all {
            if !held.is_in(folder, &listing) {
                continue;
            }
            if held.has_left_wal(folder) {
                folder.remove(&wal_of(&folder.history(held.number)))?;
            }
            let alone = listing.alone.iter().filter(|(n, _)| *n == held.number);
            for (_, path) in alone.filter(|(_, path)| path.exists()) {
                if held.is_own() && held.files().has_wal_at(path) {
                    folder.remove(path)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use ecrit_core::{Origin, Paragraph, Place, Session};

    use super::super::findings::OTHERS;
    use super::super::folder::Reach;
    use super::super::format::{Row, Stored};
    use super::super::open::{Beginning, History};
    use super::*;

    /// Something that is done to the files behind the back of the history.
    type Way = fn(&Test);

    /// A history that was given up, in a folder of its own, which goes with it.
    struct Test {
        folder: Folder,
        held: AllHeld,
        /// The only edit. It is in the `-wal` file.
        edit: Row,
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
            let para = Paragraph::empty();
            let start = Place {
                para: para.id,
                at: 0,
            };
            let mut session = Session::new(vec![para]);
            let typed = session.replace_range(start, start, "Rain.", Origin::Paste, 1);
            typed.unwrap();
            let edit = Stored {
                id: 1,
                at_ms: 1,
                parts: vec![],
                record: Arc::clone(&session.records()[0]),
            };
            history.database_mut().append(&edit).unwrap();
            let edit = edit.to_row().unwrap();
            let mut held = AllHeld::default();
            held.add(1, history.hold());
            history.abandon();
            Self { folder, held, edit }
        }

        fn file(&self) -> PathBuf {
            self.folder.history(1)
        }

        /// As it is done before a new history is begun.
        fn save(&mut self) -> Result<(), Fault> {
            self.held.write_missing(&self.folder)?;
            self.held.clear_the_way(&self.folder)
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
                test.save().unwrap();
                assert!(test.held.are_found(&test.folder), "{what}");
                assert!(test.held.are_in(&test.folder), "{what}");
                let listing = test.folder.list().unwrap();
                assert_eq!(listing.histories.is_empty(), !is_there, "{what}");
                // The `-wal` file is gone from where the database was, because it is beside the new one.
                assert_eq!((listing.remains, listing.alone), (vec![], vec![]), "{what}");
                if !is_there {
                    fs::remove_dir_all(test.folder.path()).unwrap();
                    assert!(!test.held.are_found(&test.folder), "{what}");
                }
            }
            test.save().unwrap();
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

    /// Someone puts another history there. The next opening would only look at that. The edit in it has the same
    /// number as ours, and that is no reason to take it for ours.
    #[test]
    fn another_history_does_not_stand_in_front() {
        let mut test = Test::new("in-front");
        let other = Test::new("other");
        History::open(&other.folder)
            .unwrap()
            .unwrap()
            .0
            .close()
            .unwrap();
        let front = test.folder.history(7);
        fs::copy(other.file(), &front).unwrap();
        assert!(test.held.are_in(&test.folder));
        assert!(!test.held.are_found(&test.folder));

        // It is left alone as long as another app has it open, or if only a newer one can read it.
        let mut owner = Database::open(&front, 7).unwrap();
        assert_eq!(test.save(), Err(Fault::InUse));
        owner.set_meta("format", "99").unwrap();
        owner.close().unwrap();
        assert_eq!(test.save(), Err(Fault::Newer(99)));
        assert!(front.exists() && !test.held.are_found(&test.folder));

        fs::copy(other.file(), &front).unwrap();
        test.save().unwrap();
        assert!(test.held.are_found(&test.folder));
        assert_eq!(test.folder.list().unwrap().histories, [1]);

        // Everything of ours comes over, and nothing of the other one. That file stays, and so does ours.
        let beginning = Beginning {
            reach: Reach { edit: 1, file: 0 },
            ..Beginning::default()
        };
        let mut history = History::begin_again(&test.folder, &beginning).unwrap();
        let mut told = vec![];
        while let Some(found) = history.take_over_some(100).unwrap() {
            told.extend(found.damaged);
        }
        assert_eq!(told, [OTHERS]);
        assert_eq!(history.database().all_rows().unwrap(), [test.edit.clone()]);
        history.close().unwrap();
        let aside = test.folder.list().unwrap().set_aside.into_iter();
        let edits: Vec<_> = aside
            .map(|aside| {
                let database = Database::look_at_remains(&aside.path, aside.number).unwrap();
                (aside.is_other, database.all_rows().unwrap())
            })
            .collect();
        let (ours, others) = (vec![test.edit.clone()], vec![other.edit.clone()]);
        assert_eq!(edits, [(false, ours), (true, others)]);
    }

    /// What was set aside under a number of ours is ours if it says the same, whoever has put it there. Otherwise it is
    /// of somebody else, with the `-wal` file beside it. Nothing is said of a number that none of ours has.
    #[test]
    fn only_what_says_something_else_is_of_another() {
        let (test, other) = (Test::new("says-same"), Test::new("says-other"));
        for (from, number, is_other) in [(&test, 1, false), (&other, 1, true), (&other, 2, false)] {
            let there = test.folder.name_aside(number);
            fs::copy(from.file(), &there).unwrap();
            fs::copy(wal_of(&from.file()), wal_of(&there)).unwrap();
            test.held.part_from_others(&test.folder).unwrap();
            let listing = test.folder.list().unwrap();
            let [aside] = &listing.set_aside[..] else {
                panic!("{listing:?}");
            };
            assert_eq!((aside.number, aside.is_other), (number, is_other));
            assert_eq!((listing.remains, listing.alone), (vec![], vec![]));
            // The edit is in the `-wal` file.
            let database = Database::look_at_remains(&aside.path, 1).unwrap();
            let rows = database.all_rows().unwrap();
            assert_eq!(rows, std::slice::from_ref(&from.edit));
            drop(database);
            test.folder.remove_database(&aside.path).unwrap();
        }
    }

    /// A file that is already known to be of somebody else is held too, because edits that both have can come from it. It
    /// does not make another one ours that says the same.
    #[test]
    fn what_is_known_to_be_of_another_does_not_become_ours() {
        let (mut test, other) = (Test::new("known-other"), Test::new("other-known"));
        for path in [test.file(), wal_of(&test.file())] {
            fs::remove_file(path).unwrap();
        }
        let puts = || {
            fs::copy(other.file(), test.folder.history(1)).unwrap();
            fs::copy(wal_of(&other.file()), wal_of(&test.folder.history(1))).unwrap();
        };
        puts();
        test.folder.set_other_aside(1, true).unwrap();
        let mut older = AllHeld::default();
        older.add_older(&test.folder, 2);
        assert_eq!((older.all.len(), older.numbers()), (1, vec![]));
        // Whoever deletes it finds it again under a name that says what it is.
        let there = test.folder.list().unwrap().set_aside.remove(0).path;
        test.folder.remove_database(&there).unwrap();
        older.write_missing(&test.folder).unwrap();
        assert!(test.folder.list().unwrap().set_aside[0].is_other);
        test.held.all.insert(0, older.all.remove(0));
        puts();
        test.held.write_missing(&test.folder).unwrap();
        test.held.set_others_aside(&test.folder).unwrap();
        let listing = test.folder.list().unwrap();
        assert_eq!(listing.histories, Vec::<u32>::new());
        let are_other = listing.set_aside.iter().map(|aside| aside.is_other);
        assert_eq!(
            are_other.filter(|is_other| *is_other).count(),
            2,
            "{listing:?}"
        );
        assert_eq!(listing.set_aside.len(), 3);
    }

    /// The disk may refuse to set aside what somebody has put in the place of ours. Then it still has the name of one
    /// that is used, and nothing is taken from it either. What another app has open stays where it is.
    #[test]
    fn another_in_the_place_of_ours_is_set_aside_later() {
        let (mut test, other) = (Test::new("in-place"), Test::new("other-in-place"));
        for path in [test.file(), wal_of(&test.file())] {
            fs::remove_file(path).unwrap();
        }
        fs::copy(other.file(), test.file()).unwrap();
        fs::copy(wal_of(&other.file()), wal_of(&test.file())).unwrap();
        let owner = Database::open(&test.file(), 1).unwrap();
        test.held.write_missing(&test.folder).unwrap();
        test.held.set_others_aside(&test.folder).unwrap();
        assert_eq!(test.folder.list().unwrap().histories, [1]);
        drop(owner);

        test.held.set_others_aside(&test.folder).unwrap();
        let listing = test.folder.list().unwrap();
        assert_eq!(listing.histories, Vec::<u32>::new());
        let edits = listing.set_aside.iter().map(|aside| {
            let database = Database::look_at_remains(&aside.path, 1).unwrap();
            (aside.is_other, database.all_rows().unwrap())
        });
        let (ours, others) = (vec![test.edit.clone()], vec![other.edit.clone()]);
        assert_eq!(edits.collect::<Vec<_>>(), [(false, ours), (true, others)]);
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
        test.held.all[0].files = Arc::new(Mutex::new(Files {
            database: broken(),
            wal: Some(broken()),
        }));
        for _ in 1..READS {
            assert!(matches!(test.save(), Err(Fault::Disk(_))));
            assert!(!test.held.are_found(&test.folder));
            assert_eq!(test.held.given_up(), None);
        }
        assert_eq!(test.save(), Ok(()));
        assert!(test.held.all.is_empty());
        assert!(matches!(test.held.given_up(), Some(Fault::Disk(_))));
        assert_eq!(test.held.given_up(), None);
    }

    #[test]
    fn only_so_many_are_held() {
        let mut test = Test::new("many");
        let one = test.held.all[0].clone();
        for number in 2..MOST as u32 + 10 {
            let held = Held {
                number,
                ..one.clone()
            };
            test.held.add(number, Some(held));
        }
        assert_eq!(test.held.all.len(), MOST);
        assert_eq!(test.held.all[MOST - 1].number, MOST as u32 + 9);
    }
}
