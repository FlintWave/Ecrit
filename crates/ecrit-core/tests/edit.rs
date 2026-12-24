// SPDX-License-Identifier: GPL-3.0-or-later
mod common;

use common::*;
use ecrit_core::ParaKind::*;
use ecrit_core::edit::replace_range;
use ecrit_core::{Command, Document, DraftId, ParaId, Paragraph, Place, Refusal};

/// Plans an edit of `paras`, applies it, and gives the script and the place the cursor ends at. New
/// paragraphs are numbered from 100.
fn edit(
    paras: Vec<Paragraph>,
    start: Place,
    end: Place,
    text: &str,
) -> Result<(Vec<Paragraph>, Place, Vec<Command>), Refusal> {
    let mut document = Document::new(DRAFT, paras.clone());
    let mut next = 99;
    let mut new_ids = || {
        next += 1;
        id(next)
    };
    let (commands, cursor) = replace_range(&document, DRAFT, start, end, text, &mut new_ids)?;
    assert_eq!(
        document.paragraphs(),
        Document::new(DRAFT, paras).paragraphs()
    );
    let before = document.clone();
    let (_, reverse) = document.apply_all(&commands).unwrap();
    document.check(cursor).unwrap();
    let after = plain(document.paragraphs());
    document.apply_all(&reverse).unwrap();
    assert_eq!(document, before, "the way back must be exact");
    Ok((after, cursor, commands))
}

/// Three paragraphs of different kinds.
fn three() -> Vec<Paragraph> {
    vec![
        para(1, SceneHeading, "INT. BARN"),
        para(2, Action, "Dust."),
        para(3, Dialogue, "Who’s there?"),
    ]
}

#[test]
fn insert() {
    let (paras, cursor, commands) = edit(three(), place(2, 4), place(2, 4), " 😀é").unwrap();
    assert_eq!(paras[1], para(2, Action, "Dust 😀é."));
    assert_eq!(cursor, place(2, 7));
    assert_eq!(commands.len(), 1);
}

#[test]
fn erase_inside_one_paragraph() {
    let (paras, cursor, commands) = edit(three(), place(1, 4), place(1, 8), "").unwrap();
    assert_eq!(paras[0], para(1, SceneHeading, "INT.N"));
    assert_eq!(cursor, place(1, 4));
    assert_eq!(commands.len(), 1);
}

#[test]
fn replace_inside_one_paragraph() {
    let (paras, cursor, _) = edit(three(), place(1, 5), place(1, 9), "ATTIC").unwrap();
    assert_eq!(paras[0], para(1, SceneHeading, "INT. ATTIC"));
    assert_eq!(cursor, place(1, 10));
}

#[test]
fn erase_across_three_keeps_the_first_id_and_kind() {
    let (paras, cursor, _) = edit(three(), place(1, 5), place(3, 6), "").unwrap();
    assert_eq!(paras, [para(1, SceneHeading, "INT. there?")]);
    assert_eq!(cursor, place(1, 5));
}

#[test]
fn reversed_places_mean_the_same_range() {
    for (start, end) in [
        (place(1, 5), place(3, 6)),
        (place(1, 4), place(1, 8)),
        (place(2, 0), place(3, 0)),
    ] {
        for text in ["", "x", "x\ny"] {
            let forward = edit(three(), start, end, text).unwrap();
            assert_eq!(edit(three(), end, start, text).unwrap(), forward);
        }
    }
}

#[test]
fn paste_five_lines_over_three_paragraphs() {
    let text = "one\ntwo\nthree\nfour\nfive";
    let (paras, cursor, commands) = edit(three(), place(1, 5), place(3, 6), text).unwrap();
    assert_eq!(
        paras,
        [
            para(1, SceneHeading, "INT. one"),
            para(101, SceneHeading, "two"),
            para(102, SceneHeading, "three"),
            para(103, SceneHeading, "four"),
            para(100, SceneHeading, "fivethere?"),
        ]
    );
    assert_eq!(cursor, place(100, 4));
    assert!(
        commands.len() <= 8,
        "a paste is a few commands: {commands:?}"
    );
}

#[test]
fn enter_in_the_middle_is_one_split_and_nothing_else() {
    let (paras, cursor, commands) = edit(three(), place(2, 2), place(2, 2), "\n").unwrap();
    assert_eq!(
        paras[1..3],
        [para(2, Action, "Du"), para(100, Action, "st.")]
    );
    assert_eq!(cursor, place(100, 0));
    assert_eq!(
        commands,
        [Command::Split {
            draft: DRAFT,
            at: place(2, 2),
            new_id: id(100),
            new_kind: Action,
        }]
    );
}

#[test]
fn erasing_a_paragraph_break_is_one_join_and_nothing_else() {
    let (paras, cursor, commands) = edit(three(), place(2, 5), place(3, 0), "").unwrap();
    assert_eq!(paras[1], para(2, Action, "Dust.Who’s there?"));
    assert_eq!(cursor, place(2, 5));
    assert_eq!(
        commands,
        [Command::Join {
            draft: DRAFT,
            first: id(2),
            second: id(3),
        }]
    );
}

#[test]
fn every_kind_of_line_ending_splits_once() {
    for text in ["a\r\nb", "a\rb", "a\nb", "a\u{2029}b"] {
        let (paras, ..) = edit(three(), place(2, 0), place(2, 5), text).unwrap();
        assert_eq!(paras.len(), 4, "{text:?}");
        assert_eq!(paras[1], para(2, Action, "a"));
        assert_eq!(paras[2], para(100, Action, "b"));
    }
    for (text, breaks) in [
        ("\n\r", 2),
        ("\r\r\n", 2),
        ("\r\n\r\n", 2),
        ("\n\n\n", 3),
        ("a\n", 1),
    ] {
        let (paras, ..) = edit(three(), place(2, 0), place(2, 0), text).unwrap();
        assert_eq!(paras.len(), 3 + breaks, "{text:?}");
    }
}

#[test]
fn a_soft_break_stays_inside_the_paragraph() {
    let (paras, cursor, _) = edit(three(), place(2, 5), place(2, 5), "\u{2028}Hay.").unwrap();
    assert_eq!(paras[1], para(2, Action, "Dust.\nHay."));
    assert_eq!(cursor, place(2, 10));
}

#[test]
fn control_characters_are_dropped_and_tabs_kept() {
    let text = "a\0b\tc\u{7}\u{1b}\u{7f}\u{85}\u{9f}\u{b}\u{c}d";
    let (paras, cursor, _) = edit(three(), place(2, 0), place(2, 5), text).unwrap();
    assert_eq!(paras[1], para(2, Action, "ab\tcd"));
    assert_eq!(cursor, place(2, 5));
}

#[test]
fn letters_built_from_several_code_points_survive() {
    let text = "👩\u{200d}🚀 🇨🇦 e\u{301}";
    let (paras, ..) = edit(three(), place(2, 0), place(2, 5), text).unwrap();
    assert_eq!(paras[1].text, text);
}

#[test]
fn no_text_and_no_range_is_nothing() {
    for text in ["", "\0\u{7}"] {
        let refusal = edit(three(), place(2, 1), place(2, 1), text).unwrap_err();
        assert_eq!(refusal, Refusal::Nothing);
    }
}

#[test]
fn text_with_nothing_usable_in_it_never_erases_the_selection() {
    let refusal = edit(three(), place(1, 0), place(3, 12), "\0\0").unwrap_err();
    assert_eq!(refusal, Refusal::Nothing);
}

#[test]
fn erasing_everything_leaves_one_empty_action() {
    let (paras, cursor, _) = edit(three(), place(1, 0), place(3, 12), "").unwrap();
    assert_eq!(paras, [para(1, Action, "")]);
    assert_eq!(cursor, place(1, 0));

    let (paras, ..) = edit(three(), place(3, 12), place(1, 0), "").unwrap();
    assert_eq!(paras, [para(1, Action, "")]);

    let actions = vec![para(1, Action, "a"), para(2, Action, "b")];
    let (paras, ..) = edit(actions, place(1, 0), place(2, 1), "").unwrap();
    assert_eq!(paras, [para(1, Action, "")]);
}

#[test]
fn erasing_the_letters_of_an_only_paragraph_keeps_its_kind() {
    let only = vec![para(1, SceneHeading, "I")];
    let (paras, ..) = edit(only, place(1, 0), place(1, 1), "").unwrap();
    assert_eq!(paras, [para(1, SceneHeading, "")]);
}

#[test]
fn taking_back_enter_in_an_empty_script_keeps_the_kind() {
    let two = vec![para(1, SceneHeading, ""), para(2, SceneHeading, "")];
    let (paras, _, commands) = edit(two, place(1, 0), place(2, 0), "").unwrap();
    assert_eq!(paras, [para(1, SceneHeading, "")]);
    assert_eq!(commands.len(), 1);
}

#[test]
fn typing_over_everything_keeps_the_first_id_and_kind() {
    let (paras, cursor, _) = edit(three(), place(1, 0), place(3, 12), "x").unwrap();
    assert_eq!(paras, [para(1, SceneHeading, "x")]);
    assert_eq!(cursor, place(1, 1));
}

#[test]
fn places_that_do_not_exist_are_refused() {
    let try_edit = |start, end| edit(three(), start, end, "x").unwrap_err();
    assert_eq!(
        try_edit(place(9, 0), place(1, 0)),
        Refusal::UnknownParagraph
    );
    assert_eq!(
        try_edit(place(1, 0), place(9, 0)),
        Refusal::UnknownParagraph
    );
    assert_eq!(try_edit(place(1, 10), place(2, 0)), Refusal::OutOfRange);
    assert_eq!(try_edit(place(1, 0), place(2, 6)), Refusal::OutOfRange);

    let document = Document::new(DRAFT, three());
    let other = DraftId::from_u128(1);
    let at = place(1, 0);
    let refusal = replace_range(&document, other, at, at, "x", &mut ParaId::random);
    assert_eq!(refusal, Err(Refusal::UnknownDraft));
}

/// What the edit should give, worked out on one long string with `\n` between paragraphs.
#[test]
fn random_edits_equal_the_same_edit_on_one_long_string() {
    for seed in 0..20 {
        let mut random = Random(seed);
        let mut document = Document::new(DRAFT, small_script());
        for _ in 0..300 {
            let op = Op::random(&mut random);
            let start = op.place(&document, op.a, op.b);
            let near = op.a + op.b % 4;
            let end = op.place(
                &document,
                if op.c.is_multiple_of(3) { op.a } else { near },
                op.c,
            );
            let text = if op.what.is_multiple_of(3) {
                String::new()
            } else {
                op.text()
            };

            let before = plain(document.paragraphs());
            // Soft breaks are shown as a bar, to tell them from the ends of paragraphs.
            let shown = |paras: &[Paragraph]| {
                let texts: Vec<String> = paras.iter().map(|p| p.text.replace('\n', "|")).collect();
                texts.join("\n")
            };
            let offset = |place: Place| {
                let row = before.iter().position(|p| p.id == place.para).unwrap();
                let above = before[..row].iter();
                above.map(|p| p.text.chars().count() + 1).sum::<usize>() + place.at
            };
            let (from, to) = (
                offset(start).min(offset(end)),
                offset(start).max(offset(end)),
            );
            let mut expected: Vec<char> = shown(&before).chars().collect();
            expected.splice(from..to, text.chars());
            let expected: String = expected.into_iter().collect();

            match replace_range(&document, DRAFT, start, end, &text, &mut ParaId::random) {
                Ok((commands, cursor)) => {
                    document.apply_all(&commands).unwrap();
                    document.check(cursor).unwrap();
                }
                Err(refusal) => {
                    assert_eq!(refusal, Refusal::Nothing);
                    assert!(from == to && text.is_empty());
                }
            }
            assert_eq!(shown(&plain(document.paragraphs())), expected);
            assert_sound(&document);
        }
    }
}
