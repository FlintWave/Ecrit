// SPDX-License-Identifier: GPL-3.0-or-later
mod common;

use common::*;
use ecrit_core::ParaKind::*;
use ecrit_core::edit::{insert_paras, move_range, replace_range, split};
use ecrit_core::{Command, Document, ParaId, Paragraph, PartId, Place, Refusal};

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
            para(100, Action, "two"),
            para(101, Action, "three"),
            para(102, Action, "four"),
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
            part: DRAFT,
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
            part: DRAFT,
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
    let text = "\u{feff}a\0b\tc\u{7}\u{1b}\u{7f}\u{84}\u{9f}\u{fdd0}\u{fdd1}\u{200b}\u{2060}\u{202a}\u{202e}d";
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
    assert_eq!(paras, [para(100, Action, "")]);
    assert_eq!(cursor, place(100, 0));

    let (paras, ..) = edit(three(), place(3, 12), place(1, 0), "").unwrap();
    assert_eq!(paras, [para(100, Action, "")]);

    for kinds in [[Action, Action], [SceneHeading, Lyric]] {
        let two = vec![para(1, kinds[0], "a"), para(2, kinds[1], "b")];
        let (paras, ..) = edit(two, place(1, 0), place(2, 1), "").unwrap();
        assert_eq!(paras, [para(100, Action, "")]);
    }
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
fn typing_over_everything_makes_a_new_paragraph_of_the_first_kind() {
    let (paras, cursor, _) = edit(three(), place(1, 0), place(3, 12), "x").unwrap();
    assert_eq!(paras, [para(100, SceneHeading, "x")]);
    assert_eq!(cursor, place(100, 1));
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
    let other = PartId::from_u128(1);
    let at = place(1, 0);
    let refusal = replace_range(&document, other, at, at, "x", &mut ParaId::random);
    assert_eq!(refusal, Err(Refusal::UnknownPart));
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
            // The one difference: words put in place of whole lines stay a line of their own.
            let (low, high) = if offset(start) <= offset(end) {
                (start, end)
            } else {
                (end, start)
            };
            let everything = from == 0 && to == shown(&before).chars().count();
            let whole_lines = low.para != high.para && low.at == 0 && high.at == 0 && !everything;
            if whole_lines && !text.is_empty() && !text.ends_with('\n') {
                expected.insert(from + text.chars().count(), '\n');
            }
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
    let (paras, cursor, _) = edit(three(), place(1, 5), place(3, 0), "one\ntwo\n").unwrap();
    let new = [para(1, SceneHeading, "INT. one"), para(100, Action, "two")];
    assert_eq!(paras[..2], new);
    assert_eq!((&paras[2], paras.len()), (&three()[2], 3));
    assert_eq!(cursor, place(3, 0));

    let (paras, cursor, _) = edit(three(), place(1, 0), place(3, 0), "one\ntwo\n").unwrap();
    let new = [para(100, SceneHeading, "one"), para(101, Action, "two")];
    assert_eq!(paras[..2], new);
    assert_eq!((&paras[2], paras.len()), (&three()[2], 3));
    assert_eq!(cursor, place(3, 0));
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
    let empty = vec![para(1, Lyric, ""), para(2, Action, "a")];
    let refusal = edit(empty, place(1, 0), place(2, 0), "\r\n").unwrap_err();
    assert_eq!(refusal, Refusal::Nothing);
}

#[test]
fn erasing_everything_before_an_empty_last_paragraph_leaves_one_empty_action() {
    let mut script = three();
    script.push(para(4, Lyric, ""));
    let (paras, cursor, _) = edit(script, place(1, 0), place(4, 0), "").unwrap();
    assert_eq!(paras, [para(100, Action, "")]);
    assert_eq!(cursor, place(100, 0));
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
    let mut mirror = Mirror(five(), vec![]);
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
fn one_paragraphs_words_dropped_among_words_are_words() {
    // The cue without its line break, as a double click selects it, dropped into a line of action.
    let (paras, cursor, commands) = drag(place(2, 0), place(2, 4), place(5, 6)).unwrap();
    let mut expected = five();
    expected[1].text = String::new();
    expected[4].text = "Wind. MARA😀 Rain.".to_owned();
    assert_eq!(paras, expected);
    assert_eq!((cursor, commands), (place(5, 10), 2));

    // With the line break it is a line, and between paragraphs it is one too.
    let (paras, ..) = drag(place(2, 0), place(3, 0), place(5, 6)).unwrap();
    assert_eq!(paras[4], five()[1]);
    let (paras, ..) = drag(place(1, 9), place(2, 4), place(5, 6)).unwrap();
    assert_eq!(paras[4], five()[1]);
    for (to, order) in [
        (place(5, 0), [1, 3, 4, 2, 5]),
        (place(5, 13), [1, 3, 4, 5, 2]),
    ] {
        let (paras, ..) = drag(place(2, 0), place(2, 4), to).unwrap();
        assert_eq!(paras, five_in_order(order));
    }
}

#[test]
fn a_heading_whose_words_are_dragged_away_stays_empty() {
    let (paras, cursor, _) = drag(place(4, 0), place(4, 10), place(2, 2)).unwrap();
    let mut expected = five();
    expected[1].text = "MAEXT. FIELDRA".to_owned();
    expected[3].text = String::new();
    assert_eq!((paras, cursor), (expected, place(2, 12)));
}

#[test]
fn part_of_a_paragraph_can_be_dropped_at_the_edge_of_the_next() {
    let moved = |script: &[Paragraph], start, end, to| {
        let mut document = Document::new(DRAFT, script.to_vec());
        let new_ids = &mut ParaId::random;
        let (commands, cursor) = move_range(&document, DRAFT, start, end, to, new_ids).unwrap();
        document.apply_all(&commands).unwrap();
        (plain(document.paragraphs()), cursor)
    };
    // The end of a paragraph to the start of the next, and the start of one to the end of the last.
    let (paras, cursor) = moved(&five(), place(1, 5), place(1, 9), place(2, 0));
    let mut expected = five();
    expected[0].text = "INT. ".to_owned();
    expected[1].text = "BARNMARA".to_owned();
    assert_eq!((paras, cursor), (expected, place(2, 4)));
    let (paras, cursor) = moved(&five(), place(5, 0), place(5, 6), place(4, 10));
    let mut expected = five();
    expected[3].text = "EXT. FIELDWind. ".to_owned();
    expected[4].text = "😀 Rain.".to_owned();
    assert_eq!((paras, cursor), (expected, place(4, 16)));

    // Into an empty paragraph right below, which stays what it is.
    let mut script = five();
    script[1].text.clear();
    let (paras, cursor) = moved(&script, place(1, 5), place(1, 9), place(2, 0));
    script[0].text = "INT. ".to_owned();
    script[1].text = "BARN".to_owned();
    assert_eq!((paras, cursor), (script, place(2, 4)));
}

#[test]
fn an_empty_paragraph_at_the_start_of_a_longer_drag_goes_along() {
    let mut script = five();
    script[1].text.clear();
    let mut document = Document::new(DRAFT, script.clone());
    let (start, end, to) = (place(2, 0), place(3, 12), place(5, 13));
    let (commands, _) = move_range(&document, DRAFT, start, end, to, &mut ParaId::random).unwrap();
    document.apply_all(&commands).unwrap();
    let order = [0, 3, 4, 1, 2].map(|row: usize| script[row].clone());
    assert_eq!(plain(document.paragraphs()), order);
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
        // Right beside where it stands, with only a paragraph break between: whole paragraphs, or a
        // range over several.
        (place(3, 0), place(3, 12), place(2, 4)),
        (place(3, 0), place(3, 12), place(4, 0)),
        (place(1, 5), place(2, 4), place(3, 0)),
        (place(2, 0), place(3, 6), place(1, 9)),
        (place(1, 5), place(3, 0), place(3, 0)),
        (place(5, 6), place(4, 0), place(3, 12)),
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
fn a_whole_paragraph_dropped_on_the_empty_one_beside_it_stays_where_it_is() {
    let script = vec![para(1, Note, ""), para(2, Action, "a"), para(3, Note, "")];
    let document = Document::new(DRAFT, script);
    for to in [place(1, 0), place(3, 0)] {
        let new_ids = &mut ParaId::random;
        let plan = move_range(&document, DRAFT, place(2, 0), place(2, 1), to, new_ids);
        assert_eq!(plan, Err(Refusal::Nothing));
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

            let plan = move_range(&document, DRAFT, start, end, to, &mut ParaId::random);
            if plan == Err(Refusal::Nothing) {
                // Counted with a place for every paragraph break, the target is in the range, or only
                // a break away from it, or the range holds no words and no paragraph.
                let spot = |place: Place| offset(place) + document.check(place).unwrap();
                let (low, high) = (spot(start).min(spot(end)), spot(start).max(spot(end)));
                let inside = (low..=high).contains(&spot(to));
                let near = inside
                    || spot(to) == high + 1 && to.at == 0
                    || spot(to) + 1 == low && start.at.min(end.at) == 0;
                let whole = |row: usize| {
                    let from = spot(Place {
                        para: before[row].id,
                        at: 0,
                    });
                    low <= from && from + before[row].text.chars().count() <= high
                };
                let to_row = document.check(to).unwrap();
                let beside = (0..before.len()).any(|row| whole(row) && row.abs_diff(to_row) == 1)
                    && (to.at == 0 || to.at == before[to_row].text.chars().count());
                // An empty paragraph at the very end of a range is what a break ends at.
                let mut upper = rows.0.min(rows.1)..rows.0.max(rows.1);
                let only_a_break = from == until && !upper.any(whole);
                assert!(
                    start == end || near || beside || only_a_break,
                    "{start:?} {end:?} {to:?} {before:?}"
                );
                // Part of one paragraph can go anywhere outside itself.
                let mut upper = rows.0.min(rows.1)..rows.0.max(rows.1);
                let is_part = from < until
                    && !upper.any(whole)
                    && (0..before.len()).any(|row| {
                        let above = letters(&before[..row]).len();
                        let below = above + before[row].text.chars().count();
                        above <= from && until <= below && (above, below) != (from, until)
                    });
                assert!(inside || !is_part, "{start:?} {end:?} {to:?} {before:?}");
                continue;
            }
            let (commands, cursor) = plan.unwrap();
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

// D14: what a screenwriter expects.

#[test]
fn a_deleted_scene_leaves_none_of_its_ids_behind() {
    let gone = |paras: &[Paragraph]| {
        [1, 2, 3]
            .iter()
            .all(|&n| paras.iter().all(|p| p.id != id(n)))
    };
    // To the end of its last line: the empty line that is left is new, and an Action.
    let (paras, cursor, _) = edit(five(), place(1, 0), place(3, 12), "").unwrap();
    assert_eq!(paras[0], para(100, Action, ""));
    assert_eq!((&paras[1..], cursor), (&five()[3..], place(100, 0)));
    // To the start of the next heading: nothing is left.
    let (paras, cursor, _) = edit(five(), place(1, 0), place(4, 0), "").unwrap();
    assert_eq!((&paras[..], cursor), (&five()[3..], place(4, 0)));

    // Typed over: a new paragraph of the first one's kind, and the next heading is left alone.
    for end in [place(3, 12), place(4, 0)] {
        let (paras, cursor, _) = edit(five(), place(1, 0), end, "INT. LOFT").unwrap();
        assert_eq!(paras[0], para(100, SceneHeading, "INT. LOFT"));
        assert_eq!((&paras[1..], cursor), (&five()[3..], place(100, 9)));

        let (paras, ..) = edit(five(), place(1, 0), end, "INT. LOFT\nHay.\nMore hay.").unwrap();
        assert!(gone(&paras));
        let new = [
            para(100, SceneHeading, "INT. LOFT"),
            para(101, Action, "Hay."),
            para(102, Action, "More hay."),
        ];
        assert_eq!((&paras[..3], &paras[3..]), (&new[..], &five()[3..]));
    }

    // Into the middle of a paragraph: the words that are left there are still that paragraph.
    let (paras, cursor, _) = edit(five(), place(1, 0), place(3, 6), "x").unwrap();
    assert_eq!(paras[0], para(3, Dialogue, "xthere?"));
    assert_eq!((&paras[1..], cursor), (&five()[3..], place(3, 1)));
    let (paras, ..) = edit(five(), place(1, 0), place(3, 6), "x\ny ").unwrap();
    let expected = [para(100, SceneHeading, "x"), para(3, Dialogue, "y there?")];
    assert_eq!(paras[..2], expected);
}

#[test]
fn enter_over_whole_lines_leaves_an_empty_action() {
    let (paras, cursor, _) = edit(five(), place(1, 0), place(2, 0), "\n").unwrap();
    assert_eq!(paras[0], para(100, Action, ""));
    assert_eq!((&paras[1..], cursor), (&five()[1..], place(2, 0)));
}

#[test]
fn retyping_inside_one_paragraph_keeps_its_id() {
    let (paras, ..) = edit(five(), place(1, 0), place(1, 9), "EXT. ROOF").unwrap();
    assert_eq!(paras[0], para(1, SceneHeading, "EXT. ROOF"));
    let (paras, ..) = edit(five(), place(1, 0), place(1, 9), "").unwrap();
    assert_eq!(paras[0], para(1, SceneHeading, ""));
}

#[test]
fn pasted_lines_take_the_kind_that_follows() {
    let next = [
        (SceneHeading, Action),
        (Transition, Action),
        (Section(2), Action),
        (Synopsis, Action),
        (ComicPage, Action),
        (ComicPanel, Action),
        (Character, Dialogue),
        (Parenthetical, Dialogue),
        (Action, Action),
        (Dialogue, Dialogue),
        (Lyric, Lyric),
        (Centered, Centered),
        (Note, Note),
        (CutText, CutText),
        (PageBreak, Action),
    ];
    for (kind, following) in next {
        let script = || vec![para(1, kind, "one"), para(2, Note, "end")];
        let kinds = |start, end, text| {
            let (paras, ..) = edit(script(), start, end, text).unwrap();
            paras.iter().map(|p| p.kind).collect::<Vec<_>>()
        };
        // At the end, over the end of the first into the second, and over both.
        let end = place(1, 3);
        assert_eq!(
            kinds(end, end, "\nx\ny"),
            [kind, following, following, Note]
        );
        assert_eq!(kinds(end, end, "x\n"), [kind, following, Note]);
        assert_eq!(
            kinds(end, place(2, 3), "x\ny\nz"),
            [kind, following, following]
        );
        assert_eq!(
            kinds(place(1, 0), place(2, 3), "x\ny\nz"),
            [kind, following, following]
        );
        // In front of words, which stay what they are. No line above them starts a new scene.
        let above = if following == kind { kind } else { Action };
        let start = place(1, 0);
        assert_eq!(kinds(start, start, "x\ny\nz"), [above, above, kind, Note]);
        assert_eq!(kinds(start, start, "x\n"), [above, kind, Note]);
        assert_eq!(kinds(start, place(1, 2), "x\ny"), [above, kind, Note]);
        assert_eq!(kinds(start, start, "\n"), [kind, kind, Note]);
        // Over all of it the first line is what it was.
        assert_eq!(kinds(start, end, "x\ny"), [kind, following, Note]);
        assert_eq!(kinds(place(1, 1), place(1, 1), "x\n"), [kind, kind, Note]);
        // Enter alone pastes no lines.
        assert_eq!(kinds(end, end, "\n"), [kind, kind, Note]);
        assert_eq!(
            kinds(place(1, 1), place(1, 1), "\n\n"),
            [kind, kind, kind, Note]
        );
    }
}

fn put_paras(
    script: Vec<Paragraph>,
    at: Place,
    paras: Vec<Paragraph>,
) -> Result<(Vec<Paragraph>, Place), Refusal> {
    put_paras_over(script, at, at, paras)
}

fn put_paras_over(
    script: Vec<Paragraph>,
    start: Place,
    end: Place,
    paras: Vec<Paragraph>,
) -> Result<(Vec<Paragraph>, Place), Refusal> {
    let mut document = Document::new(DRAFT, script.clone());
    let mut next = 99;
    let mut new_ids = || {
        next += 1;
        id(next)
    };
    let (commands, cursor) = insert_paras(&document, DRAFT, start, end, paras, &mut new_ids)?;
    let (notices, reverse) = document.apply_all(&commands).unwrap();
    document.check(cursor).unwrap();
    let after = plain(document.paragraphs());
    let mut mirror = Mirror(script.clone(), vec![]);
    mirror.follow(&notices);
    assert_eq!(mirror.0, after);
    document.apply_all(&reverse).unwrap();
    assert_eq!(plain(document.paragraphs()), script);
    Ok((after, cursor))
}

/// A scene from elsewhere.
fn scene() -> Vec<Paragraph> {
    vec![para(8, SceneHeading, "INT. LOFT"), para(9, Action, "Hay.")]
}

#[test]
fn pasted_paragraphs_keep_their_ids_and_kinds() {
    for (at, row) in [
        (place(1, 0), 0),
        (place(1, 9), 1),
        (place(2, 0), 1),
        (place(5, 13), 5),
    ] {
        let (paras, cursor) = put_paras(five(), at, scene()).unwrap();
        let mut expected = five();
        expected.splice(row..row, scene());
        assert_eq!((paras, cursor), (expected, place(9, 4)));
    }
}

#[test]
fn pasted_paragraphs_part_the_words_they_are_put_into() {
    let (paras, cursor) = put_paras(five(), place(5, 6), scene()).unwrap();
    let mut expected = five()[..4].to_vec();
    expected.push(para(5, Action, "Wind. "));
    expected.extend(scene());
    expected.push(para(100, Action, "😀 Rain."));
    assert_eq!((paras, cursor), (expected, place(9, 4)));
}

#[test]
fn pasted_paragraphs_take_the_place_of_an_empty_one() {
    let (paras, _) = put_paras(vec![para(1, Lyric, "")], place(1, 0), scene()).unwrap();
    assert_eq!(paras, scene());
    let mut script = five();
    script[1].text.clear();
    let (paras, _) = put_paras(script.clone(), place(2, 0), scene()).unwrap();
    script.splice(1..2, scene());
    assert_eq!(paras, script);
}

#[test]
fn a_pasted_id_that_is_taken_is_replaced() {
    let copy = vec![
        five()[0].clone(),
        para(8, Note, "a"),
        para(8, Note, "b"),
        five()[1].clone(),
    ];
    let (paras, cursor) = put_paras(five(), place(5, 13), copy).unwrap();
    assert_eq!(
        paras[5..],
        [
            para(100, SceneHeading, "INT. BARN"),
            para(8, Note, "a"),
            para(101, Note, "b"),
            para(102, Character, "MARA"),
        ]
    );
    assert_eq!((&paras[..5], cursor), (&five()[..], place(102, 4)));
}

/// Pastes the scene over a range chosen in either direction.
fn scene_over(start: Place, end: Place) -> Vec<Paragraph> {
    let (paras, cursor) = put_paras_over(five(), start, end, scene()).unwrap();
    assert_eq!(cursor, place(9, 4));
    let backwards = put_paras_over(five(), end, start, scene()).unwrap();
    assert_eq!(backwards, (paras.clone(), cursor));
    paras
}

/// The script of five with the scene in place of some rows.
fn five_with_scene_at(rows: std::ops::Range<usize>) -> Vec<Paragraph> {
    let mut expected = five();
    expected.splice(rows, scene());
    expected
}

#[test]
fn paragraphs_pasted_over_words_of_one_paragraph() {
    // Words on both sides: those before are the paragraph, those after a new one of its kind.
    let mut expected = five_with_scene_at(3..3);
    expected[2].text = "Who’s".to_owned();
    expected.insert(5, para(100, Dialogue, "re?"));
    assert_eq!(scene_over(place(3, 5), place(3, 9)), expected);

    // Words on one side only are still the same paragraph.
    let mut expected = five_with_scene_at(3..3);
    expected[2].text = "Who’s".to_owned();
    assert_eq!(scene_over(place(3, 5), place(3, 12)), expected);
    let mut expected = five_with_scene_at(2..2);
    expected[4].text = "there?".to_owned();
    assert_eq!(scene_over(place(3, 0), place(3, 6)), expected);
}

#[test]
fn paragraphs_pasted_over_several_leave_the_words_at_both_ends_alone() {
    let mut expected = five_with_scene_at(1..3);
    expected[0].text = "INT.".to_owned();
    expected[3].text = "FIELD".to_owned();
    assert_eq!(scene_over(place(1, 4), place(4, 5)), expected);

    // The same with neighbors, and with nothing selected but the break between them.
    let mut expected = five_with_scene_at(1..1);
    expected[0].text = "INT.".to_owned();
    expected[3].text = "RA".to_owned();
    assert_eq!(scene_over(place(1, 4), place(2, 2)), expected);
    assert_eq!(
        scene_over(place(1, 9), place(2, 0)),
        five_with_scene_at(1..1)
    );

    // Words left at one end only.
    let mut expected = five_with_scene_at(1..3);
    expected[0].text = "INT.".to_owned();
    assert_eq!(scene_over(place(1, 4), place(3, 12)), expected);
    let mut expected = five_with_scene_at(0..2);
    expected[2].text = "there?".to_owned();
    assert_eq!(scene_over(place(1, 0), place(3, 6)), expected);
}

#[test]
fn paragraphs_pasted_over_whole_ones_take_their_place() {
    // One, with and without its line break, and several.
    assert_eq!(
        scene_over(place(2, 0), place(2, 4)),
        five_with_scene_at(1..2)
    );
    assert_eq!(
        scene_over(place(2, 0), place(3, 0)),
        five_with_scene_at(1..2)
    );
    assert_eq!(
        scene_over(place(2, 0), place(4, 0)),
        five_with_scene_at(1..3)
    );
    assert_eq!(
        scene_over(place(2, 0), place(3, 12)),
        five_with_scene_at(1..3)
    );
    assert_eq!(
        scene_over(place(4, 0), place(5, 13)),
        five_with_scene_at(3..5)
    );

    // The record says just that: out with the old ones, in with the new.
    let document = Document::new(DRAFT, five());
    let (start, end) = (place(2, 0), place(2, 4));
    let new_ids = &mut ParaId::random;
    let (commands, _) = insert_paras(&document, DRAFT, start, end, scene(), new_ids).unwrap();
    assert!(matches!(
        &commands[..],
        [Command::DeleteParas { .. }, Command::InsertParas { .. }]
    ));

    // An empty paragraph right after the range is left alone, like any other.
    let mut script = five();
    script[3].text.clear();
    let (paras, _) = put_paras_over(script.clone(), place(2, 0), place(4, 0), scene()).unwrap();
    script.splice(1..3, scene());
    assert_eq!(paras, script);
}

#[test]
fn paragraphs_pasted_over_everything_are_all_that_is_left() {
    assert_eq!(scene_over(place(1, 0), place(5, 13)), scene());
    // Also when the script ends in an empty paragraph, or is only one.
    let mut script = five();
    script.push(para(6, Lyric, ""));
    let (paras, _) = put_paras_over(script, place(1, 0), place(6, 0), scene()).unwrap();
    assert_eq!(paras, scene());
    let one = vec![para(1, Action, "one")];
    let (paras, _) = put_paras_over(one, place(1, 0), place(1, 3), scene()).unwrap();
    assert_eq!(paras, scene());
}

#[test]
fn a_scene_pasted_over_itself_is_the_same_scene() {
    for (rows, start, end) in [
        (0..3, place(1, 0), place(4, 0)),
        (0..3, place(1, 0), place(3, 12)),
        (1..2, place(2, 0), place(2, 4)),
        (0..5, place(1, 0), place(5, 13)),
    ] {
        let copy = five()[rows].to_vec();
        let (paras, _) = put_paras_over(five(), start, end, copy).unwrap();
        assert_eq!(paras, five());
    }
    let empty = vec![para(1, Note, "")];
    let (paras, _) = put_paras(empty, place(1, 0), vec![para(1, Lyric, "x")]).unwrap();
    assert_eq!(paras, [para(1, Lyric, "x")]);
}

#[test]
fn an_id_is_free_only_if_its_paragraph_is_gone_and_only_once() {
    // The range leaves words in the first and the fourth, so only the two between them are gone.
    let copy = vec![
        five()[0].clone(),
        five()[1].clone(),
        five()[1].clone(),
        five()[3].clone(),
    ];
    let (paras, _) = put_paras_over(five(), place(1, 4), place(4, 5), copy).unwrap();
    assert_eq!(
        paras[1..5],
        [
            para(100, SceneHeading, "INT. BARN"),
            para(2, Character, "MARA"),
            para(101, Character, "MARA"),
            para(102, SceneHeading, "EXT. FIELD"),
        ]
    );
    // The one after whole lines is not touched, so its ID is taken.
    let copy = vec![five()[2].clone()];
    let (paras, _) = put_paras_over(five(), place(2, 0), place(3, 0), copy).unwrap();
    assert_eq!(paras[1], para(100, Dialogue, "Who’s there?"));
    assert_eq!(paras[2..], five()[2..]);
}

#[test]
fn pasted_paragraphs_are_cleaned() {
    let paras = vec![para(8, Dialogue, "\u{feff}one\ntwo\r\nthree\0")];
    let (paras, cursor) = put_paras(five(), place(1, 0), paras).unwrap();
    let new = [para(8, Dialogue, "one\ntwo"), para(100, Dialogue, "three")];
    assert_eq!((&paras[..2], &paras[2..]), (&new[..], &five()[..]));
    assert_eq!(cursor, place(100, 5));
}

#[test]
fn pasting_no_paragraphs_or_at_no_place_is_refused() {
    assert_eq!(
        put_paras_over(five(), place(1, 0), place(3, 2), vec![]),
        Err(Refusal::Nothing)
    );
    assert_eq!(
        put_paras_over(five(), place(1, 0), place(3, 13), scene()),
        Err(Refusal::OutOfRange)
    );
    assert_eq!(
        put_paras(five(), place(1, 0), vec![]),
        Err(Refusal::Nothing)
    );
    assert_eq!(
        put_paras(five(), place(7, 0), scene()),
        Err(Refusal::UnknownParagraph)
    );
    assert_eq!(
        put_paras(five(), place(1, 10), scene()),
        Err(Refusal::OutOfRange)
    );
}
