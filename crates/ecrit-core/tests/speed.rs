// SPDX-License-Identifier: GPL-3.0-or-later
//! Times are printed always and checked only in release builds:
//! `cargo test -p ecrit-core --release --test speed -- --nocapture --test-threads=1`
mod common;

use std::hint::black_box;
use std::time::{Duration, Instant};

use common::*;
use ecrit_core::Document;

/// Runs `work` many times and gives the median and the worst time.
fn time(times: usize, mut work: impl FnMut()) -> (Duration, Duration) {
    let mut taken: Vec<Duration> = (0..times)
        .map(|_| {
            let start = Instant::now();
            work();
            start.elapsed()
        })
        .collect();
    taken.sort_unstable();
    (taken[times / 2], taken[times - 1])
}

fn within(what: &str, taken: Duration, limit: Duration) {
    println!("{what}: {taken:?} (limit {limit:?})");
    if !cfg!(debug_assertions) {
        assert!(taken < limit, "{what} took {taken:?}, over {limit:?}");
    }
}

#[test]
fn taking_a_snapshot() {
    for (count, limit) in [(4_200, 200), (21_000, 1_000)] {
        let document = Document::new(DRAFT, long_script(count));
        let (median, _) = time(200, || {
            black_box(document.snapshot());
        });
        let what = format!("snapshot of {count} paragraphs, median");
        within(&what, median, Duration::from_micros(limit));
    }
}
