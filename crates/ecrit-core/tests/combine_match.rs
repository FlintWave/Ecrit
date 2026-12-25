// SPDX-License-Identifier: GPL-3.0-or-later
//! Which paragraph is which, after edits where the right answer is known.
//!
//! `ECRIT_SCRIPTS` is a folder with real scripts, and `ECRIT_ROUNDS` multiplies the work. With both, the
//! scores can be compared with those in `openspec/research/2026-12-24-outside-changes.md`:
//! `cargo test -p ecrit-core --release --test combine_match -- --nocapture scores`
mod common;
mod edits;

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;

use common::Random;
use ecrit_core::combine::{Matches, match_paras};
use ecrit_core::{ParaId, ParaKind, Paragraph};
use edits::made::made_script;
use edits::*;

fn matches(old: &[Paragraph], new: &[Paragraph]) -> Matches {
    match_paras(old, new, &AtomicBool::new(false)).unwrap()
}

/// How often the matcher was right, over many edited scripts.
#[derive(Clone, Copy, Debug, Default)]
struct Score {
    right: usize,
    wrong: usize,
    missed: usize,
    /// It took the other half of a paragraph that was cut or joined, or the copy of one.
    twin: usize,
    headings: usize,
    wrong_headings: usize,
}

impl Score {
    /// How many of a thousand.
    fn of_1000(&self, count: usize) -> f64 {
        1000.0 * count as f64 / (self.right + self.wrong + self.missed) as f64
    }

    fn add(&mut self, other: Self) {
        self.right += other.right;
        self.wrong += other.wrong;
        self.missed += other.missed;
        self.twin += other.twin;
        self.headings += other.headings;
        self.wrong_headings += other.wrong_headings;
    }
}

fn score(old: &[Paragraph], new: &[Paragraph], kinship: &Kinship) -> Score {
    let rows: HashMap<ParaId, usize> = old
        .iter()
        .enumerate()
        .map(|(n, para)| (para.id, n))
        .collect();
    let is_there = |id: ParaId| new.iter().any(|para| para.id == id);
    let mut score = Score::default();
    for (para, found) in new.iter().zip(matches(old, new).pairs) {
        // Blank lines are all the same.
        if para.text.is_empty() && para.kind != ParaKind::PageBreak {
            continue;
        }
        let is_heading = para.kind == ParaKind::SceneHeading;
        score.headings += usize::from(is_heading);
        let wanted = rows.get(&para.id).copied();
        match (found, wanted) {
            (found, wanted) if found == wanted => score.right += usize::from(wanted.is_some()),
            (None, _) => score.missed += 1,
            (Some(found), _) => {
                let found = &old[found];
                let is_kin =
                    kinship.of(para.id) == Some(found.id) || kinship.of(found.id) == Some(para.id);
                if is_kin && wanted.is_none() && !is_there(found.id) {
                    score.right += 1;
                } else if is_kin {
                    score.twin += 1;
                } else {
                    score.wrong += 1;
                    score.wrong_headings +=
                        usize::from(is_heading || found.kind == ParaKind::SceneHeading);
                }
            }
        }
    }
    score
}

const EVENING: [(Edit, usize); 12] = [
    (Edit::Touch, 12),
    (Edit::Retype, 6),
    (Edit::Replace, 2),
    (Edit::MoveScene, 1),
    (Edit::MoveLines, 2),
    (Edit::Split, 3),
    (Edit::Join, 2),
    (Edit::RemoveLines, 4),
    (Edit::RemoveScene, 1),
    (Edit::AddLines, 8),
    (Edit::AddScene, 1),
    (Edit::ChangeKind, 1),
];

const NEW_DRAFT: [(Edit, usize); 18] = [
    (Edit::Touch, 200),
    (Edit::Retype, 120),
    (Edit::Replace, 40),
    (Edit::MoveScene, 6),
    (Edit::MoveAndEditScene, 6),
    (Edit::SwapScenesWithOneHeading, 2),
    (Edit::MoveLines, 15),
    (Edit::MovePartOfScene, 3),
    (Edit::Split, 20),
    (Edit::Join, 15),
    (Edit::RemoveLines, 60),
    (Edit::RemoveScene, 10),
    (Edit::AddLines, 80),
    (Edit::AddScene, 8),
    (Edit::ChangeKind, 6),
    (Edit::CopyScene, 1),
    (Edit::Rename, 1),
    (Edit::LayOutAnew, 1),
];

/// Edits a script by a list, in random order.
fn edited(
    old: &[Paragraph],
    edits: &[(Edit, usize)],
    material: &Material,
    seed: u64,
) -> (Script, Kinship) {
    let mut editor = Editor::new(old, material, Random(seed));
    let edits = edits.iter().flat_map(|(edit, times)| vec![*edit; *times]);
    let mut edits: Vec<Edit> = edits.collect();
    for n in (1..edits.len()).rev() {
        let other = editor.random.below(n + 1);
        edits.swap(n, other);
    }
    for edit in edits {
        editor.apply(edit);
    }
    (editor.script, editor.kinship)
}

/// Every kind of edit, an evening's work and a new draft, on every script. Gives the sum.
fn scores(
    scripts: &[Script],
    material: &Material,
    rounds: u64,
    most_lines: usize,
) -> (Score, Score) {
    let once = [Edit::LayOutAnew, Edit::Rename];
    let mut lists: Vec<(String, Vec<(Edit, usize)>)> = Edit::ALL
        .iter()
        .map(|edit| {
            let times = if once.contains(edit) { 1 } else { 8 };
            (format!("{edit:?}"), vec![(*edit, times)])
        })
        .collect();
    lists.push(("an evening's work".to_owned(), EVENING.to_vec()));
    // As many as in the trial, or fewer where even the shortest script cannot take them.
    let lines = scripts.iter().map(Vec::len).min().unwrap();
    let share = |times: usize| (times * lines.min(most_lines) / most_lines).clamp(1, times);
    let draft = NEW_DRAFT.map(|(edit, times)| (edit, share(times)));
    lists.push(("a new draft".to_owned(), draft.to_vec()));
    let mut all = Score::default();
    let mut last = Score::default();
    println!(
        "{:<28}{:>8}{:>8}{:>8}  wrong headings",
        "of 1,000:", "wrong", "missed", "twins"
    );
    for (n, (name, edits)) in lists.iter().enumerate() {
        last = Score::default();
        for (m, old) in scripts.iter().enumerate() {
            for round in 0..rounds {
                let seed = round * 10_000 + (n * 100 + m) as u64;
                let (new, kinship) = edited(old, edits, material, seed);
                last.add(score(old, &new, &kinship));
            }
        }
        all.add(last);
        let of = |count| last.of_1000(count);
        let (wrong, missed, twin) = (of(last.wrong), of(last.missed), of(last.twin));
        println!(
            "{name:<28}{wrong:>8.3}{missed:>8.2}{twin:>8.2}{:>8}",
            last.wrong_headings
        );
    }
    println!(
        "all: {:.3} wrong, {:.2} missed, {} wrong headings of {}, {} paragraphs",
        all.of_1000(all.wrong),
        all.of_1000(all.missed),
        all.wrong_headings,
        all.headings,
        all.right + all.wrong + all.missed
    );
    (all, last)
}

#[test]
fn scores_on_scripts_that_make_no_sense() {
    let mut random = Random(77);
    let scripts: Vec<Script> = (0..3)
        .map(|_| script(&made_script(40, &mut random), &mut random))
        .collect();
    let material = Material::new(&made_script(60, &mut random));
    let (all, draft) = scores(&scripts, &material, 2 * number("ECRIT_ROUNDS", 1), 2_000);
    assert!(all.of_1000(all.wrong) <= 0.1, "{all:?}");
    assert!(draft.of_1000(draft.wrong) <= 2.0, "{draft:?}");
    assert!(all.of_1000(all.missed) <= 8.0, "{all:?}");
}

#[test]
fn scores_on_real_scripts() {
    // The six of the trial's last series, which nothing was tuned on, or whatever there is. New lines come
    // from scripts that none of the others is a draft of.
    const EDITED: [&str; 6] = [
        "Go-Shoot",
        "Charlie-FULL-PINK",
        "frankenweenie-conformed",
        "ops_venezuela_pilot_2",
        "mostly-genius",
        "little-women",
    ];
    let mut real = real_scripts();
    if real.len() < 2 {
        return;
    }
    let is_material = |name: &str| ["big-fish", "birthday"].contains(&name);
    let last = real.len() - 1;
    if !real.iter().any(|(name, _)| is_material(name)) {
        real[last].0 = "big-fish".to_owned();
    }
    let has_all = EDITED
        .iter()
        .all(|name| real.iter().any(|(other, _)| other == name));
    let (material, mut scripts): (Vec<_>, Vec<_>) =
        real.into_iter().partition(|(name, _)| is_material(name));
    scripts.retain(|(name, _)| !has_all || EDITED.contains(&name.as_str()));
    let lines: Vec<_> = material.into_iter().flat_map(|(_, shape)| shape).collect();
    let scripts: Vec<Script> = scripts
        .iter()
        .map(|(_, shape)| script(shape, &mut Random(5)))
        .collect();
    let (all, draft) = scores(
        &scripts,
        &Material::new(&lines),
        number("ECRIT_ROUNDS", 1),
        1,
    );
    assert!(all.of_1000(all.wrong) <= 0.1, "{all:?}");
    assert!(draft.of_1000(draft.wrong) <= 2.0, "{draft:?}");
}
