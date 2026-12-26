// SPDX-License-Identifier: GPL-3.0-or-later
//! Sets of edit numbers. Nearly all of them follow each other, so a set is a list of runs.

use std::fmt;
use std::str::FromStr;

/// No number of an edit, a version or a row is higher. So one more can always be added, SQLite can hold it, and
/// every program that reads JSON knows it exactly.
pub const HIGHEST: u64 = (1 << 53) - 1;

/// Runs of numbers, from the lowest up. No two of them touch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Numbers(Vec<(u64, u64)>);

impl Numbers {
    /// Adds every number from the first up to and including the last.
    pub fn add(&mut self, first: u64, last: u64) {
        if last < first {
            return;
        }
        // The runs that the new one touches become one with it.
        let from = self
            .0
            .partition_point(|run| run.1 < first.saturating_sub(1));
        let to = self
            .0
            .partition_point(|run| run.0 <= last.saturating_add(1));
        let touched = &self.0[from..to];
        let first = touched.first().map_or(first, |run| run.0.min(first));
        let last = touched.last().map_or(last, |run| run.1.max(last));
        self.0.splice(from..to, [(first, last)]);
    }

    pub fn add_all(&mut self, others: &Self) {
        // One after the other, each would move all that are behind it.
        let mut runs = std::mem::take(&mut self.0);
        runs.extend(&others.0);
        runs.sort();
        for (first, last) in runs {
            match self.0.last_mut() {
                Some(run) if first <= run.1.saturating_add(1) => run.1 = run.1.max(last),
                _ => self.0.push((first, last)),
            }
        }
    }

    pub fn holds(&self, number: u64) -> bool {
        self.holds_any(number, number)
    }

    /// Whether any number from the first up to and including the last is in here.
    pub fn holds_any(&self, first: u64, last: u64) -> bool {
        let at = self.0.partition_point(|run| run.1 < first);
        self.0.get(at).is_some_and(|run| run.0 <= last)
    }

    /// The numbers from the first up to and including the last that are not in here.
    pub fn missing(&self, first: u64, last: u64) -> Self {
        let mut missing = vec![];
        let mut next = first;
        // Lists can be long, and this is asked for every run of another one.
        let at = self.0.partition_point(|run| run.1 < first);
        for &(from, to) in &self.0[at..] {
            if from > last {
                break;
            }
            if from > next {
                missing.push((next, from - 1));
            }
            if to >= last {
                return Self(missing);
            }
            next = to + 1;
        }
        if next <= last {
            missing.push((next, last));
        }
        Self(missing)
    }

    /// The highest number up to one that is in here and in the other too.
    pub fn last_in_both(&self, other: &Self, to: u64) -> Option<u64> {
        let last_run = |numbers: &Self, to| {
            let behind = numbers.0.partition_point(|run| run.0 <= to);
            let run = behind.checked_sub(1).map(|at| numbers.0[at]);
            run.map(|(first, last)| (first, last.min(to)))
        };
        let mut to = to;
        loop {
            let (first, last) = last_run(self, to)?;
            let (_, own) = last_run(other, last)?;
            if own >= first {
                return Some(own);
            }
            to = own;
        }
    }

    /// Those of them that are higher than a number.
    pub fn after(&self, number: u64) -> Self {
        let runs = self.0.iter().filter(|run| run.1 > number);
        Self(runs.map(|run| (run.0.max(number + 1), run.1)).collect())
    }

    /// Those that are in here and not in the other.
    pub fn without(&self, other: &Self) -> Self {
        let runs = self
            .0
            .iter()
            .map(|(first, last)| other.missing(*first, *last));
        Self(runs.flat_map(|runs| runs.0).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn count(&self) -> u64 {
        self.0.iter().map(|(first, last)| last - first + 1).sum()
    }

    pub fn last(&self) -> Option<u64> {
        self.0.last().map(|run| run.1)
    }

    pub fn runs(&self) -> &[(u64, u64)] {
        &self.0
    }
}

/// As in `12-15 700-700`.
impl fmt::Display for Numbers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let runs = self.0.iter().map(|(first, last)| format!("{first}-{last}"));
        f.write_str(&runs.collect::<Vec<_>>().join(" "))
    }
}

/// Text that is no list of runs, from the lowest up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoNumbers;

impl FromStr for Numbers {
    type Err = NoNumbers;

    fn from_str(text: &str) -> Result<Self, NoNumbers> {
        let mut numbers = Self::default();
        for run in text.split_ascii_whitespace() {
            let (first, last) = run.split_once('-').ok_or(NoNumbers)?;
            let number = |text: &str| text.parse::<u64>().map_err(|_| NoNumbers);
            let (first, last) = (number(first)?, number(last)?);
            // In any other order it would take for ever to put a long list together.
            let is_next = numbers.last().is_none_or(|before| before < first);
            if !is_next || last < first || last > HIGHEST {
                return Err(NoNumbers);
            }
            numbers.add(first, last);
        }
        Ok(numbers)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    const SOON: Duration = Duration::from_secs(5);

    #[test]
    fn runs_that_touch_become_one() {
        let mut numbers = Numbers::default();
        for (first, last) in [(10, 12), (20, 20), (14, 15), (9, 8), (13, 13), (1, 1)] {
            numbers.add(first, last);
        }
        assert_eq!(numbers.runs(), [(1, 1), (10, 15), (20, 20)]);
        numbers.add(0, 30);
        assert_eq!(numbers.runs(), [(0, 30)]);
        numbers.add(u64::MAX, u64::MAX);
        assert_eq!(numbers.last(), Some(u64::MAX));
        let missing = numbers.missing(25, u64::MAX);
        assert_eq!(missing.runs(), [(31, u64::MAX - 1)]);
    }

    /// A list from a damaged file can be very long, and the app waits for the answer. Going through the whole other
    /// list for every run took minutes.
    #[test]
    fn long_lists_take_no_time() {
        let every = |start: u64| {
            let runs = (0..400_000).map(|n| (start + 4 * n, start + 4 * n));
            Numbers(runs.collect())
        };
        let (one, other) = (every(1), every(3));
        let begun = Instant::now();
        assert_eq!(one.without(&other), one);
        assert!(begun.elapsed() < SOON, "{:?}", begun.elapsed());
        let begun = Instant::now();
        let mut both = one.clone();
        both.add_all(&other);
        assert!(begun.elapsed() < SOON, "{:?}", begun.elapsed());
        assert_eq!(both.count(), 800_000);
        assert_eq!(both.without(&one), other);
    }

    #[test]
    fn they_do_what_a_plain_set_does() {
        let mut state = 7_u64;
        let mut random = |limit: u64| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (state >> 33) % limit
        };
        for _ in 0..300 {
            let (mut numbers, mut plain) = (Numbers::default(), [false; 40]);
            for _ in 0..random(8) {
                let first = random(40);
                let last = (first + random(9)).min(39);
                numbers.add(first, last);
                plain[first as usize..=last as usize].fill(true);
            }
            let (from, to) = (random(20), 20 + random(20));
            let missing = numbers.missing(from, to);
            for n in 0..40 {
                assert_eq!(numbers.holds(n), plain[n as usize]);
                let is_missing = (from..=to).contains(&n) && !plain[n as usize];
                assert_eq!(missing.holds(n), is_missing);
            }
            let is_any = plain[from as usize..=to as usize].contains(&true);
            assert_eq!(numbers.holds_any(from, to), is_any);
            assert_eq!(
                numbers.count() as usize,
                plain.iter().filter(|x| **x).count()
            );
            for (n, there) in plain.iter().enumerate() {
                let is_after = n as u64 > from;
                assert_eq!(numbers.after(from).holds(n as u64), *there && is_after);
                let without = numbers.without(&missing);
                assert_eq!(without, numbers, "nothing that is missing is there");
            }
            let (other, to) = (Numbers(vec![(3, 5), (9, 9), (20, 31)]), random(40));
            let both = |n: &u64| plain[*n as usize] && other.holds(*n);
            let (rest, mut all_of) = (numbers.without(&other), numbers.clone());
            all_of.add_all(&other);
            for n in 0..40 {
                let is_there = plain[n as usize];
                assert_eq!(rest.holds(n), is_there && !other.holds(n));
                assert_eq!(all_of.holds(n), is_there || other.holds(n));
            }
            assert!(all_of.0.windows(2).all(|two| two[0].1 + 1 < two[1].0));
            assert_eq!(numbers.last_in_both(&other, to), (0..=to).rev().find(both));
            let all = Numbers(vec![(0, 39)]);
            assert_eq!(all.without(&numbers), numbers.missing(0, 39));
            assert_eq!(numbers.to_string().parse(), Ok(numbers));
        }
        assert_eq!("".parse(), Ok(Numbers::default()));
        let highest = format!("1-{}", HIGHEST + 1);
        for wrong in [
            "1", "1-", "a-b", "-", "1-2,3-4", "3-4 1-2", "1-2 2-3", "2-1", &highest,
        ] {
            assert_eq!(wrong.parse::<Numbers>(), Err(NoNumbers));
        }
    }
}
