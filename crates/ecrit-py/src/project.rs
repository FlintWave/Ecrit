// SPDX-License-Identifier: GPL-3.0-or-later
//! A whole project that is open, for Python.

use std::any::Any;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;

use ecrit_core::scenes;
use ecrit_core::undo::Labels;
use ecrit_core::{
    Command, Document, DocumentKind, Field, FieldChange, Fields, Origin, ParaId, Paragraph, PartId,
    Snapshot as CoreSnapshot, Spot,
};
use ecrit_store::history::Fault;
use ecrit_store::history::keeper::Session as Kept;
use pyo3::prelude::*;
use pyo3::sync::MutexExt;
use pyo3::types::{PyString, PyTuple};

use crate::commands::{Given, convert};
use crate::convert::{
    Goal, Id, Kind, Part, PartKind, Refused, Source, WidePlace, WideSpot, document_of,
    kind_of_part, text_in, text_out, tuple,
};
use crate::history::{History, raise};
use crate::outcome::{Answer, Change, Outcome};
use crate::snapshot::{Snapshot, parts_of};

type Core = ecrit_core::Session;

/// An edit with up to this many bytes of text and this many paragraphs takes less than half a
/// millisecond in a script of 4,200 paragraphs, and about one in a script of 21,000. Both count: 64 KB
/// of nothing but line breaks is 65,536 paragraphs.
const SMALL: usize = 64 * 1024;
const FEW: usize = 200;
/// In a script with up to this many paragraphs, finding a scene and moving it takes less than that too.
const SHORT: usize = 20_000;

/// Every part as the last edit that went well left it, and the draft that was open.
struct Good {
    draft: PartId,
    documents: BTreeMap<PartId, CoreSnapshot>,
    itself: (PartId, u64, Fields),
}

impl Good {
    fn of(core: &Core) -> Self {
        let project = core.project();
        let documents = project.documents().map(|own| (own.part(), own.snapshot()));
        Self {
            draft: core.draft(),
            documents: documents.collect(),
            itself: (project.part(), project.version(), project.fields().clone()),
        }
    }

    /// Takes in an edit. While someone types this costs next to nothing.
    fn follow(&mut self, core: &Core, changes: &[Change]) {
        let project = core.project();
        for change in changes {
            let Some(document) = project.document(change.part) else {
                self.itself = (project.part(), project.version(), project.fields().clone());
                continue;
            };
            match self.documents.get_mut(&change.part) {
                Some(known) => known.follow(document, &change.notices),
                None => drop(self.documents.insert(change.part, document.snapshot())),
            }
        }
    }

    fn project(&self) -> ecrit_core::Project {
        let documents = self.documents.values().map(Document::from_snapshot);
        let (part, version, fields) = self.itself.clone();
        let project = ecrit_core::Project::restore(part, version, fields, documents.collect());
        project.expect("it was a project before")
    }
}

/// The core, and the project as the last edit that went well left it.
struct Live {
    core: Core,
    good: Good,
    kept: Option<Kept>,
    /// How many edits the history has got.
    handed: u64,
    /// Why older steps could not be read, so that undo ends before the first edit.
    undo_ends: Option<String>,
}

impl Live {
    fn new(core: Core, kept: Option<Kept>) -> Self {
        Self {
            good: Good::of(&core),
            core,
            kept,
            handed: 0,
            undo_ends: None,
        }
    }

    /// Gives the history what is new. It takes some microseconds, whatever the disk does. If it is not taken,
    /// the history says so itself.
    fn hand_over(&mut self) {
        let Some(kept) = &self.kept else {
            return;
        };
        let records = self.core.records();
        let new = records.iter().rev().take_while(|r| r.seq >= self.handed);
        let first = records.len() - new.count();
        for record in &records[first..] {
            let _ = kept.hand_over(record);
            self.handed = record.seq + 1;
        }
    }

    /// Takes in older steps that have been read, and asks for more when undo is getting close to the oldest.
    fn look_for_older(&mut self) {
        let Some(kept) = &self.kept else {
            return;
        };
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

/// The live project.
///
/// The lock is what stops it after a panic: a panic during an edit poisons it, and from then on
/// every edit is refused. Reading goes on, so that the words can still be saved. The core may then have
/// stopped halfway, with words taken out and not yet put back, so what is read is the project from
/// before the edit that failed.
///
/// No Python object is made while the lock is held, because that can run other Python code, which may
/// want it too.
#[pyclass(frozen, module = "ecrit._core")]
pub struct Project {
    live: Mutex<Live>,
    is_older: bool,
}

impl Project {
    /// Looks at the project as it is now, or as it was before an edit that failed, and at the draft that is open.
    fn read<T>(&self, py: Python<'_>, look: impl FnOnce(&ecrit_core::Project, PartId) -> T) -> T {
        match self.live.lock_py_attached(py) {
            Ok(live) => look(live.core.project(), live.core.draft()),
            Err(failed) => {
                let good = &failed.into_inner().good;
                look(&good.project(), good.draft)
            }
        }
    }

    /// Does something with the project that is no edit, or refuses it because the core has stopped.
    fn with<T>(
        &self,
        py: Python<'_>,
        work: impl FnOnce(&mut Live) -> Result<T, Refused>,
    ) -> PyResult<T> {
        let done = catch_unwind(AssertUnwindSafe(|| {
            let mut live = self.live.lock_py_attached(py);
            work(live.as_mut().map_err(|_| Refused::Stopped(None))?)
        }));
        let done = done.unwrap_or_else(|panic| Err(Refused::Stopped(Some(said(&*panic)))));
        done.map_err(|refused| refused.raise(py))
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
                let changes = Change::of(outcome.notices);
                live.good.follow(&live.core, &changes);
                live.hand_over();
                Answer::new(
                    live.core.project(),
                    changes,
                    outcome.selection,
                    outcome.label,
                )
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
        part: PartId,
        name: &Bound<'_, PyString>,
        change: FieldChange,
        now_ms: u64,
        before: WideSpot,
    ) -> PyResult<Outcome> {
        let name = text_in(name)?;
        let is_small = match &change {
            FieldChange::Set(text) | FieldChange::Add { text, .. } => text.len() <= SMALL,
            FieldChange::Remove => true,
        };
        self.edit(
            py,
            |core| is_small && has_small_fields(core, part),
            |core| {
                let before = before.find(core.project())?;
                Ok(core.set_field(before, part, name, change, now_ms)?)
            },
        )
    }
}

impl Project {
    /// Undoes or redoes a step, and looks for older ones before and after.
    fn go_back_or_on(
        &self,
        py: Python<'_>,
        work: impl FnOnce(&mut Core) -> Result<ecrit_core::Outcome, Refused> + Send,
    ) -> PyResult<Outcome> {
        let look = |live: &mut Live| {
            live.look_for_older();
            Ok(())
        };
        self.with(py, look)?;
        let done = self.edit(py, |_| false, work);
        // If this fails, the next one who asks for something hears of it.
        let _ = self.with(py, look);
        done
    }
}

/// What a panic said.
pub fn said(panic: &(dyn Any + Send)) -> String {
    let fixed = panic.downcast_ref::<&str>().map(|text| (*text).to_owned());
    let made = || panic.downcast_ref::<String>().cloned();
    fixed.or_else(made).unwrap_or_default()
}

fn is_small_para(core: &Core, part: PartId, id: ParaId) -> bool {
    let document = core.project().document(part);
    document.is_some_and(|document| {
        let row = document.row(id);
        row.is_ok_and(|row| document.paragraphs()[row].text.len() <= SMALL)
    })
}

/// Whether pasting text is over in no time. Every character that might end a line counts as one.
fn is_small_text(text: &str) -> bool {
    let ends_line = |letter: &char| letter.is_control() || *letter == '\u{2029}';
    text.len() <= SMALL && text.chars().filter(ends_line).nth(FEW).is_none()
}

pub type GivenPara<'py> = (Option<Id>, Kind, Bound<'py, PyString>);

pub fn paras_in(paras: &[GivenPara<'_>]) -> PyResult<Vec<Paragraph>> {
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
fn has_small_fields(core: &Core, part: PartId) -> bool {
    let project = core.project();
    let document = project.document(part).map(Document::fields);
    let fields = document.unwrap_or(project.fields()).as_slice();
    let sizes = fields.iter().map(|own| own.name.len() + own.text.len());
    fields.len() <= FEW && sizes.sum::<usize>() <= SMALL
}

/// Where the writer is, in the document that is about to change.
fn spot(core: &Core, part: PartId, anchor: WidePlace, cursor: WidePlace) -> Result<Spot, Refused> {
    let spot = WideSpot {
        part,
        anchor,
        cursor,
    };
    spot.find(core.project())
}

#[pymethods]
#[allow(clippy::too_many_arguments)]
impl Project {
    #[new]
    #[pyo3(signature = (paras = vec![], fields = vec![]))]
    fn new(
        py: Python<'_>,
        paras: Vec<GivenPara<'_>>,
        fields: Vec<GivenField<'_>>,
    ) -> PyResult<Self> {
        let paras = paras_in(&paras)?;
        let fields = fields_in(py, &fields)?;
        let live = py.detach(|| {
            let draft = Document::new(PartId::random(), paras).with_fields(fields);
            Live::new(Core::of(draft), None)
        });
        Ok(Self {
            live: Mutex::new(live),
            is_older: false,
        })
    }

    #[staticmethod]
    #[pyo3(signature = (history, draft = None, limit_ms = 60_000))]
    fn resume(
        py: Python<'_>,
        history: &Bound<'_, History>,
        draft: Option<Part>,
        limit_ms: u64,
    ) -> PyResult<Option<Self>> {
        let draft = draft.map(|draft| draft.0);
        let resumed = history.get().resume(py, draft, limit_ms)?;
        Ok(resumed.map(|resumed| Self {
            is_older: resumed.is_older,
            live: Mutex::new(Live::new(resumed.session, Some(resumed.kept))),
        }))
    }

    /// Has a history keep the project from now on.
    fn keep(&self, py: Python<'_>, history: &Bound<'_, History>) -> PyResult<()> {
        self.with(py, |live| {
            if live.kept.is_some() {
                let kept = Fault::Misuse("A history keeps this project already.");
                return Ok(Err(raise(py, &kept)));
            }
            let begun = history.get().begin(py, &live.core);
            Ok(begun.map(|kept| {
                live.kept = Some(kept);
                live.handed = live.core.records().last().map_or(0, |last| last.seq + 1);
            }))
        })?
    }

    #[getter]
    fn id(&self, py: Python<'_>) -> String {
        self.read(py, |project, _| project.part().to_string())
    }

    #[getter]
    fn draft(&self, py: Python<'_>) -> String {
        self.read(py, |_, draft| draft.to_string())
    }

    #[getter]
    fn is_older(&self) -> bool {
        self.is_older
    }

    #[getter]
    fn undo_ends(&self, py: Python<'_>) -> Option<String> {
        let live = self.live.lock_py_attached(py);
        live.map_or(None, |live| live.undo_ends.clone())
    }

    fn parts<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let parts = self.read(py, |project, _| parts_of(project));
        tuple(py, parts.into_iter(), |(part, kind, version)| {
            (part.to_string(), kind_of_part(kind), version).into_pyobject(py)
        })
    }

    fn version(&self, py: Python<'_>, part: Part) -> PyResult<u64> {
        let version = self.read(py, |project, _| project.version_of(part.0));
        version.ok_or_else(|| Refused::from(ecrit_core::Refusal::UnknownPart).raise(py))
    }

    fn text(&self, py: Python<'_>, part: Part, id: Id) -> PyResult<String> {
        let text = self.read(py, |project, _| {
            let document = document_of(project, part.0)?;
            let row = document.row(id.0)?;
            Ok(text_out(&document.paragraphs()[row].text).into_owned())
        });
        text.map_err(|refused: Refused| refused.raise(py))
    }

    fn snapshot(&self, py: Python<'_>, part: Part) -> PyResult<Snapshot> {
        let snapshot = self.read(py, |project, _| Snapshot::of(project, part.0));
        snapshot.map_err(|refused| refused.raise(py))
    }

    fn open_draft(&self, py: Python<'_>, draft: Part) -> PyResult<()> {
        self.with(py, |live| {
            live.core.open_draft(draft.0)?;
            live.good.draft = draft.0;
            live.look_for_older();
            Ok(())
        })
    }

    /// After a failure there is nothing that undo and redo would act on.
    fn labels(&self, py: Python<'_>) -> (Option<&'static str>, Option<&'static str>) {
        let labels = self.with(py, |live| {
            live.look_for_older();
            let Labels { undo, redo } = live.core.labels();
            // There is one, and its name is still being read.
            let unread = live.core.wants_older().then_some("");
            Ok((undo.or(unread), redo))
        });
        labels.unwrap_or_default()
    }

    fn end_step(&self, py: Python<'_>) {
        if let Ok(mut live) = self.live.lock_py_attached(py) {
            live.core.end_step();
        }
    }

    fn replace(
        &self,
        py: Python<'_>,
        part: Part,
        start: WidePlace,
        end: WidePlace,
        text: &Bound<'_, PyString>,
        origin: Source,
        now_ms: u64,
        anchor: WidePlace,
        cursor: WidePlace,
    ) -> PyResult<Outcome> {
        let (part, text) = (part.0, text_in(text)?);
        self.edit(
            py,
            |core| {
                let is_in_one = start.para == end.para;
                is_in_one && is_small_text(text) && is_small_para(core, part, start.para)
            },
            |core| {
                let before = spot(core, part, anchor, cursor)?;
                let document = document_of(core.project(), part)?;
                let (start, end) = (start.find(document)?, end.find(document)?);
                Ok(core.replace_range_from(before, start, end, text, origin.0, now_ms)?)
            },
        )
    }

    fn paste(
        &self,
        py: Python<'_>,
        part: Part,
        start: WidePlace,
        end: WidePlace,
        text: &Bound<'_, PyString>,
        origin: Source,
        now_ms: u64,
        anchor: WidePlace,
        cursor: WidePlace,
    ) -> PyResult<Outcome> {
        let (part, text) = (part.0, text_in(text)?);
        self.edit(
            py,
            |core| {
                let is_in_one = start.para == end.para;
                is_in_one && is_small_text(text) && is_small_para(core, part, start.para)
            },
            |core| {
                let before = spot(core, part, anchor, cursor)?;
                let document = document_of(core.project(), part)?;
                let (start, end) = (start.find(document)?, end.find(document)?);
                Ok(core.paste(before, start, end, text, origin.0, now_ms)?)
            },
        )
    }

    fn move_range(
        &self,
        py: Python<'_>,
        part: Part,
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
                let before = spot(core, part.0, anchor, cursor)?;
                let document = document_of(core.project(), part.0)?;
                let (start, end) = (start.find(document)?, end.find(document)?);
                let to = to.find(document)?;
                Ok(core.move_range(before, start, end, to, now_ms)?)
            },
        )
    }

    fn insert_paras(
        &self,
        py: Python<'_>,
        part: Part,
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
                let before = spot(core, part.0, anchor, cursor)?;
                let document = document_of(core.project(), part.0)?;
                let (start, end) = (start.find(document)?, end.find(document)?);
                Ok(core.insert_paras(before, start, end, paras, origin.0, now_ms)?)
            },
        )
    }

    fn split(
        &self,
        py: Python<'_>,
        part: Part,
        place: WidePlace,
        kind: Kind,
        now_ms: u64,
        anchor: WidePlace,
        cursor: WidePlace,
    ) -> PyResult<Outcome> {
        self.edit(
            py,
            |core| is_small_para(core, part.0, place.para),
            |core| {
                let before = spot(core, part.0, anchor, cursor)?;
                let at = place.find(document_of(core.project(), part.0)?)?;
                Ok(core.split(before, at, kind.0, now_ms)?)
            },
        )
    }

    fn change_kind(
        &self,
        py: Python<'_>,
        part: Part,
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
                let before = spot(core, part.0, anchor, cursor)?;
                Ok(core.change_kind(before, &ids, kind.0, now_ms)?)
            },
        )
    }

    #[pyo3(name = "move")]
    fn move_paras(
        &self,
        py: Python<'_>,
        part: Part,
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
                let before = spot(core, part.0, anchor, cursor)?;
                Ok(core.move_paras(before, &ids, after.map(|id| id.0), now_ms)?)
            },
        )
    }

    fn move_scene(
        &self,
        py: Python<'_>,
        part: Part,
        scene: Id,
        to: Goal,
        now_ms: u64,
        anchor: WidePlace,
        cursor: WidePlace,
    ) -> PyResult<Outcome> {
        self.edit(
            py,
            |core| {
                let document = core.project().document(part.0);
                document.is_none_or(|own| own.paragraphs().len() <= SHORT)
            },
            |core| {
                let before = spot(core, part.0, anchor, cursor)?;
                Ok(core.move_scene(before, scene.0, to.0, now_ms)?)
            },
        )
    }

    fn scene_of(&self, py: Python<'_>, part: Part, para: Id) -> PyResult<Option<String>> {
        let scene = self.read(py, |project, _| {
            let document = document_of(project, part.0)?;
            Ok(scenes::scene_of(document, para.0)?.map(|scene| scene.to_string()))
        });
        scene.map_err(|refused: Refused| refused.raise(py))
    }

    fn can_move_scene(&self, py: Python<'_>, part: Part, scene: Id, to: Goal) -> PyResult<bool> {
        let can = self.read(py, |project, _| {
            let document = document_of(project, part.0)?;
            match scenes::move_scene(document, scene.0, to.0) {
                Err(ecrit_core::Refusal::Nothing) => Ok(false),
                command => Ok(command.map(|_| true)?),
            }
        });
        can.map_err(|refused: Refused| refused.raise(py))
    }

    fn set_field(
        &self,
        py: Python<'_>,
        part: Part,
        name: &Bound<'_, PyString>,
        text: &Bound<'_, PyString>,
        now_ms: u64,
        before: WideSpot,
    ) -> PyResult<Outcome> {
        let change = FieldChange::Set(text_in(text)?.to_owned());
        self.change_field(py, part.0, name, change, now_ms, before)
    }

    fn add_field(
        &self,
        py: Python<'_>,
        part: Part,
        name: &Bound<'_, PyString>,
        text: &Bound<'_, PyString>,
        after: Option<&Bound<'_, PyString>>,
        now_ms: u64,
        before: WideSpot,
    ) -> PyResult<Outcome> {
        let after = after.map(|after| Ok::<_, PyErr>(text_in(after)?.to_owned()));
        let change = FieldChange::Add {
            text: text_in(text)?.to_owned(),
            after: after.transpose()?,
        };
        self.change_field(py, part.0, name, change, now_ms, before)
    }

    fn remove_field(
        &self,
        py: Python<'_>,
        part: Part,
        name: &Bound<'_, PyString>,
        now_ms: u64,
        before: WideSpot,
    ) -> PyResult<Outcome> {
        self.change_field(py, part.0, name, FieldChange::Remove, now_ms, before)
    }

    fn title(&self, py: Python<'_>, part: Part) -> PyResult<String> {
        let title = self.read(py, |project, _| {
            Ok(document_of(project, part.0)?.title().to_owned())
        });
        title.map_err(|refused: Refused| refused.raise(py))
    }

    fn plan<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let plan = self.read(py, |project, _| {
            let plan = project.plan().into_iter();
            plan.map(|own| (own.part(), own.title().to_owned()))
                .collect::<Vec<_>>()
        });
        tuple(py, plan.into_iter(), |(part, title)| {
            (part.to_string(), title).into_pyobject(py)
        })
    }

    fn set_title(
        &self,
        py: Python<'_>,
        part: Part,
        text: &Bound<'_, PyString>,
        origin: Source,
        now_ms: u64,
        before: WideSpot,
    ) -> PyResult<Outcome> {
        let text = text_in(text)?;
        self.edit(
            py,
            |core| text.len() <= SMALL && has_small_fields(core, part.0),
            |core| {
                let before = before.find(core.project())?;
                Ok(core.set_title(before, part.0, text.to_owned(), origin.0, now_ms)?)
            },
        )
    }

    fn add_plan_document(
        &self,
        py: Python<'_>,
        now_ms: u64,
        before: WideSpot,
    ) -> PyResult<Outcome> {
        self.edit(
            py,
            |_| true,
            |core| {
                let before = before.find(core.project())?;
                Ok(core.add_plan_document(before, now_ms)?)
            },
        )
    }

    fn delete_plan_document(
        &self,
        py: Python<'_>,
        part: Part,
        now_ms: u64,
        before: WideSpot,
    ) -> PyResult<Outcome> {
        self.edit(
            py,
            |_| true,
            |core| {
                let before = before.find(core.project())?;
                Ok(core.delete_plan_document(before, part.0, now_ms)?)
            },
        )
    }

    fn add_part(
        &self,
        py: Python<'_>,
        kind: PartKind,
        paras: Vec<GivenPara<'_>>,
        fields: Vec<GivenField<'_>>,
        copied_from: Option<Part>,
        now_ms: u64,
        before: WideSpot,
    ) -> PyResult<Outcome> {
        let (paras, fields) = (paras_in(&paras)?, fields_in(py, &fields)?);
        self.edit(
            py,
            |_| false,
            |core| {
                // This is what cleans the text, and what makes a paragraph if there is none.
                let part = PartId::random();
                let document = match kind.0 {
                    DocumentKind::Draft => Document::new(part, paras),
                    DocumentKind::Plan => Document::new_plan(part, paras),
                };
                let paras = document.paragraphs().iter();
                let command = Command::AddPart {
                    part,
                    kind: kind.0,
                    fields,
                    paras: paras.map(|para| Paragraph::clone(para)).collect(),
                    copied_from: copied_from.map(|from| from.0),
                };
                let before = before.find(core.project())?;
                Ok(core.run(vec![command], Origin::Menu, now_ms, before, before)?)
            },
        )
    }

    fn run(
        &self,
        py: Python<'_>,
        commands: Vec<Given>,
        origin: Source,
        now_ms: u64,
        before: WideSpot,
        after: WideSpot,
    ) -> PyResult<Outcome> {
        self.edit(
            py,
            |_| false,
            |core| {
                let before = before.find(core.project())?;
                let (commands, after) = convert(core.project(), commands, after)?;
                Ok(core.run(commands, origin.0, now_ms, before, after)?)
            },
        )
    }

    fn undo(&self, py: Python<'_>, now_ms: u64) -> PyResult<Outcome> {
        self.go_back_or_on(py, |core| Ok(core.undo(now_ms)?))
    }

    fn redo(&self, py: Python<'_>, now_ms: u64) -> PyResult<Outcome> {
        self.go_back_or_on(py, |core| Ok(core.redo(now_ms)?))
    }
}
