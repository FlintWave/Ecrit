// SPDX-License-Identifier: GPL-3.0-or-later
//! What the reader makes of a file. Everything opened here is also written again and has to come back
//! byte for byte, and nothing in it may be missing: see `open`.
mod common;
mod fountain;

use ecrit_core::Field;
use ecrit_core::ParaKind::{self, *};
use ecrit_core::fountain::{Encoding, Look, Unreadable, read};
use fountain::*;

#[track_caller]
fn check(file: &str, wanted: &[(ParaKind, &str)]) {
    let wanted: Shape = wanted
        .iter()
        .map(|(kind, text)| (*kind, (*text).to_owned()))
        .collect();
    assert_eq!(opens(file), wanted, "in {file:?}");
}

#[test]
fn the_samples_are_read_as_written_down_by_hand() {
    let mut compared = 0;
    for folder in ["", "odd"] {
        for entry in std::fs::read_dir(samples().join("expected").join(folder)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|end| end != "json") {
                continue;
            }
            let name = path.with_extension("fountain");
            let name = name.file_name().unwrap();
            let file = std::fs::read(samples().join(folder).join(name)).unwrap();
            let wanted = Json::parse(&std::fs::read_to_string(&path).unwrap());
            compared += 1;
            if wanted.get("refused").is_some() {
                assert!(read(&file).is_err(), "{name:?} has to be refused");
                continue;
            }
            let opened = open(std::str::from_utf8(&file).unwrap());
            let para = |json: &Json| {
                let text = json.list()[1].text().replace('\u{2028}', "\n");
                (kind_named(json.list()[0].text()), text)
            };
            let paras = |name: &str| -> Option<Shape> {
                Some(wanted.get(name)?.list().iter().map(para).collect())
            };
            let got = shape(&opened.paras);
            if let Some(all) = paras("paragraphs") {
                assert_eq!(got, all, "in {name:?}");
            } else {
                let (first, last) = (paras("first").unwrap(), paras("last").unwrap());
                assert_eq!(got[..first.len()], first, "in {name:?}");
                assert_eq!(got[got.len() - last.len()..], last, "in {name:?}");
                let Some(Json::Object(counts)) = wanted.get("counts") else {
                    panic!("no counts in {name:?}");
                };
                for (kind, count) in counts {
                    let kind = kind_named(kind);
                    let found = got.iter().filter(|para| para.0 == kind).count();
                    assert_eq!(
                        &Json::Bare(found.to_string()),
                        count,
                        "{kind:?} in {name:?}"
                    );
                }
            }
            let entry = |json: &Json| {
                let values = json.list()[1].list().iter();
                let values = values.map(|value| value.text().to_owned()).collect();
                (json.list()[0].text().to_owned(), values)
            };
            let title: Vec<(String, Vec<String>)> = wanted
                .get("title_page")
                .unwrap()
                .list()
                .iter()
                .map(entry)
                .collect();
            assert_eq!(opened.fields.as_slice(), as_fields(&title), "in {name:?}");
        }
    }
    assert!(compared >= 48, "only {compared} samples were found");
}

#[test]
fn every_sample_comes_back_and_nothing_is_missing() {
    let scripts = sample_scripts();
    assert!(scripts.len() > 50);
    for (name, file) in scripts {
        println!("{name}");
        open(&file);
    }
}

// The rows of the syntax table in the research, one test each.

#[test]
fn scene_headings() {
    for heading in [
        "INT. HOUSE - DAY",
        "INT HOUSE",
        "EXT. SEA",
        "EST. TOWN",
        "INT./EXT. CAR",
        "INT/EXT. CAR",
        "EXT/INT. CAR",
        "EXT/INT CAR",
        "EXT./INT. CAR",
        "I/E. CAR",
        "I/E CAR",
        "ext. brick’s pool - day",
        "INT.",
    ] {
        check(
            &format!("A.\n\n{heading}\n\nB.\n"),
            &[(Action, "A."), (SceneHeading, heading), (Action, "B.")],
        );
        // At the start and at the end of a file too.
        check(heading, &[(SceneHeading, heading)]);
        // Text directly under it is action, whatever it looks like.
        check(
            &format!("{heading}\nBOB\nINT. SHED\nHello."),
            &[(SceneHeading, heading), (Action, "BOB\nINT. SHED\nHello.")],
        );
        // Under text it is text.
        check(
            &format!("So.\n{heading}\n\nB."),
            &[(Action, &format!("So.\n{heading}")), (Action, "B.")],
        );
    }
    for action in [
        "INTERVAL begins.",
        "...ellipsis",
        "EXTRA! EXTRA!",
        "Interior.",
        "EXT",
        ". HOUSE",
        "(INT. HOUSE)",
        "INT/HOUSE",
    ] {
        check(&format!("{action}\n"), &[(Action, action)]);
    }
    check(
        ".SNIPER SCOPE POV\n\nA.",
        &[(SceneHeading, "SNIPER SCOPE POV"), (Action, "A.")],
    );
    check(".élan\n", &[(SceneHeading, "élan")]);
    check(".42\n", &[(SceneHeading, "42")]);
    check("\t .POV\n", &[(SceneHeading, "POV")]);
    check("So.\n.POV\n", &[(Action, "So.\n.POV")]);
    check(".POV\n.POV\n", &[(SceneHeading, "POV"), (Action, ".POV")]);
}

#[test]
fn a_heading_may_have_nothing_but_a_space_behind_its_first_word() {
    for heading in ["INT ", "est ", "I/E  ", "INT./EXT ", "INT [[where?]]"] {
        check(
            &format!("A.\n\n{heading}\n\nB."),
            &[(Action, "A."), (SceneHeading, heading), (Action, "B.")],
        );
    }
    check("  EXT \n", &[(SceneHeading, "EXT ")]);
    // Without the space, or with something else in its place, it is none.
    for action in ["INT", "INT\t", "INT\u{a0}", "INT[[x]]"] {
        check(action, &[(Action, action)]);
    }
}

#[test]
fn scene_numbers_stay_in_the_heading() {
    for number in [
        "#1#",
        "#1a#",
        "#A1#",
        "#I-1-A#",
        "#1.#",
        "(1944) #110A#",
        "#",
        "# #",
    ] {
        let heading = format!("INT. HOUSE - DAY {number}");
        check(&heading, &[(SceneHeading, &heading)]);
    }
}

#[test]
fn action() {
    check(
        "    Scott --\n    1:00 pm\ttomorrow  \n",
        &[(Action, "    Scott --\n    1:00 pm\ttomorrow  ")],
    );
    check(
        "A.\n\n\n\nB.",
        &[(Action, "A."), (Action, ""), (Action, ""), (Action, "B.")],
    );
    check("One.\nTWO\nThree.", &[(Action, "One.\nTWO\nThree.")]);
    check(
        "!SCANNING THE AISLES...\nWhere is that pit boss?",
        &[(Action, "SCANNING THE AISLES...\nWhere is that pit boss?")],
    );
    check(
        "!BOB\n!INT. HOUSE\n!!\n  !x",
        &[(Action, "BOB\nINT. HOUSE\n!\n  x")],
    );
    check("Plain.\n!BOB", &[(Action, "Plain.\nBOB")]);
    check(
        "INT. X\n!BOB\nHi",
        &[(SceneHeading, "INT. X"), (Action, "BOB\nHi")],
    );
    check("!\n\n!", &[(Action, ""), (Action, "")]);
    check("  ! ~x", &[(Action, "   ~x")]);
}

#[test]
fn names() {
    for name in [
        "STEEL",
        "R2D2",
        "HANS (on the radio)",
        "MOM (O. S.)",
        "BOB (V.O.) (CONT'D)",
        "ÉLISE",
        "АННА",
        "BOB, 23",
        "BOB (",
        "X:",
        "A漢字",
        "STEEL ^",
        "JACK^",
        "TWO  SPACES  ",
    ] {
        check(
            &format!("A.\n\n{name}\nHello.\n"),
            &[(Action, "A."), (Character, name), (Dialogue, "Hello.")],
        );
        // Without text below it is action, and so it is right under other text.
        check(
            &format!("{name}\n\nHello.\n"),
            &[(Action, name), (Action, "Hello.")],
        );
        check(
            &format!("So.\n{name}\nHello."),
            &[(Action, &format!("So.\n{name}\nHello."))],
        );
        check(
            &format!("@{name}\n\nHello."),
            &[(Character, name), (Action, "Hello.")],
        );
    }
    for action in [
        "23",
        "(ON THE RADIO)",
        "Bob",
        "—",
        "漢字",
        "BOb (X)",
        "ß",
        "אבג",
    ] {
        check(
            &format!("{action}\nHello."),
            &[(Action, &format!("{action}\nHello."))],
        );
    }
    // Behind the brackets of a name there is nothing but more brackets, `^`, notes and cut text.
    for name in [
        "BOB (30s) (V.O.) ^",
        "BOB(X)^",
        "BOB (X) [[loud]] /* or not */",
        "BOB (a (b) c)",
        "BOB (V.O.",
    ] {
        check(
            &format!("{name}\nHello."),
            &[(Character, name), (Dialogue, "Hello.")],
        );
    }
    for action in [
        "JOHN (30s) walks in.",
        "MARTHA (60s, tall) and TOM (8) wait by the door.",
        "A DOG (brown).",
        "BOB (X) Y",
        "BOB (X) [[loud]] Y",
        "BOB (X))",
    ] {
        let action = format!("{action}\nHello.");
        check(&action, &[(Action, &action)]);
    }
    check(
        "@McCLANE\nYippie ki-yay!",
        &[(Character, "McCLANE"), (Dialogue, "Yippie ki-yay!")],
    );
    check("@ McCLANE", &[(Character, "McCLANE")]);
    check("@@x", &[(Character, "@x")]);
    check("@CUT TO:", &[(Character, "CUT TO:")]);
    check("@", &[(Character, "")]);
    check("@\nHello", &[(Character, ""), (Dialogue, "Hello")]);
    check(
        "So.\n@bob\nHi.",
        &[(Action, "So."), (Character, "bob"), (Dialogue, "Hi.")],
    );
    check("BOB\n  \nHello.", &[(Action, "BOB"), (Action, "Hello.")]);
    check(
        "BOB\n[[loud]]\nHello.",
        &[(Character, "BOB"), (Note, "loud"), (Dialogue, "Hello.")],
    );
    check(
        "BOB\n[[loud]]\n\nHello.",
        &[(Action, "BOB"), (Note, "loud"), (Action, "Hello.")],
    );
    check("BOB\n[[loud]]", &[(Action, "BOB"), (Note, "loud")]);
}

#[test]
fn a_bracket_that_is_never_closed_is_part_of_the_name() {
    // So what is behind it has to be in capitals, too.
    for name in ["BOB (V.O.", "BOB (a) (V.O.", "BOB ((V.O.)", "BOB (a (b) c)"] {
        check(
            &format!("{name}\nHello."),
            &[(Character, name), (Dialogue, "Hello.")],
        );
    }
    // Action whose lines were broken in the middle of a bracket.
    for action in [
        "MARTHA (60s, tall\nand thin) waits by the door.",
        "BOB (a) (b\nc)",
        "BOB (A (b)\nc)",
        "(MUSIC SWELLS\nand fades)",
        "23 (A\nb)",
    ] {
        check(action, &[(Action, action)]);
    }
}

#[test]
fn dialogue() {
    check(
        "DAN\nThen let’s retire them.\n_Permanently_.",
        &[
            (Character, "DAN"),
            (Dialogue, "Then let’s retire them.\n_Permanently_."),
        ],
    );
    // Two spaces or more hold a blank line. One does not, and no line with a tab in it does.
    for held in ["  ", "   "] {
        check(
            &format!("DAN\nTen.\n{held}\nFour.\n\nA."),
            &[
                (Character, "DAN"),
                (Dialogue, "Ten.\n\nFour."),
                (Action, "A."),
            ],
        );
    }
    for blank in ["", " ", "\t", "  \t", "\t  "] {
        check(
            &format!("He [[a\n{blank}\nb]] goes."),
            &[(Action, "He [[a"), (Action, "b]] goes.")],
        );
        check(
            &format!("DAN\nTen.\n{blank}\nFour."),
            &[(Character, "DAN"), (Dialogue, "Ten."), (Action, "Four.")],
        );
    }
    // Nothing else means anything in a speech.
    let odd = "INT. HOUSE\n.POV\nBOB\n@bob\n!no\n# no\n= no\n===\n> no\n> no <\nCUT TO:\n(no\nno)";
    check(
        &format!("DAN\n{odd}"),
        &[(Character, "DAN"), (Dialogue, odd)],
    );
    check(
        "DAN\n\tTen.\n   Four.  ",
        &[(Character, "DAN"), (Dialogue, "Ten.\nFour.  ")],
    );
}

#[test]
fn parentheticals() {
    check(
        "STEEL\n(starting)\nSo much.\n(a)\n(b)\nDone.\n(end)",
        &[
            (Character, "STEEL"),
            (Parenthetical, "(starting)"),
            (Dialogue, "So much."),
            (Parenthetical, "(a)"),
            (Parenthetical, "(b)"),
            (Dialogue, "Done."),
            (Parenthetical, "(end)"),
        ],
    );
    check(
        "A\n  (x) \n()\n(y) z",
        &[
            (Character, "A"),
            (Parenthetical, "(x) "),
            (Parenthetical, "()"),
            (Dialogue, "(y) z"),
        ],
    );
    check("(x)\n\n(y)", &[(Action, "(x)"), (Action, "(y)")]);
}

#[test]
fn dual_dialogue_stays_in_the_name() {
    check(
        "BRICK\nNo.\n\nSTEEL ^\nNo.\n\nJACK^\nNo.",
        &[
            (Character, "BRICK"),
            (Dialogue, "No."),
            (Character, "STEEL ^"),
            (Dialogue, "No."),
            (Character, "JACK^"),
            (Dialogue, "No."),
        ],
    );
}

#[test]
fn lyrics() {
    check(
        "~Willy!\n~ Wonka!\n\n~\n~~x",
        &[(Lyric, "Willy!\nWonka!"), (Lyric, "\n~x")],
    );
    check(
        "WONKA\nSing:\n~La\n~la\n(beat)\n~la\nDone.",
        &[
            (Character, "WONKA"),
            (Dialogue, "Sing:"),
            (Lyric, "La\nla"),
            (Parenthetical, "(beat)"),
            (Lyric, "la"),
            (Dialogue, "Done."),
        ],
    );
    check(
        "So.\n~La\nB.",
        &[(Action, "So."), (Lyric, "La"), (Action, "B.")],
    );
}

#[test]
fn transitions() {
    for transition in ["CUT TO:", "TO:", "SMASH CUT TO:", "\u{a0}CUT TO:"] {
        check(
            &format!("A.\n\n{transition}\n\nB."),
            &[(Action, "A."), (Transition, transition), (Action, "B.")],
        );
        check(
            &format!("{transition} \n\nB."),
            &[(Action, &format!("{transition} ")), (Action, "B.")],
        );
    }
    // A space behind the colon makes it action, also when a note follows.
    for action in [
        "He hands it to:",
        "CUT TO: ",
        "CUT TO: [[x]]",
        "CUT TO:.",
        "FADE IN:",
    ] {
        check(
            &format!("{action}\n\nB."),
            &[(Action, action), (Action, "B.")],
        );
    }
    check(
        "So.\nCUT TO:\n\nB.",
        &[(Action, "So.\nCUT TO:"), (Action, "B.")],
    );
    check("CUT TO:\nB.", &[(Character, "CUT TO:"), (Dialogue, "B.")]);
    check(
        ">Burn to White.\n> Burn <x\n\n>",
        &[
            (Transition, "Burn to White."),
            (Transition, "Burn <x"),
            (Transition, ""),
        ],
    );
    // Nothing under a transition is swallowed.
    check(
        "> Fade.\nINT. X\n\nB.",
        &[(Transition, "Fade."), (Action, "INT. X"), (Action, "B.")],
    );
    check(
        "CUT TO:\n/*\nINT. A\n*/\nEXT. B",
        &[
            (Transition, "CUT TO:"),
            (CutText, "\nINT. A\n"),
            (SceneHeading, "EXT. B"),
        ],
    );
}

#[test]
fn centered_text() {
    check(
        ">THE END<\n>  two **bold** < \n\n><",
        &[(Centered, "THE END\ntwo **bold**"), (Centered, "")],
    );
    check(
        "So.\n> x <\nB.",
        &[(Action, "So."), (Centered, "x"), (Action, "B.")],
    );
}

#[test]
fn centered_text_has_no_blank_space_at_its_ends() {
    for (line, text) in [
        ("> x < [[n]]", "x [[n]]"),
        ("[[n]] >  x  <", "[[n]] x"),
        ("> <  [[n]]", "[[n]]"),
        ("[[n]]  > <", "[[n]]"),
        // The space outside of the marks stays.
        ("[[n]] >< /* m */ ", "[[n]]  /* m */"),
        ("> [[n]] <", "[[n]]"),
    ] {
        check(line, &[(Centered, text)]);
    }
}

#[test]
fn emphasis_is_part_of_the_words() {
    for text in [
        "*i* **b** ***bi*** _u_",
        r"Steel enters the code: **\*9765\***",
        "He dialed *69 and then *23, and hung up.",
        "_an *italicized* word_",
        "*share a look.\n\nGoing to be BAD.*",
        "snake_case_name",
        "**FADE IN:**",
    ] {
        let paras: Vec<_> = text.split("\n\n").map(|part| (Action, part)).collect();
        check(text, &paras);
    }
}

#[test]
fn page_breaks() {
    for page_break in ["===", "====", "==========", " ===", "=== "] {
        check(
            &format!("{page_break}\n\n{page_break}\nINT. X"),
            &[(PageBreak, ""), (PageBreak, ""), (SceneHeading, "INT. X")],
        );
        let under = format!("So.\n{page_break}\nB.");
        check(&under, &[(Action, &under)]);
    }
    // With anything else behind the marks it is a synopsis, also directly under text.
    for (line, synopsis) in [
        ("=== x", "== x"),
        ("===x===", "==x==="),
        ("=== [[later]]", "== [[later]]"),
        ("==== /* x */", "=== /* x */"),
    ] {
        check(line, &[(Synopsis, synopsis)]);
        check(
            &format!("So.\n{line}\nINT. X"),
            &[
                (Action, "So."),
                (Synopsis, synopsis),
                (SceneHeading, "INT. X"),
            ],
        );
    }
}

#[test]
fn notes() {
    check(
        "[[a note]]\n\nX[[Or did we?]] Y",
        &[(Note, "a note"), (Action, "X[[Or did we?]] Y")],
    );
    check(
        "  [[a]]  \nINT. X\n[[b\nc]]\nBOB\nHi",
        &[
            (Note, "a"),
            (SceneHeading, "INT. X"),
            (Note, "b\nc"),
            (Character, "BOB"),
            (Dialogue, "Hi"),
        ],
    );
    check(
        "BOB [[who?]]\nHi [[a\nb]] there",
        &[(Character, "BOB [[who?]]"), (Dialogue, "Hi [[a\nb]] there")],
    );
    check("INT. X [[check]]", &[(SceneHeading, "INT. X [[check]]")]);
    check("[[x]]INT. X", &[(SceneHeading, "[[x]]INT. X")]);
    check("[[x]] .X", &[(SceneHeading, "[[x]] X")]);
    check("[[x]]# [[y]]X", &[(Section(1), "[[x]][[y]]X")]);
    check("CUT TO:[[x]]", &[(Transition, "CUT TO:[[x]]")]);
    check("[[a\n  \nb]]", &[(Note, "a\n  \nb")]);
    // A blank line ends a note that is not closed yet. What stands there is text.
    check("[[a\n\nb]]", &[(Action, "[[a"), (Action, "b]]")]);
    check("[[a\n \nb]]", &[(Action, "[[a"), (Action, "b]]")]);
    check("A [[ b\nc", &[(Action, "A [[ b\nc")]);
    check("[[", &[(Action, "[[")]);
    // Such a mark means nothing to the paragraphs after it.
    check(
        "A [[ b.\n\nSo it\nends ]] here.\n\n/* c\n\nSo\n] it",
        &[
            (Action, "A [[ b."),
            (Action, "So it\nends ]] here."),
            (Action, "/* c"),
            (Action, "So\n] it"),
        ],
    );
    check("[[]]", &[(Note, "")]);
    // They are not nested, and several on one line are action.
    check("[[a [[b]] c]]", &[(Action, "[[a [[b]] c]]")]);
    check("[[a]] [[b]]", &[(Action, "[[a]] [[b]]")]);
    check("[[a /* b]]", &[(Note, "a /* b")]);
    check("[[a /* b]] c */", &[(Action, "[[a /* b]] c */")]);
    check(
        "So.\n[[a]]\nBOB\nHi.\n[[b]]\nHo.",
        &[
            (Action, "So."),
            (Note, "a"),
            (Character, "BOB"),
            (Dialogue, "Hi."),
            (Note, "b"),
            (Dialogue, "Ho."),
        ],
    );
    check(
        "[[COLOR RED]]\n\nA.",
        &[(Note, "COLOR RED"), (Action, "A.")],
    );
}

#[test]
fn cut_text() {
    check("A /* b */ c", &[(Action, "A /* b */ c")]);
    check(
        "/*\nINT. X\n\nBOB\nHi * you.\n*/",
        &[(CutText, "\nINT. X\n\nBOB\nHi * you.\n")],
    );
    check(
        "BOB\nHi /* there.\n\nANNA\nHo */ you.\n\nA.",
        &[
            (Character, "BOB"),
            (Dialogue, "Hi /* there.\n\nANNA\nHo */ you."),
            (Action, "A."),
        ],
    );
    check(
        "A.\n\n/* never closed\n\nBOB\nHi.",
        &[
            (Action, "A."),
            (Action, "/* never closed"),
            (Character, "BOB"),
            (Dialogue, "Hi."),
        ],
    );
    check("/**/", &[(CutText, "")]);
    check("/*/ x */", &[(CutText, "/ x ")]);
    check("/***/", &[(CutText, "*")]);
    check("/* [[ */ ]]", &[(Action, "/* [[ */ ]]")]);
    check("/* a /* b */", &[(CutText, " a /* b ")]);
    check("*/ a", &[(Action, "*/ a")]);
    check(
        "BOB\n/* a\n\nb */\nHi.",
        &[(Character, "BOB"), (CutText, " a\n\nb "), (Dialogue, "Hi.")],
    );
    check("[[ a\n\n/* x */", &[(Action, "[[ a"), (CutText, " x ")]);
}

#[test]
fn sections_and_synopses() {
    check(
        "So.\n# Act\n## Scene\n###x\n= One.\n=Two.\nSo it goes.\n#",
        &[
            (Action, "So."),
            (Section(1), "Act"),
            (Section(2), "Scene"),
            (Section(3), "x"),
            (Synopsis, "One."),
            (Synopsis, "Two."),
            (Action, "So it goes."),
            (Section(1), ""),
        ],
    );
    check(
        "INT. X\n= Why.\nBOB\nHi",
        &[
            (SceneHeading, "INT. X"),
            (Synopsis, "Why."),
            (Character, "BOB"),
            (Dialogue, "Hi"),
        ],
    );
    check("==", &[(Synopsis, "=")]);
    check("= ===", &[(Synopsis, "===")]);
    check("# #1", &[(Section(1), "#1")]);
    // No depth is lost, not even one deeper than a number can say.
    let deep = "#".repeat(300);
    check(
        &format!("{deep} x"),
        &[(Section(255), &format!("{} x", "#".repeat(45)))],
    );
}

// Title pages.

/// The fields that the keys of a title page make. One that comes twice is one field.
fn as_fields(entries: &[(String, Vec<String>)]) -> Vec<Field> {
    let mut found: Vec<(String, Vec<String>)> = vec![];
    for (key, values) in entries {
        match found
            .iter_mut()
            .find(|(name, _)| key.eq_ignore_ascii_case(name))
        {
            Some((_, own)) => own.extend(values.clone()),
            None => found.push((key.clone(), values.clone())),
        }
    }
    let fields = found.into_iter().map(|(name, values)| Field {
        name,
        text: values.join("\n"),
    });
    fields.collect()
}

#[track_caller]
fn title(file: &str, entries: &[(&str, &[&str])], paras: &[(ParaKind, &str)]) {
    let opened = open(file);
    let entry = |(key, values): &(&str, &[&str])| {
        let values = values.iter().map(|value| (*value).to_owned());
        ((*key).to_owned(), values.collect::<Vec<_>>())
    };
    let entries: Vec<_> = entries.iter().map(entry).collect();
    assert_eq!(opened.fields.as_slice(), as_fields(&entries));
    check(file, paras);
}

#[test]
fn a_title_page_starts_with_a_known_key() {
    for key in [
        "Title",
        "Credit",
        "Author",
        "Authors",
        "Source",
        "Draft",
        "Draft date",
        "Date",
        "Contact",
        "Copyright",
        "Notes",
        "Revision",
        "Format",
        "Fmt",
        "Issue",
        "TITLE",
        "draft DATE",
    ] {
        title(
            &format!("{key}: x\n\nA."),
            &[(key, &["x"])],
            &[(Action, "A.")],
        );
    }
    for line in [
        "FADE IN:",
        "PANEL 1: Wide on the harbour.",
        "He said: no.",
        "Title",
        ":x",
        "CAST: x",
    ] {
        title(
            &format!("{line}\n\nA."),
            &[],
            &[(Action, line), (Action, "A.")],
        );
    }
    // Not in the first column, not at the top.
    title(" Title: x\n", &[], &[(Action, " Title: x")]);
    title(
        "A.\n\nTitle: x\n",
        &[],
        &[(Action, "A."), (Action, "Title: x")],
    );
    title(
        "[[x]]\nTitle: x\n",
        &[],
        &[(Note, "x"), (Action, "Title: x")],
    );
}

#[test]
fn the_key_of_a_title_page_is_judged_by_what_can_be_seen_of_it() {
    for (line, key) in [
        ("Ti\u{200b}tle: x", "Title"),
        ("\u{202a}Title\u{202c}: x", "Title"),
        ("Draft\u{2028}date: x", "Draft date"),
        ("Title : x", "Title"),
    ] {
        title(
            &format!("{line}\n\nA."),
            &[(key, &["x"])],
            &[(Action, "A.")],
        );
    }
    // A colon with nothing in front of it is no key.
    title(
        "Title: x\n: y\n\nA.",
        &[("Title", &["x", ": y"])],
        &[(Action, "A.")],
    );
}

#[test]
fn a_title_page_ends_at_the_first_blank_line() {
    title(
        "\n \nTitle:\n\t_**BIG**_\n    FISH\nContact: Me\n   Phone: 5\nHome\nOdd Key: a: b\nFADE IN:\n\nBOB\nHi.",
        &[
            ("Title", &["_**BIG**_", "FISH"]),
            ("Contact", &["Me", "Phone: 5", "Home"]),
            ("Odd Key", &["a: b"]),
            ("FADE IN", &[]),
        ],
        &[(Character, "BOB"), (Dialogue, "Hi.")],
    );
    title("Date: x", &[("Date", &["x"])], &[]);
    title("Date: x\n\n\n", &[("Date", &["x"])], &[]);
    title("Date: x\n   \nA.", &[("Date", &["x"])], &[(Action, "A.")]);
    // A mark in it does not reach into the script.
    title(
        "Notes: /* x\n\nA. */\n\n[[b]]",
        &[("Notes", &["/* x"])],
        &[(Action, "A. */"), (Note, "b")],
    );
    title(
        "Notes: [[ x\n  \nA. ]]",
        &[("Notes", &["[[ x"])],
        &[(Action, "A. ]]")],
    );
    title(
        "\r\n\u{feff}Title: x\r\n\ty\r\n\r\nA.",
        &[("Title", &["x", "y"])],
        &[(Action, "A.")],
    );
}

// Whole files.

#[test]
fn line_endings_and_byte_order_marks() {
    let file = "Title: x\n\nINT. X\n\nSo.\nB.\n\nBOB\nHi [[a\nb]].\n  \nHo.\n\n\nA.";
    let wanted = opens(file);
    assert_eq!(wanted.len(), 6);
    for ending in ["\r\n", "\r", "\n"] {
        for start in ["", "\u{feff}"] {
            for end in ["", ending, "\n", "\r\n \r\t\n"] {
                let file = format!("{start}{}{end}", file.replace('\n', ending));
                assert_eq!(opens(&file), wanted, "in {file:?}");
            }
        }
    }
    check("\u{feff}INT. X\n", &[(SceneHeading, "INT. X")]);
    check("\u{feff}", &[]);
}

#[test]
fn blank_lines() {
    // At both ends they are not shown, and neither is one before a heading.
    check("", &[]);
    check("\n", &[]);
    check(" \n\t\n    ", &[]);
    check("\n\n\nA.\n\n\n", &[(Action, "A.")]);
    check(
        "A.\n\n\nINT. X\n\n\n.Y\n\n\n\nINT. Z",
        &[
            (Action, "A."),
            (SceneHeading, "INT. X"),
            (SceneHeading, "Y"),
            (Action, ""),
            (SceneHeading, "INT. Z"),
        ],
    );
    check(
        "BOB\nHi.\n\n  \n\t\nA.",
        &[
            (Character, "BOB"),
            (Dialogue, "Hi."),
            (Action, ""),
            (Action, ""),
            (Action, "A."),
        ],
    );
    // Outside a speech, spaces hold nothing.
    check("A.\n   \nB.", &[(Action, "A."), (Action, "B.")]);
    check(
        "\u{3000}\n\n\u{a0}",
        &[(Action, "\u{3000}"), (Action, "\u{a0}")],
    );
}

#[test]
fn characters_that_the_document_cannot_hold() {
    check(
        "IN\0T. X\n\n\u{200b}BOB\nHi \u{202e}there\u{2028}you",
        &[
            (SceneHeading, "INT. X"),
            (Character, "BOB"),
            (Dialogue, "Hi there\nyou"),
        ],
    );
    check(
        "The rain.\n\u{c}\nThe sea.\n\u{1a}",
        &[(Action, "The rain."), (Action, "The sea.")],
    );
    check(
        "One\u{c}two\u{b}three\u{85}four\u{2029}five and more",
        &[(Action, "Onetwo\nthree\nfour\nfive and more")],
    );
    check("\u{2060}# \u{200b} Act", &[(Section(1), "Act")]);
    check("==\u{200b}= ", &[(PageBreak, "")]);
    // A mark with something between its two characters is not one, in any program.
    check("a [\u{2060}[b]] c", &[(Action, "a [[b]] c")]);
    check("a /\u{2060}* b */ c", &[(Action, "a /* b */ c")]);
}

#[test]
fn the_hidden_block_of_beat_stays_at_the_end() {
    let block = "/* If you're seeing this, you can remove the following stuff - \nBEAT: {\"a\":\"]]\"} END_BEAT */";
    for space in ["\n\n", "\n", "\n\n\n"] {
        check(&format!("A.{space}{block}\n\n"), &[(Action, "A.")]);
        check(
            &format!("BOB\nHi.{space}{block}"),
            &[(Character, "BOB"), (Dialogue, "Hi.")],
        );
    }
    check(block, &[]);
    check(&format!("Title: x\n\n{block}"), &[]);
    // Several of them in a row, as two programs or two copies leave them.
    let second = "/**BEAT:END_BEAT*/";
    let rows = format!("A.\n\n{block}\n{second}\n\n\n{block}\n");
    check(&rows, &[(Action, "A.")]);
    // Anywhere else, or with other words in it, it is what it looks like.
    let inside = &block[2..block.len() - 2];
    check(
        &format!("{block}\n\nA."),
        &[(CutText, inside), (Action, "A.")],
    );
    check(
        "A.\n\n/* The end. */",
        &[(Action, "A."), (CutText, " The end. ")],
    );
    check(
        "A.\n\n/* BOB\n\nBEAT: x END_BEAT */",
        &[(Action, "A."), (CutText, " BOB\n\nBEAT: x END_BEAT ")],
    );
    check(
        "A.\n\n/* BEAT: x END_BEAT and more */",
        &[(Action, "A."), (CutText, " BEAT: x END_BEAT and more ")],
    );
    check(&format!("A. {block}"), &[(Action, &format!("A. {block}"))]);
}

#[test]
fn cut_text_with_other_words_beside_the_settings_of_beat_is_shown() {
    let sentence = "If you're seeing this, you can remove the following stuff -";
    for shown in [
        "BEAT: {} END_BEAT Call her.",
        "If you're seeing this, call her. BEAT: {} END_BEAT",
        "BEAT: {}",
        "BEAT\u{2060}: {} END_BEAT",
        "\u{200b}BEAT: {} END_BEAT",
    ] {
        let text = shown.replace(['\u{2060}', '\u{200b}'], "");
        check(
            &format!("A.\n\n/*{shown}*/"),
            &[(Action, "A."), (CutText, &text)],
        );
    }
    // Stars and blank space are no words.
    for hidden in [
        "BEAT:END_BEAT".to_owned(),
        // Beat reads them up to the last of these words.
        "BEAT: {\"a\": \"END_BEAT\"} END_BEAT".to_owned(),
        "* * BEAT: {} END_BEAT **".to_owned(),
        format!("** {sentence}\n*BEAT: {{}}\nEND_BEAT\n"),
        format!("{} BEAT: {{}} END_BEAT", sentence.replace('\'', "’")),
    ] {
        check(&format!("A.\n\n/*{hidden}*/"), &[(Action, "A.")]);
    }
    // What is blank behind them belongs to the end of the file, even where it would hold a speech.
    check(
        "BOB\nHi.\n/*BEAT:{}END_BEAT*/\n  \n",
        &[(Character, "BOB"), (Dialogue, "Hi.")],
    );
}

// Refusals.

#[test]
fn what_is_not_utf_8_is_refused_with_its_place() {
    let refusal = |file: &[u8]| read(file).unwrap_err();
    let not_utf8 = |at, line, looks_like| Unreadable::NotUtf8 {
        at,
        line,
        looks_like,
    };
    assert_eq!(
        refusal(b"INT. A\r\n\r\nCaf\xe9.\r\n"),
        not_utf8(13, 3, Some(Encoding::OldWindows))
    );
    assert_eq!(
        refusal(b"\xff\xfeA\0\n\0"),
        not_utf8(0, 1, Some(Encoding::Utf16))
    );
    assert_eq!(
        refusal(b"\xfe\xff\0A\0\n"),
        not_utf8(0, 1, Some(Encoding::Utf16))
    );
    assert_eq!(refusal(b"abc\xc3\x28 \x01 defghi"), not_utf8(3, 1, None));
    assert_eq!(
        refusal(b"ends in the middle \xf0\x9f"),
        not_utf8(19, 1, Some(Encoding::OldWindows))
    );
    for error in [
        refusal(b"Caf\xe9"),
        refusal(b"\xff\xfeA\0"),
        Unreadable::NotText,
    ] {
        let words = error.to_string();
        assert!(words.ends_with('.') && words.len() > 30, "{words:?}");
    }
    assert!(refusal(b"\n\nCaf\xe9").to_string().contains("line 3"));
    assert!(refusal(b"Caf\xe9").to_string().contains("Windows"));
    assert!(refusal(b"\xff\xfeA\0").to_string().contains("UTF-16"));
}

#[test]
fn a_file_full_of_control_characters_is_not_text() {
    let utf16: Vec<u8> = "INT. X\n\nHi.".bytes().flat_map(|byte| [byte, 0]).collect();
    assert_eq!(read(&utf16).unwrap_err(), Unreadable::NotText);
    assert_eq!(read(b"123456789\0").unwrap().paras.len(), 1);
    assert_eq!(read(b"12345678\0").unwrap_err(), Unreadable::NotText);
    assert_eq!(read(b"\n\t\r\n\t\t").unwrap().paras.len(), 0);
}

/// What is said about a file that comes from the disk in pieces of some size, and how many of them had to be read.
fn looked_at(file: &[u8], size: usize) -> (Result<(), Unreadable>, usize) {
    let mut look = Look::default();
    for (n, piece) in file.chunks(size).enumerate() {
        if let Err(error) = look.take(piece) {
            return (Err(error), n + 1);
        }
    }
    (look.end(), file.len().div_ceil(size))
}

#[test]
fn a_file_is_judged_the_same_in_pieces_and_whole() {
    let utf16 =
        |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
    let files = [
        "INT. A\r\n\r\nÉtoile 🎬 Ende.\r\r\n\n".as_bytes().to_vec(),
        b"INT. A\r\n\r\nCaf\xe9.\r\n".to_vec(),
        b"ends in the middle \xf0\x9f".to_vec(),
        b"one\rtwo\r\nthree \xf0\x9f\x8e \n".to_vec(),
        utf16("INT. X\n\nHi."),
        utf16("INT. É\n\nHi."),
        b"abc\xc3\x28 \x01 defghi".to_vec(),
        b"12345678\0".to_vec(),
        vec![],
    ];
    for file in files {
        for size in 1..=file.len().max(1) {
            let whole = read(&file).map(drop);
            match (looked_at(&file, size).0, whole) {
                // What an old file is written in is guessed from what was read of it.
                (
                    Err(Unreadable::NotUtf8 { at, line, .. }),
                    Err(Unreadable::NotUtf8 {
                        at: also,
                        line: same,
                        ..
                    }),
                ) => assert_eq!((at, line), (also, same), "{file:?} by {size}"),
                (looked, whole) => assert_eq!(looked, whole, "{file:?} by {size}"),
            }
        }
    }
}

/// What is no text is refused at its beginning, however long it is, and a text of the same length is not.
#[test]
fn a_film_is_refused_at_once_and_a_long_text_is_read() {
    const PIECE: usize = 1 << 20;
    let mut film = b"\0\0\0\x20ftypisom\0\0\x02\0isomiso2mp41".to_vec();
    film.extend((0..64 * PIECE).map(|n| (n * 31 % 251) as u8));
    assert!(matches!(
        looked_at(&film, PIECE),
        (Err(Unreadable::NotUtf8 { .. }), 1)
    ));
    let (said, pieces) = looked_at(&vec![0; 64 * PIECE], PIECE);
    assert_eq!((said, pieces), (Err(Unreadable::NotText), 16));

    let line = "The lamp turns, étoile.\n\n";
    let text = line.repeat(40 * PIECE / line.len());
    let read = read(text.as_bytes()).unwrap();
    assert_eq!(read.paras.len(), 40 * PIECE / line.len());
    assert_eq!(read.paras.last().unwrap().text, line.trim());
}

#[test]
fn what_surrounds_the_script_can_be_had() {
    let frame = |file: &str| read(file.as_bytes()).unwrap().source.frame();
    let top = "\u{feff}Title: Salt\r\n\r\n";
    let end = "\r\n\r\n/* If you're seeing this, you can remove the following stuff - BEAT:\r\n{}\r\nEND_BEAT */\r\n";
    let around = frame(&format!("{top}INT. BOAT - DAY{end}"));
    assert_eq!((&around.top[..], &around.end[..]), (top, end));
    assert_eq!(around.line_ending, "\r\n");
    let bare = frame("");
    assert_eq!((&bare.top[..], &bare.end[..]), ("", ""));
    assert_eq!(bare.line_ending, "\n");
    assert_eq!(bare, ecrit_core::fountain::Source::default().frame());
}
