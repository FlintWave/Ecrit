// SPDX-License-Identifier: GPL-3.0-or-later
//! Times are printed always and checked only in release builds:
//! `cargo test -p ecrit-core --release --test fountain_speed -- --nocapture --test-threads=1`
mod common;

use std::hint::black_box;
use std::time::{Duration, Instant};

use common::DRAFT;
use ecrit_core::fountain::{Source, read, read_again, read_changed, write};
use ecrit_core::{Document, Fields, ParaId, ParaKind, Paragraph, Session};

const ACTION: &str = "The lamp turns. Mara counts the seconds between flashes, lips moving, one hand flat \
                      against the cold glass, and the glass answers.";

fn within(what: &str, taken: Duration, limit: Duration) {
    println!("{what}: {taken:?} (limit {limit:?})");
    if !cfg!(debug_assertions) {
        assert!(taken < limit, "{what} took {taken:?}, over {limit:?}");
    }
}

fn median(mut work: impl FnMut()) -> Duration {
    let mut taken: Vec<Duration> = (0..31)
        .map(|_| {
            let start = Instant::now();
            work();
            start.elapsed()
        })
        .collect();
    taken.sort_unstable();
    taken[15]
}

/// About 120 pages: 4,200 paragraphs and 190 KB.
fn long_script() -> String {
    let mut file = "Title: Speed\nAuthor: Nobody\n\n".to_owned();
    for n in 0..600 {
        file += &format!(
            "INT. LIGHTHOUSE - NIGHT #{n}#\n\n{ACTION}\n\nMARA\n(low)\nNine. It was always nine.\n\n\
             TOM (V.O.)\nWho’s been up here?\n\n"
        );
    }
    file
}

#[test]
fn a_script_of_120_pages() {
    let file = long_script();
    let limit = |ms| Duration::from_millis(ms);
    within(
        "read 120 pages",
        median(|| drop(black_box(read(file.as_bytes())))),
        limit(5),
    );

    let opened = read(file.as_bytes()).unwrap();
    assert_eq!(opened.paras.len(), 4_200);
    let untouched = opened.draft(DRAFT).snapshot();
    let source = &opened.source;
    let taken = median(|| drop(black_box(write(&untouched, source))));
    within("write them untouched", taken, limit(10));

    let mut paras = opened.paras.clone();
    paras[2_001].text = "BOB\nleaves.".to_owned();
    paras.remove(2_005);
    let edited = Document::new(DRAFT, paras).with_fields(opened.fields.clone());
    let edited = edited.snapshot();
    let taken = median(|| drop(black_box(write(&edited, source))));
    within(
        "write them after two edits that need marks",
        taken,
        limit(10),
    );

    let taken = median(|| drop(black_box(write(&untouched, &Source::default()))));
    within("write them as a new script", taken, limit(10));
    let after = write(&untouched, &Source::default()).source;
    let taken = median(|| drop(black_box(write(&untouched, &after))));
    within("write them again", taken, limit(10));
}

/// Files that make a simple reader search the same text over and over, each with `many` of something.
fn odd_files(many: usize) -> Vec<(&'static str, String)> {
    let bytes = many * 50;
    let speech = |line: &str| "BOB\n".to_owned() + &line.repeat(many);
    vec![
        ("5 MB of script", long_script().repeat(bytes / 190_000 + 1)),
        ("5 MB in one line", "The lamp turns. ".repeat(bytes / 16)),
        (
            "5 MB in one paragraph",
            "The lamp turns.\n".repeat(bytes / 16),
        ),
        ("blank lines", "\n".repeat(many)),
        (
            "blank lines between words",
            format!("a{}b", "\n".repeat(many)),
        ),
        ("held lines", speech("  \n")),
        ("unclosed notes in one line", "[[ a ".repeat(many)),
        ("unclosed notes in one paragraph", "[[ a\n".repeat(many)),
        ("unclosed notes in many paragraphs", "[[ a\n\n".repeat(many)),
        ("unclosed notes in one speech", speech("[[ a\n(b)\n")),
        ("unclosed cut text in one line", "/* a ".repeat(many)),
        (
            "unclosed cut text in many paragraphs",
            "/* a\n\n".repeat(many),
        ),
        ("ends of cut text", "*/ a ".repeat(many)),
        ("cut text and unclosed notes", "/* a */ [[ ".repeat(many)),
        ("notes in one line", "[[a]] b ".repeat(many)),
        ("notes on lines of their own", "[[a]]\n".repeat(many)),
        ("notes in one speech", speech("[[a]]\nb\n")),
        ("names over notes", "BOB\n[[a]]\n\n".repeat(many)),
        (
            "a name with many brackets",
            format!("BOB {}\nHi.", "(a)[[b]]".repeat(many)),
        ),
        ("brackets", "[".repeat(bytes)),
        ("number signs", "#".repeat(bytes)),
        (
            "lines that touch",
            "# a\n= b\n~c\n> d <\n> e\n@f\n\n".repeat(many / 5),
        ),
        ("a long title page", "Title: a\n".repeat(many)),
        ("many keys", many_keys(many / 2)),
        ("old Mac line endings", "a b\r\r".repeat(many)),
        ("Windows line endings", "a b\r\n\r\n".repeat(many)),
        (
            "characters nobody can see",
            "a\u{200b}\u{2060}".repeat(many),
        ),
        ("hidden blocks", "/* BEAT: END_BEAT */\n".repeat(many)),
        ("marks with nothing behind them", "!\n\n@\n\n".repeat(many)),
    ]
}

/// A title page with so many keys, of which a third comes twice.
fn many_keys(count: usize) -> String {
    let line = |n: usize| format!("Key {:06}: abcd\n", n % (count * 2 / 3));
    "Title: a\n".to_owned() + &(0..count).map(line).collect::<String>()
}

/// Reads a file, writes it untouched, as a new script, and changed in every way, and reads the new ones again. Tells how
/// long each took.
fn time_everything(file: &str) -> [(&'static str, Duration); 6] {
    fn timed<T>(work: impl FnOnce() -> T) -> (Duration, T) {
        let start = Instant::now();
        let done = black_box(work());
        (start.elapsed(), done)
    }
    let (reading, opened) = timed(|| read(file.as_bytes()).unwrap());
    let snapshot = opened.draft(DRAFT).snapshot();
    let (untouched, written) = timed(|| write(&snapshot, &opened.source));
    assert!(written.file == file.as_bytes());
    let (again, _) = timed(|| read_again(file.as_bytes(), &snapshot).unwrap());
    let (new, _) = timed(|| write(&snapshot, &Source::default()));

    // Every kind changes, and an end for every mark comes in at the bottom.
    let kinds = [
        ParaKind::Action,
        ParaKind::Dialogue,
        ParaKind::Lyric,
        ParaKind::Character,
    ];
    let paras = opened.paras.into_iter().enumerate();
    let changed = paras.map(|(n, para)| Paragraph {
        kind: kinds[n % kinds.len()],
        ..para
    });
    let mut changed: Vec<Paragraph> = changed.collect();
    changed.push(Paragraph {
        id: ParaId::random(),
        kind: ParaKind::Dialogue,
        text: "]] */".to_owned(),
    });
    // Every second field changes, too.
    let mut fields = opened.fields.as_slice().to_vec();
    for field in fields.iter_mut().step_by(2) {
        field.text.push_str("\n and more");
    }
    let fields = Fields::new(fields).unwrap();
    let now = Document::new(DRAFT, changed).with_fields(fields).snapshot();
    let (changed, written) = timed(|| write(&now, &opened.source));
    let (elsewhere, _) = timed(|| read_changed(&written.file, &snapshot).unwrap());
    [
        ("read", reading),
        ("write", untouched),
        ("write new", new),
        ("write changed", changed),
        ("read again", again),
        ("read what changed elsewhere", elsewhere),
    ]
}

#[test]
fn odd_files_take_less_than_a_second() {
    // A debug build is many times slower and checks no times, so it only has to get through.
    let many = if cfg!(debug_assertions) {
        5_000
    } else {
        100_000
    };
    for (name, file) in odd_files(many) {
        for (what, taken) in time_everything(&file) {
            within(&format!("{name}: {what}"), taken, Duration::from_secs(1));
        }
    }
}

/// A time says nothing about a debug build on a busy machine, but this does: eight times as much may take
/// about eight times as long, and not sixty-four times. The best of a few tries counts, and the limit
/// is three times what it should be.
#[test]
fn time_does_not_grow_with_the_square_of_the_size() {
    let best = |file: &str| {
        let tries = [time_everything(file), time_everything(file)];
        [0, 1, 2, 3, 4, 5].map(|n| tries[0][n].1.min(tries[1][n].1))
    };
    let small = odd_files(1_000).into_iter();
    for ((name, small), (_, large)) in small.zip(odd_files(8_000)) {
        let grows_too_fast = || {
            let (small, large) = (best(&small), best(&large));
            let mut pairs = small.into_iter().zip(large);
            // What is over in no time says nothing.
            pairs.any(|(small, large)| large > small * 24 + Duration::from_millis(3))
        };
        assert!((0..3).any(|_| !grows_too_fast()), "{name}");
    }
}

/// Scripts that make the writer look again and again.
#[test]
fn odd_scripts() {
    let many = if cfg!(debug_assertions) {
        2_500
    } else {
        50_000
    };
    let script = |kinds: &[(ParaKind, &str)]| {
        let paras = kinds
            .iter()
            .cycle()
            .take(many)
            .map(|(kind, text)| Paragraph {
                id: ParaId::random(),
                kind: *kind,
                text: (*text).to_owned(),
            });
        paras.collect::<Vec<_>>()
    };
    use ParaKind::*;
    let scripts = [
        ("speeches without a name", script(&[(Dialogue, "INT. A")])),
        (
            "one speech",
            [
                script(&[(Character, "BOB")])[..1].to_vec(),
                script(&[(Dialogue, "a [[ b")]),
            ]
            .concat(),
        ),
        ("page breaks with words", script(&[(PageBreak, "INT. A")])),
        (
            "notes that end early",
            script(&[(Note, "a ]] b"), (CutText, "a */ b")]),
        ),
        (
            "cut text that is never closed",
            script(&[(Action, "a /* b"), (CutText, "c")]),
        ),
        (
            "everything marked",
            script(&[(Action, "BOB\nhi"), (Character, "Bob"), (SceneHeading, "x")]),
        ),
        ("empty paragraphs", script(&[(Action, "")])),
        (
            "lines in every kind",
            script(&[
                (SceneHeading, "a\nb"),
                (Transition, "a\n\nb"),
                (Note, "a\n\nb"),
            ]),
        ),
    ];
    for (name, paras) in scripts {
        let snapshot = Session::new(paras).snapshot();
        let start = Instant::now();
        let written = write(&snapshot, &Source::default());
        within(name, start.elapsed(), Duration::from_secs(1));
        let start = Instant::now();
        black_box(write(&snapshot, &written.source));
        within(
            &format!("{name}, again"),
            start.elapsed(),
            Duration::from_secs(1),
        );
        let start = Instant::now();
        black_box(read_again(&written.file, &snapshot).unwrap());
        within(
            &format!("{name}, read"),
            start.elapsed(),
            Duration::from_secs(1),
        );
    }
}
