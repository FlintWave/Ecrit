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
    let first = [&[("Credit", "")], TITLE].concat();
    check(add("Credit", "", None), &first, remove("Credit"));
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
    let at = cursor(4, 2).within(DRAFT);
    let outcome = session.set_field(at, DRAFT, name, change, now);
    assert_eq!(outcome.unwrap().selection, Some(at));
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
    assert_eq!(session.labels().undo, None);
    assert_eq!(session.records()[0].step, None);
}

/// So the way back of a title page never names a field that is changed without a step.
#[test]
fn our_own_fields_stand_below_the_title_page_and_apart_from_it() {
    let own = [
        ("Title", "Salt"),
        (":name", "First"),
        ("Author", "M"),
        (":main", "yes"),
    ];
    let expected = [
        ("Title", "Salt"),
        ("Author", "M"),
        (":name", "First"),
        (":main", "yes"),
    ];
    assert_eq!(fields(&own).as_slice(), fields(&expected).as_slice());

    let mut document = small().with_fields(fields(&own));
    let mut mirror = Mirror::of(&document);
    let mut apply = |command: Command, back: Command| {
        let (notices, reverse) = document.apply(&command).unwrap();
        mirror.follow(&notices);
        assert_eq!(mirror, Mirror::of(&document), "{command:?}");
        assert_eq!(reverse, [back]);
        let names = document.fields().as_slice().iter();
        names.map(|own| own.name.clone()).collect::<Vec<_>>()
    };
    let names = apply(add(":list", "", None), remove(":list"));
    assert_eq!(names, ["Title", "Author", ":list", ":name", ":main"]);
    let names = apply(add(":new", "", Some(":list")), remove(":new"));
    assert_eq!(names[2..], [":list", ":new", ":name", ":main"]);
    // The one above it is of the other kind, so its way back is to be the first of its own.
    let names = apply(remove(":list"), add(":list", "", None));
    assert_eq!(names, ["Title", "Author", ":new", ":name", ":main"]);
    apply(remove("Title"), add("Title", "Salt", None));
    let names = apply(remove("Author"), add("Author", "M", None));
    assert_eq!(names, [":new", ":name", ":main"]);
    let names = apply(add("Contact", "", None), remove("Contact"));
    assert_eq!(names, ["Contact", ":new", ":name", ":main"]);

    for command in [
        add("Credit", "", Some(":name")),
        add(":draft", "", Some("Contact")),
    ] {
        assert_eq!(document.apply(&command), Err(Refusal::WrongNeighbor));
    }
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
    let at = cursor(4, 2).within(DRAFT);
    session.run(vec![command], Origin::Menu, 0, at, at).unwrap();
    let [set, inserted] = session.records() else {
        panic!("two edits were made");
    };
    assert_eq!(set.weight(), inserted.weight());
    assert!(set.weight() > 70);
}
