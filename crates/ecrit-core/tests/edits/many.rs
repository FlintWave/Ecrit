// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs a check many times with different seeds. `ECRIT_ROUNDS` multiplies the work, `ECRIT_FROM` is the
//! first seed, and `ECRIT_ONE` the number of seeds when only a few are looked at. `ECRIT_SEEDS` is how many
//! failing seeds are printed for each check. `ECRIT_LENGTH` makes longer scripts, with as many edits for each
//! page. More of them fail the checks that something may fail now and then.

use std::collections::BTreeMap;
use std::sync::Mutex;

use super::number;

/// Which seeds failed each check.
pub type Failures = BTreeMap<&'static str, Vec<u64>>;

/// Runs a check for many seeds on several processors.
pub fn for_many(count: u64, check: impl Fn(u64) -> Vec<&'static str> + Sync) -> Failures {
    let from = number("ECRIT_FROM", 0);
    let count = match number("ECRIT_ONE", 0) {
        0 => count * number("ECRIT_ROUNDS", 1),
        one => one,
    };
    let next = Mutex::new(from..from + count);
    let failures: Mutex<Failures> = Mutex::default();
    std::thread::scope(|scope| {
        let threads = if number("ECRIT_ROUNDS", 1) > 1 { 8 } else { 2 };
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let Some(seed) = next.lock().unwrap().next() else {
                        break;
                    };
                    for name in check(seed) {
                        failures.lock().unwrap().entry(name).or_default().push(seed);
                    }
                }
            });
        }
    });
    let mut failures = failures.into_inner().unwrap();
    failures
        .values_mut()
        .for_each(|seeds| seeds.sort_unstable());
    for (name, seeds) in &failures {
        println!(
            "{name}: {} of {count}, {:?}",
            seeds.len(),
            &seeds[..seeds.len().min(number("ECRIT_SEEDS", 12) as usize)]
        );
    }
    failures
}

/// How often of 1,000 something may happen that nobody can decide. The few that CI runs have none.
pub fn rarely() -> f64 {
    if number("ECRIT_ROUNDS", 1) > 9 {
        0.3
    } else {
        0.0
    }
}

/// What may never happen, and what may happen in this many of a thousand scripts.
pub fn judge(failures: &Failures, count: u64, seldom: &[(&str, f64)]) {
    let count = if number("ECRIT_ONE", 0) == 0 {
        count * number("ECRIT_ROUNDS", 1)
    } else {
        return;
    };
    for (name, seeds) in failures.iter().filter(|(name, _)| !name.starts_with('(')) {
        let most = seldom.iter().find(|(other, _)| other == name);
        let most = most.map_or(0.0, |(_, most)| *most);
        let of_1000 = 1000.0 * seeds.len() as f64 / count as f64;
        assert!(of_1000 <= most, "{name}: {of_1000} of 1,000, {seeds:?}");
    }
}
