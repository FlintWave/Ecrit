// SPDX-License-Identifier: GPL-3.0-or-later
//! One sitting at one script: the document, its undo steps and the record of every edit.

use std::sync::Arc;

use crate::command::{Command, Origin, Record, Refusal};
use crate::document::Document;
use crate::edit;
use crate::fields::FieldChange;
use crate::fountain;
use crate::ids::{ParaId, PartId, SessionId};
use crate::notice::Notice;
use crate::paragraph::{ParaKind, Paragraph, Place, Selection};
use crate::past::Past;
use crate::snapshot::Snapshot;
use crate::steps::{Misfit, Step, Steps};
use crate::text::{clean_lines, length};
use crate::undo::{Change, Labels, Replay, UndoLog, UndoProvider, ends_sentence};

/// What an edit did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The version of the script now. It goes up by one with every notice, so the last notice has this
    /// number and the ones before it count down from there.
    pub version: u64,
    pub notices: Vec<Notice>,
    /// Where the cursor belongs now. Both ends exist in the script.
    pub selection: Selection,
    /// The name of the step that was undone or redone. `None` for any other edit.
    pub label: Option<String>,
}

/// The only way into a live script. An edit is applied whole and recorded, or refused with a reason
/// and nothing changes.
#[derive(Debug)]
pub struct Session {
    id: SessionId,
    document: Document,
    log: UndoLog,
}

impl Session {
    /// Starts with these paragraphs as a new draft without a title page. See [`Document::new`] for an empty
    /// list and for repeated IDs.
    pub fn new(paras: Vec<Paragraph>) -> Self {
        Self::of(Document::new(PartId::random(), paras))
    }

    /// Starts with a document that nothing is known about from before, such as a script that was just read
    /// from a file.
    pub fn of(document: Document) -> Self {
        let id = SessionId::random();
        let steps = Steps::new(document.version(), true);
        Self {
            id,
            document,
            log: UndoLog::new(id, steps),
        }
    }

    /// Goes on where a history ends, as if it had never been closed: the same script, the same steps to
    /// undo and redo, with their names and selections. This session has an ID of its own, and what is
    /// typed next is a new step. See [`Past::is_settled`] for how much of the history has to be there.
    pub fn resume(past: Past) -> Self {
        let id = SessionId::random();
        let (document, steps) = past.into_parts();
        Self {
            id,
            document,
            log: UndoLog::new(id, steps),
        }
    }

    /// Whether undo is getting close to the oldest step it knows while there are older ones. They are the
    /// stretch that ends at version [`Session::start`].
    pub fn wants_older(&self) -> bool {
        self.log.steps().wants_older()
    }

    /// The version of the script from which on the history is known.
    pub fn start(&self) -> u64 {
        self.log.steps().start()
    }

    /// Adds the stretch of history that ends where the known part starts. Takes next to no time. If it
    /// does not fit, nothing changes.
    pub fn add_older(&mut self, older: Past) -> Result<(), Misfit> {
        let (document, steps) = older.into_parts();
        if document.part() != self.draft() || document.version() != self.start() {
            return Err(Misfit::Version);
        }
        self.log.steps_mut().put_before(steps)
    }

    /// Makes do with the steps that are known, because the older ones cannot be had.
    pub fn give_up_older(&mut self) {
        self.log.steps_mut().set_first();
    }

    /// Lets go of every edit that was made before a version of the script. They can neither be undone nor
    /// redone any more, and their words are gone from the memory of this session.
    pub fn forget_before(&mut self, version: u64) {
        self.log.forget_before(version);
    }

    /// Whether the next step to undo was made by this session. When it was not, undo has reached the
    /// start of this sitting.
    pub fn is_next_undo_own(&self) -> bool {
        self.log.is_next_undo_own()
    }

    pub fn id(&self) -> SessionId {
        self.id
    }

    pub fn draft(&self) -> PartId {
        self.document.part()
    }

    pub fn version(&self) -> u64 {
        self.document.version()
    }

    /// The live script, to read.
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// The script as it is now, to keep or to read from another thread.
    pub fn snapshot(&self) -> Snapshot {
        self.document.snapshot()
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
        self.log.labels()
    }

    /// Applies a group of commands as one edit. `before` is what was selected when the writer asked for
    /// it and must exist now. `after` is what to select next and must exist once it is applied.
    ///
    /// # Panics
    ///
    /// When `origin` is `Undo` or `Redo`, because the records of undo and redo are told apart by it.
    pub fn run(
        &mut self,
        commands: Vec<Command>,
        origin: Origin,
        now_ms: u64,
        before: Selection,
        after: Selection,
    ) -> Result<Outcome, Refusal> {
        assert!(
            !matches!(origin, Origin::Undo | Origin::Redo),
            "only undo and redo themselves may use their origins"
        );
        if commands.is_empty() {
            return Err(Refusal::Nothing);
        }
        self.check(before)?;
        let base = self.version();
        let (notices, reverse) = self.document.apply_all(&commands)?;
        if let Err(refusal) = self.check(after) {
            self.document.roll_back(&reverse, base);
            return Err(refusal);
        }
        self.log.record(Change {
            ends_sentence: self.ends_sentence(&commands),
            commands,
            reverse,
            base,
            origin,
            now_ms,
            before,
            after,
        });
        Ok(Outcome {
            version: self.version(),
            notices,
            selection: after,
            label: None,
        })
    }

    /// Replaces everything between two places with `text`. Use this when the range is what the writer
    /// had selected, with `start` as the anchor and `end` as the cursor, so that undo selects it again.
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
        self.replace_range_from(before, start, end, text, origin, now_ms)
    }

    /// Replaces a range that is not what was selected. Backspace erases the letter before the cursor,
    /// and undo has to bring back the cursor and not a selected letter.
    pub fn replace_range_from(
        &mut self,
        before: Selection,
        start: Place,
        end: Place,
        text: &str,
        origin: Origin,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let draft = self.draft();
        let is_enter = start == end && text.len() <= 3 && clean_lines(text) == ["", ""];
        let given_back = is_enter.then(|| self.give_back(start)).flatten();
        let (commands, cursor) = match given_back {
            Some(edit) => edit,
            None => {
                let new_ids = &mut ParaId::random;
                edit::replace_range(&self.document, draft, start, end, text, new_ids)?
            }
        };
        self.run(commands, origin, now_ms, before, Selection::cursor(cursor))
    }

    /// Moves everything between two places to a third, as one step. See [`edit::move_range`].
    pub fn move_range(
        &mut self,
        before: Selection,
        start: Place,
        end: Place,
        to: Place,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let draft = self.draft();
        let new_ids = &mut ParaId::random;
        let (commands, cursor) = edit::move_range(&self.document, draft, start, end, to, new_ids)?;
        self.run(
            commands,
            Origin::Drop,
            now_ms,
            before,
            Selection::cursor(cursor),
        )
    }

    /// Replaces everything between two places with whole paragraphs, as pasting a scene does. See
    /// [`edit::insert_paras`].
    pub fn insert_paras(
        &mut self,
        before: Selection,
        start: Place,
        end: Place,
        paras: Vec<Paragraph>,
        origin: Origin,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let draft = self.draft();
        let new_ids = &mut ParaId::random;
        let (commands, cursor) =
            edit::insert_paras(&self.document, draft, start, end, paras, new_ids)?;
        self.run(commands, origin, now_ms, before, Selection::cursor(cursor))
    }

    /// Puts in text from outside, over everything between two places. With the shape of a script it
    /// arrives as the paragraphs it reads as, and otherwise as [`Session::replace_range`] puts it in.
    /// Either way it is one step. The rule for what has a shape is in `fountain/paste.rs`.
    pub fn paste(
        &mut self,
        before: Selection,
        start: Place,
        end: Place,
        text: &str,
        origin: Origin,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let first = self.document.row(start.para)?;
        let first = first.min(self.document.row(end.para)?);
        let into = self.document.paragraphs()[first].kind;
        match fountain::as_script(text, into) {
            Some(paras) => self.insert_paras(before, start, end, paras, origin, now_ms),
            None => self.replace_range_from(before, start, end, text, origin, now_ms),
        }
    }

    /// Starts a new paragraph of the given kind, as Enter does. See [`edit::split`]. Enter at the spot
    /// where the edit before joined two paragraphs gives the second one back as it was.
    pub fn split(
        &mut self,
        before: Selection,
        at: Place,
        kind: ParaKind,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let draft = self.draft();
        let (commands, cursor) = match self.give_back(at) {
            Some(edit) => edit,
            None => edit::split(&self.document, draft, at, kind, &mut ParaId::random)?,
        };
        self.run(
            commands,
            Origin::Typing,
            now_ms,
            before,
            Selection::cursor(cursor),
        )
    }

    /// Changes the kind of every paragraph named that is of another kind, from the top down.
    pub fn change_kind(
        &mut self,
        before: Selection,
        ids: &[ParaId],
        kind: ParaKind,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let draft = self.draft();
        let mut ids = ids.to_vec();
        ids.sort_unstable();
        ids.dedup();
        let paras = self.document.paragraphs().iter();
        let named = paras.filter(|para| ids.binary_search(&para.id).is_ok());
        let named: Vec<_> = named.take(ids.len()).collect();
        if named.len() < ids.len() {
            return Err(Refusal::UnknownParagraph);
        }
        let others = named.into_iter().filter(|para| para.kind != kind);
        let commands = others.map(|para| Command::ChangeKind {
            part: draft,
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
        before: Selection,
        ids: &[ParaId],
        after: Option<ParaId>,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let command = Command::MoveParas {
            part: self.draft(),
            ids: ids.to_vec(),
            after,
        };
        self.run(vec![command], Origin::Menu, now_ms, before, before)
    }

    /// Changes a field of the draft, such as a line of its title page. Each time is a step of its own. The text
    /// is cleaned as pasted text is, and every line ending in it starts a new line of the field.
    pub fn set_field(
        &mut self,
        before: Selection,
        name: &str,
        change: FieldChange,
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
            part: self.draft(),
            name: name.to_owned(),
            change,
        };
        self.run(vec![command], Origin::Menu, now_ms, before, before)
    }

    /// Takes back the last step and gives the selection from before it. When there is none the answer
    /// is [`Refusal::Nothing`].
    pub fn undo(&mut self, now_ms: u64) -> Result<Outcome, Refusal> {
        let replay = self.log.undo(&mut self.document, now_ms)?;
        Ok(self.finish(replay))
    }

    /// Brings back the step undone last and gives the selection from after it. When there is none the
    /// answer is [`Refusal::Nothing`].
    pub fn redo(&mut self, now_ms: u64) -> Result<Outcome, Refusal> {
        let replay = self.log.redo(&mut self.document, now_ms)?;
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
    fn give_back(&self, at: Place) -> Option<(Vec<Command>, Place)> {
        let (back, was_alone) = self.log.way_back()?;
        let cursor = match back {
            Command::Split {
                at: seam, new_id, ..
            } if *seam == at => Place {
                para: *new_id,
                at: 0,
            },
            Command::InsertParas { after, paras, .. } if was_alone && at.at == 0 => {
                let row = self.document.row(at.para).ok()?;
                let script = self.document.paragraphs();
                let above = row.checked_sub(1).map(|above| script[above].id);
                let is_empty_line = paras.len() == 1 && paras[0].text.is_empty();
                let is_spot = above == *after && !script[row].text.is_empty();
                (is_empty_line && is_spot).then_some(at)?
            }
            _ => return None,
        };
        Some((vec![back.clone()], cursor))
    }

    fn check(&self, selection: Selection) -> Result<(), Refusal> {
        self.document.check(selection.anchor)?;
        self.document.check(selection.cursor)?;
        Ok(())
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
        let Some(Command::InsertText { at, text, .. }) = commands.last() else {
            return false;
        };
        let end = Place {
            at: at.at + length(text),
            ..*at
        };
        text.ends_with(' ') && self.document.text_before(end).is_ok_and(ends_sentence)
    }
}
