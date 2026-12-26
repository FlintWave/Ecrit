// SPDX-License-Identifier: GPL-3.0-or-later
//! Counting words.

mod common;

use common::{DRAFT, para, small_script};
use ecrit_core::{Document, ParaKind, count_words};

fn in_draft(kind: ParaKind, text: &str) -> u64 {
    count_words(&Document::new(DRAFT, vec![para(1, kind, text)]).snapshot())
}

fn in_plan(kind: ParaKind, text: &str) -> u64 {
    count_words(&Document::new_plan(DRAFT, vec![para(1, kind, text)]).snapshot())
}

#[test]
fn a_word_has_a_letter_or_a_digit() {
    let texts = [
        ("", 0),
        ("  \n ", 0),
        ("Rain.", 1),
        ("The rain\nfalls\u{a0}down.", 4),
        ("Wait -- what? -", 2),
        ("mother-in-law's 3 o'clock", 3),
        ("... !? —", 0),
        ("été e\u{301}te\u{301} Привет", 3),
        ("😀 🇨🇦", 0),
        ("비가 온다", 2),
        ("雨が降る。", 4),
        ("Mara 灯台へ、go", 5),
        ("カーテン", 4),
    ];
    for (text, words) in texts {
        assert_eq!(in_draft(ParaKind::Action, text), words, "{text:?}");
        assert_eq!(in_plan(ParaKind::Action, text), words, "{text:?}");
    }
}

#[test]
fn only_the_script_counts_in_a_draft() {
    let counts = [
        (ParaKind::SceneHeading, true),
        (ParaKind::Action, true),
        (ParaKind::Character, true),
        (ParaKind::Dialogue, true),
        (ParaKind::Parenthetical, true),
        (ParaKind::Transition, true),
        (ParaKind::Lyric, true),
        (ParaKind::Centered, true),
        (ParaKind::ComicPage, true),
        (ParaKind::ComicPanel, true),
        (ParaKind::Section(2), false),
        (ParaKind::Synopsis, false),
        (ParaKind::Note, false),
        (ParaKind::PageBreak, false),
        (ParaKind::CutText, false),
    ];
    for (kind, is_counted) in counts {
        let words = if is_counted { 3 } else { 0 };
        assert_eq!(in_draft(kind, "three words here"), words, "{kind:?}");
        assert_eq!(in_plan(kind, "three words here"), 3, "{kind:?}");
    }
}

/// What a reader of the script does not see does not count either, wherever it stands.
#[test]
fn notes_inside_a_paragraph_do_not_count() {
    let texts = [
        ("one [[a note]] two", 2, 4),
        ("one /* cut\nout */ two", 2, 4),
        ("light[[ or lamp?]]house", 1, 3),
        ("one [[not closed two", 4, 4),
        ("one [[a\nb]] two /*c*/", 2, 5),
        ("[[all of it]]", 0, 3),
    ];
    for (text, in_script, in_all) in texts {
        assert_eq!(in_draft(ParaKind::Action, text), in_script, "{text:?}");
        assert_eq!(in_plan(ParaKind::Action, text), in_all, "{text:?}");
    }
}

#[test]
fn all_paragraphs_count_together() {
    let draft = Document::new(DRAFT, small_script());
    assert_eq!(count_words(&draft.snapshot()), 6);
}
