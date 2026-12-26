// SPDX-License-Identifier: GPL-3.0-or-later
//! Projects of which something is damaged. Every part comes back as far as it can be had, whatever is wrong with the
//! others, and what is not as it was is named. That is compared with the rules written down as simply as they are.
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;

use common::core::{Random, add_part, cursor, para, place};
use common::{
    Life, Story, acknowledge, check, drafts_of, number_of_copy, put_points, seal, times,
    undo_known, without_own,
};
use ecrit_core::{
    Command, Document, DocumentKind, FieldChange, Fields, Origin, ParaId, ParaKind, Paragraph,
    PartId, Place, Project, Session,
};
use ecrit_store::history::Fault;
use ecrit_store::history::format::Stored;
use ecrit_store::history::open::{Findings, History, Recalled};
use ecrit_store::history::point::Point;

/// What somebody or something has done to a row. Nobody sees of a row that is gone that it was ever there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Harm {
    Spoils,
    Removes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Record(u64),
    Point(u64),
    Copy(PartId, u64),
}

/// A history with points, and everything that is wrong with it.
struct Ruin {
    life: Life,
    /// The first of them is 0.
    points: Vec<u64>,
    harms: Vec<(What, Harm)>,
    /// Nothing says how far it was flushed.
    is_end_unknown: bool,
}

impl Ruin {
    fn new(seed: u64, drafts: usize, edits: usize, each: usize) -> Self {
        let story = Story::new(seed, drafts).with(1, edits);
        Self::of(story, each)
    }

    fn of(story: Story, each: usize) -> Self {
        let edits = (each as u64..story.len()).step_by(each);
        let mut points: Vec<u64> = edits.map(|after| story.whole(after)).collect();
        points.insert(0, 0);
        points.dedup();
        Self {
            life: Life::new("ruin", story),
            points,
            harms: vec![],
            is_end_unknown: false,
        }
    }

    fn story(&self) -> &Story {
        &self.life.story
    }

    /// The documents that got a copy at a point.
    fn copied(&self, after: u64) -> Vec<PartId> {
        let before = self.points.iter().rev().find(|point| **point < after);
        let before = before.map(|before| self.story().project(*before));
        let own = self.story().project(after).documents();
        let is_new = |part: &PartId, version: u64| {
            before.is_none_or(|before| before.version_of(*part) != Some(version))
        };
        own.filter(|own| is_new(&own.part(), own.version()))
            .map(|own| own.part())
            .collect()
    }

    /// Writes the history and does all the harm to it.
    fn opens(&self) -> History {
        let mut history = self.life.begin();
        self.life.writes_all(&mut history);
        put_points(history.database_mut(), self.story(), &self.points);
        let path = history.database().path().to_owned();
        history.close().unwrap();
        if self.is_end_unknown {
            std::fs::remove_file(self.life.folder.path().join("flushed")).unwrap();
        }
        let conn = rusqlite::Connection::open(path).unwrap();
        conn.execute_batch("BEGIN").unwrap();
        for (what, harm) in &self.harms {
            let (table, row) = match what {
                What::Record(id) => ("records", format!("id = {id}")),
                What::Point(after) => ("points", format!("after_id = {after}")),
                What::Copy(part, after) => {
                    let row = format!("part = '{part}' AND after_id = {after}");
                    ("copies", row)
                }
            };
            let change = match harm {
                Harm::Spoils => format!("UPDATE {table} SET at_ms = at_ms + 1 WHERE {row}"),
                Harm::Removes => format!("DELETE FROM {table} WHERE {row}"),
            };
            assert_eq!(conn.execute(&change, []).unwrap(), 1, "{what:?}");
        }
        conn.execute_batch("COMMIT").unwrap();
        drop(conn);
        self.life.opens().0
    }

    /// The numbers one of which tells that a point or a copy is lost. When a row is gone altogether, something else has
    /// to say that it was there.
    fn told_at(&self, what: What, harm: Harm) -> Option<RangeInclusive<u64>> {
        let is_there = |what| !self.harms.contains(&(what, Harm::Removes));
        match what {
            What::Point(after) | What::Copy(_, after) if harm == Harm::Spoils => {
                Some(after..=after)
            }
            What::Point(after) => {
                let mut copied = self.copied(after).into_iter();
                let is_any = copied.any(|part| is_there(What::Copy(part, after)));
                is_any.then_some(after..=after)
            }
            What::Copy(part, after) => {
                let version = |after| self.story().project(after).version_of(part);
                let mut points = self.points.iter().copied().filter(|point| *point >= after);
                let point = points.find(|point| {
                    self.is_good(What::Point(*point)) && version(*point) == version(after)
                });
                // Nobody can tell it from another one that is known to be lost since the last that is there.
                let earlier = self.points.iter().rev().filter(|point| **point < after);
                let mut good = earlier.filter(|point| {
                    self.copied(**point).contains(&part) && self.is_good(What::Copy(part, **point))
                });
                let from = good.next().map_or(0, |last| last + 1);
                point.map(|point| from..=point)
            }
            What::Record(_) => None,
        }
    }

    fn is_good(&self, what: What) -> bool {
        self.harms.iter().all(|(own, _)| *own != what)
    }
}

/// The rules of what is left, one after the other.
#[derive(Debug, Default)]
struct Left {
    versions: BTreeMap<PartId, u64>,
    /// These are known to be older than they were, or not there at all.
    behind: BTreeSet<PartId>,
    /// The drafts that something says were open.
    open: Vec<PartId>,
    /// For as long as no point says what the project itself was. It begins with no fields then.
    unknown: Option<Project>,
    /// Edits that not all of their parts got: the first number, who has given words away that are nowhere else, and
    /// who did not get it.
    torn: Vec<(u64, Vec<PartId>, Vec<PartId>)>,
    /// The number after which each part was right again.
    right: BTreeMap<PartId, u64>,
}

impl Left {
    fn of(ruin: &Ruin) -> Self {
        let story = ruin.story();
        let project = story.project(0).part();
        let mut left = Self {
            versions: BTreeMap::from([(project, 0)]),
            unknown: Some(Project::new(project, Fields::default())),
            ..Self::default()
        };
        let mut from = 0;
        for after in [0].into_iter().chain(story.edits_from(1)) {
            left.edits(ruin, from + 1, after);
            if ruin.points.contains(&after) {
                left.comes_to(ruin, after);
            }
            from = after;
        }
        left
    }

    /// Every good record of an edit counts, if it leads on from what is there of its part.
    fn edits(&mut self, ruin: &Ruin, from: u64, to: u64) {
        let story = ruin.story();
        let records = (from..=to).map(|id| &story.records[id as usize - 1]);
        let is_good = |id: u64| ruin.is_good(What::Record(id));
        // Of an edit of which nothing is left, nobody knows what it changed.
        let Some(good) = records.clone().find(|stored| is_good(stored.id)) else {
            return;
        };
        self.open.push(good.record.open);
        // What it has taken out of each part, and all that it has put in where it counts.
        let (mut gave, mut put, mut missed) = (vec![], BTreeSet::new(), vec![]);
        let mut then = story.project(from.saturating_sub(1)).clone();
        for stored in records {
            let part = stored.record.part().unwrap();
            let commands = &stored.record.commands;
            let (_, back) = then.apply_all(commands).unwrap();
            let is_new = matches!(commands[0], ecrit_core::Command::AddPart { .. });
            let version = self.versions.get(&part);
            let mut fits = is_good(stored.id) && !self.behind.contains(&part);
            fits &= version == Some(&stored.record.base) || (is_new && version.is_none());
            if let Some(unknown) = self.unknown.as_ref().filter(|own| own.part() == part) {
                let mut unknown = unknown.clone();
                fits &= unknown.apply_all(commands).is_ok();
            }
            if fits {
                if let Some(unknown) = self.unknown.as_mut().filter(|own| own.part() == part) {
                    unknown.apply_all(commands).unwrap();
                }
                let version = stored.record.base + commands.len() as u64;
                self.versions.insert(part, version);
                gave.push((part, texts(&back)));
                put.extend(texts(commands));
            } else {
                self.behind.insert(part);
                missed.push(part);
                let takes = |command: &Command| match command {
                    Command::DeleteText { .. } | Command::DeleteParas { .. } => true,
                    Command::SetField { change, .. } => !matches!(change, FieldChange::Add { .. }),
                    _ => false,
                };
                if !is_good(stored.id) || commands.iter().any(takes) {
                    gave.push((part, BTreeSet::from(["whatever it was".to_owned()])));
                }
            }
        }
        if !missed.is_empty() && from < to {
            gave.retain(|(_, taken)| !taken.is_subset(&put));
            let gave = gave.into_iter().map(|(part, _)| part).collect();
            self.torn.push((from, gave, missed));
        }
    }

    /// The parts that have everything, but have given words to one that did not get them.
    fn have_given(&self) -> BTreeSet<PartId> {
        let mut named = BTreeSet::new();
        for (from, gave, missed) in &self.torn {
            let lacks = |part: &PartId| {
                let right = self.right.get(part);
                missed.contains(part) && right.is_none_or(|after| after < from)
            };
            if missed.iter().any(lacks) {
                named.extend(gave.iter().filter(|part| !lacks(part)));
            }
        }
        named
    }

    fn is_right(&mut self, part: PartId, after: u64) {
        if self.behind.remove(&part) {
            self.right.insert(part, after);
        }
    }

    /// A copy says what its document was. A point says what every part was.
    fn comes_to(&mut self, ruin: &Ruin, after: u64) {
        let project = ruin.story().project(after);
        for part in ruin.copied(after) {
            if ruin.is_good(What::Copy(part, after)) {
                let version = project.version_of(part).unwrap();
                self.versions.insert(part, version);
                self.is_right(part, after);
            } else if ruin
                .harms
                .contains(&(What::Copy(part, after), Harm::Spoils))
                && !self.versions.contains_key(&part)
            {
                // The row says no more than that there was one.
                self.behind.insert(part);
            }
        }
        if !ruin.is_good(What::Point(after)) {
            return;
        }
        self.open.push(ruin.story().open(after));
        self.unknown = None;
        self.versions.insert(project.part(), project.version());
        self.is_right(project.part(), after);
        for own in project.documents() {
            let version = self.versions.get(&own.part());
            if version == Some(&own.version()) {
                self.is_right(own.part(), after);
            } else {
                self.behind.insert(own.part());
            }
        }
    }
}

/// The texts that commands put in, without the blank ones.
fn texts(commands: &[Command]) -> BTreeSet<String> {
    let mut texts = BTreeSet::new();
    for command in commands {
        match command {
            Command::InsertText { text, .. } => drop(texts.insert(text.clone())),
            Command::InsertParas { paras, .. } => {
                texts.extend(paras.iter().map(|para| para.text.clone()));
            }
            Command::AddPart { paras, fields, .. } => {
                texts.extend(paras.iter().map(|para| para.text.clone()));
                texts.extend(fields.as_slice().iter().map(|field| field.text.clone()));
            }
            Command::SetField { change, .. } => match change {
                FieldChange::Set(text) | FieldChange::Add { text, .. } => {
                    texts.insert(text.clone());
                }
                FieldChange::Remove => {}
            },
            _ => {}
        }
    }
    texts.retain(|text| !text.trim().is_empty());
    texts
}

/// Compares what was read back with the rules, and says whether there was anything to tell.
#[track_caller]
fn assert_left(ruin: &Ruin, recalled: &Recalled) -> bool {
    let (left, story) = (Left::of(ruin), ruin.story());
    let what = format!("{:?}", ruin.harms);
    let project = recalled.past.project();
    let there = |part: &PartId| left.versions.contains_key(part);
    let mut missing: BTreeSet<PartId> = left.behind.iter().copied().collect();
    missing.extend(&left.open);
    missing.retain(|part| !there(part));
    let mut older: BTreeSet<PartId> = left.behind.iter().copied().filter(there).collect();
    older.extend(left.have_given());
    if left.unknown.is_some() {
        older.insert(project.part());
    }
    // Something may be lost of which nobody can say where it belongs.
    let last = story.project(story.len());
    let is_whole = left.versions == last.versions();
    assert!(is_whole || recalled.is_older(), "{what}");

    let mut versions = project.versions();
    let drafts = drafts_of(last);
    if !left.versions.keys().any(|part| drafts.contains(part)) {
        // An empty one takes the place of all drafts.
        let empty = recalled.past.document();
        let is_empty = empty.paragraphs().iter().all(|para| para.text.is_empty());
        assert!(is_empty && empty.paragraphs().len() == 1, "{what}");
        assert!(recalled.missing.contains(&empty.part()), "{what}");
        versions.remove(&empty.part());
        missing.insert(empty.part());
    }
    assert_eq!(versions, left.versions, "{what}");
    let found: BTreeSet<PartId> = recalled.missing.iter().copied().collect();
    assert_eq!(found, missing, "{what}");
    let found: BTreeSet<PartId> = recalled.older.iter().copied().collect();
    assert_eq!(found, older, "{what}");
    for (part, version) in &left.versions {
        // Each of them is just what it was at that version.
        let then = story.when(*part, *version).unwrap();
        assert_eq!(project.document(*part), then.document(*part), "{what}");
        if *part == project.part() && left.unknown.is_none() {
            assert_eq!(project.fields(), then.fields(), "{what}");
        }
    }
    let open = left.open.iter().rev().find(|open| there(open));
    if let Some(open) = open {
        assert_eq!(recalled.past.document().part(), *open, "{what}");
    }
    !is_whole || recalled.is_older()
}

/// Undo goes back to where the steps begin, or to what was there when a step from before that was taken back.
#[track_caller]
fn assert_steps(ruin: &Ruin, recalled: Recalled) {
    let (first, missing) = (recalled.first, recalled.missing);
    // Nobody waits for older steps that do not lead to where these begin.
    let then = ruin.story().project(recalled.start);
    let is_right = first == *then && first.versions() == then.versions();
    let mut session = Session::resume(recalled.past.clone());
    while session.undo(0).is_ok() {}
    assert!(is_right || !session.wants_older(), "{:?}", ruin.harms);
    let mut session = Session::resume(recalled.past);
    undo_known(&mut session);
    let mut undone = without_own(session.project());
    // What was not there at the start was never like that.
    let is_unknown = Left::of(ruin).unknown.is_some();
    undone.retain(|(part, _)| !missing.contains(part) && !(is_unknown && *part == first.part()));
    ruin.story().assert_were(&undone, &first);
}

/// One to eight things are wrong with a project of several drafts, plan documents, fields and edits of several parts.
#[test]
fn every_part_comes_back_as_far_as_it_can_be_had() {
    let (mut told, mut whole, mut unknown) = (0, 0, 0);
    for seed in 0..120 * times() {
        let mut random = Random(9_000 + seed);
        let drafts = 2 + random.below(3);
        let each = 20 + random.below(50);
        let mut ruin = Ruin::new(seed, drafts, 150, each);
        let last = ruin.story().len();
        for _ in 0..=random.below(8) {
            let harm = *random.pick(&[Harm::Spoils, Harm::Removes]);
            let after = *random.pick(&ruin.points);
            let copied = ruin.copied(after);
            let what = match random.below(4) {
                0 if !copied.is_empty() => What::Copy(*random.pick(&copied), after),
                1 => What::Point(after),
                // The mark says how far it was flushed, so that is looked at in other tests.
                _ => What::Record(1 + random.below(last as usize - 1) as u64),
            };
            if ruin.is_good(what) {
                ruin.harms.push((what, harm));
            }
        }
        let history = ruin.opens();
        let recalled = history.recall(None, 10).unwrap().unwrap();
        let is_told = assert_left(&ruin, &recalled);
        *(if is_told { &mut told } else { &mut whole }) += 1;
        assert_steps(&ruin, recalled);

        // After repairing it is the same, and what is lost is known.
        let (mut history, findings) = history.repair().unwrap();
        assert_eq!(check(&mut history), Ok(()), "{:?}", ruin.harms);
        assert!(findings.damaged.is_some());
        for (what, harm) in &ruin.harms {
            let told = ruin.told_at(*what, *harm);
            if let What::Record(id) = what {
                assert!(findings.lost.holds(*id), "{what:?} of {:?}", ruin.harms);
            } else if let Some(mut told) = told {
                let lost = &findings.lost_copies;
                let is_told = told.any(|after| match what {
                    What::Copy(part, _) => {
                        lost.copies.get(part).is_some_and(|lost| lost.holds(after))
                    }
                    _ => lost.points.holds(after),
                });
                assert!(is_told, "{what:?} of {:?}", ruin.harms);
            } else {
                unknown += 1;
            }
        }
        let recalled = history.recall(None, 10).unwrap().unwrap();
        assert_left(&ruin, &recalled);
        assert_eq!(is_told, recalled.is_older());
        assert_steps(&ruin, recalled);
        history.close().unwrap();
        let (mut history, again) = ruin.life.opens();
        assert_eq!(again, findings);
        acknowledge(&mut history);
        let recalled = history.recall(None, 10).unwrap().unwrap();
        assert_left(&ruin, &recalled);
    }
    assert!(told > 40 && whole > 10, "{told} {whole}");
    assert!(unknown < 20 * times(), "{unknown}");
}

/// Hardly anything can be read any more. What there is comes back, also when no draft is among it or nothing says what
/// the project was.
#[test]
fn the_little_that_is_left_comes_back() {
    let (mut without_draft, mut unknown, mut nameless) = (0, 0, 0);
    for seed in 0..80 * times() {
        let mut random = Random(5_000 + seed);
        let drafts = 2 + random.below(2);
        let mut ruin = Ruin::new(seed, drafts, 40, 10 + random.below(20));
        // Sometimes not even the last edit is there, and nothing says that there was one.
        ruin.is_end_unknown = random.one_in(2);
        let last = ruin.story().len() - u64::from(!ruin.is_end_unknown);
        let mut all: Vec<What> = (1..=last).map(What::Record).collect();
        for after in &ruin.points {
            all.push(What::Point(*after));
            let copied = ruin.copied(*after).into_iter();
            all.extend(copied.map(|part| What::Copy(part, *after)));
        }
        for _ in 0..1 + random.below(3) {
            all.remove(random.below(all.len()));
        }
        let harm = *random.pick(&[Harm::Spoils, Harm::Removes]);
        ruin.harms = all.into_iter().map(|what| (what, harm)).collect();
        let recalled = ruin.opens().recall(None, 10).unwrap().unwrap();
        assert!(assert_left(&ruin, &recalled));
        let left = Left::of(&ruin);
        unknown += u64::from(left.unknown.is_some());
        let is_there = |part| left.versions.contains_key(part);
        let drafts = &ruin.story().drafts;
        without_draft += u64::from(!drafts.iter().any(is_there));
        // Nothing says which drafts there were, but there was one.
        let is_named = |part| drafts.contains(part);
        nameless +=
            u64::from(!recalled.missing.iter().any(is_named) && !drafts.iter().any(is_there));
        assert_steps(&ruin, recalled);
    }
    let enough = 20 * times();
    assert!(
        without_draft > enough && unknown > enough && nameless > 0,
        "{without_draft} {unknown} {nameless}"
    );
}

/// Paragraphs that go back and forth between the plan and a draft, while someone writes in both.
struct Moves {
    story: Story,
    /// A word that is in no other paragraph, for each of them.
    words: Vec<String>,
}

impl Moves {
    fn new(seed: u64) -> Self {
        let (mut story, mut random) = (Story::new(seed, 2), Random(seed));
        let plan = plan_of(story.project(0));
        let words: Vec<String> = (0..5).map(|n| format!("wanders{n}")).collect();
        for (n, word) in (0..).zip(&words) {
            story.runs(vec![Command::InsertParas {
                part: *random.pick(&[plan, story.drafts[0]]),
                after: None,
                paras: vec![para(1_000 + n, ParaKind::Action, word)],
            }]);
        }
        for _ in 0..30 {
            story.goes_on(random.below(4));
            let now = story.project(story.len()).clone();
            let n = random.below(words.len());
            let id = ParaId::from_u128(1_000 + n as u128);
            let is_home = |own: &&Document| own.row(id).is_ok() && own.part() != story.drafts[1];
            // The writer may have taken it out.
            let Some(home) = now.documents().find(is_home) else {
                continue;
            };
            let paragraph = &home.paragraphs()[home.row(id).unwrap()];
            let to = if home.part() == plan {
                story.drafts[0]
            } else {
                plan
            };
            // Both have it when the writer has taken something back.
            if home.paragraphs().len() == 1 || now.document(to).unwrap().row(id).is_ok() {
                continue;
            }
            let takes = Command::DeleteParas {
                part: home.part(),
                ids: vec![id],
            };
            let puts = Command::InsertParas {
                part: to,
                after: None,
                paras: vec![Paragraph::clone(paragraph)],
            };
            let mut edit = vec![takes, puts];
            if random.one_in(2) {
                edit.reverse();
            }
            // The writer stands somewhere else.
            story.opens(1);
            story.runs(edit);
            story.opens(0);
        }
        Self { story, words }
    }

    /// Checks that every word that was there in the end is there, or that whoever has lost it is named: the part that
    /// it belongs to, and the one that has given it away.
    #[track_caller]
    fn assert_somewhere(&self, ruin: &Ruin, recalled: &Recalled) -> u32 {
        let story = &self.story;
        let last = story.project(story.len());
        let project = recalled.past.project();
        let named =
            |part: &PartId| recalled.older.contains(part) || recalled.missing.contains(part);
        let (mut gone, what) = (0, format!("{:?}", ruin.harms));
        for word in &self.words {
            let holds =
                |own: &Document| own.paragraphs().iter().any(|para| para.text.contains(word));
            let Some(home) = last.documents().find(|own| holds(own)) else {
                continue;
            };
            if project.documents().any(holds) {
                continue;
            }
            assert!(
                named(&home.part()),
                "{word} belongs to a part that is not named: {what}"
            );
            // Of the parts that had it at some time and have it no more, the one that has given it away last.
            let mut giver = None;
            for (from, to) in story.edits() {
                let (before, after) = (story.project(from - 1), story.project(to));
                let gives = before.documents().find(|own| {
                    let now = project.version_of(own.part());
                    let then = after.document(own.part()).unwrap();
                    holds(own) && !holds(then) && now >= Some(then.version())
                });
                if let Some(part) = gives.map(Document::part) {
                    giver = Some((part, from..=to));
                }
            }
            let Some((giver, records)) = giver else {
                continue;
            };
            // Nobody can know of an edit of which nothing is left.
            let mut left = records.clone().map(What::Record);
            if left.any(|what| ruin.is_good(what)) {
                assert!(
                    named(&giver),
                    "{word} has left a part that is not named: {what}"
                );
                gone += u32::from(records.clone().count() > 1);
            }
        }
        gone
    }
}

fn plan_of(project: &Project) -> PartId {
    let is_plan = |own: &&Document| own.kind() == DocumentKind::Plan;
    project.documents().find(is_plan).unwrap().part()
}

/// Words that were moved are in the one part or in the other, or both are named.
#[test]
fn words_that_were_moved_never_vanish_without_a_word() {
    let mut gone = 0;
    for seed in 0..80 * times() {
        let moves = Moves::new(seed);
        let mut random = Random(700 + seed);
        // Without a point after each of these edits, as in a file where those are damaged too.
        let mut ruin = Ruin::of(moves.story.copied(0), 15 + random.below(80));
        let last = ruin.story().len();
        for _ in 0..1 + random.below(5) {
            let after = *random.pick(&ruin.points);
            let copied = ruin.copied(after);
            let what = match random.below(4) {
                0 if after > 0 && !copied.is_empty() => What::Copy(*random.pick(&copied), after),
                1 if after > 0 => What::Point(after),
                _ => What::Record(1 + random.below(last as usize - 1) as u64),
            };
            if ruin.is_good(what) {
                ruin.harms.push((what, Harm::Spoils));
            }
        }
        let history = ruin.opens();
        for _ in 0..2 {
            let recalled = history.recall(None, 10).unwrap().unwrap();
            assert_left(&ruin, &recalled);
            gone += moves.assert_somewhere(&ruin, &recalled);
        }
        let (history, _) = history.repair().unwrap();
        let recalled = history.recall(None, 10).unwrap().unwrap();
        moves.assert_somewhere(&ruin, &recalled);
    }
    assert!(gone > 20, "{gone}");
}

/// A paragraph goes from the plan into a draft that is behind by then. It is in neither of them, and both are named.
#[test]
fn a_paragraph_that_went_to_a_part_that_is_behind_is_missed_in_both() {
    let mut story = Story::new(3, 2);
    let (draft, plan) = (story.drafts[0], plan_of(story.project(0)));
    let types = |part, text: &str| Command::InsertText {
        part,
        at: place(1, 0),
        text: text.to_owned(),
    };
    let idea = para(50, ParaKind::Action, "The lamp goes out.");
    let puts = |part| Command::InsertParas {
        part,
        after: None,
        paras: vec![idea.clone()],
    };
    story.runs(vec![puts(plan)]);
    story.runs(vec![types(draft, "Fog. ")]);
    let takes = Command::DeleteParas {
        part: plan,
        ids: vec![idea.id],
    };
    story.runs(vec![takes, puts(draft)]);
    let mut ruin = Ruin::of(story, 1_000);
    ruin.harms.push((What::Record(2), Harm::Removes));
    let recalled = ruin.opens().recall(None, 10).unwrap().unwrap();
    let texts = recalled.past.project().documents();
    let mut texts = texts.flat_map(|own| own.paragraphs().iter().map(|para| &para.text));
    assert!(!texts.any(|text| text.contains("lamp")));
    assert_eq!(recalled.older, sorted([draft, plan]));
    assert_left(&ruin, &recalled);
}

fn sorted(mut parts: [PartId; 2]) -> Vec<PartId> {
    parts.sort_unstable();
    parts.to_vec()
}

/// One damaged line of a plan document costs the draft nothing: neither what the same edit did there, nor what was
/// written in it afterwards.
#[test]
fn what_was_written_in_a_draft_does_not_end_with_a_line_of_the_plan() {
    for (is_plan_first, harm) in [
        (true, Harm::Spoils),
        (true, Harm::Removes),
        (false, Harm::Spoils),
        (false, Harm::Removes),
    ] {
        let mut story = Story::new(5, 2);
        let (draft, plan) = (story.drafts[0], plan_of(story.project(0)));
        let types = |part, text: &str| Command::InsertText {
            part,
            at: place(1, 0),
            text: text.to_owned(),
        };
        let mut edit = vec![types(draft, "Both. "), types(plan, "Both. ")];
        if is_plan_first {
            edit.reverse();
        }
        story.runs(edit);
        for n in 0..50 {
            story.runs(vec![types(draft, &format!("{n} "))]);
        }
        let mut ruin = Ruin::of(story, 1_000);
        let id = if is_plan_first { 1 } else { 2 };
        ruin.harms.push((What::Record(id), harm));
        let history = ruin.opens();
        let recalled = history.recall(None, 10).unwrap().unwrap();
        assert_eq!(recalled.past.document(), ruin.story().script(0, 52));
        assert_eq!((&recalled.older, &recalled.missing), (&vec![plan], &vec![]));
        assert_left(&ruin, &recalled);
        // The edit is told like others that are lost.
        let (_, findings) = history.repair().unwrap();
        assert!(findings.lost.holds(id), "{is_plan_first} {harm:?}");
    }
}

/// The last record is gone, and nothing says that there was one more. The ones before it do.
#[test]
fn an_edit_without_its_end_is_missed_also_if_nothing_says_where_the_end_was() {
    let mut story = Story::new(31, 3).with(1, 40);
    while story.records[story.records.len() - 1].parts.is_empty() {
        story.goes_on(1);
    }
    let last = story.len();
    let first = story.records[last as usize - 1].edit().0;
    let mut ruin = Ruin::of(story, 1_000);
    ruin.is_end_unknown = true;
    ruin.harms.push((What::Record(last), Harm::Removes));
    let recalled = ruin.opens().recall(None, 10).unwrap().unwrap();
    assert!(assert_left(&ruin, &recalled));
    assert_eq!(recalled.bad.map(|bad| bad.id), Some(first));
}

/// A draft that has come to the same version twice, with other words: it was older than it had been when the app went on
/// with it.
struct Fork {
    life: Life,
    draft: PartId,
    plan: PartId,
    /// Five edits, then two that go on from the project after the third, and one of the draft and the plan.
    records: Vec<Stored>,
    /// The project before the first edit, and after each of them.
    old: Vec<Project>,
    /// The same where the second time counts, from its beginning on.
    new: Vec<Project>,
}

fn forked() -> Fork {
    let life = Life::new("fork", Story::new(41, 2));
    let film = life.story.project(0).clone();
    let draft = life.story.drafts[0];
    let is_plan = |own: &&Document| own.kind() == DocumentKind::Plan;
    let plan = film.documents().find(is_plan).unwrap().part();
    let types = |part, text: &str| Command::InsertText {
        part,
        at: place(1, 0),
        text: text.to_owned(),
    };
    let at = cursor(1, 0).within(draft);
    let mut records = vec![];
    let mut goes_on = |from: Project, edits: Vec<Vec<Command>>| {
        let mut projects = vec![from.clone()];
        let mut session = Session::of_project(from, draft).unwrap();
        for edit in edits {
            let before = session.records().len();
            session.run(edit, Origin::Menu, 0, at, at).unwrap();
            let first = records.len() as u64 + 1;
            records.extend(Stored::of_edit(first, 0, &session.records()[before..]));
            projects.push(session.project().clone());
        }
        projects
    };
    let old = goes_on(film, vec![vec![types(draft, "old ")]; 5]);
    let both = vec![types(draft, "both "), types(plan, "both ")];
    let new = vec![types(draft, "new ")];
    let new = goes_on(old[3].clone(), vec![new.clone(), new, both]);
    assert_eq!(new[2].version_of(draft), old[5].version_of(draft));
    assert_ne!(new[2], old[5]);
    Fork {
        life,
        draft,
        plan,
        records,
        old,
        new,
    }
}

/// Of the second time only the edits after it can be read. The draft does not go on from the first one. The others may, but
/// nobody knows that, so they are named too.
#[test]
fn what_fits_only_by_accident_is_left_out() {
    let fork = forked();
    let Fork {
        life, draft, plan, ..
    } = &fork;
    let mut history = life.begin();
    let database = history.database_mut();
    let known = fork.new[0].versions();
    let anew = Point::of(&fork.new[0], *draft, 5, 0, None).unwrap();
    let later = Point::of(&fork.new[2], *draft, 7, 0, Some(&known)).unwrap();
    assert_eq!(later.copies.len(), 1);
    for stored in &fork.records {
        for point in [&anew, &later] {
            if stored.id == point.row.after + 1 {
                database.put(point).unwrap();
            }
        }
        database.append(stored).unwrap();
    }
    let path = database.path().to_owned();
    history.close().unwrap();
    let conn = rusqlite::Connection::open(path).unwrap();
    for (change, rows) in [
        ("UPDATE points SET at_ms = 9 WHERE after_id = 5", 1),
        ("UPDATE copies SET at_ms = 9 WHERE after_id >= 5", 4),
    ] {
        assert_eq!(conn.execute(change, []), Ok(rows));
    }
    drop(conn);
    let recalled = life.opens().0.recall(None, 10).unwrap().unwrap();
    let project = recalled.past.project();
    assert_eq!(project.document(*draft), fork.old[5].document(*draft));
    assert_eq!(project.document(*plan), fork.new[3].document(*plan));
    let all: Vec<PartId> = project.documents().map(Document::part).collect();
    assert_eq!((recalled.older, recalled.missing), (all, vec![]));
}

/// Where the history begins anew nothing from before is what it was, whatever its version. Without the copy that was
/// made there it is told, also when that is known already.
#[test]
fn a_draft_at_a_new_beginning_is_never_taken_from_before_it() {
    // It is older there than any copy, or is at the version of the one before, or at that to which the edits lead.
    for n in 0..3 {
        let fork = forked();
        let Fork { life, draft, .. } = &fork;
        let mut history = life.begin();
        let database = history.database_mut();
        for stored in &fork.records[..5] {
            database.append(stored).unwrap();
        }
        let known = fork.old[0].versions();
        for point in [
            Point::of(&fork.old[4], *draft, 4, 0, Some(&known)),
            Point::of(&fork.new[n], *draft, 5, 0, None),
        ] {
            database.put(&point.unwrap()).unwrap();
        }
        let path = database.path().to_owned();
        history.close().unwrap();
        let conn = rusqlite::Connection::open(path).unwrap();
        let change = "DELETE FROM copies WHERE after_id = 5 AND part = ?1";
        assert_eq!(conn.execute(change, [draft.to_string()]), Ok(1));
        drop(conn);
        let mut history = life.opens().0;
        for _ in 0..2 {
            let recalled = history.recall(None, 10).unwrap().unwrap();
            let named = (recalled.older, recalled.missing);
            assert_eq!(named, (vec![*draft], vec![]), "{n}");
            history = history.repair().unwrap().0;
            assert_eq!(check(&mut history), Ok(()));
        }
    }
}

impl Fork {
    /// Writes edits and these points, and closes the history. Then these changes are made, each of so many rows. `?1` in
    /// them is the draft.
    fn opens_after(&self, edits: usize, points: &[&Point], changes: &[(&str, usize)]) -> History {
        let mut history = self.life.begin();
        let database = history.database_mut();
        for stored in &self.records[..edits] {
            database.append(stored).unwrap();
        }
        points.iter().for_each(|point| database.put(point).unwrap());
        let path = database.path().to_owned();
        history.close().unwrap();
        let conn = rusqlite::Connection::open(path).unwrap();
        for (change, rows) in changes {
            let done = conn.execute(change, [self.draft.to_string()]);
            assert_eq!(done, Ok(*rows), "{change}");
        }
        drop(conn);
        self.life.opens().0
    }
}

/// Behind a new beginning a draft comes to the version again that it had once before. When its later copies are gone, the
/// words from before are not what a later point lists.
#[test]
fn a_draft_is_never_taken_from_before_the_last_new_beginning() {
    for change in [
        "DELETE FROM copies WHERE after_id >= 5 AND part = ?1",
        "UPDATE copies SET at_ms = 9 WHERE after_id >= 5 AND part = ?1",
    ] {
        let fork = forked();
        let (draft, old, new) = (fork.draft, &fork.old, &fork.new);
        assert_eq!(new[1].version_of(draft), old[4].version_of(draft));
        let points = [
            Point::of(&old[4], draft, 4, 0, None).unwrap(),
            Point::of(&new[0], draft, 5, 0, None).unwrap(),
            Point::of(&new[1], draft, 6, 0, Some(&new[0].versions())).unwrap(),
        ];
        let points: Vec<&Point> = points.iter().collect();
        let mut history = fork.opens_after(6, &points, &[(change, 2)]);
        for n in 0..3 {
            let recalled = history.recall(None, 10).unwrap().unwrap();
            let named = (recalled.older, recalled.missing);
            assert_eq!(named, (vec![draft], vec![]), "{change}, repaired {n} times");
            history = history.repair().unwrap().0;
            assert_eq!(check(&mut history), Ok(()));
        }
    }
}

/// The same where the point itself cannot be read. Its copies say what everything was, whatever the versions are, and
/// what has no copy there is named.
#[test]
fn a_new_beginning_that_cannot_be_read_is_one_all_the_same() {
    let spoils = (
        "UPDATE points SET at_ms = 9 WHERE after_id = 5 AND ?1 = ?1",
        1,
    );
    let of_draft = "DELETE FROM copies WHERE after_id = 5 AND part = ?1";
    let of_others = "DELETE FROM copies WHERE after_id = 5 AND part <> ?1";
    let others = forked().new[2].documents().count() - 1;
    for gone in [vec![], vec![(of_draft, 1)], vec![(of_others, others)]] {
        let fork = forked();
        let (draft, plan, old, new) = (fork.draft, fork.plan, &fork.old, &fork.new);
        assert_eq!(new[2].version_of(draft), old[5].version_of(draft));
        let itself = new[2].part();
        let points = [
            Point::of(&old[4], draft, 4, 0, None).unwrap(),
            Point::of(&new[2], draft, 5, 0, None).unwrap(),
        ];
        let points: Vec<&Point> = points.iter().collect();
        let changes = [vec![spoils], gone.clone()].concat();
        let history = fork.opens_after(5, &points, &changes);
        let recalled = history.recall(None, 10).unwrap().unwrap();
        let project = recalled.past.project();
        for own in new[2].documents() {
            let is_draft = own.part() == draft;
            let has_copy = gone
                .iter()
                .all(|(change, _)| (*change == of_draft) != is_draft);
            let is_named = recalled.older.contains(&own.part());
            assert_eq!(is_named, !has_copy, "{gone:?}: {:?}", recalled.older);
            let read = project.document(own.part());
            assert!(
                is_named || read == Some(own),
                "{gone:?}: {read:?} is not {own:?}"
            );
        }
        assert!(project.document(plan).is_some() && recalled.missing.is_empty());
        // Nobody knows its fields.
        assert!(recalled.older.contains(&itself), "{gone:?}");
    }
}

/// Nothing says any more that there was a document but the index of the full copies, because the number in the row is
/// damaged and lower than where reading begins. After a repair only the note about the lost copy says it.
#[test]
fn a_document_of_which_only_a_lost_copy_is_known_is_named() {
    let mut story = Story::of(93, 1, 150);
    let start = story.len();
    let new = Document::new(PartId::random(), vec![para(1, ParaKind::Action, "New.")]);
    story.runs(vec![add_part(&new, None)]);
    let added = story.len();
    story.pastes(0, "later ", false);
    let after = story.len();
    story.pastes(0, "last ", false);
    let life = Life::new("damaged-number", story);
    let mut history = life.begin();
    life.writes(&mut history, after);
    put_points(history.database_mut(), &life.story, &[start, after]);
    life.writes_all(&mut history);
    history.close().unwrap();
    let point = life.story.point(after, Some(start));
    let copy = point.copies.iter().find(|copy| copy.part == new.part());
    let mut bytes = std::fs::read(life.folder.history(1)).unwrap();
    let number = number_of_copy(&bytes, copy.unwrap());
    bytes[number].copy_from_slice(&[0, 5]);
    std::fs::write(life.folder.history(1), bytes).unwrap();
    let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
    for change in [
        format!("DELETE FROM records WHERE id = {added}"),
        format!("UPDATE points SET data = x'00' WHERE after_id = {after}"),
    ] {
        assert_eq!(conn.execute(&change, []), Ok(1), "{change}");
    }
    // Otherwise it would be repaired at once.
    seal(&conn, "points");
    drop(conn);
    let (history, findings) = life.opens();
    assert_eq!(findings, Findings::default());
    let missing = |history: &History| history.recall(None, 1).unwrap().unwrap().missing;
    assert_eq!(missing(&history), [new.part()]);
    let (history, findings) = history.repair().unwrap();
    assert!(findings.lost_copies.copies[&new.part()].holds(after));
    assert_eq!(missing(&history), [new.part()]);
}

/// That a copy is lost is known of one document. When that of another one from the same point vanishes later, it is news.
#[test]
fn a_copy_that_is_lost_does_not_hide_that_another_one_is() {
    let fork = forked();
    let (draft, old) = (fork.draft, &fork.old);
    let points = [
        Point::of(&old[0], draft, 0, 0, None).unwrap(),
        Point::of(&old[3], draft, 3, 0, None).unwrap(),
    ];
    let points: Vec<&Point> = points.iter().collect();
    let spoils = "UPDATE copies SET at_ms = 9 WHERE after_id = 3 AND part = ?1";
    let history = fork.opens_after(4, &points, &[(spoils, 1)]);
    let (mut history, found) = history.repair().unwrap();
    let lost = &found.lost_copies;
    assert!(
        lost.count() == 1 && lost.copies[&draft].holds(3),
        "{found:?}"
    );
    assert_eq!(check(&mut history), Ok(()));
    let path = history.database().path().to_owned();
    history.close().unwrap();
    let conn = rusqlite::Connection::open(path).unwrap();
    let change = "DELETE FROM copies WHERE part = ?1 AND after_id = 3";
    assert_eq!(conn.execute(change, [fork.plan.to_string()]), Ok(1));
    drop(conn);
    let (mut history, _) = History::open(&fork.life.folder).unwrap().unwrap();
    let checked = check(&mut history);
    assert!(matches!(checked, Err(Fault::Damaged(_))), "{checked:?}");
}

/// A draft of which nothing was left was named when the history went on without it. That is said once.
#[test]
fn a_draft_that_is_known_to_be_gone_is_not_named_again() {
    let fork = forked();
    let (draft, plan, old) = (fork.draft, fork.plan, &fork.old);
    let other = drafts_of(&old[0])
        .into_iter()
        .find(|part| *part != draft)
        .unwrap();
    let without = |project: &Project| {
        let documents = project
            .documents()
            .filter(|own| own.part() != other)
            .cloned();
        let fields = project.fields().clone();
        Project::restore(
            project.part(),
            project.version(),
            fields,
            documents.collect(),
        )
        .unwrap()
    };
    let points = [
        // The other draft was open when the project was opened.
        Point::of(&old[0], other, 0, 0, None).unwrap(),
        Point::of(&without(&old[2]), draft, 2, 0, None).unwrap(),
    ];
    let points: Vec<&Point> = points.iter().collect();
    let spoils =
        format!("UPDATE copies SET at_ms = 9 WHERE after_id = 2 AND part = '{plan}' AND ?1 = ?1");
    let history = fork.opens_after(3, &points, &[(&spoils, 1)]);
    let recalled = history.recall(None, 10).unwrap().unwrap();
    assert!(recalled.past.project().document(other).is_none());
    assert_eq!((recalled.older, recalled.missing), (vec![plan], vec![]));
}

/// A project with a very long plan document, in which someone has typed 200 times in the draft.
fn with_a_long_plan(more: &[&Document]) -> Story {
    let mut project = Session::new(vec![]).project().clone();
    let long = (1..=130_000).map(|n| para(n, ParaKind::Action, ""));
    let long = Document::new_plan(PartId::from_u128(0xf1), long.collect());
    for plan in [&long].into_iter().chain(more.iter().copied()) {
        project.apply(&add_part(plan, None)).unwrap();
    }
    let mut story = Story::of_project(1, project);
    types(&mut story, 200);
    story
}

/// Someone types so many times at the start of the draft, and each time is a step.
fn types(story: &mut Story, times: u64) {
    let draft = story.drafts[0];
    for n in 0..times {
        let para = story.script(0, story.len()).paragraphs()[0].id;
        story.runs(vec![Command::InsertText {
            part: draft,
            at: Place { para, at: 0 },
            text: format!("{n} "),
        }]);
    }
}

/// Where something was put right the steps begin anew. In a very large project that must not cost more each time than
/// what was put right.
#[test]
fn the_last_steps_can_be_undone_however_much_is_wrong_before_them() {
    let gone = Document::new_plan(PartId::from_u128(0xf2), vec![]);
    let mut ruin = Ruin::of(with_a_long_plan(&[&gone]), 1);
    ruin.points.retain(|point| *point <= 190);
    // No point is whole, and most of them have something that no edit leads to. The last ones have not.
    let lost = (1..=180).map(|id| (What::Record(id), Harm::Removes));
    ruin.harms.extend(lost);
    ruin.harms.push((What::Copy(gone.part(), 0), Harm::Spoils));
    assert_undone_to(&ruin, 180);
}

/// All that was written after an edit can be undone in the draft, and that edit is where the steps begin.
#[track_caller]
fn assert_undone_to(ruin: &Ruin, start: u64) {
    let recalled = ruin.opens().recall(None, 10).unwrap().unwrap();
    assert!(assert_left(ruin, &recalled));
    assert_eq!(recalled.start, start);
    let mut session = Session::resume(recalled.past.clone());
    let story = ruin.story();
    assert_eq!(session.document(), story.script(0, story.len()));
    // Older steps are only put before these if they lead to this.
    let first = recalled.first.document(story.drafts[0]).unwrap();
    assert_eq!(first, story.script(0, start));
    undo_known(&mut session);
    assert_eq!(session.document(), story.script(0, start));
    assert_steps(ruin, recalled);
}

/// The same where no point can be read any more, but only the copies that were made there.
#[test]
fn undo_reaches_back_to_the_last_place_where_something_was_put_right() {
    let mut ruin = Ruin::of(with_a_long_plan(&[]), 1);
    ruin.points.retain(|point| *point <= 190);
    let points = ruin.points[1..].iter().map(|point| What::Point(*point));
    ruin.harms = points.map(|point| (point, Harm::Spoils)).collect();
    let lost = (1..=180).map(|id| (What::Record(id), Harm::Removes));
    ruin.harms.extend(lost);
    assert_undone_to(&ruin, 180);
}

/// A plan document is gone for good. That is no reason to forget what was written in the draft since, however long that
/// is.
#[test]
fn undo_does_not_end_early_because_a_document_is_gone() {
    let mut project = Session::new(vec![]).project().clone();
    let gone = Document::new_plan(PartId::from_u128(0xf2), vec![]);
    project.apply(&add_part(&gone, None)).unwrap();
    let mut story = Story::of_project(1, project);
    types(&mut story, 12_000);
    let mut ruin = Ruin::of(story, 3_700);
    ruin.harms.push((What::Copy(gone.part(), 0), Harm::Spoils));
    assert_undone_to(&ruin, 0);
}

/// Everything can be had but some copies, so that all edits since the last ones are gone through. Not all of the steps are
/// kept in memory then. Older ones are read again when they are needed, and so none may be left out that nobody could read
/// again.
#[test]
fn where_nothing_is_missing_older_steps_are_read_again() {
    let mut project = Session::new(vec![]).project().clone();
    let plan = Document::new_plan(PartId::from_u128(0xf2), vec![]);
    project.apply(&add_part(&plan, None)).unwrap();
    let writes = |story: &mut Story| {
        let para = plan.paragraphs()[0].id;
        story.runs(vec![Command::InsertText {
            part: plan.part(),
            at: Place { para, at: 0 },
            text: "once ".to_owned(),
        }]);
    };
    let plan_at = |after| (What::Copy(plan.part(), after), Harm::Spoils);
    for (is_changed, each, harms, start) in [
        (false, 5_000, vec![plan_at(5_000)], 20_000),
        // What the plan was up to there can only be had by way of the edits before.
        (true, 5_000, vec![plan_at(5_000), plan_at(15_000)], 10_000),
        // More points than anybody looks through in one go.
        (false, 100, vec![plan_at(100)], 19_800),
    ] {
        let mut story = Story::of_project(1, project.clone());
        writes(&mut story);
        types(&mut story, 11_000);
        if is_changed {
            writes(&mut story);
        }
        types(&mut story, 10_000);
        let mut ruin = Ruin::of(story, each);
        ruin.harms = harms;
        let history = ruin.opens();
        let recalled = history.recall(None, 10).unwrap().unwrap();
        assert!(recalled.is_damaged);
        assert!(!assert_left(&ruin, &recalled));
        assert_eq!(recalled.start, start);
        assert_steps(&ruin, recalled);
        // Older ones are read in portions for as long as they are wanted, each with what the one after it began from.
        let recalled = history.recall(None, 30_000).unwrap().unwrap();
        assert_eq!(recalled.start, 0);
        let mut session = Session::resume(recalled.past);
        undo_known(&mut session);
        assert_eq!(session.document(), ruin.story().script(0, 0));
    }
}

/// Nothing may be taken for damage because it is so much. These edits hold more than anybody may read without a reason,
/// and they are packed as well as the format allows, so that there is only just reason enough.
#[test]
fn however_much_there_is_all_of_it_is_read_back() {
    let mut project = Session::new(vec![]).project().clone();
    let plan = Document::new_plan(PartId::from_u128(0xf2), vec![]);
    project.apply(&add_part(&plan, None)).unwrap();
    let mut story = Story::of_project(1, project.clone());
    let draft = story.drafts[0];
    let text = "a".repeat(60_000);
    for n in 0..700 {
        types(&mut story, 1);
        let para = story.script(0, story.len()).paragraphs()[0].id;
        let at = Place { para, at: 0 };
        let puts = Command::InsertText {
            part: draft,
            at,
            text: text.clone(),
        };
        let takes = Command::DeleteText {
            part: draft,
            para,
            start: 0,
            end: text.len(),
        };
        story.runs(vec![puts]);
        story.runs(vec![takes]);
        assert_eq!(story.len(), 3 * (n + 1));
    }
    for harms in [vec![], vec![(What::Copy(plan.part(), 0), Harm::Spoils)]] {
        let mut ruin = Ruin::of(story.copied(2), 10_000);
        ruin.harms = harms;
        let mut history = ruin.opens();
        while history.database_mut().pack_some(&[], 1_000).unwrap() {}
        let recalled = history.recall(None, 10).unwrap().unwrap();
        assert_eq!(assert_left(&ruin, &recalled), !ruin.harms.is_empty());
        assert_eq!(recalled.bad, None);
        assert_eq!(
            (recalled.start, recalled.past.project().version_of(draft)),
            (0, Some(2_100))
        );
    }
}

/// The last point lists more documents than are looked up behind it.
#[test]
fn a_project_with_very_many_documents_is_read_like_any_other() {
    let project = Session::new(vec![]).project().clone();
    let itself = (project.part(), project.version(), project.fields().clone());
    let plans = (1..=100_100).map(|n| {
        let part = PartId::from_u128(0xf_0000_0000 + n);
        Document::new_plan(part, vec![para(n, ParaKind::Action, "An idea.")])
    });
    let documents = project.into_documents().chain(plans).collect();
    let project = Project::restore(itself.0, itself.1, itself.2, documents).unwrap();
    let mut story = Story::of_project(1, project);
    types(&mut story, 3);
    let ruin = Ruin::of(story, 2);
    let history = ruin.opens();
    let recalled = history.recall(None, 10).unwrap().unwrap();
    assert!(!recalled.is_damaged && !recalled.is_older());
    assert_eq!(recalled.past.project(), ruin.story().project(3));
}
