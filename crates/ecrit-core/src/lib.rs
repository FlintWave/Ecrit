// SPDX-License-Identifier: GPL-3.0-or-later
//! The script document at the heart of Écrit.
#![forbid(unsafe_code)]

mod command;
mod document;
pub mod edit;
pub mod fountain;
mod ids;
mod names;
mod notice;
mod paragraph;
mod past;
mod session;
mod snapshot;
mod steps;
#[cfg(feature = "test-panic")]
pub mod test_panic;
mod text;
pub mod undo;

pub use command::{Command, Origin, RECORD_FORMAT, Record, Refusal, StepId};
pub use document::Document;
pub use ids::{BadId, DraftId, ParaId, SessionId};
pub use notice::Notice;
pub use paragraph::{ParaKind, Paragraph, Place, Selection};
pub use past::Past;
pub use session::{Outcome, Session};
pub use snapshot::Snapshot;
pub use steps::{Misfit, NEAR_THE_OLDEST, Step};

/// The version this core was built as.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_the_workspace_version() {
        assert_eq!(super::version(), "0.1.0");
    }
}
