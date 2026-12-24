// SPDX-License-Identifier: GPL-3.0-or-later

#[pyo3::pymodule]
mod _core {
    use pyo3::prelude::*;

    #[pyfunction]
    fn core_version() -> &'static str {
        ecrit_core::version()
    }
}
