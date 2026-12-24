// SPDX-License-Identifier: GPL-3.0-or-later
mod common;

use common::*;
use ecrit_core::ParaKind::*;
use ecrit_core::edit::{move_range, replace_range, split};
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
            para(100, SceneHeading, "two"),
            para(101, SceneHeading, "three"),
            para(102, SceneHeading, "four"),
            para(3, Dialogue, "fivethere?"),
        ]
    );
    assert_eq!(cursor, place(3, 4));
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
    for text in [
        "a\r\nb",
        "a\rb",
        "a\nb",
        "a\u{2029}b",
        "a\u{c}b",
        "a\u{85}b",
    ] {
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
    for text in ["\u{2028}Hay.", "\u{b}Hay."] {
        let (paras, cursor, _) = edit(three(), place(2, 5), place(2, 5), text).unwrap();
        assert_eq!(paras[1], para(2, Action, "Dust.\nHay."));
        assert_eq!(cursor, place(2, 10));
    }
}

#[test]
fn control_characters_are_dropped_and_tabs_kept() {
    // Qt takes U+FDD0 and U+FDD1 for the ends of paragraphs. They are not characters.
    let text = "a\0b\tc\u{7}\u{1b}\u{7f}\u{84}\u{9f}\u{fdd0}\u{fdd1}d";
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
                    assert_eq!(shown(&before), expected);
                }
            }
            assert_eq!(shown(&plain(document.paragraphs())), expected);
            assert_sound(&document);
        }
    }
}

// D8: whole lines keep what they are.

#[test]
fn erasing_whole_lines_deletes_them_and_leaves_the_next_paragraph_alone() {
    for (start, end, left) in [(1, 2, &[2, 3][..]), (1, 3, &[3]), (2, 3, &[1, 3])] {
        let (paras, cursor, commands) = edit(three(), place(start, 0), place(end, 0), "").unwrap();
        let expected: Vec<Paragraph> = three()
            .into_iter()
            .filter(|p| left.contains(&(p.id.as_u128() as i32)))
            .collect();
        assert_eq!(paras, expected);
        assert_eq!(cursor, place(end, 0));
        assert!(matches!(&commands[..], [Command::DeleteParas { .. }]));
    }
}

#[test]
fn enter_at_the_start_puts_an_empty_paragraph_above_the_words() {
    for row in 1..=3 {
        let at = place(row, 0);
        let (paras, cursor, commands) = edit(three(), at, at, "\n").unwrap();
        let mut expected = three();
        let above = para(100, expected[row as usize - 1].kind, "");
        expected.insert(row as usize - 1, above);
        assert_eq!(paras, expected);
        assert_eq!(cursor, at);
        assert!(matches!(&commands[..], [Command::InsertParas { .. }]));
    }
}

#[test]
fn enter_in_an_empty_paragraph_or_at_the_end_starts_one_below() {
    let (paras, cursor, _) = edit(three(), place(1, 9), place(1, 9), "\n").unwrap();
    assert_eq!(
        paras[..2],
        [
            para(1, SceneHeading, "INT. BARN"),
            para(100, SceneHeading, "")
        ]
    );
    assert_eq!(cursor, place(100, 0));

    let empty = vec![para(1, Lyric, "")];
    let (paras, cursor, _) = edit(empty, place(1, 0), place(1, 0), "\n").unwrap();
    assert_eq!(paras, [para(1, Lyric, ""), para(100, Lyric, "")]);
    assert_eq!(cursor, place(100, 0));
}

#[test]
fn joining_an_empty_paragraph_with_the_next_removes_the_empty_one() {
    let script = vec![para(1, Action, ""), para(2, SceneHeading, "INT. BARN")];
    let (paras, cursor, _) = edit(script, place(1, 0), place(2, 0), "").unwrap();
    assert_eq!(paras, [para(2, SceneHeading, "INT. BARN")]);
    assert_eq!(cursor, place(2, 0));

    // The other way round the words are above, and they stay as they are too.
    let script = vec![para(1, SceneHeading, "INT. BARN"), para(2, Action, "")];
    let (paras, cursor, _) = edit(script, place(1, 9), place(2, 0), "").unwrap();
    assert_eq!(paras, [para(1, SceneHeading, "INT. BARN")]);
    assert_eq!(cursor, place(1, 9));
}

#[test]
fn words_that_are_left_keep_their_paragraph() {
    // From the start of the first into the last: only the last has words left.
    let (paras, cursor, _) = edit(three(), place(1, 0), place(3, 6), "").unwrap();
    assert_eq!(paras, [para(3, Dialogue, "there?")]);
    assert_eq!(cursor, place(3, 0));

    let (paras, cursor, _) = edit(three(), place(1, 0), place(3, 6), "Is ").unwrap();
    assert_eq!(paras, [para(3, Dialogue, "Is there?")]);
    assert_eq!(cursor, place(3, 3));

    // Lines pasted over letters at the start of a paragraph go above what is left of it.
    let (paras, cursor, _) = edit(three(), place(3, 0), place(3, 6), "one\ntwo ").unwrap();
    assert_eq!(
        paras[2..],
        [para(100, Dialogue, "one"), para(3, Dialogue, "two there?")]
    );
    assert_eq!(cursor, place(3, 4));
}

#[test]
fn whole_lines_pasted_over_whole_lines_leave_the_next_paragraph_alone() {
    for start in [place(1, 0), place(1, 5)] {
        let (paras, cursor, _) = edit(three(), start, place(3, 0), "one\ntwo\n").unwrap();
        assert_eq!(paras.len(), 3);
        assert_eq!((paras[0].id, paras[0].kind), (id(1), SceneHeading));
        assert_eq!(paras[1], para(100, SceneHeading, "two"));
        assert_eq!(paras[2], three()[2]);
        assert_eq!(cursor, place(3, 0));
    }
}

#[test]
fn an_empty_paragraph_after_the_range_is_left_alone_too() {
    let script = vec![para(1, SceneHeading, "INT. BARN"), para(2, Lyric, "")];
    let (paras, cursor, _) = edit(script, place(1, 5), place(2, 0), "LOFT\n").unwrap();
    assert_eq!(
        paras,
        [para(1, SceneHeading, "INT. LOFT"), para(2, Lyric, "")]
    );
    assert_eq!(cursor, place(2, 0));
}

#[test]
fn a_paragraph_break_over_a_paragraph_break_is_nothing() {
    let refusal = edit(three(), place(1, 9), place(2, 0), "\n").unwrap_err();
    assert_eq!(refusal, Refusal::Nothing);
}

#[test]
fn erasing_everything_before_an_empty_last_paragraph_leaves_one_empty_action() {
    let mut script = three();
    script.push(para(4, Lyric, ""));
    let (paras, cursor, _) = edit(script, place(1, 0), place(4, 0), "").unwrap();
    assert_eq!(paras, [para(4, Action, "")]);
    assert_eq!(cursor, place(4, 0));
}

#[test]
fn split_gives_the_new_paragraph_the_kind_asked_for() {
    let try_split = |script: Vec<Paragraph>, at| {
        let mut document = Document::new(DRAFT, script);
        let (commands, cursor) = split(&document, DRAFT, at, Note, &mut || id(100))?;
        document.apply_all(&commands)?;
        document.check(cursor)?;
        Ok::<_, Refusal>((plain(document.paragraphs()), cursor))
    };
    let (paras, cursor) = try_split(three(), place(2, 2)).unwrap();
    assert_eq!(paras[1..3], [para(2, Action, "Du"), para(100, Note, "st.")]);
    assert_eq!(cursor, place(100, 0));

    let (paras, cursor) = try_split(three(), place(1, 0)).unwrap();
    assert_eq!(
        paras[..2],
        [para(100, Note, ""), para(1, SceneHeading, "INT. BARN")]
    );
    assert_eq!(cursor, place(1, 0));

    let (paras, cursor) = try_split(vec![para(1, Action, "")], place(1, 0)).unwrap();
    assert_eq!(paras, [para(1, Action, ""), para(100, Note, "")]);
    assert_eq!(cursor, place(100, 0));

    assert_eq!(try_split(three(), place(1, 99)), Err(Refusal::OutOfRange));
}

// D9: dragging text is one step.

/// Five paragraphs: a scene of three and one more heading with a line under it.
fn five() -> Vec<Paragraph> {
    vec![
        para(1, SceneHeading, "INT. BARN"),
        para(2, Character, "MARA"),
        para(3, Dialogue, "Who’s there?"),
        para(4, SceneHeading, "EXT. FIELD"),
        para(5, Action, "Wind. 😀 Rain."),
    ]
}

fn drag(start: Place, end: Place, to: Place) -> Result<(Vec<Paragraph>, Place, usize), Refusal> {
    let mut document = Document::new(DRAFT, five());
    let mut next = 99;
    let mut new_ids = || {
        next += 1;
        id(next)
    };
    let (commands, cursor) = move_range(&document, DRAFT, start, end, to, &mut new_ids)?;
    let mut mirror = Mirror(five());
    let (notices, reverse) = document.apply_all(&commands).unwrap();
    mirror.follow(&notices);
    let after = plain(document.paragraphs());
    assert_eq!(mirror.0, after);
    document.check(cursor).unwrap();
    document.apply_all(&reverse).unwrap();
    assert_eq!(
        plain(document.paragraphs()),
        five(),
        "the way back must be exact"
    );
    assert_eq!(
        move_range(&document, DRAFT, end, start, to, &mut ParaId::random).map(|(c, _)| c.len()),
        Ok(commands.len()),
        "a selection made backwards is the same selection"
    );
    Ok((after, cursor, commands.len()))
}

fn five_in_order(numbers: [usize; 5]) -> Vec<Paragraph> {
    numbers.iter().map(|n| five()[n - 1].clone()).collect()
}

#[test]
fn dragging_words_inside_a_paragraph() {
    let (paras, cursor, _) = drag(place(5, 0), place(5, 6), place(5, 13)).unwrap();
    assert_eq!(paras[4], para(5, Action, "😀 Rain.Wind. "));
    assert_eq!(cursor, place(5, 13));
    let (paras, cursor, _) = drag(place(5, 6), place(5, 8), place(5, 0)).unwrap();
    assert_eq!(paras[4], para(5, Action, "😀 Wind. Rain."));
    assert_eq!(cursor, place(5, 2));
}

#[test]
fn dragging_words_to_another_paragraph() {
    for (start, end, to, from_text, to_text, at) in [
        (
            place(5, 6),
            place(5, 8),
            place(1, 5),
            "Wind. Rain.",
            "INT. 😀 BARN",
            7,
        ),
        (
            place(1, 5),
            place(1, 9),
            place(5, 0),
            "INT. ",
            "BARNWind. 😀 Rain.",
            4,
        ),
    ] {
        let (paras, cursor, commands) = drag(start, end, to).unwrap();
        let text = |id| &paras.iter().find(|p| p.id == id).unwrap().text;
        assert_eq!(text(start.para), from_text);
        assert_eq!(text(to.para), to_text);
        assert_eq!(cursor, Place { at, ..to });
        assert_eq!((paras.len(), commands), (5, 2));
    }
}

#[test]
fn whole_paragraphs_move_as_they_are() {
    // The scene in rows 1 to 3, selected in each of the ways a hand selects it.
    let selections = [(place(1, 0), place(4, 0)), (place(1, 0), place(3, 12))];
    for (start, end) in selections {
        let (paras, cursor, commands) = drag(start, end, place(5, 13)).unwrap();
        assert_eq!(paras, five_in_order([4, 5, 1, 2, 3]));
        assert_eq!((cursor, commands), (place(3, 12), 1));
        let (paras, ..) = drag(start, end, place(5, 0)).unwrap();
        assert_eq!(paras, five_in_order([4, 1, 2, 3, 5]));
    }
    let selections = [
        (place(4, 0), place(5, 0)),
        (place(4, 0), place(4, 10)),
        (place(3, 12), place(4, 10)),
        (place(3, 12), place(5, 0)),
    ];
    for (start, end) in selections {
        let (paras, cursor, commands) = drag(start, end, place(1, 0)).unwrap();
        assert_eq!(paras, five_in_order([4, 1, 2, 3, 5]));
        assert_eq!((cursor, commands), (place(4, 10), 1));
        let (paras, ..) = drag(start, end, place(1, 9)).unwrap();
        assert_eq!(paras, five_in_order([1, 4, 2, 3, 5]));
    }
}

#[test]
fn whole_paragraphs_dropped_into_words_part_them() {
    let (paras, cursor, _) = drag(place(1, 0), place(3, 0), place(5, 6)).unwrap();
    let mut expected = five_in_order([3, 4, 5, 1, 2]);
    expected[2].text = "Wind. ".to_owned();
    expected.push(para(100, Action, "😀 Rain."));
    assert_eq!(paras, expected);
    assert_eq!(cursor, place(2, 4));
}

#[test]
fn words_and_whole_paragraphs_move_together() {
    // "there?" with the heading below it and "Wind. ", put into the first heading after "INT. ".
    let (paras, cursor, _) = drag(place(3, 6), place(5, 6), place(1, 5)).unwrap();
    assert_eq!(
        paras,
        [
            para(1, SceneHeading, "INT. there?"),
            para(4, SceneHeading, "EXT. FIELD"),
            para(100, SceneHeading, "Wind. BARN"),
            para(2, Character, "MARA"),
            para(3, Dialogue, "Who’s 😀 Rain."),
        ]
    );
    assert_eq!(cursor, place(100, 6));

    // The same in front of the heading, which stays a paragraph of its own words.
    let (paras, cursor, _) = drag(place(3, 6), place(5, 6), place(1, 0)).unwrap();
    assert_eq!(
        paras,
        [
            para(100, Dialogue, "there?"),
            para(4, SceneHeading, "EXT. FIELD"),
            para(1, SceneHeading, "Wind. INT. BARN"),
            para(2, Character, "MARA"),
            para(3, Dialogue, "Who’s 😀 Rain."),
        ]
    );
    assert_eq!(cursor, place(1, 6));

    // From the start of a heading into the next line: the heading moves, the line keeps its rest.
    let (paras, cursor, _) = drag(place(4, 0), place(5, 6), place(1, 9)).unwrap();
    assert_eq!(
        paras,
        [
            para(1, SceneHeading, "INT. BARN"),
            para(4, SceneHeading, "EXT. FIELD"),
            para(100, Action, "Wind. "),
            para(2, Character, "MARA"),
            para(3, Dialogue, "Who’s there?"),
            para(5, Action, "😀 Rain."),
        ]
    );
    assert_eq!(cursor, place(100, 6));
}

#[test]
fn a_drag_past_words_of_its_own_edge_leaves_every_paragraph_in_place() {
    // "MARA" keeps its row and "Who’s there?" keeps its ID wherever the range goes.
    let expect = |to, first: &str, third: &str, at| {
        let (paras, cursor, commands) = drag(place(1, 5), place(3, 3), to).unwrap();
        let mut expected = five();
        expected[0].text = first.to_owned();
        expected[2].text = third.to_owned();
        assert_eq!(paras, expected);
        assert_eq!((cursor, commands), (place(3, at), 2));
    };
    expect(place(3, 6), "INT. ’s BARN", "Whothere?", 3);
    expect(place(3, 12), "INT. ’s there?BARN", "Who", 3);
    expect(place(1, 2), "INBARN", "WhoT. ’s there?", 3);
    expect(place(1, 0), "BARN", "WhoINT. ’s there?", 3);
}

#[test]
fn dropping_a_selection_into_itself_or_where_it_stands_is_nothing() {
    for (start, end, to) in [
        (place(1, 3), place(4, 2), place(2, 1)),
        (place(1, 3), place(4, 2), place(1, 3)),
        (place(1, 3), place(4, 2), place(4, 2)),
        (place(5, 2), place(5, 6), place(5, 4)),
        (place(2, 0), place(4, 0), place(4, 0)),
        (place(2, 0), place(3, 12), place(1, 9)),
        (place(2, 0), place(3, 12), place(4, 0)),
        // Nothing selected, and only a paragraph break selected.
        (place(2, 1), place(2, 1), place(5, 0)),
        (place(1, 9), place(2, 0), place(5, 0)),
    ] {
        assert_eq!(
            drag(start, end, to),
            Err(Refusal::Nothing),
            "{start:?} {end:?} {to:?}"
        );
    }
}

#[test]
fn an_empty_paragraph_can_be_dragged() {
    let mut document = Document::new(DRAFT, vec![para(1, Note, ""), para(2, Action, "a")]);
    let (commands, _) = move_range(
        &document,
        DRAFT,
        place(1, 0),
        place(2, 0),
        place(2, 1),
        &mut ParaId::random,
    )
    .unwrap();
    document.apply_all(&commands).unwrap();
    assert_eq!(
        plain(document.paragraphs()),
        [para(2, Action, "a"), para(1, Note, "")]
    );
}

#[test]
fn a_drag_with_places_that_do_not_exist_is_refused() {
    let try_drag = |start, end, to| drag(start, end, to).unwrap_err();
    let (a, b, c) = (place(1, 0), place(1, 4), place(2, 0));
    assert_eq!(try_drag(place(9, 0), b, c), Refusal::UnknownParagraph);
    assert_eq!(try_drag(a, place(1, 10), c), Refusal::OutOfRange);
    assert_eq!(try_drag(a, b, place(2, 5)), Refusal::OutOfRange);
    assert_eq!(try_drag(a, b, place(9, 0)), Refusal::UnknownParagraph);
}

/// Wherever a selection is dropped, the letters end up in the order that cutting and pasting gives,
/// and every paragraph selected whole is still the same paragraph.
#[test]
fn random_drags_keep_every_letter_and_every_whole_paragraph() {
    let letters =
        |paras: &[Paragraph]| -> Vec<char> { paras.iter().flat_map(|p| p.text.chars()).collect() };
    for seed in 0..20 {
        let mut random = Random(seed);
        let mut document = Document::new(DRAFT, five());
        for _ in 0..200 {
            let op = Op::random(&mut random);
            let near = op.a + op.b % 4;
            let (start, end) = (
                op.place(&document, op.a, op.b),
                op.place(&document, near, op.c),
            );
            let to = op.place(&document, op.c, op.what);
            let before = plain(document.paragraphs());
            let offset = |place: Place| {
                let row = document.check(place).unwrap();
                letters(&before[..row]).len() + place.at
            };
            let rows = (document.check(start).unwrap(), document.check(end).unwrap());
            let (from, until) = (
                offset(start).min(offset(end)),
                offset(start).max(offset(end)),
            );

            let Ok((commands, cursor)) =
                move_range(&document, DRAFT, start, end, to, &mut ParaId::random)
            else {
                continue;
            };
            let mut expected = letters(&before);
            let moved: Vec<char> = expected.drain(from..until).collect();
            let target = if offset(to) >= until {
                offset(to) - moved.len()
            } else {
                offset(to)
            };
            expected.splice(target..target, moved.iter().copied());

            document.apply_all(&commands).unwrap();
            let after = plain(document.paragraphs());
            assert_eq!(letters(&after), expected);
            let row = document.check(cursor).unwrap();
            assert_eq!(
                letters(&after[..row]).len() + cursor.at,
                target + moved.len()
            );
            let inner = rows.0.min(rows.1) + 1..rows.0.max(rows.1);
            for para in before.get(inner).unwrap_or_default() {
                assert!(after.contains(para), "{para:?} is not the same any more");
            }
            assert_sound(&document);
        }
    }
}
