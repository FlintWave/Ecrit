// SPDX-License-Identifier: GPL-3.0-or-later
//! What an edit did, for Python.

use ecrit_core::{Notice, PartId, PartNotice, Project, Spot};
use pyo3::prelude::*;
use pyo3::types::PyTuple;

use crate::convert::{IdOut, Refused, WideSpot, notice_out, tuple};
use crate::snapshot::Snapshot;

/// What an edit did.
#[pyclass(frozen, get_all, module = "ecrit._core")]
pub struct Outcome {
    changes: Py<PyTuple>,
    selection: Option<Py<PyTuple>>,
    label: Option<String>,
}

/// All that an edit did to one part.
pub struct Change {
    pub part: PartId,
    /// The part as it came in, and what it was made from, if this edit added it.
    pub added: Option<(ecrit_core::Snapshot, Option<PartId>)>,
    pub notices: Vec<Notice>,
}

impl Change {
    /// Puts together what belongs to one part, in the order of the first change to each.
    pub fn of(notices: Vec<PartNotice>) -> Vec<Self> {
        let mut changes: Vec<Self> = Vec::with_capacity(1);
        for told in notices {
            let (part, added, notice) = match told {
                PartNotice::Changed { part, notice } => (part, None, Some(notice)),
                PartNotice::Added { part, copied_from } => {
                    (part.part(), Some((part, copied_from)), None)
                }
            };
            let known = changes.iter().rposition(|own| own.part == part);
            let known = known.unwrap_or_else(|| {
                changes.push(Self {
                    part,
                    added: None,
                    notices: vec![],
                });
                changes.len() - 1
            });
            let change = &mut changes[known];
            change.added = change.added.take().or(added);
            change.notices.extend(notice);
        }
        changes
    }

    fn count(&self) -> u64 {
        self.notices.len() as u64 + u64::from(self.added.is_some())
    }

    fn notices_out<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let Some((added, copied_from)) = &self.added else {
            return tuple(py, self.notices.iter(), |notice| notice_out(py, notice));
        };
        let added = Snapshot::of_document(added.clone());
        let copied_from = copied_from.map(|from| from.to_string());
        let added = ("part_added", added, copied_from).into_pyobject(py)?;
        let others = self.notices.iter().map(|notice| notice_out(py, notice));
        let all = [Ok(added)].into_iter().chain(others);
        PyTuple::new(py, all.collect::<PyResult<Vec<_>>>()?)
    }
}

/// An outcome that holds nothing of Python's, so that it can be made while other threads run.
pub struct Answer {
    /// What was done to each part, and its version now.
    changes: Vec<(Change, u64)>,
    selection: Option<WideSpot>,
    label: Option<String>,
}

impl Answer {
    pub fn new(
        project: &Project,
        changes: Vec<Change>,
        selection: Option<Spot>,
        label: Option<String>,
    ) -> Result<Self, Refused> {
        let selection = selection.map(|spot| WideSpot::new(project, spot));
        let version = |own: &Change| project.version_of(own.part).unwrap_or_default();
        let changes = changes.into_iter().map(|own| {
            let version = version(&own);
            (own, version)
        });
        Ok(Self {
            changes: changes.collect(),
            selection: selection.transpose()?,
            label,
        })
    }

    pub fn into_python(self, py: Python<'_>) -> PyResult<Outcome> {
        let changes = tuple(py, self.changes.iter(), |(own, version)| {
            let notices = own.notices_out(py)?;
            let before = version - own.count();
            (IdOut::from(own.part), before, *version, notices).into_pyobject(py)
        })?;
        let selection = self.selection.map(|spot| spot.out(py).map(Bound::unbind));
        Ok(Outcome {
            changes: changes.unbind(),
            selection: selection.transpose()?,
            label: self.label,
        })
    }
}
