// SPDX-License-Identifier: GPL-3.0-or-later
//! A script that was closed and is opened again: from the script that the history has, and the file that was written
//! from it. Everything has to go on as if it had never been closed. `opens_again` checks that each time.
mod common;
mod fountain;

use common::para;
use ecrit_core::ParaKind::{self, *};
use ecrit_core::fountain::{Source, read, read_again, read_changed, write};
use ecrit_core::{Document, Paragraph, PartId, Place, Selection, Snapshot};
use fountain::*;

fn script(paras: &[(ParaKind, &str)]) -> Vec<Paragraph> {
    let paras = paras.iter().zip(1..);
    paras
        .map(|((kind, text), n)| para(n, *kind, text))
        .collect()
}

fn snapshot(paras: Vec<Paragraph>) -> Snapshot {
    Document::new(PartId::from_u128(1), paras).snapshot()
}

/// Opens a file, gives it another script, saves it, and opens that again. Returns the file.
fn saved_and_opened(file: &str, change: impl Fn(&mut Vec<Paragraph>)) -> String {
    let opened = open(file);
    let mut paras = opened.paras.clone();
    change(&mut paras);
    let script = Document::new(PartId::random(), paras).with_fields(opened.fields.clone());
    let script = script.snapshot();
    let mut source = opened.source;
    for _ in 0..3 {
        source = opens_again(&script, &source);
    }
    String::from_utf8(write(&script, &source).file).unwrap()
}

#[test]
fn a_script_that_nobody_changed_is_the_same_file() {
    for (_, file) in sample_scripts() {
        assert_eq!(saved_and_opened(&file, |_| {}), file);
    }
}

#[test]
fn speeches_that_became_one_in_the_file_are_still_two() {
    // The line in the middle goes, and with it what kept the two apart. The spaces before the second one are from the file.
    let file = "BOB\nHello.\n(beat)\n    Goodbye.\n\nHe goes.\n";
    let new = saved_and_opened(file, |paras| drop(paras.remove(2)));
    assert_eq!(new, "BOB\nHello.\n    Goodbye.\n\nHe goes.\n");
}

/// A note with nothing but empty lines is no part of a script, unless its marks were typed into a speech.
#[test]
fn the_marks_of_an_empty_note_in_a_speech_are_words() {
    for ending in ["\n", "\r\n", "\r"] {
        let file = "Word.\n\nBOB\nHello.\n".replace('\n', ending);
        let new = saved_and_opened(&file, |paras| paras[2].text = "[[\n]]\nHello.".into());
        let wanted = "Word.\n\nBOB\n[[\n]]\nHello.\n".replace('\n', ending);
        assert_eq!(new, wanted);
    }
}

#[test]
fn a_speech_without_a_name_keeps_its_bytes() {
    let file = "BOB\n  Hello.\n\nHe goes.\n";
    let new = saved_and_opened(file, |paras| drop(paras.remove(0)));
    assert_eq!(new, "  Hello.\n\nHe goes.\n");
}

#[test]
fn empty_paragraphs_at_both_ends_do_not_grow() {
    let words = [(Action, ""), (Action, ""), (Action, "Rain."), (Action, "")];
    for paras in [
        &words[..],
        &words[..2],
        &words[..1],
        &words[1..],
        &words[2..],
    ] {
        let script = snapshot(script(paras));
        let mut source = Source::default();
        let first = write(&script, &source).file;
        for _ in 0..4 {
            source = opens_again(&script, &source);
        }
        assert_same_bytes(&write(&script, &source).file, &first);
    }
}

#[test]
fn what_fountain_cannot_say_comes_back_the_same() {
    let scripts: [&[(ParaKind, &str)]; 9] = [
        &[(Dialogue, "Nobody says this."), (Dialogue, "Nor this.")],
        &[
            (Character, "BOB"),
            (Dialogue, "Hi."),
            (Dialogue, ""),
            (Dialogue, "Hello."),
        ],
        &[(Character, "(BOB)\nANN"), (Dialogue, "Hi.\n\nHello.\n")],
        &[(PageBreak, "Words on it."), (PageBreak, "")],
        &[
            (ComicPage, "PAGE ONE"),
            (ComicPanel, "Panel 1"),
            (Action, "\n\nRain.\n"),
        ],
        &[
            (Action, "One.\n\nTwo.\n\n\nThree."),
            (Action, ""),
            (SceneHeading, "INT. HUT"),
        ],
        &[
            (Transition, "CUT\nTO"),
            (Section(0), "Act"),
            (Synopsis, "a\n\nb"),
        ],
        &[
            (Note, "a ]] b\n\nc"),
            (CutText, "x */ y"),
            (Action, "[[ open"),
            (Action, "]] closed"),
        ],
        &[
            (Lyric, "\nla\n"),
            (Centered, " \nTHE END\n"),
            (Action, "FADE OUT"),
            (Action, ""),
        ],
    ];
    for paras in scripts {
        let script = snapshot(script(paras));
        let source = opens_again(&script, &Source::default());
        opens_again(&script, &source);
    }
}

#[test]
fn old_line_endings_and_the_title_page_stay() {
    let title = "Title: A Day\r\nAuthor:\r\n    Ann\r\n\r\n\r\n";
    let file =
        format!("\u{feff}{title}INT. HUT\r\n\r\n\r\nBOB\r\nHi.\r\n(beat)\r\n Ho.\r\n\r\n\r\n");
    let new = saved_and_opened(&file, |paras| {
        paras.remove(4);
        paras.insert(0, para(77, Action, ""));
        paras.push(para(78, Action, ""));
    });
    assert!(new.starts_with("\u{feff}Title: A Day\r\nAuthor:\r\n    Ann\r\n\r\n"));
    assert!(new.contains("BOB\r\nHi.\r\n Ho.\r\n"), "{new:?}");
    assert!(!new.replace("\r\n", "").contains('\n'));
}

/// One edit after the script was opened again.
#[test]
fn an_edit_after_opening_again_touches_nothing_else() {
    for (name, file) in sample_scripts() {
        let opened = open(&file);
        let script = opened.draft(PartId::random()).snapshot();
        let source = opens_again(&script, &opened.source);
        let mut paras = opened.paras.clone();
        let Some(action) = paras.iter_mut().find(|para| para.kind == Action) else {
            continue;
        };
        action.text = "Another line.".to_owned();
        let edited = Document::new(PartId::random(), paras).with_fields(opened.fields.clone());
        let edited = edited.snapshot();
        let (once, again) = (write(&edited, &opened.source), write(&edited, &source));
        assert_same_bytes(&again.file, &once.file);
        assert!(once.file != file.as_bytes(), "{name}");
    }
}

const ODD_FILE: &str = "Title:  A Day\n\n\n.INT. HUT\n\n\n    Rain.\nMore rain.\n\n@ann\n(low)\n   Hello.\n\n!Ann goes.\n\n   \n \n\n> OUT:\n";

#[test]
fn what_another_program_left_alone_keeps_its_bytes() {
    let changes = [
        ("   Hello.", "   Hello, Bob."),
        ("!Ann goes.", "!Ann goes.\n\nNobody is there.\n\n@bob\nHi."),
        ("@ann\n(low)\n   Hello.\n\n", ""),
        ("Title:  A Day", "Title:  A Day\nAuthor:   Ann"),
        // Only spaces, and only a mark.
        ("    Rain.", " Rain."),
        ("!Ann goes.", "Ann goes."),
        ("!Ann goes.", "~Ann goes."),
    ];
    for (old, new) in changes {
        let mut desk = Desk::new(ODD_FILE);
        let file = ODD_FILE.replacen(old, new, 1);
        assert_ne!(file, ODD_FILE);
        desk.takes_in(&file);
        assert_eq!(desk.file(), file);
        // And from then on it is a file like any other.
        let script = desk.writer.session.snapshot();
        opens_again(&script, &desk.source);
    }
}

#[test]
fn what_was_not_saved_yet_is_written_after_a_change_from_outside() {
    let mut desk = Desk::new(ODD_FILE);
    // The same words as another kind. A file that has the words says nothing about that.
    let script = desk.writer.script();
    let goes = script.iter().find(|para| para.text == "Ann goes.").unwrap();
    let spot = desk.writer.spot();
    let edit = desk.writer.session.change_kind(spot, &[goes.id], Lyric, 0);
    desk.writer.take(edit).unwrap();
    let theirs = ODD_FILE.replace("   Hello.", "   Hello, Bob.");
    desk.takes_in(&theirs);
    assert_eq!(desk.file(), theirs.replace("!Ann goes.", "~Ann goes."));
}

#[test]
fn words_that_were_not_saved_yet_are_written_after_a_change_from_outside() {
    let mut desk = Desk::new(ODD_FILE);
    let script = desk.writer.script();
    let goes = script.iter().find(|para| para.text == "Ann goes.");
    let end = Place {
        para: goes.unwrap().id,
        at: 8,
    };
    desk.writer.moves_to(Selection::cursor(end));
    desk.writer.types(" away");
    let theirs = ODD_FILE.replace("   Hello.", "   Hello, Bob.");
    desk.takes_in(&theirs);
    assert_eq!(desk.file(), theirs.replace("!Ann goes.", "Ann goes away."));
}

#[test]
fn what_is_no_text_is_not_read() {
    let script = snapshot(script(&[(Action, "Rain.")]));
    for file in [&b"Rain\xff\xfe"[..], b"PK\x03\x04\0\0\0\0"] {
        let refused = read(file).unwrap_err();
        assert_eq!(read_again(file, &script).unwrap_err(), refused);
        assert_eq!(read_changed(file, &script).unwrap_err(), refused);
    }
}

#[test]
fn spaces_that_were_not_saved_yet_are_written_after_a_change_from_outside() {
    let mut desk = Desk::new(ODD_FILE);
    let script = desk.writer.script();
    let rain = script.iter().find(|para| para.text.contains("Rain."));
    let start = Selection::cursor(Place {
        para: rain.unwrap().id,
        at: 0,
    });
    desk.writer.moves_to(start);
    desk.writer.types("  ");
    // Another mark, and all words are where they were.
    let theirs = ODD_FILE.replace("!Ann goes.", "Ann goes.");
    desk.takes_in(&theirs);
    assert_eq!(desk.file(), theirs.replace("    Rain.", "      Rain."));
}

#[test]
fn speeches_that_are_one_in_the_file_stay_two_when_the_file_changes_elsewhere() {
    let file = "BOB\nHello.\n(beat)\n    Goodbye.\n\nHe goes.\n";
    let mut paras = open(file).paras;
    paras.remove(2);
    let script = snapshot(paras.clone());
    let saved = file.replace("(beat)\n", "");
    let source = read_again(saved.as_bytes(), &script).unwrap().source;
    assert_same_bytes(&write(&script, &source).file, saved.as_bytes());

    // The file has other words in the last line, and the script has something that is not in the file yet.
    let changed = saved.replace("He goes.", "He goes away.");
    paras.last_mut().unwrap().text = "He goes away.".to_owned();
    paras.insert(0, para(9, Action, "Rain."));
    let script = snapshot(paras);
    let source = read_changed(changed.as_bytes(), &script).unwrap().source;
    let wanted = format!("Rain.\n\n{changed}");
    assert_same_bytes(&write(&script, &source).file, wanted.as_bytes());
    let goodbye = script.paragraphs()[3].id;
    assert_eq!(source.written(goodbye), Some("    Goodbye."));
}

/// An older version of the program may have chosen another spelling, or none, for what Fountain cannot say.
#[test]
fn a_file_stays_as_it_is_although_it_would_be_written_differently_today() {
    let odd: [(&str, &[(ParaKind, &str)]); 3] = [
        ("!!\n", &[(Character, "!")]),
        (
            "Rain.\n\nSnow.\n",
            &[(Action, "Rain."), (Action, ""), (Action, "Snow.")],
        ),
        (
            "Rain.\n\nSnow.\n",
            &[(Action, "Rain."), (PageBreak, ""), (Action, "Snow.")],
        ),
    ];
    for (file, paras) in odd {
        let script = snapshot(script(paras));
        let again = read_again(file.as_bytes(), &script).unwrap();
        assert_same_bytes(&write(&script, &again.source).file, file.as_bytes());
        assert_ne!(write(&script, &Source::default()).file, file.as_bytes());
    }
}

#[test]
fn a_page_break_that_the_file_had_no_place_for_is_written_with_the_next_edit() {
    let words = [
        (Action, "Rain."),
        (Action, ""),
        (PageBreak, ""),
        (Action, "Snow."),
    ];
    let again = read_again(b"Rain.\n\nSnow.\n", &snapshot(script(&words))).unwrap();
    let mut paras = script(&words);
    paras[3].text = "Hail.".to_owned();
    let written = write(&snapshot(paras), &again.source);
    assert_same_bytes(&written.file, b"Rain.\n\n\n===\n\nHail.\n");
    assert_eq!(written.stored_differently, []);
}

#[test]
fn words_in_the_blank_line_below_the_title_page_are_not_part_of_it() {
    let file = b"Title: A Day\n\nRain.\n";
    let with = |first: &str| {
        let paras = script(&[(Action, first), (Action, "Rain.")]);
        let fields = common::fields(&[("Title", "A Day")]);
        Document::new(PartId::from_u128(1), paras)
            .with_fields(fields)
            .snapshot()
    };
    let source = read_again(file, &with("")).unwrap().source;
    assert_same_bytes(&write(&with(""), &source).file, file);
    let written = write(&with("Snow."), &source);
    assert_same_bytes(&written.file, b"Title: A Day\n\nSnow.\n\nRain.\n");
}
