// SPDX-License-Identifier: GPL-3.0-or-later
//! What one press of Undo takes back, and how changes are gathered into such steps.

use crate::command::{Command, Origin, Refusal};
use crate::document::Document;
use crate::notice::Notice;
use crate::paragraph::Selection;

/// Typing that starts this long after the last change is a new step.
pub const PAUSE_MS: u64 = 2_000;
/// A run of typing is never longer than this many commands.
pub const MOST_CHANGES: usize = 200;

/// A group of commands that was just applied, and all that is needed to take it back.
#[derive(Clone, Debug)]
pub struct Change {
    pub commands: Vec<Command>,
    /// The commands that take it back, in the order to apply them.
    pub reverse: Vec<Command>,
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
    /// The number of the step.
    pub step: u64,
    pub commands: Vec<Command>,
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
    /// Takes note of a change that was just applied, and gives the number of the step it became part
    /// of. Steps are numbered from 0 in the order they are made.
    fn record(&mut self, change: Change) -> u64;
    /// The next change starts a new step.
    fn end_step(&mut self);
    fn undo(&mut self, document: &mut Document) -> Result<Replay, Refusal>;
    fn redo(&mut self, document: &mut Document) -> Result<Replay, Refusal>;
    fn labels(&self) -> Labels;
}

/// What one press of Undo takes back.
#[derive(Clone, Debug)]
pub struct Step {
    commands: Vec<Command>,
    /// The commands that take the step back, the one to apply first standing last.
    reverse: Vec<Command>,
    origin: Origin,
    last_ms: u64,
    before: Selection,
    after: Selection,
    set_aside: bool,
}

impl Step {
    fn new(change: Change) -> Self {
        let mut step = Self {
            commands: vec![],
            reverse: vec![],
            origin: change.origin,
            last_ms: change.now_ms,
            before: change.before,
            after: change.after,
            set_aside: false,
        };
        step.add(change);
        step
    }

    fn add(&mut self, change: Change) {
        self.commands.extend(change.commands);
        self.reverse.extend(change.reverse.into_iter().rev());
        self.last_ms = change.now_ms;
        self.after = change.after;
    }

    /// Whether more typing carries on where this step stopped.
    fn is_continued_by(&self, change: &Change) -> bool {
        let stopped_at = self.after.cursor;
        change.now_ms.saturating_sub(self.last_ms) < PAUSE_MS
            && self.commands.len() + change.commands.len() <= MOST_CHANGES
            && (change.before.anchor == stopped_at || change.before.cursor == stopped_at)
    }

    pub fn label(&self) -> &'static str {
        label(self.origin, &self.commands)
    }

    /// The commands of the step in the order they were applied.
    pub fn commands(&self) -> &[Command] {
        &self.commands
    }

    /// The step was undone, and then something else was written. Redo no longer reaches it.
    pub fn is_set_aside(&self) -> bool {
        self.set_aside
    }
}

/// Every step of a session in the order they were made. None is ever removed.
#[derive(Clone, Debug, Default)]
pub struct UndoLog {
    steps: Vec<Step>,
    /// The steps that Undo takes back, as positions in `steps`. The next one stands last.
    done: Vec<usize>,
    /// The steps that Redo brings back. The next one stands last.
    undone: Vec<usize>,
    /// More typing may still join the last of `done`.
    open: bool,
}

impl UndoLog {
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }
}

impl UndoProvider for UndoLog {
    fn record(&mut self, change: Change) -> u64 {
        for step in self.undone.drain(..) {
            self.steps[step].set_aside = true;
        }
        let typing = is_typing(change.origin);
        let continues = typing && change.commands.iter().all(is_text);
        // Typing over several paragraphs cannot continue a step, but the letters after it belong to it.
        let stays_open = typing
            && !change.ends_sentence
            && change.commands.last().is_some_and(is_text)
            && !change.commands.iter().any(adds_paragraphs);
        let last = self.done.last().map(|&step| &mut self.steps[step]);
        match last {
            Some(step) if self.open && continues && step.is_continued_by(&change) => {
                step.add(change)
            }
            _ => {
                self.done.push(self.steps.len());
                self.steps.push(Step::new(change));
            }
        }
        self.open = stays_open;
        self.steps.len() as u64 - 1
    }

    fn end_step(&mut self) {
        self.open = false;
    }

    fn undo(&mut self, document: &mut Document) -> Result<Replay, Refusal> {
        let &number = self.done.last().ok_or(Refusal::Nothing)?;
        let step = &self.steps[number];
        let commands: Vec<Command> = step.reverse.iter().rev().cloned().collect();
        let (notices, _) = document.apply_all(&commands)?;
        self.done.pop();
        self.undone.push(number);
        self.open = false;
        Ok(Replay {
            step: number as u64,
            commands,
            notices,
            selection: step.before,
            label: step.label(),
        })
    }

    fn redo(&mut self, document: &mut Document) -> Result<Replay, Refusal> {
        let &number = self.undone.last().ok_or(Refusal::Nothing)?;
        let step = &self.steps[number];
        let commands = step.commands.clone();
        let (notices, _) = document.apply_all(&commands)?;
        self.undone.pop();
        self.done.push(number);
        self.open = false;
        Ok(Replay {
            step: number as u64,
            commands,
            notices,
            selection: step.after,
            label: step.label(),
        })
    }

    fn labels(&self) -> Labels {
        let label = |numbers: &[usize]| numbers.last().map(|&step| self.steps[step].label());
        Labels {
            undo: label(&self.done),
            redo: label(&self.undone),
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

fn adds_paragraphs(command: &Command) -> bool {
    matches!(command, Command::Split { .. } | Command::InsertParas { .. })
}

/// The name of a step, as in "Undo Typing".
fn label(origin: Origin, commands: &[Command]) -> &'static str {
    let any = |test: fn(&Command) -> bool| commands.iter().any(test);
    let splits = any(|c| matches!(c, Command::Split { .. }));
    let inserts = any(|c| matches!(c, Command::InsertParas { .. }));
    let words = any(|c| match c {
        Command::InsertText { .. } => true,
        Command::InsertParas { paras, .. } => paras.iter().any(|para| !para.text.is_empty()),
        _ => false,
    });
    match (origin, commands) {
        (Origin::Paste, _) => "Paste",
        (Origin::Drop, _) => "Drop",
        (_, [Command::Join { .. }]) => "Join Paragraphs",
        _ if any(|c| matches!(c, Command::MoveParas { .. })) => "Move Paragraphs",
        _ if !any(|c| !matches!(c, Command::ChangeKind { .. })) => "Change Type",
        // Enter at the start of a paragraph puts an empty one above it.
        _ if !words && (splits || inserts && is_typing(origin)) => "Split Paragraph",
        _ if words && is_typing(origin) => "Typing",
        _ if words || inserts => "Insert",
        _ if is_typing(origin) && commands.iter().all(is_text) => "Erasing",
        _ => "Delete",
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
