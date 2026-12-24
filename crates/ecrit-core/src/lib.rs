// SPDX-License-Identifier: GPL-3.0-or-later
//! The script document at the heart of Écrit.
#![forbid(unsafe_code)]

mod ids;

pub use ids::{BadId, DraftId, ParaId, SessionId};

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
