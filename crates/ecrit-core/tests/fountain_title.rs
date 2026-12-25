// SPDX-License-Identifier: GPL-3.0-or-later
//! The title page as fields. What nobody touched keeps its bytes, and what was edited reads back the same.
mod common;
mod fountain;

use common::{DRAFT, NAMES, Op, Random, Writer, fields, para};
use ecrit_core::ParaKind::Action;
use ecrit_core::fountain::{Source, read, write};
use ecrit_core::{
    Command, Document, Field, FieldChange, Fields, Paragraph, Place, Selection, Session, Spot,
};
use fountain::*;

fn set(name: &str, text: &str) -> (String, FieldChange) {
    (name.to_owned(), FieldChange::Set(text.to_owned()))
}

fn add(name: &str, text: &str, after: Option<&str>) -> (String, FieldChange) {
    let change = FieldChange::Add {
        text: text.to_owned(),
        after: after.map(str::to_owned),
    };
    (name.to_owned(), change)
}

fn remove(name: &str) -> (String, FieldChange) {
    (name.to_owned(), FieldChange::Remove)
}

fn start(session: &Session) -> Spot {
    let first = &session.document().paragraphs()[0];
    Selection::cursor(Place {
        para: first.id,
        at: 0,
    })
    .within(DRAFT)
}

/// Opens a file, changes its fields and compares the file that is saved. It has to read back as the same
/// fields, and once everything is undone it is the file that was opened.
#[track_caller]
fn check(file: &str, changes: &[(String, FieldChange)], expected: &str) {
    let opened = open(file);
    let mut session = Session::of(opened.draft(DRAFT));
    for (name, change) in changes {
        let at = start(&session);
        session
            .set_field(at, DRAFT, name, change.clone(), 0)
            .unwrap();
    }
    let saved = assert_written(&session.snapshot(), &opened.source);
    let saved_file = String::from_utf8(saved.file).unwrap();
    assert_eq!(saved_file, expected);
    while session.undo(0).is_ok() {}
    // Whatever was saved in between.
    for source in [&opened.source, &saved.source] {
        let undone = write(&session.snapshot(), source);
        assert_same_bytes(&undone.file, file.as_bytes());
    }
}

/// The fields of a file, which has no script.
#[track_caller]
fn reads(file: &str, expected: &[(&str, &str)]) {
    let opened = open(file);
    assert_eq!(opened.fields, fields(expected), "{file:?}");
    assert_eq!(opened.paras, [], "{file:?}");
}

const SALT: &str =
    "TITLE :  Salt  \n   and Water\nauthor:M\n\tJ\nHome\nDraft date:\n    3 May\n\n\nINT. SEA\n";

#[test]
fn every_key_is_a_field() {
    let opened = open(SALT);
    let expected = [
        ("TITLE", "Salt\nand Water"),
        ("author", "M\nJ\nHome"),
        ("Draft date", "3 May"),
    ];
    assert_eq!(opened.fields, fields(&expected));
    assert_eq!(opened.draft(DRAFT).fields(), &opened.fields);
    assert_eq!(opened.draft(DRAFT).paragraphs().len(), 1);
    reads("Title:", &[("Title", "")]);
    reads(
        "Title:\nContact: a: b\n",
        &[("Title", ""), ("Contact", "a: b")],
    );
    reads("", &[]);
    reads("\n \n", &[]);
}

/// Fountain reads a key that comes twice as one with the lines of both.
#[test]
fn a_key_that_comes_twice_is_one_field() {
    let file = "Title: A\nAuthor: M\nTITLE: B\n  C\nauthor:\ntitle: D";
    reads(file, &[("Title", "A\nB\nC\nD"), ("Author", "M")]);
}

/// Nothing of these can stand in the text of a field.
#[test]
fn characters_that_nobody_can_see_are_left_out() {
    reads(
        "\u{200b}Title: a\u{2028}b\u{7}\u{feff}\nO\u{200b}dd\u{2029}Key:\u{202e} c",
        &[("Title", "a\nb"), ("Odd Key", "c")],
    );
}

/// The word joiner is our way to say that blank space belongs to a line. Other programs take it for a
/// letter, so for them the title page goes on there, too.
#[test]
fn a_word_joiner_holds_blank_space_in_a_title_page() {
    reads(
        "Title:\u{2060}\n    a\n    \u{2060}\n    \u{2060}  b \u{2060}  \n  \u{2060} \u{2060}\nDate: 5",
        &[("Title", "\na\n\n  b \n "), ("Date", "5")],
    );
    // Before the first key it says that this is one.
    reads("\u{2060}Shooting place: Sea", &[("Shooting place", "Sea")]);
    // A line with nothing else is blank where there is no field yet.
    reads("\u{2060}\n \u{2060} \nTitle: a", &[("Title", "a")]);
    let opened = open("Shooting place: Sea");
    assert_eq!((opened.fields.as_slice().len(), opened.paras.len()), (0, 1));
    let opened = open("Title: a\n\n\u{2060}\nb");
    assert_eq!(shape(&opened.paras), [(Action, "b".to_owned())]);
}

#[test]
fn one_field_changes_and_the_others_keep_their_bytes() {
    check(
        SALT,
        &[set("Author", "Mara")],
        "TITLE :  Salt  \n   and Water\nauthor: Mara\nDraft date:\n    3 May\n\n\nINT. SEA\n",
    );
    check(
        SALT,
        &[set("title", "Salt"), set("Draft date", "")],
        "TITLE: Salt\nauthor:M\n\tJ\nHome\nDraft date:\n\n\nINT. SEA\n",
    );
    check(
        SALT,
        &[set("draft date", "3 May\n4 May")],
        "TITLE :  Salt  \n   and Water\nauthor:M\n\tJ\nHome\nDraft date:\n    3 May\n    4 May\n\n\nINT. SEA\n",
    );
    check(
        SALT,
        &[remove("author")],
        "TITLE :  Salt  \n   and Water\nDraft date:\n    3 May\n\n\nINT. SEA\n",
    );
    check(
        SALT,
        &[add("Contact", "me", Some("author"))],
        "TITLE :  Salt  \n   and Water\nauthor:M\n\tJ\nHome\nContact: me\nDraft date:\n    3 May\n\n\nINT. SEA\n",
    );
    check(
        SALT,
        &[add("Contact", "me", Some("Draft date"))],
        "TITLE :  Salt  \n   and Water\nauthor:M\n\tJ\nHome\nDraft date:\n    3 May\nContact: me\n\n\nINT. SEA\n",
    );
    // What is moved takes its bytes along, if its text is the same.
    check(
        SALT,
        &[
            remove("TITLE"),
            add("TITLE", "Salt\nand Water", Some("author")),
        ],
        "author:M\n\tJ\nHome\nTITLE :  Salt  \n   and Water\nDraft date:\n    3 May\n\n\nINT. SEA\n",
    );
    // A change that is taken back by hand leaves no trace either.
    check(
        SALT,
        &[set("author", "x"), set("author", "M\nJ\nHome")],
        SALT,
    );
}

#[test]
fn fields_of_our_own_are_not_in_the_file() {
    check(SALT, &[add(":name", "Second", None)], SALT);
    let changes = [add(":name", "Second", None), remove("author")];
    check(
        SALT,
        &changes,
        "TITLE :  Salt  \n   and Water\nDraft date:\n    3 May\n\n\nINT. SEA\n",
    );
    check("INT. SEA", &[add(":name", "Second", None)], "INT. SEA");
}

/// The other pieces of a key that comes twice stay where they are, until its own text changes.
#[test]
fn a_key_that_comes_twice_keeps_its_places() {
    let file = "Title: A\nAuthor: M\n title: x\nTITLE:  B\nDate: 5\nTitle: C\n\nA.";
    check(
        file,
        &[set("Author", "J")],
        "Title: A\nAuthor: J\nTITLE:  B\nDate: 5\nTitle: C\n\nA.",
    );
    check(
        file,
        &[set("Date", "6"), add("Contact", "me", Some("Date"))],
        "Title: A\nAuthor: M\n title: x\nTITLE:  B\nDate: 6\nContact: me\nTitle: C\n\nA.",
    );
    check(
        file,
        &[set("Title", "D")],
        "Title: D\nAuthor: M\n title: x\nDate: 5\n\nA.",
    );
    check(
        file,
        &[remove("Title")],
        "Author: M\n title: x\nDate: 5\n\nA.",
    );
    // Moved behind the date, all of them come along.
    check(
        file,
        &[remove("Title"), add("Title", "A\nB\nC", Some("Date"))],
        "Author: M\n title: x\nDate: 5\nTitle: A\nTITLE:  B\nTitle: C\n\nA.",
    );
    // Another field moved past one of them, and none of them comes twice.
    check(
        "Title: A\nDate: 5\nTitle: B\nAuthor: M\nNotes: n\n\nA.",
        &[remove("Date"), add("Date", "5", Some("Author"))],
        "Title: A\nTitle: B\nAuthor: M\nDate: 5\nNotes: n\n\nA.",
    );
}

#[test]
fn a_last_line_without_an_ending_keeps_its_bytes() {
    let file = "Title: A\nDate:  5";
    check(file, &[set("Title", "B")], "Title: B\nDate:  5");
    check(
        file,
        &[remove("Title"), add("Title", "A", Some("Date"))],
        "Date:  5\nTitle: A\n",
    );
}

#[test]
fn a_title_page_that_starts_with_an_odd_key_is_one() {
    check(
        "Title: A\nShooting place: Sea\n\nA.",
        &[remove("Title")],
        "\u{2060}Shooting place: Sea\n\nA.",
    );
    check(
        "Title: A\n\nA.",
        &[add("Shooting place", "Sea", None)],
        "\u{2060}Shooting place: Sea\nTitle: A\n\nA.",
    );
    check(
        "\u{2060}Shooting place: Sea\nDate: 5\n\nA.",
        &[set("Date", "6")],
        "\u{2060}Shooting place: Sea\nDate: 6\n\nA.",
    );
}

#[test]
fn blank_space_in_a_field_is_kept() {
    check(
        "Title: A\n\nA.",
        &[set("Title", "\nA\n\n  B \n")],
        "Title:\n    \u{2060}\n    A\n    \u{2060}\n    \u{2060}  B \u{2060}\n    \u{2060}\n\nA.",
    );
    check(
        "Title: A\n\nA.",
        &[set("Title", " ")],
        "Title: \u{2060} \u{2060}\n\nA.",
    );
    // The last line of the title page is no blank line below it.
    check(
        "Title: A",
        &[set("Title", "A\n"), add("Date", "", Some("Title"))],
        "Title:\n    A\n    \u{2060}\nDate:\n",
    );
}

/// Whatever is in a field stays in it.
#[test]
fn nothing_in_a_field_reaches_into_the_script() {
    for text in ["/*", "[[", "a\nDate: 5", "a\n\nINT. X\n\nb", ": x", "x:"] {
        let mut session = Session::of(open("INT. SEA\n\nB. ]] */").draft(DRAFT));
        let (name, change) = add("Title", text, None);
        session
            .set_field(start(&session), DRAFT, &name, change, 0)
            .unwrap();
        assert_written(&session.snapshot(), &Source::default());
    }
}

#[test]
fn a_title_page_comes_into_a_file_that_had_none() {
    let title = [
        add("Title", "Salt", None),
        add("Author", "M\nJ", Some("Title")),
    ];
    for (file, expected) in [
        (
            "INT. SEA\n",
            "Title: Salt\nAuthor:\n    M\n    J\n\nINT. SEA\n",
        ),
        (
            "\n\nINT. SEA",
            "Title: Salt\nAuthor:\n    M\n    J\n\n\nINT. SEA",
        ),
        (
            "\u{feff}INT. SEA\r\nA.\r\n",
            "\u{feff}Title: Salt\r\nAuthor:\r\n    M\r\n    J\r\n\r\nINT. SEA\r\nA.\r\n",
        ),
        (
            "INT. SEA\rA.",
            "Title: Salt\rAuthor:\r    M\r    J\r\rINT. SEA\rA.",
        ),
        // The word joiner would make the blank line one of the title page.
        (
            "\u{2060}\nINT. SEA",
            "Title: Salt\nAuthor:\n    M\n    J\n\n\u{2060}\nINT. SEA",
        ),
        // Old Mac line endings and a Unix one do not become a single Windows one.
        (
            "\nINT. SEA\rA.\r",
            "Title: Salt\rAuthor:\r    M\r    J\r\r\nINT. SEA\rA.\r",
        ),
        ("", "Title: Salt\nAuthor:\n    M\n    J\n"),
        ("\n \n", "Title: Salt\nAuthor:\n    M\n    J\n\n \n"),
        // The settings of Beat are no part of the title page.
        (
            "/* BEAT: {} END_BEAT */",
            "Title: Salt\nAuthor:\n    M\n    J\n\n/* BEAT: {} END_BEAT */",
        ),
    ] {
        check(file, &title, expected);
    }
}

#[test]
fn a_title_page_goes_and_the_script_stays() {
    for (file, expected) in [
        ("Title: x\n\nA.", "A."),
        (
            "\u{feff}\n\nTitle: x\n  y\nTitle: z\n\n\n\nA.\n",
            "\u{feff}\n\nA.\n",
        ),
        ("Title: x", ""),
        (
            "Title: x\n\n/* BEAT: {} END_BEAT */",
            "/* BEAT: {} END_BEAT */",
        ),
        // What looks like one gets a mark now.
        ("Title: x\n\nDate: 5\n\nA.", "!Date: 5\n\nA."),
    ] {
        check(file, &[remove("Title")], expected);
    }
}

/// A script that starts in a file with nothing but a title page needs a blank line below that.
#[test]
fn a_script_starts_below_the_title_page() {
    for (file, title, expected) in [
        ("Title: x", None, "Title: x\n\nA.\n"),
        ("Title: x\r\n", None, "Title: x\r\n\r\nA.\r\n"),
        ("Title: x\n\n", None, "Title: x\n\nA.\n"),
        ("Title: x\n  ", None, "Title: x\n  \nA.\n"),
        (
            "Title:\n x\n \u{2060}\n",
            None,
            "Title:\n x\n \u{2060}\n\nA.\n",
        ),
        (
            "Title: x",
            Some("y\n"),
            "Title:\n    y\n    \u{2060}\n\nA.\n",
        ),
        ("Title: x\n\n\n", Some("y"), "Title: y\n\n\nA.\n"),
    ] {
        let opened = open(file);
        let mut session = Session::of(opened.draft(DRAFT));
        if let Some(text) = title {
            let (name, change) = set("Title", text);
            session
                .set_field(start(&session), DRAFT, &name, change, 0)
                .unwrap();
        }
        let at = start(&session).selection.cursor;
        let typed = session.replace_range(at, at, "A.", ecrit_core::Origin::Typing, 0);
        typed.unwrap();
        let saved = assert_written(&session.snapshot(), &opened.source);
        assert_eq!(String::from_utf8(saved.file).unwrap(), expected, "{file:?}");
    }
}

#[test]
fn a_new_script_has_its_title_page() {
    let title = fields(&[("Title", "Salt"), (":name", "First"), ("Author", "M")]);
    for (paras, expected) in [
        (
            vec![para(1, Action, "Title: x")],
            "Title: Salt\nAuthor: M\n\nTitle: x\n",
        ),
        (vec![], "Title: Salt\nAuthor: M\n"),
    ] {
        let document = Document::new(DRAFT, paras).with_fields(title.clone());
        let written = assert_written(&document.snapshot(), &Source::default());
        assert_eq!(String::from_utf8(written.file).unwrap(), expected);
    }
}

/// A file may be full of control characters where its words were. They are left out when too few words are
/// left, also from the title page.
#[test]
fn a_file_with_control_characters_can_be_opened_again() {
    let words = "and many more words than that ".repeat(4);
    let file = format!("Title: \u{1}\u{2}\u{3}\u{4}a\nNotes: {words}\n\nA.");
    check(&file, &[remove("Notes")], "Title: a\n\nA.");
}

/// A title page as other programs, or people, may write it.
fn random_title(random: &mut Random) -> String {
    let mut title = String::new();
    let ending = *random.pick(&["\n", "\n", "\n", "\r\n", "\r"]);
    if random.one_in(8) {
        title.push('\u{feff}');
    }
    for _ in 0..random.below(3) * random.below(2) {
        title.push_str(random.pick(&["", " ", "\u{2060}", "\t"]));
        title.push_str(ending);
    }
    for n in 0..random.below(7) {
        let key = match n {
            0 if !random.one_in(9) => *random.pick(&["Title", "title", "Contact", "Date"]),
            _ => *random.pick(&[
                "Title",
                "TITLE",
                "Author",
                "Date",
                "Odd key",
                "a\u{200b}b",
                "Contact",
            ]),
        };
        title.push_str(random.pick(&["", "", "", "\u{2060}", "\u{200b}"]));
        title.push_str(key);
        title.push_str(random.pick(&[":", ": ", " :", ":\t", ": \u{2060}"]));
        for _ in 0..random.below(4) {
            title.push_str(random.pick(&[
                "Salt", " and", "/*", "[[", "x: y", "  ", "\u{2060}", "\u{2028}", "\u{1}", "é",
            ]));
        }
        title.push_str(ending);
        for _ in 0..random.below(4) * random.below(2) {
            title.push_str(random.pick(&["  ", "\t", "    ", "", " \u{2060}"]));
            title.push_str(random.pick(&[
                "Water",
                "b: c",
                "\u{2060}",
                " \u{2060}",
                "INT. X",
                "d \u{2060} ",
            ]));
            title.push_str(ending);
        }
    }
    if random.one_in(5) {
        title.truncate(title.trim_end_matches(['\n', '\r']).len());
    } else if !random.one_in(9) {
        title.push_str(random.pick(&["", "  ", "\t"]));
        title.push_str(ending);
    }
    title
}

/// Text for a field: anything a writer can type or paste there.
fn random_text(random: &mut Random) -> String {
    let pieces = (0..random.below(5)).map(|_| {
        *random.pick(&[
            "Salt", "\n", "\n", " ", "\t", "  ", ":", "a: b", "/*", "*/", "[[", "]]", "\u{a0}",
            "漢字", "INT. X", "!",
        ])
    });
    pieces.collect()
}

#[test]
fn random_title_pages_are_all_there_and_come_back() {
    for seed in 0..20_000 {
        let random = &mut Random(seed);
        let title = random_title(random);
        let script = match random.below(4) {
            0 => String::new(),
            1 => "INT. SEA\n\nA.\n".to_owned(),
            _ => random_file(random, 8),
        };
        let file = title + &script;
        if read(file.as_bytes()).is_ok() {
            open(&file);
        }
    }
}

/// Edits fields and the script, saves and opens again, and undoes it all in the end.
#[test]
fn a_title_page_that_was_edited_reads_back_the_same() {
    let mut edited = 0;
    let mut kept = 0;
    for seed in 0..6_000 {
        let random = &mut Random(seed);
        let file = random_title(random) + &random_file(random, 8);
        if read(file.as_bytes()).is_err() {
            continue;
        }
        let opened = open(&file);
        let mut writer = Writer::of(Session::of(opened.draft(DRAFT)));
        for _ in 0..random.below(8) {
            if random.one_in(4) {
                let _ = writer.anything(random);
                continue;
            }
            let op = Op::random(random);
            let command = op.field_command(DRAFT, writer.session.document().fields());
            let Command::SetField { name, change, .. } = command else {
                unreachable!("a field command");
            };
            let change = match change {
                FieldChange::Set(_) => FieldChange::Set(random_text(random)),
                FieldChange::Add { after, .. } => FieldChange::Add {
                    text: random_text(random),
                    after,
                },
                FieldChange::Remove => FieldChange::Remove,
            };
            edited += usize::from(writer.sets_field(&name, change).is_ok());
            let snapshot = writer.session.snapshot();
            let saved = assert_written(&snapshot, &opened.source).file;
            let saved = String::from_utf8(saved).unwrap();
            // Every field that is still what it was in the file has its bytes there.
            for field in snapshot.fields().as_slice() {
                if opened.fields.as_slice().contains(field) && !saved.contains('\u{1}') {
                    for piece in pieces(&file, &field.name) {
                        let piece = piece.replace('\u{1}', "");
                        assert!(saved.contains(&piece), "{piece:?} of {file:?} in {saved:?}");
                        kept += 1;
                    }
                }
            }
        }
        while writer.undo().is_ok() {}
        let undone = write(&writer.session.snapshot(), &opened.source);
        assert_same_bytes(&undone.file, file.as_bytes());
    }
    assert!(
        edited > 8_000 && kept > 8_000,
        "{edited} edits, {kept} kept"
    );
}

/// What a key has in a file, from its own line to the last one below it, without the last line ending.
fn pieces(file: &str, name: &str) -> Vec<String> {
    let file = file.strip_prefix('\u{feff}').unwrap_or(file);
    let mut found: Vec<String> = vec![];
    let mut is_in = false;
    let mut has_begun = false;
    let mut rest = file;
    while !rest.is_empty() {
        let end = rest.find(['\n', '\r']).unwrap_or(rest.len());
        let line = &rest[..end];
        let ending = if rest[end..].starts_with("\r\n") {
            2
        } else {
            1.min(rest.len() - end)
        };
        match title_line(line, has_begun) {
            TitleLine::Blank if has_begun => break,
            TitleLine::Blank => {}
            TitleLine::Key(key, _) => {
                has_begun = true;
                is_in = key.eq_ignore_ascii_case(name);
                if is_in {
                    found.push(line.to_owned());
                }
            }
            TitleLine::Value(_) if is_in => {
                let last = found.last_mut().unwrap();
                let from = last.len();
                last.insert_str(from, line);
                // The line ending between them is part of it, too.
                last.insert_str(from, &rest_before(file, rest));
            }
            TitleLine::Value(_) => {}
        }
        rest = &rest[end + ending..];
    }
    found
}

/// The line ending that stands before `rest` in the file.
fn rest_before(file: &str, rest: &str) -> String {
    let before = &file[..file.len() - rest.len()];
    let start = before.trim_end_matches(['\n', '\r']).len();
    let ending = &before[start..];
    if ending.ends_with("\r\n") {
        "\r\n"
    } else {
        &ending[ending.len() - 1..]
    }
    .to_owned()
}

/// Every field that a document can have can be on a title page.
#[test]
fn any_field_can_be_written() {
    for seed in 0..5_000 {
        let random = &mut Random(seed);
        let mut wanted: Vec<Field> = vec![];
        for _ in 0..random.below(6) {
            let name = match random.below(4) {
                0 => [
                    "!", ".", "#x", "[[a]]", "/*", "\u{a0}", "INT. X", "a  b", "😀",
                ][random.below(9)],
                _ => NAMES[random.below(NAMES.len())],
            };
            let field = Field {
                name: name.to_owned(),
                text: random_text(random),
            };
            if Fields::new([wanted.clone(), vec![field.clone()]].concat()).is_ok() {
                wanted.push(field);
            }
        }
        let paras: Vec<Paragraph> = if random.one_in(3) {
            vec![]
        } else {
            let text = *random.pick(&["Title: x", "A.", " ", "", "[[", "x: y"]);
            vec![para(1, *random.pick(&ALL_KINDS), text)]
        };
        let document = Document::new(DRAFT, paras).with_fields(Fields::new(wanted).unwrap());
        assert_written(&document.snapshot(), &Source::default());
    }
}
