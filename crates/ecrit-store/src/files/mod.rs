// SPDX-License-Identifier: GPL-3.0-or-later
//! The files of the writer. At every moment a script, or what is left beside it, is whole.

mod names;
mod place;
mod swap;
mod system;

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

pub use place::{Left, Place};
pub use swap::{NotSaved, Saved};

/// Something that is about to be done to the files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Read(PathBuf),
    Create(PathBuf),
    /// Some more is written.
    Write(PathBuf),
    /// A new file gets the owner, the permissions and the attributes of the script.
    MakeAlike(PathBuf),
    /// A file is cut to its length.
    Cut(PathBuf),
    Flush(PathBuf),
    /// The names in the folder are made to last.
    FlushNames,
    Rename(PathBuf, PathBuf),
    /// The new script gets the name that counts, and the old one this name.
    Swap(PathBuf),
    Remove(PathBuf),
}

/// Is asked before every step. An error means that the disk refuses it. For tests that break the disk.
pub type Watch = Arc<dyn Fn(&Step) -> io::Result<()> + Send + Sync>;
