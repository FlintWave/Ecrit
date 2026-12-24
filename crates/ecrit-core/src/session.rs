// SPDX-License-Identifier: GPL-3.0-or-later
//! One sitting at one script: the document, its undo steps and the record of every command.

use crate::command::{Command, Origin, RECORD_FORMAT, Record, Refusal};
use crate::document::Document;
use crate::edit;
use crate::ids::{DraftId, ParaId, SessionId};
use crate::notice::Notice;
use crate::paragraph::{ParaKind, Paragraph, Place, Selection};
use crate::snapshot::Snapshot;
use crate::text::{byte_at, length};
use crate::undo::{Change, Labels, Replay, Step, UndoLog, UndoProvider, ends_sentence};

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
    undo: UndoLog,
    records: Vec<Record>,
}

impl Session {
    /// Starts with these paragraphs as a new draft. See [`Document::new`] for an empty list and for
    /// repeated IDs.
    pub fn new(paras: Vec<Paragraph>) -> Self {
        Self {
            id: SessionId::random(),
            document: Document::new(DraftId::random(), paras),
            undo: UndoLog::default(),
            records: vec![],
        }
    }

    pub fn id(&self) -> SessionId {
        self.id
    }

    pub fn draft(&self) -> DraftId {
        self.document.draft()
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

    /// Every command applied since the start, including those of undo and redo.
    pub fn records(&self) -> &[Record] {
        &self.records
    }

    /// Every undo step made since the start, including those that were set aside.
    pub fn steps(&self) -> &[Step] {
        self.undo.steps()
    }

    pub fn labels(&self) -> Labels {
        self.undo.labels()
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
        let step = self.undo.record(Change {
            ends_sentence: self.ends_sentence(&commands),
            commands: commands.clone(),
            reverse,
            origin,
            now_ms,
            before,
            after,
        });
        self.keep_records(commands, origin, now_ms, base, step);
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
        let new_ids = &mut ParaId::random;
        let (commands, cursor) =
            edit::replace_range(&self.document, draft, start, end, text, new_ids)?;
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

    /// Starts a new paragraph of the given kind, as Enter does. See [`edit::split`].
    pub fn split(
        &mut self,
        before: Selection,
        at: Place,
        kind: ParaKind,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let draft = self.draft();
        let (commands, cursor) = edit::split(&self.document, draft, at, kind, &mut ParaId::random)?;
        self.run(
            commands,
            Origin::Typing,
            now_ms,
            before,
            Selection::cursor(cursor),
        )
    }

    /// Changes the kind of every paragraph named that is of another kind.
    pub fn change_kind(
        &mut self,
        before: Selection,
        ids: &[ParaId],
        kind: ParaKind,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let draft = self.draft();
        let mut commands = vec![];
        for &para in ids {
            let row = self.document.row(para)?;
            if self.document.paragraphs()[row].kind != kind {
                commands.push(Command::ChangeKind { draft, para, kind });
            }
        }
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
            draft: self.draft(),
            ids: ids.to_vec(),
            after,
        };
        self.run(vec![command], Origin::Menu, now_ms, before, before)
    }

    /// Takes back the last step and gives the selection from before it. When there is none the answer
    /// is [`Refusal::Nothing`].
    pub fn undo(&mut self, now_ms: u64) -> Result<Outcome, Refusal> {
        let base = self.version();
        let replay = self.undo.undo(&mut self.document)?;
        Ok(self.finish(replay, Origin::Undo, now_ms, base))
    }

    /// Brings back the step undone last and gives the selection from after it. When there is none the
    /// answer is [`Refusal::Nothing`].
    pub fn redo(&mut self, now_ms: u64) -> Result<Outcome, Refusal> {
        let base = self.version();
        let replay = self.undo.redo(&mut self.document)?;
        Ok(self.finish(replay, Origin::Redo, now_ms, base))
    }

    /// The writer moved the cursor or selected something, so the next typing is a new step. Not to be
    /// called for the cursor moving along as text is typed.
    pub fn end_step(&mut self) {
        self.undo.end_step();
    }

    fn check(&self, selection: Selection) -> Result<(), Refusal> {
        self.document.check(selection.anchor)?;
        self.document.check(selection.cursor)?;
        Ok(())
    }

    fn finish(&mut self, replay: Replay, origin: Origin, now_ms: u64, base: u64) -> Outcome {
        self.keep_records(replay.commands, origin, now_ms, base, replay.step);
        Outcome {
            version: self.version(),
            notices: replay.notices,
            selection: replay.selection,
            label: Some(replay.label.to_owned()),
        }
    }

    /// Records commands that were just applied to version `base`, one after another.
    fn keep_records(
        &mut self,
        commands: Vec<Command>,
        origin: Origin,
        now_ms: u64,
        base: u64,
        step: u64,
    ) {
        for (base, command) in (base..).zip(commands) {
            self.records.push(Record {
                format: RECORD_FORMAT,
                session: self.id,
                seq: self.records.len() as u64,
                base,
                origin,
                now_ms,
                step,
                command,
            });
        }
    }

    /// Whether the last of these commands, just applied, typed the space after a finished sentence.
    fn ends_sentence(&self, commands: &[Command]) -> bool {
        let Some(Command::InsertText { at, text, .. }) = commands.last() else {
            return false;
        };
        let Ok(row) = self.document.row(at.para) else {
            return false;
        };
        let para = &self.document.paragraphs()[row].text;
        let end = byte_at(para, at.at + length(text));
        text.ends_with(' ') && end.is_some_and(|end| ends_sentence(&para[..end]))
    }
}
