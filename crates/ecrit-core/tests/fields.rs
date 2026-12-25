// SPDX-License-Identifier: GPL-3.0-or-later
//! Fields of a draft: the title page, and what else is known about it.
mod common;

use common::*;
use ecrit_core::ParaKind::Action;
use ecrit_core::{
    Command, Document, Field, FieldChange, Fields, Notice, Origin, Refusal, Selection, Session,
};

const TITLE: &[(&str, &str)] = &[
    ("Title", "Salt"),
    ("Author", "Mara\nJonas"),
    ("Draft date", "3 May"),
];

fn small() -> Document {
    Document::new(DRAFT, small_script()).with_fields(fields(TITLE))
}

fn set_field(name: &str, change: FieldChange) -> Command {
    Command::SetField {
        part: DRAFT,
        name: name.to_owned(),
        change,
    }
}

fn set(name: &str, text: &str) -> Command {
    set_field(name, FieldChange::Set(text.to_owned()))
}

fn add(name: &str, text: &str, after: Option<&str>) -> Command {
    let change = FieldChange::Add {
        text: text.to_owned(),
        after: after.map(str::to_owned),
    };
    set_field(name, change)
}

fn remove(name: &str) -> Command {
    set_field(name, FieldChange::Remove)
}

/// Applies `command` and checks everything a command promises, as for paragraphs.
#[track_caller]
fn check(command: Command, expected: &[(&str, &str)], reverse: Command) {
    let mut document = small();
    let mut mirror = Mirror(small_script(), document.fields().as_slice().to_vec());
    let (told, back) = document.apply(&command).unwrap();
    assert_eq!(document.fields(), &fields(expected));
    assert_eq!(plain(document.paragraphs()), small_script());
    assert_eq!(document.version(), 1);
    assert_eq!(told.len(), 1);
    assert_eq!(back, [reverse]);
    mirror.follow(&told);
    assert_eq!(mirror.1, document.fields().as_slice());

    let (told, forward) = document.apply_all(&back).unwrap();
    assert_eq!(document, small());
    assert_eq!(forward, [command]);
    mirror.follow(&told);
    assert_eq!(mirror.1, small().fields().as_slice());
}

#[track_caller]
fn refuse(command: Command, expected: Refusal) {
    let mut document = small();
    assert_eq!(document.apply(&command), Err(expected), "{command:?}");
    assert_eq!(document, small());
    assert_eq!(document.version(), 0);
}

#[test]
fn a_field_gets_another_text() {
    let changed = [
        ("Title", "Salt\nand\n\nWater"),
        ("Author", "Mara\nJonas"),
        ("Draft date", "3 May"),
    ];
    check(
        set("Title", "Salt\nand\n\nWater"),
        &changed,
        set("Title", "Salt"),
    );
    let emptied = [("Title", "Salt"), ("Author", ""), ("Draft date", "3 May")];
    check(set("Author", ""), &emptied, set("Author", "Mara\nJonas"));
}

#[test]
fn a_new_field_stands_where_it_was_asked_for() {
    let with_credit = [
        ("Title", "Salt"),
        ("Credit", "written by"),
        ("Author", "Mara\nJonas"),
        ("Draft date", "3 May"),
    ];
    check(
        add("Credit", "written by", Some("Title")),
        &with_credit,
        remove("Credit"),
    );
    let first = [&[(":name", "Second try")], TITLE].concat();
    check(add(":name", "Second try", None), &first, remove(":name"));
    let last = [TITLE, &[("Contact", "")]].concat();
    check(
        add("Contact", "", Some("Draft date")),
        &last,
        remove("Contact"),
    );
}

#[test]
fn a_removed_field_comes_back_to_its_place() {
    let left = [("Title", "Salt"), ("Draft date", "3 May")];
    check(
        remove("Author"),
        &left,
        add("Author", "Mara\nJonas", Some("Title")),
    );
    check(remove("Title"), &TITLE[1..], add("Title", "Salt", None));
}

#[test]
fn what_cannot_be_done_to_fields_is_refused() {
    refuse(set("Contact", "x"), Refusal::UnknownField);
    refuse(remove("Contact"), Refusal::UnknownField);
    refuse(add("Contact", "x", Some("Source")), Refusal::UnknownField);
    // It is not there before itself.
    refuse(add("Contact", "x", Some("Contact")), Refusal::UnknownField);
    refuse(add("Author", "x", None), Refusal::DuplicateField);
    refuse(set("Title", "Salt"), Refusal::Nothing);
    for text in ["a\u{2028}b", "a\rb", "\0", "\u{feff}a", "\u{2060}"] {
        refuse(set("Title", text), Refusal::BadText);
        refuse(add("Contact", text, None), Refusal::BadText);
    }
}

#[test]
fn a_field_that_was_removed_is_no_neighbor_any_more() {
    let mut document = small();
    let group = [remove("Author"), add("Contact", "x", Some("Author"))];
    assert_eq!(document.apply_all(&group), Err(Refusal::UnknownField));
    assert_eq!((&document, document.version()), (&small(), 0));
    let group = [add("Contact", "x", Some("Author")), remove("Author")];
    document.apply_all(&group).unwrap();
    let left = [("Title", "Salt"), ("Contact", "x"), ("Draft date", "3 May")];
    assert_eq!(document.fields(), &fields(&left));
}

#[test]
fn a_name_is_one_line_that_a_title_page_can_have_as_a_key() {
    let bad = [
        "",
        ":",
        "::",
        "::name",
        "Title:",
        "Draft: date",
        "a\nb",
        " Title",
        "Title ",
        "\tTitle",
        ": name",
        "a\u{2028}b",
        "Ti\0tle",
        "\u{feff}Title",
        "Title\u{2060}",
    ];
    for name in bad {
        refuse(add(name, "x", None), Refusal::BadName);
        let made = Fields::new(vec![field(name, "x")]);
        assert_eq!(made, Err(Refusal::BadName), "{name:?}");
    }
    for name in ["a", "Draft  date", "Título", "漢字", "INT. HOUSE", ":name"] {
        let mut document = small();
        document.apply(&add(name, "x", None)).unwrap();
        assert_eq!(document.fields().get(name), Some("x"));
    }
}

#[test]
fn capitals_do_not_make_another_field() {
    refuse(add("TITLE", "x", None), Refusal::DuplicateField);
    let twice = vec![field("Title", "a"), field("title", "b")];
    assert_eq!(Fields::new(twice), Err(Refusal::DuplicateField));

    let mut document = small();
    let (told, back) = document.apply(&set("tITLE", "Water")).unwrap();
    assert_eq!(document.fields().get("title"), Some("Water"));
    // The key stays as the writer spelled it.
    assert_eq!(document.fields().as_slice()[0], field("Title", "Water"));
    let change = FieldChange::Set("Water".to_owned());
    let name = "Title".to_owned();
    assert_eq!(told, [Notice::FieldSet { name, change }]);
    assert_eq!(back, [set("Title", "Salt")]);
    let after = add("Contact", "x", Some("title"));
    let (told, _) = document.apply(&after).unwrap();
    assert_eq!(document.fields().as_slice()[1], field("Contact", "x"));
    // Whoever follows the notices looks for the neighbor by the name it has.
    let change = FieldChange::Add {
        text: "x".to_owned(),
        after: Some("Title".to_owned()),
    };
    let name = "Contact".to_owned();
    assert_eq!(told, [Notice::FieldSet { name, change }]);
}

#[test]
fn fields_that_no_part_can_have_are_refused_whole() {
    let bad = Fields::new(vec![field("Title", "a"), field("Author", "b\r")]);
    assert_eq!(bad, Err(Refusal::BadText));
    assert_eq!(Fields::new(vec![]).unwrap(), Fields::default());
}

#[test]
fn a_snapshot_has_the_fields_of_its_moment() {
    let mut document = small();
    let before = document.snapshot();
    let mut following = document.snapshot();
    let (told, _) = document.apply(&set("Title", "Water")).unwrap();
    following.follow(&document, &told);
    let after = document.snapshot();
    assert_eq!(before.fields().get("Title"), Some("Salt"));
    assert_eq!(before.version(), 0);
    assert_eq!(after.fields().get("Title"), Some("Water"));
    assert_eq!(following, after);
    assert_eq!(Document::from_snapshot(&before), small());
    assert_eq!(Document::from_snapshot(&after), document);

    // Several at a time, about fields and paragraphs.
    let typed = Command::InsertText {
        part: DRAFT,
        at: place(4, 5),
        text: " More.".to_owned(),
    };
    let (told, _) = document.apply_all(&[remove("Author"), typed]).unwrap();
    following.follow(&document, &told);
    assert_eq!(following, document.snapshot());
}

#[test]
fn fields_make_two_documents_different() {
    assert_ne!(small(), Document::new(DRAFT, small_script()));
    let plan = Document::new_plan(DRAFT, small_script()).with_fields(fields(TITLE));
    assert_ne!(small(), plan);
}

fn session() -> Session {
    Session::of(small())
}

fn sets(session: &mut Session, name: &str, change: FieldChange) {
    let now = 10_000 * session.version();
    let outcome = session.set_field(cursor(4, 2), name, change, now);
    assert_eq!(outcome.unwrap().selection, cursor(4, 2));
}

#[test]
fn a_session_changes_fields_and_takes_that_back() {
    let mut session = session();
    let at = Selection::cursor(place(4, 5));
    session
        .replace_range(at.anchor, at.cursor, " More.", Origin::Typing, 0)
        .unwrap();
    sets(
        &mut session,
        "Title",
        FieldChange::Set("Salt\r\nand\u{b}Water\0".to_owned()),
    );
    assert_eq!(
        session.document().fields().get("Title"),
        Some("Salt\nand\nWater")
    );
    sets(&mut session, "Author", FieldChange::Remove);
    let labels = session.labels();
    assert_eq!(labels.undo, Some("Change Title Page"));

    let done = session.snapshot();
    for undone in ["Change Title Page", "Change Title Page", "Typing"] {
        let outcome = session.undo(60_000).unwrap();
        assert_eq!(outcome.label.as_deref(), Some(undone));
    }
    assert_eq!(session.document(), &small());
    for _ in 0..3 {
        session.redo(60_000).unwrap();
    }
    assert_eq!(session.document(), &Document::from_snapshot(&done));
    assert_eq!(session.redo(60_000), Err(Refusal::Nothing));
}

#[test]
fn changing_a_field_ends_the_typing_before_it() {
    let mut session = session();
    let mut at = place(4, 5);
    for (n, letter) in ["a", "b"].into_iter().enumerate() {
        session
            .replace_range(at, at, letter, Origin::Typing, 100 * n as u64)
            .unwrap();
        at.at += 1;
        sets(
            &mut session,
            "Title",
            FieldChange::Set(format!("Salt {letter}")),
        );
    }
    assert_eq!(session.steps().len(), 4);
}

#[test]
fn a_name_of_our_own_is_no_part_of_the_title_page() {
    let own = Field {
        name: ":name".to_owned(),
        text: String::new(),
    };
    assert!(own.is_own() && !field("Title", ":name").is_own());
    let mut session = session();
    let change = FieldChange::Add {
        text: "Second try".to_owned(),
        after: None,
    };
    sets(&mut session, ":name", change);
    assert_eq!(session.labels().undo, Some("Change Details"));
}

/// Both hold the words that count for how much there is to keep in memory.
#[test]
fn a_long_field_weighs_as_much_as_a_long_paragraph() {
    let mut session = session();
    let text = "Salt. ".repeat(10_000);
    sets(&mut session, "Title", FieldChange::Set(text.clone()));
    let paras = vec![para(9, Action, &text)];
    let command = Command::InsertParas {
        part: session.draft(),
        after: None,
        paras,
    };
    session
        .run(vec![command], Origin::Menu, 0, cursor(4, 2), cursor(4, 2))
        .unwrap();
    let [set, inserted] = session.records() else {
        panic!("two edits were made");
    };
    assert_eq!(set.weight(), inserted.weight());
    assert!(set.weight() > 70);
}
