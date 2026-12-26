// SPDX-License-Identifier: GPL-3.0-or-later
//! One sitting at one project: its parts, the undo steps and the record of every edit.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::command::{Command, Origin, Record, Refusal};
use crate::document::Document;
use crate::edit;
use crate::fields::FieldChange;
use crate::fountain;
use crate::ids::{ParaId, PartId, SessionId};
use crate::notice::PartNotice;
use crate::paragraph::{ParaKind, Paragraph, Place, Selection, Spot};
use crate::past::Past;
use crate::project::{Project, Touched, Unfit};
use crate::scenes::{self, To};
use crate::snapshot::Snapshot;
use crate::steps::{Misfit, Step, Steps};
use crate::text::{clean_lines, length};
use crate::undo::{Change, Labels, Replay, UndoLog, UndoProvider, ends_sentence};

/// What an edit did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The version of the open draft now. It goes up by one with every notice about it, so the last of those has
    /// this number and the ones before it count down from there. So it is for every other part.
    pub version: u64,
    pub notices: Vec<PartNotice>,
    /// Where the cursor belongs now, and in which document. Both ends exist there. `None` means that it stays where
    /// it is, because undo or redo was here for a step whose own place is in a draft that is not open, or is gone.
    pub selection: Option<Spot>,
    /// The name of the step that was undone or redone. `None` for any other edit.
    pub label: Option<String>,
}

/// The only way into a live project. An edit is applied whole and recorded, or refused with a reason
/// and nothing changes.
///
/// One draft is open. It decides which steps undo and redo reach: those in this draft, in the plan and in the
/// project itself.
#[derive(Debug)]
pub struct Session {
    id: SessionId,
    project: Project,
    open: PartId,
    log: UndoLog,
}

impl Session {
    /// Starts with these paragraphs as a new draft without a title page. See [`Document::new`] for an empty
    /// list and for repeated IDs.
    pub fn new(paras: Vec<Paragraph>) -> Self {
        Self::of(Document::new(PartId::random(), paras))
    }

    /// Starts with a document that nothing is known about from before, such as a script that was just read
    /// from a file. It is the only one in its project.
    pub fn of(document: Document) -> Self {
        let open = document.part();
        Self::starting(Project::of(document), open)
    }

    /// Starts with a whole project that nothing is known about from before, and with one of its drafts open.
    pub fn of_project(project: Project, open: PartId) -> Result<Self, Refusal> {
        project.check_draft(open)?;
        Ok(Self::starting(project, open))
    }

    fn starting(project: Project, open: PartId) -> Self {
        let id = SessionId::random();
        let steps = Steps::new(project.versions(), true);
        Self {
            id,
            project,
            open,
            log: UndoLog::new(id, steps),
        }
    }

    /// Goes on where a history ends, as if it had never been closed: the same project, the same steps to
    /// undo and redo, with their names and selections. This session has an ID of its own, and what is
    /// typed next is a new step. See [`Past::is_settled`] for how much of the history has to be there.
    pub fn resume(past: Past) -> Self {
        let id = SessionId::random();
        let (project, open, steps) = past.into_parts();
        Self {
            id,
            project,
            open,
            log: UndoLog::new(id, steps),
        }
    }

    /// Opens another draft. What is typed next is a new step.
    pub fn open_draft(&mut self, part: PartId) -> Result<(), Refusal> {
        self.project.check_draft(part)?;
        self.open = part;
        self.end_step();
        Ok(())
    }

    /// Whether undo is getting close to the oldest step it knows while there are older ones, or redo may reach one
    /// that is not known. They are in the stretch that ends where the known part starts, see [`Session::start`].
    /// After another draft was opened the answer can be another.
    pub fn wants_older(&self) -> bool {
        self.log.steps().wants_older(self.open)
    }

    /// The version of the open draft from which on the history is known.
    pub fn start(&self) -> u64 {
        self.start_of(self.open)
    }

    /// The version of any part from which on the history is known. It is 0 for one that was added since.
    pub fn start_of(&self, part: PartId) -> u64 {
        let start = self.log.steps().start().get(&part);
        start.copied().unwrap_or_default()
    }

    /// Adds the stretch of history that ends where the known part starts. Takes next to no time. If it
    /// does not fit, nothing changes.
    pub fn add_older(&mut self, older: Past) -> Result<(), Misfit> {
        let steps = older.steps_before(self.project.part(), self.log.steps())?;
        self.log.steps_mut().put_before(steps)
    }

    /// Makes do with the steps that are known, because the older ones cannot be had.
    pub fn give_up_older(&mut self) {
        self.log.steps_mut().set_first();
    }

    /// Lets go of every edit that was made before a version of the open draft. They can neither be undone nor
    /// redone any more, and their words are gone from the memory of this session. Edits of other parts stay, except
    /// for steps that can only be undone after one of these.
    pub fn forget_before(&mut self, version: u64) {
        self.forget_before_point(&BTreeMap::from([(self.open, version)]));
    }

    /// The same for a whole project. The point is given by the versions that the parts had there. A part that is not
    /// named was added later.
    pub fn forget_before_point(&mut self, versions: &BTreeMap<PartId, u64>) {
        self.log.forget_before(versions);
    }

    /// Whether the next step to undo was made by this session. When it was not, undo has reached the
    /// start of this sitting.
    pub fn is_next_undo_own(&self) -> bool {
        self.log.is_next_undo_own(self.open)
    }

    pub fn id(&self) -> SessionId {
        self.id
    }

    /// The live project, to read.
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// The draft that is open.
    pub fn draft(&self) -> PartId {
        self.open
    }

    /// The version of the open draft.
    pub fn version(&self) -> u64 {
        self.document().version()
    }

    /// The open draft, to read.
    pub fn document(&self) -> &Document {
        let document = self.project.document(self.open);
        document.expect("no part is ever taken out of a project")
    }

    /// The open draft as it is now, to keep or to read from another thread.
    pub fn snapshot(&self) -> Snapshot {
        self.document().snapshot()
    }

    /// Every edit of this session, including undo and redo.
    pub fn records(&self) -> &[Arc<Record>] {
        self.log.records()
    }

    /// Every undo step that is known, including those that were set aside, in the order they were made.
    pub fn steps(&self) -> Vec<&Step> {
        self.log.steps().all()
    }

    pub fn labels(&self) -> Labels {
        self.log.labels(self.open)
    }

    /// Applies a group of commands as one edit, in as many parts as they name. `before` is what was selected when the
    /// writer asked for it and must exist now. `after` is what to select next and must exist once it is applied.
    ///
    /// Adding parts and changing Écrit's own fields is no step of undo. So neither can be in one edit with anything
    /// else.
    ///
    /// # Panics
    ///
    /// When `origin` is `Undo` or `Redo`, because the records of undo and redo are told apart by it.
    pub fn run(
        &mut self,
        commands: Vec<Command>,
        origin: Origin,
        now_ms: u64,
        before: Spot,
        after: Spot,
    ) -> Result<Outcome, Refusal> {
        assert!(
            !matches!(origin, Origin::Undo | Origin::Redo),
            "only undo and redo themselves may use their origins"
        );
        if commands.is_empty() {
            return Err(Refusal::Nothing);
        }
        let commands = by_part(commands);
        let is_step = !commands.iter().any(Command::is_no_step);
        if !is_step && !commands.iter().all(Command::is_no_step) {
            return Err(Refusal::NotAlone);
        }
        let touched = match self.project.touched(commands.iter()) {
            // What is no step may change any number of drafts.
            Err(_) if !is_step => Touched::default(),
            touched => touched?,
        };
        let mut notices = Vec::with_capacity(commands.len());
        let tell = |notice| notices.push(notice);
        let reverse = self.project.edit(commands.iter(), before, after, tell);
        let reverse = reverse.map_err(Unfit::refusal)?;
        let change = Change {
            ends_sentence: self.ends_sentence(&commands),
            commands,
            reverse,
            touched,
            origin,
            now_ms,
            open: self.open,
            before,
            after,
        };
        self.log.record(&self.project, change);
        Ok(Outcome {
            version: self.version(),
            notices,
            selection: Some(after),
            label: None,
        })
    }

    /// Replaces everything between two places of the open draft with `text`. Use this when the range is what the
    /// writer had selected, with `start` as the anchor and `end` as the cursor, so that undo selects it again.
    pub fn replace_range(
        &mut self,
        start: Place,
        end: Place,
        text: &str,
        origin: Origin,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let before = Selection {
            anchor: start,
            cursor: end,
        };
        self.replace_range_from(before.within(self.open), start, end, text, origin, now_ms)
    }

    /// Replaces a range that is not what was selected. Backspace erases the letter before the cursor,
    /// and undo has to bring back the cursor and not a selected letter.
    ///
    /// Here and below, `before` also says in which document the writer is, and that one is changed.
    pub fn replace_range_from(
        &mut self,
        before: Spot,
        start: Place,
        end: Place,
        text: &str,
        origin: Origin,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let is_enter = start == end && text.len() <= 3 && clean_lines(text) == ["", ""];
        let given_back = is_enter.then(|| self.give_back(before.part, start));
        let given_back = given_back.flatten();
        let (commands, cursor) = match given_back {
            Some(edit) => edit,
            None => {
                let new_ids = &mut ParaId::random;
                let document = self.project.to_write(before.part)?;
                edit::replace_range(document, before.part, start, end, text, new_ids)?
            }
        };
        self.run_to(commands, origin, now_ms, before, cursor)
    }

    /// Moves everything between two places to a third, as one step. See [`edit::move_range`].
    pub fn move_range(
        &mut self,
        before: Spot,
        start: Place,
        end: Place,
        to: Place,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let document = self.project.to_write(before.part)?;
        let new_ids = &mut ParaId::random;
        let (commands, cursor) = edit::move_range(document, before.part, start, end, to, new_ids)?;
        self.run_to(commands, Origin::Drop, now_ms, before, cursor)
    }

    /// Replaces everything between two places with whole paragraphs, as pasting a scene does. See
    /// [`edit::insert_paras`].
    pub fn insert_paras(
        &mut self,
        before: Spot,
        start: Place,
        end: Place,
        paras: Vec<Paragraph>,
        origin: Origin,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let document = self.project.to_write(before.part)?;
        let new_ids = &mut ParaId::random;
        let (commands, cursor) =
            edit::insert_paras(document, before.part, start, end, paras, new_ids)?;
        self.run_to(commands, origin, now_ms, before, cursor)
    }

    /// Puts in text from outside, over everything between two places. With the shape of a script it
    /// arrives as the paragraphs it reads as, and otherwise as [`Session::replace_range`] puts it in.
    /// Either way it is one step. The rule for what has a shape is in `fountain/paste.rs`.
    pub fn paste(
        &mut self,
        before: Spot,
        start: Place,
        end: Place,
        text: &str,
        origin: Origin,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let document = self.project.to_write(before.part)?;
        let first = document.row(start.para)?;
        let first = first.min(document.row(end.para)?);
        let into = document.paragraphs()[first].kind;
        match fountain::as_script(text, into) {
            Some(paras) => self.insert_paras(before, start, end, paras, origin, now_ms),
            None => self.replace_range_from(before, start, end, text, origin, now_ms),
        }
    }

    /// Starts a new paragraph of the given kind, as Enter does. See [`edit::split`]. Enter at the spot
    /// where the edit before joined two paragraphs gives the second one back as it was.
    pub fn split(
        &mut self,
        before: Spot,
        at: Place,
        kind: ParaKind,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let (commands, cursor) = match self.give_back(before.part, at) {
            Some(edit) => edit,
            None => {
                let document = self.project.to_write(before.part)?;
                edit::split(document, before.part, at, kind, &mut ParaId::random)?
            }
        };
        self.run_to(commands, Origin::Typing, now_ms, before, cursor)
    }

    /// Changes the kind of every paragraph named that is of another kind, from the top down.
    pub fn change_kind(
        &mut self,
        before: Spot,
        ids: &[ParaId],
        kind: ParaKind,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let mut ids = ids.to_vec();
        ids.sort_unstable();
        ids.dedup();
        let paras = self.project.to_write(before.part)?.paragraphs().iter();
        let named = paras.filter(|para| ids.binary_search(&para.id).is_ok());
        let named: Vec<_> = named.take(ids.len()).collect();
        if named.len() < ids.len() {
            return Err(Refusal::UnknownParagraph);
        }
        let others = named.into_iter().filter(|para| para.kind != kind);
        let commands = others.map(|para| Command::ChangeKind {
            part: before.part,
            para: para.id,
            kind,
        });
        let commands = commands.collect();
        self.run(commands, Origin::Menu, now_ms, before, before)
    }

    /// Moves neighboring paragraphs, named in the order they stand in, to just after `after`, or to
    /// the start of the script.
    pub fn move_paras(
        &mut self,
        before: Spot,
        ids: &[ParaId],
        after: Option<ParaId>,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let command = Command::MoveParas {
            part: before.part,
            ids: ids.to_vec(),
            after,
        };
        self.run(vec![command], Origin::Menu, now_ms, before, before)
    }

    /// Moves a scene, a page or a panel whole, which is named by its heading. See [`scenes`](crate::scenes).
    pub fn move_scene(
        &mut self,
        before: Spot,
        scene: ParaId,
        to: To,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let document = self.project.to_write(before.part)?;
        let command = scenes::move_scene(document, scene, to)?;
        self.run(vec![command], Origin::StoryMap, now_ms, before, before)
    }

    /// Changes a field of any part, such as a line of the title page of a draft. Each time is a step of its own, or
    /// none for one of Écrit's own fields. The text is cleaned as pasted text is, and every line ending in it starts a
    /// new line of the field.
    pub fn set_field(
        &mut self,
        before: Spot,
        part: PartId,
        name: &str,
        change: FieldChange,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        self.change_field(before, part, name, change, Origin::Menu, now_ms)
    }

    pub(crate) fn change_field(
        &mut self,
        before: Spot,
        part: PartId,
        name: &str,
        change: FieldChange,
        origin: Origin,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let clean = |text: String| clean_lines(&text).join("\n");
        let change = match change {
            FieldChange::Set(text) => FieldChange::Set(clean(text)),
            FieldChange::Add { text, after } => FieldChange::Add {
                text: clean(text),
                after,
            },
            FieldChange::Remove => FieldChange::Remove,
        };
        let command = Command::SetField {
            part,
            name: name.to_owned(),
            change,
        };
        self.run(vec![command], origin, now_ms, before, before)
    }

    /// Takes back the last step in reach of the open draft and gives the selection from before it. When there is
    /// none the answer is [`Refusal::Nothing`]. When it also changes another draft the answer is
    /// [`Refusal::OtherDraft`] with that one, and nothing changes.
    ///
    /// The last step is the one that was done last, and doing it again counts. So Undo right after Redo takes back
    /// what Redo has brought.
    pub fn undo(&mut self, now_ms: u64) -> Result<Outcome, Refusal> {
        let replay = self.log.undo(&mut self.project, self.open, now_ms)?;
        Ok(self.finish(replay))
    }

    /// Brings back the step in reach that was undone last and gives the selection from after it. It is refused as
    /// [`Session::undo`] is.
    pub fn redo(&mut self, now_ms: u64) -> Result<Outcome, Refusal> {
        let replay = self.log.redo(&mut self.project, self.open, now_ms)?;
        Ok(self.finish(replay))
    }

    /// The writer moved the cursor or selected something, so the next typing is a new step. Not to be
    /// called for the cursor moving along as text is typed.
    pub fn end_step(&mut self) {
        self.log.end_step();
    }

    /// Enter at the very spot where the last edit joined two paragraphs gives the second one back,
    /// instead of making a new one. So does Enter where Backspace has just taken out an empty one. The
    /// answer is the edit that does it, if this is such a spot.
    fn give_back(&self, part: PartId, at: Place) -> Option<(Vec<Command>, Place)> {
        let (back, was_alone) = self.log.way_back()?;
        // A copy of a draft has paragraphs with the same IDs.
        if back.part() != part {
            return None;
        }
        let cursor = match back {
            Command::Split {
                at: seam, new_id, ..
            } if *seam == at => Place {
                para: *new_id,
                at: 0,
            },
            Command::InsertParas { after, paras, .. } if was_alone && at.at == 0 => {
                let document = self.project.document(part)?;
                let row = document.row(at.para).ok()?;
                let script = document.paragraphs();
                let above = row.checked_sub(1).map(|above| script[above].id);
                let is_empty_line = paras.len() == 1 && paras[0].text.is_empty();
                let is_spot = above == *after && !script[row].text.is_empty();
                (is_empty_line && is_spot).then_some(at)?
            }
            _ => return None,
        };
        Some((vec![back.clone()], cursor))
    }

    /// Applies an edit that leaves the cursor in the document where the writer was.
    fn run_to(
        &mut self,
        commands: Vec<Command>,
        origin: Origin,
        now_ms: u64,
        before: Spot,
        cursor: Place,
    ) -> Result<Outcome, Refusal> {
        let after = Selection::cursor(cursor).within(before.part);
        self.run(commands, origin, now_ms, before, after)
    }

    fn finish(&self, replay: Replay) -> Outcome {
        Outcome {
            version: self.version(),
            notices: replay.notices,
            selection: replay.selection,
            label: Some(replay.label.to_owned()),
        }
    }

    /// Whether the last of these commands, just applied, typed the space after a finished sentence.
    fn ends_sentence(&self, commands: &[Command]) -> bool {
        let Some(Command::InsertText { part, at, text }) = commands.last() else {
            return false;
        };
        let end = Place {
            at: at.at + length(text),
            ..*at
        };
        let document = self.project.document(*part);
        text.ends_with(' ')
            && document.is_some_and(|own| own.text_before(end).is_ok_and(ends_sentence))
    }
}

/// Puts the commands for the same part together. The parts keep the order in which they come up, and so do the
/// commands for each of them. Whatever one part goes through is nothing to another.
fn by_part(mut commands: Vec<Command>) -> Vec<Command> {
    let mut parts = commands.iter().map(Command::part);
    let first = parts.next();
    // Nearly always.
    if parts.all(|part| Some(part) == first) {
        return commands;
    }
    let mut order = BTreeMap::new();
    for (n, command) in commands.iter().enumerate() {
        order.entry(command.part()).or_insert(n);
    }
    commands.sort_by_key(|command| order[&command.part()]);
    commands
}
