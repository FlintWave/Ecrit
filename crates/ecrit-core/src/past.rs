// SPDX-License-Identifier: GPL-3.0-or-later
//! A stretch of the history that is read back: a full copy of the script and the edits that followed it.

use std::sync::Arc;

use crate::command::{Origin, Record};
use crate::document::{Document, ROW};
use crate::steps::{Misfit, Steps};

/// One edit goes over the script this often at most, counted as [`Document::work`] does. The most that a
/// session makes is to take back a step of typing: 200 changes, and each moves what comes after it. An edit
/// from somebody else could keep the computer busy for days.
const MOST_PASSES: u64 = 2_000;
/// So much work is never too much, however short the script is. The window would have stood still for some
/// seconds when the edit was made.
const MOST_WORK: u64 = 64_000_000_000;

/// How much work it is to go through a script once.
fn size(document: &Document) -> u64 {
    let rows = document.paragraphs().iter();
    let rows = rows.map(|para| (ROW + para.text.len()) as u64);
    rows.sum::<u64>() + document.fields().size() as u64
}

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
        self.add_within(record, MOST_WORK)
    }

    fn add_within(&mut self, record: Record, most_work: u64) -> Result<(), Misfit> {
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
        let begun = self.document.work();
        let mut most = most_work;
        let reverse = self.document.apply_each(&record.commands, |document, _| {
            let work = document.work() - begun;
            if work > most {
                most = most_work.max(MOST_PASSES * size(document));
            }
            (work <= most).then_some(()).ok_or(Misfit::TooMuch)
        })?;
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
        if older.document.part() != self.document.part() || older.document.version() != self.start()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Command, ParaId, ParaKind, Paragraph, PartId, Place, RECORD_FORMAT, Selection, SessionId,
        StepId,
    };

    /// An edit that puts a letter in and takes it out again, so many times.
    fn back_and_forth(document: &Document, times: usize) -> Record {
        let para = document.paragraphs()[0].id;
        let (draft, at) = (document.part(), Place { para, at: 0 });
        let session = SessionId::from_u128(3);
        let commands = (0..times).flat_map(|_| {
            let insert = Command::InsertText {
                part: draft,
                at,
                text: "a".to_owned(),
            };
            let take_out = Command::DeleteText {
                part: draft,
                para,
                start: 0,
                end: 1,
            };
            [insert, take_out]
        });
        Record {
            format: RECORD_FORMAT,
            session,
            seq: 0,
            base: document.version(),
            origin: Origin::Menu,
            now_ms: 0,
            step: Some(StepId { session, number: 0 }),
            before: Selection::cursor(at),
            after: Selection::cursor(at),
            commands: commands.collect(),
        }
    }

    #[test]
    fn an_edit_that_goes_over_the_script_for_ever_is_refused() {
        let para = Paragraph {
            id: ParaId::from_u128(1),
            kind: ParaKind::Action,
            text: "Fog. ".repeat(100),
        };
        let script = Document::new(PartId::from_u128(2), vec![para]);
        // Each time all of the text is moved twice.
        for (times, most_work, fits) in [
            (900, 0, true),
            (1_100, 0, false),
            (1_100, 1_200_000, true),
            (1_300, 1_200_000, false),
        ] {
            let mut past = Past::new(script.clone(), true);
            let added = past.add_within(back_and_forth(&script, times), most_work);
            let expected = if fits { Ok(()) } else { Err(Misfit::TooMuch) };
            assert_eq!(added, expected, "{times} times");
            assert_eq!(past.document(), &script);
            let version = if fits { 2 * times as u64 } else { 0 };
            assert_eq!(past.document().version(), version);
        }
    }
}
