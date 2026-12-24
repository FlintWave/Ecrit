// SPDX-License-Identifier: GPL-3.0-or-later
//! Lets a test stop the core in the middle of an edit. Never part of a build for use.

use std::cell::Cell;

thread_local! {
    static LEFT: Cell<usize> = const { Cell::new(0) };
}

/// The next edit on this thread panics when this many commands have changed the script.
pub fn after(commands: usize) {
    LEFT.set(commands);
}

/// Called when a command has changed the script and before that counts as done.
pub(crate) fn count() {
    let left = LEFT.get();
    LEFT.set(left.saturating_sub(1));
    assert!(left != 1, "a test asked for this");
}
