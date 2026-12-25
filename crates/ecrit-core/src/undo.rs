// SPDX-License-Identifier: GPL-3.0-or-later
//! What one press of Undo takes back, and how changes are gathered into such steps.

use std::sync::Arc;

use crate::command::{Command, Origin, RECORD_FORMAT, Record, Refusal, StepId};
use crate::document::Document;
use crate::fields::is_own;
use crate::ids::SessionId;
use crate::notice::Notice;
use crate::paragraph::Selection;
use crate::steps::{Step, Steps};

/// Typing that starts this long after the last change is a new step.
pub const PAUSE_MS: u64 = 2_000;
/// A run of typing is never longer than this many commands.
pub const MOST_CHANGES: usize = 200;

/// An edit that was just applied, and all that is needed to take it back.
#[derive(Clone, Debug)]
pub struct Change {
    pub commands: Vec<Command>,
    /// The commands that take it back, in the order to apply them.
    pub reverse: Vec<Command>,
    /// The version of the script it was applied to.
    pub base: u64,
    pub origin: Origin,
    pub now_ms: u64,
    pub before: Selection,
    pub after: Selection,
    /// The space after a finished sentence was just typed.
    pub ends_sentence: bool,
}

/// One step that was just undone or redone.
#[derive(Clone, Debug)]
pub struct Replay {
    pub notices: Vec<Notice>,
    pub selection: Selection,
    pub label: &'static str,
}

/// The names of the steps that Undo and Redo would act on, for menus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Labels {
    pub undo: Option<&'static str>,
    pub redo: Option<&'static str>,
}

/// Remembers changes and takes them back. Undo and redo apply the commands to the document
/// themselves. If the document refuses, neither it nor the provider changes.
pub trait UndoProvider {
    /// Takes note of a change that was just applied.
    fn record(&mut self, change: Change);
    /// The next change starts a new step.
    fn end_step(&mut self);
    fn undo(&mut self, document: &mut Document, now_ms: u64) -> Result<Replay, Refusal>;
    fn redo(&mut self, document: &mut Document, now_ms: u64) -> Result<Replay, Refusal>;
    fn labels(&self) -> Labels;
}

/// The edits of a session and the steps they make up. Where a history was read back, the steps of earlier
/// sessions are among them. The edits of undo and redo are among the records, and belong to no step of
/// their own.
#[derive(Clone, Debug)]
pub struct UndoLog {
    session: SessionId,
    /// The edits of this session.
    records: Vec<Arc<Record>>,
    /// How many steps this session has made.
    made: u64,
    /// How many edits it has made.
    written: u64,
    steps: Steps,
    /// More typing may still join the last step, which is then the one written last.
    open: bool,
}

impl UndoLog {
    pub(crate) fn new(session: SessionId, steps: Steps) -> Self {
        Self {
            session,
            records: vec![],
            made: 0,
            written: 0,
            steps,
            open: false,
        }
    }

    pub fn records(&self) -> &[Arc<Record>] {
        &self.records
    }

    pub(crate) fn steps(&self) -> &Steps {
        &self.steps
    }

    pub(crate) fn steps_mut(&mut self) -> &mut Steps {
        &mut self.steps
    }

    /// Whether the next step to undo was made by this session.
    pub(crate) fn is_next_undo_own(&self) -> bool {
        let next = self.steps.next_undo();
        next.is_ok_and(|step| step.id().session == self.session)
    }

    /// The command that would take back the last command of the very last edit, and whether the edit
    /// was that command alone. `None` if undo or redo came last.
    ///
    /// The last edit may be of an earlier session. The writer sees the same script and does the same
    /// thing, so it has to end the same.
    pub(crate) fn way_back(&self) -> Option<(&Command, bool)> {
        let step = self.steps.just_written()?;
        let last = self.steps.last()?;
        Some((step.way_back().next()?, last.commands.len() == 1))
    }

    /// Whether more typing carries on where the last step stopped.
    fn is_continued_by(&self, change: &Change) -> bool {
        let (Some(step), Some(last)) = (self.steps.just_written(), self.steps.last()) else {
            return false;
        };
        let stopped_at = last.after.cursor;
        change.now_ms.saturating_sub(last.now_ms) < PAUSE_MS
            && step.commands().count() + change.commands.len() <= MOST_CHANGES
            && (change.before.anchor == stopped_at || change.before.cursor == stopped_at)
    }

    /// Lets go of every edit that was made before a version of the script.
    pub(crate) fn forget_before(&mut self, version: u64) {
        self.records.retain(|record| record.base >= version);
        self.steps.forget_before(version);
        self.open = false;
    }

    fn keep(&mut self, step: StepId, change: Change) -> Arc<Record> {
        let record = Arc::new(Record {
            format: RECORD_FORMAT,
            session: self.session,
            seq: self.written,
            base: change.base,
            origin: change.origin,
            now_ms: change.now_ms,
            step: Some(step),
            before: change.before,
            after: change.after,
            commands: change.commands,
        });
        self.written += 1;
        self.records.push(Arc::clone(&record));
        record
    }

    /// Applies the commands of a step one way or the other, and records that.
    fn replay(
        &mut self,
        document: &mut Document,
        origin: Origin,
        now_ms: u64,
    ) -> Result<Replay, Refusal> {
        let is_undo = origin == Origin::Undo;
        let step = if is_undo {
            self.steps.next_undo()?
        } else {
            self.steps.next_redo()?
        };
        let (id, label) = (step.id(), step.label());
        let (before, after, commands): (_, _, Vec<Command>) = if is_undo {
            (
                step.after(),
                step.before(),
                step.way_back().cloned().collect(),
            )
        } else {
            (
                step.before(),
                step.after(),
                step.commands().cloned().collect(),
            )
        };
        let base = document.version();
        let (notices, _) = document.apply_all(&commands)?;
        self.open = false;
        let change = Change {
            commands,
            reverse: vec![],
            base,
            origin,
            now_ms,
            before,
            after,
            ends_sentence: false,
        };
        let record = self.keep(id, change);
        if is_undo {
            self.steps.undid(record);
        } else {
            self.steps.redid(record);
        }
        Ok(Replay {
            notices,
            selection: after,
            label,
        })
    }
}

impl UndoProvider for UndoLog {
    fn record(&mut self, mut change: Change) {
        let typing = is_typing(change.origin);
        let continues = typing && change.commands.iter().all(is_text);
        let joined = self.steps.just_written().map(Step::id);
        let joined = joined.filter(|_| self.open && continues && self.is_continued_by(&change));
        let id = joined.unwrap_or(StepId {
            session: self.session,
            number: self.made,
        });
        if joined.is_none() {
            self.made += 1;
        }
        // Typing over several paragraphs cannot continue a step, but the letters after it belong to it.
        self.open = typing && !change.ends_sentence && stays_in_line(&change.commands);
        let reverse = std::mem::take(&mut change.reverse);
        let record = self.keep(id, change);
        self.steps.wrote(record, reverse, joined.is_some());
    }

    fn end_step(&mut self) {
        self.open = false;
    }

    fn undo(&mut self, document: &mut Document, now_ms: u64) -> Result<Replay, Refusal> {
        self.replay(document, Origin::Undo, now_ms)
    }

    fn redo(&mut self, document: &mut Document, now_ms: u64) -> Result<Replay, Refusal> {
        self.replay(document, Origin::Redo, now_ms)
    }

    fn labels(&self) -> Labels {
        Labels {
            undo: self.steps.next_undo().ok().map(Step::label),
            redo: self.steps.next_redo().ok().map(Step::label),
        }
    }
}

/// An input method is how accents and whole languages are typed, so what it delivers is typing.
fn is_typing(origin: Origin) -> bool {
    matches!(origin, Origin::Typing | Origin::InputMethod)
}

fn is_text(command: &Command) -> bool {
    matches!(
        command,
        Command::InsertText { .. } | Command::DeleteText { .. }
    )
}

/// Whether the letters typed next stand in the line that these commands typed into. That is so even
/// when the line is a new paragraph which took the place of others.
fn stays_in_line(commands: &[Command]) -> bool {
    let line = match commands.last() {
        Some(Command::InsertText { at, .. }) => at.para,
        Some(Command::DeleteText { para, .. }) => *para,
        _ => return false,
    };
    !commands.iter().any(|command| match command {
        Command::Split { .. } => true,
        Command::InsertParas { paras, .. } => paras.iter().any(|para| para.id != line),
        _ => false,
    })
}

/// The name of a step, as in "Undo Typing". It never hides that words were taken out.
pub(crate) fn label(records: &[Arc<Record>]) -> &'static str {
    let Some(first) = records.first() else {
        return "";
    };
    match first.origin {
        Origin::Paste => return "Paste",
        Origin::Drop => return "Drop",
        _ => {}
    }
    let typing = is_typing(first.origin);
    let commands = records.iter().flat_map(|r| &r.commands);
    let (fields, commands): (Vec<&Command>, Vec<&Command>) =
        commands.partition(|command| matches!(command, Command::SetField { .. }));
    if commands.is_empty() {
        let is_own = |c: &&Command| matches!(c, Command::SetField { name, .. } if is_own(name));
        return if fields.iter().all(is_own) {
            "Change Details"
        } else {
            "Change Title Page"
        };
    }
    let any = |test: fn(&Command) -> bool| commands.iter().any(|command| test(command));
    if let [Command::Join { .. }] = commands[..] {
        return "Join Paragraphs";
    }
    if any(|c| matches!(c, Command::MoveParas { .. })) {
        return "Move Paragraphs";
    }
    if !any(|c| !matches!(c, Command::ChangeKind { .. })) {
        return "Change Type";
    }
    let writes = any(|c| match c {
        Command::InsertText { .. } => true,
        Command::InsertParas { paras, .. } => paras.iter().any(|para| !para.text.is_empty()),
        _ => false,
    });
    if writes {
        return if typing { "Typing" } else { "Insert" };
    }
    let mut erased_in = commands.iter().filter_map(|command| match command {
        Command::DeleteText { para, .. } => Some(para),
        _ => None,
    });
    let first_erased = erased_in.next();
    let in_one_para = erased_in.all(|para| Some(para) == first_erased);
    if first_erased.is_none() && !any(|c| matches!(c, Command::DeleteParas { .. })) {
        // Enter at the start of a paragraph puts an empty one above it.
        let splits = typing || any(|c| matches!(c, Command::Split { .. }));
        return if splits { "Split Paragraph" } else { "Insert" };
    }
    // Backspace erases in one paragraph. Enter over a selection, or erasing several, is more than that.
    if typing && in_one_para && !any(|c| !is_text(c)) {
        "Erasing"
    } else {
        "Delete"
    }
}

/// Whether text that ends at the cursor is a finished sentence and the space after it.
pub(crate) fn ends_sentence(text: &str) -> bool {
    let Some(text) = text.strip_suffix(' ') else {
        return false;
    };
    let quote = ['"', '\'', '”', '’', '»'];
    let text = text.strip_suffix(quote).unwrap_or(text);
    text.ends_with(['.', '!', '?'])
}
