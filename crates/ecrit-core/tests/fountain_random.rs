// SPDX-License-Identifier: GPL-3.0-or-later
//! Random files, random scripts and random edits. The four promises, in order: nothing in a file is
//! missing, an untouched file comes back byte for byte, what is written reads back the same or is
//! reported, and one edit changes the bytes of one paragraph.
//!
//! `ECRIT_ROUNDS` multiplies the work and `ECRIT_SEED` changes it. `ECRIT_ONLY` runs one seed that failed
//! and prints every step. `ECRIT_LINES` is how much of a long script is edited, and `ECRIT_SCRIPTS` is a
//! folder with more scripts.
mod common;
mod fountain;

use common::{Random, Writer};
use ecrit_core::fountain::{Source, Written, read, write};
use ecrit_core::{Command, Document, ParaId, Paragraph, PartId, Session};
use fountain::*;

fn number(name: &str, usual: u64) -> u64 {
    std::env::var(name).map_or(usual, |text| text.parse().unwrap())
}

/// Runs something many times, each time with a random number generator of its own.
fn repeat(times: u64, work: impl Fn(&mut Random)) {
    if std::env::var("ECRIT_ONLY").is_ok() {
        return work(&mut Random(number("ECRIT_ONLY", 0)));
    }
    let first = number("ECRIT_SEED", 0) * 1_000_000_000;
    for seed in first..first + times * number("ECRIT_ROUNDS", 1) {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            work(&mut Random(seed));
        }));
        if let Err(panic) = result {
            println!("seed {seed}");
            std::panic::resume_unwind(panic);
        }
    }
}

#[test]
fn random_pieces_of_fountain_are_all_there_and_come_back() {
    repeat(20_000, |random| {
        let most = if random.one_in(10) { 200 } else { 12 };
        let file = random_file(random, most);
        // Too many control characters are refused, which is right.
        if read(file.as_bytes()).is_ok() {
            open(&file);
        }
    });
}

#[test]
fn random_characters_are_all_there_and_come_back() {
    repeat(10_000, |random| {
        let count = random.below(60);
        let letters = (0..count).map(|_| match random.below(8) {
            0..=2 => *random.pick(&['\n', '\n', '\r', ' ', '\t']),
            3..=5 => *random.pick(&[
                '[', ']', '/', '*', '=', '#', '@', '!', '~', '>', '<', '.', '(', ')', ':',
            ]),
            6 => char::from(random.below(128) as u8),
            _ => char::from_u32(random.below(0x11_0000) as u32).unwrap_or('A'),
        });
        let file: String = letters.collect();
        if read(file.as_bytes()).is_ok() {
            open(&file);
        }
    });
}

#[test]
fn random_bytes_are_read_or_refused() {
    repeat(10_000, |random| {
        let count = random.below(40);
        let bytes: Vec<u8> = (0..count)
            .map(|_| random.next() as u8 & 0x7f | random.pick(&[0, 0, 0, 0x80]))
            .collect();
        match read(&bytes) {
            Ok(_) => drop(open(std::str::from_utf8(&bytes).unwrap())),
            Err(error) => assert!(!error.to_string().is_empty()),
        }
    });
}

fn random_text(random: &mut Random) -> String {
    let count = random.below(6);
    let pieces = (0..count).map(|_| match random.below(3) {
        0 => *random.pick(&["word", "Word", "WORD", " ", "\n", "a b"]),
        _ => random.pick(&FRAGMENTS),
    });
    pieces.collect()
}

fn random_paras(random: &mut Random, most: usize) -> Vec<Paragraph> {
    let count = random.below(most) + 1;
    let paras = (0..count).map(|_| Paragraph {
        id: ParaId::from_u128(random.next().into()),
        kind: *random.pick(&ALL_KINDS),
        text: random_text(random),
    });
    paras.collect()
}

#[test]
fn random_scripts_are_written_and_read_back() {
    repeat(20_000, |random| {
        let paras = random_paras(random, 8);
        assert_written(&Session::new(paras).snapshot(), &Default::default());
    });
}

/// Does something to a script that a writer or a program could do.
fn change(writer: &mut Writer, random: &mut Random) {
    let session = &writer.session;
    let draft = session.draft();
    let paras = session.document().paragraphs();
    let row = random.below(paras.len());
    let para = &paras[row];
    let command = match random.below(12) {
        0 | 1 => Command::ChangeKind {
            part: draft,
            para: para.id,
            kind: *random.pick(&ALL_KINDS),
        },
        2 | 3 => Command::InsertText {
            part: draft,
            at: ecrit_core::Place {
                para: para.id,
                at: random.below(para.text.chars().count() + 1),
            },
            text: read(random_text(random).as_bytes())
                .ok()
                .and_then(|opened| Some(opened.paras.first()?.text.clone()))
                .unwrap_or_default(),
        },
        4 => Command::InsertParas {
            part: draft,
            after: random
                .below(paras.len() + 1)
                .checked_sub(1)
                .map(|row| paras[row].id),
            paras: {
                let clean = Session::new(random_paras(random, 3));
                let clean = clean.document().paragraphs().iter();
                clean.map(|para| para.as_ref().clone()).collect()
            },
        },
        5 => {
            let count = 1 + random.below(4);
            let ids = paras[row..]
                .iter()
                .take(count)
                .map(|para| para.id)
                .collect();
            Command::DeleteParas { part: draft, ids }
        }
        6 => {
            let _ = writer.undo();
            return;
        }
        7 => {
            let _ = writer.redo();
            return;
        }
        _ => {
            let _ = writer.anything(random);
            return;
        }
    };
    let row = random.below(paras.len());
    let after = ecrit_core::Selection::cursor(ecrit_core::Place {
        para: paras[row].id,
        at: 0,
    });
    let _ = writer.runs(vec![command], after);
}

/// How many characters there are that make a file look like something other than text.
fn odd_characters(file: &[u8]) -> usize {
    let file = String::from_utf8_lossy(file);
    let odd = |letter: &char| letter.is_control() && !matches!(letter, '\t' | '\n' | '\r');
    file.chars().filter(odd).count()
}

/// The file that was written last counts, whether or not it was ever opened.
fn assert_one_more_letter_changes_one_paragraph(
    session: &Session,
    before: &Written,
    random: &mut Random,
) {
    let mut paras: Vec<Paragraph> = common::plain(session.document().paragraphs());
    let fields = session.document().fields().clone();
    let row = random.below(paras.len());
    let has_marks = |text: &str| text.contains(['[', ']', '/', '*', '\n']);
    if paras[row].text.trim().is_empty() || has_marks(&paras[row].text) {
        return;
    }
    // Where it stands in the file, counted among those that are not empty.
    let has_words = |para: &&Paragraph| {
        para.kind == ecrit_core::ParaKind::PageBreak || !para.text.trim().is_empty()
    };
    let count = paras[..row].iter().filter(has_words).count();
    let file = std::str::from_utf8(&before.file).unwrap();
    if count == 0 && file.starts_with('\u{feff}') {
        // It may have been inside the script, and belong to the paragraph that is the first one now.
        return;
    }
    let opened = read(&before.file).unwrap();
    let places = assert_nothing_missing(file, &opened);
    let mut places = opened
        .paras
        .iter()
        .zip(places)
        .filter(|(para, _)| has_words(para));
    let std::ops::Range { start, end } = places.nth(count).unwrap().1;
    paras[row].text.push('e');
    let changed = paras[row].clone();
    let after = Document::new(session.draft(), paras).with_fields(fields);
    let after = write(&after.snapshot(), &before.source);
    // Among very few words, control characters are left out of the file, and come back with more words.
    if !after.stored_differently.is_empty()
        || odd_characters(&after.file) != odd_characters(&before.file)
    {
        return;
    }
    let is_same_around = after.file.starts_with(&before.file[..start])
        && after.file.ends_with(&before.file[end..])
        && after.file.len() >= start + before.file.len() - end;
    let after = String::from_utf8(after.file);
    assert!(is_same_around, "{changed:?} in\n{file:?}\n{after:?}");
}

/// Edits a script, saves and opens it after every edit, and undoes everything in the end.
fn edit_at_random(file: &str, random: &mut Random, edits: usize) {
    if std::env::var("ECRIT_ONLY").is_ok() {
        println!("{file:?}\n");
    }
    let opened = open(file);
    let mut writer = Writer::of(desk(&opened));
    let mut source = opened.source;
    for _ in 0..edits {
        change(&mut writer, random);
        if std::env::var("ECRIT_ONLY").is_ok() {
            let file = write(&writer.session.snapshot(), &source).file;
            println!(
                "{:?}\n  {:?}\n",
                shape(&writer.script()),
                String::from_utf8(file)
            );
        }
        let written = assert_written(&writer.session.snapshot(), &source);
        if random.one_in(3) && written.stored_differently.is_empty() {
            assert_one_more_letter_changes_one_paragraph(&writer.session, &written, random);
        }
        if random.one_in(2) {
            source = written.source.clone();
        }
        if random.one_in(40) {
            // The writer closes the script and opens it again.
            let opened = read(&written.file).unwrap();
            writer = Writer::of(desk(&opened));
            source = opened.source;
            let before = written.file;
            let after = write(&writer.session.snapshot(), &source).file;
            assert_same_bytes(&after, &before);
        }
    }
    let first = {
        let mut undone = writer;
        while undone.undo().is_ok() {}
        undone.session.snapshot()
    };
    let written = write(&first, &source);
    assert_eq!(written.stored_differently, []);
    let opened = read(&written.file).unwrap();
    let untouched = write(&desk(&opened).snapshot(), &opened.source);
    assert_same_bytes(&untouched.file, &written.file);
}

/// The words that have been typed into one paragraph change nothing else in the file, unless a mark or
/// the end of one is among them.
#[test]
fn one_random_edit_changes_the_bytes_of_one_paragraph() {
    let scripts = sample_scripts();
    repeat(3_000, |random| {
        let (_, file) = random.pick(&scripts);
        let file = if random.one_in(2) {
            random_file(random, 40)
        } else {
            file.clone()
        };
        if read(file.as_bytes()).is_err() {
            return;
        }
        let opened = open(&file);
        let places = assert_nothing_missing(&file, &opened);
        if opened.paras.is_empty() {
            return;
        }
        let row = random.below(opened.paras.len());
        let mut paras = opened.paras.clone();
        let para = &mut paras[row];
        if para.text.trim().is_empty() || para.text.contains(['[', ']', '/', '*']) {
            return;
        }
        let places_in_text: Vec<usize> = para.text.char_indices().map(|(at, _)| at).collect();
        let words = ["word", "WORD", " ", "é", "\u{a0}", "(", "To", "."];
        para.text
            .insert_str(*random.pick(&places_in_text), random.pick(&words));
        let changed = para.clone();
        let document = Document::new(PartId::random(), paras).with_fields(opened.fields);
        let written = assert_written(&document.snapshot(), &opened.source);
        if !written.stored_differently.is_empty() {
            // It became something else, and the next one may need a mark because of that.
            return;
        }
        if odd_characters(&written.file) < odd_characters(file.as_bytes()) {
            // Too few words are left for the control characters that were in it.
            return;
        }
        let place = &places[row];
        let (before, after) = (&file[..place.start], &file[place.end..]);
        let is_same_around = written.file.starts_with(before.as_bytes())
            && written.file.ends_with(after.as_bytes())
            && written.file.len() >= before.len() + after.len();
        assert!(
            is_same_around,
            "{changed:?} in {file:?}\n{:?}",
            String::from_utf8(written.file)
        );
    });
}

#[test]
fn random_edits_on_small_files() {
    repeat(600, |random| {
        let file = random_file(random, 30);
        if read(file.as_bytes()).is_ok() {
            edit_at_random(&file, random, 25);
        }
    });
}

#[test]
fn random_edits_on_the_samples() {
    let scripts = sample_scripts();
    repeat(200, |random| {
        let (_, file) = random.pick(&scripts);
        // Long scripts take their time, so only a piece of one, cut anywhere between two lines.
        let most = number("ECRIT_LINES", 120) as usize;
        let lines: Vec<&str> = file.split_inclusive('\n').collect();
        let start = random.below(lines.len().max(1));
        let piece: String = lines.iter().skip(start).take(most).copied().collect();
        if read(piece.as_bytes()).is_ok() {
            edit_at_random(&piece, random, 25);
        }
    });
}

#[test]
fn everything_undone_is_the_file_that_was_opened() {
    let scripts = sample_scripts();
    repeat(300, |random| {
        let (_, file) = random.pick(&scripts);
        let file = if random.one_in(2) {
            random_file(random, 40)
        } else {
            file.clone()
        };
        if read(file.as_bytes()).is_err() || file.len() > 20_000 {
            return;
        }
        let opened = open(&file);
        let mut writer = Writer::of(desk(&opened));
        let mut source = opened.source;
        for _ in 0..random.below(12) {
            change(&mut writer, random);
            if random.one_in(2) {
                source = write(&writer.session.snapshot(), &source).source;
            }
        }
        while writer.undo().is_ok() {}
        let written = write(&writer.session.snapshot(), &source);
        assert_same_bytes(&written.file, file.as_bytes());
    });
}

#[test]
fn random_scripts_are_opened_again() {
    repeat(20_000, |random| {
        let script = Session::new(random_paras(random, 8)).snapshot();
        if std::env::var("ECRIT_ONLY").is_ok() {
            println!("{script:#?}");
        }
        let mut source = Source::default();
        for _ in 0..3 {
            source = opens_again(&script, &source);
        }
    });
}

/// Edits a script, and closes and opens it again now and then. In the end everything is undone, and the file is the one
/// that was opened first, although it was read many times since.
#[test]
fn random_edits_between_closing_and_opening() {
    let scripts = sample_scripts();
    repeat(2_000, |random| {
        let (_, file) = random.pick(&scripts);
        let lines: Vec<&str> = file.split_inclusive('\n').collect();
        let start = random.below(lines.len().max(1));
        let file = if random.one_in(2) {
            random_file(random, 30)
        } else {
            lines.iter().skip(start).take(60).copied().collect()
        };
        if read(file.as_bytes()).is_err() {
            return;
        }
        let opened = open(&file);
        let mut writer = Writer::of(desk(&opened));
        let mut source = opened.source;
        for _ in 0..20 {
            change(&mut writer, random);
            if std::env::var("ECRIT_ONLY").is_ok() {
                println!("{:?}", shape(&writer.script()));
            }
            if random.one_in(3) {
                source = opens_again(&writer.session.snapshot(), &source);
            }
        }
        while writer.undo().is_ok() {}
        opens_again(&writer.session.snapshot(), &source);
    });
}

/// Another program changes some lines of a file. All of that is taken in, and then the script says what the file says, so
/// writing it changes nothing.
#[test]
fn random_changes_by_another_program() {
    let scripts = sample_scripts();
    let same = std::cell::Cell::new(0);
    repeat(5_000, |random| {
        let (_, file) = random.pick(&scripts);
        let lines: Vec<&str> = file.split_inclusive('\n').collect();
        let start = random.below(lines.len().max(1));
        let piece = lines.iter().skip(start).take(40);
        let mut lines: Vec<String> = piece.map(|line| (*line).to_owned()).collect();
        if read(lines.concat().as_bytes()).is_err() {
            return;
        }
        let mut desk = Desk::new(&lines.concat());
        for _ in 0..3 {
            for _ in 0..random.below(3) + 1 {
                let row = random.below(lines.len() + 1);
                match random.below(4) {
                    0 => lines.insert(row, random_file(random, 5) + "\n"),
                    1 => lines.insert(row, "\n".to_owned()),
                    _ if row == lines.len() => {}
                    2 => drop(lines.remove(row)),
                    _ => lines[row].insert_str(0, random.pick(&["!", " ", "@", "~", "Oh, "])),
                }
            }
            let file = lines.concat();
            if read(file.as_bytes()).is_err() {
                return;
            }
            desk.takes_in(&file);
            // Combining may add a name to a speech that would be without one.
            if shape(&desk.writer.script()) == shape(&read(file.as_bytes()).unwrap().paras) {
                assert_same_bytes(desk.file().as_bytes(), file.as_bytes());
                same.set(same.get() + 1);
            }
            opens_again(&desk.writer.session.snapshot(), &desk.source);
        }
    });
    assert!(same.get() > 0);
}
