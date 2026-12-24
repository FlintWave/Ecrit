// SPDX-License-Identifier: GPL-3.0-or-later
//! Fountain files, for Python.

use std::panic::{AssertUnwindSafe, catch_unwind};

use ecrit_core::fountain::{Opened, Source, Unreadable, Written, read, write};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyTuple};

use crate::convert::{Refused, kind_out, para_out, tuple};
use crate::session::{Session, said};

/// How a script was spelled in a file.
#[pyclass(frozen, module = "ecrit._core")]
pub struct FountainSource {
    source: Source,
}

#[pymethods]
impl FountainSource {
    #[new]
    fn new() -> Self {
        Self {
            source: Source::default(),
        }
    }
}

/// What was in a file.
#[pyclass(frozen, get_all, module = "ecrit._core")]
pub struct OpenedScript {
    paragraphs: Py<PyTuple>,
    source: Py<FountainSource>,
    title_page: Py<PyTuple>,
}

/// A script on its way to a file.
#[pyclass(frozen, get_all, module = "ecrit._core")]
pub struct WrittenScript {
    file: Py<PyBytes>,
    source: Py<FountainSource>,
    stored_differently: Py<PyTuple>,
}

/// Does something long while Python's other threads run. If the core panics, that is an ordinary
/// refusal, so that the app goes on.
fn detached<T: Send>(
    py: Python<'_>,
    work: impl FnOnce() -> Result<T, Unreadable> + Send,
) -> PyResult<T> {
    match py.detach(|| catch_unwind(AssertUnwindSafe(work))) {
        Ok(Ok(done)) => Ok(done),
        Ok(Err(unreadable)) => Err(Refused::from(unreadable).raise(py)),
        Err(panic) => Err(Refused::Stopped(Some(said(&*panic))).raise(py)),
    }
}

#[pyfunction]
pub fn read_fountain(py: Python<'_>, data: &Bound<'_, PyBytes>) -> PyResult<OpenedScript> {
    let data = data.as_bytes();
    let Opened {
        paras,
        source,
        title_page,
    } = detached(py, || read(data))?;
    let entries = title_page.entries.iter();
    let title_page = tuple(py, entries, |(key, values)| {
        (key, PyTuple::new(py, values)?).into_pyobject(py)
    })?;
    Ok(OpenedScript {
        paragraphs: tuple(py, paras.iter(), |para| para_out(py, para))?.unbind(),
        source: Py::new(py, FountainSource { source })?,
        title_page: title_page.unbind(),
    })
}

#[pyfunction]
pub fn write_fountain(
    py: Python<'_>,
    session: &Session,
    source: &FountainSource,
) -> PyResult<WrittenScript> {
    let script = session.snapshot(py);
    let source = &source.source;
    let Written {
        file,
        source,
        stored_differently,
    } = detached(py, || Ok(write(&script, source)))?;
    let differ = stored_differently.iter();
    let differ = tuple(py, differ, |(id, from, to)| {
        (id.to_string(), kind_out(*from), kind_out(*to)).into_pyobject(py)
    })?;
    Ok(WrittenScript {
        file: PyBytes::new(py, &file).unbind(),
        source: Py::new(py, FountainSource { source })?,
        stored_differently: differ.unbind(),
    })
}
