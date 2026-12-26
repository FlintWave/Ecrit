// SPDX-License-Identifier: GPL-3.0-or-later
//! Decides what every line says when two versions are combined.
//!
//! 1. What only one side changed is taken. Quotes, dashes and line breaks alone give way to changed words.
//! 2. What both changed stands as the first side has it, and the other version goes into a note.
//! 3. A name that one side replaced throughout goes into the other side's version of the same line, and
//!    not into its new lines.
//! 4. Where one side only cut or joined paragraphs, the same is done with the words of the other. If that
//!    does not fit it is left out, because it holds no words.
//! 5. What one side removed and the other changed stays, with its speech if the name was removed, and with
//!    its scene if all of that was. A move, a new name, a cut or a join is no change. But by words alone, a
//!    single line that stands somewhere else may have been written there anew, so it stays, too.
//! 6. No line stands under a name that it had on neither side.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::likeness::{
    ONE_WORD, OTHER_VERSION, is_blank, is_other_version, is_spoken, size_of, without_automatic,
    without_continued,
};
use super::lines::{EqualLines, Lines, find_equal_lines};
use super::moved::{self, Moved};
use super::names::NewNames;
use super::new_ids::{Taken, made_for};
use super::order::Order;
use super::script::{BLOCK, SPOKEN, Shelter, shelters};
use super::texts::{
    cut_alike, differ_in_layout, has_only_more_marks, plain, say_the_same, squeezed,
    with_both_changes,
};
use super::{How, Stop, Stopped};
use crate::fountain::without_notes;
use crate::ids::ParaId;
use crate::paragraph::{ParaKind, Paragraph};

/// A side was laid out anew by another program if this many of its lines differ in nothing else.
const LEAST_LAID_OUT: usize = 8;
const LEAST_LAID_OUT_IN_100: usize = 10;

/// A line of four words is hardly the same as one in a new note by accident.
const ENOUGH_TO_KNOW_AGAIN: u32 = 4 * ONE_WORD;

/// What a side did to one line, or to several that were cut or joined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Gone,
    Same,
    /// Some of the lines are gone, and the others are the same.
    Less,
    /// The words are the same, but cut or joined in another way.
    Shape,
    Words,
}

/// Something about a line that the writer may have to know.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Told {
    TwoVersions,
    TwoKinds,
    /// This side removed it.
    Kept(usize),
    /// This side cut or joined it, which did not fit.
    NotCut(usize),
    /// This side changed the words of something that was cut or joined.
    OtherWords(usize),
}

#[derive(Clone, Debug)]
pub(super) struct Standing {
    pub kind: ParaKind,
    pub text: String,
}

impl Standing {
    fn is_blank(&self) -> bool {
        self.text.trim().is_empty() && self.kind != ParaKind::PageBreak
    }
}

/// One paragraph of the combined script. A note or a repeated name that was made up is no line.
#[derive(Clone, Debug)]
pub(super) struct Out {
    pub line: Option<usize>,
    pub para: Paragraph,
}

pub(super) struct Merging<'a> {
    pub old: &'a [Paragraph],
    pub sides: [&'a [Paragraph]; 2],
    pub lines: &'a Lines,
    how: How,
    pub names: [NewNames; 2],
    is_laid_out_anew: [bool; 2],
    in_old: Vec<Shelter>,
    on: [Vec<Shelter>; 2],
    /// The lines of the shared version that a side may have taken out and written anew somewhere else.
    may_be_anew: [Vec<bool>; 2],
    /// The other versions that a side has in new notes.
    is_noted: [HashSet<String>; 2],
    /// What each line says in the combined script. `None` if it is gone.
    pub stands: Vec<Option<Standing>>,
    /// Other versions, and the line that each belongs to.
    notes: Vec<(usize, String)>,
    pub told: Vec<(usize, Told)>,
    /// For each line the first one of those that it is decided with.
    first_of: Vec<usize>,
    /// Lines whose words stand in another one, too, because one side wrote them twice.
    are_twice: HashSet<usize>,
}

impl<'a> Merging<'a> {
    pub fn new(
        old: &'a [Paragraph],
        sides: [&'a [Paragraph]; 2],
        lines: &'a Lines,
        how: How,
    ) -> Self {
        let names = [0, 1].map(|side| {
            let both = lines
                .all
                .iter()
                .filter_map(|line| line.old.zip(line.at[side]));
            let pairs = both.map(|(row, at)| (&old[row], &sides[side][at]));
            NewNames::find(old, pairs)
        });
        // Whoever has the IDs of the paragraphs is the app itself, and every change was made on purpose.
        let is_laid_out_anew = [0, 1]
            .map(|side| !how.ids_are_known && is_laid_out_anew(old, sides[side], lines, side));
        let in_old: Vec<usize> = (0..old.len()).collect();
        Self {
            old,
            sides,
            lines,
            how,
            names,
            is_laid_out_anew,
            in_old: shelters(old, &in_old),
            on: [0, 1].map(|side| shelters(sides[side], &lines.of[side])),
            may_be_anew: [vec![], vec![]],
            is_noted: [0, 1].map(|side| {
                // One that the shared version had says nothing about this time.
                let paras = sides[side].iter().zip(&lines.of[side]);
                let new = paras.filter(|(_, line)| lines.all[**line].old.is_none());
                let notes = new.filter(|(para, _)| is_other_version(para));
                notes.map(|(note, _)| squeezed(&note.text)).collect()
            }),
            stands: vec![None; lines.all.len()],
            notes: vec![],
            told: vec![],
            first_of: lines.group.clone(),
            are_twice: HashSet::new(),
        }
    }

    /// Whether a side has everything that is new on the other, as when the two were combined before.
    pub fn has_all_of_other(&self, side: usize) -> bool {
        if self.old.is_empty() && self.has_every_line_of_other(side) {
            return true;
        }
        self.news(1 - side).all(|(line, para)| {
            let text = self.names[side].put_into(&para.text);
            let here = self.para(side, line);
            here.is_some_and(|here| say_the_same(para.kind, &here.text, &text))
                || self.has_noted(side, &text)
        })
    }

    /// Whether every line of the other side is here, as often as there, or in a note. Without a shared
    /// version nothing is ever removed, so this side is all there is to say then.
    fn has_every_line_of_other(&self, side: usize) -> bool {
        let shown = |side: usize| self.sides[side].iter().filter(|para| !is_blank(para));
        let mut here: HashMap<String, Vec<&Paragraph>> = HashMap::new();
        for para in shown(side) {
            here.entry(plain(&para.text)).or_default().push(para);
        }
        let texts = shown(1 - side).map(|para| self.names[side].put_into(&para.text));
        let missing: Vec<_> = texts
            .filter(|text| {
                let found = here.get_mut(&plain(text)).and_then(Vec::pop);
                found.is_none() && !self.has_noted(side, text)
            })
            .collect();
        // Somebody may have cut or joined a longer line, or put a note into it. Such lines are among those
        // that the other side does not have.
        let only_here: HashSet<ParaId> = here.into_values().flatten().map(|para| para.id).collect();
        let only_here = shown(side).filter(|para| only_here.contains(&para.id));
        let only_here = only_here.filter(|para| para.kind != ParaKind::Character);
        let only_here: Vec<String> = only_here.map(|para| plain(&para.text)).collect();
        let only_here = format!(" {} ", only_here.join(" "));
        missing.iter().all(|text| {
            size_of(text) >= 3 * ONE_WORD && only_here.contains(&format!(" {} ", plain(text)))
        })
    }

    /// The words that a side added or changed.
    fn news(&self, side: usize) -> impl Iterator<Item = (usize, &'a Paragraph)> {
        let paras = self.sides[side].iter().zip(&self.lines.of[side]);
        paras.filter_map(move |(para, line)| {
            let old = self.old_para(*line);
            let is_same = |old: &Paragraph| say_the_same(para.kind, &old.text, &para.text);
            let is_new = !is_blank(para) && !old.is_some_and(is_same);
            is_new.then_some((*line, para))
        })
    }

    /// Whether what is new on the second side is so much that nobody writes it twice.
    pub fn has_enough_of_other(&self) -> bool {
        let news = self.news(1).map(|(_, para)| size_of(&para.text));
        news.sum::<u32>() >= ENOUGH_TO_KNOW_AGAIN
    }

    /// Whether the second side is in the first already: all that is new there is here, and when the words
    /// are put together nothing but the first side comes out. If moves are all that is different, neither
    /// side is known to be the later one.
    pub fn is_first_side_later(&self) -> bool {
        if self.old.is_empty() && self.has_every_line_of_other(0) {
            return true;
        }
        let first = self.sides[0].iter().zip(&self.lines.of[0]);
        let mut first = first.filter(|(para, _)| !is_blank(para));
        let has_other_words = self.lines.all.iter().any(|line| {
            let texts = [0, 1].map(|side| {
                let text = line.at[side].map(|row| self.sides[side][row].text.as_str());
                text.filter(|text| !text.is_empty())
            });
            texts[0] != texts[1]
        });
        has_other_words
            && self.news(1).next().is_some()
            && self.has_all_of_other(0)
            && first.all(|(para, line)| {
                let standing = self.stands[*line].as_ref();
                standing.is_some_and(|now| now.kind == para.kind && now.text == para.text)
            })
            && self.stands.iter().zip(&self.lines.all).all(|(now, line)| {
                line.at[0].is_some() || now.as_ref().is_none_or(Standing::is_blank)
            })
    }

    /// The first side as it is.
    pub fn first_side(&mut self) -> Vec<Out> {
        for (stands, line) in self.stands.iter_mut().zip(&self.lines.all) {
            let para = line.at[0].map(|row| &self.sides[0][row]);
            *stands = para.map(|para| Standing {
                kind: para.kind,
                text: para.text.clone(),
            });
        }
        self.told.clear();
        let paras = self.sides[0].iter().zip(&self.lines.of[0]);
        let paras = paras.map(|(para, line)| {
            let id = self.id(*line);
            let (line, para) = (Some(*line), para.clone());
            Out {
                line,
                para: Paragraph { id, ..para },
            }
        });
        paras.collect()
    }

    /// `order` tells what was moved.
    pub fn decide(&mut self, order: &Order, stop: Stop<'_>) -> Result<(), Stopped> {
        self.may_be_anew = [0, 1].map(|side| {
            let are_parted = self.are_parted_from_neighbors(side);
            let moved = order.moved[side].iter().zip(are_parted);
            moved
                .map(|(moved, parted)| *moved && parted && !self.how.ids_are_known)
                .collect()
        });
        for group in self.lines.groups() {
            stop.check()?;
            self.decide_group(&group, None);
        }
        self.keep_what_may_be_joined();
        self.keep_what_was_written_twice();
        for side in [0, 1] {
            for level in [SPOKEN, BLOCK, 1] {
                self.keep_together(side, level, &order.moved[1 - side]);
            }
        }
        self.keep_moved_words_once();
        // Lines that were decided once more may have been put back before.
        self.keep_what_was_written_twice();
        Ok(())
    }

    /// One side may have put words into another paragraph, and the other changed the one that they were in, so
    /// that both paragraphs stand and have them. Then these are decided together: one version of them stands,
    /// and the other goes into a note.
    fn keep_moved_words_once(&mut self) {
        if self.lines.moved.iter().all(Vec::is_empty) {
            return;
        }
        let mut first_of = std::mem::take(&mut self.first_of);
        let mut lines_of: HashMap<usize, Vec<usize>> = HashMap::new();
        for (line, first) in first_of.iter().enumerate() {
            lines_of.entry(*first).or_default().push(line);
        }
        // After that, other words may stand twice. There are fewer groups each time, so this comes to an end.
        while let again = self.put_together_what_stands_twice(&mut first_of, &mut lines_of)
            && !again.is_empty()
        {
            // The side that put the words elsewhere may have taken out others with it. So its version stands.
            let mut movers: HashMap<usize, [bool; 2]> = HashMap::new();
            for (side, moved) in self.lines.moved.iter().enumerate() {
                let same = moved
                    .iter()
                    .map(|moved| [first_of[moved.from], first_of[moved.to]]);
                for [first, _] in same.filter(|[from, to]| from == to) {
                    movers.entry(first).or_default()[side] = true;
                }
            }
            for first in again {
                let mover = match movers.get(&first) {
                    Some([true, false]) => Some(0),
                    Some([false, true]) => Some(1),
                    _ => None,
                };
                let group = &mut lines_of.entry(first).or_default();
                group.sort_unstable();
                self.notes.retain(|(line, _)| first_of[*line] != first);
                self.told.retain(|(line, _)| first_of[*line] != first);
                group.iter().for_each(|line| self.stands[*line] = None);
                self.decide_group(group, mover);
            }
        }
        // Some were decided together, as this side has them, but one of them came back with its speech or scene.
        for (side, moved) in self.lines.moved.iter().enumerate() {
            for moved in moved.iter().filter(|moved| moved.from != moved.to) {
                let was = &self.old[moved.from].text;
                let both = [moved.from, moved.to].map(|line| self.stands[line].as_ref());
                if let ([Some(from), Some(to)], Some(here)) = (both, self.para(side, moved.to))
                    && self.para(side, moved.from).is_none()
                    && first_of[moved.from] == first_of[moved.to]
                    && to.text == self.names[1 - side].put_into(&here.text)
                    && moved.are_all_of(was, &from.text, &to.text)
                {
                    self.stands[moved.from] = None;
                }
            }
        }
        self.first_of = first_of;
    }

    /// The first lines of the groups that were put together because words stand in both. Both sides may also
    /// have put the same words elsewhere, each into another paragraph.
    fn put_together_what_stands_twice(
        &self,
        first_of: &mut [usize],
        lines_of: &mut HashMap<usize, Vec<usize>>,
    ) -> BTreeSet<usize> {
        let mut changed = BTreeSet::new();
        let mut put_together = |first_of: &mut [usize],
                                lines_of: &mut HashMap<usize, Vec<usize>>,
                                one: usize,
                                other: usize| {
            let (first, other) = (one.min(other), one.max(other));
            let lines = lines_of.remove(&other).unwrap_or_default();
            lines.iter().for_each(|line| first_of[*line] = first);
            lines_of.entry(first).or_default().extend(lines);
            changed.remove(&other);
            changed.insert(first);
        };
        let standing = |lines: &[usize]| -> Vec<&str> {
            let standing = lines.iter().filter_map(|line| self.stands[*line].as_ref());
            standing.map(|standing| standing.text.as_str()).collect()
        };
        let mut by_first: HashMap<usize, Vec<&Moved>> = HashMap::new();
        for moved in self.lines.moved.iter().flatten() {
            let (from, to) = (first_of[moved.from], first_of[moved.to]);
            let is_there = |text: &&str| moved.are_in(text);
            if !standing(&lines_of[&to]).iter().any(is_there) {
                continue;
            }
            let what_is_left = standing(&lines_of[&from]).join(" ");
            let was = &self.old[moved.from].text;
            let is_twice = self.are_twice.contains(&moved.from);
            if from != to && !is_twice && moved.are_left_in(was, &what_is_left) {
                put_together(first_of, lines_of, from, to);
            }
            let before = by_first.entry(moved.from).or_default();
            for same in before.iter().filter(|same| same.has_some_of(moved)) {
                let (one, other) = (first_of[same.to], first_of[moved.to]);
                if one != other {
                    put_together(first_of, lines_of, one, other);
                }
            }
            before.push(moved);
        }
        changed
    }

    /// One side may have joined a line to another one, while the other wrote the same words there and kept the
    /// line, too. Then both have them in that paragraph, and they stand there once, although one side has them
    /// twice. So the line that they were in stays as that side has it. Perhaps the other did not join it, but took
    /// it out and wrote the words for another reason. The scripts do not tell, and a line too many is better
    /// than a lost one.
    fn keep_what_was_written_twice(&mut self) {
        let mut groups = vec![vec![]; self.first_of.len()];
        for (line, first) in self.first_of.iter().enumerate() {
            groups[*first].push(line);
        }
        let lines = self.lines;
        let mut said: HashMap<usize, [Vec<Vec<String>>; 4]> = HashMap::new();
        for side in [0, 1] {
            let other = 1 - side;
            let moved = lines.moved[side].iter();
            for moved in moved.chain(&lines.moved_on_both[side]) {
                let was = self.words_with_names([self.old[moved.from].text.as_str()]);
                let Some(words) = was.get(moved.place()) else {
                    continue;
                };
                let first = self.first_of[moved.to];
                let to = &groups[first][..];
                // If the other side joined the line to one as well, it has the words there.
                let mut line = moved.from;
                if lines.is_joined[other][line] {
                    let group = &groups[self.first_of[line]];
                    let there = group.iter().find(|line| self.para(other, **line).is_some());
                    line = there.copied().unwrap_or(line);
                }
                let from = self.with_pieces(line, &groups);
                // What stands and its other version are at one place.
                let count = |versions: &Vec<Vec<String>>| -> usize {
                    let times = versions.iter().map(|said| moved::times_in(said, words));
                    times.max().unwrap_or(0)
                };
                let in_line = self.said_in(from).each_ref().map(count);
                let is_left = in_line[1 + other] > 0 && in_line[3] == 0;
                // Where the whole line is gone, a few words out of it say nothing.
                let is_enough = words.len() == was.len()
                    || moved::size_of_all(words) >= ENOUGH_TO_KNOW_AGAIN
                    || self.para(side, moved.from).is_some();
                if !is_left || !is_enough || !self.have_both_changed(to) {
                    continue;
                }
                let there = said.entry(first).or_insert_with(|| self.said_in(to));
                let mut times = there.each_ref().map(count);
                if !to.contains(&line) {
                    (0..4).for_each(|n| times[n] += in_line[n]);
                }
                let [before, one, two, now] = times;
                if now < least_of(before, one, two) {
                    self.put_back(side, from, words);
                    self.are_twice.insert(moved.from);
                    said.clear();
                }
            }
        }
    }

    /// Lets a line stand with its pieces as the other side has it, which this one took out, or took some words out
    /// of.
    fn put_back(&mut self, side: usize, lines: &[usize], words: &[String]) {
        let (line, other) = (lines[0], 1 - side);
        let before = self.words_that_stand(lines);
        let now = self.stands[line].take();
        for piece in lines {
            if let Some(para) = self.para(other, *piece) {
                let text = self.names[side].put_into(&para.text).into_owned();
                match &now {
                    Some(Standing { kind, .. }) if *piece == line => {
                        self.stands[line] = Some(Standing { kind: *kind, text });
                    }
                    _ => self.stand_from(other, *piece, text),
                }
            }
        }
        self.told
            .retain(|(at, told)| *at != line || !matches!(told, Told::NotCut(_)));
        // This side may have changed something else in it.
        let mut there = self.words_that_stand(lines);
        if let Some(at) = there.windows(words.len()).position(|row| row == words) {
            there.drain(at..at + words.len());
        }
        match now {
            Some(now) if there != before => {
                self.notes.push((line, now.text));
                self.told.push((line, Told::TwoVersions));
            }
            None if !self.lines.is_joined[side][line] => {}
            _ => self.told.push((line, Told::NotCut(side))),
        }
    }

    /// A line of the shared version and what was cut from it. If others were joined to it, it is alone.
    fn with_pieces<'g>(&self, line: usize, groups: &'g [Vec<usize>]) -> &'g [usize] {
        let group = &groups[self.first_of[line]];
        let is_only_old_one =
            group[0] == line && group.get(1).is_none_or(|new| *new >= self.old.len());
        if is_only_old_one {
            return group;
        }
        let at = group.iter().position(|other| *other == line).unwrap_or(0);
        &group[at..=at]
    }

    /// Whether both sides have something in these lines, and neither has what the shared version had.
    fn have_both_changed(&self, group: &[usize]) -> bool {
        let is_there = |side: usize| {
            let mut at = group.iter().map(|line| self.lines.all[*line].at[side]);
            at.any(|at| at.is_some())
        };
        let is_same = |line: &usize, side: usize| {
            let old = self.old_para(*line).map(|para| &para.text);
            old == self.para(side, *line).map(|para| &para.text)
        };
        // With known IDs, a new paragraph that both have was there before the two parted.
        let is_from_before = |line: &usize| {
            let ids = [0, 1].map(|side| self.para(side, *line).map(|para| para.id));
            self.how.ids_are_known && self.old_para(*line).is_none() && ids[0] == ids[1]
        };
        !group.iter().all(is_from_before)
            && [0, 1]
                .into_iter()
                .all(|side| is_there(side) && !group.iter().all(|line| is_same(line, side)))
    }

    /// The words of some texts one after the other, with all new names.
    fn words_with_names<'t>(&self, texts: impl IntoIterator<Item = &'t str>) -> Vec<String> {
        let text = texts.into_iter().collect::<Vec<_>>().join(" ");
        let text = self.names[0].put_into(&text);
        moved::spelled(&self.names[1].put_into(&text))
    }

    fn words_on(&self, side: usize, lines: &[usize]) -> Vec<String> {
        let rows = lines
            .iter()
            .filter_map(|line| self.lines.all[*line].at[side]);
        let rows: BTreeSet<usize> = rows.collect();
        self.words_with_names(rows.iter().map(|row| self.sides[side][*row].text.as_str()))
    }

    /// Lines that were cut or joined stand as one of the sides has them.
    fn words_that_stand(&self, lines: &[usize]) -> Vec<String> {
        let standing = lines
            .iter()
            .filter_map(|line| Some((*line, self.stands[*line].as_ref()?)));
        let mut standing: Vec<(usize, &Standing)> = standing.collect();
        let row = |line: usize, side: usize| self.lines.all[line].at[side];
        let has_all = |side: &usize| standing.iter().all(|(line, _)| row(*line, *side).is_some());
        if let Some(side) = [0, 1].into_iter().find(has_all) {
            standing.sort_unstable_by_key(|(line, _)| row(*line, side));
        }
        let texts = standing.iter().map(|(_, standing)| standing.text.as_str());
        self.words_with_names(texts)
    }

    /// The words of some lines in the shared version, on each side, and as they stand now, with each note.
    fn said_in(&self, lines: &[usize]) -> [Vec<Vec<String>>; 4] {
        let olds = lines.iter().filter_map(|line| self.old_para(*line));
        let notes = self.notes.iter().filter(|(line, _)| lines.contains(line));
        let notes = notes.map(|(_, text)| self.words_with_names([text.as_str()]));
        [
            vec![self.words_with_names(olds.map(|para| para.text.as_str()))],
            vec![self.words_on(0, lines)],
            vec![self.words_on(1, lines)],
            [self.words_that_stand(lines)]
                .into_iter()
                .chain(notes)
                .collect(),
        ]
    }

    pub fn para(&self, side: usize, line: usize) -> Option<&'a Paragraph> {
        self.lines.all[line].at[side].map(|row| &self.sides[side][row])
    }

    pub fn old_para(&self, line: usize) -> Option<&'a Paragraph> {
        self.lines.all[line].old.map(|row| &self.old[row])
    }

    fn has_noted(&self, side: usize, text: &str) -> bool {
        let is_noted = &self.is_noted[side];
        !is_noted.is_empty() && is_noted.contains(&squeezed(&(OTHER_VERSION.to_owned() + text)))
    }

    /// Whether a side has a line in a note because the two were combined before. What somebody has just typed
    /// was not. Neither is that known of a few words, which anybody may have written again.
    fn has_taken_in(&self, side: usize, text: &str) -> bool {
        !self.how.first_stands
            && self.has_noted(side, text)
            && size_of(text) >= ENOUGH_TO_KNOW_AGAIN
    }

    /// The kind that a line has when both sides are taken into account. `side` is the one whose words stand.
    fn kind(&mut self, line: usize, side: usize) -> ParaKind {
        let old = self.old_para(line).map(|para| para.kind);
        let on = |side: usize| self.para(side, line).map(|para| para.kind);
        let (Some(own), Some(other)) = (on(side), on(1 - side)) else {
            return on(side)
                .or(on(1 - side))
                .or(old)
                .unwrap_or(ParaKind::Action);
        };
        if own == other || old == Some(other) {
            return own;
        }
        if old == Some(own) {
            return other;
        }
        self.told.push((line, Told::TwoKinds));
        // Words are not hidden because of one side alone.
        let is_hidden = matches!(own, ParaKind::Note | ParaKind::CutText);
        if is_hidden && !self.how.first_stands {
            other
        } else {
            own
        }
    }

    fn stand(&mut self, line: usize, text: String) {
        self.stand_from(0, line, text);
    }

    fn stand_from(&mut self, side: usize, line: usize, text: String) {
        let kind = self.kind(line, side);
        self.stands[line] = Some(Standing { kind, text });
    }

    /// `mover` is the side whose version stands if there are two.
    fn decide_group(&mut self, group: &[usize], mover: Option<usize>) {
        // Nearly every line is the same everywhere.
        if let [line] = *group
            && let (Some(old), Some(first), Some(second)) =
                (self.old_para(line), self.para(0, line), self.para(1, line))
            && old.text == first.text
            && old.text == second.text
        {
            return self.stand(line, old.text.clone());
        }
        let olds: Vec<usize> = group
            .iter()
            .copied()
            .filter(|line| self.lines.all[*line].old.is_some())
            .collect();
        let parts = [0, 1].map(|side| {
            let rows = group.iter().filter_map(|line| {
                let row = self.lines.all[*line].at[side]?;
                Some((row, *line))
            });
            let mut parts: Vec<(usize, usize)> = rows.collect();
            parts.sort_unstable();
            parts.into_iter().map(|(_, line)| line).collect::<Vec<_>>()
        });
        if olds.is_empty() && parts.iter().any(Vec::is_empty) {
            let side = usize::from(parts[0].is_empty());
            for line in &parts[side] {
                let para = &self.para(side, *line);
                let text = para.map_or("", |para| &para.text);
                // The other side may have it in a note since the two were combined before.
                let is_there = para.is_some_and(is_blank_line) && self.is_laid_out_anew[side]
                    || self.has_taken_in(1 - side, text);
                if !is_there {
                    self.stand(*line, text.to_owned());
                }
            }
            return;
        }

        // From here on every text has the new names of both sides in it, so that a new name alone is no
        // change. A side that left a line alone has not renamed anything there.
        let has_new_names = [0, 1].map(|side| {
            let is_touched = |line: &usize| {
                let old = self.old_para(*line).map(|para| &para.text);
                old != self.para(side, *line).map(|para| &para.text)
            };
            !olds.is_empty() && (parts[side].is_empty() || parts[side].iter().any(is_touched))
        });
        let with_names = |side: usize, text: &str| {
            if has_new_names[side] {
                self.names[side].put_into(text).into_owned()
            } else {
                text.to_owned()
            }
        };
        let texts = [0, 1].map(|side| {
            let texts = parts[side].iter().map(|line| {
                let para = self.para(side, *line);
                with_names(1 - side, para.map_or("", |para| &para.text))
            });
            texts.collect::<Vec<_>>()
        });
        let was = olds.iter().map(|line| {
            let para = self.old_para(*line);
            with_names(1, &with_names(0, para.map_or("", |para| &para.text)))
        });
        let group = Group {
            was: was.collect(),
            olds,
            parts,
            texts,
            mover,
        };
        self.resolve(&group);
    }

    fn change(&self, group: &Group, side: usize) -> Change {
        let is_anew = self.is_laid_out_anew[side];
        let (parts, texts) = (&group.parts[side], &group.texts[side]);
        if parts.is_empty() {
            // Other programs drop blank lines.
            let mut olds = group.olds.iter().filter_map(|line| self.old_para(*line));
            let are_blank = !group.olds.is_empty() && olds.all(is_blank_line);
            return if is_anew && are_blank {
                Change::Same
            } else {
                Change::Gone
            };
        }
        let is_same = |(line, text): (&usize, &String)| {
            let kind = self
                .para(side, *line)
                .map_or(ParaKind::Action, |para| para.kind);
            group.text_before(*line).is_some_and(|was| {
                say_the_same(kind, was, text) || is_anew && differ_in_layout(kind, was, text)
            })
        };
        if parts.iter().zip(texts).all(is_same) {
            if parts.len() == group.olds.len() {
                Change::Same
            } else {
                Change::Less
            }
        } else if squeezed(&group.was.join(" ")) == squeezed(&texts.join(" ")) {
            Change::Shape
        } else {
            Change::Words
        }
    }

    fn resolve(&mut self, group: &Group) {
        let changes = [0, 1].map(|side| self.change(group, side));
        let first = [&group.olds, &group.parts[0], &group.parts[1]];
        let first = first.into_iter().flatten().min().copied();
        if let (true, Some(first)) = (group.olds.len().max(2) > 1 && group.is_reshaped(), first) {
            let changed = [0, 1].into_iter();
            let changed = changed.filter(|side| changes[*side] == Change::Words);
            self.told
                .extend(changed.map(|side| (first, Told::OtherWords(side))));
        }
        let has_new_kind = |side: usize| {
            group.parts[side].iter().any(|line| {
                let old = self.old_para(*line);
                let new = self.para(side, *line);
                old.zip(new)
                    .is_some_and(|(old, new)| old.kind != new.kind && !is_blank(old))
            })
        };
        for (side, other) in [(0, 1), (1, 0)] {
            let may_be_anew = |line: &usize| self.may_be_anew[side].get(*line) == Some(&true);
            let is_changed = changes[side] == Change::Words && !self.is_automatic(group, side)
                || changes[other] == Change::Gone
                    && (has_new_kind(side) || group.parts[side].iter().any(may_be_anew));
            if is_changed && matches!(changes[other], Change::Gone | Change::Less) {
                self.stand_as_on(group, side);
                self.told.push((group.parts[side][0], Told::Kept(other)));
                return;
            }
        }
        match changes {
            [Change::Same, Change::Same] => self.stand_as_before(group),
            [Change::Same, _] => self.stand_as_on(group, 1),
            [_, Change::Same] => self.stand_as_on(group, 0),
            [Change::Gone, _] | [_, Change::Gone] => {}
            [Change::Less, Change::Less] => {
                for (line, text) in group.olds.iter().zip(&group.was) {
                    if self.lines.all[*line].at.iter().all(Option::is_some) {
                        self.stand(*line, text.clone());
                    }
                }
            }
            [Change::Less, _] => self.stand_as_on(group, 0),
            [_, Change::Less] => self.stand_as_on(group, 1),
            _ => self.join_changes(group, changes),
        }
    }

    /// Which lines of the shared version have other ones above and below them on a side than there. Names and
    /// blank lines do not count.
    fn are_parted_from_neighbors(&self, side: usize) -> Vec<bool> {
        let counts = |line: &usize| {
            let para = self.old.get(*line);
            para.is_some_and(|para| !is_blank(para) && para.kind != ParaKind::Character)
        };
        let now: Vec<usize> = self.lines.of[side].iter().copied().filter(counts).collect();
        let mut was = now.clone();
        was.sort_unstable();
        let neighbors = |row: &[usize]| {
            let mut neighbors = vec![[None; 2]; self.old.len()];
            for pair in row.windows(2) {
                neighbors[pair[0]][1] = Some(pair[1]);
                neighbors[pair[1]][0] = Some(pair[0]);
            }
            neighbors
        };
        let both = neighbors(&was).into_iter().zip(neighbors(&now));
        both.map(|(was, now)| was[0] != now[0] && was[1] != now[1])
            .collect()
    }

    /// Whether all that a side changed is what programs do by themselves. A program that numbers every scene
    /// must not bring back those that were removed.
    fn is_automatic(&self, group: &Group, side: usize) -> bool {
        let mut texts = group.parts[side].iter().zip(&group.texts[side]);
        texts.all(|(line, text)| {
            let kind = self
                .para(side, *line)
                .map_or(ParaKind::Action, |para| para.kind);
            let words = |text| plain(without_automatic(kind, text));
            group
                .text_before(*line)
                .is_some_and(|was| words(was) == words(text))
        })
    }

    /// Neither side changed the words. If one laid them out in another way, that is taken.
    fn stand_as_before(&mut self, group: &Group) {
        for (line, was) in group.olds.iter().zip(&group.was) {
            let texts = [0, 1].map(|side| group.text_on(side, *line));
            let mut texts = texts.into_iter().enumerate().filter_map(|(side, text)| {
                text.filter(|text| *text != was && !self.is_only_laid_out(side, *line, was, text))
            });
            let text = texts.next().unwrap_or(was);
            self.stand(*line, text.to_owned());
        }
    }

    pub fn is_only_laid_out(&self, side: usize, line: usize, was: &str, text: &str) -> bool {
        let kind = self
            .para(side, line)
            .map_or(ParaKind::Action, |para| para.kind);
        self.is_laid_out_anew[side] && differ_in_layout(kind, was, text)
    }

    fn stand_as_on(&mut self, group: &Group, side: usize) {
        for (line, text) in group.parts[side].iter().zip(&group.texts[side]) {
            let was = group.text_before(*line);
            let was = was.filter(|was| self.is_only_laid_out(side, *line, was, text));
            self.stand_from(side, *line, was.unwrap_or(text).to_owned());
        }
    }

    /// Both sides changed the same line.
    fn join_changes(&mut self, group: &Group, changes: [Change; 2]) {
        let all = [0, 1].map(|side| squeezed(&group.texts[side].join(" ")));
        if all[0] == all[1] {
            // The side that cut or joined them has both changes.
            let is_as_it_was = |side: usize| group.parts[side] == group.olds;
            let side = usize::from(is_as_it_was(0) && !is_as_it_was(1));
            return self.stand_as_on(group, side);
        }
        // One side may have moved some of the lines.
        let is_same_on_both = |line: &usize| {
            let on_both = group.text_on(0, *line).zip(group.text_on(1, *line));
            on_both.is_some_and(|(one, other)| one == other)
        };
        if group.parts.iter().flatten().all(is_same_on_both) {
            return self.stand_as_on(group, 0);
        }
        if let Some(side) = all.iter().position(String::is_empty) {
            return self.stand_as_on(group, 1 - side);
        }
        if let Some(side) = changes.iter().position(|change| *change == Change::Shape) {
            let other = 1 - side;
            let pieces: Vec<&str> = group.texts[side].iter().map(String::as_str).collect();
            let has_all = group.parts[other] == group.olds;
            let cut = has_all
                .then(|| {
                    let texts = &group.texts[other];
                    cut_alike(&group.was.join(" "), &texts.join(" "), &pieces)
                })
                .flatten();
            if let Some(cut) = cut {
                for (line, text) in group.parts[side].iter().zip(cut) {
                    self.stand(*line, text);
                }
            } else {
                self.stand_as_on(group, other);
                let line = group.parts[other][0];
                self.told.push((line, Told::NotCut(side)));
            }
            return;
        }
        if let ([line], [_]) = (&group.parts[0][..], &group.parts[1][..])
            && group.parts[0] == group.parts[1]
            && let Some(kind) = self.para(0, *line).map(|para| para.kind)
        {
            let texts = [0, 1].map(|side| group.texts[side][0].as_str());
            for side in [0, 1] {
                if has_only_more_marks(kind, texts[side], texts[1 - side]) {
                    return self.stand_as_on(group, side);
                }
            }
            if let [was] = &group.was[..]
                && let Some(text) = with_both_changes(kind, was, texts[0], texts[1])
            {
                return self.stand(*line, text);
            }
            if group.was.is_empty() && differ_in_layout(kind, texts[0], texts[1]) {
                return self.stand_as_on(group, 0);
            }
        }

        let changed = [0, 1].map(|side| {
            let texts = group.parts[side].iter().zip(&group.texts[side]);
            let texts = texts.filter(|(line, text)| {
                let was = group.text_before(**line);
                !was.is_some_and(|was| plain(was) == plain(text)) && !is_same_on_both(line)
            });
            texts
                .map(|(_, text)| text.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        });
        // If the first side's version is in a note already, the second one was chosen before.
        let was_chosen = !self.how.first_stands
            && self.has_noted(1, &changed[0])
            && !self.has_noted(0, &changed[1]);
        // Somebody may have only moved or removed some of them, and has no other version of anything.
        let has_words = changed.each_ref().map(|text| !text.is_empty());
        let side = match has_words {
            [false, true] => 1,
            [true, false] => 0,
            _ if was_chosen => 1,
            _ if self.how.first_stands => 0,
            _ => {
                let speaker = self.only_one_with_another_speaker(group);
                let other_place = group.mover.or(speaker).or(group.only_one_reshaped());
                other_place.unwrap_or(0)
            }
        };
        self.stand_as_on(group, side);
        if let Some(line) = group.parts[side].last().filter(|_| has_words[1 - side]) {
            self.notes.push((*line, changed[1 - side].clone()));
            self.told.push((*line, Told::TwoVersions));
        }
    }

    /// The side that gave a speech to somebody else, if the other did not. The name over it is from there, and
    /// has to stand over the words that it was put over.
    fn only_one_with_another_speaker(&self, group: &Group) -> Option<usize> {
        let over = |line: &usize| self.in_old[*line].over(SPOKEN);
        let old = group.olds.iter().find_map(over)?;
        let old = self.old_para(old).map(|name| &name.text)?;
        let has_another = [0, 1].map(|side| {
            let over = |line: &usize| self.name_over(side, *line);
            let name = group.parts[side].iter().find_map(over);
            let name = name.and_then(|name| self.para(side, name));
            let own = self.names[side].put_into(old);
            name.is_some_and(|name| {
                plain(without_continued(&name.text)) != plain(without_continued(&own))
            })
        });
        match has_another {
            [true, false] => Some(0),
            [false, true] => Some(1),
            _ => None,
        }
    }

    /// Whether a side has something that the other one removed. A piece goes with what it was cut from.
    fn is_gone_from_other(&self, side: usize, line: usize) -> bool {
        let other = 1 - side;
        let Some(old) = self.old_para(line) else {
            let whole = self.lines.group[line];
            return self.old_para(whole).is_some() && self.is_gone_from_other(side, whole);
        };
        let at = self.lines.all[line].at;
        at[side].is_some()
            && at[other].is_none()
            && !self.lines.is_joined[other][line]
            && !(self.is_laid_out_anew[other] && is_blank_line(old))
    }

    /// Of two equal lines one was joined to another line, and one is gone. If the other side removed the words
    /// of the first, the second may be the one whose words stood there.
    fn keep_what_may_be_joined(&mut self) {
        let group = &self.lines.group;
        let has_words = |joined: usize, text: &str| {
            let lines = (0..group.len()).filter(|line| group[*line] == group[joined]);
            let mut standing = lines.filter_map(|line| self.stands[line].as_ref());
            standing.any(|line| moved::has_words_of(&line.text, text))
        };
        let pairs = [0, 1].map(|side| {
            let pairs = self.lines.may_be_joined[side].iter();
            let pairs = pairs.filter(|(gone, joined)| {
                self.stands[*gone].is_none() && !has_words(*joined, &self.old[*gone].text)
            });
            pairs.copied().collect::<Vec<_>>()
        });
        for (side, pairs) in pairs.iter().enumerate() {
            for (gone, _) in pairs {
                if self.stands[*gone].is_none()
                    && let Some(para) = self.para(1 - side, *gone)
                {
                    self.stand(*gone, para.text.clone());
                }
            }
        }
    }

    /// Where something stays in a speech or scene that the other side removed, all of that stays.
    fn keep_together(&mut self, side: usize, level: usize, moved_by_other: &[bool]) {
        // The lines under each name or heading of this side, with that itself.
        let mut parts: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (shelter, line) in self.on[side].iter().zip(&self.lines.of[side]) {
            if let Some(over) = shelter
                .over(level)
                .filter(|over| self.is_gone_from_other(side, *over))
            {
                parts.entry(over).or_default().push(*line);
            }
        }
        if level != SPOKEN {
            // A heading that was removed alone is not a scene that was removed. Its lines are still where
            // they were.
            for (line, (shelter, para)) in self.in_old.iter().zip(self.old).enumerate() {
                let is_left = !is_blank(para)
                    && self.lines.all[line].at[1 - side].is_some()
                    && !moved_by_other[line];
                if let Some(over) = shelter.over(level).filter(|_| is_left) {
                    parts.remove(&over);
                }
            }
        }
        for lines in parts.into_values() {
            let stays = |line: &usize| {
                let is_there = self.stands[*line]
                    .as_ref()
                    .is_some_and(|line| !line.is_blank());
                is_there && self.lines.all[*line].at[1 - side].is_none()
            };
            if !lines.iter().any(stays) {
                continue;
            }
            for line in lines {
                if self.stands[line].is_none()
                    && self.is_gone_from_other(side, line)
                    && let Some(para) = self.para(side, line)
                {
                    let text = self.names[1 - side].put_into(&para.text).into_owned();
                    self.stand(line, text);
                }
            }
        }
    }

    /// By their words alone, equal lines may have been taken for each other. So they are counted. With known
    /// IDs that is so where one of them was cut out and put in again. Where neither side has fewer than there
    /// were, nobody removed any, and there are as many as on the side with more. Otherwise there are at least
    /// as many as both sides have, and what one side added comes on top of what the other left. A line that
    /// got a new name, was joined to another or was cut into pieces still counts.
    pub fn put_back_equal_lines(&mut self) {
        // A line with a new name in it is still equal to the others, also to those in which the new name was
        // forgotten.
        let with_new_names = |paras: &[Paragraph]| -> Vec<Paragraph> {
            let named = paras.iter().map(|para| {
                let mut para = para.clone();
                for names in &self.names {
                    para.text = names.put_into(&para.text).into_owned();
                }
                para
            });
            named.collect()
        };
        let has_new_names = self.names.iter().any(|names| !names.is_empty());
        let named =
            has_new_names.then(|| [self.old, self.sides[0], self.sides[1]].map(with_new_names));
        let [old, first, second] = named
            .as_ref()
            .map_or([self.old, self.sides[0], self.sides[1]], |named| {
                named.each_ref().map(Vec::as_slice)
            });
        let is_pasted = |line: usize, old: &Paragraph| {
            let on = |side: usize| self.para(side, line);
            [0, 1]
                .into_iter()
                .filter_map(on)
                .any(|para| para.id != old.id)
        };
        let lines = old.iter().enumerate();
        let pasted = lines.filter(|(line, old)| self.how.ids_are_known && is_pasted(*line, old));
        let pasted: HashSet<EqualLines> = pasted.map(|(_, old)| EqualLines::of(old)).collect();
        if self.how.ids_are_known && pasted.is_empty() {
            return;
        }
        let gone = old.iter().enumerate().filter_map(|(line, old)| {
            let is_joined = self.lines.is_joined.iter().any(|joined| joined[line]);
            let at = self.lines.all[line].at;
            let on = [
                at[0].map(|row| (0, &first[row])),
                at[1].map(|row| (1, &second[row])),
            ];
            let is_there = on.iter().any(Option::is_some) && !is_joined;
            if self.stands[line].is_some() || !is_there || is_blank(old) {
                return None;
            }
            let equal = EqualLines::of(old);
            let mut whole = on.into_iter().flatten();
            let whole = whole.find(|(_, para)| EqualLines::of(para) == equal);
            let whole = whole.and_then(|(side, _)| {
                let text = &self.para(side, line)?.text;
                Some(self.names[1 - side].put_into(text).into_owned())
            });
            let may_be_another = !self.how.ids_are_known || pasted.contains(&equal);
            may_be_another.then(|| {
                let is_whole = whole.is_some();
                let text = whole.unwrap_or_else(|| old.text.clone());
                (line, equal, text, is_whole)
            })
        });
        let mut gone: Vec<(usize, EqualLines, String, bool)> = gone.collect();
        if gone.is_empty() {
            return;
        }
        // Those that a side cut into pieces come last.
        gone.sort_by_key(|(.., is_whole)| !is_whole);
        let wanted = gone.iter().map(|(_, equal, ..)| equal).collect();
        let count = |lines: &[Option<EqualLines>]| {
            let mut count: HashMap<EqualLines, usize> = HashMap::new();
            for line in lines.iter().flatten() {
                *count.entry(line.clone()).or_default() += 1;
            }
            count
        };
        let standing = self.stands.iter().map(|line| Paragraph {
            id: ParaId::from_u128(0),
            kind: line.as_ref().map_or(ParaKind::Action, |line| line.kind),
            text: line
                .as_ref()
                .map(|line| line.text.clone())
                .unwrap_or_default(),
        });
        let mut now: Vec<Paragraph> = standing.collect();
        if has_new_names {
            // A speech under the old name still has a name of its own, that no other speech can do without.
            let renamed = with_new_names(&now).into_iter().zip(&mut now);
            renamed
                .filter(|(para, _)| para.kind != ParaKind::Character)
                .for_each(|(para, now)| *now = para);
        }
        let [before, one, other] = find_equal_lines([old, first, second], &wanted);
        let (before, mut on) = (count(&before), [count(&one), count(&other)]);
        let [standing, _, _] = find_equal_lines([&now, &[], &[]], &wanted);
        let mut there = count(&standing);
        for (side, paras) in [first, second].into_iter().enumerate() {
            let on_side = |line: usize| {
                let row = self.lines.all[line].at[side]?;
                Some(([Some(row); 2], paras[row].text.as_str()))
            };
            for line in self.in_other_shapes([old, first, second], &wanted, on_side) {
                *on[side].entry(line).or_default() += 1;
            }
        }
        let standing = |line: usize| {
            self.stands[line].as_ref()?;
            Some((self.lines.all[line].at, now[line].text.as_str()))
        };
        for line in self.in_other_shapes([old, first, second], &wanted, standing) {
            *there.entry(line).or_default() += 1;
        }
        let get = |count: &HashMap<EqualLines, usize>, line: &EqualLines| {
            count.get(line).copied().unwrap_or(0)
        };
        for (line, old, text, _) in &gone {
            let (before, one, other) = (get(&before, old), get(&on[0], old), get(&on[1], old));
            let least = least_of(before, one, other);
            if get(&there, old) < least {
                *there.entry(old.clone()).or_default() += 1;
                self.stand(*line, text.clone());
            }
        }
    }

    /// Lines of the shared version that were joined to others or cut into pieces, and still have all their words
    /// one after the other. `on` tells in which row of either side a line stands, and what it says.
    fn in_other_shapes<'t>(
        &self,
        [old, first, second]: [&[Paragraph]; 3],
        wanted: &HashSet<&EqualLines>,
        on: impl Fn(usize) -> Option<([Option<usize>; 2], &'t str)>,
    ) -> Vec<EqualLines> {
        let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (line, first) in self.lines.group.iter().enumerate() {
            if *first != line {
                groups
                    .entry(*first)
                    .or_insert_with(|| vec![*first])
                    .push(line);
            }
        }
        let mut found = vec![];
        for lines in groups.into_values() {
            let olds = lines.iter().filter_map(|line| old.get(*line));
            let mut whole: HashSet<EqualLines> = olds.map(EqualLines::of).collect();
            if whole.is_empty() {
                // One side has cut a copy that the other has made of an old line. The copy is the longest of them.
                let on_sides = lines.iter().flat_map(|line| {
                    let at = self.lines.all[*line].at;
                    [at[0].map(|row| &first[row]), at[1].map(|row| &second[row])]
                });
                let copy = on_sides.flatten().max_by_key(|para| para.text.len());
                whole.extend(copy.map(EqualLines::of));
            }
            let mut there: Vec<_> = lines.iter().filter_map(|line| on(*line)).collect();
            // Lines that are decided together stand as one of the sides has them.
            let has_all = |side: &usize| there.iter().all(|(at, _)| at[*side].is_some());
            if let Some(side) = [0, 1].into_iter().find(has_all) {
                there.sort_unstable_by_key(|(at, _)| at[side]);
            }
            let texts: Vec<&str> = there.iter().map(|(_, text)| *text).collect();
            for line in whole.into_iter().filter(|line| wanted.contains(line)) {
                let alone = texts.iter().filter(|text| line.are_all_of(text)).count();
                let times = line.times_in(&texts.join(" ")).saturating_sub(alone);
                found.extend(std::iter::repeat_n(line, times));
            }
        }
        found
    }

    /// The combined script.
    pub fn finish(&self, order: &Order) -> Vec<Out> {
        // No new paragraph may have the ID of one that is or was in the script.
        let mut taken: Taken = self.old.iter().map(|para| para.id).collect();
        let mut script = self.with_names_over_speeches(order);
        for out in &mut script {
            if out.line.is_none_or(|line| self.old_para(line).is_none()) {
                out.para.id = taken.give(out.para.id);
            }
        }
        self.add_notes(script, order, &mut taken)
    }

    /// A line has the ID it had in the shared version, or that of the first side that has it.
    pub fn id(&self, line: usize) -> ParaId {
        let sides = [0, 1].into_iter().find_map(|side| self.para(side, line));
        let para = self.old_para(line).or(sides);
        para.map_or(ParaId::from_u128(0), |para| para.id)
    }

    /// The name that a line stands under on a side.
    fn name_over(&self, side: usize, line: usize) -> Option<usize> {
        let row = self.lines.all[line].at[side]?;
        self.on[side][row].over(SPOKEN)
    }

    /// Whether something is said under the name in this row. A note may stand between.
    fn is_followed_by_speech<'p>(mut below: impl Iterator<Item = &'p Paragraph>) -> bool {
        let next = below.find(|para| !matches!(para.kind, ParaKind::Note | ParaKind::CutText));
        next.is_some_and(|para| is_spoken(para.kind))
    }

    /// The names over speeches in the shared version, also as they are called now.
    fn known_names(&self) -> HashSet<String> {
        let names = self.old.iter().filter(|p| p.kind == ParaKind::Character);
        let ways = names.flat_map(|name| {
            let [first, second] = [0, 1].map(|side| self.names[side].put_into(&name.text));
            let both = self.names[1].put_into(&first).into_owned();
            [
                name.text.clone(),
                second.into_owned(),
                first.into_owned(),
                both,
            ]
        });
        ways.map(|name| plain(without_continued(&name))).collect()
    }

    /// What a name says, to put it over one more line. Somebody may have joined its speech to it, or made
    /// another kind of paragraph of it. Then it is what the side calls it on which it is a name. A note in it
    /// stands once.
    fn name_alone(&self, line: usize) -> String {
        let is_name = |kind| kind == ParaKind::Character;
        let on_side = |side: usize| {
            let para = self.para(side, line).filter(|para| is_name(para.kind));
            para.map(|para| self.names[1 - side].put_into(&para.text).into_owned())
        };
        let ways: Vec<String> = [0, 1].into_iter().filter_map(on_side).collect();
        let standing = self.stands[line].as_ref().filter(|line| is_name(line.kind));
        let standing = standing.map(|line| &line.text);
        let text = standing.filter(|text| ways.is_empty() || ways.contains(text));
        let text = text.or(ways.first()).map_or("", String::as_str);
        let shown = without_notes(text);
        let text = Some(shown.trim_end())
            .filter(|text| !text.is_empty())
            .unwrap_or(text);
        let old = self.old_para(line).filter(|para| is_name(para.kind));
        let old = old.map(|para| {
            let first = self.names[0].put_into(&para.text);
            self.names[1].put_into(&first).into_owned()
        });
        let has_speech = |old: &String| {
            let rest = text.strip_prefix(old.as_str()).map(str::trim_start);
            rest.is_some_and(|rest| !rest.is_empty() && !rest.starts_with('('))
        };
        old.filter(has_speech).unwrap_or_else(|| text.to_owned())
    }

    /// The lines that stand, in their order. A line that would come to stand under another name gets its
    /// own above it. A name whose words are all gone is gone, too, unless somebody wrote something into it,
    /// such as the speech itself.
    fn with_names_over_speeches(&self, order: &Order) -> Vec<Out> {
        let lines = order.row.iter().filter_map(|line| {
            let standing = self.stands[*line].as_ref()?;
            let para = Paragraph {
                id: self.id(*line),
                kind: standing.kind,
                text: standing.text.clone(),
            };
            let line = Some(*line);
            Some(Out { line, para })
        });
        let lines: Vec<Out> = lines.collect();
        let known_names = self.known_names();
        // How often each name stands there.
        let mut names: HashMap<String, usize> = HashMap::new();
        for out in lines
            .iter()
            .filter(|out| out.para.kind == ParaKind::Character)
        {
            let name = plain(without_continued(&out.para.text));
            *names.entry(name).or_default() += 1;
        }
        let mut script: Vec<Out> = Vec::with_capacity(lines.len());
        let mut name: Option<(usize, String)> = None;
        for (n, out) in lines.iter().enumerate() {
            let Some(line) = out.line else { continue };
            let below = || lines[n + 1..].iter().map(|out| &out.para);
            match out.para.kind {
                ParaKind::Character => {
                    let mut had_words = [0, 1].into_iter().filter_map(|side| {
                        let row = self.lines.all[line].at[side]?;
                        Some(Self::is_followed_by_speech(
                            self.sides[side][row + 1..].iter(),
                        ))
                    });
                    if !Self::is_followed_by_speech(below()) && had_words.all(|had| had) {
                        let own = plain(without_continued(&out.para.text));
                        let count = names.entry(own.clone()).or_default();
                        if known_names.contains(&own) || *count > 1 {
                            *count -= 1;
                            continue;
                        }
                    }
                    name = Some((line, self.name_alone(line)));
                }
                ParaKind::Note | ParaKind::CutText => {}
                kind if is_spoken(kind) => {
                    let names = [0, 1].map(|side| self.name_over(side, line));
                    let mut names = names.into_iter().flatten().peekable();
                    let own = names.peek().copied();
                    let fits = |(open, open_text): &(usize, String)| {
                        names.any(|name| name == *open || self.name_alone(name) == *open_text)
                    };
                    if let Some(own) = own
                        && !name.as_ref().is_some_and(fits)
                    {
                        let para = Paragraph {
                            id: made_for(out.para.id, "name"),
                            kind: ParaKind::Character,
                            text: self.name_alone(own),
                        };
                        name = Some((own, para.text.clone()));
                        script.push(Out { line: None, para });
                    }
                }
                _ => name = None,
            }
            script.push(out.clone());
        }
        script
    }

    /// Puts one more note below the speech or paragraph that a line is in, unless it is there already.
    pub fn add_note_behind(&self, script: &mut Vec<Out>, line: usize, text: &str) {
        let text = OTHER_VERSION.to_owned() + text;
        let is_it =
            |out: &Out| is_other_version(&out.para) && squeezed(&out.para.text) == squeezed(&text);
        if script.iter().any(is_it) {
            return;
        }
        let at = script.iter().position(|out| out.line == Some(line));
        let below = at.map_or(0, |at| at + 1);
        let is_spoken = |out: &&Out| is_spoken(out.para.kind);
        let below = below + script[below..].iter().take_while(is_spoken).count();
        let above = below.checked_sub(1).map(|above| script[above].para.id);
        let mut taken: Taken = script.iter().map(|out| out.para.id).collect();
        let para = Paragraph {
            id: taken.give(made_for(above.unwrap_or(ParaId::from_u128(0)), &text)),
            kind: ParaKind::Note,
            text,
        };
        script.insert(below, Out { line: None, para });
    }

    /// Puts the other versions into notes. They stand below the speech, because one in it would part it. A
    /// note that is there from the last time serves for one line. If two lines say the same on the other
    /// side, there are two notes. A name may be gone although it had a note. That stands below the line above.
    fn add_notes(&self, script: Vec<Out>, order: &Order, taken: &mut Taken) -> Vec<Out> {
        let mut are_there: HashMap<String, usize> = HashMap::new();
        for out in script.iter().filter(|out| is_other_version(&out.para)) {
            *are_there.entry(squeezed(&out.para.text)).or_default() += 1;
        }
        let there: HashSet<usize> = script.iter().filter_map(|out| out.line).collect();
        let mut last = script.iter().find_map(|out| out.line);
        let mut instead: HashMap<usize, usize> = HashMap::new();
        for line in &order.row {
            if there.contains(line) {
                last = Some(*line);
            }
            instead.extend(last.map(|last| (*line, last)));
        }
        let mut notes: HashMap<usize, Vec<&str>> = HashMap::new();
        for (line, text) in &self.notes {
            let line = instead.get(line).unwrap_or(line);
            notes.entry(*line).or_default().push(text);
        }
        let mut done: Vec<Out> = Vec::with_capacity(script.len() + self.notes.len());
        let mut waiting: Vec<Out> = vec![];
        for out in script {
            let is_spoken = is_spoken(out.para.kind);
            if !is_spoken {
                done.append(&mut waiting);
            }
            for text in out
                .line
                .and_then(|line| notes.get(&line))
                .into_iter()
                .flatten()
            {
                let text = OTHER_VERSION.to_owned() + text;
                let there = are_there.entry(squeezed(&text)).or_default();
                if *there > 0 {
                    *there -= 1;
                } else {
                    let para = Paragraph {
                        id: taken.give(made_for(out.para.id, &text)),
                        kind: ParaKind::Note,
                        text,
                    };
                    waiting.push(Out { line: None, para });
                }
            }
            let is_in_speech = is_spoken || out.para.kind == ParaKind::Character;
            done.push(out);
            if !is_in_speech {
                done.append(&mut waiting);
            }
        }
        done.append(&mut waiting);
        done
    }
}

/// How often something has to stand that was there so often before, and is there so often on each side.
fn least_of(before: usize, one: usize, other: usize) -> usize {
    if one.min(other) >= before {
        one.max(other)
    } else {
        one.min(other).max((one + other).saturating_sub(before))
    }
}

/// Lines that were cut or joined, or a single one.
struct Group {
    /// The lines that the shared version has, and what they say there.
    olds: Vec<usize>,
    was: Vec<String>,
    /// The lines that each side has, and what they say there.
    parts: [Vec<usize>; 2],
    texts: [Vec<String>; 2],
    /// The side that put words of one of them into another.
    mover: Option<usize>,
}

impl Group {
    /// Whether a side cut or joined something.
    fn is_reshaped(&self) -> bool {
        let lines = self.parts.iter().flatten();
        self.olds.len() > 1
            || !self.olds.is_empty() && lines.clone().any(|line| !self.olds.contains(line))
    }

    /// The side that cut or joined something, if the other one did not.
    fn only_one_reshaped(&self) -> Option<usize> {
        let has_the_same = |parts: &Vec<usize>| {
            parts.len() == self.olds.len() && parts.iter().all(|line| self.olds.contains(line))
        };
        match self.parts.each_ref().map(has_the_same) {
            [false, true] => Some(0),
            [true, false] => Some(1),
            _ => None,
        }
    }

    fn text_before(&self, line: usize) -> Option<&String> {
        let place = self.olds.iter().position(|old| *old == line);
        place.map(|place| &self.was[place])
    }

    fn text_on(&self, side: usize, line: usize) -> Option<&String> {
        let place = self.parts[side].iter().position(|part| *part == line);
        place.map(|place| &self.texts[side][place])
    }
}

/// Whether this is a blank line between paragraphs, which other programs put in and leave out. One in a
/// speech is part of what is said.
fn is_blank_line(para: &Paragraph) -> bool {
    para.kind == ParaKind::Action && is_blank(para)
}

/// Whether another program went through the whole file and changed quotes, dashes, line breaks, capitals
/// or blank lines. Somebody who changes a dash or two does that on purpose.
fn is_laid_out_anew(old: &[Paragraph], side: &[Paragraph], lines: &Lines, number: usize) -> bool {
    let laid_out = lines.all.iter().filter(|line| {
        let was = line.old.map(|row| &old[row]);
        let now = line.at[number].map(|row| &side[row]);
        match (was, now) {
            (Some(was), Some(now)) => {
                was.text != now.text && differ_in_layout(was.kind, &was.text, &now.text)
            }
            (Some(para), None) | (None, Some(para)) => is_blank_line(para),
            (None, None) => false,
        }
    });
    let count = laid_out.count();
    count >= LEAST_LAID_OUT && count * 100 >= LEAST_LAID_OUT_IN_100 * side.len()
}
