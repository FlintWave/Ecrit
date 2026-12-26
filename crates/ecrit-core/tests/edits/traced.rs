// SPDX-License-Identifier: GPL-3.0-or-later
//! Scripts in which every word has a number of its own that goes wherever the word goes. So it is known for
//! each word of three versions who wrote it, who took it out, and whether it has to be in the combined
//! script, without comparing any paragraphs.
//!
//! The number is one character behind the word, from a range that Unicode leaves free. [`bare`] takes the
//! numbers out again.

use std::collections::{HashMap, HashSet};

use ecrit_core::{ParaId, ParaKind, Paragraph};

use super::check::{is_page_or_panel, is_place};
use super::triples::Library;
use super::{Edit, Editor, NEW_NAMES, Script, blocks, scenes, starts_scene};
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
    words_and_places(text).0
}

/// The numbers that a program gave to the page numbers of a text are the second.
fn words_and_places(text: &str) -> (Vec<(String, Option<char>)>, Vec<char>) {
    let mut words: Vec<(String, Option<char>)> = vec![];
    let mut places = vec![];
    let mut word = String::new();
    let mut before = None;
    for (at, letter) in text.char_indices().chain([(text.len(), ' ')]) {
        if is_letter(letter) {
            word.extend(letter.to_lowercase());
        } else if !word.is_empty() {
            let number = is_number(letter).then_some(letter);
            let word = std::mem::take(&mut word).replace('’', "'");
            let is_last = !text[at..].contains(is_letter);
            if is_place(before.as_deref(), &word, is_last) {
                places.extend(number);
            } else {
                words.push((word.clone(), number));
            }
            before = Some(word);
        }
    }
    (words, places)
}

/// The numbers of all words that say in one of the scripts only which page or panel it is. If somebody writes
/// something else over "PAGE", the "1" behind it is still no word that anybody wrote.
pub fn places<'a>(scripts: impl IntoIterator<Item = &'a [Paragraph]>) -> HashSet<char> {
    let paras = scripts.into_iter().flatten();
    paras
        .flat_map(|para| words_and_places(&para.text).1)
        .collect()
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
                let row = self.rows(|para| starts_scene(para.kind))?;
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
        let is_name = old.to_uppercase() == old && old.to_lowercase() != old;
        if old.chars().count() < 3 || !is_name || is_page_or_panel(&old) {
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

/// Two versions as people see them. A word that somebody typed again where it stood is no other word, and
/// words that both put behind or before the same old word are the same words. A few words in a row that are
/// gone in one place and stand in another were put there, whether they were moved or written again, and a few
/// that are new on both sides may be the same ones. All of these get one number. `first_name` gives a word as it was before anybody got a new name.
pub fn as_people_see_them(
    shared: &[Paragraph],
    sides: [&[Paragraph]; 2],
    first_name: impl Fn(&str) -> String,
) -> [Script; 2] {
    let mut was: HashSet<char> = numbered(shared).into_keys().collect();
    // What both have was there before, also if the shared version is the wrong one and does not have it.
    let [of_one, of_other] = sides.map(numbered);
    was.extend(of_one.into_keys().filter(|n| of_other.contains_key(n)));
    let read = |script: &[Paragraph]| -> Vec<Vec<(String, Option<char>)>> {
        let paras = script.iter().map(|para| words(&para.text));
        // The number of a scene says nothing about its heading.
        let paras = paras.map(|words| words.into_iter().filter(|word| word.0 != "12a"));
        let paras = paras.map(|words| words.map(|(word, n)| (first_name(&word), n)));
        paras.map(Iterator::collect).collect()
    };
    let old = read(shared);
    let mut sides = sides.map(<[Paragraph]>::to_vec);
    for side in &mut sides {
        let same = typed_again(&old, shared, &read(side), side, &was);
        renumber(side, &same);
        // Somebody may have copied a paragraph and then changed the first one.
        let now: HashMap<ParaId, _> = side.iter().map(|para| para.id).zip(read(side)).collect();
        let changed = shared.iter().zip(&old).filter(|(para, words)| {
            let now = now.get(&para.id);
            let texts =
                |words: &[(String, _)]| words.iter().map(|word| word.0.clone()).collect::<Vec<_>>();
            now.is_none_or(|now| texts(now) != texts(words))
        });
        let changed = changed
            .flat_map(|(_, words)| words)
            .filter_map(|word| word.1);
        let same = put_elsewhere(&old, &read(side), &was, changed.collect());
        renumber(side, &same);
        let same = cut_off(&old, shared, &read(side), side);
        renumber(side, &same);
    }
    let [one, other] = &mut sides;
    let same = typed_again(&read(one), one, &read(other), other, &was);
    renumber(other, &same);
    let of_one: HashSet<char> = numbered(one).into_keys().collect();
    let there: HashSet<char> = numbered(other).into_keys().collect();
    let new = of_one.iter().copied();
    let new = new.filter(|number| !was.contains(number) && !there.contains(number));
    let new: HashSet<char> = new.collect();
    let known = there.iter().copied();
    let known = known.filter(|number| was.contains(number) || of_one.contains(number));
    let same = put_elsewhere(&read(one), &read(other), &known.collect(), new);
    renumber(other, &same);
    sides
}

fn renumber(script: &mut [Paragraph], same: &HashMap<char, char>) {
    for para in script {
        let text = para.text.chars();
        para.text = text.map(|c| same.get(&c).copied().unwrap_or(c)).collect();
    }
}

type Read = [Vec<(String, Option<char>)>];

/// The words of a new paragraph near an old one that has just these words no more, at that end. Somebody who
/// cuts a speech in two puts a line and a name between.
fn cut_off(
    old: &Read,
    shared: &[Paragraph],
    now: &Read,
    paras: &[Paragraph],
) -> HashMap<char, char> {
    let text = |words: &[(String, _)]| -> Vec<String> {
        words.iter().map(|word| word.0.clone()).collect()
    };
    let was: HashMap<ParaId, usize> = shared.iter().map(|para| para.id).zip(0..).collect();
    let mut same = HashMap::new();
    for (row, para) in paras.iter().enumerate() {
        let Some(whole) = was.get(&para.id).map(|row| &old[*row]) else {
            continue;
        };
        for piece in row.saturating_sub(6)..now.len().min(row + 7) {
            let was = was.get(&paras[piece].id);
            if was.is_some_and(|row| !old[*row].is_empty()) {
                continue;
            }
            let is_below = piece > row;
            let [first, second] = if is_below { [row, piece] } else { [piece, row] };
            if text(&[&now[first][..], &now[second]].concat()) != text(whole) {
                continue;
            }
            let start = if is_below { now[row].len() } else { 0 };
            let numbers = now[piece].iter().zip(&whole[start..]);
            same.extend(numbers.filter_map(|(now, old)| Some((now.1?, old.1?))));
        }
    }
    same
}

/// New words that stand next to a word, or at the start or end of a paragraph, as an equal one does in `from`.
fn typed_again(
    from: &Read,
    from_paras: &[Paragraph],
    now: &Read,
    paras: &[Paragraph],
    was: &HashSet<char>,
) -> HashMap<char, char> {
    let numbers = now.iter().flatten().filter_map(|word| word.1);
    let mut taken: HashSet<char> = numbers.collect();
    let mut same: HashMap<char, char> = HashMap::new();
    for is_backwards in [false, true] {
        let in_order = |words: &[(String, Option<char>)]| {
            let mut words = words.to_vec();
            if is_backwards {
                words.reverse();
            }
            words
        };
        // By words, a paragraph is the one that its first old word was in.
        let mut place = HashMap::new();
        for (words, para) in from.iter().zip(from_paras) {
            let numbers = words.iter().filter_map(|word| word.1);
            place.extend(numbers.map(|number| (number, para.id)));
        }
        let which = |words: &[(String, Option<char>)], para: ParaId| {
            let mut numbers = in_order(words).into_iter().filter_map(|word| word.1);
            numbers.find_map(|n| place.get(&n).copied()).unwrap_or(para)
        };
        // What stands next to each word, by its number, and first in each paragraph.
        let mut next: HashMap<Result<char, ParaId>, (String, char)> = HashMap::new();
        for (words, para) in from.iter().zip(from_paras) {
            let mut last = Some(Err(para.id));
            for (word, number) in in_order(words) {
                if let Some((last, number)) = last.zip(number) {
                    next.insert(last, (word, number));
                }
                last = number.map(Ok);
            }
        }
        for (words, para) in now.iter().zip(paras) {
            let mut last = Some(Err(which(words, para.id)));
            for (word, number) in in_order(words) {
                let Some(number) = number else {
                    last = None;
                    continue;
                };
                let known = same.get(&number).copied().unwrap_or(number);
                let next = last.and_then(|last| next.get(&last));
                let next = next.filter(|(text, next)| *text == word && !taken.contains(next));
                let next = next.filter(|_| known == number && !was.contains(&number));
                last = Some(Ok(known));
                if let Some((_, next)) = next {
                    same.insert(number, *next);
                    taken.insert(*next);
                    last = Some(Ok(*next));
                }
            }
        }
    }
    same
}

/// New words that are a row of old ones that are gone: four of them, or a whole paragraph, which may have got
/// more words before or behind it. The row may go on in the next paragraph, because somebody may have cut or
/// joined some, and also behind a line that somebody put between.
fn put_elsewhere(
    old: &Read,
    now: &Read,
    was: &HashSet<char>,
    mut gone: HashSet<char>,
) -> HashMap<char, char> {
    // Where paragraphs start and end, counted in words.
    let ends = |read: &Read| {
        let mut end = 0;
        let ends = read.iter().map(|words| {
            end += words.len();
            end
        });
        ends.collect::<HashSet<usize>>()
    };
    let (old_ends, ends) = (ends(old), ends(now));
    let old: Vec<_> = old.iter().flatten().collect();
    let now: Vec<_> = now.iter().flatten().collect();
    let mut starts: HashMap<&str, Vec<usize>> = HashMap::new();
    for (at, (word, number)) in old.iter().enumerate() {
        if number.is_some_and(|number| gone.contains(&number)) {
            starts.entry(word).or_default().push(at);
        }
    }
    let mut same = HashMap::new();
    let mut at = 0;
    let mut goes_on = None;
    while at < now.len() {
        let length = |start: usize| {
            let pairs = old[start..].iter().zip(&now[at..]);
            let are_same = pairs.take_while(|(old, new)| {
                let is_gone = old.1.is_some_and(|number| gone.contains(&number));
                let is_new = new.1.is_some_and(|number| !was.contains(&number));
                old.0 == new.0 && is_gone && is_new
            });
            are_same.count()
        };
        let found = starts.get(now[at].0.as_str()).into_iter().flatten();
        let found = found.map(|start| (length(*start), *start));
        let found = found.max_by_key(|(length, start)| (*length, std::cmp::Reverse(*start)));
        let (count, start) = found.unwrap_or((0, 0));
        let is_border = |at: usize, ends: &HashSet<usize>| at == 0 || ends.contains(&at);
        let is_whole = (is_border(at, &ends) || is_border(at + count, &ends))
            && is_border(start, &old_ends)
            && is_border(start + count, &old_ends);
        if count == 0 || count < 4 && !is_whole && goes_on != Some(start) {
            at += 1;
            continue;
        }
        for (old, new) in old[start..start + count].iter().zip(&now[at..]) {
            if let (Some(old), Some(new)) = (old.1, new.1) {
                gone.remove(&old);
                same.insert(new, old);
            }
        }
        at += count;
        goes_on = Some(start + count);
    }
    same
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
    let places = places([shared, sides[0], sides[1]]);
    let mut needed = HashMap::new();
    for side in [0, 1] {
        for (number, word) in &on[side] {
            let is_name = [0, 1].into_iter().any(|side| {
                let word = on[side].get(number);
                word.is_some_and(|word| sides[side][word.row].kind == ParaKind::Character)
            });
            let is_new = !was.contains_key(number);
            let is_needed = is_new || on[1 - side].contains_key(number);
            if is_needed && !is_name && !places.contains(number) {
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
        if starts_scene(para.kind) {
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
