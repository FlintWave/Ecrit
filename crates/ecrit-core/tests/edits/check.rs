// SPDX-License-Identifier: GPL-3.0-or-later
//! What has to be true of a combined script, worked out from what the editors are known to have done. It
//! uses none of the core's own code for comparing words.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use ecrit_core::{ParaId, ParaKind, Paragraph};

use super::{Kinship, is_new_name, is_spoken, starts_scene};

pub const OTHER_VERSION: &str = "Other version:";

type Count = BTreeMap<String, i32>;

/// Whether this is the number of a page or panel. It says only where that stands, and goes with the heading.
/// Somebody may have cut it off, so that it is alone.
pub fn is_place(before: Option<&str>, word: &str, is_last: bool) -> bool {
    let is_there = match before {
        Some(before) => is_page_or_panel(before),
        None => is_last,
    };
    is_there && word.chars().all(char::is_numeric)
}

pub fn is_page_or_panel(word: &str) -> bool {
    matches!(word.to_lowercase().as_str(), "page" | "panel")
}

/// The words of a text as people see them, in small letters. "Anna's" is the word "anna".
pub fn words(text: &str) -> Vec<String> {
    let text = text.replace(['’', '‘'], "'").to_lowercase();
    // The number of a scene goes with the scene, and brings none back.
    let text = text.replace("#12a#", "");
    // In capitals, "Straße" is "STRASSE".
    let text = text.replace('ß', "ss");
    let words = text.split(|letter: char| !letter.is_alphanumeric() && letter != '\'');
    let words = words.map(|word| {
        let word = word.trim_matches('\'');
        word.strip_suffix("'s").unwrap_or(word).to_owned()
    });
    let words: Vec<String> = words.filter(|word| !word.is_empty()).collect();
    let is_word = |n: &usize| {
        let before = n.checked_sub(1).map(|n| words[n].as_str());
        !is_place(before, &words[*n], n + 1 == words.len())
    };
    (0..words.len())
        .filter(is_word)
        .map(|n| words[n].clone())
        .collect()
}

fn count<'a>(paras: impl IntoIterator<Item = &'a Paragraph>) -> Count {
    let mut count = Count::new();
    for word in paras.into_iter().flat_map(|para| words(&para.text)) {
        *count.entry(word).or_default() += 1;
    }
    count
}

fn get(count: &Count, word: &str) -> i32 {
    count.get(word).copied().unwrap_or(0)
}

/// Who takes out a passage and puts in the same one, line by line, still has it. The random editor does that
/// now and then, because what it adds may come from the script that it began with. Three lines are the least,
/// and twelve words, because there may be many like "ANNA", "Yes.", "TOM".
fn put_back(shared: &[Paragraph], side: &[Paragraph]) -> Vec<(ParaId, ParaId)> {
    let is_same = |old: &Paragraph, new: &Paragraph| old.kind == new.kind && old.text == new.text;
    let ids = |script: &[Paragraph]| script.iter().map(|para| para.id).collect::<HashSet<_>>();
    let (known, there) = (ids(shared), ids(side));
    let mut found = vec![];
    for old in 0..shared.len() {
        for new in 0..side.len() {
            let both = shared[old..].iter().zip(&side[new..]);
            let run = both.take_while(|(old, new)| {
                is_same(old, new) && !there.contains(&old.id) && !known.contains(&new.id)
            });
            let run: Vec<_> = run.map(|(old, new)| (new.id, old.id)).collect();
            let size: usize = side[new..new + run.len()]
                .iter()
                .map(|para| words(&para.text).len())
                .sum();
            if run.len() >= 3 && size >= 12 {
                found.extend(run);
            }
        }
    }
    found
}

/// Words that a script must have and may have, given what each side did.
#[derive(Debug, Default)]
pub struct Bounds {
    least: Count,
    most: Count,
    names: Count,
}

impl Bounds {
    pub fn new(shared: &[Paragraph], sides: &[&[Paragraph]], kinship: &Kinship) -> Self {
        let mut kinship = kinship.clone();
        for side in sides {
            for (new, old) in put_back(shared, side) {
                kinship.note(new, old);
            }
        }
        // Pieces count together with what they were cut from.
        let group = |paras: &[Paragraph]| {
            let mut groups: BTreeMap<ParaId, Count> = BTreeMap::new();
            for para in paras.iter().filter(|p| p.kind != ParaKind::Character) {
                let group = groups.entry(kinship.root(para.id)).or_default();
                for word in words(&para.text) {
                    *group.entry(word).or_default() += 1;
                }
            }
            groups
        };
        let before = group(shared);
        let after: Vec<_> = sides.iter().map(|side| group(side)).collect();
        let everyone = sides.iter().copied().chain([shared]).flatten();
        let names = count(everyone.filter(|para| para.kind == ParaKind::Character));

        // The same words that more than one side added may stand once, also if somebody put a note to them.
        let mut added: HashMap<Vec<String>, (usize, ParaId)> = HashMap::new();
        let mut twice: HashSet<ParaId> = HashSet::new();
        for (n, side) in sides.iter().enumerate() {
            for para in side.iter() {
                let was = shared.iter().find(|old| old.id == para.id);
                if was.is_none_or(|was| was.text != para.text) {
                    let text = para.text.split(['[', '/']).next().unwrap_or("");
                    let first = added.entry(words(text)).or_insert((n, para.id));
                    if first.0 != n && first.1 != para.id {
                        twice.insert(kinship.root(para.id));
                    }
                }
            }
        }
        let mut bounds = Self {
            names,
            ..Self::default()
        };
        let ids: BTreeSet<ParaId> = before
            .keys()
            .chain(after.iter().flat_map(|groups| groups.keys()))
            .copied()
            .collect();
        let nothing = Count::new();
        for id in ids {
            let was = before.get(&id).unwrap_or(&nothing);
            let now: Vec<&Count> = after.iter().filter_map(|groups| groups.get(&id)).collect();
            let is_everywhere = now.len() == sides.len();
            let all: BTreeSet<&String> = was
                .keys()
                .chain(now.iter().flat_map(|count| count.keys()))
                .collect();
            for word in all {
                let had = get(was, word);
                let have: Vec<i32> = now.iter().map(|count| get(count, word)).collect();
                let more = have.iter().map(|have| (have - had).max(0));
                let less = have.iter().map(|have| (have - had).min(0));
                let added = more.clone().max().unwrap_or(0);
                let kept = if is_everywhere {
                    had + less.sum::<i32>()
                } else {
                    0
                };
                let may_be_replaced = is_new_name(word) || bounds.names.contains_key(word);
                if !twice.contains(&id) && !may_be_replaced {
                    *bounds.least.entry(word.clone()).or_default() += kept.max(0) + added;
                }
                let most = have.iter().copied().max().unwrap_or(0);
                let most = if is_everywhere { most.max(had) } else { most };
                *bounds.most.entry(word.clone()).or_default() += most + more.sum::<i32>() - added;
            }
        }
        // A new name for BAKER changes BAKERY, too. If the other side has another name for him, one note tells
        // of both, for all places together. If it has none, and neither is left on the side with the new name,
        // the new name stands everywhere, also in what the other side wrote.
        let was = count(shared);
        let now: Vec<Count> = sides.iter().map(|side| count(side.iter())).collect();
        for (word, least) in &mut bounds.least {
            let has_name = |name: &&String| name.len() > 2 && word.starts_with(name.as_str());
            let is_replaced = |name: &String| {
                let is_gone = |now: &&Count, word: &str| get(&was, word) > 0 && get(now, word) == 0;
                let sides = now.iter();
                let sides = sides.filter(|now| is_gone(now, name) && is_gone(now, word));
                sides.count() == 1
            };
            let mut names = bounds.names.keys().filter(has_name).peekable();
            if names.peek().is_some() {
                let most = i32::from(!names.any(is_replaced));
                *least = most.min(*least);
            }
        }
        bounds
    }

    /// What the three files say by themselves: a side that has a word less often took it out, and one that has it
    /// more often put it in. Somebody who takes out "Yes." and writes another "Yes." elsewhere leaves the same
    /// file as somebody who does neither, and if the other one took out the first, nothing tells that this is
    /// the second.
    pub fn of_files(shared: &[Paragraph], sides: &[&[Paragraph]]) -> Self {
        let was = count(shared);
        let now: Vec<Count> = sides.iter().map(|side| count(side.iter())).collect();
        let words: BTreeSet<&String> = now.iter().chain([&was]).flat_map(|c| c.keys()).collect();
        let mut bounds = Self::default();
        for word in words {
            let had = get(&was, word);
            let changes = now.iter().map(|now| get(now, word) - had);
            let less: i32 = changes.clone().map(|change| change.min(0)).sum();
            let more = changes.max().unwrap_or(0).max(0);
            bounds
                .least
                .insert(word.clone(), (had + less).max(0) + more);
        }
        bounds
    }

    /// Whether nothing is lost but a heading of a page or panel, which has no words of its own.
    pub fn is_only_a_heading(lost: &[String]) -> bool {
        lost.iter()
            .all(|lost| lost.split(' ').next().is_some_and(is_page_or_panel))
    }

    /// Words that are not there often enough.
    pub fn lost(&self, script: &[Paragraph]) -> Vec<String> {
        let there = count(script);
        let lost = self
            .least
            .iter()
            .filter(|(word, least)| get(&there, word) < **least);
        lost.map(|(word, least)| format!("{word} {least}>{}", get(&there, word)))
            .collect()
    }

    /// Words that stand in the script more often than anybody wrote them, not counting other versions.
    pub fn doubled(&self, script: &[Paragraph]) -> Vec<String> {
        let shown = script.iter().filter(|para| {
            para.kind != ParaKind::Character && !para.text.starts_with(OTHER_VERSION)
        });
        let there = count(shown);
        let is_name = |word: &str| self.names.contains_key(word) || is_new_name(word);
        let doubled = there
            .iter()
            .filter(|(word, there)| **there > get(&self.most, word) && !is_name(word));
        doubled
            .map(|(word, there)| format!("{word} {}<{there}", get(&self.most, word)))
            .collect()
    }
}

/// Who says each line, and which heading each longer line is under.
fn said(script: &[Paragraph]) -> Vec<(ParaId, String, &str)> {
    let mut name = String::new();
    let mut said = vec![];
    for para in script {
        match para.kind {
            ParaKind::Character => name = words(para.text.split(" (").next().unwrap()).join(" "),
            kind if is_spoken(kind) => said.push((para.id, name.clone(), para.text.as_str())),
            ParaKind::Note | ParaKind::CutText => {}
            _ => name.clear(),
        }
    }
    said
}

/// Lines that stand under a name that they had on neither side.
pub fn under_other_names(script: &[Paragraph], sides: [&[Paragraph]; 2]) -> Vec<String> {
    let mut before: HashMap<ParaId, Vec<String>> = HashMap::new();
    let mut by_text: HashMap<Vec<String>, Vec<String>> = HashMap::new();
    for (id, name, text) in sides.into_iter().flat_map(said) {
        by_text.entry(words(text)).or_default().push(name.clone());
        before.entry(id).or_default().push(name);
    }
    // One side may have put it under this name, and the other changed a word of it. But if both changed the
    // words, those that were put under the name have to stand there, and not in the note.
    let in_notes = script.iter().filter(|para| para.kind == ParaKind::Note);
    let in_notes = in_notes.filter_map(|para| para.text.strip_prefix(OTHER_VERSION));
    let in_notes: Vec<Vec<String>> = in_notes.map(words).collect();
    let said_there: Vec<_> = sides.into_iter().flat_map(said).collect();
    let is_put = |name: &String, text: &str| {
        let text = words(text);
        said_there.iter().any(|(_, other, there)| {
            let there = words(there);
            let same = text.iter().filter(|word| there.contains(word)).count();
            other == name && same * 2 >= text.len() && !in_notes.contains(&there)
        })
    };
    let is_wrong = |(id, name, text): &(ParaId, String, &str)| {
        let had = [before.get(id), by_text.get(&words(text))]
            .into_iter()
            .flatten();
        let mut had = had.flatten().peekable();
        let is_new = name.split(' ').any(is_new_name);
        had.peek().is_some() && !is_new && !had.any(|before| before == name) && !is_put(name, text)
    };
    let wrong = said(script).into_iter().filter(is_wrong);
    wrong
        .map(|(_, name, text)| format!("{name}: {text}"))
        .collect()
}

/// Longer lines under a heading that they had on neither side, although that one is still there.
pub fn under_other_headings(script: &[Paragraph], sides: [&[Paragraph]; 2]) -> Vec<String> {
    let under = |paras: &[Paragraph]| {
        let mut heading = None;
        let mut under = HashMap::new();
        for para in paras {
            if starts_scene(para.kind) {
                heading = Some(para.id);
            } else if para.text.split(' ').count() > 3 {
                under.insert(para.id, heading);
            }
        }
        under
    };
    let headings = |paras: &[Paragraph]| -> HashSet<ParaId> {
        let headings = paras.iter().filter(|para| starts_scene(para.kind));
        headings.map(|para| para.id).collect()
    };
    let everywhere: Vec<_> = [script, sides[0], sides[1]].map(headings).into();
    let is_everywhere =
        |id: &Option<ParaId>| id.is_some_and(|id| everywhere.iter().all(|all| all.contains(&id)));
    let before = sides.map(under);
    let now = under(script);
    let wrong = script.iter().filter(|para| {
        let Some(heading) = now.get(&para.id) else {
            return false;
        };
        let had: Vec<_> = before.iter().filter_map(|on| on.get(&para.id)).collect();
        !had.is_empty()
            && is_everywhere(heading)
            && had.iter().all(|had| *had != heading && is_everywhere(had))
    });
    wrong.map(|para| para.text.clone()).collect()
}

pub fn has_speech_without_name(script: &[Paragraph]) -> bool {
    let mut is_open = false;
    script.iter().any(|para| {
        let is_orphan = is_spoken(para.kind) && !is_open;
        is_open = match para.kind {
            ParaKind::Character => true,
            ParaKind::Note | ParaKind::CutText => is_open,
            kind => is_spoken(kind) && is_open,
        };
        is_orphan
    })
}

/// Everything that can be seen, without the IDs.
pub fn shape(script: &[Paragraph]) -> Vec<(ParaKind, &str)> {
    script
        .iter()
        .map(|para| (para.kind, para.text.as_str()))
        .collect()
}

/// The same without what another program does to a file: quotes, dashes, spaces, capitals in headings, "(CONT'D)"
/// and blank lines.
pub fn rough_shape(script: &[Paragraph]) -> Vec<(ParaKind, String)> {
    let shown = script
        .iter()
        .filter(|para| !para.text.trim().is_empty() || para.kind == ParaKind::PageBreak);
    let shape = shown.map(|para| {
        let text = para.text.replace('’', "'").replace("(CONT'D)", "");
        (para.kind, words(&text).join(" "))
    });
    shape.collect()
}

/// Words of either side that stand in the script less often than there. Names over speeches do not count,
/// and a character may have the name of the other side.
pub fn missing_words(script: &[Paragraph], sides: [&[Paragraph]; 2]) -> Vec<String> {
    let is_name = |para: &&Paragraph| para.kind == ParaKind::Character;
    let there = count(script);
    let on = sides.map(|side| count(side.iter().filter(|para| !is_name(para))));
    let names = count(sides.into_iter().flatten().filter(is_name));
    let has_new_name = names.keys().any(|word| is_new_name(word));
    let words: BTreeSet<&String> = on.iter().flat_map(|count| count.keys()).collect();
    // One note says which name stands for which other one.
    let is_note =
        |para: &&Paragraph| para.text.starts_with(OTHER_VERSION) && para.text.contains(" for ");
    let replaced = count(script.iter().filter(is_note));
    let is_missing = |word: &&String| {
        if replaced.contains_key(*word) {
            return false;
        }
        let least = get(&on[0], word).max(get(&on[1], word));
        let is_name = has_new_name && (is_new_name(word) || names.contains_key(*word));
        get(&there, word) < least && !is_name
    };
    words.into_iter().filter(is_missing).cloned().collect()
}
