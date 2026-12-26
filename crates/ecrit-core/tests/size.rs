// SPDX-License-Identifier: GPL-3.0-or-later
//! No size is too large: one edit can have a hundred thousand changes, in any order, in a script of a hundred thousand
//! paragraphs. It is made, undone, redone and read back, and how much work that is grows with the size of the edit and of the
//! script, and not with one times the other.
//!
//! Times are printed always and checked only in release builds:
//! `cargo test -p ecrit-core --release --test size -- --nocapture --test-threads=1`
mod common;

use std::time::{Duration, Instant};

use common::*;
use ecrit_core::{
    Command, Document, FieldChange, Origin, ParaId, ParaKind, PartId, Past, Place, Project, Record,
    Selection, Session,
};

const PARAS: usize = 100_000;

/// Work on a script, counted as [`Document::work`] does. So often the whole script is gone over by an edit of any size.
const PASSES: u64 = 200;
/// For each command as much as this is allowed besides.
const EACH: u64 = 100_000;
/// Some ten times what it takes here.
const LIMIT: Duration = Duration::from_secs(4);

fn size(document: &Document) -> u64 {
    let paras = document.paragraphs().iter();
    paras.map(|para| 16 + para.text.len() as u64).sum()
}

/// The order in which someone goes through a script: down, up, or from anywhere to anywhere.
fn orders<T: Clone>(items: &[T]) -> [(&'static str, Vec<T>); 3] {
    let mut random = Random(7);
    let mut mixed = items.to_vec();
    mixed.sort_by_cached_key(|_| random.next());
    let up = items.iter().rev().cloned().collect();
    [("down", items.to_vec()), ("up", up), ("mixed", mixed)]
}

/// Makes one edit, undoes and redoes it, and reads all three back. Everything has to be the same, and little work.
fn goes_through(what: &str, script: &Document, commands: Vec<Command>) {
    let count = commands.len() as u64;
    let mut session = Session::of(script.clone());
    let first = script.paragraphs()[0].id;
    let here = Selection::cursor(Place { para: first, at: 0 }).within(script.part());
    let most = PASSES * size(script) + EACH * count;
    let mut after = vec![];
    let time = |what: &str, work: &mut dyn FnMut()| {
        let begun = Instant::now();
        work();
        let taken = begun.elapsed();
        println!("{what}: {taken:.0?} (limit {LIMIT:?})");
        if !cfg!(debug_assertions) {
            assert!(taken < LIMIT, "{what} took {taken:?}, over {LIMIT:?}");
        }
    };
    let mut commands = Some(commands);
    let mut snapshot = script.snapshot();
    for way in ["made", "undone", "redone"] {
        let begun = session.document().work();
        time(&format!("{what}, {count} commands, {way}"), &mut || {
            let outcome = match way {
                "made" => session.run(commands.take().unwrap(), Origin::Menu, 0, here, here),
                "undone" => session.undo(0),
                _ => session.redo(0),
            };
            let notices = about(DRAFT, &outcome.unwrap().notices);
            snapshot.follow(session.document(), &notices);
        });
        let work = session.document().work() - begun;
        assert!(work < most, "{what}, {way}: {work} bytes, over {most}");
        assert!(snapshot == session.snapshot(), "{what}, {way}");
        after.push(session.document().clone());
    }
    assert!(after[1] == *script, "{what}: undo leaves something else");
    assert!(after[2] == after[0] && after[0] != after[1], "{what}");
    let records: Vec<Record> = session
        .records()
        .iter()
        .map(|record| Record::clone(record))
        .collect();
    let mut past = (None, Some(records));
    time(&format!("{what}, all three read back"), &mut || {
        let records = past.1.take().unwrap();
        past.0 = Some(Past::read(script.clone(), true, records).unwrap());
    });
    let past = past.0;
    assert!(past.unwrap().document() == &after[2], "{what}");
}

fn ids(document: &Document) -> Vec<ParaId> {
    document.paragraphs().iter().map(|para| para.id).collect()
}

#[test]
fn a_new_line_behind_every_paragraph() {
    let script = Document::new(DRAFT, long_script(PARAS));
    for (order, ids) in orders(&ids(&script)) {
        let lines = ids.iter().enumerate().map(|(n, id)| Command::InsertParas {
            part: DRAFT,
            after: Some(*id),
            paras: vec![para(1_000_000 + n as u128, ParaKind::Action, "Salt.")],
        });
        let what = format!("a line behind each, {order}");
        goes_through(&what, &script, lines.collect());
    }
}

#[test]
fn every_paragraph_is_moved_cut_in_two_and_joined() {
    let script = Document::new(DRAFT, long_script(PARAS));
    let there = ids(&script);
    let mut random = Random(3);
    let moves = there.chunks(3).filter_map(|ids| {
        let after = *random.pick(&there);
        (!ids.contains(&after)).then(|| Command::MoveParas {
            part: DRAFT,
            ids: ids[..1].to_vec(),
            after: Some(after),
        })
    });
    // A paragraph can already stand where it is to go, because another one has moved away.
    let mut trial = script.clone();
    let moves: Vec<Command> = moves.take(3_000).collect();
    let fits = moves
        .into_iter()
        .filter(|command| trial.apply(command).is_ok());
    goes_through("scenes moved about", &script, fits.collect());
    for (order, ids) in orders(&there) {
        let new = |n: usize| ParaId::from_u128(1_000_000 + n as u128);
        let cut = ids.iter().enumerate().map(|(n, id)| Command::Split {
            part: DRAFT,
            at: Place { para: *id, at: 2 },
            new_id: new(n),
            new_kind: ParaKind::Lyric,
        });
        let join = ids.iter().enumerate().map(|(n, id)| Command::Join {
            part: DRAFT,
            first: *id,
            second: new(n),
        });
        let other = ids.iter().map(|id| Command::ChangeKind {
            part: DRAFT,
            para: *id,
            kind: ParaKind::Note,
        });
        let commands = cut.chain(join).chain(other).collect();
        goes_through(
            &format!("cut, joined and changed, {order}"),
            &script,
            commands,
        );
    }
}

/// Someone has pasted a text without a single empty line, and then replaces a word everywhere, or starts a paragraph at each.
#[test]
fn one_paragraph_as_long_as_ten_novels() {
    let text = "The lamp turns, étoile, and turns. ".repeat(100_000);
    let each = text.chars().count() / 100_000;
    let script = Document::new(DRAFT, vec![para(1, ParaKind::Action, &text)]);
    let places: Vec<usize> = (0..100_000).map(|n| n * each + 4).collect();
    for (order, places) in orders(&places) {
        let at = |at| Place { para: id(1), at };
        let commands = places.iter().flat_map(|place| {
            [
                Command::DeleteText {
                    part: DRAFT,
                    para: id(1),
                    start: *place,
                    end: place + 4,
                },
                Command::InsertText {
                    part: DRAFT,
                    at: at(*place),
                    text: "mule".to_owned(),
                },
            ]
        });
        goes_through(
            &format!("a word replaced, {order}"),
            &script,
            commands.collect(),
        );
    }
    // From the end up, so that each cut is in the paragraph that was there at the start. And from the top down, where each is
    // in the rest.
    let up = places
        .iter()
        .enumerate()
        .rev()
        .map(|(n, place)| Command::Split {
            part: DRAFT,
            at: Place {
                para: id(1),
                at: *place,
            },
            new_id: id(2 + n as u128),
            new_kind: ParaKind::Action,
        });
    goes_through("cut into lines, up", &script, up.collect());
    let down = places.iter().enumerate().map(|(n, _)| Command::Split {
        part: DRAFT,
        at: Place {
            para: id(1 + n as u128),
            at: if n == 0 { 4 } else { each },
        },
        new_id: id(2 + n as u128),
        new_kind: ParaKind::Action,
    });
    goes_through("cut into lines, down", &script, down.collect());
}

/// Each new paragraph takes the memory of its own text, and not that of the one it was cut from.
#[test]
fn lines_cut_from_a_long_text_one_after_another() {
    let text = "The lamp turns. ".repeat(100_000);
    let mut session = Session::of(Document::new(DRAFT, vec![para(1, ParaKind::Action, &text)]));
    for n in 0..200 {
        let at = place(1 + n, 16);
        let cut = Command::Split {
            part: DRAFT,
            at,
            new_id: id(2 + n),
            new_kind: ParaKind::Action,
        };
        let here = Selection::cursor(at).within(DRAFT);
        session
            .run(vec![cut], Origin::Typing, 0, here, here)
            .unwrap();
    }
    let paras = session.document().paragraphs().iter();
    let taken: usize = paras.map(|para| para.text.capacity()).sum();
    assert!(taken < 2 * text.len(), "{taken} bytes for {}", text.len());
}

/// All of a long text is cut in two and joined again, over and over. Nobody writes like that, but a file can say so.
#[test]
fn cut_in_two_and_joined_for_ever() {
    let text = "The lamp turns. ".repeat(1 << 16);
    let mut paras = long_script(1_000);
    paras.insert(500, para(1_000_000, ParaKind::Action, &text));
    let script = Document::new(DRAFT, paras);
    let cut = Command::Split {
        part: DRAFT,
        at: place(1_000_000, 1 << 19),
        new_id: id(2_000_000),
        new_kind: ParaKind::Action,
    };
    let join = Command::Join {
        part: DRAFT,
        first: id(1_000_000),
        second: id(2_000_000),
    };
    let mut commands = vec![[cut, join]; 50_000].concat();
    commands.pop();
    goes_through("cut and joined", &script, commands);
}

/// Nobody has so many keys on a title page. But if someone did, it would be no reason to refuse a change.
#[test]
fn very_many_fields_in_one_edit() {
    let part = PartId::from_u128(9);
    let names: Vec<String> = (0..50_000).map(|n| format!("Key {n}")).collect();
    let start = Project::new(part, fields(&[("Genre", "Drama")]));
    let mut project = start.clone();
    let of_all = |change: &dyn Fn(usize) -> FieldChange| -> Vec<Command> {
        let names = names.iter().enumerate();
        let commands = names.map(|(n, name)| Command::SetField {
            part,
            name: name.clone(),
            change: change(n),
        });
        commands.collect()
    };
    let begun = Instant::now();
    let after = |n: usize| (!n.is_multiple_of(7)).then(|| names[n - 1].clone());
    let adds = of_all(&|n| FieldChange::Add {
        text: n.to_string(),
        after: after(n),
    });
    let sets = of_all(&|n| FieldChange::Set(format!("{n}, but other")));
    let (_, back) = project.apply_all(&[adds, sets].concat()).unwrap();
    assert_eq!(project.fields().as_slice().len(), 50_001);
    assert_eq!(project.fields().get("KEY 4711"), Some("4711, but other"));
    project.apply_all(&back).unwrap();
    assert!(project == start);
    let taken = begun.elapsed();
    println!("50,000 fields added, changed and taken out: {taken:.0?}");
    if !cfg!(debug_assertions) {
        assert!(taken < LIMIT, "{taken:?}");
    }
}
