// SPDX-License-Identifier: GPL-3.0-or-later
//! Two people change a script, and the two versions are combined. Nobody's words may be lost, the order of
//! the two may not matter, and combining again may change nothing.
//!
//! `ECRIT_SCRIPTS` is a folder with real scripts, `ECRIT_ROUNDS` multiplies the work, `ECRIT_FROM` is the
//! first seed, `ECRIT_ONE` the number of seeds, and `ECRIT_SHOW` names a check whose failures are printed.
mod common;
mod edits;

use std::collections::BTreeMap;
use std::sync::Mutex;

use common::plain;
use ecrit_core::combine::commands;
use ecrit_core::{Command, Origin, ParaKind, Paragraph, Place, Selection, Session};
use edits::check::*;
use edits::number;
use edits::triples::{Library, Triple, combined};

/// Which seeds failed each check.
type Failures = BTreeMap<&'static str, Vec<u64>>;

/// Runs a check for many seeds on several processors.
fn for_many(count: u64, check: impl Fn(u64) -> Vec<&'static str> + Sync) -> Failures {
    let from = number("ECRIT_FROM", 0);
    let count = match number("ECRIT_ONE", 0) {
        0 => count * number("ECRIT_ROUNDS", 1),
        one => one,
    };
    let next = Mutex::new(from..from + count);
    let failures: Mutex<Failures> = Mutex::default();
    std::thread::scope(|scope| {
        let threads = if number("ECRIT_ROUNDS", 1) > 1 { 8 } else { 2 };
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let Some(seed) = next.lock().unwrap().next() else {
                        break;
                    };
                    for name in check(seed) {
                        failures.lock().unwrap().entry(name).or_default().push(seed);
                    }
                }
            });
        }
    });
    let mut failures = failures.into_inner().unwrap();
    failures
        .values_mut()
        .for_each(|seeds| seeds.sort_unstable());
    for (name, seeds) in &failures {
        println!(
            "{name}: {} of {count}, {:?}",
            seeds.len(),
            &seeds[..seeds.len().min(12)]
        );
    }
    failures
}

fn show(title: &str, script: &[Paragraph]) {
    println!("  == {title}");
    for para in script {
        let text: String = para.text.replace('\n', " / ").chars().take(900).collect();
        println!(
            "    {:04x} {:?} | {text}",
            para.id.as_u128() >> 112,
            para.kind
        );
    }
}

fn is_shown(name: &str) -> bool {
    std::env::var("ECRIT_SHOW").is_ok_and(|shown| shown == name)
}

fn check_triple(library: &Library, seed: u64, ids_are_known: bool) -> Vec<&'static str> {
    let triple = Triple::random(library, seed);
    let (shared, [one, other]) = (&triple.shared, &triple.sides);
    let mut failed = vec![];
    if one.is_empty() || other.is_empty() {
        return failed;
    }
    let result = combined(Some(shared), one, other, ids_are_known).paras;
    let mut fail = |name: &'static str, what: &dyn Fn()| {
        if is_shown(name) {
            println!("---- {name} {seed}");
            what();
        }
        failed.push(name);
    };
    let show_all = || {
        show("shared", shared);
        show("one", one);
        show("other", other);
        show("combined", &result);
    };

    if combined(Some(shared), other, one, ids_are_known).paras != result {
        fail("swapped", &show_all);
    }
    let bounds = Bounds::new(shared, &[one, other], &triple.kinship);
    let lost = bounds.lost(&result);
    if !lost.is_empty() {
        fail("lost", &|| {
            println!("{lost:?}");

            show_all();
        });
    }
    let doubled = bounds.doubled(&result);
    if !doubled.is_empty() {
        fail("doubled", &|| {
            println!("{doubled:?}");
            show_all();
        });
    }
    for side in [one, other] {
        let again = combined(Some(shared), &result, side, ids_are_known).paras;
        if shape(&again) != shape(&result) {
            let sorted = |script: &[Paragraph]| {
                let mut shape = rough_shape(script);
                shape.sort_unstable_by(|one, other| one.1.cmp(&other.1));
                shape
            };
            let is_moved = sorted(&again) == sorted(&result);
            fail(if is_moved { "again-moved" } else { "again" }, &|| {
                show_all();
                show("again", &again);
            });
            break;
        }
    }
    // Compared with the version that it has just taken in, only one side changed.
    for side in [one, other] {
        let again = combined(Some(side), &result, side, ids_are_known).paras;
        let is_same = if ids_are_known {
            shape(&again) == shape(&result)
        } else {
            rough_shape(&again) == rough_shape(&result)
        };
        if !is_same {
            fail("newer", &|| {
                show_all();
                show("again", &again);
            });
            break;
        }
    }
    let alone = combined(Some(shared), one, shared, ids_are_known).paras;
    if ids_are_known && shape(&alone) != shape(one) || rough_shape(&alone) != rough_shape(one) {
        fail("alone", &|| {
            show("shared", shared);
            show("one", one);
            show("combined", &alone);
        });
    }
    if has_speech_without_name(&result)
        && ![one, other].into_iter().any(|s| has_speech_without_name(s))
    {
        fail("orphan", &show_all);
    }
    let names = under_other_names(&result, [one, other]);
    if !names.is_empty() {
        fail("name", &|| {
            println!("{names:?}");
            show_all();
        });
    }
    if ids_are_known {
        let headings = under_other_headings(&result, [one, other]);
        if !headings.is_empty() {
            fail("heading", &|| {
                println!("{headings:?}");
                show_all();
            });
        }
    }
    let failures = check_commands(shared, one, other, ids_are_known, &result);
    for name in failures {
        fail(name, &show_all);
    }
    let mut ids: Vec<_> = result.iter().map(|para| para.id).collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.len() < result.len() {
        fail("ids", &show_all);
    }
    let notes = result
        .iter()
        .filter(|para| para.kind == ParaKind::Note && para.text.starts_with(OTHER_VERSION));
    if notes.count() > 0 {
        failed.push("(with a note)");
    }
    failed
}

/// The commands have to make exactly the combined script of a live one, in one step.
fn check_commands(
    shared: &[Paragraph],
    one: &[Paragraph],
    other: &[Paragraph],
    ids_are_known: bool,
    result: &[Paragraph],
) -> Vec<&'static str> {
    let mut failed = vec![];
    let combined = combined(Some(shared), one, other, ids_are_known);
    let mut session = Session::new(one.to_vec());
    let changes = commands(&session.snapshot(), &combined).unwrap();
    if changes.commands.is_empty() {
        return if shape(one) == shape(result) {
            failed
        } else {
            vec!["commands"]
        };
    }
    if !run(&mut session, changes.commands) {
        return vec!["refused"];
    }
    let now = plain(session.document().paragraphs());
    let is_empty = result.is_empty() && shape(&now) == [(ParaKind::Action, "")];
    if shape(&now) != shape(result) && !is_empty {
        failed.push("commands");
    }
    // Everything that was in the script keeps its ID.
    let ids: Vec<_> = now.iter().map(|para| para.id).collect();
    let rows = one
        .iter()
        .filter(|para| result.iter().any(|new| new.id == para.id));
    if ids_are_known && !rows.clone().all(|para| ids.contains(&para.id)) {
        failed.push("identity");
    }
    session.undo(1).unwrap();
    if plain(session.document().paragraphs()) != one {
        failed.push("undo");
    }
    failed
}

fn run(session: &mut Session, commands: Vec<Command>) -> bool {
    let start = |session: &Session| {
        let para = session.document().paragraphs()[0].id;
        Selection::cursor(Place { para, at: 0 })
    };
    let before = start(session);
    let mut document = session.document().clone();
    if document.apply_all(&commands).is_err() {
        return false;
    }
    let para = document.paragraphs()[0].id;
    let after = Selection::cursor(Place { para, at: 0 });
    session
        .run(commands, Origin::OutsideFile, 0, before, after)
        .is_ok()
}

/// What may never happen, and what may happen in this many of a thousand scripts.
fn judge(failures: &Failures, count: u64, seldom: &[(&str, f64)]) {
    let count = if number("ECRIT_ONE", 0) == 0 {
        count * number("ECRIT_ROUNDS", 1)
    } else {
        return;
    };
    for (name, seeds) in failures.iter().filter(|(name, _)| !name.starts_with('(')) {
        let most = seldom.iter().find(|(other, _)| other == name);
        let most = most.map_or(0.0, |(_, most)| *most);
        let of_1000 = 1000.0 * seeds.len() as f64 / count as f64;
        assert!(of_1000 <= most, "{name}: {of_1000} of 1,000, {seeds:?}");
    }
}

#[test]
fn triples_with_ids() {
    let library = Library::new();
    let failures = for_many(700, |seed| check_triple(&library, seed, true));
    let seldom = [
        ("again", 6.0),
        ("again-moved", 16.0),
        ("doubled", 8.0),
        ("heading", 14.0),
    ];
    judge(&failures, 700, &seldom);
}

#[test]
fn triples_by_words_alone() {
    let library = Library::new();
    let failures = for_many(700, |seed| check_triple(&library, seed, false));
    let count = 700 * number("ECRIT_ROUNDS", 1);
    let seldom = [
        // Somebody wrote a line again in the same words, and the other changed the first one. By their words
        // alone the two cannot be told apart.
        ("lost", if count < 10_000 { 0.0 } else { 0.1 }),
        ("again", 35.0),
        ("again-moved", 18.0),
        ("doubled", 30.0),
        ("name", 2.0),
        ("newer", 6.0),
    ];
    judge(&failures, 700, &seldom);
}
