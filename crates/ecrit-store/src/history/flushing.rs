// SPDX-License-Identifier: GPL-3.0-or-later
//! The thread that flushes. A flush can take seconds, and nothing else waits for it.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Instant;

use super::Fault;
use super::folder::Reach;
use super::open::Flusher;
use super::waiting::{At, Life, Shared, State, wait};
use super::writer::said;

/// Puts everything that is written on the disk, now and then and whenever somebody asks.
pub(super) fn run(shared: &Shared) {
    while let Err(panic) = catch_unwind(AssertUnwindSafe(|| work(shared))) {
        // Whatever it had in its hands is gone. The thread that writes gives it another file.
        let mut state = shared.lock();
        state.is_flusher_out = false;
        state.flushing = None;
        let epoch = state.epoch;
        state.add_fault(epoch, Fault::Panicked(said(&*panic)));
        drop(state);
        shared.wake_all();
    }
}

fn work(shared: &Shared) {
    let mut last: Option<Instant> = None;
    while let Some(mut task) = next(shared, last) {
        last = Some(Instant::now());
        let done = flush(&mut task);
        finish(shared, task, done);
    }
}

struct Task {
    flusher: Flusher,
    epoch: u64,
    /// Everything up to here was written before, and is on the disk afterwards.
    at: At,
    reach: Reach,
}

/// Waits until something is to be flushed. `None` when the history is closed.
fn next(shared: &Shared, last: Option<Instant>) -> Option<Task> {
    let mut state = shared.lock();
    loop {
        if state.life == Life::Over {
            return None;
        }
        let left = last.map(|last| shared.pace.flush.saturating_sub(last.elapsed()));
        let left = left.filter(|left| !left.is_zero() && !is_wanted(&state));
        let is_new = !state.flushed.reaches(state.committed) && state.flusher.is_some();
        if is_new && left.is_none() {
            break;
        }
        state = wait(&shared.flush, state, left.filter(|_| is_new));
    }
    let flusher = state.flusher.take()?;
    state.is_flusher_out = true;
    state.flushing = state.ask();
    let task = Task {
        flusher,
        epoch: state.epoch,
        at: state.committed,
        reach: state.reach,
    };
    shared.wake_watcher(state);
    Some(task)
}

/// Somebody waits for something that is written and only has to be flushed.
fn is_wanted(state: &State) -> bool {
    !state.flushed.reaches(state.wanted) && state.committed.reaches(state.wanted)
}

fn flush(task: &mut Task) -> Result<(), Fault> {
    task.flusher.flush()?;
    // What is flushed into a deleted file is gone after a power cut all the same.
    if !task.flusher.is_in_place() {
        return Err(Fault::Gone);
    }
    // Without this only a later loss is noticed less surely.
    let _ = task.flusher.remember(task.reach);
    Ok(())
}

fn finish(shared: &Shared, task: Task, done: Result<(), Fault>) {
    let mut state = shared.lock();
    state.is_flusher_out = false;
    state.flushing = None;
    let is_current = state.epoch == task.epoch;
    let mut old = None;
    let mut is_done = false;
    match done {
        // Another file has taken the place of this one meanwhile.
        _ if !is_current => old = Some(task.flusher),
        Ok(()) => {
            is_done = true;
            state.flusher = Some(task.flusher);
            let notes = (task.at.notes - state.flushed.notes) as usize;
            state.notes.drain(..notes);
            state.flushed = task.at;
        }
        Err(fault) => {
            old = Some(task.flusher);
            state.add_fault(task.epoch, fault);
        }
    }
    drop(state);
    drop(old);
    shared.done.notify_all();
    if is_done {
        shared.let_go(task.at.edit);
    } else {
        shared.work.notify_one();
    }
}
