// SPDX-License-Identifier: GPL-3.0-or-later
//! How long the writer waits when an edit is handed over, and what the edits take in memory while the disk
//! is gone. The figures are here to be read:
//! `cargo test --release --test keeper_speed <name> -- --nocapture`. With `ECRIT_TIMES=30` it is an hour of
//! fast typing. Those of the memory are only right when one test runs alone.
mod common;

use std::time::{Duration, Instant};

use common::core::{Writer, long_script};
use common::desk::{Desk, Does, LONG};
use common::times;
use ecrit_core::Origin;
use ecrit_store::history::keeper::Pace;

/// Letters in a minute of fast typing.
const MINUTE: usize = 600;

fn figures(name: &str, mut taken: Vec<Duration>) {
    taken.sort();
    let at = |part: usize| taken[(taken.len() - 1) * part / 1_000].as_secs_f64() * 1e6;
    println!(
        "{name}: median {:.1} µs, 99th percentile {:.1} µs, 99.9th {:.1} µs, worst {:.1} µs",
        at(500),
        at(990),
        at(999),
        at(1_000)
    );
}

/// The memory that this process has, in megabytes, where the system tells.
fn memory() -> f64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find(|line| line.starts_with("VmRSS:"));
    let kilobytes = line.and_then(|line| line.split_whitespace().nth(1)?.parse::<f64>().ok());
    kilobytes.unwrap_or_default() / 1_024.0
}

fn hand_over_on(does: Does) {
    let mut desk = Desk::with("speed", 1, Pace::default(), long_script(4_200));
    desk.flush().unwrap();
    desk.disk.does(does);
    let mut taken = vec![];
    let minutes = 2 * times() as usize;
    let start = memory();
    for n in 0..minutes * MINUTE {
        let last = desk.writer.session.records().len();
        desk.writer.types(["a", "b", " "][n % 3]);
        let record = &desk.writer.session.records()[last];
        let kept = desk.kept.as_ref().unwrap();
        let before = Instant::now();
        kept.hand_over(record).unwrap();
        taken.push(before.elapsed());
    }
    figures(&format!("handing over, on a disk that {does:?}"), taken);
    let typed = memory();
    let line = "The rain has not stopped since morning, and nobody says why.\n";
    desk.writer
        .put(&line.repeat(86_000), Origin::Paste)
        .unwrap();
    let record = desk.writer.session.records().last().unwrap();
    let before = Instant::now();
    desk.kept.as_ref().unwrap().hand_over(record).unwrap();
    println!(
        "  5 MB pasted: {:.1} µs. {minutes} minutes of typing take {:.1} MB, the paste {:.1} MB",
        before.elapsed().as_secs_f64() * 1e6,
        typed - start,
        memory() - typed,
    );
    assert_eq!(
        desk.standing().handed_over as usize,
        minutes * MINUTE + 1,
        "all of it was handed over while the disk did what it does"
    );
    assert!(desk.standing().flushed == 0 || does == Does::Works);
    desk.disk.does(Does::Works);
    let before = Instant::now();
    desk.flush().unwrap();
    println!("  all is on the disk after {:.0?}", before.elapsed());
    desk.keeper.close(LONG).unwrap();
}

#[test]
fn handing_over_is_quick() {
    hand_over_on(Does::Works);
}

#[test]
fn handing_over_is_as_quick_when_the_disk_hangs() {
    hand_over_on(Does::Hangs);
}

/// The control: what the same edits take in memory without a history.
#[test]
fn a_session_alone() {
    let start = memory();
    let mut alone = Writer::new(long_script(4_200));
    for n in 0..2 * times() as usize * MINUTE {
        alone.types(["a", "b", " "][n % 3]);
    }
    println!("the session alone: {:.1} MB", memory() - start);
}
