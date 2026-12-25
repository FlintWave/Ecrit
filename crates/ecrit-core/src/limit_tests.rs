// SPDX-License-Identifier: GPL-3.0-or-later
//! The limit on the work of an edit. It is the same where an edit is made and where it is read back, and what was made
//! can be undone. An edit that goes beyond the real limit takes many seconds, so these allow much less.

#[path = "../tests/common/mod.rs"]
mod common;

use common::*;

use crate::{
    Command, Document, Misfit, Origin, ParaId, ParaKind, PartId, Past, Place, Project, Record,
    Refusal, Selection, Session, Spot,
};

const PLAN: PartId = PartId::from_u128(0x91a);

/// A draft with a plan, and so much allowed for one edit.
fn project(passes: u64, work: u64) -> Project {
    let mut project = Project::new(PROJECT, fields(&[("Genre", "Drama")]));
    let draft = Document::new(DRAFT, long_script(12)).with_fields(fields(&[("Title", "Salt")]));
    let plan = Document::new_plan(PLAN, small_script());
    for document in [draft, plan] {
        project.apply(&add_part(&document, None)).unwrap();
    }
    project.set_most(passes, work);
    project
}

fn somewhere(project: &Project, random: &mut Random) -> Spot {
    let documents: Vec<&Document> = project.documents().collect();
    let document = *random.pick(&documents);
    let op = Op::random(random);
    let (anchor, cursor) = (
        op.place(document, op.a, op.b),
        op.place(document, op.b, op.c),
    );
    Selection { anchor, cursor }.within(document.part())
}

/// Commands that fit one after another, and the project after them.
fn commands(project: &Project, random: &mut Random) -> (Vec<Command>, Project) {
    let mut trial = project.clone();
    let mut commands = vec![];
    for _ in 0..=random.below(25) {
        let command = Op::random(random).project_command(&trial);
        if !command.is_no_step() && trial.apply(&command).is_ok() {
            commands.push(command);
        }
    }
    (commands, trial)
}

fn versions(project: &Project) -> Vec<u64> {
    let versions = project.documents().map(Document::version);
    versions.chain([project.version()]).collect()
}

/// Records of a session that has just made one edit.
fn new_records(session: &Session, so_far: usize) -> Vec<Record> {
    let records = session.records()[so_far..].iter();
    records.map(|record| Record::clone(record)).collect()
}

#[test]
fn an_edit_is_refused_when_it_is_made_if_it_would_be_when_it_is_read() {
    let (mut made, mut refused, mut replayed) = (0, 0, 0);
    for seed in 0..60 * times() {
        let mut random = Random(seed);
        // Either the size of the parts decides, or a number of bytes.
        let by_size = seed.is_multiple_of(2);
        let most = 1 + random.below(5) as u64;
        let start = if by_size {
            project(most, 0)
        } else {
            project(0, 2_000 * most)
        };
        let mut past = Past::of_project(start.clone(), DRAFT, true).unwrap();
        let mut session = Session::of_project(start, DRAFT).unwrap();
        for _ in 0..40 {
            let so_far = session.records().len();
            let before = somewhere(session.project(), &mut random);
            // The page asks for places all the time, and what it asked last must not count.
            let looked_at = somewhere(session.project(), &mut random);
            session.project().check(looked_at).unwrap();
            let result = match random.below(6) {
                n @ (0 | 1) => {
                    let result = if n == 0 {
                        session.undo(0)
                    } else {
                        session.redo(0)
                    };
                    replayed += usize::from(result.is_ok());
                    // Whatever was done can be taken back. With so few passes that is so only while the parts keep
                    // their size.
                    let is_known = matches!(result, Ok(_) | Err(Refusal::Nothing));
                    assert!(
                        is_known || by_size && result == Err(Refusal::TooMuch),
                        "{result:?}"
                    );
                    result
                }
                _ => {
                    let (commands, trial) = commands(session.project(), &mut random);
                    if commands.is_empty() {
                        continue;
                    }
                    let after = somewhere(&trial, &mut random);
                    let so_far = (session.project().clone(), versions(session.project()));
                    let result = session.run(commands.clone(), Origin::Menu, 0, before, after);
                    if result.is_err() {
                        assert_eq!(result, Err(Refusal::TooMuch));
                        assert_eq!(session.project(), &so_far.0);
                        assert_eq!(versions(session.project()), so_far.1);
                        // One that somebody else has made is refused as well.
                        let mut generous = so_far.0;
                        generous.set_most(1_000, 0);
                        let mut other = Session::of_project(generous, DRAFT).unwrap();
                        other.run(commands, Origin::Menu, 0, before, after).unwrap();
                        let mut trial = past.clone();
                        let added = new_records(&other, 0).into_iter();
                        let added = added.map(|record| trial.add(record)).find(Result::is_err);
                        assert_eq!(added, Some(Err(Misfit::TooMuch)));
                        assert_eq!(trial.project(), past.project());
                        refused += 1;
                        continue;
                    }
                    made += 1;
                    result
                }
            };
            for record in new_records(&session, so_far) {
                past.add(record).unwrap();
            }
            assert_eq!(result.is_ok(), session.records().len() > so_far);
            assert_eq!(past.project(), session.project());
        }
    }
    println!("{made} made, {refused} refused, {replayed} undone or redone");
    assert!(made > 500 && refused > 200 && replayed > 200);
}

/// Undo goes through the parts in the other order. A small one that comes first must not be measured by its own size
/// alone, when the edit was allowed because a large one belongs to it.
#[test]
fn all_parts_of_an_edit_count_from_its_start() {
    let mut session = Session::of_project(project(1, 0), DRAFT).unwrap();
    let insert = |part, para| Command::InsertText {
        part,
        at: Place { para, at: 0 },
        text: "a".to_owned(),
    };
    let take_out = Command::DeleteText {
        part: PLAN,
        para: id(1),
        start: 0,
        end: 1,
    };
    let draft = session.document().paragraphs()[0].id;
    let mut commands = vec![insert(DRAFT, draft)];
    for _ in 0..8 {
        commands.extend([insert(PLAN, id(1)), take_out.clone()]);
    }
    let before = Selection::cursor(place(1, 0)).within(PLAN);
    let work = |session: &Session| session.project().document(PLAN).unwrap().work();
    let start = work(&session);
    let made = session.run(commands, Origin::Menu, 0, before, before);
    made.unwrap();
    let size = session.project().document(PLAN).unwrap().size();
    let work = work(&session) - start;
    assert!(work > 2 * size, "{work} bytes in a part of {size}");
    session.undo(0).unwrap();
    session.redo(0).unwrap();
}

/// Whoever goes down the script finds every paragraph right below the last one. Undo starts with the lowest, so it goes
/// down and up again. An edit that is only just allowed can be taken back all the same.
#[test]
fn undo_may_be_more_work_than_the_edit() {
    let makes = |work: u64| {
        let mut session = Session::of_project(project(0, work), DRAFT).unwrap();
        let paras = session.document().paragraphs();
        let ids: Vec<ParaId> = paras.iter().map(|para| para.id).collect();
        let before = Selection::cursor(Place {
            para: ids[0],
            at: 0,
        })
        .within(DRAFT);
        let made = session.change_kind(before, &ids, ParaKind::Lyric, 0);
        made.map(|_| session)
    };
    let least = (0..10_000).find(|work| makes(*work).is_ok());
    let least = least.expect("an edit of a few hundred bytes");
    assert_eq!(makes(least - 1).err(), Some(Refusal::TooMuch));
    let mut session = makes(least).unwrap();
    session.undo(0).unwrap();
    session.redo(0).unwrap();
}
