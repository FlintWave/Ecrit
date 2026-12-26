// SPDX-License-Identifier: GPL-3.0-or-later
//! Edits that go over a document very often go on with other lists than those that do not. Both have to come to the same.
//! In the tests of this crate the blocks and pieces are tiny and an edit goes over to them early, so that every edge is met.

#[path = "../tests/common/mod.rs"]
mod common;

use common::*;

use crate::large::{List, LongText};
use crate::text::Before;
use crate::{
    Command, Document, FieldChange, ParaId, ParaKind, Paragraph, PartId, Place, Project, Refusal,
};
use std::sync::Arc;

const PLAN: PartId = PartId::from_u128(0x91a);

/// Mostly less than four.
fn few_or_many(random: &mut Random, many: usize) -> usize {
    let limit = if random.one_in(8) { many } else { 4 };
    random.below(limit)
}

fn is_whole(list: &mut List<Arc<Paragraph>>, model: &[Arc<Paragraph>]) {
    assert_eq!(list.len(), model.len());
    for (row, para) in model.iter().enumerate() {
        assert_eq!(list.row_of(&para.id), Some(row));
        assert_eq!(list.get(row), para);
        assert!(list.holds(&para.id));
    }
}

#[test]
fn a_list_in_blocks_is_a_list() {
    for seed in 0..60 * times() {
        let mut random = Random(seed);
        let mut next = 0;
        let mut new = |count: usize| -> Vec<Arc<Paragraph>> {
            let paras = (0..count).map(|_| {
                next += 1;
                Arc::new(para(next, ParaKind::Action, ""))
            });
            paras.collect()
        };
        let mut model = new(random.below(40));
        let mut list = List::new(model.clone());
        for _ in 0..120 {
            let row = random.below(model.len() + 1);
            let count = few_or_many(&mut random, 40);
            if random.one_in(2) {
                let paras = new(count);
                list.insert(row, paras.clone());
                model.splice(row..row, paras);
            } else {
                let count = count.min(model.len() - row);
                let gone: Vec<_> = model.drain(row..row + count).collect();
                assert_eq!(list.remove(row, count), gone);
                assert!(gone.iter().all(|para| !list.holds(&para.id)));
                assert!(gone.iter().all(|para| list.row_of(&para.id).is_none()));
            }
            if let Some(row) = model
                .len()
                .checked_sub(1)
                .map(|last| random.below(last + 1))
            {
                assert_eq!(list.row_of(&model[row].id), Some(row));
                let row = random.below(model.len());
                assert_eq!(list.get(row), &model[row]);
                assert_eq!(list.get_mut(row), &mut model[row]);
                let rest = list.starting_at(random.below(model.len()));
                assert_eq!(rest.last(), model.last());
            }
            assert_eq!(list.len(), model.len());
        }
        is_whole(&mut list, &model);
        assert_eq!(list.into_items(), model);
    }
}

/// So many letters of one to four bytes.
fn letters(random: &mut Random, count: usize) -> Vec<char> {
    (0..count)
        .map(|_| *random.pick(&['a', 'é', '—', '😀']))
        .collect()
}

fn all_of(letters: &[char]) -> Before {
    Before::all_of(&letters.iter().collect::<String>())
}

#[test]
fn a_text_in_pieces_is_a_text() {
    for seed in 0..60 * times() {
        let mut random = Random(seed);
        let count = random.below(120);
        let mut model = letters(&mut random, count);
        let mut text = LongText::new(model.iter().collect());
        for _ in 0..120 {
            let (a, b) = (random.below(model.len() + 1), random.below(model.len() + 1));
            match random.below(5) {
                0 | 1 => {
                    let count = few_or_many(&mut random, 90);
                    let new = letters(&mut random, count);
                    text.insert(a, &new.iter().collect::<String>());
                    model.splice(a..a, new);
                }
                2 | 3 => {
                    let start = a.min(b);
                    let end = a.max(b).min(start + if random.one_in(8) { 90 } else { 4 });
                    let gone: String = model.drain(start..end).collect();
                    assert_eq!(text.remove(start, end), gone);
                }
                _ => {
                    // The two halves the other way round, and a bit between them.
                    let below = model.split_off(a);
                    let mut other = text.split_off(a);
                    assert_eq!((text.all(), other.all()), (all_of(&model), all_of(&below)));
                    let between = letters(&mut random, 5);
                    other.append(LongText::new(between.iter().collect()));
                    other.append(text);
                    text = other;
                    model = [below, between, model].concat();
                }
            }
            assert_eq!(text.all(), all_of(&model));
            let at = random.below(model.len() + 1);
            assert_eq!(text.find(at), Some(all_of(&model[..at])), "{at}");
            assert_eq!(text.find(model.len() + 1), None);
        }
        assert_eq!(text.into_text(), model.iter().collect::<String>());
    }
}

/// A draft with a plan, and a paragraph among them that is long.
fn project(random: &mut Random) -> Project {
    let mut project = Project::new(PROJECT, fields(&[("Genre", "Drama")]));
    let mut paras = long_script(1 + random.below(12));
    let count = random.below(120);
    paras.push(para(
        99_999,
        ParaKind::Action,
        &letters(random, count).iter().collect::<String>(),
    ));
    let draft = Document::new(DRAFT, paras).with_fields(fields(&[("Title", "Salt")]));
    let plan = Document::new_plan(PLAN, small_script());
    for document in [draft, plan] {
        project.apply(&add_part(&document, None)).unwrap();
    }
    project
}

fn versions(project: &Project) -> Vec<u64> {
    let versions = project.documents().map(Document::version);
    versions.chain([project.version()]).collect()
}

#[test]
fn a_large_edit_comes_to_the_same_as_its_commands_one_by_one() {
    let mut refused = [0; 2];
    for seed in 0..300 * times() {
        let mut random = Random(seed);
        let start = project(&mut random);
        // Each of them is an edit of its own here, which never lasts long enough to go over to anything.
        let mut trial = start.clone();
        let (mut commands, mut notices, mut reverse) = (vec![], vec![], vec![]);
        // Often in one part, so that this one is large.
        let is_one = random.one_in(2);
        for _ in 0..random.below(200) {
            let op = Op::random(&mut random);
            let command = match is_one {
                true => op.command(trial.document(DRAFT).unwrap()),
                false => op.project_command(&trial),
            };
            match trial.apply(&command) {
                Ok((told, back)) => {
                    commands.push(command);
                    notices.extend(told);
                    reverse.extend(back);
                }
                Err(refusal) if random.one_in(20) => {
                    // An edit with one that is refused is refused, for the same reason.
                    let mut large = start.clone();
                    let with_it = [&commands[..], &[command]].concat();
                    assert_eq!(large.apply_all(&with_it), Err(refusal), "{seed}");
                    assert_eq!(large, start);
                    assert_eq!(versions(&large), versions(&start));
                    refused[usize::from(commands.len() > 30)] += 1;
                }
                Err(_) => {}
            }
        }
        reverse.reverse();
        let mut large = start.clone();
        let (told, back) = large.apply_all(&commands).unwrap();
        assert_eq!((told, &back), (notices, &reverse), "{seed}");
        assert_eq!(large, trial);
        assert_eq!(versions(&large), versions(&trial));
        // Nothing takes back that a part was added.
        let was_added = |command: &Command| matches!(command, Command::AddPart { .. });
        if !commands.iter().any(was_added) {
            let (_, again) = large.apply_all(&back).unwrap();
            assert_eq!(large, start, "{seed}");
            large.apply_all(&again).unwrap();
            assert_eq!(large, trial, "{seed}");
        }
    }
    assert!(refused.iter().all(|count| *count > 20), "{refused:?}");
}

/// Whoever has a snapshot from before keeps it, whatever becomes of the paragraphs.
#[test]
fn a_snapshot_stays_as_it_is_while_a_large_edit_is_made() {
    let text = "Salt, and more salt. ".repeat(3);
    let mut document = Document::new(DRAFT, vec![para(1, ParaKind::Action, &text)]);
    let before = document.snapshot();
    let at = |at| Place {
        para: ParaId::from_u128(1),
        at,
    };
    let split = |n: u128| Command::Split {
        part: DRAFT,
        at: at(1),
        new_id: ParaId::from_u128(n + 2),
        new_kind: ParaKind::Note,
    };
    let join = |n: u128| Command::Join {
        part: DRAFT,
        first: ParaId::from_u128(1),
        second: ParaId::from_u128(n + 2),
    };
    let commands: Vec<Command> = (0..20).flat_map(|n| [split(n), join(n)]).collect();
    document.apply_all(&commands).unwrap();
    assert_eq!(document.paragraphs(), before.paragraphs());
    document.apply_all(&commands[..39]).unwrap();
    assert_eq!(document.paragraphs().len(), 2);
    assert_eq!(before.paragraphs().len(), 1);
    assert_eq!(before.paragraphs()[0].text, text);
}

/// All kinds of changes to very many fields, in one edit and one by one.
#[test]
fn many_changes_of_fields_come_to_the_same() {
    let mut refused = 0;
    for seed in 0..100 * times() {
        let mut random = Random(seed);
        let mut one_by_one = Project::new(PROJECT, fields(&[("Genre", "Drama"), (":own", "x")]));
        let start = one_by_one.clone();
        let mut commands = vec![];
        for _ in 0..random.below(120) {
            let own = if random.one_in(3) { ":" } else { "" };
            let name = |random: &mut Random| format!("{own}Key {}", random.below(30));
            let text = random.next().to_string();
            let change = match random.below(4) {
                0 => FieldChange::Set(text),
                1 => FieldChange::Remove,
                2 => FieldChange::Add { text, after: None },
                _ => {
                    let after = Some(name(&mut random).to_uppercase());
                    FieldChange::Add { text, after }
                }
            };
            let command = Command::SetField {
                part: PROJECT,
                name: name(&mut random),
                change,
            };
            match one_by_one.apply(&command) {
                Ok(_) => commands.push(command),
                Err(refusal) => {
                    let with_it = [&commands[..], &[command]].concat();
                    let mut project = start.clone();
                    assert_eq!(project.apply_all(&with_it), Err(refusal));
                    assert_ne!(refusal, Refusal::BadName);
                    assert_eq!(project, start);
                    refused += 1;
                }
            }
        }
        let mut at_once = start.clone();
        let (_, back) = at_once.apply_all(&commands).unwrap();
        assert_eq!(at_once, one_by_one);
        assert_eq!(at_once.version(), one_by_one.version());
        at_once.apply_all(&back).unwrap();
        assert_eq!(at_once, start);
    }
    assert!(refused > 1_000, "{refused}");
}
