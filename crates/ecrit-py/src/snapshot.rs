// SPDX-License-Identifier: GPL-3.0-or-later
//! A part of the project as it was at a moment, for Python. Any thread can read it.

use ecrit_core::{Document, DocumentKind, Fields, PartId, Project, Refusal};
use pyo3::prelude::*;
use pyo3::types::{PyList, PyTuple};

use crate::convert::{Kind, Refused, fields_out, kind_of_part, para_out};
use crate::fountain::detached;

/// The project itself is no document, because it has no paragraphs.
#[derive(Clone)]
enum Of {
    Document(ecrit_core::Snapshot),
    Project {
        part: PartId,
        version: u64,
        fields: Fields,
    },
}

/// A part as it was at one version.
#[pyclass(frozen, module = "ecrit._core")]
#[derive(Clone)]
pub struct Snapshot(Of);

impl Snapshot {
    pub fn of(project: &Project, part: PartId) -> Result<Self, Refused> {
        if part == project.part() {
            return Ok(Self(Of::Project {
                part,
                version: project.version(),
                fields: project.fields().clone(),
            }));
        }
        let document = project.document(part).ok_or(Refusal::UnknownPart)?;
        Ok(Self::of_document(document.snapshot()))
    }

    pub fn of_document(document: ecrit_core::Snapshot) -> Self {
        Self(Of::Document(document))
    }

    /// The document that it is of, or the reason why it is of none.
    pub fn document(&self) -> Result<&ecrit_core::Snapshot, Refused> {
        match &self.0 {
            Of::Document(document) => Ok(document),
            Of::Project { .. } => Err(Refusal::NoParagraphs.into()),
        }
    }

    fn own_fields(&self) -> &Fields {
        match &self.0 {
            Of::Document(document) => document.fields(),
            Of::Project { fields, .. } => fields,
        }
    }
}

#[pymethods]
impl Snapshot {
    #[getter]
    fn part(&self) -> String {
        match &self.0 {
            Of::Document(document) => document.part().to_string(),
            Of::Project { part, .. } => part.to_string(),
        }
    }

    #[getter]
    fn kind(&self) -> &'static str {
        kind_of_part(self.document().ok().map(ecrit_core::Snapshot::kind))
    }

    #[getter]
    fn version(&self) -> u64 {
        match &self.0 {
            Of::Document(document) => document.version(),
            Of::Project { version, .. } => *version,
        }
    }

    fn paragraphs<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        let list = PyList::empty(py);
        let paras = self.document().map_or(&[][..], |own| own.paragraphs());
        for para in paras {
            list.append(para_out(py, para)?)?;
        }
        Ok(list)
    }

    fn fields<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        fields_out(py, self.own_fields())
    }
}

/// Every document of a project, and last the project itself: its ID, its kind and its version.
pub fn parts_of(project: &Project) -> Vec<(PartId, Option<DocumentKind>, u64)> {
    let documents = project.documents();
    let documents = documents.map(|own: &Document| (own.part(), Some(own.kind()), own.version()));
    let itself = (project.part(), None, project.version());
    documents.chain([itself]).collect()
}

#[pyfunction]
pub fn starts_scene(kind: Kind) -> bool {
    kind.0.starts_scene()
}

#[pyfunction]
pub fn count_words(py: Python<'_>, snapshot: &Snapshot) -> PyResult<u64> {
    let document = snapshot.document().map_err(|refused| refused.raise(py))?;
    detached(py, || Ok(ecrit_core::count_words(document)))
}
