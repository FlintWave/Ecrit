// SPDX-License-Identifier: GPL-3.0-or-later
//! A stretch of the history that is read back: a full copy of the project and the edits that followed it.

use std::sync::Arc;

use crate::command::{Command, Origin, Record, Refusal};
use crate::document::Document;
use crate::ids::PartId;
use crate::project::{Project, Unfit};
use crate::steps::{Edit, Misfit, Side, Steps};

/// The project as a stretch of its history left it, with the undo steps of that stretch.
///
/// The edits are added one after another, and each is checked. That takes a while for long stretches, so
/// it is done away from the live session, which then takes over the result.
#[derive(Clone, Debug)]
pub struct Past {
    project: Project,
    /// The draft that will be open.
    open: PartId,
    steps: Steps,
    /// Records of an edit of several parts whose last one has not come yet. They have done nothing so far.
    waiting: Vec<Arc<Record>>,
}

impl Past {
    /// Starts from a full copy of one script. `is_first` means that nothing comes before it, or nothing that can
    /// still be had.
    pub fn new(copy: Document, is_first: bool) -> Self {
        let open = copy.part();
        Self::starting(Project::of(copy), open, is_first)
    }

    /// The same for a whole project. `open` is the draft that will be open when a session goes on from here. It
    /// decides how much of the history that needs.
    pub fn of_project(copy: Project, open: PartId, is_first: bool) -> Result<Self, Refusal> {
        copy.check_draft(open)?;
        Ok(Self::starting(copy, open, is_first))
    }

    fn starting(project: Project, open: PartId, is_first: bool) -> Self {
        Self {
            steps: Steps::new(project.versions(), is_first),
            project,
            open,
            waiting: vec![],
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

    /// Adds the next record, or refuses it and stays as it was. An edit of several parts happens when its last
    /// record is added.
    pub fn add(&mut self, record: Record) -> Result<(), Misfit> {
        self.check_record(&record)?;
        let (is_last, record) = (record.rest == 0, Arc::new(record));
        if is_last && self.waiting.is_empty() {
            return self.add_edit(&[record]);
        }
        self.waiting.push(record);
        if !is_last {
            return Ok(());
        }
        let mut whole = std::mem::take(&mut self.waiting);
        let added = self.add_edit(&whole);
        if added.is_err() {
            whole.pop();
            self.waiting = whole;
        }
        added
    }

    /// Checks what can be told from the record alone and the ones that wait.
    fn check_record(&self, record: &Record) -> Result<(), Misfit> {
        let part = record.part().ok_or(Misfit::Empty)?;
        if record.commands.iter().any(|command| command.part() != part) {
            return Err(Misfit::Torn);
        }
        if let Some(last) = self.waiting.last() {
            let goes_on = record.session == last.session
                && Some(record.seq) == last.seq.checked_add(1)
                && record.rest == last.rest - 1
                && (record.origin, record.now_ms, record.step)
                    == (last.origin, last.now_ms, last.step)
                && (record.open, record.before, record.after)
                    == (last.open, last.before, last.after)
                && self.waiting.iter().all(|other| other.part() != Some(part));
            if !goes_on {
                return Err(Misfit::Torn);
            }
        }
        let is_new = matches!(record.commands[0], Command::AddPart { .. });
        let version = self.project.version_of(part);
        if version.is_none() && !is_new {
            return Err(Refusal::UnknownPart.into());
        }
        if record.base != version.unwrap_or_default() {
            return Err(Misfit::Version);
        }
        Ok(())
    }

    fn add_edit(&mut self, records: &[Arc<Record>]) -> Result<(), Misfit> {
        let commands = || records.iter().flat_map(|record| &record.commands);
        let touched = self.project.touched(commands());
        let first = &records[0];
        // What belongs to no step may change any number of drafts.
        let touched = match first.step {
            Some(_) => touched?,
            None => touched.unwrap_or_default(),
        };
        if first.step.is_some() && commands().any(Command::is_no_step) {
            return Err(Misfit::Step);
        }
        if first.open != self.open {
            self.project.check_draft(first.open)?;
        }
        let edit = Edit { records, touched };
        let side = match first.origin {
            Origin::Undo => Some(Side::Done),
            Origin::Redo => Some(Side::Undone),
            _ => None,
        };
        if side.is_some_and(|side| !self.steps.can_replay(side, edit)) {
            return Err(Misfit::Step);
        }
        let last = self.steps.just_written();
        let joins = side.is_none() && last.is_some_and(|step| first.step == Some(step.id()));
        if joins && !last.is_some_and(|step| step.is_joined_by(first)) {
            return Err(Misfit::Step);
        }
        let (before, after) = (first.before, first.after);
        let applied = if side.is_some() {
            self.project
                .replay(commands(), touched, before, after, |_| {})
        } else {
            self.project.edit(commands(), before, after, |_| {})
        };
        let reverse = match applied {
            Ok(reverse) => reverse,
            Err(Unfit::Selection(_)) => return Err(Misfit::Selection),
            Err(Unfit::Refused(refusal)) => return Err(refusal.into()),
        };
        match side {
            Some(side) => self.steps.replayed(side, edit, reverse),
            None => self.steps.wrote(edit, reverse, joins),
        }
        Ok(())
    }

    /// How many records at the end belong to an edit whose last one never came. Nothing of it has happened, so a
    /// history that ends like this has to be cut off before them.
    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }

    /// Forgets the records of an edit whose last one will not come.
    pub fn drop_waiting(&mut self) {
        self.waiting.clear();
    }

    /// The project at the end of the stretch.
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// The script that will be open, at the end of the stretch.
    pub fn document(&self) -> &Document {
        let document = self.project.document(self.open);
        document.expect("no part is ever taken out of a project")
    }

    /// The version of that script it starts from.
    pub fn start(&self) -> u64 {
        self.start_of(self.open)
    }

    /// The version of any part it starts from, which is 0 for one that was added since.
    pub fn start_of(&self, part: PartId) -> u64 {
        self.steps.start().get(&part).copied().unwrap_or_default()
    }

    /// Asks for older steps when fewer edits than this are left for undo, in place of
    /// [`NEAR_THE_OLDEST`](crate::NEAR_THE_OLDEST).
    pub fn set_near(&mut self, edits: usize) {
        self.steps.set_near(edits);
    }

    /// Another draft will be open. The one that was open last may have been added after the copy was made.
    pub fn open_draft(&mut self, part: PartId) -> Result<(), Refusal> {
        self.project.check_draft(part)?;
        self.open = part;
        Ok(())
    }

    /// Whether a session can go on from here as if it had never been closed. Otherwise the stretch before
    /// this one is needed too.
    pub fn is_settled(&self) -> bool {
        !self.steps.wants_older(self.open)
    }

    /// Adds the stretch that ends where this one starts. If it does not fit, nothing changes.
    pub fn put_before(&mut self, older: Self) -> Result<(), Misfit> {
        older.check_ends_at(self.project.part(), &self.steps)?;
        self.steps.put_before(older.steps)
    }

    /// Whether the history after this stretch goes on with these steps.
    fn check_ends_at(&self, project: PartId, steps: &Steps) -> Result<(), Misfit> {
        let fits = self.project.part() == project
            && self.waiting.is_empty()
            && self.project.versions() == *steps.start();
        fits.then_some(()).ok_or(Misfit::Version)
    }

    /// Makes do with what is known, because nothing before it can be had any more.
    pub fn set_first(&mut self) {
        self.steps.set_first();
    }

    pub(crate) fn into_parts(self) -> (Project, PartId, Steps) {
        (self.project, self.open, self.steps)
    }

    /// The steps, if they end where these begin.
    pub(crate) fn steps_before(self, project: PartId, steps: &Steps) -> Result<Steps, Misfit> {
        self.check_ends_at(project, steps)?;
        Ok(self.steps)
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
            rest: 0,
            base: document.version(),
            origin: Origin::Menu,
            now_ms: 0,
            step: Some(StepId { session, number: 0 }),
            open: draft,
            before: Selection::cursor(at).within(draft),
            after: Selection::cursor(at).within(draft),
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
            past.project.set_most(2_000, most_work);
            let added = past.add(back_and_forth(&script, times));
            let expected = if fits { Ok(()) } else { Err(Misfit::TooMuch) };
            assert_eq!(added, expected, "{times} times");
            assert_eq!(past.document(), &script);
            let version = if fits { 2 * times as u64 } else { 0 };
            assert_eq!(past.document().version(), version);
        }
        // One that is taken in without its step may be an undo, which may be twice as much.
        for (times, fits) in [(1_900, true), (2_100, false)] {
            let mut project = Project::of(script.clone());
            project.set_most(2_000, 0);
            let taken = project.take_in(&[Arc::new(back_and_forth(&script, times))]);
            let expected = if fits {
                Ok(2 * times)
            } else {
                Err(Misfit::TooMuch)
            };
            assert_eq!(taken.map(|back| back.len()), expected, "{times} times");
            assert_eq!(project.document(script.part()), Some(&script));
        }
    }
}
