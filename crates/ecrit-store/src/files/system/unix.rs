// SPDX-License-Identifier: GPL-3.0-or-later
//! Linux, macOS and phones. Every name is looked up in the folder that was opened, whatever has its path by now.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

use rustix::fs::{AtFlags, Gid, Mode, OFlags, RenameFlags, Uid};
use rustix::io::{Errno, retry_on_intr};

use super::{Access, not_a_file, own};
pub use own::is_only_file;

pub struct Dir(File);

impl Dir {
    /// The two files have to be in one folder and trade their names. The new one gets the other name for it before.
    pub const TRADES: bool = true;

    pub fn open(path: &Path) -> io::Result<Self> {
        let how = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let folder = retry_on_intr(|| rustix::fs::open(path, how, Mode::empty()))?;
        Ok(Self(folder.into()))
    }

    pub fn file(&self, name: &OsStr, access: Access) -> io::Result<File> {
        let how = match access {
            Access::Read => OFlags::RDONLY,
            Access::Write | Access::Alone => OFlags::RDWR,
        };
        // Opening a pipe would wait for ever without the last one.
        let how = how | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
        let file = match retry_on_intr(|| rustix::fs::openat(&self.0, name, how, Mode::empty())) {
            Ok(file) => File::from(file),
            Err(Errno::LOOP | Errno::ISDIR | Errno::NXIO) => return Err(not_a_file()),
            Err(error) => return Err(error.into()),
        };
        match file.metadata()?.is_file() {
            true => Ok(file),
            false => Err(not_a_file()),
        }
    }

    /// A new file with nothing in it, and whether it may be swapped with the script.
    pub fn create(&self, name: &OsStr, script: &File) -> io::Result<(File, bool)> {
        if let Some(file) = own::copy_of(script, &self.0, name) {
            return Ok((file, true));
        }
        let how = OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        // Nobody else may read it until it is like the one whose place it takes.
        let private = Mode::RUSR | Mode::WUSR;
        let file = File::from(rustix::fs::openat(&self.0, name, how, private)?);
        // Where permissions do not hold there is something like FAT, whatever it says of itself.
        let is_usual = file
            .metadata()
            .is_ok_and(|found| found.mode() & 0o7777 == 0o600);
        let can_swap = is_usual && own::can_swap(&self.0).unwrap_or(false);
        Ok((file, can_swap))
    }

    pub fn names(&self) -> io::Result<Vec<OsString>> {
        let entries = rustix::fs::Dir::read_from(&self.0)?;
        entries
            .map(|entry| Ok(OsStr::from_bytes(entry?.file_name().to_bytes()).to_owned()))
            .collect()
    }

    /// What has the second name is gone then.
    pub fn rename(&self, from: &OsStr, to: &OsStr) -> io::Result<()> {
        Ok(rustix::fs::renameat(&self.0, from, &self.0, to)?)
    }

    /// Only if nothing has the second name.
    pub fn rename_to_free(&self, from: &OsStr, to: &OsStr) -> io::Result<()> {
        match rustix::fs::renameat_with(&self.0, from, &self.0, to, RenameFlags::NOREPLACE) {
            Err(error) if is_unknown(error) => {}
            done => return Ok(done?),
        }
        match rustix::fs::statat(&self.0, to, AtFlags::SYMLINK_NOFOLLOW) {
            Err(Errno::NOENT) => self.rename(from, to),
            Ok(_) => Err(Errno::EXIST.into()),
            Err(error) => Err(error.into()),
        }
    }

    /// Both names change at once, or neither. Links are not followed.
    pub fn swap(&self, new: &OsStr, script: &OsStr, _out: &OsStr) -> io::Result<()> {
        let trade = RenameFlags::EXCHANGE;
        Ok(rustix::fs::renameat_with(
            &self.0, new, &self.0, script, trade,
        )?)
    }

    pub fn remove(&self, name: &OsStr) -> io::Result<()> {
        Ok(rustix::fs::unlinkat(&self.0, name, AtFlags::empty())?)
    }

    /// Makes the names last through a power cut.
    pub fn flush(&self) -> io::Result<()> {
        match flush(&self.0) {
            // Some folders on other computers have no way to ask for that.
            Err(error) if Errno::from_io_error(&error).is_some_and(is_unknown) => Ok(()),
            done => done,
        }
    }
}

pub fn flush(file: &File) -> io::Result<()> {
    match file.sync_all() {
        // On macOS that empties the memory of the drive as well, which folders on other computers do not know.
        Err(error) if cfg!(target_vendor = "apple") => match Errno::from_io_error(&error) {
            Some(known) if is_unknown(known) => Ok(retry_on_intr(|| rustix::fs::fsync(file))?),
            _ => Err(error),
        },
        done => done,
    }
}

/// Gives a new file the owner, the permissions and the attributes of an old one. Says whether it has all of them.
pub fn make_alike(new: &File, old: &File) -> io::Result<bool> {
    let was = old.metadata()?;
    let is = new.metadata()?;
    // What does not work shows at the end.
    if (is.uid(), is.gid()) != (was.uid(), was.gid()) {
        let (user, group) = (Uid::from_raw(was.uid()), Gid::from_raw(was.gid()));
        let _ = rustix::fs::fchown(new, Some(user), Some(group));
    }
    let has_attributes = own::give_attributes(new, old)?;
    // After the owner, because a change of that takes some of them away.
    let _ = new.set_permissions(PermissionsExt::from_mode(was.mode() & 0o7777));
    let is = new.metadata()?;
    let is_like = (is.uid(), is.gid(), is.mode()) == (was.uid(), was.gid(), was.mode());
    Ok(is_like && has_attributes)
}

/// How many names the file has.
pub fn count_names(file: &File, _at: &Path) -> io::Result<u64> {
    Ok(file.metadata()?.nlink())
}

/// Whether the system refuses something that it may allow a moment later. Only Windows does.
pub fn is_busy(_: &io::Error) -> bool {
    false
}

/// Whether another program has the file and lets nobody else in. The same.
pub fn is_held(_: &io::Error) -> bool {
    false
}

fn is_unknown(error: Errno) -> bool {
    [Errno::INVAL, Errno::NOSYS, Errno::NOTSUP, Errno::OPNOTSUPP].contains(&error)
}
