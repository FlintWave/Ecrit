// SPDX-License-Identifier: GPL-3.0-or-later
//! The undo steps of a project, in memory: those that undo takes back, those that redo repeats, and those
//! set aside. A history can be known from some point on, with the part before it still on the disk.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use crate::command::{Command, Record, Refusal, StepId};
use crate::ids::PartId;
use crate::paragraph::Spot;
use crate::project::Touched;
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
    touched: Touched,
    /// When it was made, on the clock of [`Steps`].
    made: i64,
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
    pub fn way_back(&self) -> impl ExactSizeIterator<Item = &Command> {
        self.reverse.iter().rev()
    }

    /// What it has to do with. This decides from where undo reaches it.
    pub fn touched(&self) -> Touched {
        self.touched
    }

    pub fn before(&self) -> Spot {
        self.records[0].before
    }

    pub fn after(&self) -> Spot {
        self.last().after
    }

    pub fn label(&self) -> &'static str {
        label(&self.records, self.touched)
    }

    fn last(&self) -> &Record {
        &self.records[self.records.len() - 1]
    }

    /// Whether its last edit changed one part and no other.
    pub(crate) fn ends_in_one_part(&self) -> bool {
        let above = self.records.iter().rev().nth(1);
        above.is_none_or(|record| record.rest == 0)
    }

    /// Whether an edit goes on with this step. Only typing does, in the same part and with the same draft open.
    pub(crate) fn is_joined_by(&self, record: &Record) -> bool {
        let last = self.last();
        record.step == Some(self.id)
            && record.rest == 0
            && self.ends_in_one_part()
            && record.part() == last.part()
            && record.open == last.open
    }

    /// The step was undone, and then something else was written. Redo no longer reaches it.
    pub fn is_set_aside(&self) -> bool {
        self.set_aside
    }
}

/// Why a stretch of history does not fit to what is known already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Misfit {
    /// It was made to another version of the part, or of the project.
    Version,
    /// The project refuses one of its commands.
    Refused(Refusal),
    /// It has no commands.
    Empty,
    /// It selects something that is not in the project.
    Selection,
    /// It takes back or repeats a step that is not next in line, or does so in another way. Or it goes on with a step
    /// that no edit like it can go on with.
    Step,
    /// It is a piece of an edit of several parts, and the pieces do not belong together.
    Torn,
}

impl From<Refusal> for Misfit {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

impl std::fmt::Display for Misfit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Version => f.write_str("It belongs to another version of the project."),
            Self::Refused(refusal) => write!(f, "The project refuses it. {refusal}"),
            Self::Empty => f.write_str("It changes nothing."),
            Self::Selection => f.write_str("It selects something that is not in the project."),
            Self::Step => f.write_str("It does not follow from the steps before it."),
            Self::Torn => f.write_str("It is a piece of an edit that is not whole."),
        }
    }
}

impl std::error::Error for Misfit {}

/// An edit as it stands in the history: a record for each part that it changes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Edit<'a> {
    /// There is at least one, and the last one ends the edit.
    pub records: &'a [Arc<Record>],
    pub touched: Touched,
}

impl<'a> Edit<'a> {
    pub(crate) fn last(self) -> &'a Arc<Record> {
        &self.records[self.records.len() - 1]
    }

    pub(crate) fn commands(self) -> impl DoubleEndedIterator<Item = &'a Command> + Clone {
        self.records.iter().flat_map(|record| &record.commands)
    }
}

/// Where a step stands: undo takes it back next, or redo repeats it next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Done,
    Undone,
}

impl Side {
    fn other(self) -> Self {
        match self {
            Self::Done => Self::Undone,
            Self::Undone => Self::Done,
        }
    }
}

/// The steps that have to be gone through in turn. The plan and the project itself have one lane together,
/// because undo always reaches all of them, and every draft has its own. A step that changes both stands in both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LaneId {
    Shared,
    Draft(PartId),
}

impl Touched {
    fn lanes(self) -> impl Iterator<Item = LaneId> {
        let shared = self.shared.then_some(LaneId::Shared);
        shared.into_iter().chain(self.draft.map(LaneId::Draft))
    }
}

/// A step in a lane.
#[derive(Clone, Copy, Debug)]
struct Turn {
    /// When it was last done or undone. In a lane it only goes up.
    at: i64,
    /// Its number among all steps.
    step: i64,
}

#[derive(Clone, Debug, Default)]
struct Lane {
    /// The steps that Undo takes back. The next one stands last.
    done: VecDeque<Turn>,
    /// The steps that Redo brings back. The next one stands last.
    undone: VecDeque<Turn>,
    /// Redo no longer reaches anything from before the known part.
    cleared: bool,
    /// So many of these steps are only known from an undo or a redo.
    stand_ins: usize,
}

impl Lane {
    fn side(&self, side: Side) -> &VecDeque<Turn> {
        match side {
            Side::Done => &self.done,
            Side::Undone => &self.undone,
        }
    }

    fn side_mut(&mut self, side: Side) -> &mut VecDeque<Turn> {
        match side {
            Side::Done => &mut self.done,
            Side::Undone => &mut self.undone,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Lanes {
    shared: Lane,
    drafts: BTreeMap<PartId, Lane>,
}

impl Lanes {
    fn get(&self, id: LaneId) -> Option<&Lane> {
        match id {
            LaneId::Shared => Some(&self.shared),
            LaneId::Draft(part) => self.drafts.get(&part),
        }
    }

    fn get_mut(&mut self, id: LaneId) -> &mut Lane {
        match id {
            LaneId::Shared => &mut self.shared,
            LaneId::Draft(part) => self.drafts.entry(part).or_default(),
        }
    }

    fn ids(&self) -> Vec<LaneId> {
        let drafts = self.drafts.keys().map(|part| LaneId::Draft(*part));
        [LaneId::Shared].into_iter().chain(drafts).collect()
    }

    fn is_cleared(&self, id: LaneId) -> bool {
        self.get(id).is_some_and(|lane| lane.cleared)
    }
}

/// What the known part of a history did to steps that were made before it.
#[derive(Clone, Copy, Debug)]
enum Event {
    /// Something was written, so that redo no longer reaches anything from before in this lane.
    Cleared(LaneId),
    /// The step that was next on this side, while this draft was open, went over to the other side.
    Moved { step: i64, side: Side, open: PartId },
}

/// The known part begins with an edit of this step, which may have begun before.
#[derive(Clone, Copy, Debug)]
struct Joins {
    step: i64,
    /// It was taken back in the known part, and that told what the whole of it is.
    is_whole: bool,
}

/// Nobody knows yet when a step was made that is only known from an undo or a redo.
const LONG_AGO: i64 = i64::MIN;

#[derive(Clone, Debug)]
pub(crate) struct Steps {
    /// Every known step. One that was set aside is in no lane.
    all: VecDeque<Step>,
    /// The number of the first of them. It goes down when older ones come in front, so that numbers stay good.
    first: i64,
    lanes: Lanes,
    /// Goes up with every new step, undo and redo.
    clock: i64,
    /// What the clock said at the start of the known part.
    dawn: i64,
    /// The very last record, whoever made it.
    last: Option<Arc<Record>>,
    /// The step that the very last edit belongs to, if that edit was not made by undo or redo.
    written: Option<i64>,
    /// The version of every part from which on the history is known.
    start: BTreeMap<PartId, u64>,
    /// Nothing comes before that, or nothing that can still be had.
    is_first: bool,
    /// When fewer edits than this are left for undo, the ones before them are wanted. A large one counts for
    /// several.
    near: usize,
    /// In the order in which it happened.
    events: Vec<Event>,
    joins: Option<Joins>,
}

impl Steps {
    pub(crate) fn new(start: BTreeMap<PartId, u64>, is_first: bool) -> Self {
        Self {
            all: VecDeque::new(),
            first: 0,
            lanes: Lanes::default(),
            clock: 0,
            dawn: 0,
            last: None,
            written: None,
            start,
            is_first,
            near: NEAR_THE_OLDEST,
            events: vec![],
            joins: None,
        }
    }

    /// Forgets everything. It begins with the project as it is now, in which these parts have changed since it began before.
    pub(crate) fn begin_anew(&mut self, changed: impl Iterator<Item = (PartId, u64)>) {
        let mut start = std::mem::take(&mut self.start);
        start.extend(changed);
        *self = Self {
            near: self.near,
            ..Self::new(start, false)
        };
    }

    pub(crate) fn set_near(&mut self, edits: usize) {
        self.near = edits;
    }

    pub(crate) fn start(&self) -> &BTreeMap<PartId, u64> {
        &self.start
    }

    pub(crate) fn last(&self) -> Option<&Arc<Record>> {
        self.last.as_ref()
    }

    /// Every known step in the order they were made. Those that only an undo or a redo has told of come first.
    pub(crate) fn all(&self) -> Vec<&Step> {
        let mut all: Vec<&Step> = self.all.iter().collect();
        all.sort_by_key(|step| step.made);
        all
    }

    fn step(&self, number: i64) -> &Step {
        &self.all[(number - self.first) as usize]
    }

    fn step_mut(&mut self, number: i64) -> &mut Step {
        &mut self.all[(number - self.first) as usize]
    }

    fn tick(&mut self) -> i64 {
        self.clock += 1;
        self.clock - 1
    }

    /// The step in reach that was done or undone last. An older one that is not known was so before all of these.
    fn top(&self, side: Side, open: PartId) -> Option<i64> {
        let own = self.lanes.get(LaneId::Draft(open));
        let lanes = [Some(&self.lanes.shared), own].into_iter().flatten();
        let tops = lanes.filter_map(|lane| lane.side(side).back());
        tops.max_by_key(|turn| turn.at).map(|turn| turn.step)
    }

    /// The next step on a side, also when it cannot go because it changes another draft as well.
    pub(crate) fn peek(&self, side: Side, open: PartId) -> Result<&Step, Refusal> {
        let is_known = self.is_first
            || side == Side::Undone
                && self.lanes.shared.cleared
                && self.lanes.is_cleared(LaneId::Draft(open));
        match self.top(side, open) {
            // The rest of it may still be on the disk.
            Some(number) if self.is_part(number) => Err(Refusal::NotYet),
            Some(number) => Ok(self.step(number)),
            None if is_known => Err(Refusal::Nothing),
            None => Err(Refusal::NotYet),
        }
    }

    pub(crate) fn next(&self, side: Side, open: PartId) -> Result<&Step, Refusal> {
        let step = self.peek(side, open)?;
        let other = step.touched.draft.filter(|draft| *draft != open);
        other.map_or(Ok(step), |draft| Err(Refusal::OtherDraft(draft)))
    }

    /// Whether some of a step may be missing.
    fn is_part(&self, number: i64) -> bool {
        let is_open = |joins: Joins| joins.step == number && !joins.is_whole;
        !self.is_first && self.joins.is_some_and(is_open)
    }

    /// The step that the very last edit belongs to, if that edit was not made by undo or redo.
    pub(crate) fn just_written(&self) -> Option<&Step> {
        self.written.map(|number| self.step(number))
    }

    /// Whether undo and redo cannot go on from here for long as if all of the history were known. That is so when
    /// undo is close to the oldest step that is known, and when redo may still reach one that is not.
    pub(crate) fn wants_older(&self, open: PartId) -> bool {
        if self.is_first {
            return false;
        }
        let shared = &self.lanes.shared;
        let Some(own) = self.lanes.get(LaneId::Draft(open)) else {
            return true;
        };
        let is_known = |lane: &Lane| lane.cleared && lane.stand_ins == 0;
        // However few are asked for, the rest of a step that has begun before is always wanted.
        if !is_known(shared) || !is_known(own) || self.peek(Side::Done, open).is_err() {
            return true;
        }
        let own = own.done.iter().map(|turn| self.step(turn.step));
        let own = own.filter(|step| !step.touched.shared);
        let shared = shared.done.iter().map(|turn| self.step(turn.step));
        let mut edits = 0;
        let is_far = own.chain(shared).any(|step| {
            let weights = step.records.iter().map(|record| record.weight());
            edits += weights.sum::<usize>();
            edits >= self.near
        });
        !is_far
    }

    /// Whatever comes before cannot be had any more.
    pub(crate) fn set_first(&mut self) {
        self.is_first = true;
    }

    /// Takes note of an edit. `reverse` takes it back, in the order to apply. An edit that belongs to no
    /// step leaves undo and redo alone.
    pub(crate) fn wrote(&mut self, edit: Edit, reverse: Vec<Command>, joins: bool) {
        let newest = edit.last();
        let joined = self.written.take().filter(|_| joins);
        if let Some(id) = newest.step {
            for lane in [LaneId::Shared, LaneId::Draft(newest.open)] {
                self.set_aside(lane, i64::MAX);
            }
            if let Some(draft) = edit.touched.draft.filter(|draft| *draft != newest.open) {
                self.set_aside(LaneId::Draft(draft), i64::MAX);
            }
            let reverse = reverse.into_iter().rev();
            let number = if let Some(number) = joined {
                let step = self.step_mut(number);
                step.records.extend_from_slice(edit.records);
                step.reverse.extend(reverse);
                number
            } else {
                let made = self.tick();
                self.add(
                    Step {
                        id,
                        records: edit.records.to_vec(),
                        reverse: reverse.collect(),
                        touched: edit.touched,
                        made,
                        set_aside: false,
                        is_stand_in: false,
                    },
                    Side::Done,
                    made,
                )
            };
            // Only one part can be typed in.
            if self.last.is_none() && edit.records.len() == 1 {
                self.joins = Some(Joins {
                    step: number,
                    is_whole: false,
                });
            }
            self.written = Some(number);
        }
        self.last = Some(Arc::clone(newest));
    }

    /// Adds a step to its lanes and gives its number.
    fn add(&mut self, step: Step, side: Side, at: i64) -> i64 {
        let number = self.first + self.all.len() as i64;
        for id in step.touched.lanes() {
            let lane = self.lanes.get_mut(id);
            lane.side_mut(side).push_back(Turn { at, step: number });
            lane.stand_ins += usize::from(step.is_stand_in);
        }
        self.all.push_back(step);
        number
    }

    /// Takes the next step of a side out of its lanes.
    fn take_out(&mut self, number: i64, side: Side) {
        let step = &self.all[(number - self.first) as usize];
        for id in step.touched.lanes() {
            let lane = self.lanes.get_mut(id);
            let turn = lane.side_mut(side).pop_back();
            debug_assert_eq!(turn.map(|turn| turn.step), Some(number));
            lane.stand_ins -= usize::from(step.is_stand_in);
        }
    }

    /// Redo no longer reaches what was undone in a lane up to a point in time, with everything that builds on it.
    fn set_aside(&mut self, lane: LaneId, until: i64) {
        // While someone types there is nothing to do here.
        let own = self.lanes.get(lane);
        if own.is_some_and(|own| own.cleared && own.undone.is_empty()) {
            return;
        }
        for number in self.cut(Side::Undone, lane, until) {
            self.step_mut(number).set_aside = true;
        }
    }

    /// Takes everything out that went to this side of a lane up to a point in time. What stands before a step in
    /// another lane of it goes too, because it can only be reached through that step.
    fn cut(&mut self, side: Side, lane: LaneId, until: i64) -> Vec<i64> {
        let mut gone = vec![];
        let mut todo = vec![(lane, until)];
        while let Some((id, until)) = todo.pop() {
            let lane = self.lanes.get_mut(id);
            if side == Side::Undone && !lane.cleared {
                lane.cleared = true;
                self.events.push(Event::Cleared(id));
            }
            let turns = lane.side_mut(side);
            let count = turns.partition_point(|turn| turn.at <= until);
            let turns: Vec<Turn> = turns.drain(..count).collect();
            for turn in turns {
                let step = &self.all[(turn.step - self.first) as usize];
                lane.stand_ins -= usize::from(step.is_stand_in);
                gone.push(turn.step);
                let others = step.touched.lanes().filter(|other| *other != id);
                todo.extend(others.map(|other| (other, turn.at)));
            }
        }
        gone.sort_unstable();
        gone.dedup();
        gone
    }

    /// Takes note that the next step of a side went over to the other one.
    pub(crate) fn moved(&mut self, side: Side, edit: Edit) {
        let newest = edit.last();
        if let Some(number) = self.top(side, newest.open) {
            self.move_over(number, side);
        }
        self.last = Some(Arc::clone(newest));
        self.written = None;
    }

    fn move_over(&mut self, number: i64, side: Side) {
        self.take_out(number, side);
        let at = self.tick();
        let step = &self.all[(number - self.first) as usize];
        for id in step.touched.lanes() {
            let lane = self.lanes.get_mut(id);
            lane.side_mut(side.other())
                .push_back(Turn { at, step: number });
            lane.stand_ins += usize::from(step.is_stand_in);
        }
    }

    /// Whether an undo or redo that is read back can come next.
    pub(crate) fn can_replay(&self, side: Side, edit: Edit) -> bool {
        let (first, last) = (&edit.records[0], edit.last());
        let Some(id) = last.step else {
            return false;
        };
        if edit.touched.draft.is_some_and(|draft| draft != last.open) {
            return false;
        }
        let Some(number) = self.top(side, last.open) else {
            return self.may_be_older(side, edit.touched);
        };
        let step = self.step(number);
        if step.id != id {
            return false;
        }
        let given = edit.commands();
        if side == Side::Undone {
            return step.commands().eq(given)
                && step.before() == first.before
                && step.after() == last.after;
        }
        // A step that began before the known part is taken back whole, and so by more commands than are
        // known of it.
        let known = step.reverse.len();
        let count = given.clone().count();
        let is_whole = known == count;
        let is_rest = self.is_part(number) && known < count;
        (is_whole || is_rest)
            && step.way_back().eq(given.take(known))
            && step.after() == first.before
            && (is_rest || step.before() == last.after)
    }

    /// Whether a step from before the known part can be the next one on a side.
    fn may_be_older(&self, side: Side, touched: Touched) -> bool {
        let is_reached = |id| side == Side::Done || !self.lanes.is_cleared(id);
        !self.is_first && touched.lanes().all(is_reached)
    }

    /// Takes note of an undo or redo that was read back, that [`Steps::can_replay`] has allowed and that
    /// was applied. `reverse` takes it back.
    pub(crate) fn replayed(&mut self, side: Side, edit: Edit, reverse: Vec<Command>) {
        let newest = edit.last();
        let Some(id) = newest.step else {
            return;
        };
        let Some(number) = self.top(side, newest.open) else {
            // What takes a step back tells the whole of it, except what kind of edit it was.
            let step = Step {
                id,
                records: match side {
                    Side::Done => told_by_undo(edit, &reverse),
                    Side::Undone => edit.records.to_vec(),
                },
                reverse: match side {
                    Side::Done => edit.commands().rev().cloned().collect(),
                    Side::Undone => reverse.into_iter().rev().collect(),
                },
                touched: edit.touched,
                made: LONG_AGO,
                set_aside: false,
                is_stand_in: true,
            };
            let at = self.tick();
            let step = self.add(step, side.other(), at);
            self.events.push(Event::Moved {
                step,
                side,
                open: newest.open,
            });
            self.last = Some(Arc::clone(newest));
            self.written = None;
            return;
        };
        if side == Side::Done && self.told_whole(number, edit.commands().count()) {
            let mut records = told_by_undo(edit, &reverse);
            let step = self.step_mut(number);
            Arc::make_mut(&mut records[0]).take_after(&step.records[0]);
            step.records = records;
            step.reverse = edit.commands().rev().cloned().collect();
        }
        self.moved(side, edit);
    }

    /// Takes note that a step was taken back by so many commands, which tells what the whole of it is. Says whether
    /// some of it was missing.
    fn told_whole(&mut self, number: i64, commands: usize) -> bool {
        if !self.is_part(number) {
            return false;
        }
        let is_more = self.step(number).reverse.len() < commands;
        // If it is no more than what is known, it did not begin before.
        self.joins = is_more.then_some(Joins {
            step: number,
            is_whole: true,
        });
        is_more
    }

    /// Adds what came directly before. If it does not fit, nothing changes.
    pub(crate) fn put_before(&mut self, mut older: Self) -> Result<(), Misfit> {
        if self.is_first && older.last.is_some() {
            return Err(Misfit::Version);
        }
        // The step that goes on from there into here.
        let head = self.head_in(&older)?;
        if let Some((theirs, _)) = head {
            older.take_out(theirs, Side::Done);
        }
        let of_theirs = older.events.len();
        // Steps from there that are here already. They lack only what kind of edit they were.
        let mut same: Vec<(i64, i64)> = vec![];
        for event in &self.events {
            match *event {
                Event::Cleared(lane) => older.set_aside(lane, i64::MAX),
                Event::Moved { step, side, open } => {
                    let ours = self.step(step);
                    if let Some(theirs) = older.top(side, open) {
                        if !older.is_told_by(theirs, ours) {
                            return Err(Misfit::Step);
                        }
                        older.told_whole(theirs, ours.reverse.len());
                        older.take_out(theirs, side);
                        same.push((theirs, step));
                    } else if older.may_be_older(side, ours.touched) {
                        older.events.push(*event);
                    } else {
                        return Err(Misfit::Step);
                    }
                }
            }
        }

        // From here on everything fits. The clock there goes on into the one here.
        let shift = self.dawn - older.clock;
        same.extend(head);
        same.sort_unstable();
        let mut numbers = vec![0; older.all.len()];
        while let Some(mut step) = older.all.pop_back() {
            let theirs = older.first + older.all.len() as i64;
            if step.made != LONG_AGO {
                step.made += shift;
            }
            let found = same.binary_search_by_key(&theirs, |(theirs, _)| *theirs);
            numbers[older.all.len()] = if let Ok(found) = found {
                let ours = same[found].1;
                if head == Some((theirs, ours)) {
                    self.lengthen(ours, step);
                } else {
                    self.name(ours, step);
                }
                ours
            } else {
                self.all.push_front(step);
                self.first -= 1;
                self.first
            };
        }
        let new = |theirs: i64| numbers[(theirs - older.first) as usize];
        for id in older.lanes.ids() {
            let theirs = std::mem::take(older.lanes.get_mut(id));
            let ours = self.lanes.get_mut(id);
            for (theirs, ours) in [
                (theirs.done, &mut ours.done),
                (theirs.undone, &mut ours.undone),
            ] {
                ours.reserve(theirs.len());
                for turn in theirs.into_iter().rev() {
                    ours.push_front(Turn {
                        at: turn.at + shift,
                        step: new(turn.step),
                    });
                }
            }
            ours.cleared = theirs.cleared;
            ours.stand_ins += theirs.stand_ins;
        }
        for event in &mut older.events[..of_theirs] {
            if let Event::Moved { step, .. } = event {
                *step = new(*step);
            }
        }
        if older.last.is_some() {
            let ours = self.joins;
            self.joins = older.joins.map(|theirs| {
                let step = new(theirs.step);
                // The same step may go on through several stretches.
                let goes_on = ours.filter(|ours| ours.step == step);
                Joins {
                    step,
                    is_whole: goes_on.map_or(theirs.is_whole, |ours| ours.is_whole),
                }
            });
        }
        if self.last.is_none() {
            self.last = older.last;
            self.written = older.written.map(new);
        }
        self.events = older.events;
        self.dawn = older.dawn + shift;
        self.start = older.start;
        self.is_first = older.is_first;
        Ok(())
    }

    /// The step of an older stretch that goes on in the first edit here, as it is numbered there and here.
    fn head_in(&self, older: &Self) -> Result<Option<(i64, i64)>, Misfit> {
        let (Some(theirs), Some(joins)) = (older.written, self.joins) else {
            return Ok(None);
        };
        let (step, ours) = (older.step(theirs), self.step(joins.step));
        if step.id != ours.id {
            return Ok(None);
        }
        let goes_on = step.is_joined_by(&ours.records[0]);
        let head = goes_on.then_some((theirs, joins.step));
        head.ok_or(Misfit::Step).map(Some)
    }

    /// Whether an undo or redo elsewhere has told of this very step. Of one that began before what is known here
    /// only the later part has to be the same.
    fn is_told_by(&self, number: i64, other: &Step) -> bool {
        let step = self.step(number);
        let (known, whole) = (step.reverse.len(), other.reverse.len());
        let more = whole.checked_sub(known);
        let is_rest = self.is_part(number) && more > Some(0);
        step.id == other.id
            && (more == Some(0) || is_rest)
            && step
                .commands()
                .eq(other.commands().skip(more.unwrap_or_default()))
            && step.after() == other.after()
            && (is_rest || step.before() == other.before())
    }

    /// Puts the older part of a step before the one that is here.
    fn lengthen(&mut self, number: i64, mut older: Step) {
        let is_whole = self.joins.is_some_and(|joins| joins.is_whole);
        let step = self.step_mut(number);
        step.made = older.made;
        if is_whole {
            Arc::make_mut(&mut step.records[0]).take_after(&older.records[0]);
        } else {
            older.records.append(&mut step.records);
            older.reverse.append(&mut step.reverse);
            step.records = older.records;
            step.reverse = older.reverse;
        }
    }

    /// A step that only an undo or a redo had told of was found.
    fn name(&mut self, number: i64, original: Step) {
        let step = &mut self.all[(number - self.first) as usize];
        if original.is_stand_in {
            return;
        }
        step.made = original.made;
        step.is_stand_in = false;
        if original.reverse.len() == step.reverse.len() {
            step.records = original.records;
        } else {
            Arc::make_mut(&mut step.records[0]).take_after(&original.records[0]);
        }
        if !step.set_aside {
            for id in step.touched.lanes() {
                self.lanes.get_mut(id).stand_ins -= 1;
            }
        }
    }

    /// Lets go of every edit that was made before a point, given by the versions that the parts had there. A part
    /// that is not named came later. Of a step that was going on at that point the later part is left, but one that
    /// was undone cannot be redone any more.
    pub(crate) fn forget_before(&mut self, point: &BTreeMap<PartId, u64>) {
        let is_whole = |joins: Joins| joins.is_whole.then_some(joins.step);
        let began_before = self.joins.and_then(is_whole);
        let mut shorter = vec![];
        for (number, step) in (self.first..).zip(&mut self.all) {
            // Nobody knows which words of these are older than the known part.
            let gone = if step.made == LONG_AGO || began_before == Some(number) {
                step.records.len()
            } else {
                let old = |record: &Arc<Record>| is_before(record, point);
                let last = step.records.iter().rposition(old);
                last.map_or(0, |last| end_of_edit(&step.records, last))
            };
            if gone > 0 {
                let gone = step.records.drain(..gone);
                let commands = gone.map(|record| record.commands.len());
                step.reverse.drain(..commands.sum::<usize>());
                shorter.push(number);
            }
        }
        for id in self.lanes.ids() {
            for side in [Side::Done, Side::Undone] {
                let turns = self.lanes.get_mut(id).side(side).iter().rev();
                let mut turns = turns.map(|turn| (turn.at, turn.step));
                let last = turns.find(|(_, step)| shorter.binary_search(step).is_ok());
                let Some((at, step)) = last else {
                    continue;
                };
                if side == Side::Undone {
                    self.set_aside(id, at);
                    continue;
                }
                let is_left = !self.step(step).records.is_empty();
                for step in self.cut(side, id, if is_left { at - 1 } else { at }) {
                    let step = self.step_mut(step);
                    step.records.clear();
                    step.reverse.clear();
                }
            }
        }
        self.leave_out_empty();
        if self
            .last
            .as_ref()
            .is_some_and(|last| is_before(last, point))
        {
            self.last = None;
        }
        for (part, version) in point {
            let own = self.start.entry(*part).or_default();
            *own = (*own).max(*version);
        }
        self.is_first = true;
        self.events.clear();
        self.joins = None;
    }

    /// Lets go of the steps that have no edit left. They are in no lane.
    fn leave_out_empty(&mut self) {
        let mut left = 0;
        let numbers = self.all.iter().map(|step| {
            let is_left = !step.records.is_empty();
            left += i64::from(is_left);
            is_left.then_some(left - 1)
        });
        let numbers: Vec<Option<i64>> = numbers.collect();
        let first = self.first;
        let new = |own: i64| numbers[(own - first) as usize];
        for id in self.lanes.ids() {
            let lane = self.lanes.get_mut(id);
            for turns in [&mut lane.done, &mut lane.undone] {
                let left = turns
                    .iter()
                    .filter_map(|turn| new(turn.step).map(|step| Turn { step, ..*turn }));
                *turns = left.collect();
            }
        }
        self.written = self.written.and_then(new);
        self.all.retain(|step| !step.records.is_empty());
        self.first = 0;
    }
}

/// Whether a record was made before a point that is given by the versions of the parts.
pub(crate) fn is_before(record: &Record, point: &BTreeMap<PartId, u64>) -> bool {
    let version = record.part().and_then(|part| point.get(&part));
    version.is_some_and(|version| record.base < *version)
}

/// How many records there are up to the end of the edit that one of them belongs to.
pub(crate) fn end_of_edit(records: &[Arc<Record>], one: usize) -> usize {
    let rest = records[one..].iter().position(|record| record.rest == 0);
    rest.map_or(records.len(), |rest| one + rest + 1)
}

/// The records of a step, as far as taking it back tells them. The parts come in the other order there.
fn told_by_undo(edit: Edit, reverse: &[Command]) -> Vec<Arc<Record>> {
    let mut reverse = reverse.iter().cloned();
    let most = edit.records[0].rest;
    let made = edit.records.iter().rev().map(|undo| {
        Arc::new(Record {
            rest: most - undo.rest,
            before: undo.after,
            after: undo.before,
            commands: reverse.by_ref().take(undo.commands.len()).collect(),
            ..Record::clone(undo)
        })
    });
    made.collect()
}

impl Record {
    /// Takes over from the edit that began a step when and by what it was made.
    fn take_after(&mut self, original: &Self) {
        self.session = original.session;
        self.seq = original.seq;
        self.base = original.base;
        self.origin = original.origin;
        self.now_ms = original.now_ms;
        self.open = original.open;
    }
}
