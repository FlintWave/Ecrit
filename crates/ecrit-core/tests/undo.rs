// SPDX-License-Identifier: GPL-3.0-or-later
mod common;

use common::*;
use ecrit_core::ParaKind::*;
use ecrit_core::{Command, Document, Origin, Paragraph, Refusal, Selection, Spot};

fn blank() -> Writer {
    Writer::new(vec![para(1, Action, "")])
}

fn three() -> Vec<Paragraph> {
    vec![
        para(1, SceneHeading, "INT. BARN"),
        para(2, Action, "Dust."),
        para(3, Dialogue, "Who’s there?"),
    ]
}

/// Undoes step by step and gives the text left after each.
fn undo_all(writer: &mut Writer) -> Vec<String> {
    let mut left = vec![];
    while writer.undo().is_ok() {
        left.push(writer.texts().join("\n"));
    }
    left
}

// The scenarios of the undo-history spec.

fn there_and_back(seed: u64) {
    let mut random = Random(seed);
    let mut writer = Writer::new(small_script());
    let start = Mirror::of(writer.session.document());
    let mut edits = 0;
    while edits < 2_000 {
        edits += usize::from(writer.anything(&mut random).is_ok());
    }
    let end = Mirror::of(writer.session.document());
    assert_ne!(start.0, end.0);
    let labels: Vec<_> = writer.session.steps().iter().map(|s| s.label()).collect();
    assert!(labels.contains(&"Change Title Page"));

    let mut undone = 0;
    while writer.undo().is_ok() {
        undone += 1;
    }
    assert_eq!(Mirror::without_own(writer.session.document()), start);
    assert_eq!(writer.undo(), Err(Refusal::Nothing));

    let mut redone = 0;
    while writer.redo().is_ok() {
        redone += 1;
    }
    assert_eq!(Mirror::of(writer.session.document()), end);
    assert_eq!(writer.redo(), Err(Refusal::Nothing));
    assert_eq!(undone, redone);
    assert!(undone > 500, "only {undone} steps");
}

#[test]
fn there_and_back_1() {
    there_and_back(1);
}

#[test]
fn there_and_back_2() {
    there_and_back(2);
}

#[test]
fn there_and_back_3() {
    there_and_back(3);
}

#[test]
fn there_and_back_4() {
    there_and_back(4);
}

#[test]
fn there_and_back_5() {
    there_and_back(5);
}

#[test]
fn fixing_a_typo() {
    let mut writer = blank();
    writer.types("lighthuose");
    writer.erases(4);
    writer.types("ouse");
    assert_eq!(writer.texts(), ["lighthouse"]);
    let outcome = writer.undo().unwrap();
    assert_eq!(writer.script(), [para(1, Action, "")]);
    assert_eq!(outcome.label.as_deref(), Some("Typing"));
    assert_eq!(selection_of(&outcome), cursor(1, 0));
    assert_eq!(writer.undo(), Err(Refusal::Nothing));
}

#[test]
fn replacing_a_selection_with_pasted_lines() {
    let mut writer = Writer::new(three());
    let selected = Selection {
        anchor: place(3, 6),
        cursor: place(1, 5),
    };
    writer.moves_to(selected);
    writer
        .put("one\r\ntwo\r\nthree\r\nfour\r\nfive", Origin::Paste)
        .unwrap();
    assert_eq!(
        writer.texts(),
        ["INT. one", "two", "three", "four", "fivethere?"]
    );
    let pasted = writer.script();
    let after = writer.selection;

    let outcome = writer.undo().unwrap();
    assert_eq!(writer.script(), three());
    assert_eq!(outcome.label.as_deref(), Some("Paste"));
    assert_eq!(selection_of(&outcome), selected);

    let outcome = writer.redo().unwrap();
    assert_eq!(writer.script(), pasted);
    assert_eq!(outcome.label.as_deref(), Some("Paste"));
    assert_eq!(selection_of(&outcome), after);
}

#[test]
fn typing_after_undo() {
    let mut writer = blank();
    for word in ["one ", "two ", "three ", "four "] {
        writer.types(word);
        writer.session.end_step();
    }
    for _ in 0..4 {
        writer.undo().unwrap();
    }
    assert_eq!(writer.texts(), [""]);
    writer.types("x");
    assert_eq!(writer.redo(), Err(Refusal::Nothing));

    let typed: String = writer
        .session
        .records()
        .iter()
        .filter(|record| record.origin == Origin::Typing)
        .flat_map(|record| &record.commands)
        .filter_map(|command| match command {
            Command::InsertText { text, .. } => Some(&**text),
            _ => None,
        })
        .collect();
    assert_eq!(typed, "one two three four x");
    let steps = writer.session.steps();
    let set_aside: Vec<bool> = steps.iter().map(|step| step.is_set_aside()).collect();
    assert_eq!(set_aside, [true, true, true, true, false]);
}

#[test]
fn undo_a_move() {
    let mut writer = Writer::new(three());
    writer.moves_to(cursor(2, 3));
    let command = Command::MoveParas {
        part: writer.session.draft(),
        ids: vec![id(1), id(2)],
        after: Some(id(3)),
    };
    writer.runs(vec![command], cursor(2, 3)).unwrap();
    assert_eq!(writer.texts(), ["Who’s there?", "INT. BARN", "Dust."]);
    writer.moves_to(cursor(3, 1));
    let outcome = writer.undo().unwrap();
    assert_eq!(writer.script(), three());
    assert_eq!(outcome.label.as_deref(), Some("Move Paragraphs"));
    assert_eq!(selection_of(&outcome), cursor(2, 3));
}

// The scenarios of the script-document spec, through a session.

#[test]
fn one_command_in_a_group_is_refused() {
    let mut writer = Writer::new(three());
    writer.types("x");
    writer.undo().unwrap();
    let records = writer.session.records().to_vec();
    let draft = writer.session.draft();
    let kind = |number, kind| Command::ChangeKind {
        part: draft,
        para: id(number),
        kind,
    };
    let group = vec![kind(1, Note), kind(2, Note), kind(9, Note)];
    let version = writer.session.version();
    assert_eq!(
        writer.runs(group, cursor(1, 0)),
        Err(Refusal::UnknownParagraph)
    );
    assert_eq!(writer.script(), three());
    assert_eq!(writer.session.version(), version);
    assert_eq!(writer.session.records(), records);
    // A refused edit does not cost the writer their redo either.
    assert_eq!(writer.session.labels().redo, Some("Typing"));
    writer.redo().unwrap();
    assert_eq!(writer.texts()[2], "Who’s there?x");
}

#[test]
fn undo_a_deletion() {
    let mut writer = Writer::new(three());
    let command = Command::DeleteParas {
        part: writer.session.draft(),
        ids: vec![id(2)],
    };
    writer.moves_to(cursor(2, 1));
    writer.runs(vec![command], cursor(1, 0)).unwrap();
    assert_eq!(writer.texts().len(), 2);
    let outcome = writer.undo().unwrap();
    assert_eq!(writer.script(), three());
    assert_eq!(outcome.label.as_deref(), Some("Delete"));
    assert_eq!(selection_of(&outcome), cursor(2, 1));
}

#[test]
fn enter_in_the_middle_of_a_paragraph() {
    let mut writer = Writer::new(three());
    writer.moves_to(cursor(2, 2));
    writer.types("\n");
    let [record] = writer.session.records() else {
        panic!("Enter must be one record");
    };
    let [Command::Split { at, new_id, .. }] = record.commands[..] else {
        panic!("Enter must be a split");
    };
    assert_eq!(at, place(2, 2));
    assert_eq!(new_id, writer.script()[2].id);
    assert_eq!((record.seq, record.base), (0, 0));
}

#[test]
fn a_copy_follows_along_and_the_records_replay() {
    let mut random = Random(77);
    let mut writer = Writer::new(small_script());
    let first = writer.session.snapshot();
    // `anything`, `undo` and `redo` compare the copy with the script every time.
    for _ in 0..10_000 {
        let _ = match random.below(10) {
            0 => writer.undo(),
            1 => writer.redo(),
            _ => writer.anything(&mut random),
        };
    }
    let mut replayed = Document::from_snapshot(&first);
    for (n, record) in writer.session.records().iter().enumerate() {
        assert_eq!(record.seq, n as u64);
        assert_eq!(record.base, replayed.version());
        assert_eq!(record.session, writer.session.id());
        replayed.apply_all(&record.commands).unwrap();
    }
    assert_eq!(&replayed, writer.session.document());
    assert_eq!(replayed.version(), writer.session.version());
    assert_eq!(plain(first.paragraphs()), small_script());
}

// Where one step ends and the next begins.

#[test]
fn a_pause_of_two_seconds_ends_a_step() {
    let mut writer = blank();
    writer.types("ab");
    writer.now += 1_899;
    writer.types("cd");
    writer.now += 1_900;
    writer.types("ef");
    assert_eq!(undo_all(&mut writer), ["abcd", ""]);
}

#[test]
fn a_clock_set_back_does_not_end_a_step() {
    let mut writer = blank();
    writer.types("ab");
    writer.now -= 500_000;
    writer.types("cd");
    assert_eq!(undo_all(&mut writer), [""]);
}

#[test]
fn a_cursor_move_ends_a_step_and_typing_does_not() {
    let mut writer = blank();
    writer.types("abcd");
    writer.moves_to(cursor(1, 2));
    writer.types("xy");
    assert_eq!(undo_all(&mut writer), ["abcd", ""]);
}

#[test]
fn a_cursor_move_that_was_not_reported_ends_a_step_too() {
    let mut writer = blank();
    writer.types("abcd");
    writer.selection = cursor(1, 0);
    writer.types("xy");
    assert_eq!(undo_all(&mut writer), ["abcd", ""]);
}

#[test]
fn ending_a_step_twice_or_with_nothing_typed_is_harmless() {
    let mut writer = blank();
    writer.session.end_step();
    writer.types("a");
    writer.session.end_step();
    writer.session.end_step();
    writer.types("b");
    assert_eq!(undo_all(&mut writer), ["a", ""]);
}

#[test]
fn a_finished_sentence_and_its_space_end_a_step() {
    for end in [".", "!", "?", ".\"", "?”", "!’", ".»", ".'", "..."] {
        let mut writer = blank();
        writer.types(&format!("It rains{end} So what"));
        let first = format!("It rains{end} ");
        assert_eq!(undo_all(&mut writer), [first.as_str(), ""], "{end}");
    }
    for unfinished in [
        "It rains, so what",
        "At 3.5 miles",
        "What?No",
        "a .b c",
        "\" \" x",
    ] {
        let mut writer = blank();
        writer.types(unfinished);
        assert_eq!(undo_all(&mut writer), [""], "{unfinished}");
    }
}

#[test]
fn erasing_back_to_the_end_of_a_sentence_does_not_end_a_step() {
    let mut writer = Writer::new(vec![para(1, Action, "Yes. ")]);
    writer.types("N");
    writer.erases(1);
    writer.types("So");
    assert_eq!(undo_all(&mut writer), ["Yes. "]);
}

#[test]
fn two_hundred_changes_end_a_step() {
    let mut writer = blank();
    writer.types(&"a".repeat(450));
    assert_eq!(
        undo_all(&mut writer),
        ["a".repeat(400), "a".repeat(200), String::new()]
    );
}

#[test]
fn a_new_paragraph_is_a_step_between_two_others() {
    let mut writer = blank();
    writer.types("ab\ncd");
    let mut labels = vec![];
    let mut left = vec![];
    while let Ok(outcome) = writer.undo() {
        labels.push(outcome.label.unwrap());
        left.push(writer.texts().join("/"));
    }
    assert_eq!(labels, ["Typing", "Split Paragraph", "Typing"]);
    assert_eq!(left, ["ab/", "ab", ""]);
}

#[test]
fn a_paste_is_one_step_even_in_the_middle_of_typing() {
    let mut writer = blank();
    writer.types("a");
    writer.put("bc", Origin::Paste).unwrap();
    writer.put("de", Origin::Paste).unwrap();
    writer.types("f");
    assert_eq!(undo_all(&mut writer), ["abcde", "abc", "a", ""]);
}

#[test]
fn an_accent_from_an_input_method_belongs_to_the_word() {
    let mut writer = blank();
    writer.types("caf");
    writer.put("é", Origin::InputMethod).unwrap();
    writer.types("s");
    assert_eq!(undo_all(&mut writer), [""]);
}

#[test]
fn typing_over_a_selection_is_undone_together() {
    let mut writer = Writer::new(three());
    let selected = Selection {
        anchor: place(1, 9),
        cursor: place(1, 5),
    };
    writer.moves_to(selected);
    writer.types("LOFT");
    assert_eq!(writer.texts()[0], "INT. LOFT");
    let outcome = writer.undo().unwrap();
    assert_eq!(writer.script(), three());
    assert_eq!(selection_of(&outcome), selected);
    assert_eq!(writer.undo(), Err(Refusal::Nothing));
}

#[test]
fn typing_over_several_paragraphs_is_undone_together() {
    let mut writer = Writer::new(three());
    let selected = Selection {
        anchor: place(1, 5),
        cursor: place(3, 6),
    };
    writer.moves_to(selected);
    writer.types("LOFT ");
    assert_eq!(writer.texts(), ["INT. LOFT there?"]);
    let outcome = writer.undo().unwrap();
    assert_eq!(writer.script(), three());
    assert_eq!(outcome.label.as_deref(), Some("Typing"));
    assert_eq!(selection_of(&outcome), selected);
    assert_eq!(writer.undo(), Err(Refusal::Nothing));

    for (end, left) in [(place(3, 12), 1), (place(3, 0), 2)] {
        writer.moves_to(Selection {
            anchor: place(1, 0),
            cursor: end,
        });
        writer.types("EXT.");
        assert_eq!(
            (writer.texts()[0].as_str(), writer.texts().len()),
            ("EXT.", left)
        );
        assert_eq!(writer.undo().unwrap().label.as_deref(), Some("Typing"));
        assert_eq!(writer.script(), three());
    }
}

#[test]
fn typed_text_of_several_lines_is_a_step_of_its_own() {
    for origin in [Origin::Typing, Origin::InputMethod] {
        let mut writer = Writer::new(three());
        writer.types("a");
        for (lines, left) in [("b\nc", 4), ("\nd", 5)] {
            writer.put(lines, origin).unwrap();
            assert_eq!(writer.texts().len(), left);
        }
        writer.types("e");
        // In front of words the new lines go above them.
        writer.moves_to(cursor(1, 0));
        writer.put("f\ng", origin).unwrap();
        writer.types("h");
        writer.moves_to(cursor(1, 0));
        writer.put("\ni", origin).unwrap();
        writer.types("j");
        let counts: Vec<usize> = undo_all(&mut writer)
            .iter()
            .map(|text| text.lines().count())
            .collect();
        assert_eq!(counts, [7, 6, 6, 5, 5, 4, 3, 3]);
        assert_eq!(writer.script(), three());
    }
}

#[test]
fn typing_over_a_selection_that_starts_where_typing_stopped_belongs_to_it() {
    // The page reports selecting with `end_step`. Without that report the place alone decides.
    for backwards in [false, true] {
        let mut writer = Writer::new(three());
        writer.selection = cursor(1, 5);
        writer.types("x");
        let (here, there) = (place(1, 6), place(1, 10));
        writer.selection = Selection {
            anchor: if backwards { there } else { here },
            cursor: if backwards { here } else { there },
        };
        writer.types("y");
        assert_eq!(writer.texts()[0], "INT. xy");
        assert_eq!(undo_all(&mut writer).len(), 1);
    }
}

#[test]
fn joining_paragraphs_is_a_step_of_its_own() {
    let mut writer = Writer::new(three());
    writer.types("x");
    writer.selection = cursor(3, 0);
    let (start, end) = (place(2, 5), place(3, 0));
    let (before, now) = (writer.spot(), writer.now);
    let result = writer
        .session
        .replace_range_from(before, start, end, "", Origin::Typing, now);
    writer.take(result).unwrap();
    writer.types("y");
    let left = undo_all(&mut writer);
    assert_eq!(left.len(), 3);
    assert_eq!(left[0], "INT. BARN\nDust.Who’s there?x");
    assert_eq!(left[1], "INT. BARN\nDust.\nWho’s there?x");
}

// Undo, redo and new typing in turn.

#[test]
fn undo_then_typing_then_undo() {
    let mut writer = blank();
    writer.types("one");
    writer.session.end_step();
    writer.types("two");
    writer.undo().unwrap();
    // Typed at once and in the same place, yet it must not become part of the first step.
    writer.types("three");
    assert_eq!(writer.texts(), ["onethree"]);
    assert_eq!(undo_all(&mut writer), ["one", ""]);
    writer.redo().unwrap();
    assert_eq!(writer.texts(), ["one"]);
    writer.redo().unwrap();
    assert_eq!(writer.texts(), ["onethree"]);
    assert_eq!(writer.redo(), Err(Refusal::Nothing));
}

#[test]
fn typing_after_redo_is_a_new_step() {
    let mut writer = blank();
    writer.types("one");
    writer.undo().unwrap();
    writer.redo().unwrap();
    writer.types("two");
    assert_eq!(undo_all(&mut writer), ["one", ""]);
}

#[test]
fn undo_is_recorded_and_not_rewound() {
    let mut writer = blank();
    writer.types("ab");
    writer.undo().unwrap();
    writer.redo().unwrap();
    let origins: Vec<Origin> = writer.session.records().iter().map(|r| r.origin).collect();
    use Origin::{Redo, Typing, Undo};
    assert_eq!(origins, [Typing, Typing, Undo, Redo]);
    assert_eq!(writer.session.version(), 6);
}

#[test]
fn erasing_everything_leaves_one_empty_action_and_comes_back_exactly() {
    let mut writer = Writer::new(three());
    let everything = Selection {
        anchor: place(1, 0),
        cursor: place(3, 12),
    };
    writer.moves_to(everything);
    let outcome = writer.put("", Origin::Typing).unwrap();
    let [left] = &writer.script()[..] else {
        panic!("one paragraph must be left");
    };
    assert_eq!((left.kind, left.text.as_str()), (Action, ""));
    assert_eq!(selection_of(&outcome).cursor.para, left.id);
    assert_ne!(writer.script()[0].id, id(1));
    writer.types("New");
    assert_eq!(writer.texts(), ["New"]);

    writer.undo().unwrap();
    let outcome = writer.undo().unwrap();
    assert_eq!(writer.script(), three());
    assert_eq!(outcome.label.as_deref(), Some("Delete"));
    assert_eq!(selection_of(&outcome), everything);
    writer.redo().unwrap();
    assert_eq!(writer.texts(), [""]);
}

#[test]
fn places_that_do_not_exist_are_refused_before_and_after() {
    let mut writer = Writer::new(three());
    let draft = writer.session.draft();
    let delete = |number| {
        vec![Command::DeleteParas {
            part: draft,
            ids: vec![id(number)],
        }]
    };
    // The cursor would be left in the paragraph that is going away.
    assert_eq!(
        writer.runs(delete(3), cursor(3, 0)),
        Err(Refusal::UnknownParagraph)
    );
    assert_eq!(
        writer.runs(delete(3), cursor(1, 10)),
        Err(Refusal::OutOfRange)
    );
    writer.selection = cursor(2, 6);
    assert_eq!(
        writer.runs(delete(3), cursor(1, 0)),
        Err(Refusal::OutOfRange)
    );
    assert_eq!(writer.script(), three());
    assert_eq!(writer.session.version(), 0);
    assert_eq!(writer.undo(), Err(Refusal::Nothing));
}

#[test]
fn a_group_without_commands_is_nothing() {
    let mut writer = blank();
    assert_eq!(writer.runs(vec![], cursor(1, 0)), Err(Refusal::Nothing));
}

// The names of steps.

#[test]
fn every_label() {
    let draft_and = |commands: fn(ecrit_core::PartId) -> Vec<Command>| {
        let mut writer = Writer::new(three());
        let commands = commands(writer.session.draft());
        writer.runs(commands, cursor(1, 0)).unwrap();
        writer.undo().unwrap().label.unwrap()
    };
    let put = |from, to, text: &str, origin| {
        let mut writer = Writer::new(three());
        writer.moves_to(Selection {
            anchor: from,
            cursor: to,
        });
        writer.put(text, origin).unwrap();
        writer.undo().unwrap().label.unwrap()
    };
    use Origin::*;
    let (a, b, c) = (place(2, 0), place(2, 5), place(3, 0));

    assert_eq!(put(a, a, "x", Typing), "Typing");
    assert_eq!(put(a, b, "x", Typing), "Typing");
    assert_eq!(put(a, c, "x", Typing), "Typing");
    assert_eq!(put(a, a, "漢", InputMethod), "Typing");
    assert_eq!(put(a, b, "", Typing), "Erasing");
    assert_eq!(put(a, c, "", Typing), "Delete");
    assert_eq!(put(a, b, "", Menu), "Delete");
    assert_eq!(put(a, a, "\n", Typing), "Split Paragraph");
    // Enter over a selection takes words out, and that is what undo has to announce.
    assert_eq!(put(a, b, "\n", Typing), "Delete");
    assert_eq!(put(a, c, "\n", Typing), "Delete");
    assert_eq!(put(place(1, 5), place(3, 4), "\n", Typing), "Delete");
    assert_eq!(put(place(1, 5), place(2, 3), "\n", Typing), "Delete");
    assert_eq!(put(place(2, 1), place(2, 3), "\n", Typing), "Delete");
    assert_eq!(put(b, b, "\n", Typing), "Split Paragraph");
    assert_eq!(put(b, c, "", Typing), "Join Paragraphs");
    assert_eq!(put(a, b, "x\ny", Paste), "Paste");
    assert_eq!(put(a, b, "x", Drop), "Drop");
    assert_eq!(put(a, a, "x", Dictation), "Insert");

    let change_kinds = |draft| {
        let kind = |number| Command::ChangeKind {
            part: draft,
            para: id(number),
            kind: Note,
        };
        vec![kind(1), kind(2)]
    };
    assert_eq!(draft_and(change_kinds), "Change Type");
    let insert = |draft| {
        vec![Command::InsertParas {
            part: draft,
            after: None,
            paras: vec![para(9, Action, "")],
        }]
    };
    assert_eq!(draft_and(insert), "Insert");
    let delete = |draft| {
        vec![Command::DeleteParas {
            part: draft,
            ids: vec![id(2)],
        }]
    };
    assert_eq!(draft_and(delete), "Delete");
}

#[test]
fn a_step_that_only_erases_is_called_erasing() {
    let mut writer = Writer::new(three());
    writer.erases(3);
    assert_eq!(writer.session.labels().undo, Some("Erasing"));
    writer.types("x");
    assert_eq!(writer.session.labels().undo, Some("Typing"));
    let outcome = writer.undo().unwrap();
    assert_eq!(selection_of(&outcome), cursor(3, 12));
}

#[test]
fn labels_say_what_undo_and_redo_would_do() {
    let mut writer = blank();
    let labels = |writer: &Writer| {
        let labels = writer.session.labels();
        (labels.undo, labels.redo)
    };
    assert_eq!(labels(&writer), (None, None));
    writer.types("a");
    writer.put("b", Origin::Paste).unwrap();
    assert_eq!(labels(&writer), (Some("Paste"), None));
    writer.undo().unwrap();
    assert_eq!(labels(&writer), (Some("Typing"), Some("Paste")));
    writer.undo().unwrap();
    assert_eq!(labels(&writer), (None, Some("Typing")));
}

// D11 and D12: one record for each edit, which knows its step.

#[test]
fn records_know_their_step() {
    let mut writer = blank();
    writer.types("ab");
    writer.types("\n");
    writer.undo().unwrap();
    writer.redo().unwrap();
    writer.undo().unwrap();
    writer.types("c");
    let session = writer.session.id();
    let steps: Vec<(u64, Origin)> = writer
        .session
        .records()
        .iter()
        .map(|record| {
            let step = record.step.unwrap();
            assert_eq!(step.session, session);
            (step.number, record.origin)
        })
        .collect();
    use Origin::{Redo, Typing, Undo};
    assert_eq!(
        steps,
        [
            (0, Typing),
            (0, Typing),
            (1, Typing),
            (1, Undo),
            (1, Redo),
            (1, Undo),
            (2, Typing),
        ]
    );
}

/// A history that is cut off must never end between taking out the old words and putting in the new.
#[test]
fn one_edit_is_one_record() {
    let mut writer = Writer::new(three());
    let selected = Selection {
        anchor: place(3, 6),
        cursor: place(1, 5),
    };
    writer.moves_to(selected);
    let selected = writer.spot();
    let after = writer.put("one\ntwo\nthree", Origin::Paste).unwrap();
    let after = after.selection.unwrap();
    let [record] = writer.session.records() else {
        panic!("a paste must be one record");
    };
    assert!(record.commands.len() > 1);
    assert_eq!((record.before, record.after), (selected, after));
    assert_eq!((record.seq, record.base), (0, 0));

    let commands = record.commands.len() as u64;
    writer.undo().unwrap();
    let record = &writer.session.records()[1];
    assert_eq!((record.before, record.after), (after, selected));
    assert_eq!((record.seq, record.base), (1, commands));
}

/// What step 3 will rely on when a project is opened again: the first script and the records are
/// enough to undo and redo as if it had never been closed, selections included.
#[test]
fn undo_can_be_built_again_from_the_records() {
    let mut random = Random(5);
    let mut writer = Writer::new(small_script());
    let mut document = Document::from_snapshot(&writer.session.snapshot());
    for _ in 0..3_000 {
        let _ = match random.below(8) {
            0 => writer.undo(),
            1 => writer.redo(),
            _ => writer.anything(&mut random),
        };
    }

    struct Built {
        reverses: Vec<Vec<Command>>,
        commands: Vec<Command>,
        before: Spot,
        after: Spot,
    }
    let mut steps: Vec<Built> = vec![];
    let (mut done, mut undone) = (vec![], vec![]);
    for record in writer.session.records() {
        let (_, reverse) = document.apply_all(&record.commands).unwrap();
        // One of Écrit's own fields was changed, which is no step.
        let Some(step) = record.step else {
            continue;
        };
        let number = step.number as usize;
        match record.origin {
            Origin::Undo => {
                assert_eq!(done.pop(), Some(number));
                undone.push(number);
            }
            Origin::Redo => {
                assert_eq!(undone.pop(), Some(number));
                done.push(number);
            }
            _ => {
                undone.clear();
                if number == steps.len() {
                    done.push(number);
                    steps.push(Built {
                        reverses: vec![],
                        commands: vec![],
                        before: record.before,
                        after: record.after,
                    });
                }
                assert_eq!(number, steps.len() - 1);
                let step = &mut steps[number];
                step.reverses.push(reverse);
                step.commands.extend(record.commands.iter().cloned());
                step.after = record.after;
            }
        }
    }
    assert!(steps.len() > 500);
    for (number, step) in writer.session.steps().iter().enumerate() {
        let is_in_reach = done.contains(&number) || undone.contains(&number);
        assert_eq!(step.is_set_aside(), !is_in_reach);
    }

    while let Some(number) = undone.pop() {
        document.apply_all(&steps[number].commands).unwrap();
        let after = writer.redo().unwrap().selection;
        assert_eq!(after, Some(steps[number].after));
        assert_eq!(&document, writer.session.document());
        done.push(number);
    }
    while let Some(number) = done.pop() {
        let reverse: Vec<Command> = steps[number]
            .reverses
            .iter()
            .rev()
            .flatten()
            .cloned()
            .collect();
        document.apply_all(&reverse).unwrap();
        let before = writer.undo().unwrap().selection;
        assert_eq!(before, Some(steps[number].before));
        assert_eq!(&document, writer.session.document());
    }
    assert_eq!(writer.undo(), Err(Refusal::Nothing));
}

#[test]
#[should_panic(expected = "only undo and redo")]
fn nothing_else_may_call_itself_undo() {
    let mut writer = blank();
    let (at, draft) = (writer.spot(), writer.session.draft());
    let command = Command::ChangeKind {
        part: draft,
        para: id(1),
        kind: Note,
    };
    let _ = writer.session.run(vec![command], Origin::Undo, 0, at, at);
}

// The named edits a menu or a key asks for.

#[test]
fn enter_with_a_kind_of_its_own() {
    let mut writer = Writer::new(three());
    let before = cursor(1, 9);
    writer.moves_to(before);
    let result = writer.session.split(writer.spot(), place(1, 9), Action, 0);
    let outcome = writer.take(result).unwrap();
    assert_eq!(
        selection_of(&outcome),
        Selection::cursor(selection_of(&outcome).cursor)
    );
    assert_eq!(writer.script()[1].id, selection_of(&outcome).cursor.para);
    assert_eq!(
        (writer.script()[1].kind, writer.texts()[1].as_str()),
        (Action, "")
    );
    let outcome = writer.undo().unwrap();
    assert_eq!(outcome.label.as_deref(), Some("Split Paragraph"));
    assert_eq!(selection_of(&outcome), before);
    assert_eq!(writer.script(), three());
}

#[test]
fn enter_at_the_start_is_called_a_split_too() {
    let mut writer = Writer::new(three());
    writer.moves_to(cursor(2, 0));
    writer.types("\n");
    assert_eq!(writer.script()[2], three()[1]);
    assert_eq!(writer.selection, cursor(2, 0));
    assert_eq!(
        writer.undo().unwrap().label.as_deref(),
        Some("Split Paragraph")
    );
}

#[test]
fn changing_the_type_of_several_paragraphs() {
    let mut writer = Writer::new(three());
    let selected = Selection {
        anchor: place(1, 2),
        cursor: place(3, 1),
    };
    writer.moves_to(selected);
    let ids = [id(1), id(2), id(3)];
    let result = writer.session.change_kind(writer.spot(), &ids, Action, 0);
    let outcome = writer.take(result).unwrap();
    // The one that already is an Action is left out.
    assert_eq!(outcome.notices.len(), 2);
    assert_eq!(selection_of(&outcome), selected);
    assert!(writer.script().iter().all(|p| p.kind == Action));
    let outcome = writer.undo().unwrap();
    assert_eq!(outcome.label.as_deref(), Some("Change Type"));
    assert_eq!(writer.script(), three());

    let spot = writer.spot();
    let mut change = |ids: &[_], kind| writer.session.change_kind(spot, ids, kind, 0);
    assert_eq!(change(&[id(2)], Action), Err(Refusal::Nothing));
    assert_eq!(change(&[], Action), Err(Refusal::Nothing));
    assert_eq!(
        change(&[id(1), id(9)], Action),
        Err(Refusal::UnknownParagraph)
    );
    assert_eq!(writer.script(), three());
}

#[test]
fn moving_paragraphs_keeps_the_selection() {
    let mut writer = Writer::new(three());
    let before = cursor(1, 4);
    let spot = before.within(writer.session.draft());
    let result = writer.session.move_paras(spot, &[id(1)], Some(id(3)), 0);
    let outcome = writer.take(result).unwrap();
    assert_eq!(selection_of(&outcome), before);
    assert_eq!(writer.texts(), ["Dust.", "Who’s there?", "INT. BARN"]);
    assert_eq!(
        writer.undo().unwrap().label.as_deref(),
        Some("Move Paragraphs")
    );
    assert_eq!(writer.script(), three());
}

#[test]
fn dragging_is_one_step() {
    let mut writer = Writer::new(three());
    let selected = Selection {
        anchor: place(3, 5),
        cursor: place(1, 5),
    };
    writer.moves_to(selected);
    let (start, end, to) = (place(3, 5), place(1, 5), place(3, 12));
    let result = writer.session.move_range(writer.spot(), start, end, to, 0);
    let outcome = writer.take(result).unwrap();
    assert_eq!(writer.texts(), ["INT.  there?BARN", "Dust.", "Who’s"]);
    assert_eq!(
        selection_of(&outcome),
        Selection::cursor(selection_of(&outcome).cursor)
    );
    writer.types("!");
    assert_eq!(writer.texts()[2], "Who’s!");
    writer.undo().unwrap();
    let outcome = writer.undo().unwrap();
    assert_eq!(outcome.label.as_deref(), Some("Drop"));
    assert_eq!(selection_of(&outcome), selected);
    assert_eq!(writer.script(), three());
    assert_eq!(writer.undo(), Err(Refusal::Nothing));

    let result = writer
        .session
        .move_range(writer.spot(), start, end, place(2, 2), 0);
    assert_eq!(writer.take(result), Err(Refusal::Nothing));
}

// D14: Backspace then Enter gives the line back.

/// A heading between two other paragraphs.
fn around_a_heading() -> Vec<Paragraph> {
    vec![
        para(1, Dialogue, "Hello."),
        para(2, SceneHeading, "EXT. FIELD"),
        para(3, Action, "Wind."),
    ]
}

#[test]
fn enter_where_the_last_edit_joined_two_paragraphs_gives_the_second_back() {
    // Enter as a line break in the text, and as a split that asks for another kind.
    for as_text in [true, false] {
        let mut writer = Writer::new(around_a_heading());
        writer.selection = cursor(2, 0);
        let (before, now) = (writer.spot(), writer.now);
        let joined = writer.session.replace_range_from(
            before,
            place(1, 6),
            place(2, 0),
            "",
            Origin::Typing,
            now,
        );
        writer.take(joined).unwrap();
        assert_eq!(writer.texts(), ["Hello.EXT. FIELD", "Wind."]);
        // Going away and coming back makes no difference.
        writer.moves_to(cursor(3, 2));
        writer.moves_to(cursor(1, 6));
        let outcome = if as_text {
            writer.put("\n", Origin::Typing).unwrap()
        } else {
            let before = cursor(1, 6).within(writer.session.draft());
            let result = writer.session.split(before, place(1, 6), Note, now);
            writer.take(result).unwrap()
        };
        assert_eq!(writer.script(), around_a_heading());
        assert_eq!(selection_of(&outcome), cursor(2, 0));
        assert_eq!(
            writer.undo().unwrap().label.as_deref(),
            Some("Split Paragraph")
        );
        assert_eq!(
            writer.undo().unwrap().label.as_deref(),
            Some("Join Paragraphs")
        );
        assert_eq!(writer.script(), around_a_heading());
    }
}

#[test]
fn enter_where_an_erased_range_joined_two_paragraphs_gives_the_second_back() {
    let mut writer = Writer::new(around_a_heading());
    writer.moves_to(Selection {
        anchor: place(1, 3),
        cursor: place(3, 2),
    });
    writer.put("", Origin::Typing).unwrap();
    assert_eq!(writer.texts(), ["Helnd."]);
    writer.types("\n");
    assert_eq!(
        writer.script(),
        [para(1, Dialogue, "Hel"), para(3, Action, "nd.")]
    );
}

#[test]
fn enter_after_backspace_gives_an_empty_line_back() {
    let mut script = around_a_heading();
    script[0].text.clear();
    let mut writer = Writer::new(script.clone());
    writer.moves_to(Selection {
        anchor: place(1, 0),
        cursor: place(2, 0),
    });
    writer.put("", Origin::Typing).unwrap();
    assert_eq!(writer.script(), script[1..]);
    writer.types("\n");
    assert_eq!(writer.script(), script);
    assert_eq!(writer.selection, cursor(2, 0));
}

#[test]
fn enter_gives_nothing_back_anywhere_else_or_later() {
    let joined = || {
        let mut writer = Writer::new(around_a_heading());
        writer.moves_to(Selection {
            anchor: place(1, 6),
            cursor: place(2, 0),
        });
        writer.put("", Origin::Typing).unwrap();
        writer
    };
    let is_back = |writer: &Writer| writer.script().iter().any(|p| p.id == id(2));

    let mut writer = joined();
    writer.moves_to(cursor(1, 5));
    writer.types("\n");
    assert!(!is_back(&writer), "another spot");

    let mut writer = joined();
    writer.types("x");
    writer.erases(1);
    writer.types("\n");
    assert!(!is_back(&writer), "not the previous edit");

    let mut writer = joined();
    writer.put("a\nb", Origin::Paste).unwrap();
    assert!(!is_back(&writer), "more than Enter");

    let mut writer = joined();
    writer.undo().unwrap();
    writer.redo().unwrap();
    writer.types("\n");
    assert!(!is_back(&writer), "after undo and redo");

    // Pasting over an empty paragraph took that out too, but nobody pressed Backspace.
    for (spot, texts) in [
        (cursor(7, 0), ["", "Rain.", "EXT. FIELD", "Wind."]),
        (cursor(2, 0), ["Rain.", "", "EXT. FIELD", "Wind."]),
    ] {
        let mut script = around_a_heading();
        script[0].text.clear();
        let mut writer = Writer::new(script);
        let at = place(1, 0);
        let before = Selection::cursor(at).within(writer.session.draft());
        let new = vec![para(7, Action, "Rain.")];
        let result = writer
            .session
            .insert_paras(before, at, at, new, Origin::Paste, 0);
        writer.take(result).unwrap();
        writer.moves_to(spot);
        writer.types("\n");
        assert_eq!(writer.texts(), texts);
        assert!(writer.script().iter().all(|p| p.id != id(1)), "a paste");
    }
    // The same for text pasted over the whole empty line.
    let mut script = around_a_heading();
    script[0].text.clear();
    let mut writer = Writer::new(script);
    writer.moves_to(Selection {
        anchor: place(1, 0),
        cursor: place(2, 0),
    });
    writer.put("Rain.\n", Origin::Paste).unwrap();
    writer.types("\n");
    assert_eq!(writer.texts(), ["Rain.", "", "EXT. FIELD", "Wind."]);
    assert!(writer.script().iter().all(|p| p.id != id(1)), "a text");

    // An empty line that Backspace took out does not turn up in front of another paragraph.
    let mut script = around_a_heading();
    script[0].text.clear();
    let mut writer = Writer::new(script);
    writer.moves_to(Selection {
        anchor: place(1, 0),
        cursor: place(2, 0),
    });
    writer.put("", Origin::Typing).unwrap();
    writer.moves_to(cursor(3, 0));
    writer.types("\n");
    assert_eq!(writer.texts(), ["EXT. FIELD", "", "Wind."]);
    assert!(writer.script().iter().all(|p| p.id != id(1)), "elsewhere");

    // A whole line that was erased is gone.
    let mut writer = Writer::new(around_a_heading());
    writer.moves_to(Selection {
        anchor: place(2, 0),
        cursor: place(3, 0),
    });
    writer.put("", Origin::Typing).unwrap();
    writer.types("\n");
    assert_eq!(writer.texts(), ["Hello.", "", "Wind."]);
    assert!(!is_back(&writer), "a deleted line");
}

#[test]
fn a_scene_that_is_cut_and_pasted_is_the_same_scene_and_a_copy_is_not() {
    let mut writer = Writer::new(three());
    let scene = three()[..2].to_vec();
    writer.moves_to(Selection {
        anchor: place(1, 0),
        cursor: place(3, 0),
    });
    writer.put("", Origin::Menu).unwrap();
    writer.moves_to(cursor(3, 12));
    let paste = |writer: &mut Writer| {
        let (before, now) = (writer.spot(), writer.now);
        let at = before.selection.cursor;
        let result = writer
            .session
            .insert_paras(before, at, at, scene.clone(), Origin::Paste, now);
        writer.take(result).unwrap()
    };
    let outcome = paste(&mut writer);
    assert_eq!(writer.script()[1..], scene);
    assert_eq!(selection_of(&outcome), cursor(2, 5));

    paste(&mut writer);
    assert_eq!(writer.texts()[3..], ["INT. BARN", "Dust."]);
    let ids: Vec<_> = writer.script()[3..].iter().map(|p| p.id).collect();
    assert!(!ids.contains(&id(1)) && !ids.contains(&id(2)));

    let labels: Vec<_> = (0..3)
        .map(|_| writer.undo().unwrap().label.unwrap())
        .collect();
    assert_eq!(labels, ["Paste", "Paste", "Delete"]);
    assert_eq!(writer.script(), three());
}

#[test]
fn a_scene_pasted_over_a_selection_is_one_step() {
    let scene = || vec![para(8, SceneHeading, "INT. LOFT"), para(9, Action, "Hay.")];
    for backwards in [false, true] {
        let mut writer = Writer::new(three());
        let (here, there) = (place(1, 5), place(3, 6));
        let selected = Selection {
            anchor: if backwards { there } else { here },
            cursor: if backwards { here } else { there },
        };
        writer.moves_to(selected);
        let result = writer.session.insert_paras(
            writer.spot(),
            selected.anchor,
            selected.cursor,
            scene(),
            Origin::Paste,
            0,
        );
        let outcome = writer.take(result).unwrap();
        assert_eq!(writer.texts(), ["INT. ", "INT. LOFT", "Hay.", "there?"]);
        assert_eq!(selection_of(&outcome), cursor(9, 4));
        assert_eq!(writer.session.records().len(), 1);
        let outcome = writer.undo().unwrap();
        assert_eq!(outcome.label.as_deref(), Some("Paste"));
        assert_eq!(selection_of(&outcome), selected);
        assert_eq!(writer.script(), three());
        assert_eq!(writer.undo(), Err(Refusal::Nothing));
        writer.redo().unwrap();
        assert_eq!(writer.selection, cursor(9, 4));
    }
}

/// It leaves the script as it was, and is a step all the same: undo takes back that paste and nothing
/// that was written before it.
#[test]
fn a_scene_pasted_over_itself_is_an_honest_step() {
    let mut writer = Writer::new(three());
    writer.types("!");
    let script = writer.script();
    let selected = Selection {
        anchor: place(1, 0),
        cursor: place(3, 0),
    };
    writer.moves_to(selected);
    let copy = script[..2].to_vec();
    let result = writer.session.insert_paras(
        writer.spot(),
        place(1, 0),
        place(3, 0),
        copy,
        Origin::Paste,
        0,
    );
    writer.take(result).unwrap();
    assert_eq!(writer.script(), script);
    assert_eq!(writer.session.steps().len(), 2);

    let outcome = writer.undo().unwrap();
    assert_eq!(outcome.label.as_deref(), Some("Paste"));
    assert_eq!(selection_of(&outcome), selected);
    assert_eq!(writer.script(), script);
    assert_eq!(writer.undo().unwrap().label.as_deref(), Some("Typing"));
    assert_eq!(writer.script(), three());
}

// D13: the last good script is always at hand.

#[test]
fn a_snapshot_that_follows_every_edit_equals_a_new_one() {
    let mut random = Random(9);
    let mut writer = Writer::new(small_script());
    let mut snapshot = writer.session.snapshot();
    let mut kept = vec![];
    for n in 0..5_000 {
        let before = snapshot.version();
        let result = match random.below(10) {
            0 => writer.undo(),
            1 => writer.redo(),
            _ => writer.anything(&mut random),
        };
        // `anything` may make two edits. Only the last one is reported.
        if let Ok(outcome) = result {
            if before + outcome.notices.len() as u64 != outcome.version {
                snapshot = writer.session.snapshot();
            }
            let notices = about(writer.session.draft(), &outcome.notices);
            snapshot.follow(writer.session.document(), &notices);
        } else {
            snapshot = writer.session.snapshot();
        }
        assert_eq!(snapshot.version(), writer.session.version());
        assert_eq!(snapshot.part(), writer.session.draft());
        assert_eq!(snapshot, writer.session.snapshot());
        // Somebody else may hold a copy, which must not change with it.
        if n % 50 == 0 {
            kept.push((snapshot.clone(), Mirror::of(writer.session.document())));
        }
    }
    for (snapshot, copy) in kept {
        assert_eq!(Mirror::of(&Document::from_snapshot(&snapshot)), copy);
    }
}
