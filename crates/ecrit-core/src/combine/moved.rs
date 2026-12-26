// SPDX-License-Identifier: GPL-3.0-or-later
//! Words that a side has in another paragraph than the shared version. Somebody joined two paragraphs, cut
//! one out and put it in again behind another, or took out the end of one and the start of the next.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use super::likeness::{ONE_WORD, is_other_version, size_of, words};
use crate::paragraph::{ParaKind, Paragraph};

/// So many words in a row are the same ones wherever they stand, and so many where they stood before.
const ENOUGH_ANYWHERE: u32 = 4 * ONE_WORD;
const ENOUGH_NEAR: u32 = 2 * ONE_WORD;
/// How far apart two paragraphs are at most that are near each other.
const NEAR: usize = 24;
/// Two words that stand side by side in more places than this help nobody to find one.
const MOST_PLACES: usize = 16;
/// Two paragraphs with more pairs of words than this are not worth a table of all of them.
const MOST_PAIRS: usize = 1_000_000;

/// A few words in a row.
#[derive(Clone, Debug)]
pub(super) struct Moved {
    /// The row that they were in.
    pub from: usize,
    /// The row that they are in on this side.
    pub to: usize,
    /// Which word of the old paragraph the first of them was.
    start: usize,
    words: Vec<String>,
}

impl Moved {
    /// Which words of the old paragraph they are.
    pub fn place(&self) -> std::ops::Range<usize> {
        self.start..self.start + self.words.len()
    }

    pub fn has_some_of(&self, other: &Self) -> bool {
        let end = |moved: &Self| moved.start + moved.words.len();
        self.from == other.from && self.start < end(other) && other.start < end(self)
    }

    /// Whether two of them stand side by side in a text, or the only one does.
    pub fn are_in(&self, text: &str) -> bool {
        let text = spelled(text);
        let mut pairs = self.words.windows(self.words.len().clamp(1, 2));
        pairs.any(|pair| has_row(&text, pair))
    }

    /// Whether any of them is left where it was. `was` is the text that they are from, and `now` what became
    /// of it on the other side.
    pub fn are_left_in(&self, was: &str, now: &str) -> bool {
        let (was, now) = (spelled(was), spelled(now));
        let own = self.start..self.start + self.words.len();
        let is_left = left_of(&was, &now);
        is_left.get(own).is_some_and(|left| left.contains(&true))
    }

    /// Whether nothing else is left there, and all of them are in the text that they were put into.
    pub fn are_all_of(&self, was: &str, now: &str, there: &str) -> bool {
        let (was, now) = (spelled(was), spelled(now));
        let own = self.start..self.start + self.words.len();
        let is_left = left_of(&was, &now);
        let mut left = (0..was.len()).filter(|word| is_left[*word]);
        left.clone().count() == now.len()
            && left.all(|word| own.contains(&word))
            && has_row(&spelled(there), &self.words)
    }
}

/// Which words of a text another one still has in the same order.
fn left_of(was: &[String], now: &[String]) -> Vec<bool> {
    let mut is_left = vec![false; was.len()];
    let start = was.iter().zip(now).take_while(|(a, b)| a == b).count();
    let pairs = was[start..].iter().rev().zip(now[start..].iter().rev());
    let end = pairs.take_while(|(a, b)| a == b).count();
    is_left[..start].fill(true);
    is_left[was.len() - end..].fill(true);
    let (old, new) = (&was[start..was.len() - end], &now[start..now.len() - end]);
    if old.len().saturating_mul(new.len()) > MOST_PAIRS {
        return is_left;
    }
    // How many words the rest of both has in common, from each word of the one and of the other.
    let width = new.len() + 1;
    let mut common = vec![0u32; (old.len() + 1) * width];
    for a in (0..old.len()).rev() {
        for b in (0..new.len()).rev() {
            common[a * width + b] = if old[a] == new[b] {
                common[(a + 1) * width + b + 1] + 1
            } else {
                common[(a + 1) * width + b].max(common[a * width + b + 1])
            };
        }
    }
    let (mut a, mut b) = (0, 0);
    while a < old.len() && b < new.len() {
        if old[a] == new[b] {
            is_left[start + a] = true;
            (a, b) = (a + 1, b + 1);
        } else if common[(a + 1) * width + b] >= common[a * width + b + 1] {
            a += 1;
        } else {
            b += 1;
        }
    }
    is_left
}

pub(super) fn spelled(text: &str) -> Vec<String> {
    words(text).into_iter().map(|(word, _)| word).collect()
}

/// Whether a text has the words of another one side by side. Somebody who joins two of them may write a small
/// letter or a comma where they meet.
pub(super) fn has_words_of(text: &str, other: &str) -> bool {
    has_row(&spelled(text), &spelled(other))
}

fn has_row(words: &[String], row: &[String]) -> bool {
    words.windows(row.len().max(1)).any(|words| words == row)
}

/// How much some words say. See [`ONE_WORD`].
pub(super) fn size_of_all(spelled: &[String]) -> u32 {
    spelled.iter().map(|word| size_of(word)).sum()
}

/// How often some words stand side by side among others.
pub(super) fn times_in(words: &[String], row: &[String]) -> usize {
    let (mut at, mut times) = (0, 0);
    while !row.is_empty() && at + row.len() <= words.len() {
        let is_there = words[at..].starts_with(row);
        times += usize::from(is_there);
        at += if is_there { row.len() } else { 1 };
    }
    times
}

/// A paragraph of the shared version that lost words on a side.
struct Lost {
    line: usize,
    words: Vec<String>,
    is_left: Vec<bool>,
}

impl Lost {
    fn has_all_lost(&self, words: std::ops::Range<usize>) -> bool {
        !words.is_empty() && !self.is_left[words].contains(&true)
    }

    /// Which words of it are at the end of another paragraph or are all of it, even if they are few.
    /// `was` is what that one said before, and nothing if it is new, and `is_own` tells which words it has
    /// from there. `is_beside` is whether they stood side by side, or only with a name between them.
    fn at_an_end_of(
        &self,
        has: &[String],
        is_own: &[bool],
        was: &[String],
        place: Place,
        is_beside: bool,
    ) -> Option<(usize, usize)> {
        let (own, count) = (&self.words, self.words.len());
        let is_new_at_end = |size: usize| !is_own[has.len() - size..].contains(&true);
        let is_new_at_start = |size: usize| !is_own[..size].contains(&true);
        // A single word such as "Nothing." does not tell that it comes from a paragraph that stood somewhere else.
        let is_known = |size: usize| size > 1 || is_beside;
        // All of it.
        let is_joined = has.ends_with(own) && is_new_at_end(count)
            || has.starts_with(own) && is_new_at_start(count);
        if is_joined && self.has_all_lost(0..count) && is_known(count) {
            return Some((0, count));
        }
        // It was cut, and both pieces were changed.
        if was.is_empty() && is_known(has.len()) {
            let start = count.saturating_sub(has.len());
            if own.ends_with(has) && self.has_all_lost(start..count) {
                return Some((start, has.len()));
            }
            if own.starts_with(has) && self.has_all_lost(0..has.len()) {
                return Some((0, has.len()));
            }
        }
        // Everything from somewhere in the one to somewhere in the other was taken out, or all of one is
        // left and a few words of the other. A new paragraph beside one that lost its end has the first of
        // those words at its start, or the last one at its end.
        let same = |one: &mut dyn Iterator<Item = &String>,
                    other: &mut dyn Iterator<Item = &String>| {
            one.zip(other)
                .take_while(|(one, other)| one == other)
                .count()
        };
        let is_new = was.is_empty();
        let is_end = |left: usize| self.has_all_lost(left..count);
        let is_start = |left: usize| self.has_all_lost(0..count - left);
        let above = self.is_left.iter().take_while(|left| **left).count();
        let below = self.is_left.iter().rev().take_while(|left| **left).count();
        let (start, size) = match place {
            Place::Above if is_new && is_end(above) && has.first() == Some(&own[above]) => {
                (above, 1)
            }
            Place::Above if is_new && is_end(above) && has.last() == own.last() => (count - 1, 1),
            Place::Below if is_new && is_start(below) && has.first() == own.first() => (0, 1),
            Place::Below
                if is_new && is_start(below) && has.last() == Some(&own[count - below - 1]) =>
            {
                (count - below - 1, 1)
            }
            _ if is_new => return None,
            Place::Below if is_new_at_end(1) && has.last() == own.last() => (count - 1, 1),
            Place::Above if is_new_at_start(1) && has.first() == own.first() => (0, 1),
            Place::Below if has.starts_with(was) => {
                (0, same(&mut has[was.len()..].iter(), &mut own.iter()))
            }
            Place::Above if has.ends_with(was) => {
                let added = &has[..has.len() - was.len()];
                let size = same(&mut added.iter().rev(), &mut own.iter().rev());
                (count - size, size)
            }
            _ => return None,
        };
        self.has_all_lost(start..start + size)
            .then_some((start, size))
    }
}

/// Whether only paragraphs that are gone stood between two in the shared version, and on which side the
/// other one was. For a new paragraph, whether the other one is directly above or below it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Above,
    Below,
    Apart,
}

/// `line_of` tells for every row of the side which one it was.
pub(super) fn find(old: &[Paragraph], side: &[Paragraph], line_of: &[Option<usize>]) -> Vec<Moved> {
    let mut now: Vec<Option<usize>> = vec![None; old.len()];
    for (row, line) in line_of.iter().enumerate() {
        if let Some(line) = line {
            now[*line] = Some(row);
        }
    }
    let is_changed = |line: &usize| now[*line].is_none_or(|row| side[row].text != old[*line].text);
    // A name goes with what is said under it. And if a line is here under another number, all of it was put
    // somewhere else, or there are several like it.
    let new = side.iter().zip(line_of);
    let new = new.filter(|(para, line)| line.is_none_or(|line| old[line].text != para.text));
    let new: HashSet<Vec<String>> = new.map(|(para, _)| spelled(&para.text)).collect();
    let lost = (0..old.len()).filter(is_changed);
    let lost = lost.filter(|line| old[*line].kind != ParaKind::Character);
    // Only words that are not in their line any more. Others were copied, or they are common.
    let lost = lost.map(|line| {
        let words = spelled(&old[line].text);
        let is_left = now[line].map(|row| left_of(&words, &spelled(&side[row].text)));
        let is_left = is_left.unwrap_or_else(|| vec![false; words.len()]);
        Lost {
            line,
            words,
            is_left,
        }
    });
    let is_here = |lost: &Lost| !lost.is_left.contains(&true) && new.contains(&lost.words);
    let lost = lost.filter(|lost| lost.is_left.contains(&false) && !is_here(lost));
    let lost: Vec<Lost> = lost.collect();
    let mut places: HashMap<[&str; 2], Vec<(usize, usize)>> = HashMap::new();
    for (n, lost) in lost.iter().enumerate() {
        for (at, pair) in lost.words.windows(2).enumerate() {
            if lost.has_all_lost(at..at + 2) {
                let pair = [pair[0].as_str(), pair[1].as_str()];
                places.entry(pair).or_default().push((n, at));
            }
        }
    }
    // Whoever speaks in the script already has the name from there, and not from a line that tells of him.
    let name_of = |para: &Paragraph| spelled(para.text.split('(').next().unwrap_or_default());
    let names = old.iter().filter(|para| para.kind == ParaKind::Character);
    let names: HashSet<Vec<String>> = names.map(name_of).collect();
    let mut found: Vec<Moved> = vec![];
    let mut above = 0;
    for (row, para) in side.iter().enumerate() {
        let own = line_of[row];
        above = own.unwrap_or(above);
        let was = own.map(|line| &old[line]);
        let is_name = para.kind == ParaKind::Character && names.contains(&name_of(para));
        if was.is_some_and(|was| was.text == para.text) || is_other_version(para) || is_name {
            continue;
        }
        let was = was.map_or_else(Vec::new, |was| spelled(&was.text));
        let sized = words(&para.text);
        let has: Vec<String> = sized.iter().map(|(word, _)| word.clone()).collect();
        let is_own = left_of(&has, &was);
        let first = found.len();
        let mut at = 0;
        while at + 1 < has.len() {
            let there = places.get(&[has[at].as_str(), has[at + 1].as_str()]);
            let there = there.filter(|there| there.len() <= MOST_PLACES);
            let there = there.into_iter().flatten().filter_map(|(n, start)| {
                let lost = &lost[*n];
                let gone = lost.words[*start..].iter().zip(&lost.is_left[*start..]);
                let gone = gone.take_while(|(_, is_left)| !**is_left);
                let same = gone.zip(&has[at..]);
                let count = same.take_while(|((one, _), other)| one == other).count();
                let far = Reverse(lost.line.abs_diff(above));
                let ends = [*start == 0, start + count == lost.words.len()];
                (Some(lost.line) != own).then_some((count, far, ends, lost.line, *start))
            });
            let Some((count, Reverse(far), ends, line, start)) = there.max() else {
                at += 1;
                continue;
            };
            let size: u32 = sized[at..at + count].iter().map(|(_, size)| size).sum();
            let row_of_words = &has[at..at + count];
            // Two words such as "in the" from the middle of a paragraph are nearly everywhere. Where one was
            // cut or joined, they are at an end of it, and at an end of the other one or beside what that said
            // before.
            let is_whole = ends == [true, true] || count == has.len();
            let is_at_end = at == 0 || at + count == has.len();
            let is_beside = is_at_end || is_own[at - 1] || is_own[at + count];
            let is_part = ends.contains(&true) && is_beside && far <= NEAR;
            let is_enough = size >= ENOUGH_ANYWHERE || size >= ENOUGH_NEAR && (is_whole || is_part);
            if is_enough && !has_row(&was, row_of_words) {
                found.push(Moved {
                    from: line,
                    to: row,
                    start,
                    words: row_of_words.to_vec(),
                });
                at += count;
            } else {
                at += 1;
            }
        }
        // At the ends of a paragraph, fewer words are enough.
        if has.is_empty() {
            continue;
        }
        let near = lost.partition_point(|lost| lost.line + NEAR < above);
        let near = lost[near..]
            .iter()
            .take_while(|lost| lost.line <= above + NEAR);
        // Of all that was taken out below it, the last paragraph, and above it the first.
        let is_gone = |line: &usize| now[*line].is_none();
        let ends = own.into_iter().flat_map(|own| {
            let below = (own + 1..old.len()).take_while(is_gone).last();
            [(0..own).rev().take_while(is_gone).last(), below]
        });
        let ends = ends.flatten().filter(|line| line.abs_diff(above) > NEAR);
        let ends = ends.filter_map(|line| lost.binary_search_by_key(&line, |lost| lost.line).ok());
        let both = near.chain(ends.map(|n| &lost[n]));
        for lost in both.filter(|lost| Some(lost.line) != own) {
            let is_gone_between = |from: usize, to: usize| (from..to).all(|line| is_gone(&line));
            let place = match own {
                Some(own) if own < lost.line && is_gone_between(own + 1, lost.line + 1) => {
                    Place::Below
                }
                Some(own) if lost.line < own && is_gone_between(lost.line, own) => Place::Above,
                None if now[lost.line].is_some_and(|there| there + 1 == row) => Place::Above,
                None if now[lost.line] == Some(row + 1) => Place::Below,
                _ => Place::Apart,
            };
            // A name may be left between the two.
            let is_beside = |own: usize| {
                let between = own.min(lost.line) + 1..own.max(lost.line);
                let is_name = |line: usize| old[line].kind == ParaKind::Character;
                between
                    .into_iter()
                    .all(|line| is_gone(&line) || is_name(line))
            };
            let is_beside = place != Place::Apart || own.is_some_and(is_beside);
            let is_known = found[first..].iter().any(|moved| moved.from == lost.line);
            if let Some((start, size)) = lost
                .at_an_end_of(&has, &is_own, &was, place, is_beside)
                .filter(|_| !is_known)
            {
                found.push(Moved {
                    from: lost.line,
                    to: row,
                    start,
                    words: lost.words[start..start + size].to_vec(),
                });
            }
        }
    }
    without_shorter(found)
}

/// Words can have gone to one place only. Where several paragraphs have some of the same, it is the one with
/// the longest row of them.
fn without_shorter(mut found: Vec<Moved>) -> Vec<Moved> {
    found.sort_by_key(|moved| Reverse(moved.words.len()));
    let mut taken: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    found.retain(|moved| {
        let (start, end) = (moved.start, moved.start + moved.words.len());
        let taken = taken.entry(moved.from).or_default();
        let is_taken = taken
            .iter()
            .any(|(from, to)| *from < end && start < *to && to - from > end - start);
        if !is_taken {
            taken.push((start, end));
        }
        !is_taken
    });
    found
}
