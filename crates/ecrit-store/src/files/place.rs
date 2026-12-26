// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a script is: a folder that was opened once, and one name in it.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use super::names::{Kind, Names};
use super::swap::patiently;
use super::system::{self, Access, Dir};
use super::{Step, Watch};

/// The place of one script. Nobody can lead what is written here to another folder or another file, whatever they do to
/// the path. When the writer moves the folder, it stays the same one.
pub struct Place {
    pub(super) dir: Dir,
    pub(super) name: OsString,
    pub(super) names: Names,
    /// Whoever saves has it. A second save waits, and then the script is not what it expects any more.
    pub(super) saving: Mutex<()>,
    folder: PathBuf,
    watch: Option<Watch>,
}

/// A file that a save has left beside the script because it did not come to its end, or because it found there what
/// another program had saved in that instant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    pub(super) name: OsString,
    /// If not, it was still being written. The script had not been touched then, so nobody needs it.
    pub is_whole: bool,
    pub modified: SystemTime,
}

impl fmt::Debug for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Place").field(&self.path()).finish()
    }
}

impl Place {
    /// Finds the place of the script that the writer has picked. If that is a link, it is followed now and never again. The
    /// script itself may be missing, because something may be left of it.
    pub fn find(picked: &Path) -> io::Result<Self> {
        let is_link = fs::symlink_metadata(picked).is_ok_and(|found| found.is_symlink());
        let path = match is_link {
            true => fs::canonicalize(picked)?,
            false => std::path::absolute(picked)?,
        };
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            let said = "This is a folder, not a script.";
            return Err(io::Error::new(io::ErrorKind::InvalidInput, said));
        };
        Ok(Self {
            dir: Dir::open(folder)?,
            name: name.to_owned(),
            names: Names::of(name),
            saving: Mutex::new(()),
            folder: folder.to_owned(),
            watch: None,
        })
    }

    pub fn watched(self, watch: Watch) -> Self {
        Self {
            watch: Some(watch),
            ..self
        }
    }

    /// Where the script was when it was found, behind the link if there was one.
    pub fn path(&self) -> PathBuf {
        self.path_of(&self.name)
    }

    pub(super) fn path_of(&self, name: &OsStr) -> PathBuf {
        self.folder.join(name)
    }

    pub(super) fn about_to(&self, step: impl FnOnce() -> Step) -> io::Result<()> {
        self.watch.as_ref().map_or(Ok(()), |watch| watch(&step()))
    }

    /// The script as it is on the disk now, however long.
    pub fn read(&self) -> io::Result<Vec<u8>> {
        self.read_file(&self.name)
    }

    /// What is left beside the script from saves that did not come to their end. Files of other scripts are not among them.
    pub fn left(&self) -> io::Result<Vec<Left>> {
        let mut left = vec![];
        for name in self.dir.names()? {
            let Some(kind) = self.names.kind_of(&name) else {
                continue;
            };
            let file = match patiently(system::is_held, || self.dir.file(&name, Access::Read)) {
                Ok(file) => file,
                // It may be the one that counts, so nobody may believe that there is none.
                Err(error) if system::is_held(&error) => return Err(error),
                // It is gone by now, or it is somebody else's, or a link or a folder that has been given such a name.
                Err(_) => continue,
            };
            let modified = file.metadata()?.modified()?;
            // One that cannot be read may be whole.
            let is_whole = kind == Kind::Whole
                || self
                    .read_all(&name, &file)
                    .map_or(true, |content| kind.fits(&content));
            left.push(Left {
                name,
                is_whole,
                modified,
            });
        }
        left.sort_by_key(|left| std::cmp::Reverse(left.modified));
        Ok(left)
    }

    pub fn read_left(&self, left: &Left) -> io::Result<Vec<u8>> {
        self.read_file(&left.name)
    }

    pub fn remove_left(&self, left: &Left) -> io::Result<()> {
        let file = self.dir.file(&left.name, Access::Read)?;
        self.remove_for_good(&left.name, file)
    }

    /// Gives what is left the name of the script, if nothing has that name. Windows can stop half way through a swap, and
    /// then the script is there only under another name.
    pub fn put_back(&self, left: &Left) -> io::Result<()> {
        self.about_to(|| Step::Rename(self.path_of(&left.name), self.path()))?;
        self.dir.rename_to_free(&left.name, &self.name)?;
        self.flush_names()
    }

    fn read_file(&self, name: &OsStr) -> io::Result<Vec<u8>> {
        let file = patiently(system::is_busy, || self.dir.file(name, Access::Read))?;
        self.read_all(name, &file)
    }

    pub(super) fn read_all(&self, name: &OsStr, mut file: &File) -> io::Result<Vec<u8>> {
        self.about_to(|| Step::Read(self.path_of(name)))?;
        let mut content = vec![];
        file.rewind()?;
        file.read_to_end(&mut content)?;
        Ok(content)
    }

    pub(super) fn flush_names(&self) -> io::Result<()> {
        self.about_to(|| Step::FlushNames)?;
        self.dir.flush()
    }

    pub(super) fn remove(&self, name: &OsStr) -> io::Result<()> {
        patiently(system::is_busy, || {
            self.about_to(|| Step::Remove(self.path_of(name)))?;
            self.dir.remove(name)
        })
    }

    /// Removes a file so that a power cut cannot bring back its name alone. On FAT the place of its content would already
    /// belong to another file, and removing the name once more would destroy that. While the file is open, the system keeps
    /// the place.
    pub(super) fn remove_for_good(&self, name: &OsStr, file: File) -> io::Result<()> {
        self.remove(name)?;
        let flushed = self.flush_names();
        drop(file);
        flushed
    }
}
