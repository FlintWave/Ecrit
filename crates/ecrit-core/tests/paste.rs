// SPDX-License-Identifier: GPL-3.0-or-later
//! Pasting text from outside: with the shape of a script it arrives as one, and any other text goes in
//! as it always did. The rule is written down in `src/fountain/paste.rs`.
mod common;

use common::*;
use ecrit_core::ParaKind::*;
use ecrit_core::{Origin, ParaKind, Paragraph, Place, Refusal, Selection, Session};

fn pairs(session: &Session) -> Vec<(ParaKind, String)> {
    let paras = session.document().paragraphs();
    paras.iter().map(|p| (p.kind, p.text.clone())).collect()
}

fn owned(paras: &[(ParaKind, &str)]) -> Vec<(ParaKind, String)> {
    paras.iter().map(|(k, t)| (*k, (*t).to_owned())).collect()
}

fn paste_over(
    script: Vec<Paragraph>,
    start: Place,
    end: Place,
    text: &str,
) -> Result<Session, Refusal> {
    let mut session = Session::new(script);
    let before = Selection {
        anchor: start,
        cursor: end,
    };
    session.paste(
        before.within(session.draft()),
        start,
        end,
        text,
        Origin::Paste,
        0,
    )?;
    Ok(session)
}

/// Pastes into an empty paragraph of the given kind.
fn pasted_into(kind: ParaKind, text: &str) -> Vec<(ParaKind, String)> {
    let script = vec![para(1, kind, "")];
    pairs(&paste_over(script, place(1, 0), place(1, 0), text).unwrap())
}

/// What pasting did before there was any shape to see.
fn replaced_in(kind: ParaKind, text: &str) -> Vec<(ParaKind, String)> {
    let mut session = Session::new(vec![para(1, kind, "")]);
    let at = place(1, 0);
    session
        .replace_range(at, at, text, Origin::Paste, 0)
        .unwrap();
    pairs(&session)
}

const SCENE: &str = "INT. HUT - DAY\n\nRain.\n\nJUN\n(low)\nHi there.";

fn scene_read() -> Vec<(ParaKind, String)> {
    owned(&[
        (SceneHeading, "INT. HUT - DAY"),
        (Action, "Rain."),
        (Character, "JUN"),
        (Parenthetical, "(low)"),
        (Dialogue, "Hi there."),
    ])
}

#[test]
fn a_scene_arrives_with_its_kinds_wherever_it_is_put() {
    for kind in [Action, Dialogue, Character, SceneHeading, Note] {
        assert_eq!(pasted_into(kind, SCENE), scene_read(), "{kind:?}");
    }
}

#[test]
fn every_kind_of_line_ending_is_read() {
    for ending in ["\r\n", "\r", "\u{2029}", "\u{85}"] {
        let text = SCENE.replace('\n', ending);
        assert_eq!(pasted_into(Action, &text), scene_read(), "{ending:?}");
    }
}

#[test]
fn one_sign_is_enough() {
    let cases: [(&str, &[(ParaKind, &str)]); 9] = [
        (
            "INT. HUT - DAY\nRain.",
            &[(SceneHeading, "INT. HUT - DAY"), (Action, "Rain.")],
        ),
        (
            "EXT. PIER\nRain.",
            &[(SceneHeading, "EXT. PIER"), (Action, "Rain.")],
        ),
        (
            "JUN\nHi there.",
            &[(Character, "JUN"), (Dialogue, "Hi there.")],
        ),
        (
            "MARA (V.O.)\n(low)",
            &[(Character, "MARA (V.O.)"), (Parenthetical, "(low)")],
        ),
        // Writing without capitals still says a speech under a name.
        (
            "JUN\nこんにちは",
            &[(Character, "JUN"), (Dialogue, "こんにちは")],
        ),
        (
            "@JUN\nHi there.",
            &[(Character, "JUN"), (Dialogue, "Hi there.")],
        ),
        (
            "  JUN\n  Hi there.",
            &[(Character, "JUN"), (Dialogue, "Hi there.")],
        ),
        (
            "  I/E. CAR\nRain.",
            &[(SceneHeading, "I/E. CAR"), (Action, "Rain.")],
        ),
        (
            "> SMASH CUT TO:\nRain.",
            &[(Transition, "SMASH CUT TO:"), (Action, "Rain.")],
        ),
    ];
    for (text, expected) in cases {
        assert_eq!(pasted_into(Dialogue, text), owned(expected), "{text:?}");
    }
}

#[test]
fn prose_with_blank_lines_arrives_as_action_without_empty_paragraphs() {
    let novel = "It was a long night, and nobody slept.\n\nIn the morning the boat was gone.";
    assert_eq!(
        pasted_into(Action, novel),
        owned(&[
            (Action, "It was a long night, and nobody slept."),
            (Action, "In the morning the boat was gone."),
        ])
    );
    let mail = "Hi Jo,\n\nSee you on Friday.\nBring the maps.\n\nAll the best";
    assert_eq!(
        pasted_into(SceneHeading, mail),
        owned(&[
            (Action, "Hi Jo,"),
            (Action, "See you on Friday.\nBring the maps."),
            (Action, "All the best"),
        ])
    );
}

#[test]
fn what_has_no_shape_goes_in_as_before() {
    let cases = [
        "She left.\nHe stayed.\nNobody spoke.",
        "Roses are red,\nViolets are blue,\nSugar is sweet.",
        // Lists in capitals.
        "MILK\nEGGS\nBREAD",
        "SHOPPING\n\nMILK\nEGGS",
        "MILK\nEGGS\nTO:",
        "milk\neggs\n\nTO:",
        "MILK\n\nEGGS\n\nTO:",
        // Labels, shouts and single letters are not names.
        "TODO:\nbuy milk",
        "I SAID NO!\nand left the room",
        "WAIT,\nnot yet",
        "I\nwandered lonely",
        "A HEADLINE THAT GOES ON FOR FAR TOO LONG TO BE A NAME\nand the story below",
        "@jo\nthanks for this",
        // Mail, notes and code, whose marks would be taken from the words.
        "From: jo@example.com\n\n> Are you coming?\n> Bring food.\n\nYes.",
        "# Plans\n\nNothing yet.",
        "!Important\n\nRead this.",
        ".net is fine\n\nso they say",
        "a = 1\n\n/* why */\n\nb = 2",
        "one\n\n===\n\ntwo",
        "Call me.\n\next. 204 is mine",
        // What a program hides at the end of its files would be lost.
        "Rain.\n\nMore rain.\n\n/* If you're seeing this, you can remove the following stuff - BEAT: {} END_BEAT */",
        "INT. HUT - DAY\n\nRain.\n\n/* If you're seeing this, you can remove the following stuff - BEAT: {} END_BEAT */",
    ];
    for text in cases {
        for kind in [Action, Dialogue] {
            assert_eq!(
                pasted_into(kind, text),
                replaced_in(kind, text),
                "{kind:?} {text:?}"
            );
        }
    }
}

#[test]
fn prose_put_among_speeches_stays_as_before() {
    let prose = "I waited.\n\nNobody came.";
    for kind in [
        Dialogue,
        Character,
        Parenthetical,
        Lyric,
        Centered,
        Note,
        CutText,
    ] {
        assert_eq!(
            pasted_into(kind, prose),
            replaced_in(kind, prose),
            "{kind:?}"
        );
    }
}

#[test]
fn a_single_line_is_words() {
    for text in ["INT. HOUSE", "INT. HOUSE\n", "\n\nINT. HOUSE\n\n", "JUN"] {
        let script = vec![para(1, Dialogue, "Come with me.")];
        let session = paste_over(script, place(1, 5), place(1, 5), text).unwrap();
        let mut before = Session::new(vec![para(1, Dialogue, "Come with me.")]);
        before
            .replace_range(place(1, 5), place(1, 5), text, Origin::Paste, 0)
            .unwrap();
        assert_eq!(pairs(&session), pairs(&before), "{text:?}");
    }
}

#[test]
fn a_title_page_goes_in_as_action() {
    let text = "Title: Low Water\r\nAuthor: Ines\r\n\r\nINT. HUT - DAY\r\n\r\nRain.";
    assert_eq!(
        pasted_into(Action, text),
        owned(&[
            (Action, "Title: Low Water\nAuthor: Ines"),
            (SceneHeading, "INT. HUT - DAY"),
            (Action, "Rain."),
        ])
    );
    let prose = "Date: Friday\n\nSee you there.";
    assert_eq!(
        pasted_into(Action, prose),
        owned(&[(Action, "Date: Friday"), (Action, "See you there.")])
    );
}

#[test]
fn blank_lines_make_empty_paragraphs_only_between_others() {
    let text = "\n\n\nINT. A\n\n\n\nRain.\n\n\n\n";
    assert_eq!(
        pasted_into(Action, text),
        owned(&[
            (SceneHeading, "INT. A"),
            (Action, ""),
            (Action, ""),
            (Action, "Rain."),
        ])
    );
}

#[test]
fn words_around_the_place_stay_where_they_are() {
    let script = vec![para(1, Dialogue, "Nobody.")];
    let session = paste_over(script, place(1, 2), place(1, 2), SCENE).unwrap();
    let mut expected = owned(&[(Dialogue, "No")]);
    expected.extend(scene_read());
    expected.extend(owned(&[(Dialogue, "body.")]));
    assert_eq!(pairs(&session), expected);
    assert_eq!(session.document().paragraphs()[0].id, id(1));
}

#[test]
fn a_shape_is_one_step_and_one_record() {
    let script = vec![para(1, Action, "Before."), para(2, Action, "After.")];
    // Chosen backwards, over parts of both.
    let mut session = paste_over(script.clone(), place(2, 2), place(1, 2), SCENE).unwrap();
    assert_eq!(session.records().len(), 1);
    assert_eq!(session.steps().len(), 1);
    assert_eq!(session.labels().undo, Some("Paste"));
    session.undo(0).unwrap();
    assert_eq!(common::plain(session.document().paragraphs()), script);
    assert_eq!(session.labels().undo, None);
}

#[test]
fn the_kind_at_the_top_of_a_selection_decides_about_prose() {
    let script = vec![para(1, Action, ""), para(2, Dialogue, "x")];
    let session = paste_over(script, place(2, 1), place(1, 0), "One.\n\nTwo.").unwrap();
    assert_eq!(
        pairs(&session),
        owned(&[(Action, "One."), (Action, "Two.")])
    );
}

#[test]
fn control_characters_do_not_hide_a_shape() {
    // The reader would take so many of them for no text at all. They are dropped first, as ever.
    let text = format!("JUN\nHi there.{}", "\u{1}".repeat(40));
    assert_eq!(
        pasted_into(Action, &text),
        owned(&[(Character, "JUN"), (Dialogue, "Hi there.")])
    );
}

#[test]
fn nothing_usable_and_unknown_places_are_refused() {
    let script = vec![para(1, Action, "kept")];
    let refused = paste_over(script.clone(), place(1, 0), place(1, 4), "\0\0");
    assert_eq!(refused.unwrap_err(), Refusal::Nothing);
    let refused = paste_over(script, place(9, 0), place(9, 0), SCENE);
    assert_eq!(refused.unwrap_err(), Refusal::UnknownParagraph);
}
