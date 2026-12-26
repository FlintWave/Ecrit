// SPDX-License-Identifier: GPL-3.0-or-later
//! Two people change a script, and the two versions are combined. Nobody's words may be lost, the order of
//! the two may not matter, and combining again may change nothing.
//!
//! `ECRIT_SCRIPTS` is a folder with real scripts, `ECRIT_ROUNDS` multiplies the work, `ECRIT_FROM` is the
//! first seed, `ECRIT_ONE` the number of seeds, and `ECRIT_SHOW` names a check whose failures are printed.
mod common;
mod edits;

use common::plain;
use ecrit_core::combine::commands;
use ecrit_core::{ParaKind, Paragraph, Session};
use edits::check::*;
use edits::many::{for_many, judge};
use edits::number;
use edits::triples::{Library, Triple, combined, run};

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
        let swapped = combined(Some(shared), other, one, ids_are_known).paras;
        fail("swapped", &|| {
            show_all();
            show("again", &swapped);
        });
    }
    let bounds = Bounds::new(shared, &[one, other], &triple.kinship);
    let lost = bounds.lost(&result);
    if !lost.is_empty() {
        let told = Bounds::of_files(shared, &[one, other]).lost(&result);
        let word = |lost: &String| lost.split(' ').next().map(str::to_owned);
        let is_told = lost
            .iter()
            .any(|lost| told.iter().any(|told| word(told) == word(lost)));
        let name = match () {
            () if ids_are_known => "lost",
            () if Bounds::is_only_a_heading(&lost) => "panel",
            () if is_told => "lost",
            () => "taken out",
        };
        fail(name, &|| {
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

#[test]
fn triples_with_ids() {
    let library = Library::new();
    let failures = for_many(500, |seed| check_triple(&library, seed, true));
    let seldom = [
        // A line whose name one side replaced throughout, and that the other gave to somebody else.
        ("name", 0.05),
        ("again", 6.0),
        ("again-moved", 16.0),
        ("doubled", 8.0),
        ("heading", 14.0),
    ];
    judge(&failures, 500, &seldom);
}

#[test]
fn triples_by_words_alone() {
    let library = Library::new();
    let failures = for_many(500, |seed| check_triple(&library, seed, false));
    let count = 500 * number("ECRIT_ROUNDS", 1);
    let seldom = [
        // Somebody wrote a line again in the same words, and the other changed the first one or took it out. By
        // their words alone the two cannot be told apart.
        ("taken out", if count < 10_000 { 0.0 } else { 0.1 }),
        ("again", 35.0),
        ("again-moved", 18.0),
        ("doubled", 30.0),
        ("name", 2.0),
        ("newer", if count < 10_000 { 0.0 } else { 0.1 }),
    ];
    judge(&failures, 500, &seldom);
}

/// All panels of a comic have the same heading but for the number, and there is little else to tell them by.
#[test]
fn comics_with_ids() {
    let library = Library::of_comics();
    let failures = for_many(400, |seed| check_triple(&library, seed, true));
    let seldom = [
        ("name", 0.05),
        ("again", 6.0),
        ("again-moved", 16.0),
        ("doubled", 2.0),
        ("heading", 22.0),
    ];
    judge(&failures, 400, &seldom);
}

#[test]
fn comics_by_words_alone() {
    let library = Library::of_comics();
    let failures = for_many(400, |seed| check_triple(&library, seed, false));
    let count = 400 * number("ECRIT_ROUNDS", 1);
    let seldom = [
        // One took out an empty panel, and the other put one there.
        ("panel", 3.0),
        ("taken out", if count < 10_000 { 0.0 } else { 0.4 }),
        ("again", 140.0),
        ("again-moved", 30.0),
        ("doubled", 48.0),
        ("name", 2.0),
        ("newer", if count < 10_000 { 0.0 } else { 0.1 }),
    ];
    judge(&failures, 400, &seldom);
}
