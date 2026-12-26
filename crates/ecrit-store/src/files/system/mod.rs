// SPDX-License-Identifier: GPL-3.0-or-later
//! What the systems do differently. Each has a `Dir`: a folder that was opened once, in which files are reached by one name.

#[cfg(unix)]
#[cfg_attr(target_vendor = "apple", path = "apple.rs")]
#[cfg_attr(not(target_vendor = "apple"), path = "linux.rs")]
mod own;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::io;

#[cfg(unix)]
pub use unix::*;
#[cfg(windows)]
pub use windows::*;

/// What a file is opened for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    /// To write into it while nobody else does. Only Windows can keep others out.
    Alone,
}

fn not_a_file() -> io::Error {
    let said = "This is not a file, but a link, a folder or something else.";
    io::Error::new(io::ErrorKind::InvalidInput, said)
}
