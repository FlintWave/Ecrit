// SPDX-License-Identifier: GPL-3.0-or-later
//! One open script, for Python.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Mutex, PoisonError};

use ecrit_core::undo::Labels;
use ecrit_core::{Notice, ParaId, Paragraph, Selection};
use pyo3::prelude::*;
use pyo3::sync::MutexExt;
use pyo3::types::{PyList, PyString, PyTuple};

use crate::convert::{
    Id, Kind, Refused, Source, WidePlace, notice_out, paras_out, place_out, text_in, text_out,
};

type Core = ecrit_core::Session;

/// Text of up to this many bytes is dealt with in far less than a millisecond.
const SMALL: usize = 64 * 1024;
/// So are this many paragraphs.
const FEW: usize = 500;

/// What an edit did.
#[pyclass(frozen, get_all, module = "ecrit._core")]
pub struct Outcome {
    version: u64,
    notices: Py<PyList>,
    anchor: Py<PyTuple>,
    cursor: Py<PyTuple>,
    label: Option<String>,
}

/// An outcome that holds nothing of Python's, so that it can be made while other threads run.
struct Answer {
    version: u64,
    notices: Vec<Notice>,
    anchor: WidePlace,
    cursor: WidePlace,
    label: Option<String>,
}

impl Answer {
    fn new(core: &Core, outcome: ecrit_core::Outcome) -> Result<Self, Refused> {
        Ok(Self {
            version: outcome.version,
            notices: outcome.notices,
            anchor: WidePlace::new(core.document(), outcome.selection.anchor)?,
            cursor: WidePlace::new(core.document(), outcome.selection.cursor)?,
            label: outcome.label,
        })
    }

    fn into_python(self, py: Python<'_>) -> PyResult<Outcome> {
        let notices = PyList::empty(py);
        for notice in &self.notices {
            notices.append(notice_out(py, notice)?)?;
        }
        Ok(Outcome {
            version: self.version,
            notices: notices.unbind(),
            anchor: place_out(py, self.anchor)?.unbind(),
            cursor: place_out(py, self.cursor)?.unbind(),
            label: self.label,
        })
    }
}

/// The live script.
///
/// The lock is what stops a session after a panic: a panic during an edit poisons it, and from then on
/// every edit is refused. Reading goes on, so that the words can still be saved. No Python object is
/// made while the lock is held, because that can run other Python code, which may want it too.
#[pyclass(frozen, module = "ecrit._core")]
pub struct Session {
    core: Mutex<Core>,
}

impl Session {
    fn read<T>(&self, py: Python<'_>, look: impl FnOnce(&mut Core) -> T) -> T {
        let lock = self.core.lock_py_attached(py);
        look(&mut lock.unwrap_or_else(PoisonError::into_inner))
    }

    /// Makes one edit. Unless `is_small` says that it is over in no time, Python's other threads run
    /// meanwhile. A single letter does not let them. It takes about a microsecond, but getting Python's
    /// lock back takes five milliseconds when another thread is busy.
    fn edit(
        &self,
        py: Python<'_>,
        is_small: impl FnOnce(&Core) -> bool,
        work: impl FnOnce(&mut Core) -> Result<ecrit_core::Outcome, Refused> + Send,
    ) -> PyResult<Outcome> {
        let result = catch_unwind(AssertUnwindSafe(|| {
            let lock = self.core.lock_py_attached(py);
            let mut lock = lock.map_err(|_| Refused::Stopped(None))?;
            let core: &mut Core = &mut lock;
            let small = is_small(core);
            let work = move || {
                let outcome = work(core)?;
                Answer::new(core, outcome)
            };
            if small { work() } else { py.detach(work) }
        }));
        match result {
            Ok(Ok(answer)) => answer.into_python(py),
            Ok(Err(refused)) => Err(refused.raise(py)),
            Err(panic) => Err(Refused::Stopped(Some(said(&*panic))).raise(py)),
        }
    }
}

/// What a panic said.
fn said(panic: &(dyn Any + Send)) -> String {
    let fixed = panic.downcast_ref::<&str>().map(|text| (*text).to_owned());
    let made = || panic.downcast_ref::<String>().cloned();
    fixed.or_else(made).unwrap_or_default()
}

fn is_small_para(core: &Core, id: ParaId) -> bool {
    let document = core.document();
    let row = document.row(id);
    row.is_ok_and(|row| document.paragraphs()[row].text.len() <= SMALL)
}

fn selection(core: &Core, anchor: WidePlace, cursor: WidePlace) -> Result<Selection, Refused> {
    Ok(Selection {
        anchor: anchor.find(core.document())?,
        cursor: cursor.find(core.document())?,
    })
}

#[pymethods]
#[allow(clippy::too_many_arguments)]
impl Session {
    #[new]
    #[pyo3(signature = (paras = vec![]))]
    fn new(py: Python<'_>, paras: Vec<(Option<Id>, Kind, Bound<'_, PyString>)>) -> PyResult<Self> {
        let paras = paras.iter().map(|(id, kind, text)| {
            Ok(Paragraph {
                id: id.as_ref().map_or_else(ParaId::random, |id| id.0),
                kind: kind.0,
                text: text_in(text)?.to_owned(),
            })
        });
        let paras = paras.collect::<PyResult<Vec<Paragraph>>>()?;
        Ok(Self {
            core: Mutex::new(py.detach(|| Core::new(paras))),
        })
    }

    #[getter]
    fn version(&self, py: Python<'_>) -> u64 {
        self.read(py, |core| core.version())
    }

    fn paragraphs<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        let snapshot = self.read(py, |core| core.snapshot());
        paras_out(py, snapshot.paragraphs().iter().map(AsRef::as_ref))
    }

    fn text(&self, py: Python<'_>, id: Id) -> PyResult<String> {
        let text = self.read(py, |core| {
            let row = core.document().row(id.0)?;
            Ok(text_out(&core.document().paragraphs()[row].text).into_owned())
        });
        text.map_err(|refused: Refused| refused.raise(py))
    }

    fn labels(&self, py: Python<'_>) -> (Option<&'static str>, Option<&'static str>) {
        let Labels { undo, redo } = self.read(py, |core| core.labels());
        (undo, redo)
    }

    fn end_step(&self, py: Python<'_>) {
        self.read(py, Core::end_step);
    }

    fn replace(
        &self,
        py: Python<'_>,
        start: WidePlace,
        end: WidePlace,
        text: &Bound<'_, PyString>,
        origin: Source,
        now_ms: u64,
        anchor: WidePlace,
        cursor: WidePlace,
    ) -> PyResult<Outcome> {
        let text = text_in(text)?;
        self.edit(
            py,
            |core| start.para == end.para && text.len() <= SMALL && is_small_para(core, start.para),
            |core| {
                let before = selection(core, anchor, cursor)?;
                let (start, end) = (start.find(core.document())?, end.find(core.document())?);
                Ok(core.replace_range_from(before, start, end, text, origin.0, now_ms)?)
            },
        )
    }

    fn move_range(
        &self,
        py: Python<'_>,
        start: WidePlace,
        end: WidePlace,
        to: WidePlace,
        now_ms: u64,
        anchor: WidePlace,
        cursor: WidePlace,
    ) -> PyResult<Outcome> {
        self.edit(
            py,
            |_| false,
            |core| {
                let before = selection(core, anchor, cursor)?;
                let (start, end) = (start.find(core.document())?, end.find(core.document())?);
                let to = to.find(core.document())?;
                Ok(core.move_range(before, start, end, to, now_ms)?)
            },
        )
    }

    fn split(
        &self,
        py: Python<'_>,
        place: WidePlace,
        kind: Kind,
        now_ms: u64,
        anchor: WidePlace,
        cursor: WidePlace,
    ) -> PyResult<Outcome> {
        self.edit(
            py,
            |core| is_small_para(core, place.para),
            |core| {
                let before = selection(core, anchor, cursor)?;
                let at = place.find(core.document())?;
                Ok(core.split(before, at, kind.0, now_ms)?)
            },
        )
    }

    fn change_kind(
        &self,
        py: Python<'_>,
        ids: Vec<Id>,
        kind: Kind,
        now_ms: u64,
        anchor: WidePlace,
        cursor: WidePlace,
    ) -> PyResult<Outcome> {
        let ids: Vec<ParaId> = ids.into_iter().map(|id| id.0).collect();
        self.edit(
            py,
            |_| ids.len() <= FEW,
            |core| {
                let before = selection(core, anchor, cursor)?;
                Ok(core.change_kind(before, &ids, kind.0, now_ms)?)
            },
        )
    }

    #[pyo3(name = "move")]
    fn move_paras(
        &self,
        py: Python<'_>,
        ids: Vec<Id>,
        after: Option<Id>,
        now_ms: u64,
        anchor: WidePlace,
        cursor: WidePlace,
    ) -> PyResult<Outcome> {
        let ids: Vec<ParaId> = ids.into_iter().map(|id| id.0).collect();
        self.edit(
            py,
            |_| ids.len() <= FEW,
            |core| {
                let before = selection(core, anchor, cursor)?;
                Ok(core.move_paras(before, &ids, after.map(|id| id.0), now_ms)?)
            },
        )
    }

    fn undo(&self, py: Python<'_>, now_ms: u64) -> PyResult<Outcome> {
        self.edit(py, |_| false, |core| Ok(core.undo(now_ms)?))
    }

    fn redo(&self, py: Python<'_>, now_ms: u64) -> PyResult<Outcome> {
        self.edit(py, |_| false, |core| Ok(core.redo(now_ms)?))
    }

    /// Panics in the middle of an edit, with Python's lock held or let go.
    #[cfg(feature = "test-panic")]
    fn panic_for_test(&self, py: Python<'_>, small: bool) -> PyResult<Outcome> {
        self.edit(py, |_| small, |_| panic!("a test asked for this"))
    }
}
