// SPDX-License-Identifier: GPL-3.0-or-later
//! Undo over all parts of a project, compared with a list that is as simple as the rules: every step that was
//! ever made, and for each whether it is done, undone or set aside. The parts are made anew from the start each time.
mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::model::Model;
use common::*;
use ecrit_core::{
    Command, Document, DocumentKind, FieldChange, Origin, Outcome, PartId, Past, Place, Project,
    Record, Refusal, Selection, Session, Spot, StepId,
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    /// With the time when it was last done.
    Done(u64),
    /// With the time when it was undone.
    Undone(u64),
    SetAside,
}

#[derive(Clone, Debug)]
struct Edit {
    /// Its place in the history.
    number: usize,
    commands: Vec<Command>,
    before: Spot,
    after: Spot,
}

/// A step, or an edit that is none.
#[derive(Clone, Debug)]
struct Made {
    id: Option<StepId>,
    edits: Vec<Edit>,
    state: State,
    /// What it is called.
    label: &'static str,
}

impl Made {
    fn commands(&self) -> Vec<Command> {
        let edits = self.edits.iter().flat_map(|edit| &edit.commands);
        edits.cloned().collect()
    }

    fn before(&self) -> Spot {
        self.edits[0].before
    }

    fn after(&self) -> Spot {
        self.edits[self.edits.len() - 1].after
    }

    fn parts(&self) -> BTreeSet<PartId> {
        self.commands().iter().map(Command::part).collect()
    }
}

/// The rules of undo, word for word.
struct Slow {
    first: Model,
    /// In the order in which they were first made.
    made: Vec<Made>,
    time: u64,
    versions: BTreeMap<PartId, u64>,
    drafts: BTreeSet<PartId>,
    open: PartId,
    /// The step that the very last edit belongs to, unless that was an undo or a redo.
    last: Option<usize>,
}

fn is_no_step(command: &Command) -> bool {
    match command {
        Command::AddPart { .. } => true,
        Command::SetField { name, .. } => name.starts_with(':'),
        _ => false,
    }
}

impl Slow {
    /// The project as everything that is done makes it.
    fn content(&self) -> Model {
        let done = self
            .made
            .iter()
            .filter(|own| matches!(own.state, State::Done(_)));
        let commands: Vec<Command> = done.flat_map(Made::commands).collect();
        let mut model = self.first.clone();
        model.apply_all(&commands).expect("what is done fits");
        for part in &mut model.0 {
            part.version = self.versions[&part.id];
        }
        model
    }

    fn is_in_reach(&self, part: PartId) -> bool {
        part == self.open || !self.drafts.contains(&part)
    }

    fn is_there(&self, spot: Spot) -> bool {
        let content = self.content();
        let part = content.0.iter().find(|own| own.id == spot.part);
        let ends = [spot.selection.anchor, spot.selection.cursor];
        ends.iter().all(|place| {
            let para = part.and_then(|own| own.paras.iter().find(|para| para.0 == place.para));
            para.is_some_and(|para| place.at <= para.2.len())
        })
    }

    /// The step that Undo or Redo is about: the latest that touches something in reach.
    fn next(&self, undo: bool) -> Option<usize> {
        let steps = self.made.iter().enumerate();
        let steps = steps.filter(|(_, own)| own.id.is_some());
        let reached = steps.filter(|(_, own)| own.parts().iter().any(|p| self.is_in_reach(*p)));
        let times = reached.filter_map(|(n, own)| match own.state {
            State::Done(time) if undo => Some((time, n)),
            State::Undone(time) if !undo => Some((time, n)),
            _ => None,
        });
        times.max().map(|(_, n)| n)
    }

    /// Takes a step back or repeats it. Gives what is selected then, and the step.
    fn replay(&mut self, undo: bool) -> Result<(Option<Spot>, usize), Refusal> {
        let next = self.next(undo).ok_or(Refusal::Nothing)?;
        let parts = self.made[next].parts();
        if let Some(other) = parts.iter().find(|part| !self.is_in_reach(**part)) {
            return Err(Refusal::OtherDraft(*other));
        }
        self.time += 1;
        let step = &mut self.made[next];
        let spot = if undo { step.before() } else { step.after() };
        step.state = if undo {
            State::Undone(self.time)
        } else {
            State::Done(self.time)
        };
        for command in self.made[next].commands() {
            *self.versions.get_mut(&command.part()).unwrap() += 1;
        }
        self.last = None;
        let is_there = self.is_in_reach(spot.part) && self.is_there(spot);
        Ok((is_there.then_some(spot), next))
    }

    /// Sets a step aside, and with it all undone steps that were made after it in a part that it touches.
    fn sets_aside(&mut self, step: usize, tally: &mut Tally) {
        if !matches!(self.made[step].state, State::Undone(_)) {
            return;
        }
        self.made[step].state = State::SetAside;
        tally.set_aside += 1;
        let parts = self.made[step].parts();
        for later in step + 1..self.made.len() {
            if !parts.is_disjoint(&self.made[later].parts()) {
                self.sets_aside(later, tally);
            }
        }
    }

    /// An edit was made. `joins` says that it went on with the last step.
    fn writes(&mut self, number: usize, records: &[Record], joins: bool, tally: &mut Tally) {
        let commands: Vec<Command> = records.iter().flat_map(|r| r.commands.clone()).collect();
        for command in &commands {
            if let Command::AddPart { part, kind, .. } = command {
                self.versions.insert(*part, 0);
                if *kind == DocumentKind::Draft {
                    self.drafts.insert(*part);
                }
            }
            *self.versions.get_mut(&command.part()).unwrap() += 1;
        }
        let is_step = !commands.iter().any(is_no_step);
        if is_step {
            let changed: BTreeSet<PartId> = commands.iter().map(Command::part).collect();
            for n in 0..self.made.len() {
                let mut parts = self.made[n].parts().into_iter();
                if parts.any(|part| self.is_in_reach(part)) {
                    self.sets_aside(n, tally);
                } else if !changed.is_disjoint(&self.made[n].parts()) {
                    let so_far = tally.set_aside;
                    self.sets_aside(n, tally);
                    tally.elsewhere += tally.set_aside - so_far;
                }
            }
        }
        let edit = Edit {
            number,
            commands,
            before: records[0].before,
            after: records[0].after,
        };
        if joins {
            let step = self.last.expect("only the last step is gone on with");
            return self.made[step].edits.push(edit);
        }
        self.time += 1;
        self.made.push(Made {
            id: records[0].step,
            edits: vec![edit],
            state: State::Done(self.time),
            label: "",
        });
        self.last = is_step.then_some(self.made.len() - 1);
    }

    /// Everything before an edit is gone from memory. What was done stays done.
    fn forgets(&mut self, first_left: usize, tally: &mut Tally) {
        let is_old = |own: &Made| own.edits[0].number < first_left;
        for n in 0..self.made.len() {
            if is_old(&self.made[n]) && matches!(self.made[n].state, State::Undone(_)) {
                self.sets_aside(n, tally);
                // The plan and the project itself are undone and redone in one order. So what touches them and could
                // only be redone after this goes too.
                let is_shared = |own: &Made| own.parts().iter().any(|p| !self.drafts.contains(p));
                let shared = self.made.iter().enumerate();
                let shared = shared.filter(|(later, own)| *later > n && is_shared(own));
                let shared: Vec<usize> = shared.map(|(later, _)| later).collect();
                if is_shared(&self.made[n]) {
                    shared
                        .iter()
                        .for_each(|later| self.sets_aside(*later, tally));
                }
            }
        }
        for own in std::mem::take(&mut self.made) {
            let is_done = matches!(own.state, State::Done(_));
            let edits = own.edits.iter().cloned();
            let (old, left): (Vec<_>, Vec<_>) = edits.partition(|edit| edit.number < first_left);
            if is_done && !old.is_empty() {
                self.made.push(Made {
                    id: None,
                    edits: old,
                    ..own.clone()
                });
            }
            if !left.is_empty() {
                self.made.push(Made { edits: left, ..own });
            }
        }
        self.last = None;
    }
}

/// What happened, so that no test passes because nothing did.
#[derive(Debug, Default)]
struct Tally {
    edits: usize,
    refused: usize,
    several: usize,
    joined: usize,
    no_step: usize,
    undone: usize,
    undone_several: usize,
    redone: usize,
    other_draft: usize,
    place_gone: usize,
    set_aside: usize,
    /// Set aside because its part was changed while another draft was open.
    elsewhere: usize,
    restarts: usize,
    older: usize,
    not_yet: usize,
}

/// A session and the list beside it, with everything that was ever recorded.
struct Desk {
    session: Session,
    slow: Slow,
    mirror: ProjectMirror,
    /// The records of each edit.
    history: Vec<Vec<Record>>,
    /// The project before each edit, and at the end.
    copies: Vec<Project>,
    /// How many records of this session are in the history.
    taken: usize,
    /// Where the stretches start that the session does not know yet.
    unread: Vec<usize>,
    /// Where the known part starts.
    known: usize,
    /// The first edit that is not erased.
    erased: usize,
    /// Reads older stretches as soon as they are wanted, and not only when undo gets there.
    reads_ahead: bool,
    now: u64,
    spot: Spot,
    tally: Tally,
}

const PLAN: PartId = PartId::from_u128(0x9);
const OTHER: PartId = PartId::from_u128(0xe);

impl Desk {
    fn new() -> Self {
        let mut project = Project::new(PROJECT, fields(&[(":name", "Film")]));
        let mut first = Model::new(PROJECT);
        first.0[0].fields = vec![(":name".to_owned(), "Film".to_owned())];
        let documents = [
            Document::new(DRAFT, small_script()),
            Document::new(OTHER, small_script()).with_fields(fields(&[("Title", "Salt")])),
            Document::new_plan(PLAN, small_script()),
        ];
        for document in &documents {
            let command = add_part(document, None);
            project.apply(&command).unwrap();
            first.apply(&command).unwrap();
        }
        let versions = first.0.iter().map(|part| (part.id, part.version));
        let slow = Slow {
            versions: versions.collect(),
            first,
            made: vec![],
            time: 0,
            drafts: BTreeSet::from([DRAFT, OTHER]),
            open: DRAFT,
            last: None,
        };
        Self {
            session: Session::of_project(project.clone(), DRAFT).unwrap(),
            slow,
            mirror: ProjectMirror::of(&project),
            history: vec![],
            copies: vec![project],
            taken: 0,
            unread: vec![],
            known: 0,
            erased: 0,
            reads_ahead: true,
            now: 0,
            spot: cursor(1, 0).within(DRAFT),
            tally: Tally::default(),
        }
    }

    /// Checks everything that has to hold after anything.
    fn check(&self) {
        self.slow.content().assert_is(self.session.project());
        self.mirror.assert_is(self.session.project());
        assert_eq!(self.session.draft(), self.slow.open);
        self.session.project().check(self.spot).unwrap();
        for step in self.session.steps() {
            let own = self.slow.made.iter().find(|own| own.id == Some(step.id()));
            let own = own.expect("a step that somebody made");
            assert_eq!(step.is_set_aside(), own.state == State::SetAside);
            let ours: Vec<Command> = step.commands().cloned().collect();
            assert!(own.commands().ends_with(&ours));
        }
        let settled = !self.session.wants_older();
        if settled {
            let label = |undo| self.slow.next(undo).map(|n| self.slow.made[n].label);
            let labels = self.session.labels();
            assert_eq!((labels.undo, labels.redo), (label(true), label(false)));
        }
        if self.known == 0 {
            assert!(settled);
            let steps = self.session.steps();
            let made = self.slow.made.iter().filter(|own| own.id.is_some());
            let made: Vec<&Made> = made.collect();
            assert_eq!(steps.len(), made.len());
            for (step, own) in steps.iter().zip(made) {
                assert_eq!(Some(step.id()), own.id);
                assert!(step.commands().eq(&own.commands()));
                assert_eq!((step.before(), step.after()), (own.before(), own.after()));
                assert_eq!(step.label(), own.label);
            }
        }
    }

    /// Takes the records of what was just done, which was one edit.
    fn takes_records(&mut self, origin: Option<Origin>) -> Vec<Record> {
        let new = &self.session.records()[self.taken..];
        let records: Vec<Record> = new.iter().map(|record| Record::clone(record)).collect();
        self.taken = self.session.records().len();
        let before = self.copies[self.copies.len() - 1].clone();
        let first = &records[0];
        let mut parts = BTreeSet::new();
        for (n, record) in records.iter().enumerate() {
            let part = record.part().unwrap();
            assert!(parts.insert(part), "two records for one part");
            assert!(record.commands.iter().all(|own| own.part() == part));
            assert_eq!(record.rest as usize, records.len() - 1 - n);
            assert_eq!(record.seq, first.seq + n as u64);
            assert_eq!((record.step, record.open), (first.step, self.slow.open));
            assert_eq!((record.before, record.after), (first.before, first.after));
            assert_eq!(record.now_ms, self.now);
            assert!(origin.is_none_or(|origin| record.origin == origin));
            let document = before.document(part).map(Document::version);
            let itself = (part == before.part()).then_some(before.version());
            assert_eq!(record.base, document.or(itself).unwrap_or(0));
        }
        self.history.push(records.clone());
        self.copies.push(self.session.project().clone());
        records
    }

    /// An edit was asked for. `given` is what it should have been, if that is known.
    fn edited(&mut self, result: &Result<Outcome, Refusal>, given: Option<&[Command]>) {
        let Ok(outcome) = result else {
            assert_eq!(self.session.records().len(), self.taken);
            self.tally.refused += 1;
            return self.check();
        };
        let number = self.history.len();
        let records = self.takes_records(None);
        if let Some(given) = given {
            for record in &records {
                let own = given.iter().filter(|own| Some(own.part()) == record.part());
                assert!(record.commands.iter().eq(own));
            }
            let count: usize = records.iter().map(|record| record.commands.len()).sum();
            assert_eq!(count, given.len());
        }
        let is_step = !records[0].commands.iter().any(is_no_step);
        assert_eq!(records[0].step.is_some(), is_step);
        let last = self.slow.last.map(|last| &self.slow.made[last]);
        let joins = is_step && last.is_some_and(|last| last.id == records[0].step);
        if joins {
            let above = &self.history[number - 1];
            assert_eq!((above.len(), records.len()), (1, 1));
            assert_eq!(above[0].part(), records[0].part());
            assert_eq!(above[0].open, records[0].open);
            let typing = [Origin::Typing, Origin::InputMethod];
            assert!(typing.contains(&records[0].origin));
        }
        self.slow.writes(number, &records, joins, &mut self.tally);
        if is_step {
            let steps = self.session.steps();
            let step = steps.iter().find(|step| Some(step.id()) == records[0].step);
            self.slow.made[self.slow.last.unwrap()].label = step.unwrap().label();
        }
        assert_eq!(outcome.version, self.session.version());
        assert_eq!(outcome.selection, Some(records[0].after));
        assert_eq!(outcome.label, None);
        self.mirror.follow(&outcome.notices);
        self.spot = records[0].after;
        self.tally.edits += 1;
        self.tally.joined += usize::from(joins);
        self.tally.several += usize::from(records.len() > 1);
        self.tally.no_step += usize::from(!is_step);
        self.check();
    }

    /// Whether some commands can be one edit, and otherwise why not.
    fn expects(&self, commands: &[Command], after: Spot) -> Result<(), Option<Refusal>> {
        let others = commands
            .iter()
            .filter(|command| is_no_step(command))
            .count();
        if others > 0 && others < commands.len() {
            return Err(Some(Refusal::NotAlone));
        }
        let parts: BTreeSet<PartId> = commands.iter().map(Command::part).collect();
        if others == 0 && self.slow.drafts.intersection(&parts).count() > 1 {
            return Err(Some(Refusal::TwoDrafts));
        }
        let mut model = self.slow.content();
        // Of several wrong commands the first in the order of the parts is told.
        let applied = model.apply_all(commands);
        applied.map_err(|refusal| (parts.len() == 1).then_some(refusal))?;
        let mut trial = self.session.project().clone();
        trial.apply_all(commands).unwrap();
        trial.check(after).map_err(Some)
    }

    fn runs(&mut self, commands: &[Command], origin: Origin, after: Spot) {
        let expected = self.expects(commands, after);
        let given = commands.to_vec();
        let result = self.session.run(given, origin, self.now, self.spot, after);
        match expected {
            Ok(()) => assert!(result.is_ok(), "{result:?}"),
            Err(None) => assert!(result.is_err()),
            Err(Some(refusal)) => assert_eq!(result, Err(refusal)),
        }
        self.edited(&result, Some(commands));
    }

    fn replays(&mut self, undo: bool) {
        if self.reads_ahead {
            while self.session.wants_older() {
                self.reads_older();
            }
        }
        let result = loop {
            let result = if undo {
                self.session.undo(self.now)
            } else {
                self.session.redo(self.now)
            };
            if result != Err(Refusal::NotYet) {
                break result;
            }
            assert!(self.session.wants_older() && !self.reads_ahead);
            assert_eq!(self.session.records().len(), self.taken);
            self.tally.not_yet += 1;
            self.check();
            self.reads_older();
        };
        let is_named = !self.session.wants_older();
        let expected = self.slow.replay(undo);
        let (spot, step) = match (&result, expected) {
            (Ok(_), Ok(expected)) => expected,
            (Err(refusal), Err(expected)) => {
                assert_eq!(*refusal, expected);
                assert_eq!(self.session.records().len(), self.taken);
                self.tally.other_draft += usize::from(expected != Refusal::Nothing);
                return self.check();
            }
            (_, expected) => panic!("{result:?} and not {expected:?}"),
        };
        let outcome = result.unwrap();
        let origin = if undo { Origin::Undo } else { Origin::Redo };
        let records = self.takes_records(Some(origin));
        let step = &self.slow.made[step];
        assert_eq!(records[0].step, step.id);
        assert_eq!(outcome.selection, spot);
        assert_eq!(outcome.version, self.session.version());
        if is_named {
            assert_eq!(outcome.label.as_deref(), Some(step.label));
        }
        self.mirror.follow(&outcome.notices);
        self.tally.undone += usize::from(undo);
        self.tally.redone += usize::from(!undo);
        self.tally.undone_several += usize::from(undo && records.len() > 1);
        self.tally.place_gone += usize::from(spot.is_none());
        self.spot = spot.unwrap_or(self.spot);
        if self.session.project().check(self.spot).is_err() {
            self.spot = self.start_of(self.slow.open);
        }
        self.check();
    }

    fn start_of(&self, part: PartId) -> Spot {
        let document = self.session.project().document(part).unwrap();
        let para = document.paragraphs()[0].id;
        Selection::cursor(Place { para, at: 0 }).within(part)
    }

    fn opens(&mut self, part: PartId) {
        self.session.open_draft(part).unwrap();
        self.slow.open = part;
        self.spot = self.start_of(part);
        self.check();
    }

    /// The history from one edit to another, as it is read back.
    fn stretch(&self, from: usize, to: usize) -> Past {
        let mut past = Past::of_project(self.copies[from].clone(), DRAFT, from == 0).unwrap();
        for record in self.history[from..to].iter().flatten() {
            past.add(record.clone()).unwrap();
        }
        assert_eq!(past.project(), &self.copies[to]);
        past
    }

    fn reads_older(&mut self) {
        let from = self
            .unread
            .pop()
            .expect("nothing is wanted once all is known");
        let older = self.stretch(from, self.known);
        self.session.add_older(older).unwrap();
        self.known = from;
        self.tally.older += 1;
    }

    /// Closes everything and goes on from what is stored, with any draft open.
    fn restarts(&mut self, random: &mut Random) {
        let end = self.history.len();
        let cuts = (0..random.below(6)).map(|_| random.below(end + 1));
        let cuts: BTreeSet<usize> = cuts.chain([0]).collect();
        self.unread = cuts.into_iter().collect();
        self.known = self.unread.pop().unwrap();
        let drafts: Vec<PartId> = self.slow.drafts.iter().copied().collect();
        self.slow.open = *random.pick(&drafts);
        let mut past = self.stretch(self.known, end);
        past.open_draft(self.slow.open).unwrap();
        past.set_near(random.below(12));
        self.reads_ahead = random.one_in(2);
        while self.reads_ahead && !past.is_settled() {
            let from = self.unread.pop().unwrap();
            past.put_before(self.stretch(from, self.known)).unwrap();
            self.known = from;
            self.tally.older += 1;
        }
        self.session = Session::resume(past);
        self.taken = 0;
        self.slow.last = None;
        self.spot = self.start_of(self.slow.open);
        self.tally.restarts += 1;
        self.check();
    }

    /// Everything before an edit is erased from memory. More may have been erased before.
    fn forgets(&mut self, first_left: usize) {
        let point = &self.copies[first_left];
        self.erased = self.erased.max(first_left);
        let first_left = self.erased;
        let documents = point.documents().map(|own| (own.part(), own.version()));
        let versions = documents.chain([(point.part(), point.version())]);
        let versions: BTreeMap<PartId, u64> = versions.collect();
        self.session.forget_before_point(&versions);
        self.slow.forgets(first_left, &mut self.tally);
        for part in self.copies[first_left].documents() {
            assert_eq!(self.session.start_of(part.part()), part.version());
        }
        let left = self.history[first_left..].iter().flatten();
        let left = left.filter(|record| record.session == self.session.id());
        let records = self.session.records();
        assert!(records.iter().map(|record| &**record).eq(left));
        self.taken = records.len();
        // What is left of a step may have another name than the whole of it.
        for step in self.session.steps() {
            let own = self.slow.made.iter_mut();
            let mut own = own.filter(|own| own.id == Some(step.id()));
            own.next().expect("a step that somebody made").label = step.label();
        }
        self.check();
    }

    /// Some place in the open draft, the plan, or now and then anywhere.
    fn somewhere(&self, project: &Project, random: &mut Random) -> Spot {
        let any = random.one_in(8);
        let documents = project
            .documents()
            .filter(|own| any || self.slow.is_in_reach(own.part()));
        let documents: Vec<&Document> = documents.collect();
        let document = *random.pick(&documents);
        let op = Op::random(random);
        let cursor = op.place(document, op.a, op.b);
        let anchor = if random.one_in(4) {
            op.place(document, op.b, op.c)
        } else {
            cursor
        };
        Selection { anchor, cursor }.within(document.part())
    }

    /// Above the page, in the title of any document.
    fn types_a_title(&mut self, random: &mut Random) {
        let documents = self.session.project().documents();
        let parts: Vec<PartId> = documents.map(Document::part).collect();
        let part = *random.pick(&parts);
        let mut title = String::new();
        for _ in 0..=random.below(4) {
            self.now += 100;
            title += random.pick(&PIECES);
            let written =
                (self.session).set_title(self.spot, part, title.clone(), Origin::Typing, self.now);
            self.edited(&written, None);
        }
    }

    fn types(&mut self, random: &mut Random) {
        if random.one_in(8) {
            return self.types_a_title(random);
        }
        for _ in 0..=random.below(4) {
            self.now += 100;
            let Selection { anchor, cursor } = self.spot.selection;
            let text = random.pick(&PIECES);
            let session = &mut self.session;
            let result = session.replace_range_from(
                self.spot,
                anchor,
                cursor,
                text,
                Origin::Typing,
                self.now,
            );
            self.edited(&result, None);
        }
    }

    /// Changes several parts in one edit, as when an idea is dragged into the script. Now and then one that is not
    /// allowed.
    fn changes_several(&mut self, random: &mut Random) {
        let mut trial = self.session.project().clone();
        let mut commands = vec![];
        let only_reached = !random.one_in(6);
        for _ in 0..2 + random.below(4) {
            let op = Op::random(random);
            let documents = trial.documents().map(Document::part);
            let documents = documents.filter(|own| !only_reached || self.slow.is_in_reach(*own));
            let documents: Vec<PartId> = documents.collect();
            let part = *random.pick(&documents);
            let command = if random.one_in(8) {
                op.field_command(trial.part(), trial.fields())
            } else {
                op.command(trial.document(part).unwrap())
            };
            let is_other = commands
                .first()
                .is_some_and(|first| is_no_step(first) != is_no_step(&command));
            if is_other && !random.one_in(20) {
                continue;
            }
            if trial.apply(&command).is_ok() || random.one_in(20) {
                commands.push(command);
            }
        }
        let after = self.somewhere(&trial, random);
        if commands.is_empty() {
            return;
        }
        self.runs(
            &commands,
            *random.pick(&[Origin::Menu, Origin::Drop, Origin::Typing]),
            after,
        );
    }

    fn does_something(&mut self, random: &mut Random) {
        let most = if random.one_in(10) { 5_000 } else { 200 };
        self.now += random.below(most) as u64;
        let op = Op::random(random);
        let project = self.session.project().clone();
        match random.below(24) {
            0..=5 => self.replays(true),
            6..=8 => self.replays(false),
            9 => {
                let drafts: Vec<PartId> = self.slow.drafts.iter().copied().collect();
                let last = self.slow.open;
                for _ in 0..random.below(3) {
                    self.replays(true);
                }
                self.opens(*random.pick(&drafts));
                // Someone may still write in the one that was open before.
                if random.one_in(2) {
                    self.spot = self.start_of(last);
                }
            }
            10 | 11 => {
                self.session.end_step();
                self.spot = self.somewhere(&project, random);
            }
            12 | 13 => {
                // A draft is renamed, or the project, or something of the plan.
                let parts = project.documents().map(|own| (own.part(), own.fields()));
                let parts: Vec<_> = parts.chain([(project.part(), project.fields())]).collect();
                let (part, own) = *random.pick(&parts);
                let text = op.text();
                let change = match own.get(":name") {
                    Some(_) if random.one_in(3) => FieldChange::Remove,
                    Some(_) => FieldChange::Set(text),
                    None => FieldChange::Add { text, after: None },
                };
                let name = ":name".to_owned();
                let command = Command::SetField { part, name, change };
                self.runs(&[command], Origin::Menu, self.spot);
            }
            14..=17 => self.types(random),
            18..=20 => self.changes_several(random),
            _ => {
                let command = op.project_command(&project);
                let is_new = matches!(command, Command::AddPart { .. });
                if is_new && project.documents().count() > 7 {
                    return;
                }
                let mut trial = project;
                let after = match trial.apply(&command) {
                    Ok(_) => self.somewhere(&trial, random),
                    Err(_) => self.spot,
                };
                self.runs(&[command], Origin::Menu, after);
            }
        }
    }

    /// Back to the first step and forward to the last, from every draft in turn.
    fn goes_all_the_way(&mut self) {
        let drafts: Vec<PartId> = self.slow.drafts.iter().copied().collect();
        for undo in [true, false] {
            let mut last = usize::MAX;
            // Another draft can be in the way of one, until that one has been open.
            while last != self.history.len() {
                last = self.history.len();
                for draft in &drafts {
                    self.opens(*draft);
                    let mut before = usize::MAX;
                    while before != self.history.len() {
                        before = self.history.len();
                        self.replays(undo);
                    }
                }
            }
            let is_left = |own: &&Made| {
                own.id.is_some()
                    && match own.state {
                        State::Done(_) => undo,
                        State::Undone(_) => !undo,
                        State::SetAside => false,
                    }
            };
            assert_eq!(self.slow.made.iter().filter(is_left).count(), 0);
        }
    }
}

impl Tally {
    fn add(&mut self, other: &Self) {
        let Self {
            edits,
            refused,
            several,
            joined,
            no_step,
            undone,
            undone_several,
            redone,
            other_draft,
            place_gone,
            set_aside,
            elsewhere,
            restarts,
            older,
            not_yet,
        } = other;
        self.edits += edits;
        self.refused += refused;
        self.several += several;
        self.joined += joined;
        self.no_step += no_step;
        self.undone += undone;
        self.undone_several += undone_several;
        self.redone += redone;
        self.other_draft += other_draft;
        self.place_gone += place_gone;
        self.set_aside += set_aside;
        self.elsewhere += elsewhere;
        self.restarts += restarts;
        self.older += older;
        self.not_yet += not_yet;
    }
}

#[test]
fn undo_over_all_parts_is_as_the_rules_say() {
    let mut all = Tally::default();
    for seed in 0..30 * times() {
        let mut random = Random(seed);
        let mut desk = Desk::new();
        for _ in 0..120 {
            desk.does_something(&mut random);
        }
        desk.goes_all_the_way();
        all.add(&desk.tally);
    }
    println!("{all:?}");
    assert!(all.edits > 1_500 && all.refused > 100 && all.joined > 100 && all.no_step > 200);
    assert!(all.several > 200 && all.undone > 800 && all.redone > 500 && all.undone_several > 100);
    assert!(
        all.other_draft > 50 && all.place_gone > 20 && all.set_aside > 100 && all.elsewhere > 20
    );
}

#[test]
fn a_project_that_is_closed_again_and_again_keeps_its_steps() {
    let mut all = Tally::default();
    for seed in 0..30 * times() {
        let mut random = Random(1_000_000 + seed);
        let mut desk = Desk::new();
        for _ in 0..120 {
            if random.one_in(12) {
                desk.restarts(&mut random);
            }
            desk.does_something(&mut random);
        }
        desk.restarts(&mut random);
        desk.goes_all_the_way();
        all.add(&desk.tally);
    }
    println!("{all:?}");
    assert!(all.restarts > 200 && all.older > 200 && all.not_yet > 20);
    assert!(all.undone_several > 100 && all.set_aside > 100 && all.other_draft > 50);
}

#[test]
fn what_is_forgotten_stays_as_it_is() {
    let mut all = Tally::default();
    for seed in 0..30 * times() {
        let mut random = Random(2_000_000 + seed);
        let mut desk = Desk::new();
        for _ in 0..3 {
            for _ in 0..40 {
                desk.does_something(&mut random);
            }
            let first_left = random.below(desk.history.len() + 1);
            desk.forgets(first_left);
        }
        desk.goes_all_the_way();
        all.add(&desk.tally);
    }
    println!("{all:?}");
    assert!(all.undone > 300 && all.redone > 100 && all.set_aside > 100);
}
