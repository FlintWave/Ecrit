// SPDX-License-Identifier: GPL-3.0-or-later
//! Combining may take a moment in the background, but never minutes, whatever the script looks like. The
//! limits are far above what was measured, so that they hold in a debug build on a slow machine.
//!
//! `cargo test -p ecrit-core --release --test combine_speed -- --nocapture` prints the times.
mod common;
mod edits;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use common::{Random, para};
use ecrit_core::combine::{Stopped, Version, combine, commands, match_paras};
use ecrit_core::{ParaKind, Session};
use edits::made::made_script;
use edits::triples::{combined, run, version};
use edits::{Edit, Editor, Material, Script, script};

/// A script of about this many paragraphs.
fn long_script(count: usize, seed: u64) -> Script {
    let mut random = Random(seed);
    let mut shape = made_script(count / 14, &mut random);
    while shape.len() < count {
        shape.extend(made_script(20, &mut random));
    }
    shape.truncate(count);
    script(&shape, &mut random)
}

fn worked_on(start: &Script, times: usize, seed: u64) -> Script {
    let mut random = Random(seed);
    let material = Material::new(&made_script(60, &mut random));
    let mut editor = Editor::new(start, &material, random);
    editor.edit(times);
    editor.script
}

/// Combines, and takes the result into a live script. Gives the time for each.
fn measure(name: &str, shared: &Script, one: &Script, other: &Script) -> [Duration; 4] {
    let start = Instant::now();
    let result = combined(Some(shared), one, other, false);
    let combining = start.elapsed();
    let mut typed = one.clone();
    typed[one.len() / 2].text += " typed since";
    let typed = Session::new(typed).snapshot();
    let start = Instant::now();
    commands(&typed, &result).unwrap();
    let joining = start.elapsed();
    let mut session = Session::new(one.clone());
    let snapshot = session.snapshot();
    let start = Instant::now();
    let changes = commands(&snapshot, &result).unwrap().commands;
    let planning = start.elapsed();
    let count = changes.len();
    let start = Instant::now();
    assert!(changes.is_empty() || run(&mut session, changes));
    let applying = start.elapsed();
    println!(
        "{name:<28} {:>6} paragraphs: combine {combining:>9.1?}, plan {planning:>9.1?}, after typing {joining:>9.1?}, {count:>6} commands {applying:>9.1?}",
        one.len()
    );
    [combining, joining, planning, applying]
}

fn shuffled(script: &Script, random: &mut Random) -> Script {
    let mut script = script.clone();
    for n in (1..script.len()).rev() {
        script.swap(n, random.below(n + 1));
    }
    script
}

fn is_long_series() -> bool {
    !cfg!(debug_assertions)
}

#[test]
fn time_for_scripts_of_all_sorts() {
    let sizes: &[usize] = if is_long_series() {
        &[4_200, 21_000]
    } else {
        &[4_200]
    };
    for &size in sizes {
        let shared = long_script(size, 1);
        let evening = worked_on(&shared, 40, 2);
        let other_evening = worked_on(&shared, 40, 3);
        let draft = worked_on(&shared, 600 * size / 4_200, 4);
        let stranger = long_script(size, 5);
        let mut random = Random(6);
        let shuffled = shuffled(&shared, &mut random);
        let material = Material::new(&made_script(9, &mut random));
        let mut anew = Editor::new(&shared, &material, Random(8));
        anew.apply(Edit::LayOutAnew);
        let one_line: Script = (0..size as u128)
            .map(|n| para(n + 1, ParaKind::Action, "The lamp turns."))
            .collect();
        let mut more_lines = one_line.clone();
        more_lines.drain(size / 3..size / 2);
        let cases = [
            ("the same", &shared, &shared, &shared),
            (
                "an evening on both sides",
                &shared,
                &evening,
                &other_evening,
            ),
            ("a new draft", &shared, &evening, &draft),
            ("another script entirely", &shared, &shared, &stranger),
            ("all lines shuffled", &shared, &shared, &shuffled),
            ("laid out anew", &shared, &evening, &anew.script),
            ("one line repeated", &one_line, &one_line, &more_lines),
        ];
        // About thirty times what it took in a debug build at 4,200 paragraphs.
        let most = Duration::from_secs(30);
        for (name, shared, one, other) in cases {
            for time in measure(name, shared, one, other) {
                assert!(time < most, "{name}: {time:?}");
            }
        }
    }
}

/// There is no limit on size. Every line is there, however many there are and wherever they went.
#[test]
fn nothing_is_left_out_of_a_very_large_script() {
    let size = if is_long_series() { 100_000 } else { 10_000 };
    let shared = long_script(size, 1);
    let other = shuffled(&shared, &mut Random(6));
    let mut one = shared.clone();
    one[size / 2].text += " And more.";
    for ids_are_known in [true, false] {
        let result = combined(Some(&shared), &one, &other, ids_are_known);
        // A speech that was taken away from its name gets the name once more.
        let texts = |script: &Script| {
            let lines = script
                .iter()
                .filter(|para| para.kind != ParaKind::Character);
            let mut texts: Vec<String> = lines.map(|para| para.text.clone()).collect();
            texts.sort_unstable();
            texts
        };
        // By words alone "Yes." in another place is another line, so there may be more.
        let (wanted, found) = (texts(&one), texts(&result.paras));
        let is_there = |text: &String| found.binary_search(text).is_ok();
        assert!(wanted.iter().all(is_there));
        assert!(found.len() >= wanted.len());
        assert!(!ids_are_known || found == wanted);
    }
}

#[test]
fn a_line_repeated_twenty_thousand_times_and_a_very_long_paragraph() {
    let one_line: Script = (0..20_000)
        .map(|n| para(n + 1, ParaKind::Dialogue, "Yes."))
        .collect();
    let mut fewer = one_line.clone();
    fewer.truncate(19_000);
    let start = Instant::now();
    let stop = AtomicBool::new(false);
    match_paras(&one_line, &fewer, &stop).unwrap();
    let result = combined(Some(&one_line), &one_line, &fewer, false);
    assert_eq!(result.paras.len(), 19_000);
    println!("a line 20,000 times: {:?}", start.elapsed());

    let long = |word: &str| "the lamp turns over the water and ".repeat(6_000) + word;
    let versions = ["", "now", "later"].map(|word| vec![para(1, ParaKind::Action, &long(word))]);
    let start = Instant::now();
    let result = combined(Some(&versions[0]), &versions[1], &versions[2], false);
    assert_eq!(result.paras.len(), 2);
    println!("a paragraph of 42,000 words: {:?}", start.elapsed());
    assert!(start.elapsed() < Duration::from_secs(20));
}

/// Prose has long paragraphs that share many small words, and that is much to compare.
#[test]
fn two_novels_that_have_nothing_in_common() {
    let count = if is_long_series() { 400 } else { 100 };
    let novel = |seed: u64| -> Script {
        let mut random = Random(seed);
        let words = made_script(120, &mut random);
        let words: Vec<&str> = words.iter().flat_map(|(_, text)| text.split(' ')).collect();
        let text = |random: &mut Random| {
            let words = (0..600).map(|_| *random.pick(&words));
            words.collect::<Vec<_>>().join(" ")
        };
        (1..=count)
            .map(|n| para(n, ParaKind::Action, &text(&mut random)))
            .collect()
    };
    let (one, other) = (novel(1), novel(2));
    let start = Instant::now();
    let result = combined(Some(&one), &one, &other, false);
    println!("two novels: {:?}", start.elapsed());
    assert_eq!(result.paras.len() as u128, count);
    assert!(start.elapsed() < Duration::from_secs(60));

    // It can be stopped in the middle of that.
    let stop = AtomicBool::new(false);
    let late = std::thread::scope(|scope| {
        let work = scope.spawn(|| {
            let result = match_paras(&one, &other, &stop);
            (result.is_err(), Instant::now())
        });
        std::thread::sleep(Duration::from_millis(50));
        let told = Instant::now();
        stop.store(true, Ordering::Relaxed);
        let (was_stopped, ended) = work.join().unwrap();
        was_stopped.then(|| ended.saturating_duration_since(told))
    });
    println!("stopped after {late:?}");
    assert!(late.is_none_or(|late| late < Duration::from_secs(5)));
}

#[test]
fn a_single_paragraph_of_millions_of_words() {
    let long = |word: &str| "a b ".repeat(700_000) + word;
    let versions = ["", "now"].map(|word| vec![para(1, ParaKind::Action, &long(word))]);
    let start = Instant::now();
    let result = combined(Some(&versions[0]), &versions[0], &versions[1], false);
    assert_eq!(result.paras[0].text, versions[1][0].text);
    println!("a paragraph of 1,400,000 words: {:?}", start.elapsed());
}

#[test]
fn the_work_stops_when_it_is_told_to() {
    let shared = long_script(4_200, 1);
    let versions = [
        &shared,
        &worked_on(&shared, 300, 2),
        &worked_on(&shared, 300, 3),
    ];
    let [shared, one, other] = versions.map(|paras| version(paras, false));
    let stop = AtomicBool::new(true);
    assert_eq!(
        combine(Some(&shared), &one, &other, &stop).err(),
        Some(Stopped)
    );
    assert_eq!(
        match_paras(&shared.paras, &one.paras, &stop).err(),
        Some(Stopped)
    );

    // It looks often enough to stop soon after.
    let stop = AtomicBool::new(false);
    let go = |stop: &AtomicBool| combine(Some(&shared), &one, &other, stop).map(|_| ());
    let start = Instant::now();
    go(&stop).unwrap();
    let whole = start.elapsed();
    let late = std::thread::scope(|scope| {
        let work = scope.spawn(|| {
            let result = go(&stop);
            (result, Instant::now())
        });
        std::thread::sleep(whole / 4);
        let told = Instant::now();
        stop.store(true, Ordering::Relaxed);
        let (result, ended) = work.join().unwrap();
        result.err().map(|_| ended.saturating_duration_since(told))
    });
    println!("whole {whole:?}, stopped after {late:?}");
    // On a busy machine it may have been done by then. That is fine, too.
    assert!(late.is_none_or(|late| late < whole.max(Duration::from_millis(500))));
}

#[test]
fn nothing_at_all_is_a_script_too() {
    let nothing = Version::default();
    let some = version(&[para(1, ParaKind::Action, "Rain.")], false);
    let stop = AtomicBool::new(false);
    let go = |shared, one, other| combine(shared, one, other, &stop).unwrap().paras.len();
    assert_eq!(go(None, &nothing, &nothing), 0);
    assert_eq!(go(None, &some, &nothing), 1);
    assert_eq!(go(Some(&nothing), &nothing, &some), 1);
    assert_eq!(go(Some(&some), &some, &nothing), 0);
    assert_eq!(go(Some(&some), &nothing, &nothing), 0);
    // A script always has a paragraph, so an empty one stays when everything was removed.
    let mut session = Session::new(some.paras.clone());
    let one = version(&some.paras, true);
    let empty = combine(Some(&one), &one, &nothing, &stop).unwrap();
    let changes = commands(&session.snapshot(), &empty).unwrap();
    assert!(run(&mut session, changes.commands));
    let now = session.document().paragraphs();
    assert_eq!((now.len(), now[0].text.as_str()), (1, ""));
    // And the other way: words from outside take the place of an empty paragraph.
    let one = Version::of_script(&session.snapshot(), &Default::default());
    let full = combine(Some(&one), &one, &some, &stop).unwrap();
    let changes = commands(&session.snapshot(), &full).unwrap();
    assert!(run(&mut session, changes.commands));
    let now = session.document().paragraphs();
    assert_eq!((now.len(), now[0].text.as_str()), (1, "Rain."));
}
