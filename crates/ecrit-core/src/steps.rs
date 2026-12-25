// SPDX-License-Identifier: GPL-3.0-or-later
//! The undo steps of a script, in memory: those that undo takes back, those that redo repeats, and those
//! set aside. A history can be known from some point on, with the part before it still on the disk.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use crate::command::{Command, Origin, Record, Refusal, StepId};
use crate::paragraph::Selection;
use crate::undo::label;

/// When fewer edits than this are left for undo, the ones before them are wanted, unless something else
/// is asked for.
pub const NEAR_THE_OLDEST: usize = 1_000;

/// What one press of Undo takes back.
#[derive(Clone, Debug)]
pub struct Step {
    id: StepId,
    /// The edits that made it, in order. There is at least one.
    records: Vec<Arc<Record>>,
    /// The commands that take the step back, one for each of its commands, the one to apply first
    /// standing last.
    reverse: Vec<Command>,
    set_aside: bool,
    /// The step is older than what is known of the history. An undo or a redo in the known part has told
    /// everything about it except what kind of edit it was, so only its name is uncertain.
    is_stand_in: bool,
}

impl Step {
    pub fn id(&self) -> StepId {
        self.id
    }

    /// The edits the step was made by, in order.
    pub fn records(&self) -> &[Arc<Record>] {
        &self.records
    }

    /// The commands of all its edits, in order.
    pub fn commands(&self) -> impl Iterator<Item = &Command> {
        self.records.iter().flat_map(|record| &record.commands)
    }

    /// The commands that take it back, in the order to apply them.
    pub fn way_back(&self) -> impl Iterator<Item = &Command> {
        self.reverse.iter().rev()
    }

    pub fn before(&self) -> Selection {
        self.records[0].before
    }

    pub fn after(&self) -> Selection {
        self.records[self.records.len() - 1].after
    }

    pub fn label(&self) -> &'static str {
        label(&self.records)
    }

    /// The step was undone, and then something else was written. Redo no longer reaches it.
    pub fn is_set_aside(&self) -> bool {
        self.set_aside
    }

    fn put_aside(mut self) -> Self {
        self.set_aside = true;
        self
    }
}

/// Why a stretch of history does not fit to what is known already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Misfit {
    /// It was made to another version of the script.
    Version,
    /// The script refuses one of its commands.
    Refused(Refusal),
    /// It has no commands.
    Empty,
    /// It selects something that is not in the script.
    Selection,
    /// It takes back or repeats a step that is not next in line, or does so in another way.
    Step,
    /// It goes over the script more often than any edit that a session makes.
    TooMuch,
}

impl From<Refusal> for Misfit {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

impl std::fmt::Display for Misfit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Version => f.write_str("It belongs to another version of the script."),
            Self::Refused(refusal) => write!(f, "The script refuses it. {refusal}"),
            Self::Empty => f.write_str("It changes nothing."),
            Self::Selection => f.write_str("It selects something that is not in the script."),
            Self::Step => f.write_str("It does not follow from the steps before it."),
            Self::TooMuch => f.write_str("It does more than one edit can do."),
        }
    }
}

impl std::error::Error for Misfit {}

/// What the known part of a history did to steps that were made before it.
#[derive(Clone, Debug, Default)]
struct Before {
    /// Steps from before that were taken back, in that order.
    taken: Vec<StepId>,
    /// Steps from before that were already taken back and then repeated, in that order.
    repeated: Vec<StepId>,
    /// Something was written, so that redo no longer reaches anything from before.
    cleared: bool,
    joins: Option<Joins>,
}

/// The known part begins with an edit of this step, which may have begun before.
#[derive(Clone, Copy, Debug)]
struct Joins {
    id: StepId,
    /// It was taken back in the known part, and that told what the whole of it is.
    is_whole: bool,
}

impl Joins {
    /// Whether this is the step, and some of it may be missing.
    fn is_part_of(joins: Option<Self>, id: StepId) -> bool {
        joins.is_some_and(|joins| joins.id == id && !joins.is_whole)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Steps {
    /// The steps that Undo takes back. The next one stands last.
    done: VecDeque<Step>,
    /// The steps that Redo brings back. The next one stands last.
    undone: Vec<Step>,
    aside: VecDeque<Step>,
    /// The very last edit, whoever made it.
    last: Option<Arc<Record>>,
    /// The version of the script from which on the history is known.
    start: u64,
    /// Nothing comes before that, or nothing that can still be had.
    is_first: bool,
    /// When fewer edits than this are left for undo, the ones before them are wanted. A large one counts for
    /// several.
    near: usize,
    before: Before,
}

impl Steps {
    pub(crate) fn new(start: u64, is_first: bool) -> Self {
        Self {
            done: VecDeque::new(),
            undone: vec![],
            aside: VecDeque::new(),
            last: None,
            start,
            is_first,
            near: NEAR_THE_OLDEST,
            before: Before::default(),
        }
    }

    pub(crate) fn set_near(&mut self, edits: usize) {
        self.near = edits;
    }

    pub(crate) fn start(&self) -> u64 {
        self.start
    }

    pub(crate) fn last(&self) -> Option<&Arc<Record>> {
        self.last.as_ref()
    }

    /// Every known step in the order they were made.
    pub(crate) fn all(&self) -> Vec<&Step> {
        let mut all: Vec<&Step> = self.done.iter().collect();
        all.extend(self.undone.iter().chain(&self.aside));
        all.sort_by_key(|step| step.records[0].base);
        all
    }

    pub(crate) fn next_undo(&self) -> Result<&Step, Refusal> {
        match self.done.back() {
            // The rest of it may still be on the disk.
            Some(step) if !self.is_first && Joins::is_part_of(self.before.joins, step.id) => {
                Err(Refusal::NotYet)
            }
            Some(step) => Ok(step),
            None if self.is_first => Err(Refusal::Nothing),
            None => Err(Refusal::NotYet),
        }
    }

    pub(crate) fn next_redo(&self) -> Result<&Step, Refusal> {
        let is_known = self.is_first || self.before.cleared;
        self.undone.last().ok_or(if is_known {
            Refusal::Nothing
        } else {
            Refusal::NotYet
        })
    }

    /// The step that the very last edit belongs to, if that edit was not made by undo or redo.
    pub(crate) fn just_written(&self) -> Option<&Step> {
        let (step, last) = (self.done.back()?, self.last.as_ref()?);
        let is_last = step
            .records
            .last()
            .is_some_and(|own| Arc::ptr_eq(own, last));
        is_last.then_some(step)
    }

    /// Undo is close to the oldest step that is known, and there are more.
    pub(crate) fn wants_older(&self) -> bool {
        let mut edits = 0;
        let is_far = self.done.iter().any(|step| {
            edits += step
                .records
                .iter()
                .map(|record| record.weight())
                .sum::<usize>();
            edits >= self.near
        });
        // However few are asked for, the rest of a step that has begun before is always wanted.
        !self.is_first && (!is_far || self.next_undo().is_err())
    }

    /// Whether undo and redo can go on from here just as if all of the history were known.
    pub(crate) fn is_settled(&self) -> bool {
        let mut in_reach = self.done.iter().chain(&self.undone);
        self.is_first
            || self.before.cleared && !self.wants_older() && !in_reach.any(|step| step.is_stand_in)
    }

    /// Whatever comes before cannot be had any more.
    pub(crate) fn set_first(&mut self) {
        self.is_first = true;
    }

    /// Takes note of an edit. `reverse` takes it back, in the order to apply. An edit that belongs to no
    /// step leaves undo and redo alone.
    pub(crate) fn wrote(&mut self, record: Arc<Record>, reverse: Vec<Command>, joins: bool) {
        if let Some(id) = record.step {
            let aside = self.undone.drain(..).map(Step::put_aside);
            self.aside.extend(aside);
            if self.last.is_none() {
                self.before.joins = Some(Joins {
                    id,
                    is_whole: false,
                });
            }
            self.before.cleared = true;
            let reverse = reverse.into_iter().rev();
            match self.done.back_mut() {
                Some(step) if joins => {
                    step.records.push(Arc::clone(&record));
                    step.reverse.extend(reverse);
                }
                _ => self.done.push_back(Step {
                    id,
                    records: vec![Arc::clone(&record)],
                    reverse: reverse.collect(),
                    set_aside: false,
                    is_stand_in: false,
                }),
            }
        }
        self.last = Some(record);
    }

    /// Takes note that the next step was taken back by this record.
    pub(crate) fn undid(&mut self, record: Arc<Record>) {
        self.undone.extend(self.done.pop_back());
        self.last = Some(record);
    }

    /// Takes note that the next step was repeated by this record.
    pub(crate) fn redid(&mut self, record: Arc<Record>) {
        self.done.extend(self.undone.pop());
        self.last = Some(record);
    }

    /// Whether an edit that is read back carries on the step of the edit before it.
    pub(crate) fn is_joined_by(&self, record: &Record) -> bool {
        self.just_written()
            .is_some_and(|step| record.step == Some(step.id))
    }

    /// Whether an undo or redo that is read back can come next.
    pub(crate) fn can_replay(&self, record: &Record) -> bool {
        let Some(id) = record.step else {
            return false;
        };
        let is_undo = record.origin == Origin::Undo;
        let next = if is_undo {
            self.done.back()
        } else {
            self.undone.last()
        };
        let Some(step) = next else {
            return !self.is_first && (is_undo || !self.before.cleared);
        };
        if step.id != id {
            return false;
        }
        let given = &record.commands[..];
        if !is_undo {
            return step.commands().eq(given) && has_selections(step, record.before, record.after);
        }
        // A step that began before the known part is taken back whole, and so by more commands than are
        // known of it.
        let known = step.reverse.len();
        let is_whole = known == given.len();
        let is_part = !self.is_first && Joins::is_part_of(self.before.joins, id);
        let is_rest = is_part && known < given.len();
        (is_whole || is_rest)
            && step.way_back().eq(&given[..known])
            && step.after() == record.before
            && (is_rest || step.before() == record.after)
    }

    /// Takes note of an undo or redo that was read back, that [`Steps::can_replay`] has allowed and that
    /// was applied. `reverse` takes it back.
    pub(crate) fn replayed(&mut self, record: Arc<Record>, reverse: Vec<Command>) {
        let Some(id) = record.step else {
            return;
        };
        if record.origin == Origin::Undo {
            let known = self.done.back().map_or(0, |step| step.reverse.len());
            if known == record.commands.len() {
                // It was taken back by just what is known of it, so it did not begin before.
                if Joins::is_part_of(self.before.joins, id) {
                    self.before.joins = None;
                }
                return self.undid(record);
            }
            // What takes a step back tells the whole of it, except what kind of edit it was.
            let mut made = Record {
                before: record.after,
                after: record.before,
                commands: reverse,
                ..Record::clone(&record)
            };
            let part = self.done.pop_back();
            if let Some(part) = &part {
                made.take_after(&part.records[0]);
                self.before.joins = Some(Joins { id, is_whole: true });
            } else {
                self.before.taken.push(id);
            }
            self.undone.push(Step {
                id,
                records: vec![Arc::new(made)],
                reverse: record.commands.iter().rev().cloned().collect(),
                set_aside: false,
                is_stand_in: part.is_none(),
            });
        } else if self.undone.is_empty() {
            self.before.repeated.push(id);
            self.done.push_back(Step {
                id,
                records: vec![Arc::clone(&record)],
                reverse: reverse.into_iter().rev().collect(),
                set_aside: false,
                is_stand_in: true,
            });
        } else {
            return self.redid(record);
        }
        self.last = Some(record);
    }

    /// Adds what came directly before. If it does not fit, nothing changes.
    pub(crate) fn put_before(&mut self, mut older: Self) -> Result<(), Misfit> {
        self.check_before(&older)?;
        let before = std::mem::take(&mut self.before);

        // The step that goes on from there into here.
        let mut joins = if older.last.is_some() {
            older.before.joins
        } else {
            before.joins
        };
        let mut head = None;
        if older.is_joined(before.joins) {
            head = older.done.pop_back();
        }
        if let (Some(ours), Some(mut head)) = (before.joins, head) {
            if let Some(theirs) = joins.as_mut().filter(|theirs| theirs.id == ours.id) {
                theirs.is_whole = ours.is_whole;
            }
            if let Some(rest) = self.done.front_mut().filter(|_| !ours.is_whole) {
                std::mem::swap(&mut head, rest);
                rest.records.append(&mut head.records);
                rest.reverse.append(&mut head.reverse);
            }
        }

        // Steps from there that were taken back or repeated here. They are here already, and lack only
        // what kind of edit they were.
        let mut taken = older.before.taken;
        let mut repeated = older.before.repeated;
        let mut originals = HashMap::new();
        for (ids, from, unknown) in [
            (before.taken, Popped::Done, &mut taken),
            (before.repeated, Popped::Undone, &mut repeated),
        ] {
            for id in ids {
                let step = match from {
                    Popped::Done => older.done.pop_back(),
                    Popped::Undone => older.undone.pop(),
                };
                let Some(step) = step else {
                    unknown.push(id);
                    continue;
                };
                if let Some(joins) = joins.as_mut().filter(|joins| joins.id == id) {
                    joins.is_whole = true;
                }
                if !step.is_stand_in {
                    originals.insert(id, step);
                }
            }
        }
        if !originals.is_empty() {
            let here = self.done.iter_mut().chain(&mut self.undone);
            for step in here.chain(&mut self.aside).filter(|s| s.is_stand_in) {
                if let Some(original) = originals.get(&step.id) {
                    Arc::make_mut(&mut step.records[0]).take_after(&original.records[0]);
                    step.is_stand_in = false;
                }
            }
        }

        if before.cleared {
            let aside = older.undone.drain(..).map(Step::put_aside);
            older.aside.extend(aside);
        }
        older.undone.append(&mut self.undone);
        self.undone = older.undone;
        for (theirs, ours) in [(older.aside, &mut self.aside), (older.done, &mut self.done)] {
            ours.reserve(theirs.len());
            for step in theirs.into_iter().rev() {
                ours.push_front(step);
            }
        }
        self.last = self.last.take().or(older.last);
        self.start = older.start;
        self.is_first = older.is_first;
        self.before = Before {
            taken,
            repeated,
            cleared: before.cleared || older.before.cleared,
            joins,
        };
        Ok(())
    }

    /// Whether the step that another stretch begins with began in this one.
    fn is_joined(&self, joins: Option<Joins>) -> bool {
        let written = self.just_written();
        written.is_some_and(|step| joins.is_some_and(|joins| joins.id == step.id))
    }

    fn check_before(&self, older: &Self) -> Result<(), Misfit> {
        let stand_ins = if self.before.taken.is_empty() && self.before.repeated.is_empty() {
            HashMap::new()
        } else {
            let here = self.done.iter().chain(&self.undone).chain(&self.aside);
            let here = here.filter(|step| step.is_stand_in);
            here.map(|step| (step.id, step)).collect()
        };
        let fits = |id: &StepId, step: Option<&Step>, may_be_older: bool| match step {
            Some(step) => {
                step.id == *id
                    && stand_ins.get(id).is_some_and(|stand_in| {
                        // Of a step that went on for long only a part may stand there.
                        let whole: Vec<&Command> = stand_in.commands().collect();
                        let part: Vec<&Command> = step.commands().collect();
                        whole.windows(part.len().max(1)).any(|some| some == part)
                    })
            }
            None => may_be_older,
        };
        let mut done = older.done.iter().rev();
        if older.is_joined(self.before.joins) {
            done.next();
        }
        let mut undone = older.undone.iter().rev();
        let is_open = !older.is_first;
        let mut taken = self.before.taken.iter();
        let mut repeated = self.before.repeated.iter();
        if taken.all(|id| fits(id, done.next(), is_open))
            && repeated.all(|id| fits(id, undone.next(), is_open && !older.before.cleared))
        {
            Ok(())
        } else {
            Err(Misfit::Step)
        }
    }

    /// Lets go of everything that was written before a version of the script. Of a step that was going on
    /// at that point, the later part is left.
    pub(crate) fn forget_before(&mut self, version: u64) {
        let shorten = |step: &mut Step| {
            let gone = step.records.iter().take_while(|r| r.base < version);
            let (records, commands) = gone.fold((0, 0), |(n, c), r| (n + 1, c + r.commands.len()));
            step.records.drain(..records);
            step.reverse.drain(..commands.min(step.reverse.len()));
            !step.records.is_empty()
        };
        self.done.retain_mut(shorten);
        self.undone.retain_mut(shorten);
        self.aside.retain_mut(shorten);
        self.last = self.last.take().filter(|record| record.base >= version);
        self.start = self.start.max(version);
        self.is_first = true;
        self.before = Before {
            cleared: true,
            ..Before::default()
        };
    }
}

impl Record {
    /// Takes over from the edit that began a step when and by what it was made.
    fn take_after(&mut self, original: &Self) {
        self.session = original.session;
        self.seq = original.seq;
        self.base = original.base;
        self.origin = original.origin;
        self.now_ms = original.now_ms;
    }
}

/// Which steps of an older stretch a newer one has reached.
enum Popped {
    Done,
    Undone,
}

fn has_selections(step: &Step, before: Selection, after: Selection) -> bool {
    step.before() == before && step.after() == after
}
