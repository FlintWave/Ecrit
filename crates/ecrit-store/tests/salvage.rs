// SPDX-License-Identifier: GPL-3.0-or-later
//! Projects of which something is damaged. Every part comes back as far as it can be had, whatever is wrong with the
//! others, and what is not as it was is named. That is compared with the rules written down as simply as they are.
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;

use common::core::{Random, add_part, para};
use common::{
    Life, Story, acknowledge, check, drafts_of, put_points, times, undo_known, without_own,
};
use ecrit_core::{Command, Document, Fields, ParaKind, PartId, Place, Project, Session};
use ecrit_store::history::open::{History, Recalled};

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
        let conn = rusqlite::Connection::open(path).unwrap();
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

    /// An edit counts if all of its records are good, for every part where it leads on from what is there.
    fn edits(&mut self, ruin: &Ruin, from: u64, to: u64) {
        let records = (from..=to).map(|id| &ruin.story().records[id as usize - 1]);
        let is_good = |id: u64| ruin.is_good(What::Record(id));
        let Some(good) = records.clone().find(|stored| is_good(stored.id)) else {
            return;
        };
        let is_whole = (from..=to).all(is_good);
        if is_whole {
            self.open.push(good.record.open);
        }
        for stored in records {
            let part = stored.record.part().unwrap();
            let is_new = matches!(
                stored.record.commands[0],
                ecrit_core::Command::AddPart { .. }
            );
            let version = self.versions.get(&part);
            let mut fits = is_whole && !self.behind.contains(&part);
            fits &= version == Some(&stored.record.base) || (is_new && version.is_none());
            if let Some(unknown) = self.unknown.as_ref().filter(|own| own.part() == part) {
                let mut unknown = unknown.clone();
                fits &= unknown.apply_all(&stored.record.commands).is_ok();
            }
            if fits {
                if let Some(unknown) = self.unknown.as_mut().filter(|own| own.part() == part) {
                    unknown.apply_all(&stored.record.commands).unwrap();
                }
                let version = stored.record.base + stored.record.commands.len() as u64;
                self.versions.insert(part, version);
            } else {
                self.behind.insert(part);
            }
        }
    }

    /// A copy says what its document was. A point says what every part was.
    fn comes_to(&mut self, ruin: &Ruin, after: u64) {
        let project = ruin.story().project(after);
        for part in ruin.copied(after) {
            if ruin.is_good(What::Copy(part, after)) {
                let version = project.version_of(part).unwrap();
                self.versions.insert(part, version);
                self.behind.remove(&part);
            }
        }
        if !ruin.is_good(What::Point(after)) {
            return;
        }
        self.open.push(ruin.story().open(after));
        self.unknown = None;
        self.versions.insert(project.part(), project.version());
        self.behind.remove(&project.part());
        for own in project.documents() {
            let version = self.versions.get(&own.part());
            if version != Some(&own.version()) {
                self.behind.insert(own.part());
            }
        }
    }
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
                let is_told = told.any(|after| findings.lost_copies.holds(after));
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

/// Where something was put right the steps begin anew, and in a very large project that can only be done so often. The
/// steps since the last point can be undone all the same.
#[test]
fn the_last_steps_can_be_undone_however_much_is_wrong_before_them() {
    let mut project = Session::new(vec![]).project().clone();
    let long = (1..=130_000).map(|n| para(n, ParaKind::Action, ""));
    let long = Document::new_plan(PartId::from_u128(0xf1), long.collect());
    let gone = Document::new_plan(PartId::from_u128(0xf2), vec![]);
    for plan in [&long, &gone] {
        project.apply(&add_part(plan, None)).unwrap();
    }
    let mut story = Story::of_project(1, project);
    let draft = story.drafts[0];
    for n in 0..200 {
        let para = story.script(0, n).paragraphs()[0].id;
        story.runs(vec![Command::InsertText {
            part: draft,
            at: Place { para, at: 0 },
            text: format!("{n} "),
        }]);
    }
    let mut ruin = Ruin::of(story, 1);
    ruin.points.retain(|point| *point <= 190);
    // No point is whole, and every one of them has something that no edit leads to.
    let lost = (1..=190).map(|id| (What::Record(id), Harm::Removes));
    ruin.harms.extend(lost);
    ruin.harms.push((What::Copy(gone.part(), 0), Harm::Spoils));
    let recalled = ruin.opens().recall(None, 10).unwrap().unwrap();
    assert!(assert_left(&ruin, &recalled));
    let mut session = Session::resume(recalled.past);
    assert_eq!(session.document(), ruin.story().script(0, 200));
    undo_known(&mut session);
    assert_eq!(session.document(), ruin.story().script(0, 190));
}
