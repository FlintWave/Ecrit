// SPDX-License-Identifier: GPL-3.0-or-later
//! A disk that does what a test wants. Never part of a build for use.

use std::io;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use ecrit_store::history::folder::Watch;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

static DOES: Mutex<&str> = Mutex::new("works");
static CHANGED: Condvar = Condvar::new();

/// Every history that is opened from now on asks before it does something with the disk.
pub fn watch() -> Watch {
    Arc::new(|_| {
        let does = DOES.lock().unwrap_or_else(PoisonError::into_inner);
        let does = CHANGED.wait_while(does, |does| *does == "hangs");
        let does = *does.unwrap_or_else(PoisonError::into_inner);
        match does {
            "is slow" => std::thread::sleep(Duration::from_millis(50)),
            "is full" => return Err(io::ErrorKind::StorageFull.into()),
            // Once, and nobody else waits for it.
            "makes a mistake" => {
                *DOES.lock().unwrap_or_else(PoisonError::into_inner) = "works";
                panic!("a test asked for this");
            }
            _ => {}
        }
        Ok(())
    })
}

/// Has every disk work, hang, be slow or be full from now on, or has Écrit make a mistake at the next use of one.
#[pyfunction]
pub fn disk_for_test(does: &str) -> PyResult<()> {
    let known = ["works", "hangs", "is slow", "is full", "makes a mistake"];
    let does = known.into_iter().find(|known| *known == does);
    let does = does.ok_or_else(|| PyValueError::new_err("A disk does no such thing."))?;
    *DOES.lock().unwrap_or_else(PoisonError::into_inner) = does;
    CHANGED.notify_all();
    Ok(())
}
