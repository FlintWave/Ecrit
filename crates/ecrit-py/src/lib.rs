// SPDX-License-Identifier: GPL-3.0-or-later
//! The script core as Python sees it. Nothing here decides anything about a script: this crate turns
//! Python's values into the core's and back. `ecrit/_core.pyi` describes the result.

mod convert;
mod fountain;
mod session;

#[pyo3::pymodule]
mod _core {
    use pyo3::prelude::*;

    #[pymodule_export]
    use crate::convert::CoreRefusal;
    #[pymodule_export]
    use crate::fountain::{
        FountainSource, OpenedScript, WrittenScript, read_fountain, write_fountain,
    };
    #[pymodule_export]
    use crate::session::{Outcome, Session};

    #[pyfunction]
    fn core_version() -> &'static str {
        ecrit_core::version()
    }

    #[pyfunction]
    fn is_debug_build() -> bool {
        cfg!(debug_assertions)
    }

    /// The next edit panics when this many of its commands have changed the script.
    #[cfg(feature = "test-panic")]
    #[pyfunction]
    fn panic_after_for_test(commands: usize) {
        ecrit_core::test_panic::after(commands);
    }
}
