// SPDX-License-Identifier: GPL-3.0-or-later
//! What one press of Undo takes back, and how changes are gathered into such steps.

use std::ops::Range;

use crate::command::{Command, Origin, RECORD_FORMAT, Record, Refusal, StepId};
use crate::document::Document;
use crate::ids::SessionId;
use crate::notice::Notice;
use crate::paragraph::Selection;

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

/// What one press of Undo takes back.
#[derive(Clone, Debug)]
pub struct Step {
    records: Range<usize>,
    /// The commands that take the step back, the one to apply first standing last.
    reverse: Vec<Command>,
    set_aside: bool,
}

impl Step {
    /// The records the step was made by, as positions among the records of the session.
    pub fn records(&self) -> Range<usize> {
        self.records.clone()
    }

    /// The step was undone, and then something else was written. Redo no longer reaches it.
    pub fn is_set_aside(&self) -> bool {
        self.set_aside
    }
}

/// Every edit of a session and the steps they make up, in the order they were made. None is ever
/// removed. The edits of undo and redo are among the records, and belong to no step of their own.
#[derive(Clone, Debug)]
pub struct UndoLog {
    session: SessionId,
    records: Vec<Record>,
    steps: Vec<Step>,
    /// The steps that Undo takes back, as positions in `steps`. The next one stands last.
    done: Vec<usize>,
    /// The steps that Redo brings back. The next one stands last.
    undone: Vec<usize>,
    /// More typing may still join the last step. Its records are then the last ones there are.
    open: bool,
}

impl UndoLog {
    pub fn new(session: SessionId) -> Self {
        Self {
            session,
            records: vec![],
            steps: vec![],
            done: vec![],
            undone: vec![],
            open: false,
        }
    }

    pub fn records(&self) -> &[Record] {
        &self.records
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// The command that would take back the last command of the very last edit, and whether the edit
    /// was that command alone. `None` if undo or redo came last.
    pub(crate) fn way_back(&self) -> Option<(&Command, bool)> {
        let step = self.steps.last()?;
        let last = self.records.last()?;
        let is_last = step.records.end == self.records.len();
        let back = step.reverse.last().filter(|_| is_last)?;
        Some((back, last.commands.len() == 1))
    }

    fn records_of(&self, step: usize) -> &[Record] {
        &self.records[self.steps[step].records()]
    }

    fn label(&self, step: usize) -> &'static str {
        label(self.records_of(step))
    }

    /// Whether more typing carries on where the last step stopped.
    fn is_continued_by(&self, change: &Change) -> bool {
        let (Some(step), Some(last)) = (self.steps.last(), self.records.last()) else {
            return false;
        };
        let stopped_at = last.after.cursor;
        change.now_ms.saturating_sub(last.now_ms) < PAUSE_MS
            && step.reverse.len() + change.reverse.len() <= MOST_CHANGES
            && (change.before.anchor == stopped_at || change.before.cursor == stopped_at)
    }

    /// Applies the commands of a step one way or the other, and records that.
    fn replay(
        &mut self,
        document: &mut Document,
        step: usize,
        commands: Vec<Command>,
        origin: Origin,
        now_ms: u64,
    ) -> Result<Replay, Refusal> {
        let records = self.records_of(step);
        let start = records.first().ok_or(Refusal::Nothing)?.before;
        let end = records.last().ok_or(Refusal::Nothing)?.after;
        let (before, after) = match origin {
            Origin::Undo => (end, start),
            _ => (start, end),
        };
        let label = self.label(step);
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
        self.keep(step, change);
        Ok(Replay {
            notices,
            selection: after,
            label,
        })
    }

    fn keep(&mut self, step: usize, change: Change) {
        self.records.push(Record {
            format: RECORD_FORMAT,
            session: self.session,
            seq: self.records.len() as u64,
            base: change.base,
            origin: change.origin,
            now_ms: change.now_ms,
            step: StepId {
                session: self.session,
                number: step as u64,
            },
            before: change.before,
            after: change.after,
            commands: change.commands,
        });
    }
}

impl UndoProvider for UndoLog {
    fn record(&mut self, mut change: Change) {
        for step in self.undone.drain(..) {
            self.steps[step].set_aside = true;
        }
        let typing = is_typing(change.origin);
        let continues = typing && change.commands.iter().all(is_text);
        if !(self.open && continues && self.is_continued_by(&change)) {
            self.done.push(self.steps.len());
            self.steps.push(Step {
                records: self.records.len()..self.records.len(),
                reverse: vec![],
                set_aside: false,
            });
        }
        // Typing over several paragraphs cannot continue a step, but the letters after it belong to it.
        self.open = typing && !change.ends_sentence && stays_in_line(&change.commands);
        let number = self.steps.len() - 1;
        let step = &mut self.steps[number];
        step.records.end += 1;
        step.reverse.extend(change.reverse.drain(..).rev());
        self.keep(number, change);
    }

    fn end_step(&mut self) {
        self.open = false;
    }

    fn undo(&mut self, document: &mut Document, now_ms: u64) -> Result<Replay, Refusal> {
        let &step = self.done.last().ok_or(Refusal::Nothing)?;
        let commands = self.steps[step].reverse.iter().rev().cloned().collect();
        let replay = self.replay(document, step, commands, Origin::Undo, now_ms)?;
        self.done.pop();
        self.undone.push(step);
        Ok(replay)
    }

    fn redo(&mut self, document: &mut Document, now_ms: u64) -> Result<Replay, Refusal> {
        let &step = self.undone.last().ok_or(Refusal::Nothing)?;
        let records = self.records_of(step).iter();
        let commands = records.flat_map(|record| record.commands.iter().cloned());
        let replay = self.replay(document, step, commands.collect(), Origin::Redo, now_ms)?;
        self.undone.pop();
        self.done.push(step);
        Ok(replay)
    }

    fn labels(&self) -> Labels {
        Labels {
            undo: self.done.last().map(|&step| self.label(step)),
            redo: self.undone.last().map(|&step| self.label(step)),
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
fn label(records: &[Record]) -> &'static str {
    let Some(first) = records.first() else {
        return "";
    };
    match first.origin {
        Origin::Paste => return "Paste",
        Origin::Drop => return "Drop",
        _ => {}
    }
    let typing = is_typing(first.origin);
    let commands: Vec<&Command> = records.iter().flat_map(|r| &r.commands).collect();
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
