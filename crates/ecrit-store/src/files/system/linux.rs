// SPDX-License-Identifier: GPL-3.0-or-later
//! Linux and Android.

use std::ffi::{CStr, CString, OsStr};
use std::fs::File;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use rustix::buffer::spare_capacity;
use rustix::fs::XattrFlags;
use rustix::io::Errno;

/// Nothing here has more than that, neither the names of all attributes nor the value of one.
const MOST: usize = 65_536;
/// Who may do what, in more detail than the permissions. A new file can get it from its folder.
const ACCESS_LIST: &CStr = c"system.posix_acl_access";
/// Where a file really is that the portal of Flatpak shows to a program.
const HOST_PATH: &CStr = c"user.document-portal.host-path";

/// macOS makes a copy with everything. Here it is done one by one.
pub fn copy_of(_: &File, _: &File, _: &OsStr) -> Option<File> {
    None
}

/// Linux does swap on FAT, but a power cut destroys both files then. It does not on exFAT, which is told as well because
/// drivers change.
pub fn can_swap(folder: &File) -> io::Result<bool> {
    #[allow(clippy::unnecessary_cast, clippy::cast_sign_loss)]
    // It is another type on other processors.
    let kind = rustix::fs::fstatfs(folder)?.f_type as u64;
    let longest = rustix::fs::fstatvfs(folder)?.f_namemax;
    Ok(!is_fat(kind & 0xffff_ffff, longest))
}

fn is_fat(kind: u64, longest_name: u64) -> bool {
    const FAT: u64 = 0x4d44;
    const EXFAT: u64 = 0x2011_bab0;
    /// The letters of a name on FAT, with six bytes each. The portal shows this of the disk behind it, and not the kind.
    const NAMES: u64 = 255 * 6;
    kind == FAT || kind == EXFAT || longest_name == NAMES
}

/// Gives a new file the attributes of an old one. Says whether it has all of them.
pub fn give_attributes(new: &File, old: &File) -> io::Result<bool> {
    // What does not work shows at the end.
    let wanted = attributes(old)?;
    let has = attributes(new)?;
    if !wanted.iter().any(|(name, _)| **name == *ACCESS_LIST) {
        let _ = rustix::fs::fremovexattr(new, ACCESS_LIST);
    }
    for (name, value) in wanted.iter().filter(|wanted| !has.contains(wanted)) {
        let _ = rustix::fs::fsetxattr(new, name.as_c_str(), value, XattrFlags::empty());
    }
    // The system gives a file its label itself, and not everybody may choose one.
    let kept = |all: Vec<Attribute>| {
        let all = all.into_iter();
        let mut kept: Vec<_> = all.filter(|(name, _)| !is_label(name)).collect();
        kept.sort_unstable();
        kept
    };
    Ok(kept(attributes(new)?) == kept(wanted))
}

type Attribute = (CString, Vec<u8>);

fn is_label(name: &CStr) -> bool {
    name.to_bytes().starts_with(b"security.")
}

/// The attributes that a new file has to get. What the system makes from the content of a file, and the rights of
/// programs, are none of them.
fn attributes(file: &File) -> io::Result<Vec<Attribute>> {
    let mut names = Vec::with_capacity(MOST);
    match rustix::fs::flistxattr(file, spare_capacity(&mut names)) {
        Err(Errno::NOTSUP | Errno::NOSYS) => return Ok(vec![]),
        done => done?,
    };
    let mut found = vec![];
    for name in names.split_inclusive(|byte| *byte == 0) {
        let Ok(name) = CStr::from_bytes_with_nul(name) else {
            continue;
        };
        if name == HOST_PATH || is_label(name) && name != c"security.selinux" {
            continue;
        }
        match attribute(file, name) {
            Ok(value) => found.push((name.to_owned(), value)),
            Err(Errno::NODATA) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(found)
}

fn attribute(file: &File, name: &CStr) -> rustix::io::Result<Vec<u8>> {
    let mut value = Vec::with_capacity(MOST);
    rustix::fs::fgetxattr(file, name, spare_capacity(&mut value))?;
    Ok(value)
}

/// Whether a program in a Flatpak sees only this one file of a folder, because the writer has picked only that. Then the
/// portal gives every new file beside it another name on the disk, and tells where that is.
pub fn is_only_file(new: &File, name: &OsStr) -> bool {
    let real = attribute(new, HOST_PATH);
    let real = real
        .as_deref()
        .map(|real| real.strip_suffix(&[0]).unwrap_or(real));
    real.is_ok_and(|real| Path::new(OsStr::from_bytes(real)).file_name() != Some(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fat_is_told_by_its_number_or_by_its_names() {
        let (fuse, ext) = (0x6573_5546, 0xef53);
        // As the system tells it, as an old one did, and behind the portal of Flatpak.
        for (kind, longest) in [
            (0x4d44, 1530),
            (0x2011_bab0, 1530),
            (0x4d44, 255),
            (0x2011_bab0, 255),
            (fuse, 1530),
        ] {
            assert!(is_fat(kind, longest), "{kind:x} {longest}");
        }
        assert!(!is_fat(fuse, 255) && !is_fat(ext, 255) && !is_fat(ext, 143));
    }
}
