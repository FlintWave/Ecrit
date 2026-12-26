// SPDX-License-Identifier: GPL-3.0-or-later
//! How alike two paragraphs are, by their words.
//!
//! Capitals, punctuation, the marks for bold and italic, and line breaks do not count, because other
//! programs change them. Neither do notes and cut text inside a paragraph and the number of a scene:
//! a scene that somebody colored or numbered is still the same one. The numbers of comic pages and
//! panels say only where they stand, so they do not count either.
//!
//! Everything here is counted in whole numbers, so that every computer comes to the same result.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::fountain::without_notes;
use crate::paragraph::{ParaKind, Paragraph};

/// A word as a number. The same word has the same number in both scripts.
pub(super) type Word = u32;

/// A word counts two, and a pair of letters in a writing without spaces one. Such a pair is about half
/// a word.
pub(super) const ONE_WORD: u32 = 2;

/// Longer paragraphs are compared without regard to the order of their words, which takes less time.
const MOST_WORDS_IN_ORDER: usize = 50_000;
/// Up to this many pairs of words a table of all of them is the quickest.
const FEW_PAIRS: usize = 1_000;

/// How sure it has to be that a paragraph with other words is the same one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Strictness {
    Usual,
    /// For lines that are new on both sides, where nothing says that there is anything to find.
    Strict,
    /// Where IDs tell what is what, and only a paragraph that was put in again has another one.
    WithIds,
    /// The same for lines that are new on both sides.
    OnlyEqual,
}

/// What a paragraph says.
#[derive(Clone, Debug)]
pub(super) struct Saying {
    pub kind: ParaKind,
    pub words: Vec<Word>,
    /// The same words in the order of their numbers, each with its place.
    places: Vec<(Word, u32)>,
    /// How much it says. See [`ONE_WORD`].
    pub size: u32,
    /// Two paragraphs with the same number say the same. 0 is an empty one.
    pub same: u32,
    /// For a heading, how deep it stands: 0 for a scene or a page, and 1 for a panel.
    pub depth: Option<usize>,
}

impl Saying {
    pub fn is_empty(&self) -> bool {
        self.same == 0
    }

    /// "PANEL 2" says only where it stands, unless there is a title behind it.
    pub fn is_only_a_number(&self) -> bool {
        matches!(self.kind, ParaKind::ComicPage | ParaKind::ComicPanel) && self.words.len() < 2
    }

    pub fn is_name(&self) -> bool {
        self.kind == ParaKind::Character
    }

    /// Whether it is part of what somebody says.
    pub fn is_spoken(&self) -> bool {
        is_spoken(self.kind)
    }
}

pub(super) fn is_spoken(kind: ParaKind) -> bool {
    matches!(kind, ParaKind::Dialogue | ParaKind::Parenthetical)
}

pub(super) fn is_heading(kind: ParaKind) -> bool {
    matches!(
        kind,
        ParaKind::SceneHeading | ParaKind::ComicPage | ParaKind::ComicPanel
    )
}

/// Whether a paragraph is only a blank line. A page break has no words either, but it is something.
pub(super) fn is_blank(para: &Paragraph) -> bool {
    para.text.trim().is_empty() && para.kind != ParaKind::PageBreak
}

/// What the note begins with that keeps the other version of a line.
pub(super) const OTHER_VERSION: &str = "Other version: ";

/// Whether this is a note that an earlier combining made.
pub(super) fn is_other_version(para: &Paragraph) -> bool {
    let start = OTHER_VERSION.trim_end();
    para.kind == ParaKind::Note && para.text.trim_start().starts_with(start)
}

/// How deep a heading stands: 0 for a scene or a comic page, and 1 for a panel. `None` for anything else.
pub(super) fn depth_of(para: &Paragraph) -> Option<usize> {
    let is_panel = |text: &str| {
        let start = text.trim_start().get(..5);
        start.is_some_and(|start| start.eq_ignore_ascii_case("panel"))
            && is_numbered_heading(para.kind, text)
    };
    match para.kind {
        ParaKind::ComicPanel => Some(1),
        ParaKind::ComicPage => Some(0),
        ParaKind::SceneHeading => Some(usize::from(is_panel(&para.text))),
        _ => None,
    }
}

/// Whether this is the heading of a comic page or panel with its number.
pub(super) fn is_numbered_heading(kind: ParaKind, text: &str) -> bool {
    is_heading(kind) && is_numbered_part(&words(&text_that_counts(kind, text)))
}

/// Gives the same number to the same word, and counts in how many paragraphs it stands.
#[derive(Debug, Default)]
pub(super) struct Dictionary {
    words: HashMap<String, Word>,
    sayings: HashMap<Vec<Word>, u32>,
    found_in: Vec<u32>,
}

impl Dictionary {
    pub fn read(&mut self, para: &Paragraph) -> Saying {
        let mut spelled = words(&text_that_counts(para.kind, &para.text));
        if spelled.is_empty() {
            // Nothing but a note, or a line like "...".
            spelled = words(&para.text);
        }
        if is_other_version(para) {
            // It is like the line above it, and still never the same thing. Only an equal note is.
            let all: String = spelled.drain(..).map(|(word, _)| word + " ").collect();
            spelled.push((all, 0));
        }
        let depth = depth_of(para);
        if depth.is_some() && is_numbered_part(&spelled) {
            spelled.retain(|(word, _)| !word.starts_with(char::is_numeric));
        }
        let size = spelled.iter().map(|(_, size)| size).sum();
        if spelled.is_empty() {
            let text = para.text.trim();
            let is_break = para.kind == ParaKind::PageBreak;
            let sign = if is_break { "=" } else { text };
            spelled.extend((!sign.is_empty()).then(|| (sign.to_owned(), 0)));
        }
        let words: Vec<Word> = spelled
            .into_iter()
            .map(|(word, _)| self.number(word))
            .collect();
        let mut saying = Saying {
            kind: para.kind,
            words: vec![],
            places: vec![],
            size,
            same: 0,
            depth,
        };
        self.set_words(&mut saying, words);
        saying.places.iter().enumerate().for_each(|(n, (word, _))| {
            let is_first = n == 0 || saying.places[n - 1].0 != *word;
            self.found_in[*word as usize] += u32::from(is_first);
        });
        saying
    }

    /// Gives a paragraph other words, which have to be known already.
    pub fn set_words(&mut self, saying: &mut Saying, words: Vec<Word>) {
        let next = self.sayings.len() as u32 + 1;
        saying.same = match words.is_empty() {
            true => 0,
            false => *self.sayings.entry(words.clone()).or_insert(next),
        };
        saying.places = places_of(&words);
        saying.words = words;
    }

    fn number(&mut self, word: String) -> Word {
        let next = self.found_in.len() as Word;
        let number = *self.words.entry(word).or_insert(next);
        if number == next {
            self.found_in.push(0);
        }
        number
    }

    /// In how many paragraphs of both scripts a word stands.
    pub fn found_in(&self, word: Word) -> u32 {
        self.found_in[word as usize]
    }

    /// How sure these words make it that two paragraphs with them are the same one, in hundredths of an
    /// uncommon word. A word in more than eight paragraphs, like a name, says less and less.
    pub fn weight(&self, saying: &Saying) -> u32 {
        let sure = saying.words.iter().map(|word| {
            let found_in = self.found_in(*word).max(8);
            300 / found_in.ilog2()
        });
        let sum: u64 = sure.map(u64::from).sum();
        let count = saying.words.len() as u64;
        // Pairs of letters count half.
        let sum = sum * u64::from(saying.size) / (count * u64::from(ONE_WORD)).max(1);
        sum.min(2_000) as u32
    }
}

/// How alike two paragraphs are, from 0 to 100: how many of their words are the same and in the same
/// order. Gives 0 when it is less than `least`, which is found out sooner.
pub(super) fn likeness(one: &Saying, other: &Saying, least: u32) -> u32 {
    if one.same == other.same {
        return 100;
    }
    let all = (one.words.len() + other.words.len()) as u32;
    let share = |common: usize| (200 * common as u64 / u64::from(all)) as u32;
    let shorter = one.words.len().min(other.words.len());
    if share(shorter) < least {
        return 0;
    }
    let in_any_order = share(common_in_any_order(&one.places, &other.places));
    if in_any_order < least || shorter > MOST_WORDS_IN_ORDER {
        return if in_any_order < least {
            0
        } else {
            in_any_order
        };
    }
    let common = if one.words.len().saturating_mul(other.words.len()) <= FEW_PAIRS {
        common_in_order(&one.words, &other.words)
    } else {
        common_by_bits(&one.places, &other.words)
    };
    let found = share(common);
    if found < least { 0 } else { found }
}

fn common_in_any_order(one: &[(Word, u32)], other: &[(Word, u32)]) -> usize {
    let (mut a, mut b, mut common) = (0, 0, 0);
    while a < one.len() && b < other.len() {
        let order = one[a].0.cmp(&other[b].0);
        common += usize::from(order.is_eq());
        a += usize::from(order.is_le());
        b += usize::from(order.is_ge());
    }
    common
}

/// The length of the longest row of words that both have in this order.
pub(super) fn common_in_order(one: &[Word], other: &[Word]) -> usize {
    let start = one.iter().zip(other).take_while(|(a, b)| a == b).count();
    let (one, other) = (&one[start..], &other[start..]);
    let pairs = one.iter().rev().zip(other.iter().rev());
    let end = pairs.take_while(|(a, b)| a == b).count();
    let (one, other) = (&one[..one.len() - end], &other[..other.len() - end]);
    let between = if one.len().saturating_mul(other.len()) <= FEW_PAIRS {
        common_by_table(one, other)
    } else {
        common_by_bits(&places_of(one), other)
    };
    start + end + between
}

fn common_by_table(one: &[Word], other: &[Word]) -> usize {
    let mut row = vec![0; other.len() + 1];
    for word in one {
        let mut diagonal = 0;
        for (n, other) in other.iter().enumerate() {
            let above = row[n + 1];
            row[n + 1] = if word == other {
                diagonal + 1
            } else {
                above.max(row[n])
            };
            diagonal = above;
        }
    }
    row[other.len()]
}

/// The same with a bit for every word of `one`, whose places are given in the order of the words. This is
/// the way of Hyyrö, "Bit-parallel LCS-length computation revisited" (2004): a bit is cleared where the
/// common row gets longer. Only the 64 bits around each place of a word have to be looked at.
fn common_by_bits(one: &[(Word, u32)], other: &[Word]) -> usize {
    let mut row = vec![u64::MAX; one.len().div_ceil(64)];
    for word in other {
        let start = one.partition_point(|(other, _)| other < word);
        let found = one[start..].iter().take_while(|(other, _)| other == word);
        let mut found = found.map(|(_, place)| *place as usize).peekable();
        let mut carry = false;
        let mut next = found.peek().map(|place| place / 64);
        while let Some(block) = next.filter(|block| *block < row.len()) {
            let mut places = 0;
            while let Some(place) = found.next_if(|place| place / 64 == block) {
                places |= 1 << (place % 64);
            }
            let bits = row[block];
            let (sum, over) = bits.overflowing_add(bits & places);
            let (sum, over_again) = sum.overflowing_add(u64::from(carry));
            carry = over || over_again;
            row[block] = sum | (bits & !places);
            next = if carry {
                Some(block + 1)
            } else {
                found.peek().map(|place| place / 64)
            };
        }
    }
    // The bits behind the last word do not count.
    if let (Some(bits), 1..) = (row.last_mut(), one.len() % 64) {
        *bits |= u64::MAX << (one.len() % 64);
    }
    row.iter().map(|bits| bits.count_zeros() as usize).sum()
}

/// The words in the order of their numbers, each with its place.
fn places_of(words: &[Word]) -> Vec<(Word, u32)> {
    let mut places: Vec<(Word, u32)> = words.iter().copied().zip(0..).collect();
    places.sort_unstable();
    places
}

/// The text of a paragraph by which it is recognized.
pub(super) fn text_that_counts(kind: ParaKind, text: &str) -> Cow<'_, str> {
    match kind {
        ParaKind::Note | ParaKind::CutText => Cow::Borrowed(text),
        kind if is_heading(kind) => {
            let text = without_notes(text);
            let end = scene_number(&text).map_or(text.len(), |number| number.start);
            Cow::Owned(text[..end].to_owned())
        }
        ParaKind::Character => {
            let text = without_notes(text);
            Cow::Owned(without_continued(&text).to_owned())
        }
        _ => without_notes(text),
    }
}

/// Where the number of a scene stands in its heading, with its marks: `#12A#`.
pub(super) fn scene_number(heading: &str) -> Option<std::ops::Range<usize>> {
    let end = heading.trim_end().len();
    let inside = heading[..end].strip_suffix('#')?;
    let start = inside.rfind('#')?;
    let is_number = |letter: char| letter.is_alphanumeric() || matches!(letter, '-' | '.');
    inside[start + 1..]
        .chars()
        .all(is_number)
        .then_some(start..end)
}

/// A name without the "(CONT'D)" that many programs add and take away by themselves.
pub(super) fn without_continued(name: &str) -> &str {
    let name = name.trim_end();
    let start = name.rfind('(').unwrap_or(name.len());
    let inside = name[start..].to_lowercase().replace('’', "'");
    let is_continued = matches!(
        inside.as_str(),
        "(cont'd)" | "(cont’d)" | "(contd)" | "(cont.)" | "(continued)" | "(continuing)"
    );
    if is_continued {
        name[..start].trim_end()
    } else {
        name
    }
}

/// A text without what programs put in by themselves: the number of a scene, and "(CONT'D)" behind a name.
pub(super) fn without_automatic(kind: ParaKind, text: &str) -> &str {
    match kind {
        ParaKind::SceneHeading => {
            let end = scene_number(text).map_or(text.len(), |number| number.start);
            text[..end].trim_end()
        }
        ParaKind::Character => without_continued(text),
        _ => text,
    }
}

/// Whether a heading is that of a page or panel with a number: `PAGE 4`, `PAGES 2-3`, `PANEL 1`.
fn is_numbered_part(words: &[(String, u32)]) -> bool {
    let is_part =
        matches!(words, [(first, _), ..] if matches!(first.as_str(), "page" | "pages" | "panel"));
    is_part
        && words
            .get(1)
            .is_some_and(|(word, _)| word.starts_with(char::is_numeric))
}

/// How much a text says. See [`ONE_WORD`].
pub(super) fn size_of(text: &str) -> u32 {
    words(text).iter().map(|(_, size)| size).sum()
}

/// The words of a text and the size of each. In a writing without spaces every two letters that stand
/// side by side are one.
pub(super) fn words(text: &str) -> Vec<(String, u32)> {
    let mut found = vec![];
    let mut word = String::new();
    let mut row: Vec<char> = vec![];
    for letter in text.chars().chain([' ']) {
        if is_ignored(letter) {
            continue;
        }
        let is_unspaced = is_unspaced(letter);
        if !is_unspaced && !row.is_empty() {
            let pairs = row.windows(2).map(|pair| (pair.iter().collect(), 1));
            found.extend(pairs);
            if let [single] = row[..] {
                found.push((single.to_string(), 1));
            }
            row.clear();
        }
        if is_unspaced || !letter.is_alphanumeric() {
            if !word.is_empty() {
                found.push((std::mem::take(&mut word), ONE_WORD));
            }
            row.extend(is_unspaced.then_some(letter));
        } else {
            push_folded(&mut word, letter);
        }
    }
    found
}

/// Adds a letter as a small one.
fn push_folded(word: &mut String, letter: char) {
    match letter {
        // The two have the same capital.
        'ς' => word.push('σ'),
        // Its capital is often written as two.
        'ß' | 'ẞ' => word.push_str("ss"),
        _ => word.extend(letter.to_lowercase().filter(|letter| !is_ignored(*letter))),
    }
}

/// Characters that belong to a word and say nothing: apostrophes, the marks for bold and italic, accents
/// that are characters of their own, soft hyphens and joiners.
fn is_ignored(letter: char) -> bool {
    matches!(
        letter,
        '\'' | '’' | 'ʼ' | '*' | '_' | '\u{300}'..='\u{36f}' | '\u{ad}' | '\u{200c}' | '\u{200d}'
    )
}

/// Letters of writings that put no space between words: Chinese, Japanese, Thai, Lao, Burmese, Khmer.
pub(super) fn is_unspaced(letter: char) -> bool {
    matches!(letter,
        '\u{e01}'..='\u{e4e}' | '\u{e81}'..='\u{ecd}' | '\u{1000}'..='\u{1049}'
        | '\u{1780}'..='\u{17d3}' | '\u{3005}'..='\u{3007}' | '\u{3041}'..='\u{3096}'
        | '\u{30a1}'..='\u{30fa}' | '\u{30fc}'..='\u{30fe}' | '\u{31f0}'..='\u{31ff}'
        | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}'
        | '\u{ff66}'..='\u{ff9f}' | '\u{20000}'..='\u{3fffd}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::ParaId;

    fn says(dictionary: &mut Dictionary, kind: ParaKind, text: &str) -> Saying {
        let id = ParaId::from_u128(1);
        let text = text.to_owned();
        dictionary.read(&Paragraph { id, kind, text })
    }

    fn are_the_same(kind: ParaKind, one: &str, other: &str) -> bool {
        let mut dictionary = Dictionary::default();
        let one = says(&mut dictionary, kind, one);
        one.same == says(&mut dictionary, kind, other).same && !one.is_empty()
    }

    fn alike(one: &str, other: &str) -> u32 {
        let mut dictionary = Dictionary::default();
        let one = says(&mut dictionary, ParaKind::Action, one);
        let other = says(&mut dictionary, ParaKind::Action, other);
        likeness(&one, &other, 0)
    }

    #[test]
    fn what_other_programs_change_does_not_count() {
        for other in [
            "don't LOOK at the café -- not now",
            "Don’t look\nat   the *café*, not _now_.",
            "Don’t look at the café—not now!",
            "Don’t look at the café [[check]] not now /* or later */",
        ] {
            let one = "Don’t look at the café, not now.";
            assert!(are_the_same(ParaKind::Action, one, other), "{other}");
        }
        assert!(!are_the_same(ParaKind::Action, "not now", "now not"));
        assert!(!are_the_same(ParaKind::Action, "not now", "notnow"));
    }

    #[test]
    fn a_heading_stays_the_same_with_a_number_a_color_or_a_note() {
        for other in [
            "INT. LIGHTHOUSE - NIGHT #12A#",
            "Int. Lighthouse - night [[COLOR RED]]",
            "INT. LIGHTHOUSE [[check]] - NIGHT #S.1-b# [[later]]",
        ] {
            let one = "INT. LIGHTHOUSE - NIGHT";
            assert!(are_the_same(ParaKind::SceneHeading, one, other), "{other}");
        }
        let same = |one, other| are_the_same(ParaKind::SceneHeading, one, other);
        assert!(!same("INT. ROOM 12 - DAY", "INT. ROOM 14 - DAY"));
        assert!(!same("INT. ROOM #1", "INT. ROOM #2"));
    }

    #[test]
    fn comic_numbers_do_not_count_and_say_how_deep_a_part_is() {
        let same = |one, other| are_the_same(ParaKind::SceneHeading, one, other);
        assert!(same("PAGE 4", "Page 5"));
        assert!(same("PAGES 2-3 - splash", "PAGES 4-5 - splash"));
        assert!(!same("PAGE 4", "PANEL 4"));
        assert!(!same("PAGE ONE", "PAGE TWO"));
        let mut dictionary = Dictionary::default();
        let mut depth = |text| says(&mut dictionary, ParaKind::SceneHeading, text).depth;
        assert_eq!(depth("PAGE 4"), Some(0));
        assert_eq!(depth("PANEL 1 - inset"), Some(1));
        assert_eq!(depth("INT. PANEL 1"), Some(0));
        assert_eq!(
            says(&mut dictionary, ParaKind::Action, "PAGE 4").depth,
            None
        );
    }

    #[test]
    fn the_name_of_a_speech_that_goes_on_is_the_same() {
        for other in ["MARA (CONT'D)", "MARA (cont’d)", "Mara (CONTINUED) "] {
            assert!(are_the_same(ParaKind::Character, "MARA", other), "{other}");
        }
        assert!(!are_the_same(ParaKind::Character, "MARA", "MARA (V.O.)"));
        assert_eq!(
            without_continued("MARA (CONT'D) (V.O.)"),
            "MARA (CONT'D) (V.O.)"
        );
    }

    #[test]
    fn every_alphabet_has_words() {
        assert!(are_the_same(ParaKind::Action, "ΗΛΙΑΣ", "Ηλιας"));
        assert!(are_the_same(ParaKind::Action, "STRASSE", "Straße"));
        assert!(are_the_same(ParaKind::Action, "窓の外は雨。", "窓の外は雨"));
        assert!(!are_the_same(
            ParaKind::Action,
            "窓の外は雨。",
            "窓の外は雪。"
        ));
        let mut dictionary = Dictionary::default();
        let mut size = |text| says(&mut dictionary, ParaKind::Action, text).size;
        assert_eq!(size("one two three"), 3 * ONE_WORD);
        assert_eq!(size("窓の外は雨"), 4);
        assert_eq!(size("雨"), 1);
        assert_eq!(size("ฉันรักคุณ"), 8);
        assert_eq!(size("창문에 달이 걸려 있다."), 4 * ONE_WORD);
        assert_eq!(size("сабака 3"), 2 * ONE_WORD);
        assert_eq!(size("..."), 0);
    }

    #[test]
    fn what_has_no_words_is_still_compared() {
        assert!(are_the_same(ParaKind::Dialogue, "...", "... "));
        assert!(!are_the_same(ParaKind::Dialogue, "...", "?!"));
        assert!(are_the_same(ParaKind::PageBreak, "", ""));
        assert!(are_the_same(ParaKind::Note, "check this", "Check this"));
        assert!(are_the_same(ParaKind::Action, "[[a b]]", "[[A B]]"));
        assert!(!are_the_same(ParaKind::Action, "[[a b]]", "[[a c]]"));
        let mut dictionary = Dictionary::default();
        assert!(says(&mut dictionary, ParaKind::Action, " \n").is_empty());
    }

    #[test]
    fn likeness_is_the_share_of_words_in_the_same_order() {
        assert_eq!(alike("one two three four", "one two three four"), 100);
        assert_eq!(alike("one two three four", "one two five four"), 75);
        assert_eq!(alike("one two three four", "four three two one"), 25);
        assert_eq!(alike("one two", "three four"), 0);
        assert_eq!(alike("one", "one two three"), 50);
        assert_eq!(alike("one", ""), 0);
        let long = |word: &str| "a b c ".repeat(300) + word;
        assert_eq!(alike(&long("d"), &long("e")), 99);
    }

    #[test]
    fn both_ways_to_count_common_words_agree() {
        // A small random row that repeats a few words, as speech does.
        let mut state = 7_u32;
        let mut word = |of: u32| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (state >> 16) % of
        };
        for (count, other, of) in [
            (1, 1, 2),
            (63, 70, 5),
            (64, 64, 3),
            (65, 10, 4),
            (200, 129, 40),
            (130, 300, 9),
        ] {
            let one: Vec<Word> = (0..count).map(|_| word(of)).collect();
            let other: Vec<Word> = (0..other).map(|_| word(of)).collect();
            let places = places_of(&one);
            assert_eq!(
                common_by_bits(&places, &other),
                common_by_table(&one, &other)
            );
            assert_eq!(common_by_bits(&places, &one), one.len());
        }
        assert_eq!(common_by_bits(&places_of(&[1; 100]), &[2; 100]), 0);
    }

    #[test]
    fn likeness_below_the_least_is_nothing() {
        let mut dictionary = Dictionary::default();
        let one = says(&mut dictionary, ParaKind::Action, "one two three four");
        let other = says(&mut dictionary, ParaKind::Action, "one two five four");
        assert_eq!(likeness(&one, &other, 75), 75);
        assert_eq!(likeness(&one, &other, 76), 0);
    }

    #[test]
    fn common_words_weigh_less() {
        let mut dictionary = Dictionary::default();
        let name = says(&mut dictionary, ParaKind::Character, "MARA");
        assert_eq!(dictionary.weight(&name), 100);
        for _ in 0..63 {
            says(&mut dictionary, ParaKind::Character, "MARA");
        }
        assert_eq!(dictionary.weight(&name), 50);
        let pairs = says(&mut dictionary, ParaKind::Action, "窓の外は雨");
        assert_eq!(dictionary.weight(&pairs), 200);
        let long = says(&mut dictionary, ParaKind::Action, &"x y ".repeat(50));
        assert_eq!(dictionary.weight(&long), 2_000);
        let empty = says(&mut dictionary, ParaKind::Action, "");
        assert_eq!(dictionary.weight(&empty), 0);
    }
}
