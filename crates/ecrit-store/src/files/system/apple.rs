// SPDX-License-Identifier: GPL-3.0-or-later
//! macOS and iOS.

use std::ffi::OsStr;
use std::fs::File;
use std::io;

use rustix::fs::{AtFlags, CloneFlags, Mode, OFlags};

/// Copies who may do what as well. What comes from the folder is taken from there anew, so it does not double.
/// `rustix` has no name for it.
const WITH_ACCESS_LIST: CloneFlags = CloneFlags::from_bits_retain(4);

/// A new file with everything that Finder and other programs have attached to the script, and nothing in it. Only APFS can
/// make that. There files can be swapped, too.
pub fn copy_of(script: &File, folder: &File, name: &OsStr) -> Option<File> {
    rustix::fs::fclonefileat(script, folder, name, WITH_ACCESS_LIST).ok()?;
    let how = OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let copy = rustix::fs::openat(folder, name, how, Mode::empty());
    let copy = copy.map(File::from).ok();
    let copy = copy.filter(|copy| copy.set_len(0).is_ok());
    if copy.is_none() {
        // A plain file is made in place of it, and that needs the name.
        let _ = rustix::fs::unlinkat(folder, name, AtFlags::empty());
    }
    copy
}

/// Everything else than APFS is written in place. Through the way in which newer drivers are connected, a swap was reported to
/// be answered with success when the other file was gone.
pub fn can_swap(_: &File) -> io::Result<bool> {
    Ok(false)
}

/// The copy has them. A file that could not be made as a copy is never swapped, and needs none.
pub fn give_attributes(_: &File, _: &File) -> io::Result<bool> {
    Ok(true)
}

/// Only Flatpak shows single files.
pub fn is_only_file(_: &File, _: &OsStr) -> bool {
    false
}
