// SPDX-License-Identifier: GPL-3.0-or-later
//! The history of a project, for Python. The edits do not come through here: a project hands them over by
//! itself.

use std::path::PathBuf;
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use ecrit_core::{PartId, Session as Core};
use ecrit_store::history::Fault;
use ecrit_store::history::folder::{Folder, Said};
use ecrit_store::history::format::pack_frame;
use ecrit_store::history::keeper::{self, Chore, Keeper, Keeping, Pace, Resumed};
use ecrit_store::history::open::{Erasing, Findings};
use ecrit_store::history::rows::{FileState, KnownFile as Row};
use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyTuple};

use crate::convert::Part;
use crate::fountain::FountainSource;

pyo3::create_exception!(
    ecrit._core,
    HistoryFault,
    PyRuntimeError,
    "The history could not do what was asked. `reason` says why in one word."
);

/// One word for the app, and plain words for the writer.
fn words(fault: &Fault) -> (&'static str, &'static str) {
    match fault {
        Fault::InUse => ("in_use", "Another program has this history open."),
        Fault::StillClosing => ("still_closing", "This history is still being closed."),
        Fault::Newer(_) => (
            "newer",
            "This history was written by a newer version of Écrit.",
        ),
        Fault::Damaged(_) => ("damaged", "Something in the history was damaged."),
        Fault::Full => ("full", "The disk is full."),
        Fault::Disk(_) => ("disk", "The disk refused to store something."),
        Fault::NoAnswer | Fault::Interrupted => ("no_answer", "The disk does not answer."),
        Fault::Gone => ("gone", "The file of the history was deleted or moved."),
        Fault::Misuse(what) => ("misuse", what),
        Fault::Panicked(_) => ("mistake", "Écrit made a mistake while keeping the history."),
    }
}

/// The exception for a fault. What the disk or the system said is attached as the cause.
pub fn raise(py: Python<'_>, fault: &Fault) -> PyErr {
    let (reason, message) = words(fault);
    let error = HistoryFault::new_err(message);
    let said = fault.to_string();
    if said != message {
        error.set_cause(py, Some(PyRuntimeError::new_err(said)));
    }
    match error.value(py).setattr("reason", reason) {
        Ok(()) => error,
        Err(other) => other,
    }
}

/// Whether Python is still there to be called, and how many calls are going on.
struct Gate {
    is_closed: bool,
    calls: usize,
}

static GATE: Mutex<Gate> = Mutex::new(Gate {
    is_closed: false,
    calls: 0,
});
static CALLED: Condvar = Condvar::new();

/// Runs when Python ends, while everything in it still works. A thread that asks for Python's lock later
/// would never come back, or take the app down with it. So there are no more calls from here on, and one
/// that is going on may finish.
#[pyfunction]
fn close_gate(py: Python<'_>) {
    py.detach(|| {
        let mut gate = GATE.lock().unwrap_or_else(PoisonError::into_inner);
        gate.is_closed = true;
        let waited = CALLED.wait_timeout_while(gate, Duration::from_secs(2), |gate| gate.calls > 0);
        drop(waited);
    });
}

pub fn close_gate_at_exit(module: &Bound<'_, PyModule>) -> PyResult<()> {
    let function = wrap_pyfunction!(close_gate, module)?;
    let atexit = module.py().import("atexit")?;
    atexit.call_method1("register", (function,))?;
    Ok(())
}

/// Calls Python from a thread that is not one of its own.
fn call(look_again: &Py<PyAny>) {
    {
        let mut gate = GATE.lock().unwrap_or_else(PoisonError::into_inner);
        if gate.is_closed {
            return;
        }
        gate.calls += 1;
    }
    Python::try_attach(|py| {
        if let Err(error) = look_again.call0(py) {
            error.write_unraisable(py, Some(look_again.bind(py)));
        }
    });
    GATE.lock().unwrap_or_else(PoisonError::into_inner).calls -= 1;
    CALLED.notify_all();
}

/// How the history stands at a moment.
#[pyclass(frozen, get_all, module = "ecrit._core")]
pub struct Standing {
    keeping: &'static str,
    reason: Option<&'static str>,
    message: Option<&'static str>,
    handed_over: u64,
    committed: u64,
    flushed: u64,
    troubles: u64,
    last_trouble: Option<&'static str>,
    mistake: Option<String>,
    is_reading_older: bool,
}

/// What was found when the history was opened, and since.
#[pyclass(frozen, module = "ecrit._core")]
pub struct Found {
    #[pyo3(get)]
    is_new: bool,
    #[pyo3(get)]
    has_crashed: bool,
    #[pyo3(get)]
    older: Py<PyTuple>,
    #[pyo3(get)]
    missing: Py<PyTuple>,
    #[pyo3(get)]
    left: Py<PyTuple>,
    /// All of it, to know what was shown when this comes back.
    findings: Findings,
}

#[pymethods]
impl Found {
    #[getter]
    fn damaged(&self) -> Option<&str> {
        self.findings.damaged.as_deref()
    }

    #[getter]
    fn lost(&self) -> u64 {
        self.findings.lost.count()
    }

    #[getter]
    fn lost_files(&self) -> u64 {
        self.findings.lost_files.count()
    }

    #[getter]
    fn lost_copies(&self) -> u64 {
        self.findings.lost_copies.count()
    }

    #[getter]
    fn is_end_unknown(&self) -> bool {
        self.findings.is_mark_lost
    }

    #[getter]
    fn erasing(&self) -> Option<&'static str> {
        self.findings.erasing.map(|erasing| match erasing {
            Erasing::Finished => "finished",
            Erasing::NotDone => "not_done",
        })
    }

    #[getter]
    fn unfinished(&self) -> Option<&'static str> {
        self.findings
            .unfinished
            .as_ref()
            .map(|fault| words(fault).1)
    }
}

/// A script file that the history knows.
#[pyclass(frozen, get_all, module = "ecrit._core")]
pub struct KnownFile {
    part: Option<String>,
    sha256: Py<PyBytes>,
    size: u64,
    at_ms: i64,
    state: &'static str,
}

fn name_of(state: FileState) -> &'static str {
    match state {
        FileState::Started => "started",
        FileState::Finished => "finished",
        FileState::Read => "read",
        FileState::Combined => "combined",
    }
}

/// How many edits there are in a folder with a history, as far as it says without being opened. `None` if it does
/// not say.
#[pyfunction]
pub fn edits_on_disk(py: Python<'_>, folder: PathBuf) -> Option<u64> {
    match py.detach(|| Folder::new(&folder).read_mark()) {
        Ok(Said::Flushed(_, reach)) => Some(reach.edit),
        Ok(Said::Nothing | Said::Unreadable) | Err(_) => None,
    }
}

/// The history of a project.
#[pyclass(frozen, module = "ecrit._core")]
pub struct History {
    keeper: Keeper,
}

fn limit(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

impl History {
    /// Keeps a new session from its first edit on.
    pub fn begin(&self, py: Python<'_>, core: &Core) -> PyResult<keeper::Session> {
        let begun = py.detach(|| self.keeper.begin(core));
        begun.map_err(|fault| raise(py, &fault))
    }

    pub fn resume(
        &self,
        py: Python<'_>,
        draft: Option<PartId>,
        limit_ms: u64,
    ) -> PyResult<Option<Resumed>> {
        let resumed = py.detach(|| self.keeper.resume(draft, limit(limit_ms)));
        resumed.map_err(|fault| raise(py, &fault))
    }
}

#[pymethods]
impl History {
    #[new]
    #[pyo3(signature = (folder, look_again = None, limit_ms = 10_000))]
    fn new(
        py: Python<'_>,
        folder: PathBuf,
        look_again: Option<Py<PyAny>>,
        limit_ms: u64,
    ) -> PyResult<Self> {
        let look_again = move || look_again.iter().for_each(call);
        #[cfg(not(feature = "test-disk"))]
        let folder = Folder::new(&folder);
        #[cfg(feature = "test-disk")]
        let folder = Folder::watched(&folder, crate::test_disk::watch());
        let app = ecrit_core::version();
        let pace = Pace {
            closing: limit(limit_ms),
            ..Pace::default()
        };
        let opened = py.detach(|| Keeper::open(&folder, app, pace, look_again));
        match opened {
            Ok(keeper) => Ok(Self { keeper }),
            Err(fault) => Err(raise(py, &fault)),
        }
    }

    fn standing(&self) -> Standing {
        let now = self.keeper.standing();
        let (keeping, why) = match &now.keeping {
            Keeping::Kept => ("kept", None),
            Keeping::Behind => ("behind", None),
            Keeping::NotKept(fault) => ("not_kept", Some(words(fault))),
        };
        Standing {
            keeping,
            reason: why.map(|(reason, _)| reason),
            message: why.map(|(_, message)| message),
            handed_over: now.handed_over,
            committed: now.committed,
            flushed: now.flushed,
            troubles: now.troubles,
            last_trouble: now.last_trouble.map(|fault| words(&fault).1),
            mistake: now.mistake.map(|fault| fault.to_string()),
            is_reading_older: now.is_reading_older,
        }
    }

    fn found(&self, py: Python<'_>) -> PyResult<Found> {
        let found = self.keeper.found();
        let findings = found.findings;
        let left: Vec<_> = findings.left.iter().map(|path| path.as_os_str()).collect();
        let older = findings.older.iter().map(PartId::to_string);
        let missing = findings.missing.iter().map(PartId::to_string);
        Ok(Found {
            is_new: found.is_new,
            has_crashed: found.has_crashed,
            older: PyTuple::new(py, older.collect::<Vec<_>>())?.unbind(),
            missing: PyTuple::new(py, missing.collect::<Vec<_>>())?.unbind(),
            left: PyTuple::new(py, left)?.unbind(),
            findings,
        })
    }

    /// The program calls this when the message is on the screen.
    fn acknowledge(&self, py: Python<'_>, found: &Found) -> PyResult<()> {
        let acknowledged = py.detach(|| self.keeper.acknowledge(&found.findings));
        acknowledged.map_err(|fault| raise(py, &fault))
    }

    /// Remembers a script file that was read, as it was then.
    fn add_read_file(
        &self,
        py: Python<'_>,
        draft: Part,
        sha256: [u8; 32],
        size: u64,
        source: &FountainSource,
    ) -> PyResult<()> {
        let added = py.detach(|| {
            let frame = pack_frame(&source.source.frame());
            let frame = frame.map_err(|unreadable| Fault::Damaged(unreadable.to_string()))?;
            let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
            self.keeper.add_file(Row {
                part: Some(draft.0),
                sha256,
                size,
                at_ms: since.unwrap_or_default().as_millis() as i64,
                state: FileState::Read,
                after: self.keeper.standing().handed_over,
                saves: "{}".to_owned(),
                script: None,
                frame: Some(frame),
            })
        });
        added.map(drop).map_err(|fault| raise(py, &fault))
    }

    /// The script file that was read or written last.
    #[pyo3(signature = (limit_ms = 10_000))]
    fn last_file(&self, py: Python<'_>, limit_ms: u64) -> PyResult<Option<KnownFile>> {
        let asked = py.detach(|| {
            let last = self.keeper.ask(limit(limit_ms), |history| {
                let database = history.database();
                database.file(database.newest_file())
            });
            last.and_then(|last| last)
        });
        let last = asked.map_err(|fault| raise(py, &fault))?;
        Ok(last.map(|file| KnownFile {
            part: file.part.map(|part| part.to_string()),
            sha256: PyBytes::new(py, &file.sha256).unbind(),
            size: file.size,
            at_ms: file.at_ms,
            state: name_of(file.state),
        }))
    }

    #[pyo3(signature = (limit_ms = 10_000))]
    fn flush(&self, py: Python<'_>, limit_ms: u64) -> PyResult<u64> {
        let flushed = py.detach(|| self.keeper.flush(limit(limit_ms)));
        flushed.map_err(|fault| raise(py, &fault))
    }

    #[pyo3(signature = (limit_ms = 10_000))]
    fn close<'py>(&self, py: Python<'py>, limit_ms: u64) -> PyResult<Bound<'py, PyTuple>> {
        let closed = py.detach(|| self.keeper.close(limit(limit_ms)));
        let left = closed.map_err(|fault| raise(py, &fault))?;
        let names = left.into_iter().map(|chore| match chore {
            Chore::EndSessions => "end_sessions",
            Chore::Pack => "pack",
            Chore::SecondCopy => "second_copy",
            Chore::CloseFile => "close_file",
        });
        PyTuple::new(py, names.collect::<Vec<_>>())
    }

    /// The program ends although the history could not be closed.
    fn leave(&self, py: Python<'_>) {
        py.detach(|| self.keeper.leave());
    }
}
