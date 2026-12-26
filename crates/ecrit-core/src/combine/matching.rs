// SPDX-License-Identifier: GPL-3.0-or-later
//! Finds out which paragraph of a new file is which paragraph of the script that is known.
//!
//! In a script names, headings and short lines repeat all the time, so equal words alone say little. The
//! rules are applied in this order:
//!
//! 1. Runs of equal paragraphs that stand only once in each script are the same, the weightiest first.
//! 2. What stands between the same neighbors is paired in order, if enough of the words are the same.
//! 3. A long line that was moved and changed is recognized by its words, if no other comes close.
//! 4. Two neighbors that make up one paragraph are its pieces, and the other way round. The first one
//!    keeps the ID, as in the document.
//! 5. A name goes with its speech, and a heading with its scene.
//! 6. A short line needs the same neighbor or the same scene.
//! 7. A word that was replaced throughout is a new name, and counts as the same word. Then all of this is
//!    done again.
//!
//! Where two paragraphs are equally good, none of them is taken, or the one that keeps the order. A wrong
//! match gives one scene the notes and the history of another, and is worse than a missed one.

use std::borrow::Borrow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet};
use std::ops::Range;

use super::likeness::{Dictionary, ONE_WORD, Saying, Strictness, Word, common_in_order, likeness};
use super::script::{DEPTHS, Script};
use super::{Stop, Stopped};
use crate::paragraph::{ParaKind, Paragraph};

// The numbers were found with thousands of edits to real scripts, where the right answer was known. See
// `openspec/research/2026-12-24-outside-changes.md`.

/// Weights are in hundredths of an uncommon word. See [`Dictionary::weight`].
/// Where a run keeps the order of its neighbors, a word and a half is enough.
const ENOUGH_IN_ORDER: u32 = 150;
/// A heading with a line under it is a scene, and may be a short one.
const ENOUGH_FOR_A_SCENE: u32 = 200;
/// Six uncommon words do not come together twice by accident.
const ENOUGH_ELSEWHERE: u32 = 600;

/// In percent, how many words a changed paragraph shares at least with what it was.
const LEAST_ALIKE: u32 = 40;
/// Lines under eight words, and under five. "I don't know." and "I know." are half the same.
const LEAST_ALIKE_IN_SHORT_LINES: [(u32, u32); 2] = [(5 * ONE_WORD, 60), (8 * ONE_WORD, 50)];
/// Something that became a different kind of paragraph has to be nearly the same.
const LEAST_ALIKE_IN_OTHER_KINDS: u32 = 75;

/// A line that was moved and changed has at least six words, shares 60%, and is 15% ahead of the next.
const LEAST_WORDS_ELSEWHERE: u32 = 6 * ONE_WORD;
const LEAST_ALIKE_ELSEWHERE: u32 = 60;
const LEAST_AHEAD: u32 = 15;
/// A word in more paragraphs than this helps nobody to find one.
const MOST_PLACES: u32 = 24;

/// Two pieces have to make up the whole by this much, and each has to have this much of its own from it.
const LEAST_ALIKE_AS_PIECES: u32 = 86;
const LEAST_OF_A_PIECE: usize = 60;
/// How far apart two pieces may stand. Somebody who cuts a speech in two puts a line and a name between.
const MOST_BETWEEN_PIECES: usize = 6;

/// Lines with fewer words say nothing about the scene they stand in, and are nothing without it.
const SHORT_LINE: u32 = 4 * ONE_WORD;
/// A scene with this many words says something.
const SAYS_SOMETHING: u32 = 6 * ONE_WORD;

/// A name that was replaced fewer times may have been changed by hand.
const LEAST_REPLACED: u32 = 3;

/// A gap with more pairs than this is not worth a table of all of them.
const MOST_PAIRS: usize = 250_000;
/// It is cut into pieces of this length, and only equal paragraphs are paired in those.
const PIECE_OF_A_LARGE_GAP: usize = 400;

/// Which paragraph is which.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Matches {
    /// For every new paragraph, the old one it is.
    pub pairs: Vec<Option<usize>>,
    /// The later pieces of old paragraphs that were split: the new paragraph, and the old one.
    pub splits: Vec<(usize, usize)>,
    /// The old paragraphs that were joined to the one before them: the old one, and the new one that has
    /// its words at the end.
    pub joins: Vec<(usize, usize)>,
    /// How many percent of the new words stand in paragraphs that were recognized. For drafts of one script
    /// it was 58 or more, for two episodes of a series 24, and for unrelated scripts 1.
    pub recognized: u32,
}

impl Matches {
    /// Every paragraph is the one in the same row.
    pub(super) fn of_the_same(count: usize) -> Self {
        Self {
            pairs: (0..count).map(Some).collect(),
            recognized: 100,
            ..Self::default()
        }
    }
}

/// Two scripts and what is known so far.
pub(super) struct Pairing<'a> {
    old: Script,
    new: Script,
    dictionary: Dictionary,
    to_new: Vec<Option<usize>>,
    to_old: Vec<Option<usize>>,
    /// The new paragraphs whose old one was known from the start. No rule changes those.
    given: Vec<bool>,
    some_are_given: bool,
    ids_are_known: bool,
    /// Headings that turned out to stand over different scenes, however alike they are.
    parted: BTreeSet<(usize, usize)>,
    /// Gaps in which nothing was found: where each starts and ends in the old and in the new script.
    unlike: BTreeSet<[usize; 4]>,
    /// What the names over speeches say in the old and in the new script.
    names: [HashSet<u32>; 2],
    split_from: Vec<Option<usize>>,
    joined_to: Vec<Option<usize>>,
    /// In percent, the least that any changed paragraph has to share.
    least_alike: u32,
    stop: Stop<'a>,
}

/// Finds the pairs. `given` are those that are known, as places in the old and in the new script.
pub(super) fn find(
    old: &[impl Borrow<Paragraph>],
    new: &[impl Borrow<Paragraph>],
    given: &[(usize, usize)],
    how: Strictness,
    stop: Stop<'_>,
) -> Result<Matches, Stopped> {
    if given.len() == old.len() && given.len() == new.len() {
        // Nothing came or went, so nothing was cut or joined.
        let mut pairs = vec![None; new.len()];
        given.iter().for_each(|(old, new)| pairs[*new] = Some(*old));
        return Ok(Matches {
            pairs,
            recognized: 100,
            ..Matches::default()
        });
    }
    let mut pairing = Pairing::new(old, new, how, stop);
    pairing.start_with(given);
    pairing.apply_rules()?;
    if pairing.count_new_names_as_the_old_ones() {
        pairing.start_with(given);
        pairing.apply_rules()?;
    }
    Ok(pairing.finish())
}

impl<'a> Pairing<'a> {
    fn new(
        old: &[impl Borrow<Paragraph>],
        new: &[impl Borrow<Paragraph>],
        how: Strictness,
        stop: Stop<'a>,
    ) -> Self {
        let mut dictionary = Dictionary::default();
        let old = Script::read(old.iter().map(Borrow::borrow), &mut dictionary);
        let new = Script::read(new.iter().map(Borrow::borrow), &mut dictionary);
        Self {
            to_new: vec![None; old.len()],
            to_old: vec![None; new.len()],
            given: vec![false; new.len()],
            some_are_given: false,
            ids_are_known: matches!(how, Strictness::WithIds | Strictness::OnlyEqual),
            parted: BTreeSet::new(),
            unlike: BTreeSet::new(),
            names: [HashSet::new(), HashSet::new()],
            split_from: vec![None; new.len()],
            joined_to: vec![None; old.len()],
            least_alike: match how {
                Strictness::Usual => LEAST_ALIKE,
                Strictness::Strict | Strictness::WithIds => LEAST_ALIKE_ELSEWHERE,
                Strictness::OnlyEqual => 100,
            },
            old,
            new,
            dictionary,
            stop,
        }
    }

    fn start_with(&mut self, given: &[(usize, usize)]) {
        self.to_new.fill(None);
        self.to_old.fill(None);
        self.parted.clear();
        self.unlike.clear();
        self.some_are_given = !given.is_empty();
        for (old, new) in given {
            self.pair(*old, *new);
            self.given[*new] = true;
        }
    }

    fn apply_rules(&mut self) -> Result<(), Stopped> {
        self.names = [&self.old, &self.new].map(|script| {
            let names = script.says.iter().filter(|says| says.is_name());
            names.map(|name| name.same).collect()
        });
        self.pair_runs_that_stand_once()?;
        self.pair_gaps()?;
        self.pair_lines_that_moved_and_changed()?;
        self.pair_gaps()?;
        self.find_pieces();
        self.take_the_first_of_two_equal_scenes();
        self.let_names_follow_their_speech();
        for depth in 0..DEPTHS {
            self.let_headings_follow_their_scene(depth);
        }
        self.pair_gaps()?;
        // A heading that was parted from one scene may have met another with the same heading.
        for depth in 0..DEPTHS {
            self.let_headings_follow_their_scene(depth);
        }
        self.drop_names_without_their_lines();
        self.drop_short_lines_out_of_place();
        self.drop_names_without_their_lines();
        self.find_pieces();
        Ok(())
    }

    fn finish(self) -> Matches {
        let sizes = self.new.says.iter().map(|says| u64::from(says.size));
        let is_known = self
            .to_old
            .iter()
            .zip(&self.split_from)
            .map(|(old, from)| old.is_some() || from.is_some());
        let (all, known) = sizes
            .zip(is_known)
            .fold((0, 0), |(all, known), (size, is)| {
                (all + size, known + if is { size } else { 0 })
            });
        let listed = |places: &[Option<usize>]| {
            let places = places.iter().enumerate();
            places.filter_map(|(n, to)| to.map(|to| (n, to))).collect()
        };
        Matches {
            splits: listed(&self.split_from),
            joins: listed(&self.joined_to),
            pairs: self.to_old,
            recognized: (100 * known).checked_div(all).unwrap_or(100) as u32,
        }
    }

    fn pair(&mut self, old: usize, new: usize) {
        if self.to_new[old].is_none() && self.to_old[new].is_none() {
            self.to_new[old] = Some(new);
            self.to_old[new] = Some(old);
        }
    }

    /// Forgets which old paragraph this is, unless that was known from the start.
    fn unpair(&mut self, new: usize) {
        if self.given[new] {
            return;
        }
        if let Some(old) = self.to_old[new].take() {
            self.to_new[old] = None;
        }
    }

    fn are_free(&self, old: usize, new: usize) -> bool {
        self.to_new[old].is_none() && self.to_old[new].is_none()
    }

    // ---- Rule 1

    fn pair_runs_that_stand_once(&mut self) -> Result<(), Stopped> {
        let weight = |pairing: &Self, new: Range<usize>| -> u32 {
            let says = pairing.new.says[new].iter();
            let says = says.filter(|says| !says.is_only_a_number());
            says.map(|says| pairing.dictionary.weight(says) + 20).sum()
        };
        // The weightiest run first. Of two that weigh the same, the one that comes first in the new script.
        let mut waiting: BinaryHeap<(u32, Reverse<usize>, Reverse<usize>, usize)> = self
            .runs_that_stand_once()
            .into_iter()
            .map(|(old, new, count)| {
                let weight = weight(self, new..new + count);
                (weight, Reverse(new), Reverse(old), count)
            })
            .collect();
        // Where the runs taken so far start.
        let given = self.to_new.iter().enumerate();
        let given = given.filter_map(|(old, new)| new.map(|new| (old, new)));
        let mut taken: BTreeMap<usize, usize> = given.collect();
        while let Some((sure, Reverse(new), Reverse(old), count)) = waiting.pop() {
            self.stop.check()?;
            let is_free = |n: &usize| self.are_free(old + n, new + n);
            if (0..count).all(|n| is_free(&n)) {
                let above = taken.range(..old).next_back();
                let below = taken.range(old..).next();
                let keeps_order = above.is_none_or(|(_, above)| *above < new)
                    && below.is_none_or(|(_, below)| *below > new);
                let enough = if keeps_order {
                    ENOUGH_IN_ORDER
                } else if self.starts_a_scene(new..new + count) {
                    ENOUGH_FOR_A_SCENE
                } else {
                    ENOUGH_ELSEWHERE
                };
                if sure >= enough {
                    (0..count).for_each(|n| self.pair(old + n, new + n));
                    taken.insert(old, new);
                }
                continue;
            }
            // Part of it was taken by a weightier run. What is left waits again.
            let mut n = 0;
            while n < count {
                let start = n + (n..count).take_while(|n| !is_free(n)).count();
                n = start + (start..count).take_while(is_free).count();
                if n > start {
                    let weight = weight(self, new + start..new + n);
                    waiting.push((
                        weight,
                        Reverse(new + start),
                        Reverse(old + start),
                        n - start,
                    ));
                }
            }
        }
        Ok(())
    }

    /// Whether there is a heading among these with something under it.
    fn starts_a_scene(&self, new: Range<usize>) -> bool {
        self.new.says[new]
            .windows(2)
            .any(|pair| pair[0].depth.is_some() && pair[1].depth.is_none() && !pair[1].is_empty())
    }

    /// Every run of equal paragraphs that holds one, or two or three in a row, that stand once in each
    /// script: where it starts in the old and in the new one, and how long it is.
    fn runs_that_stand_once(&self) -> Vec<(usize, usize, usize)> {
        let same = |script: &Script, at: usize| script.says.get(at).map_or(0, |says| says.same);
        let mut seeds: Vec<(usize, usize)> = vec![];
        for length in 1..=3 {
            let rows = |script: &'_ Script, is_new: bool| -> Vec<([u32; 3], bool, usize)> {
                let starts = 0..(script.len() + 1).saturating_sub(length);
                let row = |at: usize| {
                    let row = [0, 1, 2].map(|n| if n < length { same(script, at + n) } else { 0 });
                    (row, is_new, at)
                };
                starts.map(row).collect()
            };
            let mut all = rows(&self.old, false);
            all.extend(rows(&self.new, true));
            all.sort_unstable();
            let alone = all.chunk_by(|one, other| one.0 == other.0);
            seeds.extend(alone.filter_map(|found| match found {
                [(row, false, old), (_, true, new)] if *row != [0; 3] => Some((*old, *new)),
                _ => None,
            }));
        }
        // Along each diagonal, so that a run is found only once.
        seeds.sort_unstable_by_key(|(old, new)| (*new as i64 - *old as i64, *new));
        let mut runs: Vec<(usize, usize, usize)> = vec![];
        for (old, new) in seeds {
            let is_in = |(first_old, first_new, count): &(usize, usize, usize)| {
                new + first_old == old + first_new && new < first_new + count
            };
            if runs.last().is_some_and(is_in) {
                continue;
            }
            let are_same = |old: usize, new: usize| {
                let says = self.old.says.get(old).zip(self.new.says.get(new));
                says.is_some_and(|(old, new)| old.same == new.same)
            };
            let above = (1..=old.min(new)).take_while(|n| are_same(old - n, new - n));
            let above = above.count();
            let below = (0..).take_while(|n| are_same(old + n, new + n)).count();
            runs.push((old - above, new - above, above + below));
        }
        runs
    }

    // ---- Rule 2

    /// Goes through everything in the new script that is not known yet, and compares it with what stands
    /// at the same place in the old one.
    fn pair_gaps(&mut self) -> Result<(), Stopped> {
        let mut at = 0;
        while at < self.new.len() {
            if self.to_old[at].is_some() {
                at += 1;
                continue;
            }
            self.stop.check()?;
            let is_free = |to: &&Option<usize>| to.is_none();
            let start = at;
            at += self.to_old[start..].iter().take_while(is_free).count();
            let old_above = match start {
                0 => Some(0),
                _ => self.to_old[start - 1].map(|old| old + 1),
            };
            if let Some(from) = old_above {
                let count = self.to_new[from..].iter().take_while(is_free).count();
                self.pair_in_order(from..from + count, start..at)?;
            }
            // What is left may belong to what stands above the paragraph that follows.
            let old_below = match self.to_old.get(at) {
                None => Some(self.old.len()),
                Some(old) => *old,
            };
            if let Some(to) = old_below {
                let left = self.to_old[start..at]
                    .iter()
                    .rev()
                    .take_while(is_free)
                    .count();
                let count = self.to_new[..to].iter().rev().take_while(is_free).count();
                self.pair_in_order(to - count..to, at - left..at)?;
            }
        }
        Ok(())
    }

    /// Finds the best way to pair two stretches without changing the order.
    fn pair_in_order(
        &mut self,
        mut old: Range<usize>,
        mut new: Range<usize>,
    ) -> Result<(), Stopped> {
        if old.len().saturating_mul(new.len()) > MOST_PAIRS {
            let are_same =
                |old: usize, new: usize| self.old.says[old].same == self.new.says[new].same;
            let shorter = old.len().min(new.len());
            let start = (0..shorter).take_while(|n| are_same(old.start + n, new.start + n));
            let start = start.count();
            let end = (1..=shorter - start).take_while(|n| are_same(old.end - n, new.end - n));
            let end = end.count();
            for n in 0..start {
                self.pair(old.start + n, new.start + n);
            }
            for n in 1..=end {
                self.pair(old.end - n, new.end - n);
            }
            (old.start, old.end) = (old.start + start, old.end - end);
            (new.start, new.end) = (new.start + start, new.end - end);
        }
        if old.is_empty() || new.is_empty() {
            return Ok(());
        }
        if old.len().saturating_mul(new.len()) <= MOST_PAIRS {
            // Where nothing was alike before, nothing is now.
            let gap = [old.start, old.end, new.start, new.end];
            if self.unlike.contains(&gap) {
                return Ok(());
            }
            let rows = new.clone();
            self.pair_by_table(old, new, false)?;
            if self.to_old[rows].iter().all(Option::is_none) {
                self.unlike.insert(gap);
            }
            return Ok(());
        }
        let pieces = old.len().max(new.len()).div_ceil(PIECE_OF_A_LARGE_GAP);
        let piece = |range: &Range<usize>, n: usize| {
            let start = |n: usize| range.start + range.len() * n / pieces;
            start(n)..start(n + 1)
        };
        for n in 0..pieces {
            self.pair_by_table(piece(&old, n), piece(&new, n), true)?;
        }
        Ok(())
    }

    fn pair_by_table(
        &mut self,
        old: Range<usize>,
        new: Range<usize>,
        only_equal: bool,
    ) -> Result<(), Stopped> {
        /// Keeps neighbors together where everything else is equal.
        const FOR_NEIGHBORS: i32 = 150;
        const NO_PAIR: i32 = i32::MIN / 2;
        let width = new.len() + 1;
        // The best sum up to a place, and the best one that ends with a pair there.
        let mut best = vec![0; width * (old.len() + 1)];
        let mut paired = vec![NO_PAIR; best.len()];
        for (row, old) in old.clone().enumerate() {
            self.stop.check()?;
            for (column, new) in new.clone().enumerate() {
                let (above, here) = (row * width + column, (row + 1) * width + column + 1);
                let is_parted = !self.parted.is_empty() && self.parted.contains(&(old, new));
                let (old, new) = (&self.old.says[old], &self.new.says[new]);
                let gain = if !is_parted && (!only_equal || old.same == new.same) {
                    self.gain(old, new)
                } else {
                    0
                };
                if gain > 0 {
                    paired[here] = gain + best[above].max(paired[above] + FOR_NEIGHBORS);
                }
                best[here] = best[here - width].max(best[here - 1]).max(paired[here]);
            }
        }
        let (mut row, mut column) = (old.len(), new.len());
        let mut goes_on = false;
        while row > 0 && column > 0 {
            let here = row * width + column;
            if goes_on || paired[here] == best[here] && paired[here] > 0 {
                self.pair(old.start + row - 1, new.start + column - 1);
                let above = here - width - 1;
                goes_on = paired[above] + FOR_NEIGHBORS > best[above];
                (row, column) = (row - 1, column - 1);
            } else if best[here] == best[here - width] {
                row -= 1;
            } else {
                column -= 1;
            }
        }
        Ok(())
    }

    /// How good it is to take two paragraphs for the same one. 0 if they are not.
    fn gain(&self, old: &Saying, new: &Saying) -> i32 {
        let size = |says: &Saying| (says.size.min(12 * ONE_WORD) * 1_000 / (12 * ONE_WORD)) as i32;
        // A panel with a new ID is another one, unless it has the lines of the old one.
        if self.ids_are_known && (old.is_only_a_number() || new.is_only_a_number()) {
            return 0;
        }
        if old.same == new.same {
            return match (old.is_empty(), old.kind == new.kind) {
                (true, _) => 50,
                (_, true) => 450 + size(new),
                (_, false) => 350 + size(new),
            };
        }
        // Another name alone does not tell whether it is the same line. The speech decides that.
        if old.is_empty() || new.is_empty() || old.is_name() || new.is_name() {
            return 0;
        }
        let alike = likeness(old, new, self.least_alike_of(old, new)) as i32;
        alike * (300 + size(old).max(size(new))) / 100
    }

    fn least_alike_of(&self, old: &Saying, new: &Saying) -> u32 {
        if old.kind != new.kind {
            return LEAST_ALIKE_IN_OTHER_KINDS.max(self.least_alike);
        }
        let shorter = old.size.min(new.size);
        let for_short = LEAST_ALIKE_IN_SHORT_LINES.iter();
        let least = for_short.clone().find(|(size, _)| shorter < *size);
        least
            .map_or(LEAST_ALIKE, |(_, least)| *least)
            .max(self.least_alike)
    }

    // ---- Rule 3

    fn pair_lines_that_moved_and_changed(&mut self) -> Result<(), Stopped> {
        let is_long = |says: &Saying| says.size >= LEAST_WORDS_ELSEWHERE && !says.is_name();
        let least_alike = LEAST_ALIKE_ELSEWHERE.max(self.least_alike);
        let mut lines_with: HashMap<Word, Vec<usize>> = HashMap::new();
        for (n, says) in self.old.says.iter().enumerate() {
            if self.to_new[n].is_none() && is_long(says) {
                for word in self.telling_words(says) {
                    lines_with.entry(word).or_default().push(n);
                }
            }
        }
        let mut found = vec![];
        for (n, says) in self.new.says.iter().enumerate() {
            if self.to_old[n].is_some() || !is_long(says) || lines_with.is_empty() {
                continue;
            }
            self.stop.check()?;
            let words = self.telling_words(says);
            let lines = words.iter().filter_map(|word| lines_with.get(word));
            let lines: BTreeSet<usize> = lines.flatten().copied().collect();
            let alike = lines.into_iter().map(|old| {
                let least = LEAST_ALIKE_ELSEWHERE - LEAST_AHEAD;
                (likeness(&self.old.says[old], says, least), Reverse(old))
            });
            let mut alike: Vec<_> = alike.collect();
            alike.sort_unstable_by(|one, other| other.cmp(one));
            let next = alike.get(1).map_or(0, |(alike, _)| *alike);
            if let Some((best, Reverse(old))) = alike.first()
                && *best >= least_alike.max(next + LEAST_AHEAD)
            {
                found.push((Reverse(*best), *old, n));
            }
        }
        found.sort_unstable();
        for (_, old, new) in found {
            self.pair(old, new);
        }
        Ok(())
    }

    /// The words of a paragraph that stand in only a few others, each once.
    fn telling_words(&self, says: &Saying) -> BTreeSet<Word> {
        let words = says.words.iter().copied();
        words
            .filter(|word| self.dictionary.found_in(*word) <= MOST_PLACES)
            .collect()
    }

    // ---- Rule 4

    fn find_pieces(&mut self) {
        self.split_from.fill(None);
        self.joined_to.fill(None);
        // A single word such as "Nothing." is a piece only of what it stood beside.
        let may_be_piece = |says: &[Saying], matched: &[Option<usize>], piece: usize, at: usize| {
            let mut between = piece.min(at) + 1..piece.max(at);
            says[piece].words.len() > 1
                || between.all(|line| matched[line].is_none() || says[line].is_name())
        };
        for new in 0..self.new.len() {
            let Some(old) = self.to_old[new] else {
                continue;
            };
            let (whole, piece) = (&self.old.says[old], &self.new.says[new]);
            if whole.same == piece.same || piece.is_empty() {
                continue;
            }
            if whole.words.len() > piece.words.len() {
                let is_piece = |n: &usize| {
                    self.to_old[*n].is_none()
                        && self.split_from[*n].is_none()
                        && may_be_piece(&self.new.says, &self.to_old, *n, new)
                        && are_pieces(whole, &self.new.says, new, *n)
                };
                if let Some(other) = nearby(new, self.new.len()).find(is_piece) {
                    let (first, second) = (new.min(other), new.max(other));
                    if first != new && !self.given[new] {
                        self.unpair(new);
                        self.pair(old, first);
                    }
                    let later = if self.to_old[first] == Some(old) {
                        second
                    } else {
                        first
                    };
                    self.split_from[later] = Some(old);
                }
            } else {
                let is_piece = |n: &usize| {
                    self.to_new[*n].is_none()
                        && self.joined_to[*n].is_none()
                        && may_be_piece(&self.old.says, &self.to_new, *n, old)
                        && are_pieces(piece, &self.old.says, old, *n)
                };
                if let Some(other) = nearby(old, self.old.len()).find(is_piece) {
                    let (first, second) = (old.min(other), old.max(other));
                    if first != old && !self.given[new] {
                        self.unpair(new);
                        self.pair(first, new);
                    }
                    let later = if self.to_old[new] == Some(first) {
                        second
                    } else {
                        first
                    };
                    self.joined_to[later] = Some(new);
                }
            }
        }
    }

    /// Of two equal scenes, one right below the other, the first is the one that was there before.
    fn take_the_first_of_two_equal_scenes(&mut self) {
        let headings = (0..self.new.len()).filter(|n| self.new.says[*n].depth.is_some());
        let scenes: Vec<_> = headings.map(|heading| self.new.part(heading)).collect();
        for pair in scenes.windows(2).rev() {
            let (copy, scene) = (pair[0].clone(), pair[1].clone());
            let is_copy = copy.len() == scene.len()
                && copy.end == scene.start
                && copy.clone().all(|n| self.to_old[n].is_none())
                && copy.clone().zip(scene.clone()).all(|(one, other)| {
                    self.new.says[one].same == self.new.says[other].same && !self.given[other]
                });
            if is_copy {
                for (one, other) in copy.zip(scene) {
                    if let Some(old) = self.to_old[other] {
                        self.unpair(other);
                        self.pair(old, one);
                    }
                }
            }
        }
    }

    // ---- Rule 5

    fn let_names_follow_their_speech(&mut self) {
        // How many words the speech under a new name shares with the speech under an old one.
        let mut shared: BTreeMap<(usize, usize), u32> = BTreeMap::new();
        for new in 0..self.new.len() {
            let old = self.to_old[new].and_then(|old| self.old.name_over[old]);
            if let (Some(new_name), Some(old_name)) = (self.new.name_over[new], old) {
                // "Yes." under another name is another line, and says nothing about the name.
                let is_short = self.new.says[new].size < SHORT_LINE;
                if is_short && self.are_two_people(old_name, new_name) {
                    continue;
                }
                *shared.entry((new_name, old_name)).or_default() += 1 + self.new.says[new].size;
            }
        }
        let mut shared: Vec<_> = shared.into_iter().collect();
        shared.sort_unstable_by_key(|(names, size)| (Reverse(*size), *names));
        let (mut settled_new, mut settled_old) = (BTreeSet::new(), BTreeSet::new());
        for ((new, old), _) in shared {
            // Only the speech that shares most with an old one has its name.
            if settled_new.contains(&new) || !settled_old.insert(old) {
                continue;
            }
            settled_new.insert(new);
            if self.to_old[new] != Some(old) && !self.given[new] {
                let is_given = self.to_new[old].is_some_and(|other| self.given[other]);
                if !is_given {
                    if let Some(other) = self.to_new[old] {
                        self.unpair(other);
                    }
                    self.unpair(new);
                    self.pair(old, new);
                }
            }
        }
        // A name whose line went elsewhere is not the same name any more.
        for new in 0..self.new.len() {
            let Some(old) = self.to_old[new].filter(|_| self.new.says[new].is_name()) else {
                continue;
            };
            if !self.old.says[old].is_name() || settled_old.contains(&old) {
                continue;
            }
            let is_elsewhere = |to: Option<&Option<usize>>, expected: usize| {
                to.copied().flatten().is_some_and(|to| to != expected)
            };
            if is_elsewhere(self.to_new.get(old + 1), new + 1)
                || is_elsewhere(self.to_old.get(new + 1), old + 1)
            {
                self.unpair(new);
            }
        }
    }

    /// Whether two names are those of two characters. If neither is found in the other script, it may be one
    /// character with a new name. But where IDs are known, a name that was only changed still has its own.
    fn are_two_people(&self, old: usize, new: usize) -> bool {
        let is_new = self.some_are_given && !self.given[new];
        let (old, new) = (self.old.says[old].same, self.new.says[new].same);
        old != new && (is_new || self.names[0].contains(&new) || self.names[1].contains(&old))
    }

    /// Whether the headings above and below two headings are the same ones.
    fn is_between_same_headings(&self, depth: usize, old: usize, new: usize) -> bool {
        let next = |script: &Script, from: usize| {
            let below = script.says[from + 1..].iter();
            let next = below.take_while(|says| says.depth.is_none_or(|other| other >= depth));
            let count = next.enumerate().find(|(_, says)| says.depth == Some(depth));
            count.map(|(count, _)| from + 1 + count)
        };
        let above = |script: &Script, from: usize| {
            from.checked_sub(1).and_then(|row| script.under[depth][row])
        };
        let are_same = |old: Option<usize>, new: Option<usize>| match (old, new) {
            (Some(old), Some(new)) => self.to_old[new] == Some(old),
            (old, new) => old == new,
        };
        are_same(above(&self.old, old), above(&self.new, new))
            && are_same(next(&self.old, old), next(&self.new, new))
    }

    /// When headings repeat, what stands under them decides.
    fn let_headings_follow_their_scene(&mut self, depth: usize) {
        // How many words the scene under a new heading shares with the scene under an old one.
        let mut shared: BTreeMap<(usize, usize), u32> = BTreeMap::new();
        for new in 0..self.new.len() {
            let words = words_that_place(&self.new.says[new]);
            let old = self.to_old[new].and_then(|old| self.old.under[depth][old]);
            if let (Some(new), Some(old), 1..) = (self.new.under[depth][new], old, words) {
                *shared.entry((new, old)).or_default() += words;
            }
        }
        let sizes = |script: &Script| {
            let mut sizes = vec![0; script.len()];
            for (n, says) in script.says.iter().enumerate() {
                if let Some(heading) = script.under[depth][n] {
                    sizes[heading] += words_that_place(says);
                }
            }
            sizes
        };
        let (old_sizes, new_sizes) = (sizes(&self.old), sizes(&self.new));

        // A heading that stands over another scene now is another heading.
        let mut emptied = vec![];
        for (new, new_size) in new_sizes.iter().enumerate() {
            let Some(old) = self.to_old[new] else {
                continue;
            };
            let is_heading = |says: &Saying| says.depth == Some(depth);
            if !is_heading(&self.new.says[new])
                || !is_heading(&self.old.says[old])
                || shared.contains_key(&(new, old))
            {
                continue;
            }
            let both_say_something =
                old_sizes[old] >= SAYS_SOMETHING && *new_size >= SAYS_SOMETHING;
            let is_elsewhere = shared.iter().any(|((other_new, other_old), words)| {
                *other_old == old && 2 * words > old_sizes[old]
                    || *other_new == new && 2 * words > *new_size
            });
            // Under the same heading and between the same scenes it is the old one, written anew. Known IDs say
            // that it is not.
            let is_same_place = !self.ids_are_known
                && self.old.says[old].same == self.new.says[new].same
                && self.is_between_same_headings(depth, old, new);
            let is_another = both_say_something && !is_same_place
                || self.ids_are_known && self.new.says[new].is_only_a_number();
            if (is_another || is_elsewhere) && !self.given[new] {
                self.unpair(new);
                self.parted.insert((old, new));
                if !is_another {
                    emptied.push((old, new));
                }
            }
        }

        let mut shared: Vec<_> = shared.into_iter().collect();
        shared.sort_unstable_by_key(|(headings, words)| (Reverse(*words), *headings));
        // Where only equal words count, a scene with another heading is another scene.
        let ways: &[bool] = if self.least_alike < 100 {
            &[true, false]
        } else {
            &[true]
        };
        for &must_be_equal in ways {
            let free = |script: &Script, to: &[Option<usize>]| -> BTreeSet<u32> {
                let says = script.says.iter().zip(to);
                let free = says.filter(|(says, to)| says.depth == Some(depth) && to.is_none());
                free.map(|(says, _)| says.same).collect()
            };
            let free_old = free(&self.old, &self.to_new);
            let free_new = free(&self.new, &self.to_old);
            for ((new, old), words) in &shared {
                if !self.are_free(*old, *new) {
                    continue;
                }
                let (old_says, new_says) = (&self.old.says[*old], &self.new.says[*new]);
                let sizes = [old_sizes[*old], new_sizes[*new]];
                let (smaller, larger) = (sizes[0].min(sizes[1]), sizes[0].max(sizes[1]));
                let is_same_scene = if must_be_equal {
                    old_says.same == new_says.same && 4 * words >= smaller
                } else {
                    // A scene that got another heading, unless one of the two is still wanted elsewhere.
                    let half_of = if likeness(old_says, new_says, 50) > 0 {
                        smaller
                    } else {
                        larger
                    };
                    !free_old.contains(&new_says.same)
                        && !free_new.contains(&old_says.same)
                        && 2 * words > half_of
                };
                if is_same_scene {
                    self.pair(*old, *new);
                }
            }
        }
        // If only its lines went elsewhere, and the scene they are in now has a heading of its own, it is
        // still the same one.
        for (old, new) in emptied {
            if self.are_free(old, new) && self.old.says[old].same == self.new.says[new].same {
                self.pair(old, new);
                self.parted.remove(&(old, new));
            }
        }
    }

    // ---- Rule 6

    /// A name with none of its lines left is not known to be the same name.
    fn drop_names_without_their_lines(&mut self) {
        for name in 0..self.new.len() {
            if !self.new.says[name].is_name() {
                continue;
            }
            let below = name + 1..self.new.len();
            let speech = below.take_while(|n| {
                self.new.name_over[*n] == Some(name)
                    || !self.new.says[*n].is_spoken()
                        && matches!(self.new.says[*n].kind, ParaKind::Note | ParaKind::CutText)
            });
            let mut lines = speech.filter(|n| self.new.says[*n].is_spoken()).peekable();
            if lines.peek().is_some() && lines.all(|line| self.to_old[line].is_none()) {
                self.unpair(name);
            }
        }
    }

    /// "CUT TO:" or "Yes." is the same one only next to the same line, or in the same scene.
    fn drop_short_lines_out_of_place(&mut self) {
        let scene = |script: &Script, at: usize| script.under.each_ref().map(|under| under[at]);
        let pairs = self.to_old.iter().enumerate();
        let pairs = pairs.filter_map(|(new, old)| old.map(|old| (new, old)));
        let mut same_scenes: BTreeSet<_> = pairs
            .filter(|(new, _)| {
                let says = &self.new.says[*new];
                says.size >= SHORT_LINE || says.depth.is_some()
            })
            .map(|(new, old)| (scene(&self.new, new), scene(&self.old, old)))
            .collect();
        // What stands above the first heading stands at the same place in both.
        same_scenes.insert(([None; DEPTHS], [None; DEPTHS]));
        let is_out_of_place = |new: &usize| {
            let says = &self.new.says[*new];
            let Some(old) = self.to_old[*new] else {
                return false;
            };
            if says.size >= SHORT_LINE || says.is_empty() || says.is_name() || says.depth.is_some()
            {
                return false;
            }
            let names = (self.new.name_over[*new], self.old.name_over[old]);
            if let (true, (Some(new_name), Some(old_name))) = (says.is_spoken(), names)
                && self.to_old[new_name] != Some(old_name)
                && self.are_two_people(old_name, new_name)
            {
                return true;
            }
            // The name over it goes with it, and says no more than the line itself.
            let is_name = |says: Option<&Saying>| says.is_some_and(Saying::is_name);
            let above = |at: usize, script: &Script| {
                let above = at.checked_sub(1)?;
                let is_under_name = is_name(script.says.get(above));
                above.checked_sub(usize::from(is_under_name))
            };
            let above = above(*new, &self.new).zip(above(old, &self.old));
            let has_same_above = above.is_some_and(|(new, old)| self.to_old[new] == Some(old));
            // The heading of the next scene says nothing about how this one ends. But the title of an act
            // belongs to what comes below.
            let below = self.new.says.get(*new + 1);
            let goes_with_next = matches!(says.kind, ParaKind::Section(_) | ParaKind::Synopsis);
            let has_same_below = below.is_some_and(|below| goes_with_next || below.depth.is_none())
                && self.to_old[*new + 1] == Some(old + 1);
            !has_same_above
                && !has_same_below
                && !same_scenes.contains(&(scene(&self.new, *new), scene(&self.old, old)))
        };
        let dropped: Vec<usize> = (0..self.new.len()).filter(is_out_of_place).collect();
        for new in dropped {
            self.unpair(new);
        }
    }

    // ---- Rule 7

    /// Finds words that were replaced throughout. In the new script they count as the old ones from then
    /// on. Tells whether there were any.
    fn count_new_names_as_the_old_ones(&mut self) -> bool {
        let mut replaced: BTreeMap<(Word, Word), u32> = BTreeMap::new();
        for (new, old) in self.to_old.iter().enumerate() {
            let Some(old) = old else {
                continue;
            };
            let (old, new) = (&self.old.says[*old].words, &self.new.says[new].words);
            let pairs = old.iter().zip(new).filter(|(old, new)| old != new);
            if old.len() == new.len() && pairs.clone().count() <= 3 {
                for (old, new) in pairs {
                    *replaced.entry((*old, *new)).or_default() += 1;
                }
            }
        }
        let count = |script: &Script| {
            let mut count: HashMap<Word, u32> = HashMap::new();
            // A note may hold the old name because two versions were combined before.
            let shown = script
                .says
                .iter()
                .filter(|says| says.kind != ParaKind::Note);
            for word in shown.flat_map(|says| &says.words) {
                *count.entry(*word).or_default() += 1;
            }
            count
        };
        let (in_old, in_new) = (count(&self.old), count(&self.new));
        let count_of =
            |counts: &HashMap<Word, u32>, word: &Word| counts.get(word).copied().unwrap_or(0);
        let mut replaced: Vec<_> = replaced.into_iter().collect();
        replaced.sort_unstable_by_key(|(words, times)| (Reverse(*times), *words));
        let mut old_names: BTreeMap<Word, Word> = BTreeMap::new();
        for ((old, new), times) in replaced {
            let is_everywhere = times >= LEAST_REPLACED
                && count_of(&in_old, &new) == 0
                && count_of(&in_new, &old) * 5 <= count_of(&in_old, &old);
            if is_everywhere && !old_names.values().any(|name| *name == old) {
                old_names.entry(new).or_insert(old);
            }
        }
        for says in &mut self.new.says {
            if says.words.iter().any(|word| old_names.contains_key(word)) {
                let words = says.words.iter();
                let words = words.map(|word| *old_names.get(word).unwrap_or(word));
                let words = words.collect();
                self.dictionary.set_words(says, words);
            }
        }
        !old_names.is_empty()
    }
}

/// How many words of a paragraph tell which scene it is in. "CUT TO:" and names stand in every scene.
fn words_that_place(says: &Saying) -> u32 {
    let is_silent = says.depth.is_some() || says.size < SHORT_LINE;
    if is_silent {
        0
    } else {
        says.size.min(20 * ONE_WORD)
    }
}

/// The places around one, first those above and then those below, the nearest first.
fn nearby(at: usize, count: usize) -> impl Iterator<Item = usize> {
    let above = at.saturating_sub(MOST_BETWEEN_PIECES)..at;
    let below = at + 1..count.min(at + 1 + MOST_BETWEEN_PIECES);
    above.rev().chain(below)
}

/// Whether two paragraphs of one kind, one after the other, have the words of the whole, near enough.
fn are_pieces(whole: &Saying, says: &[Saying], one: usize, other: usize) -> bool {
    let (first, second) = (&says[one.min(other)], &says[one.max(other)]);
    if first.words.is_empty() || second.words.is_empty() {
        return false;
    }
    let both: Vec<Word> = [&first.words[..], &second.words[..]].concat();
    if both == whole.words {
        return true;
    }
    let all = both.len() + whole.words.len();
    if whole.words.len() < 3 || both.len().abs_diff(whole.words.len()) * 9 > all {
        return false;
    }
    let common = common_in_order(&both, &whole.words);
    let part = |piece: &Saying| common_in_order(&piece.words, &whole.words);
    let (of_first, of_second) = (part(first), part(second));
    let is_enough =
        |part: usize, piece: &Saying| 100 * part >= LEAST_OF_A_PIECE * piece.words.len();
    200 * common >= LEAST_ALIKE_AS_PIECES as usize * all
        && is_enough(of_first, first)
        && is_enough(of_second, second)
        && of_first.max(of_second) < common
}
