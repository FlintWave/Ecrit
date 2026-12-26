// SPDX-License-Identifier: GPL-3.0-or-later
//! What happens to a script over time: files handed around between three computers, typing that goes on
//! while two versions are combined, and versions of which nobody knows what they share.
//!
//! See `edits/many.rs` for the environment variables that make these run longer.
mod common;
mod edits;

use std::sync::atomic::AtomicBool;

use common::{Random, plain};
use ecrit_core::combine::{Finding, Version, combine, commands};
use ecrit_core::fountain::{read, write};
use ecrit_core::{Origin, ParaKind, Paragraph, Place, Selection, Session};
use edits::check::*;
use edits::many::{for_many, judge, rarely};
use edits::triples::{Library, Triple, combined, run, version};
use edits::{Editor, Kinship, Script, is_new_name};

/// What a computer knows of a version: how many saves of each computer it contains.
type Counts = [u32; 3];

#[derive(Clone)]
struct Saved {
    counts: Counts,
    script: Version,
}

fn contains(all: &Counts, some: &Counts) -> bool {
    all.iter().zip(some).all(|(all, some)| all >= some)
}

/// What a computer does with a file from another one, by the order in the research note.
fn take(mine: &mut Saved, file: &Saved, history: &mut Vec<Saved>) {
    history.push(file.clone());
    if file.counts == mine.counts {
        if file.script.goes_before(&mine.script) {
            *mine = file.clone();
        }
        return;
    }
    if contains(&mine.counts, &file.counts) {
        return;
    }
    if contains(&file.counts, &mine.counts) {
        *mine = file.clone();
        return;
    }
    let both = [0, 1, 2].map(|n| mine.counts[n].min(file.counts[n]));
    let shared = history
        .iter()
        .filter(|saved| contains(&both, &saved.counts));
    let shared = shared.max_by(|one, other| {
        let sum = |saved: &Saved| saved.counts.iter().sum::<u32>();
        let newer = sum(one)
            .cmp(&sum(other))
            .then(one.counts.cmp(&other.counts));
        newer.then(
            one.script
                .goes_before(&other.script)
                .cmp(&other.script.goes_before(&one.script)),
        )
    });
    let shared = shared.map(|saved| &saved.script);
    let script = combine(shared, &mine.script, &file.script, &AtomicBool::new(false)).unwrap();
    *mine = Saved {
        counts: [0, 1, 2].map(|n| mine.counts[n].max(file.counts[n])),
        script: version(&script.paras, mine.script.ids_are_known),
    };
    history.push(mine.clone());
}

/// Everybody writes without a network. Then files are handed around in any order until all are the same.
fn three_computers(library: &Library, seed: u64, ids_are_known: bool) -> Vec<&'static str> {
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let start = library.piece(&mut random, 20);
    let first = Saved {
        counts: [0; 3],
        script: version(&start, ids_are_known),
    };
    let mut kinship = Kinship::default();
    let mut computers = [first.clone(), first.clone(), first.clone()];
    let mut histories = [vec![first.clone()], vec![first.clone()], vec![first]];
    let mut write_on = |saved: &mut Saved, person: usize, random: &mut Random| {
        let seed = Random(random.next());
        let mut editor = Editor::new(&saved.script.paras, &library.materials[person], seed);
        editor.kinship = std::mem::take(&mut kinship);
        editor.edit(random.between(1, 5));
        kinship = editor.kinship;
        saved.script = version(&editor.script, ids_are_known);
        saved.counts[person] += 1;
    };
    for person in 0..3 {
        write_on(&mut computers[person], person, &mut random);
        histories[person].push(computers[person].clone());
    }
    if computers.iter().any(|saved| saved.script.paras.is_empty()) {
        return vec![];
    }
    let written: Vec<Script> = computers
        .iter()
        .map(|saved| saved.script.paras.clone())
        .collect();
    // In every second run somebody goes on writing between the first exchanges.
    let writes_on = seed % 2 == 1;
    for exchange in 0.. {
        let shapes = [0, 1, 2].map(|n| shape(&computers[n].script.paras));
        if exchange > 5 && shapes[0] == shapes[1] && shapes[1] == shapes[2] {
            break;
        }
        if exchange == 300 {
            return vec!["never the same"];
        }
        let (to, from) = (random.below(3), random.below(3));
        if to != from {
            let file = computers[from].clone();
            take(&mut computers[to], &file, &mut histories[to]);
        }
        if writes_on && exchange < 5 && random.percent(40) {
            write_on(&mut computers[to], to, &mut random);
            histories[to].push(computers[to].clone());
        }
    }
    let mut failed = vec![];
    if !writes_on {
        let sides: Vec<&[Paragraph]> = written.iter().map(Vec::as_slice).collect();
        let bounds = Bounds::new(&start, &sides, &kinship);
        let script = &computers[0].script.paras;
        if !bounds.lost(script).is_empty() {
            failed.push("lost");
        }
        if !bounds.doubled(script).is_empty() {
            failed.push("doubled");
        }
    }
    failed
}

/// The same two files are combined ten times more, always with the old shared version, because nobody
/// remembered that it was done. Nothing may be lost, and with known IDs nothing may pile up.
fn again_and_again(library: &Library, seed: u64, ids_are_known: bool) -> Vec<&'static str> {
    let triple = Triple::random(library, seed);
    let [one, other] = &triple.sides;
    let combine_with = |script: &[Paragraph], side: &[Paragraph]| {
        combined(Some(&triple.shared), script, side, ids_are_known).paras
    };
    let size = |script: &[Paragraph]| script.iter().map(|para| words(&para.text).len()).sum();
    let first = combine_with(one, other);
    let mut script = first.clone();
    let mut sizes: Vec<usize> = vec![];
    for round in 0..10 {
        script = combine_with(&script, [one, other][round % 2]);
        sizes.push(size(&script));
    }
    let mut failed = vec![];
    if sizes[3] < sizes[9] {
        failed.push("piles up");
    }
    if shape(&script) != shape(&first) {
        failed.push("changed");
    }
    let bounds = Bounds::new(&triple.shared, &[one, other], &triple.kinship);
    if !bounds.lost(&script).is_empty() {
        failed.push("lost");
    }
    failed
}

#[test]
fn combining_again_and_again_loses_nothing() {
    let library = Library::new();
    for ids_are_known in [true, false] {
        let failures = for_many(50, |seed| again_and_again(&library, seed, ids_are_known));
        // By words alone, "Yes." in another place is another line, because two people may both have written
        // it. So it is added every time.
        let [changed, piles_up, lost] = if ids_are_known {
            [16.0, rarely(), 0.0]
        } else {
            [45.0, 22.0, rarely()]
        };
        let seldom = [("changed", changed), ("piles up", piles_up), ("lost", lost)];
        judge(&failures, 50, &seldom);
    }
}

#[test]
fn three_computers_end_with_one_script() {
    let library = Library::new();
    let failures = for_many(200, |seed| three_computers(&library, seed, true));
    judge(&failures, 200, &[("doubled", 14.0)]);
    let failures = for_many(200, |seed| three_computers(&library, seed, false));
    judge(&failures, 200, &[("lost", rarely()), ("doubled", 40.0)]);
}

const TYPED: &str = " typed since";

/// Somebody types while two versions are combined in the background.
fn typing_goes_on(library: &Library, seed: u64, ids_are_known: bool) -> Vec<&'static str> {
    let triple = Triple::with_edits(library, seed, 1, 6);
    let [one, other] = &triple.sides;
    let mut random = Random(seed ^ 0x7e57);
    if one.is_empty() || other.is_empty() {
        return vec![];
    }
    let combined = combined(Some(&triple.shared), one, other, ids_are_known);
    let mut live = one.clone();
    let is_line = |row: &usize| {
        let para = &one[*row];
        matches!(para.kind, ParaKind::Action | ParaKind::Dialogue) && !para.text.is_empty()
    };
    let Some(row) = (0..40).map(|_| random.below(one.len())).find(is_line) else {
        return vec![];
    };
    live[row].text += TYPED;
    let typed = live[row].clone();
    let mut kinship = triple.kinship.clone();
    if random.percent(30) {
        let seed = Random(random.next());
        let mut editor = Editor::new(&live, &library.materials[2], seed);
        editor.kinship = kinship;
        editor.edit(1);
        kinship = editor.kinship;
        live = editor.script;
    }
    if !live.contains(&typed) {
        return vec![];
    }
    let mut session = Session::new(live.clone());
    let changes = commands(&session.snapshot(), &combined).unwrap();
    let is_changed = !changes.commands.is_empty();
    // The cursor is right behind what was typed last, and has to be there afterwards.
    let cursor = Place {
        para: typed.id,
        at: typed.text.chars().count(),
    };
    let cursor_after = changes.place_after(&session.snapshot(), cursor);
    if is_changed {
        let at = |place| Selection::cursor(place).within(session.draft());
        let (before, after) = (at(cursor), at(cursor_after));
        let origin = Origin::OutsideFile;
        if session
            .run(changes.commands, origin, 0, before, after)
            .is_err()
        {
            return vec!["refused"];
        }
    }
    let now = plain(session.document().paragraphs());
    let mut failed = vec![];
    // Somebody may have cut the line elsewhere, joined it to another, or given the character a new name.
    if !now.iter().any(|para| para.text.contains(TYPED)) {
        failed.push("typed words");
    }
    let line = now.iter().find(|para| para.id == cursor_after.para);
    let before_cursor =
        line.map(|para| para.text.chars().take(cursor_after.at).collect::<String>());
    if !before_cursor.is_some_and(|text| text.ends_with(TYPED)) {
        failed.push("cursor");
    }
    // The combined script as it would have been, with the IDs of this one.
    let mut without_typing = Session::new(one.clone());
    let wanted = commands(&without_typing.snapshot(), &combined).unwrap();
    // A word that the writer has just taken out may stand in a piece of its paragraph there.
    for finding in &wanted.findings {
        if let Finding::Split { para, pieces, .. } = finding {
            pieces.iter().for_each(|piece| kinship.note(*piece, *para));
        }
    }
    let wanted = wanted.commands;
    if !wanted.is_empty() && !run(&mut without_typing, wanted) {
        return vec!["refused"];
    }
    let wanted = plain(without_typing.document().paragraphs());
    let bounds = Bounds::new(one, &[&live, &wanted], &kinship);
    if !bounds.lost(&now).is_empty() {
        failed.push("lost");
    }
    if is_changed {
        session.undo(1).unwrap();
        if plain(session.document().paragraphs()) != live {
            failed.push("undo");
        }
    }
    failed
}

#[test]
fn what_is_typed_meanwhile_stands() {
    let library = Library::new();
    for ids_are_known in [true, false] {
        let failures = for_many(300, |seed| typing_goes_on(&library, seed, ids_are_known));
        judge(&failures, 300, &[]);
    }
}

/// Two versions, and nobody knows what they share.
fn nothing_shared(library: &Library, seed: u64) -> Vec<&'static str> {
    let triple = Triple::with_edits(library, seed, 1, 6);
    let [one, other] = &triple.sides;
    if one.is_empty() || other.is_empty() {
        return vec![];
    }
    let result = combined(None, one, other, false).paras;
    let mut failed = vec![];
    if combined(None, other, one, false).paras != result {
        failed.push("swapped");
    }
    let missing = missing_words(&result, [one, other]);
    if !missing.is_empty() {
        failed.push("lost");
    }
    for side in [one, other] {
        if shape(&combined(None, &result, side, false).paras) != shape(&result) {
            failed.push("again");
            break;
        }
    }
    if shape(&combined(None, one, one, false).paras) != shape(one) {
        failed.push("itself");
    }
    failed
}

#[test]
fn without_a_shared_version_nothing_is_removed() {
    let library = Library::new();
    let failures = for_many(400, |seed| nothing_shared(&library, seed));
    judge(&failures, 400, &[("again", 50.0)]);
}

/// The version that is taken for the shared one is an older one, or one that neither side has seen.
#[test]
fn a_wrong_shared_version_loses_nothing() {
    let library = Library::new();
    let check = |seed: u64| {
        let triple = Triple::random(&library, seed);
        let [one, other] = &triple.sides;
        let mut random = Random(seed ^ 0x01d);
        let seed = Random(random.next());
        let mut editor = Editor::new(&triple.shared, &library.materials[2], seed);
        editor.kinship = triple.kinship.clone();
        editor.edit(random.between(1, 5));
        let wrong = editor.script;
        if one.is_empty() || other.is_empty() || wrong.is_empty() {
            return vec![];
        }
        let mut failed = vec![];
        for ids_are_known in [true, false] {
            let result = combined(Some(&wrong), one, other, ids_are_known).paras;
            if combined(Some(&wrong), other, one, ids_are_known).paras != result {
                failed.push("swapped");
            }
            // By words alone nobody can say which of several equal lines it was. `combine_traced.rs` counts
            // them there, and follows every word.
            if !ids_are_known {
                continue;
            }
            let bounds = Bounds::new(&wrong, &[one, other], &editor.kinship);
            // Where the wrong version has a new name, the old one looks like a word that both added. A name
            // alone is no change, so it goes with a line that one of them removed.
            let mut lost = bounds.lost(&result);
            let has_word = |script: &[Paragraph], word: &str| {
                script
                    .iter()
                    .any(|para| words(&para.text).iter().any(|other| other == word))
            };
            let has_new_name = wrong
                .iter()
                .any(|para| words(&para.text).iter().any(|word| is_new_name(word)));
            lost.retain(|lost| {
                let word = lost.split(' ').next().unwrap_or("");
                !has_new_name || has_word(&wrong, word) || !has_word(&triple.shared, word)
            });
            if !lost.is_empty() {
                failed.push("lost");
            }
        }
        failed
    };
    let failures = for_many(250, check);
    judge(&failures, 250, &[]);
}

/// Puts things into a script that a file cannot say, as they come about in the app: several paragraphs in one
/// speech, a speech without a name, two lines in a transition, comic pages, and blank lines at the edges.
fn with_what_no_file_can_say(script: &[Paragraph], random: &mut Random) -> Script {
    let mut script = script.to_vec();
    let blank = |random: &mut Random| Paragraph {
        id: random.id(),
        kind: ParaKind::Action,
        text: String::new(),
    };
    for _ in 0..random.between(1, 6) {
        let row = random.below(script.len());
        let text = script[row].text.clone();
        let space = text
            .char_indices()
            .filter(|(_, letter)| *letter == ' ')
            .nth(2);
        match (script[row].kind, space) {
            (ParaKind::Dialogue, Some((at, _))) => {
                script[row].text = text[..at].to_owned();
                let mut rest = script[row].clone();
                (rest.id, rest.text) = (random.id(), text[at + 1..].to_owned());
                script.insert(row + 1, rest);
            }
            (ParaKind::Action, Some((at, _))) => {
                let kinds = [
                    ParaKind::Transition,
                    ParaKind::Dialogue,
                    ParaKind::ComicPanel,
                ];
                script[row].kind = *random.pick(&kinds);
                script[row].text.replace_range(at..=at, "\n");
            }
            (ParaKind::SceneHeading, _) => script[row].kind = ParaKind::ComicPage,
            _ => script.push(blank(random)),
        }
    }
    if random.one_in(3) {
        script.insert(0, blank(random));
    }
    script
}

/// Every version goes through a file: written by the real writer, and read again.
#[test]
fn through_files() {
    let library = Library::new();
    let check = |seed: u64| {
        let triple = Triple::random(&library, seed);
        let as_file = |paras: &[Paragraph]| {
            let session = Session::new(paras.to_vec());
            let file = write(&session.snapshot(), &Default::default()).file;
            read(&file).unwrap()
        };
        let shared = Version::of_file(&as_file(&triple.shared));
        let [one, other] = &triple.sides;
        if one.is_empty() || other.is_empty() {
            return vec![];
        }
        let one = &with_what_no_file_can_say(one, &mut Random(seed ^ 0xf11e));
        // The live script has everything that a file cannot say. The other one comes from the disk.
        let mut session = Session::new(one.clone());
        let live = Version::of_script(&session.snapshot(), &Default::default());
        let before = live.paras.clone();
        let other_file = Version::of_file(&as_file(other));
        let result = combine(Some(&shared), &live, &other_file, &AtomicBool::new(false)).unwrap();
        let mut failed = vec![];
        let bounds = Bounds::new(&triple.shared, &[&triple.sides[0], other], &triple.kinship);
        if !bounds.lost(&result.paras).is_empty() {
            failed.push("lost");
        }
        // As long as nobody touches the file, it changes nothing here.
        let own = Version::of_file(&as_file(one));
        let same = combine(Some(&live), &live, &own, &AtomicBool::new(false)).unwrap();
        if !commands(&session.snapshot(), &same)
            .unwrap()
            .commands
            .is_empty()
        {
            failed.push("own file");
        }
        let changes = commands(&session.snapshot(), &result).unwrap().commands;
        if !changes.is_empty() && !run(&mut session, changes) {
            return vec!["refused"];
        }
        if !bounds
            .lost(&plain(session.document().paragraphs()))
            .is_empty()
        {
            failed.push("lost in the script");
        }
        // What is written then is what was combined, to anybody who reads it.
        let now = plain(session.document().paragraphs());
        let written = as_file(&now);
        // A panel of two lines is action in a file. If they are one line now, the file can say that it is a
        // panel, and does. So it is with every kind that the file could not say before, and that is still there.
        let kept = now.iter().filter(|para| {
            let was = one.iter().find(|was| was.id == para.id);
            let mut read = before.iter().filter(|read| read.id == para.id);
            was.is_some_and(|was| was.kind == para.kind) && read.any(|read| read.kind != para.kind)
        });
        let kept: Vec<String> = kept.map(|para| words(&para.text).join(" ")).collect();
        let shape = |paras: &[Paragraph]| {
            let mut shape = rough_shape(paras);
            for (kind, _) in shape.iter_mut().filter(|(_, text)| kept.contains(text)) {
                *kind = ParaKind::Action;
            }
            shape
        };
        if shape(&written.paras) != shape(&as_file(&result.paras).paras) {
            failed.push("written");
        }
        // Another program that only saves the file again changes nothing.
        let live = Version::of_script(&session.snapshot(), &Default::default());
        let same = Version::of_file(&written);
        let again = combine(Some(&live), &live, &same, &AtomicBool::new(false)).unwrap();
        let changes = commands(&session.snapshot(), &again).unwrap();
        if !changes.commands.is_empty() || !changes.findings.is_empty() {
            failed.push("saved again");
        }
        failed
    };
    let failures = for_many(200, check);
    // See `combine_random.rs` for a line that somebody wrote again in the same words.
    let seldom = ["lost", "lost in the script"].map(|name| (name, rarely()));
    judge(&failures, 200, &seldom);
}
