// SPDX-License-Identifier: GPL-3.0-or-later
//! The history of a project, for Python. The edits do not come through here: a session hands them over by
//! itself.

use std::path::PathBuf;
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

use ecrit_core::{DraftId, Session as Core};
use ecrit_store::history::Fault;
use ecrit_store::history::folder::Folder;
use ecrit_store::history::keeper::{self, Chore, Keeper, Keeping, Pace, Resumed};
use ecrit_store::history::open::Findings;
use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use pyo3::types::PyTuple;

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
        Fault::Newer(_) => (
            "newer",
            "This history was written by a newer version of Écrit.",
        ),
        Fault::Damaged(_) => ("damaged", "Something in the history was damaged."),
        Fault::Full => ("full", "The disk is full."),
        Fault::Disk(_) => ("disk", "The disk refused to store something."),
        Fault::NoAnswer | Fault::Interrupted => ("no_answer", "The disk does not answer."),
        Fault::Gone => ("gone", "The file of the history was deleted or moved."),
        Fault::TooMany => (
            "too_many",
            "The disk was away for so long that the oldest edits had to make room.",
        ),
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
}

/// What was found when the history was opened, and since.
#[pyclass(frozen, module = "ecrit._core")]
pub struct Found {
    #[pyo3(get)]
    is_new: bool,
    #[pyo3(get)]
    has_crashed: bool,
    #[pyo3(get)]
    missing: u64,
    #[pyo3(get)]
    missing_files: u64,
    #[pyo3(get)]
    missing_copies: u64,
    #[pyo3(get)]
    is_end_unknown: bool,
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
        draft: DraftId,
        limit_ms: u64,
    ) -> PyResult<Option<Resumed>> {
        let resumed = py.detach(|| self.keeper.resume(draft, limit(limit_ms)));
        resumed.map_err(|fault| raise(py, &fault))
    }
}

#[pymethods]
impl History {
    #[new]
    #[pyo3(signature = (folder, look_again = None, project = ""))]
    fn new(
        py: Python<'_>,
        folder: PathBuf,
        look_again: Option<Py<PyAny>>,
        project: &str,
    ) -> PyResult<Self> {
        let look_again = move || look_again.iter().for_each(call);
        #[cfg(not(feature = "test-disk"))]
        let folder = Folder::new(&folder);
        #[cfg(feature = "test-disk")]
        let folder = Folder::watched(&folder, crate::test_disk::watch());
        let app = ecrit_core::version();
        let opened = py.detach(|| Keeper::open(&folder, project, app, Pace::default(), look_again));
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
        }
    }

    fn found(&self, py: Python<'_>) -> PyResult<Found> {
        let found = self.keeper.found();
        let findings = found.findings;
        let left = findings.left.iter().map(|path| path.as_os_str());
        Ok(Found {
            is_new: found.is_new,
            has_crashed: found.has_crashed,
            missing: findings.lost.count(),
            missing_files: findings.lost_files.count(),
            missing_copies: findings.lost_copies.count(),
            is_end_unknown: findings.is_mark_lost,
            left: PyTuple::new(py, left)?.unbind(),
            findings,
        })
    }

    /// Nobody calls this yet. The program does when the message is on the screen: see task 3.5 of the change
    /// `project-backbone`.
    fn acknowledge(&self, py: Python<'_>, found: &Found) -> PyResult<()> {
        let acknowledged = py.detach(|| self.keeper.acknowledge(&found.findings));
        acknowledged.map_err(|fault| raise(py, &fault))
    }

    #[pyo3(signature = (limit_ms = 10_000))]
    fn drafts(&self, py: Python<'_>, limit_ms: u64) -> PyResult<Vec<String>> {
        let asked = py.detach(|| {
            let drafts = self
                .keeper
                .ask(limit(limit_ms), |history| history.database().drafts());
            drafts.and_then(|drafts| drafts)
        });
        let drafts = asked.map_err(|fault| raise(py, &fault))?;
        Ok(drafts.iter().map(DraftId::to_string).collect())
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
}
