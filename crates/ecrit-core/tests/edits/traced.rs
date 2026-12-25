// SPDX-License-Identifier: GPL-3.0-or-later
//! Scripts in which every word has a number of its own that goes wherever the word goes. So it is known for
//! each word of three versions who wrote it, who took it out, and whether it has to be in the combined
//! script, without comparing any paragraphs.
//!
//! The number is one character behind the word, from a range that Unicode leaves free. [`bare`] takes the
//! numbers out again.

use std::collections::{HashMap, HashSet};

use ecrit_core::{ParaId, ParaKind, Paragraph};

use super::triples::Library;
use super::{Edit, Editor, NEW_NAMES, Script, blocks, scenes};
use crate::common::Random;

const FIRST: u32 = 0xf_0000;

pub fn is_number(letter: char) -> bool {
    letter as u32 >= FIRST
}

/// The script as people see it.
pub fn bare(script: &[Paragraph]) -> Script {
    let paras = script.iter().map(|para| Paragraph {
        text: para.text.chars().filter(|c| !is_number(*c)).collect(),
        ..para.clone()
    });
    paras.collect()
}

pub fn is_letter(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '\'' | '’')
}

/// The words of a text in small letters, each with its number if it has one.
pub fn words(text: &str) -> Vec<(String, Option<char>)> {
    let mut words: Vec<(String, Option<char>)> = vec![];
    let mut word = String::new();
    for letter in text.chars().chain([' ']) {
        if is_letter(letter) {
            word.extend(letter.to_lowercase());
        } else if !word.is_empty() {
            let number = is_number(letter).then_some(letter);
            let word = std::mem::take(&mut word).replace('’', "'");
            words.push((word, number));
        }
    }
    words
}

/// Marks that programs put in by themselves have no numbers.
fn is_mark(word: &str) -> bool {
    matches!(word, "CONT'D" | "CONT’D" | "12A" | "COLOR" | "RED" | "blue")
}

/// Gives numbers to words that have none, and to copies of words. Of two equal ones the one in a paragraph
/// that is `known` is not the copy.
pub fn number_words(script: &mut [Paragraph], known: &HashSet<ParaId>, next: &mut u32) {
    let mut place = HashMap::new();
    let rows = script.iter().enumerate();
    for (row, para) in rows
        .clone()
        .filter(|(_, para)| known.contains(&para.id))
        .chain(rows)
    {
        for number in para.text.chars().filter(|letter| is_number(*letter)) {
            place.entry(number).or_insert(row);
        }
    }
    let mut seen = HashSet::new();
    let mut give = || {
        *next += 1;
        char::from_u32(FIRST + *next).filter(|number| *number < '\u{10fff0}')
    };
    for (row, para) in script.iter_mut().enumerate() {
        let mut text = String::with_capacity(2 * para.text.len());
        let mut word = String::new();
        for letter in para.text.chars().map(Some).chain([None]) {
            if let Some(letter) = letter.filter(|letter| is_letter(*letter)) {
                word.push(letter);
                continue;
            }
            let number = letter.filter(|letter| is_number(*letter));
            if !word.is_empty() {
                text += &word;
                let is_new =
                    number.is_some_and(|number| place[&number] == row && seen.insert(number));
                let number = if is_new { number } else { give() };
                seen.extend(number);
                text.extend(number.filter(|_| !is_mark(&word)));
                word.clear();
            }
            text.extend(letter.filter(|letter| !is_number(*letter)));
        }
        para.text = text;
    }
}

/// Somebody who does more to a script than [`Editor`], and less tidily.
pub struct Writer<'a> {
    pub editor: Editor<'a>,
    /// New names, and what they stand for.
    pub names: HashMap<String, String>,
    person: usize,
}

const KINDS: [ParaKind; 13] = [
    ParaKind::SceneHeading,
    ParaKind::Action,
    ParaKind::Character,
    ParaKind::Dialogue,
    ParaKind::Parenthetical,
    ParaKind::Transition,
    ParaKind::Lyric,
    ParaKind::Centered,
    ParaKind::Section(1),
    ParaKind::Synopsis,
    ParaKind::Note,
    ParaKind::PageBreak,
    ParaKind::CutText,
];

impl<'a> Writer<'a> {
    pub fn new(script: &[Paragraph], library: &'a Library, person: usize, random: Random) -> Self {
        Self {
            editor: Editor::new(script, &library.materials[person], random),
            names: HashMap::new(),
            person,
        }
    }

    pub fn work(&mut self, times: usize, next: &mut u32) {
        for _ in 0..times {
            let before = self.editor.script.clone();
            let known = before.iter().map(|para| para.id).collect();
            self.once();
            // A word that was typed again where it stood is no other word.
            let before: HashMap<_, _> = before.into_iter().map(|para| (para.id, para)).collect();
            for para in &mut self.editor.script {
                let old = before.get(&para.id).map(std::slice::from_ref);
                if old.is_some_and(|old| {
                    bare(old)[0].text == bare(std::slice::from_ref(para))[0].text
                }) {
                    para.text.clone_from(&before[&para.id].text);
                }
            }
            number_words(&mut self.editor.script, &known, next);
        }
    }

    fn below(&mut self, count: usize) -> usize {
        self.editor.random.below(count)
    }

    fn rows(&mut self, is_it: impl Fn(&Paragraph) -> bool) -> Option<usize> {
        let paras = self.editor.script.iter().enumerate();
        let rows: Vec<usize> = paras.filter(|(_, p)| is_it(p)).map(|(n, _)| n).collect();
        (!rows.is_empty()).then(|| rows[self.below(rows.len())])
    }

    fn new_para(&mut self, kind: ParaKind, text: &str) -> Paragraph {
        let id = self.editor.random.id();
        let text = text.to_owned();
        Paragraph { id, kind, text }
    }

    fn some_words(&mut self) -> String {
        // Everybody writes these now and then.
        if self.editor.random.one_in(3) {
            return (*self
                .editor
                .random
                .pick(&["Yes.", "I know.", "What?", "Wait."]))
            .to_owned();
        }
        let count = 1 + self.below(4);
        let words = (0..count).map(|_| {
            let words = &self.editor.material.words;
            words[self.editor.random.below(words.len())].clone()
        });
        words.collect::<Vec<_>>().join(" ")
    }

    /// A place between two words.
    fn some_gap(&mut self, row: usize) -> usize {
        let text = &self.editor.script[row].text;
        let gaps = text.match_indices(' ').map(|(at, _)| at + 1);
        let gaps: Vec<usize> = gaps.chain([0, text.len()]).collect();
        gaps[self.editor.random.below(gaps.len())]
    }

    fn once(&mut self) -> Option<()> {
        if self.editor.script.len() < 4 {
            return None;
        }
        if self.editor.random.one_in(2) {
            let edit = *self.editor.random.pick(&Edit::USUAL);
            if edit == Edit::Rename {
                return self.rename();
            }
            self.editor.apply(edit);
            return Some(());
        }
        let count = self.editor.script.len();
        let row = self.below(count);
        let what = self.below(24);
        let script = &mut self.editor.script;
        match what {
            0 => {
                let row = self.rows(|para| para.kind == ParaKind::Character)?;
                self.editor.script.remove(row);
            }
            1 => {
                let row = self.rows(|para| para.kind == ParaKind::SceneHeading)?;
                self.editor.script.remove(row);
            }
            2..=5 => {
                let (at, words) = (self.some_gap(row), self.some_words());
                let text = &mut self.editor.script[row].text;
                let words = match (at, text.is_empty()) {
                    (_, true) => words,
                    (0, _) => words + " ",
                    (at, _) if at == text.len() => " ".to_owned() + &words,
                    _ => words + " ",
                };
                text.insert_str(at, &words);
            }
            6 => {
                let (one, other) = (self.some_gap(row), self.some_gap(row));
                let text = &mut self.editor.script[row].text;
                text.replace_range(one.min(other)..one.max(other), "");
            }
            7 | 8 => {
                // Somebody selects from one paragraph into another and types.
                let last = (row + 1 + self.below(4)).min(count - 1);
                let (from, to) = (self.some_gap(row), self.some_gap(last));
                let words = if self.below(2) == 0 {
                    self.some_words() + " "
                } else {
                    String::new()
                };
                if last > row {
                    let script = &mut self.editor.script;
                    let rest = script[last].text.split_off(to);
                    script[row].text.truncate(from);
                    let text = script[row].text.trim_end().to_owned();
                    script[row].text = joined(&text, &(words + &rest));
                    script.drain(row + 1..=last);
                }
            }
            9 => {
                let mut copy = bare(&script[row..=row]).remove(0);
                copy.id = self.editor.random.id();
                self.editor.script.insert(row, copy);
            }
            10 => {
                let row = self.rows(|para| para.kind == ParaKind::Dialogue)?;
                let at = self.some_gap(row);
                let rest = self.editor.script[row].text.split_off(at);
                let beat = self.new_para(ParaKind::Parenthetical, "(beat)");
                let rest = self.new_para(ParaKind::Dialogue, &rest);
                self.editor.script.splice(row + 1..row + 1, [beat, rest]);
            }
            11 | 12 => {
                let small = [
                    (ParaKind::Transition, "CUT TO:"),
                    (ParaKind::PageBreak, ""),
                    (ParaKind::Action, ""),
                    (ParaKind::Parenthetical, "(beat)"),
                    (ParaKind::Action, "Silence."),
                    (ParaKind::Note, "check"),
                    (ParaKind::CutText, "INT. BAR - DAY"),
                ];
                let (kind, text) = small[self.editor.random.below(small.len())];
                let para = self.new_para(kind, text);
                self.editor.script.insert(row, para);
            }
            13 => {
                let at = self.some_gap(row);
                let rest = self.editor.script[row].text.split_off(at);
                let kind = self.editor.script[row].kind;
                let kind = if self.below(2) == 0 {
                    kind
                } else {
                    KINDS[self.below(KINDS.len())]
                };
                let rest = self.new_para(kind, &rest);
                self.editor.script.insert(row + 1, rest);
            }
            14 if row + 1 < count => {
                let below = script.remove(row + 1);
                let text = &mut self.editor.script[row].text;
                *text = joined(text, &below.text);
            }
            15 => {
                let mut all = scenes(script);
                let first = all.first()?.start;
                let mut whole = script[..first].to_vec();
                for n in (1..all.len()).rev() {
                    all.swap(n, self.editor.random.below(n + 1));
                }
                whole.extend(all.into_iter().flat_map(|scene| script[scene].to_vec()));
                *script = whole;
            }
            16 => {
                // The lines of a scene without its heading, into the middle of another.
                let all = scenes(script);
                if all.is_empty() {
                    return None;
                }
                let scene = self.editor.random.pick(&all).clone();
                let lines: Script = script.drain(scene.start + 1..scene.end).collect();
                let to = self.editor.random.pick(&blocks(script)).end;
                script.splice(to..to, lines);
            }
            17 => script[row].kind = *self.editor.random.pick(&KINDS),
            18 => script[row].text.clear(),
            19 => {
                // Cut and pasted. Nothing says that it is the same any more.
                let end = (row + 1 + self.editor.random.below(5)).min(count);
                let mut lines: Script = script.drain(row..end).collect();
                for line in &mut lines {
                    line.id = self.editor.random.id();
                }
                let to = self.editor.random.below(script.len() + 1);
                script.splice(to..to, lines);
            }
            20 => {
                let all = blocks(script);
                if all.len() < 2 {
                    return None;
                }
                let first = self.editor.random.below(all.len() - 1);
                let (one, other) = (all[first].clone(), all[first + 1].clone());
                script[one.start..other.end].rotate_left(one.len());
            }
            21 => {
                // Some lines below a heading go, whatever they are.
                let end = (row + 1 + self.editor.random.below(12)).min(count - 1);
                script.drain(row.min(end)..end);
            }
            22 => {
                let end = (row + 1 + self.editor.random.below(12)).min(count);
                let lines: Script = script.drain(row..end).collect();
                let to = self.editor.random.below(script.len() + 1);
                script.splice(to..to, lines);
            }
            _ => {
                let text = script[row].text.clone();
                let text = text.split(' ').rev().collect::<Vec<_>>().join(" ");
                script[row].text = text;
            }
        }
        Some(())
    }

    /// Gives a character another name, wherever it stands as a word.
    fn rename(&mut self) -> Option<()> {
        let row = self.rows(|para| para.kind == ParaKind::Character)?;
        let name = bare(&self.editor.script[row..=row])[0].text.clone();
        let old = name.split(|c: char| !is_letter(c)).next()?.to_owned();
        if old.chars().count() < 3 || old.to_uppercase() != old || old.to_lowercase() == old {
            return None;
        }
        // No two people think of the same name, and nobody of one twice.
        let count = self.names.len();
        let parts = [NEW_NAMES[0][count % 5], NEW_NAMES[1][count / 5 % 5]];
        let new = parts.concat() + ["OR", "IN", "EL"][self.person];
        let small = |name: &str| {
            let mut letters = name.chars();
            let first = letters.next().into_iter();
            let rest = letters.flat_map(char::to_lowercase);
            first.chain(rest).collect::<String>()
        };
        self.names.insert(new.to_lowercase(), old.to_lowercase());
        for para in &mut self.editor.script {
            let mut text = String::new();
            let mut word = String::new();
            for letter in para.text.chars().map(Some).chain([None]) {
                if let Some(letter) = letter.filter(|letter| is_letter(*letter)) {
                    word.push(letter);
                    continue;
                }
                let is_it = |name: &str| *word == *name;
                text += &if is_it(&old) {
                    new.clone()
                } else if is_it(&small(&old)) {
                    small(&new)
                } else {
                    word.clone()
                };
                word.clear();
                text.extend(letter);
            }
            para.text = text;
        }
        Some(())
    }
}

/// Two texts in one. No two words grow together, because then nobody could say what is lost.
fn joined(one: &str, other: &str) -> String {
    let is_apart = one.is_empty() || other.is_empty() || one.ends_with(char::is_whitespace);
    let space = if is_apart { "" } else { " " };
    [one, space, other].concat()
}

/// A word and where it stands.
#[derive(Clone, Debug)]
pub struct Word {
    pub text: String,
    pub row: usize,
}

/// Every numbered word of a script.
pub fn numbered(script: &[Paragraph]) -> HashMap<char, Word> {
    let rows = script.iter().enumerate();
    let words = rows.flat_map(|(row, para)| {
        let words = words(&para.text).into_iter();
        words.filter_map(move |(text, number)| Some((number?, Word { text, row })))
    });
    words.collect()
}

/// The words that have to be in a script made of two versions: what either of them wrote, and what both
/// still have. Names over speeches are left out, because one goes with the last of its words.
pub fn needed(shared: &[Paragraph], sides: [&[Paragraph]; 2]) -> HashMap<char, String> {
    let was = numbered(shared);
    let on = sides.map(numbered);
    let mut needed = HashMap::new();
    for side in [0, 1] {
        for (number, word) in &on[side] {
            let is_name = [0, 1].into_iter().any(|side| {
                let word = on[side].get(number);
                word.is_some_and(|word| sides[side][word.row].kind == ParaKind::Character)
            });
            let is_new = !was.contains_key(number);
            if !is_name && (is_new || on[1 - side].contains_key(number)) {
                needed.insert(*number, word.text.clone());
            }
        }
    }
    needed
}

/// The heading over every row, by its ID.
pub fn headings(script: &[Paragraph]) -> Vec<Option<ParaId>> {
    let mut heading = None;
    let over = script.iter().map(|para| {
        if para.kind == ParaKind::SceneHeading {
            heading = Some(para.id);
        }
        heading
    });
    over.collect()
}

/// The row of the name over every line that is said.
pub fn speakers(script: &[Paragraph]) -> Vec<Option<usize>> {
    let mut name = None;
    let rows = script.iter().enumerate();
    let over = rows.map(|(row, para)| {
        match para.kind {
            ParaKind::Character => name = Some(row),
            ParaKind::Note | ParaKind::CutText => {}
            kind if super::is_spoken(kind) => return name,
            _ => name = None,
        }
        None
    });
    over.collect()
}
