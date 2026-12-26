// SPDX-License-Identifier: GPL-3.0-or-later
//! Fountain files, for Python.

use std::panic::{AssertUnwindSafe, catch_unwind};

use ecrit_core::fountain::{Look, Opened, Source, Unreadable, Written, read, write};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyTuple};

use crate::convert::{Refused, fields_out, para_out, tuple};
use crate::project::said;
use crate::snapshot::Snapshot;

/// How a script was spelled in a file.
#[pyclass(frozen, module = "ecrit._core")]
pub struct FountainSource {
    pub source: Source,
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
    fields: Py<PyTuple>,
}

/// A script on its way to a file.
#[pyclass(frozen, get_all, module = "ecrit._core")]
pub struct WrittenScript {
    file: Py<PyBytes>,
    source: Py<FountainSource>,
    stored_differently: Py<PyTuple>,
}

/// Looks whether a file is text, while it is read.
#[pyclass(module = "ecrit._core")]
pub struct TextLook {
    look: Look,
}

#[pymethods]
impl TextLook {
    #[new]
    fn new() -> Self {
        Self {
            look: Look::default(),
        }
    }

    fn take(&mut self, py: Python<'_>, piece: &Bound<'_, PyBytes>) -> PyResult<()> {
        let looked = self.look.take(piece.as_bytes());
        looked.map_err(|unreadable| Refused::from(unreadable).raise(py))
    }
}

/// Does something long while Python's other threads run. If the core panics, that is an ordinary
/// refusal, so that the app goes on.
pub fn detached<T: Send>(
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
        fields,
    } = detached(py, || read(data))?;
    Ok(OpenedScript {
        paragraphs: tuple(py, paras.iter(), |para| para_out(py, para))?.unbind(),
        source: Py::new(py, FountainSource { source })?,
        fields: fields_out(py, &fields)?.unbind(),
    })
}

#[pyfunction]
pub fn write_fountain(
    py: Python<'_>,
    snapshot: &Snapshot,
    source: &FountainSource,
) -> PyResult<WrittenScript> {
    let script = snapshot.document().map_err(|refused| refused.raise(py))?;
    let source = &source.source;
    let Written {
        file,
        source,
        stored_differently,
    } = detached(py, || Ok(write(script, source)))?;
    let differ = stored_differently.iter();
    let differ = tuple(py, differ, |(id, from, to)| {
        (id.to_string(), from.name(), to.name()).into_pyobject(py)
    })?;
    Ok(WrittenScript {
        file: PyBytes::new(py, &file).unbind(),
        source: Py::new(py, FountainSource { source })?,
        stored_differently: differ.unbind(),
    })
}
