// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows. It has no names inside an open folder, only paths. So the folder is held open in a way in which nobody can
//! rename or remove it, and with it none that it is in.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use winsafe::{HFILE, co};

use super::{Access, not_a_file};

const OTHERS_READ: u32 = 1;
const OTHERS_WRITE: u32 = 2;
const OTHERS_REMOVE: u32 = 4;
/// Without it Windows opens no folder.
const FOLDERS_TOO: u32 = 0x0200_0000;

const INVALID_FUNCTION: i32 = 1;
const ACCESS_DENIED: i32 = 5;
const INVALID_HANDLE: i32 = 6;
const SHARING_VIOLATION: i32 = 32;
const LOCK_VIOLATION: i32 = 33;
const NOT_SUPPORTED: i32 = 50;
const INVALID_PARAMETER: i32 = 87;
const UNABLE_TO_REMOVE_REPLACED: i32 = 1175;
const UNABLE_TO_MOVE_REPLACEMENT: i32 = 1176;
/// The script has lost its name by then.
const UNABLE_TO_MOVE_REPLACEMENT_2: i32 = 1177;
const USER_MAPPED_FILE: i32 = 1224;

/// What a drive may answer that cannot flush a folder.
const NOT_FOR_FOLDERS: [i32; 5] = [
    INVALID_FUNCTION,
    ACCESS_DENIED,
    INVALID_HANDLE,
    NOT_SUPPORTED,
    INVALID_PARAMETER,
];

pub struct Dir {
    path: PathBuf,
    can_swap: bool,
    _held: File,
}

impl Dir {
    /// The new file takes the name of the script, and that gets another one.
    pub const TRADES: bool = false;

    pub fn open(path: &Path) -> io::Result<Self> {
        // Without links, so that nobody can turn one round. Some drives that are made by programs cannot tell the way.
        let path = fs::canonicalize(path).or_else(|_| std::path::absolute(path))?;
        let mut how = OpenOptions::new();
        how.read(true).custom_flags(FOLDERS_TOO);
        how.share_mode(OTHERS_READ | OTHERS_WRITE);
        let held = how.open(&path)?;
        if !held.metadata()?.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        Ok(Self {
            can_swap: can_swap(&path),
            path,
            _held: held,
        })
    }

    pub fn file(&self, name: &OsStr, access: Access) -> io::Result<File> {
        let path = self.path.join(name);
        let found = fs::symlink_metadata(&path)?;
        if !found.is_file() {
            return Err(not_a_file());
        }
        if access != Access::Read && found.permissions().readonly() {
            // Windows says no more than that it refuses, as when somebody has the file for a moment.
            return Err(io::ErrorKind::ReadOnlyFilesystem.into());
        }
        let others = match access {
            Access::Read | Access::Write => OTHERS_READ | OTHERS_WRITE | OTHERS_REMOVE,
            Access::Alone => OTHERS_READ,
        };
        let mut how = OpenOptions::new();
        how.read(true).write(access != Access::Read);
        how.share_mode(others).open(path)
    }

    /// A new file with nothing in it, and whether it may be swapped with the script.
    pub fn create(&self, name: &OsStr, _script: &File) -> io::Result<(File, bool)> {
        let mut how = OpenOptions::new();
        how.read(true).write(true).create_new(true);
        Ok((how.open(self.path.join(name))?, self.can_swap))
    }

    pub fn names(&self) -> io::Result<Vec<OsString>> {
        fs::read_dir(&self.path)?
            .map(|entry| Ok(entry?.file_name()))
            .collect()
    }

    /// What has the second name is gone then.
    pub fn rename(&self, from: &OsStr, to: &OsStr) -> io::Result<()> {
        fs::rename(self.path.join(from), self.path.join(to))
    }

    /// Only if nothing has the second name.
    pub fn rename_to_free(&self, from: &OsStr, to: &OsStr) -> io::Result<()> {
        let (from, to) = (self.path.join(from), self.path.join(to));
        let lasting = co::MOVEFILE::WRITE_THROUGH;
        winsafe::MoveFileEx(text(&from)?, Some(text(&to)?), lasting).map_err(error)
    }

    /// The new file gets the name of the script, with its owner, permissions and attributes. The old one is called `out`
    /// from then on.
    pub fn swap(&self, new: &OsStr, script: &OsStr, out: &OsStr) -> io::Result<()> {
        let is_there = |name| fs::symlink_metadata(self.path.join(name)).is_ok();
        if !is_there(script) && is_there(out) {
            // The last try has ended half way, and could not be taken back either.
            self.rename_to_free(out, script)?;
        }
        let [new, there, old] = [new, script, out].map(|name| self.path.join(name));
        let none = co::REPLACEFILE::default();
        let done = winsafe::ReplaceFile(text(&there)?, text(&new)?, Some(text(&old)?), none);
        done.map_err(|refused| {
            let refused = error(refused);
            if refused.raw_os_error() == Some(UNABLE_TO_MOVE_REPLACEMENT_2) {
                // If that does not work now, it is done at the next try, or at the next opening.
                let _ = self.rename_to_free(out, script);
            }
            refused
        })
    }

    pub fn remove(&self, name: &OsStr) -> io::Result<()> {
        fs::remove_file(self.path.join(name))
    }

    /// Makes the names last through a power cut, as far as Windows can. Microsoft does not say what this does for a folder,
    /// and some drives do not know it.
    pub fn flush(&self) -> io::Result<()> {
        let mut how = OpenOptions::new();
        how.write(true).custom_flags(FOLDERS_TOO);
        how.share_mode(OTHERS_READ | OTHERS_WRITE);
        let done = how.open(&self.path).and_then(|folder| folder.sync_all());
        done.or_else(|refused| match refused.raw_os_error() {
            Some(code) if NOT_FOR_FOLDERS.contains(&code) => Ok(()),
            _ => Err(refused),
        })
    }
}

pub fn flush(file: &File) -> io::Result<()> {
    file.sync_all()
}

/// `ReplaceFile` does it when it swaps.
pub fn make_alike(_new: &File, _old: &File) -> io::Result<bool> {
    Ok(true)
}

/// Only Flatpak shows single files.
pub fn is_only_file(_new: &File, _name: &OsStr) -> bool {
    false
}

/// How many names the file has.
pub fn count_names(_file: &File, at: &Path) -> io::Result<u64> {
    let others = co::FILE_SHARE::READ | co::FILE_SHARE::WRITE | co::FILE_SHARE::DELETE;
    let (file, _) = HFILE::CreateFile(
        text(at)?,
        co::GENERIC::READ,
        Some(others),
        None,
        co::DISPOSITION::OPEN_EXISTING,
        co::FILE_ATTRIBUTE::NORMAL,
        None,
        None,
        None,
    )
    .map_err(error)?;
    let known = file.GetFileInformationByHandle().map_err(error)?;
    Ok(known.nNumberOfLinks.into())
}

/// Whether the system refuses something that it may allow a moment later, because a virus scanner has the file.
pub fn is_busy(error: &io::Error) -> bool {
    let known = [
        ACCESS_DENIED,
        UNABLE_TO_REMOVE_REPLACED,
        UNABLE_TO_MOVE_REPLACEMENT,
        UNABLE_TO_MOVE_REPLACEMENT_2,
    ];
    is_held(error)
        || error
            .raw_os_error()
            .is_some_and(|code| known.contains(&code))
}

/// Whether another program has the file and lets nobody else in.
pub fn is_held(error: &io::Error) -> bool {
    let known = [SHARING_VIOLATION, LOCK_VIOLATION, USER_MAPPED_FILE];
    error
        .raw_os_error()
        .is_some_and(|code| known.contains(&code))
}

/// A power cut during a swap can destroy both files on FAT. A drive that does not say what it is may be one.
fn can_swap(folder: &Path) -> bool {
    let kind = || {
        let drive = winsafe::GetVolumePathName(folder.to_str()?).ok()?;
        let mut kind = String::new();
        winsafe::GetVolumeInformation(Some(&drive), None, None, None, None, Some(&mut kind))
            .ok()?;
        Some(kind)
    };
    kind().is_some_and(|kind| !kind.to_ascii_uppercase().contains("FAT"))
}

/// A few names on Windows are no text. Their files are written in place.
fn text(path: &Path) -> io::Result<&str> {
    let said = "This name is no text.";
    path.to_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidFilename, said))
}

fn error(refused: co::ERROR) -> io::Error {
    io::Error::from_raw_os_error(refused.raw().cast_signed())
}
