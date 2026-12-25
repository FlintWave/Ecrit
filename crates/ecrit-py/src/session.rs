// SPDX-License-Identifier: GPL-3.0-or-later
//! One open script, for Python.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;

use ecrit_core::undo::Labels;
use ecrit_core::{
    Document, Field, FieldChange, Fields, Notice, ParaId, Paragraph, PartId, PartNotice, Selection,
    Snapshot, Spot,
};
use ecrit_store::history::keeper::Session as Kept;
use pyo3::prelude::*;
use pyo3::sync::MutexExt;
use pyo3::types::{PyList, PyString, PyTuple};

use crate::convert::{
    Id, Kind, Refused, Source, WidePlace, fields_out, notice_out, para_out, place_out, text_in,
    text_out, tuple,
};
use crate::history::History;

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
    fn new(
        core: &Core,
        outcome: ecrit_core::Outcome,
        notices: Vec<Notice>,
    ) -> Result<Self, Refused> {
        let selection = outcome.selection.filter(|spot| spot.part == core.draft());
        let Selection { anchor, cursor } = selection.expect("a place in the draft").selection;
        Ok(Self {
            version: outcome.version,
            notices,
            anchor: WidePlace::new(core.document(), anchor)?,
            cursor: WidePlace::new(core.document(), cursor)?,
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

/// The notices of an edit. Python has only sessions of one draft and nothing else so far, so all are about that one.
fn about_the_draft(core: &Core, notices: Vec<PartNotice>) -> Vec<Notice> {
    let notices = notices.into_iter().map(|notice| match notice {
        PartNotice::Changed { part, notice } if part == core.draft() => notice,
        other => panic!("a change to another part than the draft: {other:?}"),
    });
    notices.collect()
}

/// The core, and the script as the last edit that went well left it.
struct Live {
    core: Core,
    good: Snapshot,
    /// How many edits the history has got.
    handed: u64,
    /// Why older steps could not be read, so that undo ends before the first edit.
    undo_ends: Option<String>,
}

impl Live {
    fn new(core: Core) -> Self {
        Self {
            good: core.snapshot(),
            core,
            handed: 0,
            undo_ends: None,
        }
    }

    /// Gives the history what is new. It takes some microseconds, whatever the disk does. If it is not taken,
    /// the history says so itself.
    fn hand_over(&mut self, kept: &Kept) {
        let records = self.core.records();
        let new = records.iter().rev().take_while(|r| r.seq >= self.handed);
        let first = records.len() - new.count();
        for record in &records[first..] {
            let _ = kept.hand_over(record);
            self.handed = record.seq + 1;
        }
    }

    /// Takes in older steps that have been read, and asks for more when undo is getting close to the oldest.
    fn look_for_older(&mut self, kept: &Kept) {
        let ends = match kept.take_older() {
            Some(Ok(older)) => self.core.add_older(older).err().map(|e| e.to_string()),
            Some(Err(fault)) => Some(fault.to_string()),
            None => None,
        };
        if ends.is_some() {
            self.core.give_up_older();
            self.undo_ends = ends;
        }
        if self.core.wants_older() {
            kept.want_older();
        }
    }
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
    kept: Option<Kept>,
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
            let kept = self.kept.as_ref();
            let work = move || {
                let mut outcome = work(&mut live.core)?;
                let notices = about_the_draft(&live.core, std::mem::take(&mut outcome.notices));
                live.good.follow(live.core.document(), &notices);
                kept.iter().for_each(|kept| live.hand_over(kept));
                Answer::new(&live.core, outcome, notices)
            };
            if small { work() } else { py.detach(work) }
        }));
        match result {
            Ok(Ok(answer)) => answer.into_python(py),
            Ok(Err(refused)) => Err(refused.raise(py)),
            Err(panic) => Err(Refused::Stopped(Some(said(&*panic))).raise(py)),
        }
    }

    fn change_field(
        &self,
        py: Python<'_>,
        name: &Bound<'_, PyString>,
        change: FieldChange,
        now_ms: u64,
        (anchor, cursor): (WidePlace, WidePlace),
    ) -> PyResult<Outcome> {
        let name = text_in(name)?;
        let is_small = match &change {
            FieldChange::Set(text) | FieldChange::Add { text, .. } => text.len() <= SMALL,
            FieldChange::Remove => true,
        };
        self.edit(
            py,
            |core| is_small && has_small_fields(core),
            |core| {
                let before = selection(core, anchor, cursor)?;
                Ok(core.set_field(before, before.part, name, change, now_ms)?)
            },
        )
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

type GivenField<'py> = (Bound<'py, PyString>, Bound<'py, PyString>);

fn fields_in(py: Python<'_>, fields: &[GivenField<'_>]) -> PyResult<Fields> {
    let fields = fields.iter().map(|(name, text)| {
        Ok(Field {
            name: text_in(name)?.to_owned(),
            text: text_in(text)?.to_owned(),
        })
    });
    let fields = Fields::new(fields.collect::<PyResult<_>>()?);
    fields.map_err(|refusal| Refused::from(refusal).raise(py))
}

/// Whether there are so few fields that changing one is over in no time.
fn has_small_fields(core: &Core) -> bool {
    let fields = core.document().fields().as_slice();
    let sizes = fields.iter().map(|own| own.name.len() + own.text.len());
    fields.len() <= FEW && sizes.sum::<usize>() <= SMALL
}

fn selection(core: &Core, anchor: WidePlace, cursor: WidePlace) -> Result<Spot, Refused> {
    let selection = Selection {
        anchor: anchor.find(core.document())?,
        cursor: cursor.find(core.document())?,
    };
    Ok(selection.within(core.draft()))
}

#[pymethods]
#[allow(clippy::too_many_arguments)]
impl Session {
    #[new]
    #[pyo3(signature = (paras = vec![], history = None, fields = vec![]))]
    fn new(
        py: Python<'_>,
        paras: Vec<GivenPara<'_>>,
        history: Option<&Bound<'_, History>>,
        fields: Vec<GivenField<'_>>,
    ) -> PyResult<Self> {
        let paras = paras_in(&paras)?;
        let fields = fields_in(py, &fields)?;
        let live = py.detach(|| {
            let draft = Document::new(PartId::random(), paras).with_fields(fields);
            Live::new(Core::of(draft))
        });
        let kept = history.map(|history| history.get().begin(py, &live.core));
        Ok(Self {
            live: Mutex::new(live),
            kept: kept.transpose()?,
        })
    }

    #[staticmethod]
    #[pyo3(signature = (history, draft, limit_ms = 60_000))]
    fn resume(
        py: Python<'_>,
        history: &Bound<'_, History>,
        draft: &str,
        limit_ms: u64,
    ) -> PyResult<Option<Self>> {
        let draft = draft.parse().map_err(|_| Refused::UnknownDraft.raise(py))?;
        let resumed = history.get().resume(py, draft, limit_ms)?;
        Ok(resumed.map(|resumed| Self {
            live: Mutex::new(Live::new(resumed.session)),
            kept: Some(resumed.kept),
        }))
    }

    #[getter]
    fn draft(&self, py: Python<'_>) -> String {
        self.read(py, |document| document.part().to_string())
    }

    #[getter]
    fn undo_ends(&self, py: Python<'_>) -> Option<String> {
        let live = self.live.lock_py_attached(py);
        live.map_or(None, |live| live.undo_ends.clone())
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

    fn fields<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        fields_out(py, self.snapshot(py).fields())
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
            // There is one, and its name is still being read.
            let unread = live.core.wants_older().then_some("");
            (undo.or(unread), redo)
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

    fn set_field(
        &self,
        py: Python<'_>,
        name: &Bound<'_, PyString>,
        text: &Bound<'_, PyString>,
        now_ms: u64,
        anchor: WidePlace,
        cursor: WidePlace,
    ) -> PyResult<Outcome> {
        let change = FieldChange::Set(text_in(text)?.to_owned());
        self.change_field(py, name, change, now_ms, (anchor, cursor))
    }

    fn add_field(
        &self,
        py: Python<'_>,
        name: &Bound<'_, PyString>,
        text: &Bound<'_, PyString>,
        after: Option<&Bound<'_, PyString>>,
        now_ms: u64,
        anchor: WidePlace,
        cursor: WidePlace,
    ) -> PyResult<Outcome> {
        let after = after.map(|after| Ok::<_, PyErr>(text_in(after)?.to_owned()));
        let change = FieldChange::Add {
            text: text_in(text)?.to_owned(),
            after: after.transpose()?,
        };
        self.change_field(py, name, change, now_ms, (anchor, cursor))
    }

    fn remove_field(
        &self,
        py: Python<'_>,
        name: &Bound<'_, PyString>,
        now_ms: u64,
        anchor: WidePlace,
        cursor: WidePlace,
    ) -> PyResult<Outcome> {
        self.change_field(py, name, FieldChange::Remove, now_ms, (anchor, cursor))
    }

    fn undo(&self, py: Python<'_>, now_ms: u64) -> PyResult<Outcome> {
        if let (Some(kept), Ok(mut live)) = (&self.kept, self.live.lock_py_attached(py)) {
            live.look_for_older(kept);
        }
        let undone = self.edit(py, |_| false, |core| Ok(core.undo(now_ms)?));
        if let (Some(kept), Ok(mut live)) = (&self.kept, self.live.lock_py_attached(py)) {
            live.look_for_older(kept);
        }
        undone
    }

    fn redo(&self, py: Python<'_>, now_ms: u64) -> PyResult<Outcome> {
        self.edit(py, |_| false, |core| Ok(core.redo(now_ms)?))
    }
}
