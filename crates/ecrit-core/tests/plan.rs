// SPDX-License-Identifier: GPL-3.0-or-later
//! Titles, and making and deleting plan documents.
mod common;

use common::*;
use ecrit_core::{
    Command, Document, FieldChange, Origin, PartId, PartNotice, Past, Record, Refusal, Selection,
    Session, Spot, StepId,
};

const PLAN: PartId = PartId::from_u128(0x91a);

/// A script with this title page.
fn script(page: &[(&str, &str)]) -> Session {
    let draft = Document::new(DRAFT, small_script());
    Session::of(draft.with_fields(fields(page)))
}

/// Where the writer is all the while.
fn here() -> Spot {
    cursor(1, 2).within(DRAFT)
}

fn writes(session: &mut Session, part: PartId, title: &str, now_ms: u64) -> StepId {
    let written = session.set_title(here(), part, title.to_owned(), Origin::Typing, now_ms);
    assert_eq!(written.unwrap().selection, Some(here()));
    session.records().last().unwrap().step.unwrap()
}

fn adds(session: &mut Session) -> PartId {
    let added = session.add_plan_document(here(), 0).unwrap();
    new_in(&added.notices)
}

/// The part that was added, and it is the only one that has changed.
fn new_in(notices: &[PartNotice]) -> PartId {
    let [PartNotice::Added { part: new, .. }, others @ ..] = notices else {
        panic!("no part was added: {notices:?}");
    };
    let new = new.part();
    assert_eq!(others.len(), 1);
    assert!(matches!(others[0], PartNotice::Changed { part, .. } if part == new));
    new
}

fn title(session: &Session, part: PartId) -> &str {
    session.project().document(part).unwrap().title()
}

fn plan(session: &Session) -> Vec<PartId> {
    let plan = session.project().plan().into_iter();
    plan.map(Document::part).collect()
}

fn undone(session: &mut Session) -> String {
    session.undo(0).unwrap().label.unwrap()
}

/// The names on the title page, with their texts.
fn page(session: &Session) -> Vec<(&str, &str)> {
    let fields = session.document().fields().as_slice().iter();
    fields.map(|own| (&*own.name, &*own.text)).collect()
}

/// The session that comes of the records of another one, which began with this.
fn read_back(began: &Session, session: &Session) -> Session {
    let mut past = Past::of_project(began.project().clone(), DRAFT, true).unwrap();
    for record in session.records() {
        past.add(Record::clone(record)).unwrap();
    }
    Session::resume(past)
}

#[test]
fn a_title_is_a_field_of_the_title_page_however_it_is_spelled() {
    let mut film = script(&[("Author", "Ada"), ("TITLE", "Salt"), (":name", "Draft 1")]);
    assert_eq!(title(&film, DRAFT), "Salt");
    writes(&mut film, DRAFT, "Salt\r\nand Iron\0", 0);
    let written = [
        ("Author", "Ada"),
        ("TITLE", "Salt\nand Iron"),
        (":name", "Draft 1"),
    ];
    assert_eq!(page(&film), written);
    // Its line stays for the next title, because there is more on the page.
    writes(&mut film, DRAFT, "", 0);
    assert_eq!(page(&film)[1], ("TITLE", ""));
    writes(&mut film, DRAFT, "Rust", 0);
    assert_eq!(page(&film)[1], ("TITLE", "Rust"));
    assert_eq!(undone(&mut film), "Change Title");
    assert_eq!(title(&film, DRAFT), "Salt");
}

#[test]
fn a_script_without_a_title_gets_it_at_the_top() {
    let mut film = script(&[("Author", "Ada")]);
    assert_eq!(title(&film, DRAFT), "");
    writes(&mut film, DRAFT, "S", 0);
    assert_eq!(page(&film), [("Title", "S"), ("Author", "Ada")]);

    // A title page that is only there because of the title goes with it.
    let mut film = script(&[(":name", "Draft 1")]);
    writes(&mut film, DRAFT, "S", 0);
    assert_eq!(page(&film), [("Title", "S"), (":name", "Draft 1")]);
    writes(&mut film, DRAFT, "", 0);
    assert_eq!(page(&film), [(":name", "Draft 1")]);
    let nothing = film.set_title(here(), DRAFT, String::new(), Origin::Typing, 0);
    assert_eq!(nothing, Err(Refusal::Nothing));
}

#[test]
fn letters_of_a_title_are_one_step() {
    let mut film = script(&[]);
    let first = writes(&mut film, DRAFT, "S", 0);
    assert_eq!(writes(&mut film, DRAFT, "Sa", 1_000), first);
    assert_eq!(writes(&mut film, DRAFT, "", 1_100), first);
    assert_eq!(writes(&mut film, DRAFT, "R", 1_200), first);
    // After a pause, and when the writer has gone somewhere else, it is another.
    let second = writes(&mut film, DRAFT, "Ru", 3_200);
    assert_ne!(second, first);
    film.end_step();
    let third = writes(&mut film, DRAFT, "Rus", 3_300);
    assert_ne!(third, second);
    // Something that was pasted is its own.
    let pasted = film.set_title(here(), DRAFT, "Rust".to_owned(), Origin::Paste, 3_400);
    pasted.unwrap();
    assert_eq!(film.labels().undo, Some("Paste"));
    let last = writes(&mut film, DRAFT, "Rusty", 3_500);
    assert_ne!(last, third);

    let mut again = read_back(&script(&[]), &film);
    for film in [&mut film, &mut again] {
        let mut titles = vec![];
        while film.labels().undo.is_some() {
            film.undo(0).unwrap();
            titles.push(title(film, DRAFT).to_owned());
        }
        assert_eq!(titles, ["Rust", "Rus", "Ru", "R", ""]);
    }
}

#[test]
fn letters_of_a_title_and_letters_on_the_page_are_not_one_step() {
    let mut film = script(&[]);
    let plan = adds(&mut film);
    let types = |film: &mut Session| {
        let at = here().selection.cursor;
        let typed = film.replace_range_from(here(), at, at, "a", Origin::Typing, 0);
        typed.unwrap();
        film.records().last().unwrap().step.unwrap()
    };
    let steps = [
        types(&mut film),
        writes(&mut film, DRAFT, "S", 0),
        types(&mut film),
        writes(&mut film, DRAFT, "Sa", 0),
        writes(&mut film, plan, "Sa", 0),
        writes(&mut film, DRAFT, "Sal", 0),
    ];
    assert!(steps.windows(2).all(|pair| pair[0] != pair[1]));
    // Nor are the letters of two fields.
    let other = Command::SetField {
        part: DRAFT,
        name: "Author".to_owned(),
        change: FieldChange::Add {
            text: "A".to_owned(),
            after: None,
        },
    };
    film.run(vec![other], Origin::Typing, 0, here(), here())
        .unwrap();
    assert_ne!(film.records().last().unwrap().step, Some(steps[5]));
    assert_eq!(film.labels().undo, Some("Change Title Page"));
}

#[test]
fn a_plan_document_is_made_and_named_and_deleted_and_undo_goes_back_through_it() {
    let mut film = script(&[]);
    let added = film.add_plan_document(here(), 0).unwrap();
    let new = new_in(&added.notices);
    // The next thing is to write in it.
    let document = film.project().document(new).unwrap();
    let start = Selection::cursor(ecrit_core::Place {
        para: document.paragraphs()[0].id,
        at: 0,
    });
    assert_eq!(added.selection, Some(start.within(new)));
    assert_eq!(document.paragraphs()[0].text, "");
    assert_eq!((plan(&film), title(&film, new)), (vec![new], ""));

    writes(&mut film, new, "Outline", 0);
    let typed = film.replace_range_from(
        start.within(new),
        start.cursor,
        start.cursor,
        "Rain.",
        Origin::Typing,
        0,
    );
    typed.unwrap();
    film.delete_plan_document(here(), new, 0).unwrap();
    assert_eq!(plan(&film), []);
    let twice = film.delete_plan_document(here(), new, 0);
    assert_eq!(twice, Err(Refusal::Nothing));

    let mut again = read_back(&script(&[]), &film);
    for film in [&mut film, &mut again] {
        assert_eq!(undone(film), "Delete Document");
        assert_eq!((plan(film), title(film, new)), (vec![new], "Outline"));
        let words = &film.project().document(new).unwrap().paragraphs()[0].text;
        assert_eq!(words, "Rain.");
        assert_eq!(undone(film), "Typing");
        assert_eq!(undone(film), "Rename Document");
        assert_eq!((plan(film), title(film, new)), (vec![new], ""));
        assert_eq!(undone(film), "New Document");
        assert_eq!((plan(film), film.labels().undo), (vec![], None));
        let redone = film.redo(0).unwrap();
        assert_eq!(redone.selection, Some(start.within(new)));
        assert_eq!(plan(film), [new]);
    }
}

#[test]
fn plan_documents_stay_in_the_order_in_which_they_were_made() {
    let mut film = script(&[]);
    let made: Vec<PartId> = (0..12).map(|_| adds(&mut film)).collect();
    assert_eq!(plan(&film), made);
    // A new one does not take the place of one that was deleted, which may come back.
    film.delete_plan_document(here(), made[11], 0).unwrap();
    let new = adds(&mut film);
    film.undo(0).unwrap();
    film.redo(0).unwrap();
    assert_eq!(plan(&film), [&made[..11], &[new]].concat());
    // One that somebody else has made says nothing of a place, or something that is none.
    let others = [None, Some("first"), Some("-1")].map(|place| {
        let own: Vec<(&str, &str)> = place.map(|place| ("Place", place)).into_iter().collect();
        let part = PartId::random();
        let document = Document::new_plan(part, small_script()).with_fields(fields(&own));
        let add = add_part(&document, None);
        film.run(vec![add], Origin::Menu, 0, here(), here())
            .unwrap();
        part
    });
    let mut others = others.to_vec();
    others.sort();
    assert_eq!(plan(&film)[12..], others);
    let newest = adds(&mut film);
    assert_eq!(plan(&film)[12], newest);
}

#[test]
fn only_plan_documents_can_be_deleted_and_the_project_itself_has_no_title() {
    let mut film = script(&[("Deleted", "scenes")]);
    let project = film.project().part();
    assert!(!film.document().is_deleted());
    for (part, delete, name) in [
        (DRAFT, Refusal::NoPlan, None),
        (project, Refusal::NoParagraphs, Some(Refusal::NoParagraphs)),
        (PLAN, Refusal::UnknownPart, Some(Refusal::UnknownPart)),
    ] {
        assert_eq!(film.delete_plan_document(here(), part, 0), Err(delete));
        if let Some(name) = name {
            let named = film.set_title(here(), part, "Salt".to_owned(), Origin::Typing, 0);
            assert_eq!(named, Err(name));
        }
    }
    assert!(film.records().is_empty());
}
