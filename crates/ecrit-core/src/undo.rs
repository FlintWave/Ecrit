// SPDX-License-Identifier: GPL-3.0-or-later
//! What one press of Undo takes back, and how changes are gathered into such steps.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::command::{Command, Origin, RECORD_FORMAT, Record, Refusal, StepId};
use crate::ids::{PartId, SessionId};
use crate::notice::PartNotice;
use crate::paragraph::Spot;
use crate::plan;
use crate::project::{Project, Touched, Unfit};
use crate::steps::{Edit, Side, Step, Steps, end_of_edit, is_before};

/// Typing that starts this long after the last change is a new step.
pub const PAUSE_MS: u64 = 2_000;
/// A run of typing is never longer than this many commands.
pub const MOST_CHANGES: usize = 200;

/// An edit that was just applied, and all that is needed to take it back.
#[derive(Clone, Debug)]
pub struct Change {
    /// Those for the same part stand together.
    pub commands: Vec<Command>,
    /// The commands that take it back, in the order to apply them.
    pub reverse: Vec<Command>,
    pub touched: Touched,
    pub origin: Origin,
    pub now_ms: u64,
    /// The draft that was open.
    pub open: PartId,
    pub before: Spot,
    pub after: Spot,
    /// The space after a finished sentence was just typed.
    pub ends_sentence: bool,
}

/// One step that was just undone or redone.
#[derive(Clone, Debug)]
pub struct Replay {
    pub notices: Vec<PartNotice>,
    /// Nothing when the step left it in a draft that is not open, or where it no longer is.
    pub selection: Option<Spot>,
    pub label: &'static str,
}

/// The names of the steps that Undo and Redo would act on, for menus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Labels {
    pub undo: Option<&'static str>,
    pub redo: Option<&'static str>,
}

/// Remembers changes and takes them back. Undo and redo apply the commands to the project
/// themselves. If the project refuses, neither it nor the provider changes.
///
/// What is next depends on the draft that is open. In reach are that draft, the plan and the project itself.
pub trait UndoProvider {
    /// Takes note of a change that was just applied to this project.
    fn record(&mut self, project: &Project, change: Change);
    /// The next change starts a new step.
    fn end_step(&mut self);
    fn undo(&mut self, project: &mut Project, open: PartId, now_ms: u64)
    -> Result<Replay, Refusal>;
    fn redo(&mut self, project: &mut Project, open: PartId, now_ms: u64)
    -> Result<Replay, Refusal>;
    /// A step that also changes another draft has a name too, though it is refused.
    fn labels(&self, open: PartId) -> Labels;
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
    pub(crate) fn is_next_undo_own(&self, open: PartId) -> bool {
        let next = self.steps.peek(Side::Done, open);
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
        let was_alone = last.commands.len() == 1 && step.ends_in_one_part();
        Some((step.way_back().next()?, was_alone))
    }

    /// Whether more typing carries on where the last step stopped.
    fn is_continued_by(&self, change: &Change) -> bool {
        let (Some(step), Some(last)) = (self.steps.just_written(), self.steps.last()) else {
            return false;
        };
        let part = last.part();
        let goes_on = if change.commands.iter().any(is_field) {
            // Letters in a field do not move the cursor in the document.
            let same = |own| {
                change
                    .commands
                    .iter()
                    .all(|command| is_same_field(own, command))
            };
            last.commands.iter().all(same)
        } else {
            let stopped_at = last.after.selection.cursor;
            let selected = change.before.selection;
            !last.commands.iter().any(is_field)
                && change.before.part == last.after.part
                && (selected.anchor == stopped_at || selected.cursor == stopped_at)
        };
        change.now_ms.saturating_sub(last.now_ms) < PAUSE_MS
            && step.way_back().len() + change.commands.len() <= MOST_CHANGES
            && goes_on
            && change.commands.iter().all(|own| Some(own.part()) == part)
    }

    /// Lets go of every edit that was made before a point, given by the versions that the parts had there.
    pub(crate) fn forget_before(&mut self, point: &BTreeMap<PartId, u64>) {
        let mut left = vec![];
        let mut rest = &self.records[..];
        while !rest.is_empty() {
            let (edit, more) = rest.split_at(end_of_edit(rest, 0));
            if !edit.iter().any(|record| is_before(record, point)) {
                left.extend_from_slice(edit);
            }
            rest = more;
        }
        self.records = left;
        self.steps.forget_before(point);
        self.open = false;
    }

    /// Makes a record for every part that an edit has changed, and says how many.
    fn keep(&mut self, project: &Project, step: Option<StepId>, change: Change) -> usize {
        let count = change.commands.chunk_by(is_same_part).count();
        let mut commands = change.commands;
        for rest in (0..count).rev() {
            let size = commands.chunk_by(is_same_part).next().map_or(0, <[_]>::len);
            let later = commands.split_off(size);
            // Every command has made one version.
            let version = project.version_of(commands[0].part()).unwrap_or_default();
            self.records.push(Arc::new(Record {
                format: RECORD_FORMAT,
                session: self.session,
                seq: self.written,
                rest: rest as u32,
                base: version - size as u64,
                origin: change.origin,
                now_ms: change.now_ms,
                step,
                open: change.open,
                before: change.before,
                after: change.after,
                commands: std::mem::replace(&mut commands, later),
            }));
            self.written += 1;
        }
        count
    }

    /// Applies the commands of a step one way or the other, and records that.
    fn replay(
        &mut self,
        project: &mut Project,
        side: Side,
        open: PartId,
        now_ms: u64,
    ) -> Result<Replay, Refusal> {
        let step = self.steps.next(side, open)?;
        let (id, label, touched) = (step.id(), step.label(), step.touched());
        let (origin, before, after, commands): (_, _, _, Vec<Command>) = match side {
            Side::Done => (
                Origin::Undo,
                step.after(),
                step.before(),
                step.way_back().cloned().collect(),
            ),
            Side::Undone => (
                Origin::Redo,
                step.before(),
                step.after(),
                step.commands().cloned().collect(),
            ),
        };
        let mut notices = Vec::with_capacity(commands.len());
        let tell = |notice| notices.push(notice);
        let applied = project.replay(commands.iter(), touched, before, after, tell);
        applied.map_err(Unfit::refusal)?;
        self.open = false;
        let change = Change {
            commands,
            reverse: vec![],
            touched,
            origin,
            now_ms,
            open,
            before,
            after,
            ends_sentence: false,
        };
        let count = self.keep(project, Some(id), change);
        let records = &self.records[self.records.len() - count..];
        self.steps.moved(side, Edit { records, touched });
        let is_there =
            |spot: &Spot| project.is_in_reach(spot.part, open) && project.check(*spot).is_ok();
        Ok(Replay {
            notices,
            selection: Some(after).filter(is_there),
            label,
        })
    }
}

impl UndoProvider for UndoLog {
    fn record(&mut self, project: &Project, mut change: Change) {
        let touched = change.touched;
        let reverse = std::mem::take(&mut change.reverse);
        if change.commands.iter().any(Command::is_no_step) {
            self.open = false;
            let count = self.keep(project, None, change);
            let records = &self.records[self.records.len() - count..];
            return self.steps.wrote(Edit { records, touched }, reverse, false);
        }
        let typing = is_typing(change.origin);
        let is_field = change.commands.iter().all(is_field);
        let continues = typing && (is_field || change.commands.iter().all(is_text));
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
        let stays = is_field || stays_in_line(&change.commands);
        self.open = typing && !change.ends_sentence && stays;
        let count = self.keep(project, Some(id), change);
        let records = &self.records[self.records.len() - count..];
        self.open &= count == 1;
        self.steps
            .wrote(Edit { records, touched }, reverse, joined.is_some());
    }

    fn end_step(&mut self) {
        self.open = false;
    }

    fn undo(
        &mut self,
        project: &mut Project,
        open: PartId,
        now_ms: u64,
    ) -> Result<Replay, Refusal> {
        self.replay(project, Side::Done, open, now_ms)
    }

    fn redo(
        &mut self,
        project: &mut Project,
        open: PartId,
        now_ms: u64,
    ) -> Result<Replay, Refusal> {
        self.replay(project, Side::Undone, open, now_ms)
    }

    fn labels(&self, open: PartId) -> Labels {
        let label = |side| self.steps.peek(side, open).ok().map(Step::label);
        Labels {
            undo: label(Side::Done),
            redo: label(Side::Undone),
        }
    }
}

fn is_same_part(one: &Command, other: &Command) -> bool {
    one.part() == other.part()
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

fn is_field(command: &Command) -> bool {
    matches!(command, Command::SetField { .. })
}

/// Whether both change the same field.
fn is_same_field(one: &Command, other: &Command) -> bool {
    let name = |command| match command {
        &Command::SetField { part, ref name, .. } => Some((part, name.to_ascii_lowercase())),
        _ => None,
    };
    name(one).is_some() && name(one) == name(other)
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
pub(crate) fn label(records: &[Arc<Record>], touched: Touched) -> &'static str {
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
    if commands.clone().all(is_field) {
        return plan::label(touched.draft.is_some(), commands);
    }
    let commands: Vec<&Command> = commands.filter(|command| !is_field(command)).collect();
    let any = |test: fn(&Command) -> bool| commands.iter().any(|command| test(command));
    if let [Command::Join { .. }] = commands[..] {
        return "Join Paragraphs";
    }
    if any(|c| matches!(c, Command::MoveParas { .. })) {
        let is_scene = first.origin == Origin::StoryMap;
        return if is_scene {
            "Move Scene"
        } else {
            "Move Paragraphs"
        };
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
