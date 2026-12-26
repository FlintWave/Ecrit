// SPDX-License-Identifier: GPL-3.0-or-later
//! The history of a project: every edit ever made, in one SQLite database. `FORMAT.md` in this crate
//! describes what is stored, for good.
//!
//! The app uses the [`Keeper`](keeper::Keeper), which nobody ever has to wait for. Its threads use the rest:
//! [`History`](open::History) is the way in. All of that is used by one thread at a time, and
//! [`Flusher`](open::Flusher) by a second one. Neither may be the thread that the writer types on.
//!
//! | Takes | What |
//! |---|---|
//! | microseconds | [`append`](database::Database::append), `put`, `add_file`, `finish_file`, `open_session`, `close_session` |
//! | milliseconds | `History::open` and `begin_again`; one portion of `pack_some`, `fetch`, `check_some`, `take_over_some` and `erase_some`; [`Copy::of`](rows::Copy), which any thread can do |
//! | tens of milliseconds | `recall`, `start_erasing`, `finish_erasing`, [`Stretch::read`](stretch::Stretch::read), which any thread can do |
//! | up to a second after years of writing | `second_copy` and `check_structure`, which give way; `last_before`; `repair`, and `open` when the file is damaged |
//! | as long as the disk takes | [`Flusher::flush`](open::Flusher::flush), `close` |
//!
//! These times need a point every ten thousand edits, whatever parts of the project they are of. Everything that
//! leads from one point to the next is read in one go. At a point every document is known: by a copy that was made
//! there, or by an older one because it has not changed since. So it does not matter how long ago something was
//! written in a draft.
//!
//! After [`Fault::Damaged`] from anything here, the history is repaired: on opening with
//! [`History::repair`](open::History::repair), and while the writer types with
//! [`begin_again`](open::History::begin_again) and portions of `take_over_some`. After [`Fault::Disk`] and
//! [`Fault::Full`] from anything that writes or flushes only the second will do.

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};

pub mod check;
mod claim;
pub mod database;
pub mod erase;
mod findings;
mod flushing;
pub mod folder;
pub mod format;
mod held;
pub mod keeper;
pub mod numbers;
pub mod open;
mod place;
pub mod point;
pub mod rows;
mod salvage;
pub mod stretch;
mod take_over;
mod waiting;
mod watch;
mod writer;

/// Why the history could not do something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Another program has this history open.
    InUse,
    /// Nobody writes in it any more, but whoever has was not done with closing it in time.
    StillClosing,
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
    /// The disk has been asked for something and is not done after more than a second.
    NoAnswer,
    /// Someone has deleted, moved or replaced the file while it was open.
    Gone,
    /// A mistake in Écrit itself has stopped a thread.
    Panicked(String),
    /// The app asked for something that cannot be. Nothing is wrong with the history.
    Misuse(&'static str),
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InUse => f.write_str("Another program has this history open."),
            Self::StillClosing => f.write_str("This history is still being closed."),
            Self::Newer(_) => f.write_str("This history was written by a newer version of Écrit."),
            Self::Damaged(what) => write!(f, "The history is damaged. {what}"),
            Self::Full => f.write_str("The disk is full."),
            Self::Disk(what) => write!(f, "The disk refused something. {what}"),
            Self::Interrupted => f.write_str("Something more urgent came up."),
            Self::NoAnswer => f.write_str("The disk does not answer."),
            Self::Gone => f.write_str("The file of the history was deleted or moved."),
            Self::Panicked(said) => write!(f, "Écrit made a mistake. {said}"),
            Self::Misuse(what) => write!(f, "The history was used in a wrong way. {what}"),
        }
    }
}

impl std::error::Error for Fault {}

impl Fault {
    /// Whether it comes from what is in a file, or from a mistake with it, and not from the disk. Then it comes again
    /// whenever the same is tried once more.
    fn comes_again(&self) -> bool {
        matches!(
            self,
            Self::Newer(_) | Self::Damaged(_) | Self::Panicked(_) | Self::Misuse(_)
        )
    }
}

/// Does something with a file, where a panic is a fault like any other.
fn without_panic<T>(work: impl FnOnce() -> Result<T, Fault>) -> Result<T, Fault> {
    let done = catch_unwind(AssertUnwindSafe(work));
    done.unwrap_or_else(|panic| Err(Fault::Panicked(said(&*panic))))
}

/// What a panic said.
fn said(panic: &(dyn std::any::Any + Send)) -> String {
    let fixed = panic.downcast_ref::<&str>().map(|text| (*text).to_owned());
    let made = || panic.downcast_ref::<String>().cloned();
    fixed.or_else(made).unwrap_or_default()
}

impl From<std::io::Error> for Fault {
    fn from(error: std::io::Error) -> Self {
        match error.kind() {
            std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => Self::Full,
            // Whatever may be missing is asked for in another way.
            std::io::ErrorKind::NotFound => Self::Gone,
            _ => Self::Disk(error.to_string()),
        }
    }
}
