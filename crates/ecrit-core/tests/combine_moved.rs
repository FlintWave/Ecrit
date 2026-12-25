// SPDX-License-Identifier: GPL-3.0-or-later
//! One side put words into another paragraph, and the other changed the one that they were in. They stand
//! once, and what the other side made of them is in a note.
mod common;
mod edits;

use common::plain;
use ecrit_core::ParaKind::{
    Action, Character, Dialogue, Note, Parenthetical, SceneHeading, Transition,
};
use ecrit_core::combine::commands;
use ecrit_core::{ParaId, ParaKind, Paragraph, Place, Session};
use edits::triples::{combined, run};

type Line<'a> = (u128, ParaKind, &'a str);

fn script(lines: &[Line]) -> Vec<Paragraph> {
    let lines = lines.iter().map(|(number, kind, text)| Paragraph {
        id: ParaId::from_u128(*number),
        kind: *kind,
        text: (*text).to_owned(),
    });
    lines.collect()
}

/// Combines both ways round, and once more with each side. Every line has its kind in front.
#[track_caller]
fn check(old: &[Line], one: &[Line], other: &[Line], wanted: &[(ParaKind, &str)]) {
    let [old, one, other] = [old, one, other].map(script);
    let result = combined(Some(&old), &one, &other, true).paras;
    let shape = |paras: &[Paragraph]| -> Vec<(ParaKind, String)> {
        let lines = paras.iter().map(|para| (para.kind, para.text.clone()));
        lines.collect()
    };
    let wanted: Vec<(ParaKind, String)> = wanted
        .iter()
        .map(|(kind, text)| (*kind, (*text).to_owned()))
        .collect();
    assert_eq!(shape(&result), wanted);
    let swapped = combined(Some(&old), &other, &one, true).paras;
    assert_eq!(swapped, result, "swapped");
    for side in [&one, &other] {
        let again = combined(Some(&old), &result, side, true).paras;
        assert_eq!(shape(&again), wanted, "again");
    }
}

const HALL: Line = (1, SceneHeading, "INT. HALL - DAY");

#[test]
fn a_line_joined_to_one_of_another_kind_and_changed_by_the_other() {
    let old = [
        HALL,
        (2, Action, "The clock ticks."),
        (3, Dialogue, "Nobody ever told me about the boat."),
    ];
    let one = [
        HALL,
        (
            2,
            Action,
            "The clock ticks. Nobody ever told me about the boat.",
        ),
    ];
    let other = [
        HALL,
        old[1],
        (3, Dialogue, "Nobody ever told me about the old boat."),
    ];
    check(
        &old,
        &one,
        &other,
        &[
            (SceneHeading, "INT. HALL - DAY"),
            (
                Action,
                "The clock ticks. Nobody ever told me about the old boat.",
            ),
        ],
    );
}

#[test]
fn the_rest_of_two_paragraphs_when_everything_between_was_taken_out() {
    let old = [
        HALL,
        (
            2,
            Action,
            "She walks along the wall and stops at the last door on the left.",
        ),
        (
            3,
            Action,
            "Then the lights go out, and somebody laughs in the dark behind her.",
        ),
    ];
    // From the middle of the one to the middle of the other.
    let one = [
        HALL,
        (
            2,
            Action,
            "She walks along the wall and somebody laughs in the dark behind her.",
        ),
    ];
    let other = [
        HALL,
        old[1],
        (
            3,
            Action,
            "Then the lights go out, and somebody coughs in the dark behind her.",
        ),
    ];
    // What was taken out stays out, and the note holds the line that was changed and nothing else.
    check(
        &old,
        &one,
        &other,
        &[
            (SceneHeading, "INT. HALL - DAY"),
            (
                Action,
                "She walks along the wall and somebody laughs in the dark behind her.",
            ),
            (
                Note,
                "Other version: Then the lights go out, and somebody coughs in the dark behind her.",
            ),
        ],
    );
}

#[test]
fn what_was_taken_out_with_a_join_stays_out() {
    let road = (3, SceneHeading, "EXT. ROAD - NIGHT");
    let old = [
        HALL,
        (2, Dialogue, "This lantern wakes behind."),
        road,
        (4, Action, "Without a feather, it finds nothing."),
    ];
    // This side moved the scene and wrote something into it.
    let changed = "Without a feather or a coat, it finds nothing.";
    let one = [road, (4, Action, changed), HALL, old[1]];
    let joined = "This lantern wakes. Without a feather, it finds nothing.";
    let other = [HALL, (2, Dialogue, joined)];
    let note = format!("Other version: {changed}");
    check(
        &old,
        &one,
        &other,
        &[
            (SceneHeading, "INT. HALL - DAY"),
            (Dialogue, joined),
            (Note, &note),
        ],
    );
}

#[test]
fn a_short_line_that_was_put_behind_another_one() {
    let old = [
        HALL,
        (2, Character, "BEN"),
        (3, Dialogue, "Again?"),
        (4, Character, "MARA"),
        (5, Dialogue, "I said so."),
    ];
    let one = [HALL, old[3], (5, Dialogue, "I said so. Again?")];
    let other = [HALL, old[1], (3, Dialogue, "Again? Now?"), old[3], old[4]];
    check(
        &old,
        &one,
        &other,
        &[
            (SceneHeading, "INT. HALL - DAY"),
            (Character, "MARA"),
            (Dialogue, "I said so. Again?"),
            (Note, "Other version: Again? Now?"),
        ],
    );
}

#[test]
fn a_single_word_that_was_cut_off() {
    let old = [HALL, (2, Dialogue, "Keep ringing.")];
    let one = [HALL, (2, Dialogue, "Keep "), (3, Dialogue, "ringing.")];
    let other = [HALL, (2, Dialogue, "Keep on ringing.")];
    check(
        &old,
        &one,
        &other,
        &[
            (SceneHeading, "INT. HALL - DAY"),
            (Dialogue, "Keep"),
            (Dialogue, "on ringing."),
        ],
    );
}

#[test]
fn a_line_that_was_put_in_elsewhere_with_other_words() {
    let old = [
        HALL,
        (2, Action, "A dog barks at the empty street."),
        (3, Action, "The rain gets heavier."),
        (4, Action, "Someone knocks."),
    ];
    // Cut out and put in again, it has another ID.
    let one = [
        HALL,
        old[2],
        old[3],
        (9, Action, "Outside, a dog barks at the empty street."),
    ];
    let other = [
        HALL,
        (2, Action, "A dog barks at the empty street, twice."),
        old[2],
        old[3],
    ];
    check(
        &old,
        &one,
        &other,
        &[
            (SceneHeading, "INT. HALL - DAY"),
            (Action, "The rain gets heavier."),
            (Action, "Someone knocks."),
            (Action, "Outside, a dog barks at the empty street."),
            (
                Note,
                "Other version: A dog barks at the empty street, twice.",
            ),
        ],
    );
}

#[test]
fn words_that_both_put_into_different_lines() {
    let old = [
        HALL,
        (2, Action, "Ben waits for the bus."),
        (3, Action, "It was the last night of the year."),
        (4, Action, "A door slams."),
        (5, Action, "Mara laughs at the two of them."),
    ];
    let first = "Ben waits, and it was the last night of the year, for a taxi.";
    let one = [HALL, (2, Action, first), old[3], old[4]];
    let second = "Mara laughs. Because it was the last night of the year, she stays.";
    let other = [HALL, old[1], old[3], (5, Action, second)];
    check(
        &old,
        &one,
        &other,
        &[
            (SceneHeading, "INT. HALL - DAY"),
            (Action, first),
            (Action, "A door slams."),
            (Action, "Mara laughs at the two of them."),
            (Note, &format!("Other version: {second}")),
        ],
    );
}

#[test]
fn a_line_that_came_back_with_its_scene_after_its_words_went_elsewhere() {
    let old = [
        HALL,
        (2, Action, "The van skids to a stop."),
        (3, SceneHeading, "INT. OFFICE - NIGHT"),
    ];
    // One removed the scene but for the last line, and the other joined that to one of the scene.
    let one = [old[2]];
    let other = [
        HALL,
        (2, Action, "The van skids to a stop. INT. OFFICE - NIGHT"),
        (4, Action, "Nobody gets out."),
    ];
    check(
        &old,
        &one,
        &other,
        &[
            (SceneHeading, "INT. HALL - DAY"),
            (Action, "The van skids to a stop. INT. OFFICE - NIGHT"),
            (Action, "Nobody gets out."),
        ],
    );
}

#[test]
fn a_line_that_its_side_still_has_stays_though_its_words_stand_elsewhere() {
    // One side cut the first word off, and the other put one in its place that comes again later.
    let old = [
        HALL,
        (2, Dialogue, "Every jacket turns with a silent voice."),
    ];
    let one = [
        HALL,
        (2, Dialogue, "Every "),
        (3, Dialogue, "jacket turns with a silent voice."),
    ];
    let other = [
        HALL,
        (2, Dialogue, "voice jacket turns with a silent voice."),
    ];
    check(
        &old,
        &one,
        &other,
        &[
            (SceneHeading, "INT. HALL - DAY"),
            (Dialogue, "voice"),
            (Dialogue, "jacket turns with a silent voice."),
        ],
    );
}

#[test]
fn a_line_like_one_that_was_joined_to_another_is_not_that_one() {
    let moon = "His moon builds that yellow queue over the island.";
    let key = (6, Dialogue, "Every key dries the wall behind the tower.");
    let old = [
        HALL,
        (2, Dialogue, moon),
        (3, Character, "MARA"),
        (4, Dialogue, "I don't know."),
        (5, Character, "THE BOY"),
        key,
    ];
    let one = [HALL, old[1], old[2], old[3], key];
    let joined = format!("{moon} I don't know.");
    let other = [
        HALL,
        (2, Dialogue, joined.as_str()),
        (7, Character, "MARA"),
        (8, Dialogue, "I know."),
        old[4],
        key,
    ];
    let [old, one, other] = [&old[..], &one, &other].map(script);
    for ids_are_known in [true, false] {
        let paras = combined(Some(&old), &one, &other, ids_are_known).paras;
        let has = |text: &str| paras.iter().any(|para| para.text == text);
        assert!(has("I know.") && has(&joined), "{paras:?}");
        assert_eq!(
            combined(Some(&old), &other, &one, ids_are_known).paras,
            paras
        );
    }
}

#[test]
fn an_equal_line_on_both_does_not_tell_which_side_is_later() {
    let (office, door, oar) = (
        (
            1,
            Dialogue,
            "With the office almost gone, every lantern watches the valley.",
        ),
        (2, Action, "Every door creaks twice under the old clock."),
        (4, Action, "Under the oar, the heavy snow empties the boat."),
    );
    let cut = (3, Transition, "CUT TO:");
    let old = [office, door, cut, oar];
    // One wrote another one, and the other put the first scene at the end, with one behind it.
    let one = [office, (9, Transition, "CUT TO:"), door, cut, oar];
    let other = [door, oar, office, cut];
    let [old, one, other] = [&old[..], &one, &other].map(script);
    for ids_are_known in [true, false] {
        let paras = combined(Some(&old), &one, &other, ids_are_known).paras;
        let cuts = paras.iter().filter(|para| para.text == "CUT TO:");
        assert_eq!(cuts.count(), 2);
        assert_eq!(
            combined(Some(&old), &other, &one, ids_are_known).paras,
            paras
        );
    }
}

#[test]
fn a_scene_that_stays_has_the_pieces_of_its_lines_too() {
    let (first, second) = (
        "The snow falls on the empty square.",
        "Behind the church, a clock strikes four.",
    );
    let whole = format!("{first} {second}");
    let bar = (5, SceneHeading, "INT. BAR - NIGHT");
    let old = [HALL, (2, Action, &whole), (3, Action, "Ben waits."), bar];
    let one = [
        HALL,
        (2, Action, first),
        (4, Action, second),
        (3, Action, "Ben waits for the bus."),
        bar,
    ];
    let other = [bar];
    check(
        &old,
        &one,
        &other,
        &[
            (SceneHeading, "INT. HALL - DAY"),
            (Action, first),
            (Action, second),
            (Action, "Ben waits for the bus."),
            (SceneHeading, "INT. BAR - NIGHT"),
        ],
    );
}

#[test]
fn a_word_at_the_end_of_a_line_that_is_its_own() {
    let old = [
        HALL,
        (2, Dialogue, "Never."),
        (
            3,
            Dialogue,
            "The road was dry, and it had never seen so much snow.",
        ),
    ];
    // The second line was cut behind a word that is all the first one says.
    let one = [
        HALL,
        (3, Dialogue, "The road was dry, and it had never"),
        (4, Dialogue, "seen so much snow."),
    ];
    let other = [HALL, (2, Action, "Never."), old[2]];
    check(
        &old,
        &one,
        &other,
        &[
            (SceneHeading, "INT. HALL - DAY"),
            (Action, "Never."),
            (Dialogue, "The road was dry, and it had never"),
            (Dialogue, "seen so much snow."),
        ],
    );
}

#[test]
fn an_equal_line_is_that_line_and_not_a_part_of_another() {
    let (bath, hall) = (
        (1, SceneHeading, "INT. BATH"),
        (3, SceneHeading, "INT. HALL, SAME"),
    );
    let cut = "CUT TO:";
    let last = (
        6,
        Action,
        "The door opens and in walks Scott, a glove on his left hand.",
    );
    let old = [
        bath,
        (2, Transition, cut),
        hall,
        (4, Transition, cut),
        (5, SceneHeading, "INT. ROOM 412, SAME"),
        last,
    ];
    let one = [
        (1, SceneHeading, "INT. BATH [[COLOR RED]]"),
        (2, Parenthetical, cut),
        hall,
        old[3],
        old[4],
        last,
    ];
    let other = [hall, old[3], bath, old[1], old[4], last];
    let [old, one, other] = [&old[..], &one, &other].map(script);
    let paras = combined(Some(&old), &one, &other, false).paras;
    let cuts = paras.iter().filter(|para| para.text == cut);
    // By words alone it may be one more: nobody knows that the one that moved has a new kind on this side.
    assert!(cuts.count() >= 2);
    assert_eq!(combined(Some(&old), &other, &one, false).paras, paras);
}

#[test]
fn one_of_two_equal_lines_was_put_in_again_and_nobody_knows_which() {
    // The other side changed one of the two. That may be the one that is gone.
    let harbor = "EXT. HARBOR - LATER";
    let old = [(1, SceneHeading, harbor), (2, SceneHeading, harbor)];
    let one = [(3, SceneHeading, harbor)];
    let other = [old[0], (2, SceneHeading, "EXT. - LATER")];
    let [old, one, other] = [&old[..], &one, &other].map(script);
    let paras = combined(Some(&old), &one, &other, true).paras;
    let texts: Vec<&str> = paras.iter().map(|para| para.text.as_str()).collect();
    assert_eq!(texts, [harbor, "EXT. - LATER"]);
    assert_eq!(combined(Some(&old), &other, &one, true).paras, paras);
}

/// The version that is taken for the shared one may have a passage twice, and each side has one of them. By words
/// alone each may be taken for another one, and then both seem to have removed what they have.
#[test]
fn a_passage_that_stands_twice_in_the_shared_version_and_once_on_each_side() {
    let bell = "Tobias reaches the bell. There is nobody on the rope.";
    let rings = "She takes hold of it and rings.";
    let sea = "The sea is louder than all of them together tonight.";
    let copied = [
        (1, Action, bell),
        (2, Action, rings),
        (3, Action, sea),
        (4, Action, bell),
        (5, Action, rings),
    ];
    let first = [copied[0], copied[1], copied[2]];
    let still = (7, Dialogue, "Is it still there?");
    let second = |bell, rings| [copied[2], (4, Action, bell), (5, Action, rings)];
    let joined = format!("{bell} {rings}");
    let named = "Odette reaches the bell. There is nobody on the rope.";
    let (start, end) = ("Tobias reaches the bell.", "There is nobody on the rope.");
    let other_ways: [Vec<Line>; 4] = [
        second(bell, rings).to_vec(),
        // With a new name, as one paragraph, and cut in two.
        [
            &second(named, rings)[..],
            &[(6, Character, "ODETTE"), still],
        ]
        .concat(),
        vec![copied[2], (4, Action, &joined)],
        vec![copied[2], (4, Action, start), (6, Action, end), copied[4]],
    ];
    for (n, second) in other_ways.iter().enumerate() {
        let (mut copied, mut first) = (copied.to_vec(), first.to_vec());
        if n == 1 {
            copied.extend([(6, Character, "TOBIAS"), still]);
            first.extend([(6, Character, "TOBIAS"), still]);
        }
        let [old, one, other] = [&copied[..], &first, second].map(script);
        for ids_are_known in [true, false] {
            let paras = combined(Some(&old), &one, &other, ids_are_known).paras;
            if !ids_are_known {
                let texts = paras.iter().map(|para| para.text.as_str());
                let text = texts.collect::<Vec<_>>().join(" ");
                for words in ["reaches the bell. There is nobody on", rings] {
                    assert!(text.contains(words), "{n} {words:?} {paras:#?}");
                }
            }
            let swapped = combined(Some(&old), &other, &one, ids_are_known).paras;
            assert_eq!(swapped, paras);
        }
    }
}

#[test]
fn a_line_laid_out_anew_is_still_equal_though_its_note_was_broken() {
    let line =
        "Camp beds, a tea urn, a paper crown.[[Is it too much?\n  \nKeep it if the van stays.]]";
    let anew =
        "Camp beds, a tea urn,\na paper crown.[[Is it too\nmuch?\n\nKeep it if the van stays.]]";
    let sea = (
        2,
        Action,
        "The sea is louder than all of them together tonight.",
    );
    let old = [(1, Action, line), sea, (3, Action, line)];
    let one = [(1, Action, line), sea];
    let other = [sea, (3, Action, anew)];
    let [old, one, other] = [&old[..], &one, &other].map(script);
    let paras = combined(Some(&old), &one, &other, false).paras;
    let beds = paras
        .iter()
        .filter(|para| para.text.starts_with("Camp beds"));
    assert_eq!(beds.count(), 1, "{paras:#?}");
    assert_eq!(combined(Some(&old), &other, &one, false).paras, paras);
}

#[test]
fn a_line_that_both_have_has_its_words_from_neither() {
    // The shared version is the wrong one: it does not have what stands on both sides.
    let yard = "The storm guards the yard, and her queue breaks.";
    let fire = (4, Dialogue, "No fire is ever careful with a cold coat.");
    let old = [(1, Dialogue, yard), (2, Dialogue, "No.")];
    let joined = format!("{yard} No.");
    let one = [
        fire,
        (5, Character, "OLD FISHERMAN Yes."),
        (1, Dialogue, yard),
        (2, Dialogue, "No."),
    ];
    let other = [
        fire,
        (5, Character, "OLD FISHERMAN"),
        (1, Dialogue, joined.as_str()),
    ];
    let [old, one, other] = [&old[..], &one, &other].map(script);
    let paras = combined(Some(&old), &one, &other, true).paras;
    assert!(paras.iter().any(|para| para.text == joined), "{paras:#?}");
    assert_eq!(combined(Some(&old), &other, &one, true).paras, paras);

    let hall = (2, SceneHeading, "INT. HALL - DAY");
    let smash = (3, Transition, "SMASH CUT TO:");
    let old = [(1, Transition, "CUT TO:")];
    let one = [(5, Transition, "CUT TO:"), hall, smash];
    let other = [hall, smash];
    check(
        &old,
        &one,
        &other,
        &[
            (Transition, "CUT TO:"),
            (SceneHeading, hall.2),
            (Transition, smash.2),
        ],
    );
}

/// One of two equal names was joined to the line below, and written with small letters there. The other name
/// was taken out with its speech.
#[test]
fn a_name_that_became_a_word_of_the_next_line_does_not_bring_back_another() {
    let beat = (6, Action, "A long beat, then he laughs.");
    let sand = (7, Action, "Nobody on the sand moves.");
    let old = [
        HALL,
        (2, Character, "WILL"),
        (3, Dialogue, "Friend of yours?"),
        (4, Character, "WILL"),
        (5, Dialogue, "No, they do not."),
        beat,
        sand,
    ];
    let now = "Will, a long beat, then he laughs.";
    let one = [HALL, (6, Action, now), sand];
    let changed = (7, Action, "Nobody on the wet sand moves.");
    let mut other = old;
    let wanted = |sand| [(SceneHeading, HALL.2), (Action, now), (Action, sand)];
    check(&old, &one, &other, &wanted(sand.2));
    other[6] = changed;
    check(&old, &one, &other, &wanted(changed.2));

    // Nor does it if a word was changed, too, and the other side changed nothing.
    let slams = "The old door slams shut.";
    let old = [
        HALL,
        (2, Action, slams),
        (3, Dialogue, "Is it raining again?"),
        (4, Action, slams),
        (5, Action, "Nobody moves in the hall."),
    ];
    let one = [
        HALL,
        (
            5,
            Action,
            "The old door falls shut. Nobody moves in the hall.",
        ),
    ];
    check(&old, &one, &old, &one.map(|(_, kind, text)| (kind, text)));
}

#[test]
fn two_common_words_do_not_tell_where_a_line_went() {
    let old = [
        HALL,
        (2, Action, "The singing stops in the middle of a line."),
        (3, SceneHeading, "EXT. SANDS - NIGHT"),
        (4, Action, "Nobody moves."),
    ];
    let boat = (9, Action, "Somebody sits in the boat.");
    let one = [old[2], old[3], boat];
    let mut other = old;
    other[1].2 = "The loud singing stops in the middle of a line.";
    let wanted = [
        (SceneHeading, HALL.2),
        (Action, other[1].2),
        (SceneHeading, old[2].2),
        (Action, old[3].2),
        (Action, boat.2),
    ];
    check(&old, &one, &other, &wanted);
    // Nor do the last two, if a new line has them somewhere in it.
    let line = (9, Action, "She sings of a line in the snow.");
    let one = [old[2], old[3], line];
    let wanted = [&wanted[..4], &[(Action, line.2)]].concat();
    check(&old, &one, &other, &wanted);
}

/// One side took a line out that tells of somebody, and gave him a new speech. The other changed that line, and
/// took out the only speech that he had.
/// Whoever only changes a name keeps its paragraph. If name and line are both new, somebody else says it.
#[test]
fn one_word_under_a_new_name_is_another_line() {
    let old = [
        HALL,
        (2, Character, "ODILE"),
        (3, Dialogue, "Listen."),
        (4, SceneHeading, "EXT. SANDS - NIGHT"),
        (5, Action, "Nobody moves."),
    ];
    let new = [(7, Character, "TOM"), (8, Dialogue, "Listen.")];
    let one = [old[0], new[0], new[1], old[3], old[4]];
    let mut other = old;
    other[2].2 = "Be quiet.";
    let wanted = [
        (SceneHeading, HALL.2),
        (Character, "ODILE"),
        (Dialogue, "Be quiet."),
        (Character, "TOM"),
        (Dialogue, "Listen."),
        (SceneHeading, old[3].2),
        (Action, old[4].2),
    ];
    check(&old, &one, &other, &wanted);
    // With its own ID it is the old one with a new name.
    let one = [old[0], (2, Character, "TOM"), old[2], old[3], old[4]];
    let wanted = [
        &wanted[..1],
        &[(Character, "TOM")],
        &wanted[2..3],
        &wanted[5..],
    ]
    .concat();
    check(&old, &one, &other, &wanted);
}

#[test]
fn a_name_over_a_new_speech_does_not_come_from_a_line() {
    for name in ["DAPPER MAN", "DAPPER"] {
        let hall = [
            HALL,
            (2, Character, "DAPPER MAN"),
            (3, Dialogue, "We are not open yet."),
            (4, Action, "Dapper Man stops at the door and looks around."),
            (5, SceneHeading, "EXT. SANDS - NIGHT"),
            (6, Action, "Nobody moves."),
        ];
        let new = [
            (7, Character, name),
            (8, Dialogue, "Then I will come again."),
        ];
        let one = [hall[0], hall[1], hall[2], hall[4], hall[5], new[0], new[1]];
        let now = (4, Action, "Dapper Man stops at the green door.");
        let other = [hall[0], now, hall[4], hall[5]];
        let wanted = other.iter().chain(&new).map(|line| (line.1, line.2));
        check(&hall, &one, &other, &wanted.collect::<Vec<_>>());
    }
}

#[test]
fn the_cursor_stays_in_a_speech_that_was_joined_across_a_name() {
    let old = [
        HALL,
        (2, Character, "BEN"),
        (3, Dialogue, "Yes."),
        (4, Character, "MARA"),
        (5, Dialogue, "Sit down."),
    ];
    let disk = [HALL, old[1], (3, Dialogue, "Yes. Sit down.")];
    let live = [HALL, old[1], old[2], old[3], (5, Dialogue, "One down.")];
    let [old, disk, live] = [&old[..], &disk, &live].map(script);
    let result = combined(Some(&old), &old, &disk, true);
    let mut session = Session::new(live);
    let start = session.snapshot();
    let changes = commands(&start, &result).unwrap();
    // Behind the word that was typed since.
    let typed = Place {
        para: ParaId::from_u128(5),
        at: 3,
    };
    let place = changes.place_after(&start, typed);
    assert!(run(&mut session, changes.commands));
    let now = plain(session.document().paragraphs());
    let last = now.last().unwrap();
    assert_eq!(last.text, "Yes. One down.");
    assert_eq!((place.para, place.at), (last.id, "Yes. One".len()));
}

#[test]
fn the_cursor_stays_in_a_line_that_was_joined_across_one_that_stays() {
    let old = [
        HALL,
        (2, Dialogue, "Behind the stairs."),
        (3, Dialogue, "Again?"),
        (4, Action, "He waits."),
    ];
    let disk = [HALL, (2, Dialogue, "Behind the stairs. Again?"), old[3]];
    // The writer put a line between them, and another word in place of the second one.
    let live = [
        HALL,
        old[1],
        (5, Action, "Rain."),
        (3, Dialogue, "Now?"),
        old[3],
    ];
    let [old, disk, live] = [&old[..], &disk, &live].map(script);
    let result = combined(Some(&old), &old, &disk, true);
    let mut session = Session::new(live.clone());
    let start = session.snapshot();
    let changes = commands(&start, &result).unwrap();
    let typed = Place {
        para: ParaId::from_u128(3),
        at: 3,
    };
    let place = changes.place_after(&start, typed);
    assert!(run(&mut session, changes.commands));
    let now = plain(session.document().paragraphs());
    let texts: Vec<&str> = now.iter().map(|para| para.text.as_str()).collect();
    let joined = "Behind the stairs. Now?";
    assert_eq!(texts, ["INT. HALL - DAY", joined, "Rain.", "He waits."]);
    assert_eq!((place.para, place.at), (now[1].id, joined.len() - 1));
    session.undo(1).unwrap();
    assert_eq!(plain(session.document().paragraphs()), live);
}

#[test]
fn what_the_writer_cut_out_and_put_in_again_is_still_that_paragraph() {
    let speech = "With a pocket full of leaves, the rope falls downstairs.";
    let old = [
        HALL,
        (2, Character, "TOM"),
        (3, Dialogue, speech),
        (4, Action, "Rain."),
    ];
    let disk = [HALL, old[1], old[2], (4, Action, "Rain, and then snow.")];
    // It has other IDs in the live script now, and one of its words is another one.
    let typed = "With a basket full of leaves, the rope falls downstairs.";
    let live = [HALL, (8, Character, "TOM"), (9, Dialogue, typed), old[3]];
    let [old, disk, live] = [&old[..], &disk, &live].map(script);
    let result = combined(Some(&old), &old, &disk, true);
    let mut session = Session::new(live.clone());
    let changes = commands(&session.snapshot(), &result).unwrap();
    assert!(run(&mut session, changes.commands));
    let now = plain(session.document().paragraphs());
    let ids: Vec<ParaId> = now.iter().map(|para| para.id).collect();
    assert_eq!(ids, live.iter().map(|para| para.id).collect::<Vec<_>>());
    assert_eq!(now[2].text, typed);
    assert_eq!(now[3].text, "Rain, and then snow.");
}

#[test]
fn the_cursor_stays_in_a_word_between_two_that_changed() {
    let old = [HALL, (2, Action, "FROM THE BAR TO THE STREET.")];
    let disk = [HALL, (2, Action, "FROM JO'S BAR TO JO'S STREET.")];
    let [old, disk] = [&old[..], &disk].map(script);
    let result = combined(Some(&old), &old, &disk, true);
    let session = Session::new(old);
    let changes = commands(&session.snapshot(), &result).unwrap();
    let para = ParaId::from_u128(2);
    let at = "FROM THE BA".len();
    let place = changes.place_after(&session.snapshot(), Place { para, at });
    let wanted = "FROM JO'S BA".len();
    assert_eq!((place.para, place.at), (para, wanted));
}
