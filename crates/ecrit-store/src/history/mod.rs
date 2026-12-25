// SPDX-License-Identifier: GPL-3.0-or-later
//! The history of a project: every edit ever made, in one SQLite database. `FORMAT.md` in this crate
//! describes what is stored, for good.

use std::fmt;

pub mod check;
pub mod database;
pub mod erase;
pub mod folder;
pub mod format;
pub mod numbers;
pub mod open;
pub mod rows;
pub mod stretch;
mod take_over;

/// Why the history could not do something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Another program has this history open.
    InUse,
    /// It was written by a later version of Écrit, in the format with this number.
    Newer(i64),
    /// What is on the disk is not what was written.
    Damaged(String),
    /// There is no room left on the disk.
    Full,
    /// The disk or the system refused something.
    Disk(String),
    /// Something more urgent came up. It can be tried again later.
    Interrupted,
    /// The app asked for something that cannot be. Nothing is wrong with the history.
    Misuse(&'static str),
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InUse => f.write_str("Another program has this history open."),
            Self::Newer(_) => f.write_str("This history was written by a newer version of Écrit."),
            Self::Damaged(what) => write!(f, "The history is damaged. {what}"),
            Self::Full => f.write_str("The disk is full."),
            Self::Disk(what) => write!(f, "The disk refused something. {what}"),
            Self::Interrupted => f.write_str("Something more urgent came up."),
            Self::Misuse(what) => write!(f, "The history was used in a wrong way. {what}"),
        }
    }
}

impl std::error::Error for Fault {}

impl From<std::io::Error> for Fault {
    fn from(error: std::io::Error) -> Self {
        match error.kind() {
            std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => Self::Full,
            _ => Self::Disk(error.to_string()),
        }
    }
}
