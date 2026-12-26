// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the core has failed. What a panic says is left out, because Rust quotes the text that it
//! could not deal with, and that can be the words of the writer.

use std::io::{Write, stderr};
use std::panic::{Location, set_hook};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

/// More than these have the same cause.
const MOST: usize = 20;
/// What is left of the path of a source file. Before that comes a folder of whoever built it.
const PARTS: usize = 5;

static FAILURES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// From now on a panic says only where it was, also on standard error.
pub fn begin() {
    set_hook(Box::new(|panic| {
        let place = panic.location().map_or_else(String::new, name);
        // Not with `eprintln!`, which panics itself if there is no standard error.
        let _ = writeln!(stderr(), "The core of Écrit has failed at {place}");
        let mut failures = FAILURES.lock().unwrap_or_else(PoisonError::into_inner);
        if failures.len() < MOST {
            failures.push(place);
        }
    }));
}

/// Where it has failed since somebody last asked.
pub fn take() -> Vec<String> {
    std::mem::take(&mut *FAILURES.lock().unwrap_or_else(PoisonError::into_inner))
}

fn name(place: &Location<'_>) -> String {
    let parts: Vec<_> = Path::new(place.file()).iter().collect();
    let last = &parts[parts.len().saturating_sub(PARTS)..];
    let file: Vec<_> = last.iter().map(|part| part.to_string_lossy()).collect();
    format!("{}:{}", file.join("/"), place.line())
}
