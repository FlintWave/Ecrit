// SPDX-License-Identifier: GPL-3.0-or-later
//! Everything that stands in any of the versions, once. A line is one paragraph with its places in the
//! shared version and on both sides.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::likeness::{ONE_WORD, Strictness, depth_of, is_blank, size_of, without_continued};
use super::matching::{self, Matches};
use super::script::{BLOCK, SPOKEN, Shelter, level_of, shelters};
use super::texts::{plain, squeezed};
use super::{How, Stop, Stopped};
use crate::paragraph::{ParaKind, Paragraph};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Line {
    /// Its row in the shared version. That is also its place in the list of lines.
    pub old: Option<usize>,
    /// Its row on each side.
    pub at: [Option<usize>; 2],
}

pub(super) struct Lines {
    pub all: Vec<Line>,
    /// The line that each paragraph of a side is, in the order of that side.
    pub of: [Vec<usize>; 2],
    /// Lines that were cut from one another or joined to one another have the same number, that of the
    /// first of them. Their words are looked at together.
    pub group: Vec<usize>,
    /// For each side, the lines of the shared version whose words it joined to another.
    pub is_joined: [Vec<bool>; 2],
    /// For each side, a line that is gone there and an equal one near it that is joined. Nobody knows which
    /// of the two it was.
    pub may_be_joined: [Vec<(usize, usize)>; 2],
}

/// How far apart two equal lines may stand that are taken for each other.
const NEAR: usize = 12;

impl Lines {
    /// If the IDs are known, equal ones tell which paragraph is which, and words only where there is no such
    /// ID on the other side. Otherwise only words tell.
    pub fn find(
        old: &[Paragraph],
        sides: [&[Paragraph]; 2],
        how: How,
        stop: Stop<'_>,
    ) -> Result<Self, Stopped> {
        let ids_are_known = how.ids_are_known;
        let given = |one: &[Paragraph], other: &[Paragraph]| {
            if ids_are_known {
                pairs_by_id(one, other)
            } else {
                vec![]
            }
        };
        let is_unchanged = |side: &[Paragraph]| {
            let is_same =
                |(old, new): (&Paragraph, &Paragraph)| old.kind == new.kind && old.text == new.text;
            side.len() == old.len() && old.iter().zip(side).all(is_same)
        };
        let find = |side: &[Paragraph]| {
            if !ids_are_known && is_unchanged(side) {
                Ok(Matches::of_the_same(side.len()))
            } else if ids_are_known {
                Ok(matching::find_pieces(old, side, &given(old, side), stop))
            } else {
                matching::find(old, side, &[], Strictness::Usual, stop)
            }
        };
        let found = [find(sides[0])?, find(sides[1])?];
        let mut lines = Self {
            all: (0..old.len())
                .map(|row| Line {
                    old: Some(row),
                    ..Line::default()
                })
                .collect(),
            of: [vec![], vec![]],
            group: vec![],
            is_joined: [vec![false; old.len()], vec![false; old.len()]],
            may_be_joined: [vec![], vec![]],
        };
        let mut line_of = [0, 1].map(|side| found[side].pairs.clone());
        for side in [0, 1] {
            for (row, line) in line_of[side].iter().enumerate() {
                if let Some(line) = line {
                    lines.all[*line].at[side] = Some(row);
                }
            }
        }

        // What was typed a moment ago is nowhere else.
        let pieces = if how.first_stands || is_unchanged(sides[0]) || is_unchanged(sides[1]) {
            Pieces::default()
        } else {
            lines.pair_what_is_new(old, sides, how, &found, &mut line_of, stop)?
        };
        for side in [0, 1] {
            let line_of = line_of[side].iter().enumerate();
            let line_of = line_of.map(|(row, line)| {
                line.unwrap_or_else(|| {
                    let mut line = Line::default();
                    line.at[side] = Some(row);
                    lines.all.push(line);
                    lines.all.len() - 1
                })
            });
            lines.of[side] = line_of.collect();
        }

        lines.group = (0..lines.all.len()).collect();
        for side in [0, 1] {
            lines.unite_with_changed_neighbors(old, sides[side], side);
        }
        for (side, found) in found.iter().enumerate() {
            for (piece, whole) in &found.splits {
                lines.unite(lines.of[side][*piece], *whole);
            }
            for (gone, whole) in &found.joins {
                // The other side may have shown since that it is not gone.
                if lines.all[*gone].at[side].is_none() {
                    lines.is_joined[side][*gone] = true;
                    lines.unite(*gone, lines.of[side][*whole]);
                }
            }
        }
        lines.unite_pieces_on_the_other_side(sides, &pieces);
        for line in 0..lines.all.len() {
            lines.group[line] = lines.first_of_group(line);
        }
        lines.may_be_joined = [0, 1].map(|side| {
            let is_joined = &lines.is_joined[side];
            let twin = |line: usize| {
                let mut near = line.saturating_sub(NEAR)..old.len().min(line + NEAR);
                let is_gone = lines.all[line].at[side].is_none() && !is_joined[line];
                let is_twin =
                    |other: &usize| is_joined[*other] && old[*other].text == old[line].text;
                Some((line, near.find(is_twin).filter(|_| is_gone)?))
            };
            (0..old.len()).filter_map(twin).collect()
        });
        Ok(lines)
    }

    /// What is new on both sides may be the same: pasted twice, or taken in before. Gives the paragraphs of
    /// one side that are pieces of one of the other.
    fn pair_what_is_new(
        &mut self,
        old: &[Paragraph],
        sides: [&[Paragraph]; 2],
        how: How,
        found: &[Matches; 2],
        line_of: &mut [Vec<Option<usize>>; 2],
        stop: Stop<'_>,
    ) -> Result<Pieces, Stopped> {
        let known_through_old = self.all.iter();
        let known_through_old = known_through_old.filter_map(|line| line.at[0].zip(line.at[1]));
        let mut known: Vec<_> = known_through_old.collect();
        if how.ids_are_known {
            known.extend(pairs_by_id(sides[0], sides[1]));
        }
        known.sort_unstable();
        known.dedup();
        let strictness = if how.ids_are_known {
            Strictness::OnlyEqual
        } else if old.is_empty() {
            Strictness::Usual
        } else {
            Strictness::Strict
        };
        let both = matching::find(sides[0], sides[1], &known, strictness, stop)?;
        let may_be_same = MayBeSame::new(sides, found, how.ids_are_known, &self.all, line_of);
        let pairs = both.pairs.iter().enumerate();
        let pairs = pairs.filter_map(|(second, first)| Some(((*first)?, second)));
        let mut unify = |lines: &mut Self, first: usize, second: usize| {
            if may_be_same.check(first, second, &both.pairs) {
                lines.unify(line_of, first, second);
            }
        };
        pairs.for_each(|(first, second)| unify(self, first, second));
        for (first, second) in equal_lines(sides, line_of) {
            if may_be_same.check(first, second, &both.pairs) {
                self.unify(line_of, first, second);
            }
        }
        Ok(Pieces {
            of_first: both.splits,
            of_second: both.joins,
        })
    }

    /// Takes a paragraph of each side for the same one, if at most one of them is known to be an old one.
    /// Where one side seemed to have removed something, it has the other's words for it.
    fn unify(&mut self, line_of: &mut [Vec<Option<usize>>; 2], first: usize, second: usize) {
        let line = match [line_of[0][first], line_of[1][second]] {
            [None, None] => {
                self.all.push(Line::default());
                self.all.len() - 1
            }
            [Some(line), None] if self.all[line].at[1].is_none() => line,
            [None, Some(line)] if self.all[line].at[0].is_none() => line,
            _ => return,
        };
        self.all[line].at = [Some(first), Some(second)];
        line_of[0][first] = Some(line);
        line_of[1][second] = Some(line);
    }

    /// Where a line is gone, and the one before it ends with its words now, the two were joined, however
    /// much the first one was changed.
    fn unite_with_changed_neighbors(
        &mut self,
        old: &[Paragraph],
        paras: &[Paragraph],
        side: usize,
    ) {
        for (gone, para) in old.iter().enumerate() {
            if self.all[gone].at[side].is_some() || size_of(&para.text) < 3 * ONE_WORD {
                continue;
            }
            let mut above = (gone.saturating_sub(3)..gone).rev();
            let Some(whole) = above.find(|above| old[*above].kind == para.kind) else {
                continue;
            };
            let Some(row) = self.all[whole].at[side] else {
                continue;
            };
            let words = squeezed(&para.text);
            let ends_with = |text: &str| squeezed(text).ends_with(&words);
            if ends_with(&paras[row].text) && !ends_with(&old[whole].text) {
                self.is_joined[side][gone] = true;
                self.unite(gone, whole);
            }
        }
    }

    /// One side may have joined two paragraphs after the other changed them. Then neither of them is known
    /// to be a piece of anything old. But a few new words on both sides are equal by accident.
    fn unite_pieces_on_the_other_side(&mut self, sides: [&[Paragraph]; 2], pieces: &Pieces) {
        for (side, pieces) in [(1, &pieces.of_first), (0, &pieces.of_second)] {
            for (row, whole) in pieces {
                let (piece, whole) = (self.of[side][*row], self.of[1 - side][*whole]);
                let line = self.all[piece];
                let is_long = || size_of(&sides[side][*row].text) >= LONG_LINE;
                let is_known = line.old.is_some() || is_long();
                if is_known && line.at[1 - side].is_none() && self.all[whole].at[side].is_some() {
                    if let Some(old) = line.old {
                        self.is_joined[1 - side][old] = true;
                    }
                    self.unite(piece, whole);
                }
            }
        }
    }

    fn first_of_group(&self, mut line: usize) -> usize {
        while self.group[line] != line {
            line = self.group[line];
        }
        line
    }

    fn unite(&mut self, one: usize, other: usize) {
        let (one, other) = (self.first_of_group(one), self.first_of_group(other));
        self.group[one.max(other)] = one.min(other);
    }

    /// The groups in the order of their first lines, each with its lines in order.
    pub fn groups(&self) -> Vec<Vec<usize>> {
        let mut groups = vec![vec![]; self.all.len()];
        for (line, first) in self.group.iter().enumerate() {
            groups[*first].push(line);
        }
        groups.retain(|group| !group.is_empty());
        groups
    }

    /// The same lines with the sides in the other order.
    pub fn swap_sides(&mut self) {
        self.all.iter_mut().for_each(|line| line.at.swap(0, 1));
        self.of.swap(0, 1);
        self.is_joined.swap(0, 1);
        self.may_be_joined.swap(0, 1);
    }
}

/// New lines of a few words that stand once on each side, and say the same.
fn equal_lines(sides: [&[Paragraph]; 2], line_of: &[Vec<Option<usize>>; 2]) -> Vec<(usize, usize)> {
    let mut rows: BTreeMap<String, [Vec<usize>; 2]> = BTreeMap::new();
    for side in [0, 1] {
        let new = line_of[side].iter().zip(sides[side]).enumerate();
        for (row, (_, para)) in new.filter(|(_, (line, _))| line.is_none()) {
            // Two new scenes with one heading are two scenes.
            if depth_of(para).is_none() && size_of(&para.text) >= 4 * ONE_WORD {
                let text = format!("{:?} {}", para.kind, plain(&para.text));
                rows.entry(text).or_default()[side].push(row);
            }
        }
    }
    let alone = rows
        .into_values()
        .filter_map(|rows| match rows.each_ref().map(Vec::as_slice) {
            [[first], [second]] => Some((*first, *second)),
            _ => None,
        });
    alone.collect()
}

/// Paragraphs of one side that make up one paragraph of the other: the later ones, and the whole.
#[derive(Default)]
struct Pieces {
    of_first: Vec<(usize, usize)>,
    of_second: Vec<(usize, usize)>,
}

/// Tells whether two paragraphs that are new on both sides may be the same one. Short lines are often
/// equal by accident: one line said by two people is two lines, and so are a new line and a piece of an
/// old one.
struct MayBeSame<'a> {
    sides: [&'a [Paragraph]; 2],
    ids_are_known: bool,
    /// The rows of the name and the heading over each paragraph.
    shelters: [Vec<Shelter>; 2],
    /// The old line that each paragraph is.
    line_of: [Vec<Option<usize>>; 2],
    /// Names of the first side, and those that the same characters have on the second.
    other_names: HashSet<[String; 2]>,
    /// The old paragraph that each piece was cut from.
    cut_from: [HashMap<usize, usize>; 2],
}

/// With this many words nobody writes the same line twice by accident.
const LONG_LINE: u32 = 6 * ONE_WORD;

impl<'a> MayBeSame<'a> {
    fn new(
        sides: [&'a [Paragraph]; 2],
        found: &[Matches; 2],
        ids_are_known: bool,
        lines: &[Line],
        line_of: &[Vec<Option<usize>>; 2],
    ) -> Self {
        // A character may have another name on each side.
        let names = lines.iter().filter_map(|line| {
            let paras = [&sides[0][line.at[0]?], &sides[1][line.at[1]?]];
            let is_name = paras.iter().all(|para| para.kind == ParaKind::Character);
            is_name.then(|| paras.map(name_in))
        });
        Self {
            other_names: names.filter(|names| names[0] != names[1]).collect(),
            sides,
            ids_are_known,
            shelters: sides.map(|paras| {
                let rows: Vec<usize> = (0..paras.len()).collect();
                shelters(paras, &rows)
            }),
            line_of: line_of.clone(),
            cut_from: [0, 1].map(|side| found[side].splits.iter().copied().collect()),
        }
    }

    fn check(&self, first: usize, second: usize, pairs: &[Option<usize>]) -> bool {
        let rows = [first, second];
        let paras = [0, 1].map(|side| &self.sides[side][rows[side]]);
        if self.ids_are_known && paras[0].id == paras[1].id {
            return true;
        }
        // The same words as a heading and as action are a scene and a line.
        let cut_from = [0, 1].map(|side| self.cut_from[side].get(&rows[side]));
        if paras[0].kind != paras[1].kind || cut_from[0] != cut_from[1] {
            return false;
        }
        if depth_of(paras[0]).is_some() {
            // Two new scenes with one heading are two scenes, unless they also begin the same.
            let begins = [0, 1].map(|side| {
                let below = self.sides[side][rows[side] + 1..].iter();
                let line = below.enumerate().find(|(_, para)| !is_blank(para));
                line.filter(|(_, para)| depth_of(para).is_none())
                    .map(|(count, _)| rows[side] + 1 + count)
            });
            return match begins {
                [Some(one), Some(other)] => pairs[other] == Some(one),
                [one, other] => one == other,
            };
        }
        let is_long = size_of(&paras[0].text) >= LONG_LINE;
        if !is_long && !self.are_in_same_scene(rows, pairs) && !self.are_in_same_run(rows, pairs) {
            return false;
        }
        let is_name = paras[0].kind == ParaKind::Character;
        if is_name || level_of(paras[0]) == SPOKEN {
            let name = |side: usize| {
                let name = self.shelters[side][rows[side]].over(SPOKEN);
                name.map_or_else(String::new, |name| name_in(&self.sides[side][name]))
            };
            let names = [name(0), name(1)];
            // The character may have a new name on one side. Then the speech is the same.
            let is_same_speech = || {
                let below = pairs.get(second + 1).copied().flatten();
                below == Some(first + 1) && self.check(first + 1, second + 1, pairs)
            };
            return names[0] == names[1]
                || self.other_names.contains(&names)
                || is_name && is_same_speech()
                || !is_name && is_long;
        }
        true
    }
}

impl MayBeSame<'_> {
    /// Whether the lines around two short ones are the same, up to one that is long or was there before.
    fn are_in_same_run(&self, [first, second]: [usize; 2], pairs: &[Option<usize>]) -> bool {
        let tells = |count: usize, is_below: bool| -> Option<bool> {
            let go = |row: usize| {
                if is_below {
                    Some(row + count)
                } else {
                    row.checked_sub(count)
                }
            };
            let (first, second) = (go(first)?, go(second)?);
            if pairs.get(second).copied().flatten() != Some(first) {
                return Some(false);
            }
            let old = self.line_of[0][first];
            let is_old = old.is_some() && old == self.line_of[1][second];
            let is_long = size_of(&self.sides[0][first].text) >= LONG_LINE;
            (is_old || is_long).then_some(true)
        };
        // A few lines are enough to look at. `None` means that the next one has to tell.
        [false, true].into_iter().any(|is_below| {
            let mut told = (1..=6).filter_map(|count| tells(count, is_below));
            told.next().unwrap_or(false)
        })
    }

    fn are_in_same_scene(&self, rows: [usize; 2], pairs: &[Option<usize>]) -> bool {
        let heading = [0, 1].map(|side| self.shelters[side][rows[side]].over(BLOCK));
        match heading {
            [Some(one), Some(other)] => {
                let old = [self.line_of[0][one], self.line_of[1][other]];
                old[0].is_some() && old[0] == old[1] || pairs[other] == Some(one)
            }
            [one, other] => one == other,
        }
    }
}

fn name_in(para: &Paragraph) -> String {
    plain(without_continued(&para.text))
}

fn pairs_by_id(one: &[Paragraph], other: &[Paragraph]) -> Vec<(usize, usize)> {
    let mut rows: Vec<_> = one
        .iter()
        .enumerate()
        .map(|(row, para)| (para.id, row))
        .collect();
    rows.sort_unstable();
    let row_of = |para: &Paragraph| {
        let found = rows.binary_search_by_key(&para.id, |(id, _)| *id);
        found.ok().map(|found| rows[found].1)
    };
    let pairs = other
        .iter()
        .enumerate()
        .filter_map(|(row, para)| Some((row_of(para)?, row)));
    pairs.collect()
}
