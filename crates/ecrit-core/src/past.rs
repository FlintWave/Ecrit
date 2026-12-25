// SPDX-License-Identifier: GPL-3.0-or-later
//! A stretch of the history that is read back: a full copy of the script and the edits that followed it.

use std::sync::Arc;

use crate::command::{Origin, Record};
use crate::document::Document;
use crate::steps::{Misfit, Steps};

/// The script as a stretch of its history left it, with the undo steps of that stretch.
///
/// The edits are added one after another, and each is checked. That takes a while for long stretches, so
/// it is done away from the live session, which then takes over the result.
#[derive(Clone, Debug)]
pub struct Past {
    document: Document,
    steps: Steps,
}

impl Past {
    /// Starts from a full copy. `is_first` means that nothing comes before it, or nothing that can still
    /// be had.
    pub fn new(copy: Document, is_first: bool) -> Self {
        Self {
            steps: Steps::new(copy.version(), is_first),
            document: copy,
        }
    }

    /// Goes through a copy and the edits after it. An edit that does not fit is refused with its place
    /// among them, counted from 0.
    pub fn read(
        copy: Document,
        is_first: bool,
        records: impl IntoIterator<Item = Record>,
    ) -> Result<Self, (usize, Misfit)> {
        let mut past = Self::new(copy, is_first);
        for (n, record) in records.into_iter().enumerate() {
            past.add(record).map_err(|misfit| (n, misfit))?;
        }
        Ok(past)
    }

    /// Adds the next edit, or refuses it and stays as it was.
    pub fn add(&mut self, record: Record) -> Result<(), Misfit> {
        if record.base != self.document.version() {
            return Err(Misfit::Version);
        }
        if record.commands.is_empty() {
            return Err(Misfit::Empty);
        }
        let is_replay = matches!(record.origin, Origin::Undo | Origin::Redo);
        if is_replay && !self.steps.can_replay(&record) {
            return Err(Misfit::Step);
        }
        let selects = |document: &Document, selection: crate::Selection| {
            document.check(selection.anchor).is_ok() && document.check(selection.cursor).is_ok()
        };
        if !selects(&self.document, record.before) {
            return Err(Misfit::Selection);
        }
        let applied = self.document.apply_all(&record.commands);
        let (_, reverse) = applied.map_err(Misfit::Refused)?;
        if !selects(&self.document, record.after) {
            self.document.roll_back(&reverse, record.base);
            return Err(Misfit::Selection);
        }
        let joins = self.steps.is_joined_by(&record);
        let record = Arc::new(record);
        if is_replay {
            self.steps.replayed(record, reverse);
        } else {
            self.steps.wrote(record, reverse, joins);
        }
        Ok(())
    }

    /// The script at the end of the stretch.
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// The version of the script it starts from.
    pub fn start(&self) -> u64 {
        self.steps.start()
    }

    /// Asks for older steps when fewer edits than this are left for undo, in place of
    /// [`NEAR_THE_OLDEST`](crate::NEAR_THE_OLDEST).
    pub fn set_near(&mut self, edits: usize) {
        self.steps.set_near(edits);
    }

    /// Whether a session can go on from here as if it had never been closed. Otherwise the stretch before
    /// this one is needed too.
    pub fn is_settled(&self) -> bool {
        self.steps.is_settled()
    }

    /// Adds the stretch that ends where this one starts. If it does not fit, nothing changes.
    pub fn put_before(&mut self, older: Self) -> Result<(), Misfit> {
        if older.document.draft() != self.document.draft()
            || older.document.version() != self.start()
        {
            return Err(Misfit::Version);
        }
        self.steps.put_before(older.steps)
    }

    /// Makes do with what is known, because nothing before it can be had any more.
    pub fn set_first(&mut self) {
        self.steps.set_first();
    }

    pub(crate) fn into_parts(self) -> (Document, Steps) {
        (self.document, self.steps)
    }
}
