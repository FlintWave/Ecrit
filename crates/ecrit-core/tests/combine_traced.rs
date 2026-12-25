// SPDX-License-Identifier: GPL-3.0-or-later
//! Versions of scripts in which every word can be followed. See `edits/traced.rs`. The other random tests
//! count the words of paragraphs; here each single word is known to be new, taken out, or still there.
//!
//! See `edits/many.rs` for the environment variables that make these run longer.
mod common;
mod edits;

use std::collections::{HashMap, HashSet};

use common::{Random, plain};
use ecrit_core::combine::commands;
use ecrit_core::{ParaId, ParaKind, Paragraph, Place, Session};
use edits::Script;
use edits::many::{for_many, judge};
use edits::traced::*;
use edits::triples::{Library, combined, run};

const OTHER_VERSION: &str = "Other version:";

struct Case {
    shared: Script,
    sides: [Script; 2],
    names: HashMap<String, String>,
    next: u32,
}

impl Case {
    fn random(library: &Library, seed: u64) -> Self {
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x7ace);
        let mut next = 0;
        let mut shared = library.piece(&mut random, 8);
        number_words(&mut shared, &HashSet::new(), &mut next);
        let most = *random.pick(&[1, 2, 4, 8, 20]);
        let mut names = HashMap::new();
        let sides = [0, 1].map(|person| {
            let seed = Random(random.next());
            let mut writer = Writer::new(&shared, library, person, seed);
            writer.work(random.between(1, most), &mut next);
            names.extend(writer.names);
            writer.editor.script
        });
        Self {
            shared,
            sides,
            names,
            next,
        }
    }
}

/// A word as it was before anybody got a new name.
fn first_name(names: &HashMap<String, String>, word: &str) -> String {
    let mut word = word.to_owned();
    for _ in 0..4 {
        let parts = word
            .split('\'')
            .map(|part| names.get(part).map_or(part, String::as_str));
        word = parts.collect::<Vec<_>>().join("'");
    }
    word
}

fn is_shown(name: &str) -> bool {
    std::env::var("ECRIT_SHOW").is_ok_and(|shown| shown == name)
}

/// Every version from top to bottom, for `ECRIT_SHOW=all`.
fn show_all(versions: [(&str, &[Paragraph]); 4]) {
    if !is_shown("all") {
        return;
    }
    for (version, script) in versions {
        for (row, para) in bare(script).iter().enumerate() {
            let (id, text) = (para.id.as_u128() >> 112, para.text.replace('\n', " / "));
            println!("{version} {row:3} {id:04x} {:?} | {text}", para.kind);
        }
    }
}

/// A paragraph and its neighbors.
fn show_around(name: &str, id: ParaId, versions: [(&str, &[Paragraph]); 4]) {
    if !is_shown(name) {
        return;
    }
    println!("---- {name}");
    for (version, script) in versions {
        println!("  == {version}");
        let Some(at) = script.iter().position(|para| para.id == id) else {
            continue;
        };
        for para in &bare(&script[at.saturating_sub(4)..(at + 3).min(script.len())]) {
            let mark = if para.id == id { '*' } else { ' ' };
            let (id, text) = (para.id.as_u128() >> 112, para.text.replace('\n', " / "));
            println!("  {mark} {id:04x} {:?} | {text:.70}", para.kind);
        }
    }
}

/// Where each version has words that are lost.
fn show_words(name: &str, numbers: &[char], versions: [(&str, &[Paragraph]); 4]) {
    let holds = |para: &&Paragraph| numbers.iter().any(|number| para.text.contains(*number));
    let found = versions[1..3]
        .iter()
        .find_map(|(_, script)| script.iter().find(holds));
    if let Some(para) = found.filter(|_| is_shown(name)) {
        show_around(name, para.id, versions);
        for (version, script) in versions {
            for para in script.iter().filter(holds) {
                println!(
                    "  {version}: {:?} {:.200}",
                    para.kind,
                    bare(std::slice::from_ref(para))[0].text
                );
            }
        }
    }
}

/// Words that have to be there more often than they are.
fn missing(
    needed: &HashMap<char, String>,
    names: &HashMap<String, String>,
    script: &[Paragraph],
) -> Vec<String> {
    let mut left: HashMap<String, i32> = HashMap::new();
    for word in script.iter().flat_map(|para| words(&para.text)) {
        *left.entry(first_name(names, &word.0)).or_default() += 1;
    }
    let mut lost = vec![];
    for word in needed.values() {
        let word = first_name(names, word);
        let left = left.entry(word.clone()).or_default();
        *left -= 1;
        if *left < 0 {
            lost.push(word);
        }
    }
    lost.sort_unstable();
    lost
}

/// What both wrote in the same words may stand once.
fn without_equal_news(
    mut needed: HashMap<char, String>,
    shared: &[Paragraph],
    sides: [&[Paragraph]; 2],
) -> HashMap<char, String> {
    let was = numbered(shared);
    let is_new = |number: &char| !was.contains_key(number);
    let old: HashMap<_, _> = shared.iter().map(|para| (para.id, &para.text)).collect();
    // The words of every paragraph that is new or has other words, and which of those nobody had before.
    let news = |side: &[Paragraph]| -> HashMap<Vec<String>, Vec<Vec<char>>> {
        let mut news: HashMap<_, Vec<Vec<char>>> = HashMap::new();
        for para in side
            .iter()
            .filter(|para| old.get(&para.id) != Some(&&para.text))
        {
            let (text, numbers): (Vec<_>, Vec<_>) = words(&para.text).into_iter().unzip();
            let new = numbers.into_iter().flatten().filter(is_new);
            news.entry(text).or_default().push(new.collect());
        }
        news
    };
    let (one, other) = (news(sides[0]), news(sides[1]));
    for (text, paras) in &one {
        for (new, also) in paras.iter().zip(other.get(text).into_iter().flatten()) {
            for number in if new.is_empty() { also } else { new } {
                needed.remove(number);
            }
        }
    }
    needed
}

/// By words alone, a line that somebody took out and wrote again in the same words is still the same one.
/// Tells also which of these stand elsewhere now.
fn as_words_tell(shared: &[Paragraph], side: &[Paragraph]) -> (Script, Vec<Paragraph>) {
    let before: HashSet<_> = shared.iter().map(|para| para.id).collect();
    let now: HashMap<_, _> = side.iter().map(|para| (para.id, &para.text)).collect();
    let gone: Vec<_> = (0..shared.len())
        .filter(|row| now.get(&shared[*row].id) != Some(&&shared[*row].text))
        .collect();
    let (was, is) = (bare(shared), bare(side));
    let mut gone: Vec<Option<usize>> = gone.into_iter().map(Some).collect();
    let mut elsewhere = vec![];
    let mut script = side.to_vec();
    for (row, para) in is
        .iter()
        .enumerate()
        .filter(|(_, para)| !before.contains(&para.id))
    {
        let is_it = |old: &&mut Option<usize>| {
            old.is_some_and(|old| (was[old].kind, &was[old].text) == (para.kind, &para.text))
        };
        if let Some(old) = gone.iter_mut().find(is_it).and_then(Option::take) {
            script[row].text = shared[old].text.clone();
            let next_to = |script: &[Paragraph], row: usize| {
                let next = [row.checked_sub(1), Some(row + 1)];
                next.map(|row| script.get(row?).map(|para| para.text.clone()))
            };
            let (above, below) = (next_to(&was, old), next_to(&is, row));
            if above[0] != below[0] && above[1] != below[1] {
                elsewhere.push(para.clone());
            }
        }
    }
    (script, elsewhere)
}

fn is_other_version(para: &Paragraph) -> bool {
    para.kind == ParaKind::Note && para.text.starts_with(OTHER_VERSION)
}

/// By IDs, with the numbers in the text, so that each word can be found again.
fn check_by_ids(case: &Case) -> Vec<&'static str> {
    let (shared, [one, other]) = (&case.shared, &case.sides);
    let mut failed = vec![];
    if one.is_empty() || other.is_empty() {
        return failed;
    }
    let result = combined(Some(shared), one, other, true).paras;
    let versions = [
        ("shared", &shared[..]),
        ("one", one),
        ("other", other),
        ("combined", &result),
    ];
    show_all(versions);
    if combined(Some(shared), other, one, true).paras != result {
        failed.push("swapped");
    }
    let there = numbered(&result);
    let needed = needed(shared, [one, other]);
    let lost: Vec<_> = needed
        .iter()
        .filter(|(number, _)| !there.contains_key(number))
        .map(|(_, word)| word.clone())
        .collect();
    if !lost.is_empty() {
        let numbers = needed.keys().filter(|number| !there.contains_key(number));
        let numbers: Vec<char> = numbers.copied().collect();
        show_words("lost", &numbers, versions);
        failed.push("lost");
    }

    // Outside of notes about other versions.
    let is_note = |para: &Paragraph| is_other_version(para);
    let stand = |script: &[Paragraph]| -> HashMap<char, usize> {
        let mut count = HashMap::new();
        for para in script.iter().filter(|para| !is_note(para)) {
            words(&para.text)
                .into_iter()
                .filter_map(|word| word.1)
                .for_each(|n| *count.entry(n).or_default() += 1);
        }
        count
    };
    let standing = stand(&result);
    let (on_one, on_other, was) = (numbered(one), numbered(other), numbered(shared));
    let is_name = |number: &char| {
        on_one
            .get(number)
            .is_some_and(|word| one[word.row].kind == ParaKind::Character)
            || on_other
                .get(number)
                .is_some_and(|word| other[word.row].kind == ParaKind::Character)
    };
    // Whether somebody has put a word into another paragraph.
    let has_moved = |number: &char| {
        let at = [(shared, &was), (one, &on_one), (other, &on_other)];
        let at = at.map(|(script, on)| on.get(number).map(|word| script[word.row].id));
        let mut at: Vec<_> = at.into_iter().flatten().collect();
        at.dedup();
        at.len() > 1
    };
    // Whole paragraphs that somebody cut out and put in again have another ID.
    let olds: HashMap<_, _> = shared.iter().map(|para| (&para.text, para.id)).collect();
    let pasted = [one, other].into_iter().flatten();
    let pasted = pasted.filter(|para| olds.get(&para.text).is_some_and(|id| *id != para.id));
    let pasted: HashSet<char> = pasted
        .flat_map(|para| para.text.chars())
        .filter(|c| is_number(*c))
        .collect();
    for (name, moved) in [("doubled", false), ("doubled, moved", true)] {
        let doubled = standing.iter().filter(|(n, count)| {
            **count > 1 && !is_name(n) && has_moved(n) == moved && !pasted.contains(n)
        });
        if let Some(row) = doubled.map(|(n, _)| there[n].row).min() {
            show_around(name, result[row].id, versions);
            failed.push(name);
        }
    }
    // Somebody may have put it into a line of which there are two versions now.
    let hidden = needed.iter().filter(|(number, _)| {
        !standing.contains_key(number) && was.contains_key(number) && !has_moved(number)
    });
    let hidden: Vec<char> = hidden.map(|(number, _)| *number).collect();
    if !hidden.is_empty() && lost.is_empty() {
        show_words("only in a note", &hidden, versions);
        failed.push("only in a note");
    }

    // What one took out, and the other did not touch at all, with its whole scene.
    let scene_of = |script: &[Paragraph]| -> HashMap<_, Vec<(ParaKind, String)>> {
        let mut all: HashMap<_, Vec<_>> = HashMap::new();
        for (heading, para) in headings(script).into_iter().zip(script) {
            all.entry(heading)
                .or_default()
                .push((para.kind, para.text.clone()));
        }
        all
    };
    let scenes = [scene_of(shared), scene_of(one), scene_of(other)];
    let over = [headings(shared), headings(one), headings(other)];
    let on = [&on_one, &on_other];
    let back = was.iter().filter(|(number, word)| {
        let heading = over[0][word.row];
        [0, 1].into_iter().any(|side| {
            !on[side].contains_key(number)
                && on[1 - side].contains_key(number)
                && scenes[2 - side].get(&heading) == scenes[0].get(&heading)
                && standing.contains_key(number)
                && !is_name(number)
                && !has_moved(number)
        })
    });
    if let Some(row) = back.map(|(_, word)| word.row).min() {
        show_around("back", shared[row].id, versions);
        failed.push("back");
    }

    // Nobody says what somebody else said.
    // A name is the same one with its words changed.
    let name_of = |script: &[Paragraph], row: usize| {
        let words = words_of(&script[row].text).into_iter();
        let words = words.map(|word| first_name(&case.names, &word));
        words
            .filter(|word| !word.starts_with("cont'd"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut called: HashMap<ParaId, Vec<String>> = HashMap::new();
    for script in [one, other, &result] {
        for row in 0..script.len() {
            called
                .entry(script[row].id)
                .or_default()
                .push(name_of(script, row));
        }
    }
    let said = |script: &[Paragraph]| -> HashMap<ParaId, Vec<String>> {
        let names = speakers(script).into_iter().enumerate();
        let names = names.filter_map(|(row, name)| Some((row, name?)));
        let names = names.map(|(row, name)| {
            let then = [name_of(script, name)].into_iter();
            (
                script[row].id,
                then.chain(called[&script[name].id].clone()).collect(),
            )
        });
        names.collect()
    };
    let (by_one, by_other, now) = (said(one), said(other), said(&result));
    // Somebody may have cut the line out and put it in again.
    let mut by_text: HashMap<String, Vec<String>> = HashMap::new();
    for (script, said) in [(one, &by_one), (other, &by_other)] {
        for para in script.iter().filter(|para| said.contains_key(&para.id)) {
            let text = words_of(&para.text);
            if text.len() < 4 {
                continue;
            }
            let text = text.join(" ");
            by_text
                .entry(text)
                .or_default()
                .extend(said[&para.id].clone());
        }
    }
    let wrong = now.iter().filter(|(line, name)| {
        let text = result.iter().find(|para| para.id == **line);
        let same = text.and_then(|para| by_text.get(&words_of(&para.text).join(" ")));
        let before = [by_one.get(line), by_other.get(line), same];
        let mut before = before.into_iter().flatten().flatten().peekable();
        before.peek().is_some() && !before.any(|before| *before == name[0])
    });
    let mut wrong: Vec<_> = wrong.collect();
    wrong.sort_unstable();
    if let Some((line, _)) = wrong.first() {
        show_around("speaker", **line, versions);
        failed.push("speaker");
    }
    failed.extend(check_commands(case, &result, true));
    failed
}

fn words_of(text: &str) -> Vec<String> {
    words(text).into_iter().map(|word| word.0).collect()
}

fn check_commands(case: &Case, result: &[Paragraph], ids_are_known: bool) -> Vec<&'static str> {
    let [one, other] = &case.sides;
    let combined = combined(Some(&case.shared), one, other, ids_are_known);
    let mut session = Session::new(one.clone());
    let changes = commands(&session.snapshot(), &combined).unwrap();
    if !changes.commands.is_empty() && !run(&mut session, changes.commands) {
        return vec!["refused"];
    }
    let shape = |script: &[Paragraph]| {
        script
            .iter()
            .map(|p| (p.kind, p.text.clone()))
            .collect::<Vec<_>>()
    };
    let now = plain(session.document().paragraphs());
    if shape(&now) != shape(result) && !result.is_empty() {
        return vec!["commands"];
    }
    vec![]
}

/// As people see them, and by words alone or by IDs.
fn check_bare(case: &Case, ids_are_known: bool) -> Vec<&'static str> {
    let (shared, [one, other]) = (
        bare(&case.shared),
        case.sides.each_ref().map(|side| bare(side)),
    );
    if one.is_empty() || other.is_empty() {
        return vec![];
    }
    let mut failed = vec![];
    let result = combined(Some(&shared), &one, &other, ids_are_known).paras;
    let versions = [
        ("shared", &shared[..]),
        ("one", &one),
        ("other", &other),
        ("combined", &result),
    ];
    show_all(versions);
    let told = case
        .sides
        .each_ref()
        .map(|side| as_words_tell(&case.shared, side));
    let sides = if ids_are_known {
        [&case.sides[0][..], &case.sides[1][..]]
    } else {
        [&told[0].0[..], &told[1].0[..]]
    };
    if !ids_are_known {
        let mut left: HashMap<_, i32> = HashMap::new();
        result
            .iter()
            .for_each(|para| *left.entry(&para.text).or_default() += 1);
        let lost = told.iter().flat_map(|told| &told.1).filter(|para| {
            let left = left.entry(&para.text).or_default();
            *left -= 1;
            *left < 0 && para.kind != ParaKind::Character && !para.text.is_empty()
        });
        if let Some(para) = lost.min_by_key(|para| para.id) {
            show_around("written again", para.id, versions);
            failed.push("written again");
        }
    }
    let needed = without_equal_news(needed(&case.shared, sides), &case.shared, sides);
    let lost = missing(&needed, &case.names, &result);
    let name = if ids_are_known {
        "lost (bare)"
    } else {
        "lost by words"
    };
    if !lost.is_empty() {
        // Of equal words nobody can say which one it is.
        let numbers = needed
            .iter()
            .filter(|(_, word)| lost.contains(&first_name(&case.names, word)));
        let numbers: Vec<char> = numbers.map(|(number, _)| *number).collect();
        let versions = [
            versions[0],
            ("one", sides[0]),
            ("other", sides[1]),
            versions[3],
        ];
        show_words(name, &numbers, versions);
        if is_shown(name) {
            println!("{lost:?}");
        }
        failed.push(name);
    }
    failed
}

/// Somebody goes on writing while two versions are combined. `one` is what the live script was at the start.
fn typing_goes_on(library: &Library, seed: u64, ids_are_known: bool) -> Vec<&'static str> {
    let mut case = Case::random(library, seed);
    let mut random = Random(seed ^ 0x7e57);
    let [one, other] = &case.sides;
    if one.is_empty() || other.is_empty() {
        return vec![];
    }
    let combined = combined(Some(&case.shared), one, other, ids_are_known);
    let mut writer = Writer::new(one, library, 2, Random(random.next()));
    writer.work(random.between(1, 3), &mut case.next);
    let live = writer.editor.script;
    case.names.extend(writer.names);
    if live.is_empty() {
        return vec![];
    }
    // The combined script in terms of the live one, as it would be if nobody had typed.
    let mut quiet = Session::new(one.clone());
    let changes = commands(&quiet.snapshot(), &combined).unwrap();
    if !changes.commands.is_empty() && !run(&mut quiet, changes.commands) {
        return vec!["refused"];
    }
    let wanted = plain(quiet.document().paragraphs());
    let mut session = Session::new(live.clone());
    let start = session.snapshot();
    let changes = commands(&start, &combined).unwrap();
    let is_changed = !changes.commands.is_empty();
    if is_changed && !run(&mut session, changes.commands.clone()) {
        return vec!["refused"];
    }
    // The cursor stands behind one of the words that were just typed, and has to stand there afterwards.
    let before = numbered(one);
    let new = numbered(&live)
        .into_keys()
        .filter(|n| !before.contains_key(n));
    let cursor = new.min().and_then(|number| {
        let para = live.iter().find(|para| para.text.contains(number))?;
        let at = para.text.chars().position(|letter| letter == number)? + 1;
        Some((number, Place { para: para.id, at }))
    });
    let cursor = cursor.map(|(number, at)| (number, changes.place_after(&start, at)));
    let now = plain(session.document().paragraphs());
    let mut failed = vec![];
    let versions = [
        ("start", &one[..]),
        ("live", &live),
        ("wanted", &wanted),
        ("now", &now),
    ];
    let there = numbered(&now);
    let needed = needed(one, [&live, &wanted]);
    show_all(versions);
    let lost = needed.keys().filter(|number| !there.contains_key(number));
    let lost: Vec<char> = lost.copied().collect();
    if !lost.is_empty() {
        show_words("lost", &lost, versions);
        failed.push("lost");
    }
    // What was typed is not put away into a note.
    let (was, typed) = (numbered(one), numbered(&live));
    let hidden = typed.iter().filter(|(number, word)| {
        let is_other = |row: usize, script: &[Paragraph]| is_other_version(&script[row]);
        !was.contains_key(number)
            && !is_other(word.row, &live)
            && there
                .get(number)
                .is_some_and(|word| is_other(word.row, &now))
    });
    let hidden: Vec<char> = hidden.map(|(number, _)| *number).collect();
    if !hidden.is_empty() {
        show_words("typed, and in a note", &hidden, versions);
        failed.push("typed, and in a note");
    }
    if let Some((number, at)) = cursor {
        let para = now.iter().find(|para| para.id == at.para);
        let last = para.and_then(|para| para.text.chars().nth(at.at.checked_sub(1)?));
        if last != Some(number) {
            show_words("cursor", &[number], versions);
            failed.push("cursor");
        }
    }
    if is_changed {
        session.undo(1).unwrap();
        if plain(session.document().paragraphs()) != live {
            failed.push("undo");
        }
    }
    failed.extend(typed_as_seen(&case, &live, ids_are_known));
    failed
}

/// The same without the numbers. What was typed are words that nobody else has.
fn typed_as_seen(case: &Case, live: &[Paragraph], ids_are_known: bool) -> Vec<&'static str> {
    let sides = case.sides.each_ref().map(|side| bare(side));
    let before = numbered(&case.sides[0]);
    let mut count = 0;
    let with_own_words = live.iter().map(|para| {
        let mut text = String::new();
        for letter in para.text.chars() {
            if is_number(letter) && !before.contains_key(&letter) {
                let word = text.trim_end_matches(is_letter).len();
                text.truncate(word);
                count += 1;
                text += &format!("zq{count}");
            }
            text.push(letter);
        }
        Paragraph {
            text,
            ..para.clone()
        }
    });
    let live: Script = with_own_words.collect();
    let live = bare(&live);
    let combined = combined(
        Some(&bare(&case.shared)),
        &sides[0],
        &sides[1],
        ids_are_known,
    );
    let mut session = Session::new(live);
    let changes = commands(&session.snapshot(), &combined).unwrap();
    if !changes.commands.is_empty() && !run(&mut session, changes.commands) {
        return vec!["refused"];
    }
    let now = plain(session.document().paragraphs());
    let shown = now.iter().filter(|para| !is_other_version(para));
    let there: HashSet<String> = shown.flat_map(|para| words_of(&para.text)).collect();
    if (1..=count).all(|n| there.contains(&format!("zq{n}"))) {
        vec![]
    } else {
        vec!["typed words"]
    }
}

#[test]
fn what_is_typed_meanwhile_stays() {
    let library = Library::new();
    for ids_are_known in [true, false] {
        let failures = for_many(300, |seed| typing_goes_on(&library, seed, ids_are_known));
        judge(&failures, 300, &[]);
    }
}

#[test]
fn every_word_is_there() {
    let library = Library::new();
    let failures = for_many(300, |seed| {
        let case = Case::random(&library, seed);
        let mut failed = check_by_ids(&case);
        failed.extend(check_bare(&case, true));
        failed.extend(check_bare(&case, false));
        failed
    });
    // By IDs nothing is ever lost. The others are how often of 1,000 one of these came about, and nobody can
    // tell better: both took a line apart in different ways; one of two equal lines went, and nobody knows
    // which; several lines were moved, or taken out and written again. For all of them hundreds were looked at.
    let seldom = [
        ("doubled, moved", 50.0),
        ("back", 1.0),
        ("speaker", 4.0),
        ("lost (bare)", 1.0),
        ("lost by words", 1.0),
        ("written again", 20.0),
    ];
    judge(&failures, 300, &seldom);
}
