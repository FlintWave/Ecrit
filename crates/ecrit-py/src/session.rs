// SPDX-License-Identifier: GPL-3.0-or-later
//! One open script, for Python.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;

use ecrit_core::undo::Labels;
use ecrit_core::{Document, Notice, ParaId, Paragraph, Selection, Snapshot};
use pyo3::prelude::*;
use pyo3::sync::MutexExt;
use pyo3::types::{PyList, PyString, PyTuple};

use crate::convert::{
    Id, Kind, Refused, Source, WidePlace, notice_out, para_out, place_out, text_in, text_out, tuple,
};

type Core = ecrit_core::Session;

/// An edit with up to this many bytes of text and this many paragraphs takes less than half a
/// millisecond in a script of 4,200 paragraphs, and about one in a script of 21,000. Both count: 64 KB
/// of nothing but line breaks is 65,536 paragraphs.
const SMALL: usize = 64 * 1024;
const FEW: usize = 200;

/// What an edit did.
#[pyclass(frozen, get_all, module = "ecrit._core")]
pub struct Outcome {
    version: u64,
    notices: Py<PyTuple>,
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
        let notices = tuple(py, self.notices.iter(), |notice| notice_out(py, notice))?;
        Ok(Outcome {
            version: self.version,
            notices: notices.unbind(),
            anchor: place_out(py, self.anchor)?.unbind(),
            cursor: place_out(py, self.cursor)?.unbind(),
            label: self.label,
        })
    }
}

/// The core, and the script as the last edit that went well left it.
struct Live {
    core: Core,
    good: Snapshot,
}

/// The live script.
///
/// The lock is what stops a session after a panic: a panic during an edit poisons it, and from then on
/// every edit is refused. Reading goes on, so that the words can still be saved. The core may then have
/// stopped halfway, with words taken out and not yet put back, so what is read is the script from
/// before the edit that failed.
///
/// No Python object is made while the lock is held, because that can run other Python code, which may
/// want it too.
#[pyclass(frozen, module = "ecrit._core")]
pub struct Session {
    live: Mutex<Live>,
}

impl Session {
    fn read<T>(&self, py: Python<'_>, look: impl FnOnce(&Document) -> T) -> T {
        match self.live.lock_py_attached(py) {
            Ok(live) => look(live.core.document()),
            Err(failed) => look(&Document::from_snapshot(&failed.into_inner().good)),
        }
    }

    /// The script as it is now, or as it was before an edit that failed.
    pub fn snapshot(&self, py: Python<'_>) -> Snapshot {
        self.read(py, Document::snapshot)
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
            let lock = self.live.lock_py_attached(py);
            let mut lock = lock.map_err(|_| Refused::Stopped(None))?;
            let live: &mut Live = &mut lock;
            let small = is_small(&live.core);
            let work = move || {
                let outcome = work(&mut live.core)?;
                live.good.follow(live.core.document(), &outcome.notices);
                Answer::new(&live.core, outcome)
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
pub fn said(panic: &(dyn Any + Send)) -> String {
    let fixed = panic.downcast_ref::<&str>().map(|text| (*text).to_owned());
    let made = || panic.downcast_ref::<String>().cloned();
    fixed.or_else(made).unwrap_or_default()
}

fn is_small_para(core: &Core, id: ParaId) -> bool {
    let document = core.document();
    let row = document.row(id);
    row.is_ok_and(|row| document.paragraphs()[row].text.len() <= SMALL)
}

/// Whether pasting text is over in no time. Every character that might end a line counts as one.
fn is_small_text(text: &str) -> bool {
    let ends_line = |letter: &char| letter.is_control() || *letter == '\u{2029}';
    text.len() <= SMALL && text.chars().filter(ends_line).nth(FEW).is_none()
}

type GivenPara<'py> = (Option<Id>, Kind, Bound<'py, PyString>);

fn paras_in(paras: &[GivenPara<'_>]) -> PyResult<Vec<Paragraph>> {
    let paras = paras.iter().map(|(id, kind, text)| {
        Ok(Paragraph {
            id: id.as_ref().map_or_else(ParaId::random, |id| id.0),
            kind: kind.0,
            text: text_in(text)?.to_owned(),
        })
    });
    paras.collect()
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
    fn new(py: Python<'_>, paras: Vec<GivenPara<'_>>) -> PyResult<Self> {
        let paras = paras_in(&paras)?;
        let live = py.detach(|| {
            let core = Core::new(paras);
            let good = core.snapshot();
            Live { core, good }
        });
        Ok(Self {
            live: Mutex::new(live),
        })
    }

    #[getter]
    fn version(&self, py: Python<'_>) -> u64 {
        self.read(py, Document::version)
    }

    fn paragraphs<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        let snapshot = self.snapshot(py);
        let list = PyList::empty(py);
        for para in snapshot.paragraphs() {
            list.append(para_out(py, para)?)?;
        }
        Ok(list)
    }

    fn text(&self, py: Python<'_>, id: Id) -> PyResult<String> {
        let text = self.read(py, |document| {
            let row = document.row(id.0)?;
            Ok(text_out(&document.paragraphs()[row].text).into_owned())
        });
        text.map_err(|refused: Refused| refused.raise(py))
    }

    /// After a failure there is nothing that undo and redo would act on.
    fn labels(&self, py: Python<'_>) -> (Option<&'static str>, Option<&'static str>) {
        let live = self.live.lock_py_attached(py);
        live.map_or((None, None), |live| {
            let Labels { undo, redo } = live.core.labels();
            (undo, redo)
        })
    }

    fn end_step(&self, py: Python<'_>) {
        if let Ok(mut live) = self.live.lock_py_attached(py) {
            live.core.end_step();
        }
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
            |core| start.para == end.para && is_small_text(text) && is_small_para(core, start.para),
            |core| {
                let before = selection(core, anchor, cursor)?;
                let (start, end) = (start.find(core.document())?, end.find(core.document())?);
                Ok(core.replace_range_from(before, start, end, text, origin.0, now_ms)?)
            },
        )
    }

    fn paste(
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
            |core| start.para == end.para && is_small_text(text) && is_small_para(core, start.para),
            |core| {
                let before = selection(core, anchor, cursor)?;
                let (start, end) = (start.find(core.document())?, end.find(core.document())?);
                Ok(core.paste(before, start, end, text, origin.0, now_ms)?)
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

    fn insert_paras(
        &self,
        py: Python<'_>,
        start: WidePlace,
        end: WidePlace,
        paras: Vec<GivenPara<'_>>,
        origin: Source,
        now_ms: u64,
        anchor: WidePlace,
        cursor: WidePlace,
    ) -> PyResult<Outcome> {
        let paras = paras_in(&paras)?;
        self.edit(
            py,
            |_| false,
            |core| {
                let before = selection(core, anchor, cursor)?;
                let (start, end) = (start.find(core.document())?, end.find(core.document())?);
                Ok(core.insert_paras(before, start, end, paras, origin.0, now_ms)?)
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
}
