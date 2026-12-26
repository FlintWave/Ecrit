// SPDX-License-Identifier: GPL-3.0-or-later
//! Everything that stands in any of the versions, once. A line is one paragraph with its places in the
//! shared version and on both sides.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};

use super::likeness::{
    ONE_WORD, Strictness, depth_of, is_blank, is_spoken, size_of, text_that_counts,
    without_continued,
};
use super::matching::{self, Matches};
use super::moved::{self, Moved};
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
    /// For each side, a line that is gone there and an equal one near it that is joined, or that another one
    /// is joined to. Nobody knows which of the two it was.
    pub may_be_joined: [Vec<(usize, usize)>; 2],
    /// For each side, words that it has in another line than the shared version, by the numbers of the lines.
    pub moved: [Vec<Moved>; 2],
    /// The same, where the other side has that line in the same words.
    pub moved_on_both: [Vec<Moved>; 2],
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
        let is_unchanged = |side: &[Paragraph]| is_unchanged(old, side);
        let find = |side: &[Paragraph]| {
            if !ids_are_known && is_unchanged(side) {
                Ok(Matches::of_the_same(side.len()))
            } else {
                let strictness = if ids_are_known {
                    Strictness::WithIds
                } else {
                    Strictness::Usual
                };
                matching::find(old, side, &given(old, side), strictness, stop)
            }
        };
        let mut found = [find(sides[0])?, find(sides[1])?];
        if ids_are_known {
            prefer_what_both_have(old, sides, &mut found);
        }
        // If one side changed nothing, there is nothing that the other could have put elsewhere in vain.
        let mut moved = [vec![], vec![]];
        let mut moved_on_both = [vec![], vec![]];
        if !is_unchanged(sides[0]) && !is_unchanged(sides[1]) {
            moved = [0, 1].map(|side| moved::find(old, sides[side], &found[side].pairs));
            // A paragraph that both have has its words from neither of them.
            let texts = [0, 1].map(|side| -> HashSet<String> {
                let put_there = moved[1 - side].iter();
                let put_there = put_there.map(|moved| plain(&sides[1 - side][moved.to].text));
                let put_there: HashSet<String> = put_there.collect();
                let texts = sides[side].iter().filter(|_| !put_there.is_empty());
                let texts = texts.map(|para| plain(&para.text));
                texts.filter(|text| put_there.contains(text)).collect()
            });
            for side in [0, 1] {
                let is_on_both =
                    |moved: &Moved| texts[1 - side].contains(&plain(&sides[side][moved.to].text));
                (moved_on_both[side], moved[side]) = moved[side].drain(..).partition(is_on_both);
            }
        }
        if ids_are_known {
            forget_what_both_may_have_removed(old, sides, &mut found, &moved);
        }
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
            moved: [vec![], vec![]],
            moved_on_both: [vec![], vec![]],
        };
        let mut line_of = [0, 1].map(|side| found[side].pairs.clone());
        if !ids_are_known {
            for side in [0, 1] {
                match_next_to_neighbors(old, sides[side], &mut line_of[side]);
            }
        }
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
        for moved in [&mut moved, &mut moved_on_both] {
            for (side, moved) in moved.iter_mut().enumerate() {
                let of = &lines.of[side];
                moved.iter_mut().for_each(|moved| moved.to = of[moved.to]);
            }
        }
        lines.moved = moved;
        lines.moved_on_both = moved_on_both;
        // If one side changed nothing, everything is as the other one has it.
        if sides.into_iter().any(is_unchanged) {
            return Ok(lines);
        }
        lines.may_be_joined = [0, 1].map(|side| {
            let is_joined = &lines.is_joined[side];
            let wholes = found[side].joins.iter();
            let wholes = wholes.filter_map(|(_, whole)| lines.all[lines.of[side][*whole]].old);
            let wholes: HashSet<usize> = wholes.collect();
            let twin = |line: usize| {
                let mut near = line.saturating_sub(NEAR)..old.len().min(line + NEAR);
                let is_gone = lines.all[line].at[side].is_none() && !is_joined[line];
                let is_twin = |other: &usize| {
                    (is_joined[*other] || wholes.contains(other))
                        && plain(&old[*other].text) == plain(&old[line].text)
                };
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
        let is_same =
            |(first, second): &(usize, usize)| may_be_same.check(*first, *second, &both.pairs);
        let pairs: Vec<_> = pairs.filter(is_same).collect();
        // By words, one that stands between the same lines on both sides is the same one.
        let is_sure = |(first, second): (usize, usize)| {
            if how.ids_are_known {
                sides[0][first].id == sides[1][second].id
            } else {
                may_be_same.are_in_same_run([first, second], &both.pairs)
            }
        };
        self.unify_all(old, sides, line_of, pairs, found, &is_sure);
        let equal = equal_lines(sides, line_of);
        let equal = equal.into_iter().filter(is_same).collect();
        self.unify_all(old, sides, line_of, equal, found, &is_sure);
        Ok(Pieces {
            of_first: both.splits,
            of_second: both.joins,
        })
    }

    /// Takes pairs of paragraphs for the same ones. If one side only cut a line out and put it in again, and
    /// the other copied it, there are two of them. So equal lines are counted, and not more of them are
    /// taken for one than both have added or both have taken out. Neither is a piece that one side cut from an
    /// old line the same as what the other wrote.
    fn unify_all(
        &mut self,
        old: &[Paragraph],
        sides: [&[Paragraph]; 2],
        line_of: &mut [Vec<Option<usize>>; 2],
        pairs: Vec<(usize, usize)>,
        found: &[Matches; 2],
        is_sure: &dyn Fn((usize, usize)) -> bool,
    ) {
        let mut both_new: BTreeMap<EqualLines, Vec<(usize, usize)>> = BTreeMap::new();
        for (first, second) in pairs {
            let paras = [&sides[0][first], &sides[1][second]];
            let is_known = is_sure((first, second))
                || line_of[0][first].is_some()
                || line_of[1][second].is_some()
                || paras.iter().any(|para| is_blank(para));
            let [one, other] = paras.map(EqualLines::of);
            if is_known || one != other {
                self.unify(line_of, first, second);
            } else {
                both_new.entry(one).or_default().push((first, second));
            }
        }
        if both_new.is_empty() {
            return;
        }
        let changed = self.changed_lines(old, sides);
        both_new.retain(|line, _| {
            let is_long = size_of(&line.text) >= 3 * ONE_WORD;
            let text = format!(" {} ", line.text);
            let is_piece = [0, 1].map(|side| {
                let mut all = changed.iter().filter(|(_, on)| on[side]);
                is_long && all.any(|(was, _)| was.contains(&text))
            });
            is_piece[0] == is_piece[1]
        });
        let room = self.room_for_equal_lines(old, sides, found, &both_new);
        for (line, mut pairs) in both_new {
            let room = room.get(&line).copied().unwrap_or(0);
            // The same ones whichever side is the first: those that moved least. If two are the other way
            // round on the sides, neither or both.
            let order =
                |(first, second): &(usize, usize)| (first.abs_diff(*second), *first.min(second));
            pairs.sort_unstable_by_key(order);
            let next = pairs.get(room).map(order);
            pairs.truncate(room);
            for pair in pairs {
                if Some(order(&pair)) != next {
                    self.unify(line_of, pair.0, pair.1);
                }
            }
        }
    }

    /// The words of the old lines that say something else now or are gone, and on which sides that is so.
    fn changed_lines(
        &self,
        old: &[Paragraph],
        sides: [&[Paragraph]; 2],
    ) -> Vec<(String, [bool; 2])> {
        let lines = self.all.iter().zip(old).filter_map(|(line, was)| {
            let is_changed = [0, 1].map(|side| {
                let now = line.at[side].map(|row| &sides[side][row].text);
                now != Some(&was.text)
            });
            let text = || format!(" {} ", plain(&text_that_counts(was.kind, &was.text)));
            (is_changed != [false, false]).then(|| (text(), is_changed))
        });
        lines.collect()
    }

    /// How many of these new lines may be old ones of another kind, on each side. A heading that one side made
    /// action and put elsewhere is no line that it added.
    fn lines_of_another_kind(
        &self,
        old: &[Paragraph],
        side: &[Paragraph],
        wanted: &BTreeMap<EqualLines, Vec<(usize, usize)>>,
    ) -> HashMap<EqualLines, [usize; 2]> {
        let mut kinds: Vec<ParaKind> = vec![];
        for (row, _) in wanted.values().flatten() {
            if !kinds.contains(&side[*row].kind) {
                kinds.push(side[*row].kind);
            }
        }
        let mut changed: HashMap<EqualLines, [usize; 2]> = HashMap::new();
        for (line, was) in self.all.iter().zip(old) {
            let is_gone = line.at.map(|row| row.is_none());
            // If both did the same with it, both have the same line now.
            if is_gone[0] == is_gone[1] {
                continue;
            }
            for kind in kinds.iter().filter(|kind| **kind != was.kind) {
                let now = EqualLines::of_kind(*kind, &was.text);
                if wanted.contains_key(&now) {
                    changed.entry(now).or_default()[usize::from(is_gone[1])] += 1;
                }
            }
        }
        changed
    }

    /// How many new lines of each kind and text may be the same ones on both sides, so that no line that one
    /// side added on top of the others is gone.
    fn room_for_equal_lines(
        &self,
        old: &[Paragraph],
        sides: [&[Paragraph]; 2],
        found: &[Matches; 2],
        wanted: &BTreeMap<EqualLines, Vec<(usize, usize)>>,
    ) -> HashMap<EqualLines, usize> {
        let kind_changed = self.lines_of_another_kind(old, sides[0], wanted);
        let versions = [old, sides[0], sides[1]];
        let [old, one, other] = find_equal_lines(versions, &wanted.keys().collect());
        let sides = [one, other];
        let mut count: HashMap<&EqualLines, [usize; 3]> = HashMap::new();
        for (version, lines) in [&old, &sides[0], &sides[1]].into_iter().enumerate() {
            for line in lines.iter().flatten() {
                count.entry(line).or_default()[version] += 1;
            }
        }
        let mut room: HashMap<EqualLines, usize> = HashMap::new();
        for (line, [was, one, other]) in count {
            let changed = kind_changed.get(line).copied().unwrap_or_default();
            let more = [(one, changed[0]), (other, changed[1])];
            let more = more.map(|(now, changed)| now.saturating_sub(was + changed));
            room.insert(line.clone(), more[0].min(more[1]));
        }
        // One that was joined to another is still there.
        let joined = found.iter().flat_map(|found| &found.joins);
        let joined: HashSet<usize> = joined.map(|(gone, _)| *gone).collect();
        let mut taken: HashMap<&EqualLines, usize> = HashMap::new();
        for line in &self.all {
            let was = line.old.and_then(|row| old[row].as_ref());
            let now = [0, 1].map(|side| line.at[side].and_then(|row| sides[side][row].as_ref()));
            let is_gone =
                line.at == [None, None] && line.old.is_none_or(|row| !joined.contains(&row));
            if let Some(was) = was.filter(|_| is_gone) {
                *room.entry(was.clone()).or_default() += 1;
            }
            if let [Some(one), Some(other)] = now
                && one == other
                && was != Some(one)
            {
                *taken.entry(one).or_default() += 1;
            }
        }
        for (line, taken) in taken {
            if let Some(room) = room.get_mut(line) {
                *room = room.saturating_sub(taken);
            }
        }
        room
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
        self.moved.swap(0, 1);
        self.moved_on_both.swap(0, 1);
    }
}

/// A kind and the words of it. Lines that have the same are equal, whatever marks they have.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct EqualLines {
    kind: String,
    text: String,
}

impl EqualLines {
    pub fn of(para: &Paragraph) -> Self {
        Self::of_kind(para.kind, &para.text)
    }

    fn of_kind(kind: ParaKind, text: &str) -> Self {
        let text = match kind {
            ParaKind::Note | ParaKind::CutText => Cow::Borrowed(text),
            _ => without_brackets(text),
        };
        Self {
            kind: format!("{kind:?}"),
            text: plain(&text_that_counts(kind, &text)),
        }
    }

    /// Whether a text has these words and no others.
    pub fn are_all_of(&self, text: &str) -> bool {
        self.text == plain(&without_brackets(text))
    }

    /// How often these words stand in a text, among others.
    pub fn times_in(&self, text: &str) -> usize {
        if self.text.is_empty() {
            return 0;
        }
        let (text, words) = (
            format!(" {} ", plain(&without_brackets(text))),
            format!(" {} ", self.text),
        );
        let (mut at, mut times) = (0, 0);
        while let Some(start) = text[at..].find(&words) {
            times += 1;
            // The space behind them is also the one before the next.
            at += start + words.len() - 1;
        }
        times
    }

    fn start(&self) -> Option<char> {
        start_of(&self.text)
    }
}

/// A paragraph with a new ID may be an old one that was cut out and put in again, or that somebody wrote anew.
/// That matters only if the other side still has it. If that removed it, the new one is one more, and if that
/// has the new one, too, it is known which one it is.
fn forget_what_both_may_have_removed(
    old: &[Paragraph],
    sides: [&[Paragraph]; 2],
    found: &mut [Matches; 2],
    moved: &[Vec<Moved>; 2],
) {
    let has_line = [0, 1].map(|side| {
        let found = &found[side];
        let mut has_line = vec![false; old.len()];
        moved[side]
            .iter()
            .for_each(|moved| has_line[moved.from] = true);
        let lines = found.pairs.iter().flatten();
        lines.for_each(|line| has_line[*line] = true);
        found
            .joins
            .iter()
            .for_each(|(gone, _)| has_line[*gone] = true);
        has_line
    });
    let ids = sides.map(|side| side.iter().map(|para| para.id).collect::<HashSet<_>>());
    for (side, found) in found.iter_mut().enumerate() {
        for row in 0..found.pairs.len() {
            let id = sides[side][row].id;
            let is_new = |line: &usize| {
                let is_there = ids[1 - side].contains(&id);
                old[*line].id != id && (is_there || !has_line[1 - side][*line])
            };
            if let Some(line) = found.pairs[row].filter(is_new) {
                found.pairs[row] = None;
                found.splits.retain(|(_, whole)| *whole != line);
                found.joins.retain(|(_, whole)| *whole != row);
            }
        }
    }
}

/// Whether a side says the same as the shared version, line by line.
pub(super) fn is_unchanged(old: &[Paragraph], side: &[Paragraph]) -> bool {
    let is_same =
        |(old, new): (&Paragraph, &Paragraph)| old.kind == new.kind && old.text == new.text;
    side.len() == old.len() && old.iter().zip(side).all(is_same)
}

/// Where the shared version is not the newest one that both contain, both may have a paragraph that it does not
/// know. If that is an old line on one side, it is the same line on the other, and not an equal one beside it.
fn prefer_what_both_have(old: &[Paragraph], sides: [&[Paragraph]; 2], found: &mut [Matches; 2]) {
    let mut row_of = found.each_ref().map(|found| {
        let mut row_of = vec![None; old.len()];
        for (row, line) in found.pairs.iter().enumerate() {
            if let Some(line) = line {
                row_of[*line] = Some(row);
            }
        }
        row_of
    });
    for (first, second) in pairs_by_id(sides[0], sides[1]) {
        let rows = [first, second];
        let (side, line) = match [found[0].pairs[first], found[1].pairs[second]] {
            [Some(line), None] => (1, line),
            [None, Some(line)] => (0, line),
            _ => continue,
        };
        let Some(taken) = row_of[side][line] else {
            continue;
        };
        let [both, taken_for_it] = [rows[side], taken].map(|row| &sides[side][row]);
        if taken_for_it.id != old[line].id && EqualLines::of(both) == EqualLines::of(taken_for_it) {
            found[side].pairs.swap(rows[side], taken);
            row_of[side][line] = Some(rows[side]);
        }
    }
}

/// Which paragraphs of three versions are among some lines. Most need not be read for that.
pub(super) fn find_equal_lines(
    versions: [&[Paragraph]; 3],
    wanted: &HashSet<&EqualLines>,
) -> [Vec<Option<EqualLines>>; 3] {
    let starts: HashSet<Option<char>> = wanted.iter().map(|line| line.start()).collect();
    versions.map(|paras| {
        let lines = paras.iter().map(|para| {
            let start = start_of(&para.text);
            let may_be = starts.contains(&start) || matches!(start, Some('[' | '/'));
            let line = may_be.then(|| EqualLines::of(para));
            line.filter(|line| wanted.contains(line))
        });
        lines.collect()
    })
}

/// A few words that moved along with the line above or below them are hardly found by themselves. So where
/// an equal line is gone next to that one, it is the same. Names and headings go with what is under them,
/// and what somebody says goes with what is above it: [`matching`] has decided about those.
fn match_next_to_neighbors(old: &[Paragraph], side: &[Paragraph], line_of: &mut [Option<usize>]) {
    let mut is_there = vec![false; old.len()];
    line_of
        .iter()
        .flatten()
        .for_each(|line| is_there[*line] = true);
    let mut look = |row: usize, neighbor: Option<usize>, is_below: bool| {
        let next = neighbor.and_then(|row| line_of.get(row).copied().flatten());
        let line = next.and_then(|line| {
            if is_below {
                line.checked_sub(1)
            } else {
                Some(line + 1).filter(|line| *line < old.len())
            }
        });
        if let Some(line) = line
            && line_of[row].is_none()
            && !is_there[line]
            && !is_blank(&side[row])
            && side[row].kind != ParaKind::Character
            && depth_of(&side[row]).is_none()
            && !(is_below && is_spoken(side[row].kind))
            && old[line].kind == side[row].kind
            && EqualLines::of(&old[line]) == EqualLines::of(&side[row])
        {
            line_of[row] = Some(line);
            is_there[line] = true;
        }
    };
    (0..side.len()).for_each(|row| look(row, row.checked_sub(1), false));
    (0..side.len())
        .rev()
        .for_each(|row| look(row, Some(row + 1), true));
}

/// A text without its notes. In Fountain an empty line ends a note, so that the rest of it is text. Programs
/// that lay out a script anew make such lines, and it is the same note nevertheless.
fn without_brackets(text: &str) -> Cow<'_, str> {
    let mut text = Cow::Borrowed(text);
    for [open, close] in [["[[", "]]"], ["/*", "*/"]] {
        if !text.contains(open) {
            continue;
        }
        let mut left = String::with_capacity(text.len());
        let mut rest = &text[..];
        while let Some((before, inside)) = rest.split_once(open)
            && let Some((_, after)) = inside.split_once(close)
        {
            left += before;
            rest = after;
        }
        left += rest;
        text = Cow::Owned(left);
    }
    text
}

/// The first letter of a text, as [`plain`] gives it.
fn start_of(text: &str) -> Option<char> {
    let first = text.chars().find(|letter| !letter.is_whitespace())?;
    plain(first.encode_utf8(&mut [0; 4])).chars().next()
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
