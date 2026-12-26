// SPDX-License-Identifier: GPL-3.0-or-later
//! The script core as Python sees it. Nothing here decides anything about a script: this crate turns
//! Python's values into the core's and back. `ecrit/_core.pyi` describes the result.

mod commands;
mod convert;
mod failures;
mod fountain;
mod history;
mod outcome;
mod project;
mod snapshot;
#[cfg(feature = "test-disk")]
mod test_disk;

#[pyo3::pymodule]
mod _core {
    use pyo3::prelude::*;

    #[pymodule_export]
    use crate::convert::CoreRefusal;
    #[pymodule_export]
    use crate::fountain::{
        FountainSource, OpenedScript, TextLook, WrittenScript, read_fountain, write_fountain,
    };
    #[pymodule_export]
    use crate::history::{Found, History, HistoryFault, KnownFile, Standing, edits_on_disk};
    #[pymodule_export]
    use crate::outcome::Outcome;
    #[pymodule_export]
    use crate::project::Project;
    #[pymodule_export]
    use crate::snapshot::{Snapshot, count_words, starts_scene};
    #[cfg(feature = "test-disk")]
    #[pymodule_export]
    use crate::test_disk::disk_for_test;

    #[pymodule_init]
    fn init(module: &Bound<'_, PyModule>) -> PyResult<()> {
        crate::failures::begin();
        crate::history::close_gate_at_exit(module)
    }

    #[pyfunction]
    fn core_version() -> &'static str {
        ecrit_core::version()
    }

    #[pyfunction]
    fn is_debug_build() -> bool {
        cfg!(debug_assertions)
    }

    #[pyfunction]
    fn take_failures() -> Vec<String> {
        crate::failures::take()
    }

    /// The next edit panics when this many of its commands have changed the script.
    #[cfg(feature = "test-panic")]
    #[pyfunction]
    fn panic_after_for_test(commands: usize) {
        ecrit_core::test_panic::after(commands);
    }
}
