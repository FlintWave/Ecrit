// SPDX-License-Identifier: GPL-3.0-or-later
//! Puts the lines of all versions in one order.
//!
//! The row starts as the first side. What only the shared version still has goes back in where it stood.
//! Then the second side is gone through from the top: what is new there, or was moved there, goes behind the
//! line that it follows on that side. As every step is one move in one row, nothing can end up twice, or in
//! a circle, and a side that changed nothing leaves the row as it is.
//!
//! A line of a speech stays in its speech, and anything else in its scene, however the other side changed
//! those. A line that was moved takes along what only the other side put behind it.

use super::likeness::is_blank;
use super::lines::Lines;
use super::script::{BLOCK, LEVELS, SCENE, Shelter, level_of, shelters};
use crate::paragraph::Paragraph;

/// Where lines and a heading changed places, the lines moved. The scene stands under its heading.
const WEIGHT_OF_HEADING: u32 = 40;
const WEIGHT_OF_LINE: u32 = 2;
const WEIGHT_OF_BLANK: u32 = 1;

pub(super) struct Order {
    /// All lines, also those that do not stand in the combined script.
    pub row: Vec<usize>,
    /// The lines that each side moved.
    pub moved: [Vec<bool>; 2],
}

pub(super) fn put_in_order(old: &[Paragraph], sides: [&[Paragraph]; 2], lines: &Lines) -> Order {
    let count = lines.all.len();
    let old_row: Vec<usize> = (0..old.len()).collect();
    let moved = [0, 1].map(|side| moved_lines(old, &lines.of[side], count));

    let spread = |order: &[usize], paras: &[Paragraph]| {
        let mut spread = vec![Shelter::default(); count];
        for (line, shelter) in order.iter().zip(shelters(paras, order)) {
            spread[*line] = shelter;
        }
        spread
    };
    let in_old = spread(&old_row, old);
    let on = [0, 1].map(|side| spread(&lines.of[side], sides[side]));
    // Whether a side took a line out of the speech, scene or page that a line of this level would be in.
    let was_taken_away = |side: usize, line: usize, level: usize| {
        moved[side][line]
            && (level == SCENE || on[side][line].over(level) != in_old[line].over(level))
    };
    // Whether a side left a line right below the one that it stood below in the shared version.
    let follows_its_neighbor = |side: usize, line: usize| {
        let above = |order: &[usize], at: usize| at.checked_sub(1).map(|above| order[above]);
        let at = lines.all[line].at[side].unwrap_or(0);
        above(&lines.of[side], at) == above(&old_row, line)
    };

    let paras = |line: usize| {
        let on_first = lines.all[line].at[0].map(|row| &sides[0][row]);
        on_first.or(lines.all[line].old.map(|row| &old[row]))
    };
    let mut row = Row::new(count, &lines.of[0]);
    let level = |line| paras(line).map_or(BLOCK, level_of);
    row.level = (0..count).map(level).collect();

    row.weave(Weave {
        other: &old_row,
        level: &|line| level_of(&old[line]),
        stays: &|_| true,
        // What the first side moved is not where the shared version had it.
        was_taken_away: &|line, level| was_taken_away(0, line, level),
        was_put_here: &|line| moved[0][line],
        goes_along: &|_, _| false,
    });
    row.weave(Weave {
        other: &lines.of[1],
        level: &|line| lines.all[line].at[1].map_or(BLOCK, |row| level_of(&sides[1][row])),
        // Where both moved a line, the first side's place counts, unless it only moved along there.
        stays: &|line| {
            !moved[1][line]
                || moved[0][line]
                    && !(follows_its_neighbor(0, line) && !follows_its_neighbor(1, line))
        },
        was_taken_away: &|line, level| was_taken_away(0, line, level),
        was_put_here: &|line| moved[0][line],
        goes_along: &|line, level| level != SCENE && !was_taken_away(1, line, level),
    });
    Order {
        row: row.to_list(),
        moved,
    }
}

/// What is known about a version that is woven into the row. All of these are asked about a line, and
/// some about a level.
struct Weave<'a> {
    /// Its lines, from the top.
    other: &'a [usize],
    level: &'a dyn Fn(usize) -> usize,
    /// Whether a line that is in the row already stays where it is.
    stays: &'a dyn Fn(usize) -> bool,
    /// Whether the row has the line in another speech, scene or page, so that nothing new follows it there.
    was_taken_away: &'a dyn Fn(usize, usize) -> bool,
    was_put_here: &'a dyn Fn(usize) -> bool,
    /// Whether something of this level that stands only in the row goes along with the line above it.
    goes_along: &'a dyn Fn(usize, usize) -> bool,
}

/// Lines in a row, linked to their neighbors. One more place stands for the start and the end.
pub(super) struct Row {
    below: Vec<usize>,
    above: Vec<usize>,
    is_in: Vec<bool>,
    level: Vec<usize>,
    edge: usize,
}

impl Row {
    pub fn new(count: usize, order: &[usize]) -> Self {
        let mut row = Self {
            below: vec![count; count + 1],
            above: vec![count; count + 1],
            is_in: vec![false; count],
            level: vec![],
            edge: count,
        };
        for line in order {
            row.put(*line, *line, row.above[row.edge]);
        }
        row
    }

    fn to_list(&self) -> Vec<usize> {
        let next = |line: &usize| Some(self.below[*line]).filter(|line| *line != self.edge);
        std::iter::successors(next(&self.edge), next).collect()
    }

    /// Puts everything from `first` to `last` right below a line.
    pub fn put(&mut self, first: usize, last: usize, above: usize) {
        let below = self.below[above];
        (self.below[above], self.above[first]) = (first, above);
        (self.below[last], self.above[below]) = (below, last);
        self.is_in[first] = true;
    }

    pub fn take_out(&mut self, first: usize, last: usize) {
        let (above, below) = (self.above[first], self.below[last]);
        self.below[above] = below;
        self.above[below] = above;
    }

    /// The line above, or the number of lines if this is the first.
    pub fn above(&self, line: usize) -> usize {
        self.above[line]
    }

    fn weave(&mut self, with: Weave<'_>) {
        let mut is_other = vec![false; self.is_in.len()];
        with.other.iter().for_each(|line| is_other[*line] = true);
        // For each level, the last line above that something new of this level can follow.
        let mut above = [self.edge; LEVELS];
        for &line in with.other {
            let stays = self.is_in[line] && (with.stays)(line);
            if !stays {
                let level = (with.level)(line);
                let mut last = line;
                if self.is_in[line] {
                    let goes_along = |next: &usize| {
                        *next != self.edge
                            && !is_other[*next]
                            && (with.goes_along)(line, self.level[*next])
                    };
                    while let Some(next) = Some(self.below[last]).filter(goes_along) {
                        last = next;
                    }
                }
                // It goes behind everything that only the row has there, as long as that is part of the
                // same speech, scene or page.
                let mut to = above[level];
                loop {
                    let next = self.below[to];
                    if next == self.edge
                        || next == line
                        || self.level[next] < level
                        || is_other[next] && !(with.was_put_here)(next)
                    {
                        break;
                    }
                    to = next;
                }
                if self.is_in[line] {
                    self.take_out(line, last);
                }
                self.put(line, last, to);
                self.level[line] = level;
            }
            for (level, above) in above.iter_mut().enumerate() {
                if !stays || !(with.was_taken_away)(line, level) {
                    *above = line;
                }
            }
        }
    }
}

/// The lines of the shared version that do not keep their order on a side: all but the heaviest of the
/// rows that do.
pub(super) fn moved_lines(old: &[Paragraph], order: &[usize], count: usize) -> Vec<bool> {
    let weight = |line: usize| match &old[line] {
        para if level_of(para) < BLOCK => WEIGHT_OF_HEADING,
        para if is_blank(para) => WEIGHT_OF_BLANK,
        _ => WEIGHT_OF_LINE,
    };
    let known: Vec<usize> = order
        .iter()
        .copied()
        .filter(|line| *line < old.len())
        .collect();
    // The heaviest row that ends at or above each old place, as a tree of partial maxima: its weight, and
    // where in `known` it ends.
    let mut heaviest: Vec<(u32, Option<usize>)> = vec![(0, None); old.len() + 1];
    let mut before = vec![None; known.len()];
    let mut best = (0, None);
    for (n, line) in known.iter().enumerate() {
        let mut above = (0, None);
        let mut at = *line;
        while at > 0 {
            if heaviest[at].0 > above.0 {
                above = heaviest[at];
            }
            at &= at - 1;
        }
        before[n] = above.1;
        let here = (above.0 + weight(*line), Some(n));
        if here.0 > best.0 {
            best = here;
        }
        let mut at = line + 1;
        while at <= old.len() {
            if here.0 > heaviest[at].0 {
                heaviest[at] = here;
            }
            at += at & at.wrapping_neg();
        }
    }
    let mut moved = vec![false; count];
    known.iter().for_each(|line| moved[*line] = true);
    let mut at = best.1;
    while let Some(n) = at {
        moved[known[n]] = false;
        at = before[n];
    }
    moved
}
