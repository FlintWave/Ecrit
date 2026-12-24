// SPDX-License-Identifier: GPL-3.0-or-later
//! Stands in for `core::range::Range`, which needs a newer Rust than ours. Unlike the ranges of `a..b`
//! it can be copied.

use std::ops::Index;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Range<T> {
    pub start: T,
    pub end: T,
}

impl<T> From<std::ops::Range<T>> for Range<T> {
    fn from(range: std::ops::Range<T>) -> Self {
        Self {
            start: range.start,
            end: range.end,
        }
    }
}

impl Index<Range<usize>> for str {
    type Output = str;

    fn index(&self, range: Range<usize>) -> &str {
        &self[range.start..range.end]
    }
}
