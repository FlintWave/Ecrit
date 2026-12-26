// SPDX-License-Identifier: GPL-3.0-or-later
//! The project at the heart of Écrit: its drafts, its plan documents and what is known about it.
#![forbid(unsafe_code)]

pub mod combine;
mod command;
mod count;
mod document;
pub mod edit;
mod fields;
pub mod fountain;
mod ids;
mod large;
#[cfg(test)]
mod large_tests;
mod names;
mod notice;
mod paragraph;
mod past;
mod plan;
mod project;
pub mod scenes;
mod session;
mod snapshot;
mod steps;
#[cfg(feature = "test-panic")]
pub mod test_panic;
mod text;
pub mod undo;

pub use command::{Command, Origin, RECORD_FORMAT, Record, Refusal, StepId};
pub use count::count_words;
pub use document::{Document, DocumentKind};
pub use fields::{Field, FieldChange, Fields};
pub use ids::{BadId, ParaId, PartId, SessionId};
pub use notice::{Notice, PartNotice};
pub use paragraph::{ParaKind, Paragraph, Place, Selection, Spot};
pub use past::Past;
pub use project::{Project, Touched};
pub use session::{Outcome, Session};
pub use snapshot::Snapshot;
pub use steps::{Misfit, NEAR_THE_OLDEST, Step};

/// The version this core was built as.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// The helpers of the tests name this crate from outside.
#[cfg(test)]
extern crate self as ecrit_core;

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_the_workspace_version() {
        assert_eq!(super::version(), "0.1.0");
    }
}
