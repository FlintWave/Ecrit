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

use common::{Random, para};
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

/// The short way to write a script: `# heading`, `NAME: speech`, `> transition`, and anything else is action.
fn written(short: &str) -> Vec<Paragraph> {
    let mut paras = vec![];
    let mut add = |kind: ParaKind, text: &str| paras.push(para(0, kind, text));
    for line in short.trim().lines().map(str::trim) {
        if let Some(heading) = line.strip_prefix("# ") {
            add(ParaKind::SceneHeading, heading);
        } else if let Some(transition) = line.strip_prefix("> ") {
            add(ParaKind::Transition, transition);
        } else if let Some((name, speech)) = line
            .split_once(": ")
            .filter(|(name, _)| name.to_uppercase() == *name)
        {
            add(ParaKind::Character, name);
            add(ParaKind::Dialogue, speech);
        } else {
            add(ParaKind::Action, line);
        }
    }
    paras
}

/// For every new paragraph the row of the old one, as people would write it down: `0 1 - 3`.
fn found(old: &str, new: &str) -> String {
    let pairs = matches(&written(old), &written(new)).pairs;
    let rows = pairs
        .iter()
        .map(|row| row.map_or("-".to_owned(), |row| row.to_string()));
    rows.collect::<Vec<_>>().join(" ")
}

#[test]
fn rule_1_runs_that_stand_once_are_the_same_wherever_they_are() {
    let hall = "# INT. HALL\nThe clock has stopped at noon.\nBEN: Yes.";
    let cellar = "# INT. CELLAR\nSomething drips behind the wall.\nBEN: Yes.";
    let attic = "# INT. ATTIC\nBoxes of old letters everywhere.\nBEN: Yes.";
    let old = [hall, cellar, attic].join("\n");
    let new = [attic, hall, cellar].join("\n");
    assert_eq!(found(&old, &new), "8 9 10 11 0 1 2 3 4 5 6 7");
    // Three words that stand somewhere else are no proof of anything.
    let old = "# INT. HALL\nThe clock ticks.\n# INT. BAR\nA glass breaks on the floor of the bar.";
    let new = "# INT. HALL\nNobody is here tonight but us.\n# INT. BAR\nA glass breaks on the floor of the bar.\nThe clock ticks.";
    assert_eq!(found(old, new), "0 - 2 3 -");
}

#[test]
fn rule_2_between_the_same_neighbors_enough_words_are_enough() {
    let old = "# INT. HALL\nThe old clock on the wall has stopped.\nBEN: I know.";
    let half = "# INT. HALL\nThe broken clock on a wall has stopped again.\nBEN: I know.";
    assert_eq!(found(old, half), "0 1 2 3");
    let other = "# INT. HALL\nTwo children run up the stairs.\nBEN: I know.";
    assert_eq!(found(old, other), "0 - 2 3");
    // A third of the words are the same by accident.
    let third = "# INT. HALL\nThe old man behind the bar wipes a glass.\nBEN: I know.";
    assert_eq!(found(old, third), "0 - 2 3");
    // Short lines need more. "I don't know." is not "I know."
    let short = "# INT. HALL\nThe old clock on the wall has stopped.\nBEN: You know?";
    assert_eq!(found(old, short), "0 1 - -");
}

#[test]
fn rule_3_a_long_line_that_moved_and_changed_needs_a_clear_lead() {
    let old = "# INT. HALL\nMara counts the seconds between two flashes of the lamp.\n# INT. BAR\nA glass breaks somewhere.\n# INT. ATTIC\nBoxes of old letters stand everywhere.";
    let new = "# INT. HALL\nNobody is here tonight but us.\n# INT. BAR\nA glass breaks somewhere.\n# INT. ATTIC\nBoxes of old letters stand everywhere.\nMara counts the minutes between two flashes of the lamp.";
    assert_eq!(found(old, new), "0 - 2 3 4 5 1");
    // With two old lines that are nearly the same, nobody can tell which one it is.
    let twice = old.replace(
        "A glass breaks somewhere.",
        "Mara counts the seconds between three flashes of the lamp.",
    );
    let moved = new.replace(
        "A glass breaks somewhere.",
        "Two children run up the stairs.",
    );
    assert!(
        found(&twice, &moved).ends_with(" -"),
        "{}",
        found(&twice, &moved)
    );
}

#[test]
fn rule_4_the_first_piece_keeps_the_identity() {
    let whole = "# INT. HALL\nThe lights go out. Somewhere below, a door slams shut.";
    let cut = "# INT. HALL\nThe lights go out.\nSomewhere below, a door slams shut.";
    let split = matches(&written(whole), &written(cut));
    assert_eq!(
        (split.pairs, split.splits),
        (vec![Some(0), Some(1), None], vec![(2, 1)])
    );
    let join = matches(&written(cut), &written(whole));
    assert_eq!(
        (join.pairs, join.joins),
        (vec![Some(0), Some(1)], vec![(2, 1)])
    );
}

#[test]
fn rule_5_a_name_goes_with_its_speech_and_a_heading_with_its_scene() {
    let kitchen = "# INT. BAR\nBEN: The kettle has been singing for an hour.";
    let street = "# INT. BAR\nBEN: Somebody left the car running outside.";
    let old = [kitchen, street].join("\n");
    assert_eq!(found(&old, &[street, kitchen].join("\n")), "3 4 5 0 1 2");
    // A scene elsewhere that has nothing in common with the old one but its heading is not known to be the
    // same. At the old place it is the old scene, written anew.
    let roof = "# EXT. ROOF\nThe wind has taken all the laundry away.";
    let anew = "# INT. BAR\nTwo children play cards on the floor and laugh.";
    let old = [kitchen, roof].join("\n");
    assert_eq!(found(&old, &[roof, anew].join("\n")), "3 4 - -");
    assert_eq!(found(&old, &[anew, roof].join("\n")), "0 - 3 4");
    // Another heading over the same scene is a new heading for that scene.
    let new = "# EXT. ROOF\nBEN: The kettle has been singing for an hour.";
    assert_eq!(found(kitchen, new), "0 1 2");
}

#[test]
fn rule_6_a_short_line_needs_its_neighbors_or_its_scene() {
    let old = "# INT. HALL\nBEN: Yes.\nThe clock on the wall has stopped at noon.\n# INT. BAR\nA glass breaks on the floor.\nTOM: No.";
    // Another line above and below, but still the same scene.
    let same_scene = "# INT. HALL\nTwo children run up the stairs.\nBEN: Yes.\nMARA: Then let us wait for them here.\nThe clock on the wall has stopped at noon.\n# INT. BAR\nA glass breaks on the floor.\nTOM: No.";
    assert_eq!(found(old, same_scene), "0 - 1 2 - - 3 4 5 6 7");
    // Somebody else says it, and that is another line.
    let other_name = "# INT. HALL\nTOM: Yes.\nThe clock on the wall has stopped at noon.\n# INT. BAR\nA glass breaks on the floor.\nTOM: No.";
    assert_eq!(found(old, other_name), "0 - - 3 4 5 6 7");
}

#[test]
fn rule_7_a_word_that_was_replaced_throughout_is_a_new_name() {
    let old =
        "# INT. HALL\nANNA: Yes.\nAnna sits.\nANNA: No.\nBEN: Why not?\nANNA: Go on.\nAnna stands.";
    let new = old.replace("ANNA", "CLARA").replace("Anna", "Clara");
    let all = (0..written(old).len())
        .map(|row| row.to_string())
        .collect::<Vec<_>>();
    assert_eq!(found(old, &new), all.join(" "));
}

#[test]
fn a_script_is_recognized_by_its_words() {
    let old = "# INT. HALL\nThe old clock on the wall has stopped.\nBEN: Nobody winds it any more.";
    let recognized = |new: &str| matches(&written(old), &written(new)).recognized;
    assert_eq!(recognized(old), 100);
    let other = "# EXT. BEACH\nTwo gulls fight over a fish.\nMARA: Let them have it, please.";
    assert_eq!(recognized(other), 0);
    let half = format!("{old}\n{other}");
    assert!(
        (40..70).contains(&recognized(&half)),
        "{}",
        recognized(&half)
    );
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
    // One round is a few files, and one of them may be an unlucky one.
    let most = if number("ECRIT_ROUNDS", 1) < 5 {
        4.0
    } else {
        2.0
    };
    assert!(draft.of_1000(draft.wrong) <= most, "{draft:?}");
}
