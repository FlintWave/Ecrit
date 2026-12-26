// SPDX-License-Identifier: GPL-3.0-or-later
//! A project as a list of parts.
mod common;

use common::*;
use ecrit_core::ParaKind::{Action, Note};
use ecrit_core::{
    Command, Document, DocumentKind, FieldChange, Fields, Notice, PartId, PartNotice, Project,
    Refusal,
};

fn part(number: u128) -> PartId {
    PartId::from_u128(number)
}

fn draft(number: u128) -> Document {
    Document::new(part(number), small_script()).with_fields(fields(&[("Title", "Salt")]))
}

fn plan(number: u128) -> Document {
    Document::new_plan(part(number), vec![para(1, Action, "Ideas")])
}

/// A project named "Salt" with two drafts and a plan document.
fn salt() -> Project {
    let fields = fields(&[(":name", "Salt")]);
    let documents = vec![draft(3), plan(1), draft(2)];
    Project::restore(PROJECT, 7, fields, documents).unwrap()
}

fn insert(number: u128, para: u128, text: &str) -> Command {
    Command::InsertText {
        part: part(number),
        at: place(para, 0),
        text: text.to_owned(),
    }
}

fn set(number: PartId, name: &str, text: &str) -> Command {
    Command::SetField {
        part: number,
        name: name.to_owned(),
        change: FieldChange::Set(text.to_owned()),
    }
}

fn versions(project: &Project) -> Vec<u64> {
    let documents = project.documents().map(Document::version);
    [project.version()].into_iter().chain(documents).collect()
}

#[track_caller]
fn refuse(command: Command, expected: Refusal) {
    let mut project = salt();
    assert_eq!(project.apply(&command), Err(expected), "{command:?}");
    assert_eq!(project, salt());
    assert_eq!(versions(&project), versions(&salt()));
}

#[test]
fn a_new_project_has_only_itself() {
    let project = Project::new(PROJECT, Fields::default());
    assert_eq!((project.part(), project.version()), (PROJECT, 0));
    assert_eq!(project.documents().count(), 0);
}

#[test]
fn parts_have_the_same_order_whatever_order_they_came_in() {
    let numbers = |project: &Project| -> Vec<u128> {
        let documents = project.documents();
        documents.map(|own| own.part().as_u128()).collect()
    };
    for order in [[1, 2, 3], [3, 1, 2], [2, 3, 1], [3, 2, 1]] {
        let mut added = Project::new(PROJECT, Fields::default());
        for number in order {
            added.apply(&add_part(&draft(number), None)).unwrap();
        }
        assert_eq!(numbers(&added), [1, 2, 3], "{order:?}");
        let stored = order.map(draft).to_vec();
        let stored = Project::restore(PROJECT, 0, Fields::default(), stored).unwrap();
        assert_eq!(numbers(&stored), [1, 2, 3], "{order:?}");
        assert_eq!(stored, added);
    }
}

#[test]
fn a_part_is_added_with_its_paragraphs_and_fields() {
    let mut project = salt();
    // A copy keeps the IDs of the paragraphs, by which two drafts are compared.
    let new = Document::new(part(9), small_script()).with_fields(fields(&[("Title", "Salt 2")]));
    let (told, back) = project.apply(&add_part(&new, Some(part(3)))).unwrap();
    let added = project.document(part(9)).unwrap();
    assert_eq!(added, &new);
    assert_eq!(added.kind(), DocumentKind::Draft);
    // Adding it was its first change.
    assert_eq!(added.version(), 1);
    let notice = PartNotice::Added {
        part: added.snapshot(),
        copied_from: Some(part(3)),
    };
    assert_eq!(told, [notice]);
    assert_eq!(back, [], "undo does not take a part away");
    assert_eq!(versions(&project), [7, 0, 0, 0, 1]);

    project.apply(&insert(9, 4, "More. ")).unwrap();
    assert_eq!(versions(&project), [7, 0, 0, 0, 2]);
    assert_eq!(project.document(part(3)), Some(&draft(3)));
}

#[test]
fn a_part_that_cannot_be_is_not_added() {
    refuse(add_part(&draft(3), None), Refusal::DuplicatePart);
    let itself = Document::new(PROJECT, small_script());
    refuse(add_part(&itself, None), Refusal::DuplicatePart);
    for from in [part(9), part(77), PROJECT] {
        refuse(add_part(&draft(9), Some(from)), Refusal::UnknownPart);
    }
    let of = |paras| Command::AddPart {
        part: part(9),
        kind: DocumentKind::Plan,
        fields: Fields::default(),
        paras,
        copied_from: None,
    };
    refuse(of(vec![]), Refusal::WouldEmpty);
    refuse(of(vec![para(1, Action, "a\r")]), Refusal::BadText);
    let twice = vec![para(1, Action, "a"), para(1, Note, "b")];
    refuse(of(twice), Refusal::DuplicateId);
}

#[test]
fn a_change_goes_to_its_part_and_no_other() {
    let mut project = salt();
    let (told, back) = project.apply(&insert(2, 1, "x")).unwrap();
    let [PartNotice::Changed { part: of, notice }] = &told[..] else {
        panic!("{told:?}");
    };
    assert_eq!(*of, part(2));
    assert!(matches!(notice, Notice::TextInserted { .. }));
    assert_eq!(versions(&project), [7, 0, 1, 0]);
    assert_eq!(project.document(part(1)), Some(&plan(1)));
    assert_eq!(project.document(part(3)), Some(&draft(3)));
    project.apply_all(&back).unwrap();
    assert_eq!(project, salt());
    refuse(insert(9, 1, "x"), Refusal::UnknownPart);
}

#[test]
fn the_project_itself_has_fields_and_no_paragraphs() {
    let mut project = salt();
    let (told, back) = project.apply(&set(PROJECT, ":name", "Water")).unwrap();
    assert_eq!(project.fields().get(":name"), Some("Water"));
    assert_eq!(versions(&project), [8, 0, 0, 0]);
    assert_ne!(project, salt());
    let mut mirror = ProjectMirror::of(&salt());
    mirror.follow(&told);
    mirror.assert_is(&project);
    project.apply_all(&back).unwrap();
    assert_eq!(project, salt());

    refuse(set(PROJECT, "Title", "x"), Refusal::UnknownField);
    refuse(set(PROJECT, ":name", "Salt"), Refusal::Nothing);
    let at = place(1, 0);
    let ids = vec![id(1)];
    for command in [
        Command::InsertParas {
            part: PROJECT,
            after: None,
            paras: vec![para(1, Action, "x")],
        },
        Command::InsertText {
            part: PROJECT,
            at,
            text: "x".to_owned(),
        },
        Command::DeleteParas { part: PROJECT, ids },
    ] {
        refuse(command, Refusal::NoParagraphs);
    }
}

/// An idea becomes a scene: it goes out of the plan and into the draft, and both or neither happen.
#[test]
fn a_group_changes_several_parts_or_none() {
    let group = |last: Command| {
        vec![
            insert(3, 1, "x"),
            set(PROJECT, ":name", "Water"),
            add_part(&draft(9), Some(part(3))),
            insert(9, 1, "y"),
            insert(1, 1, "z"),
            last,
        ]
    };
    let mut project = salt();
    for last in [
        insert(3, 77, "x"),
        insert(77, 1, "x"),
        add_part(&draft(9), None),
    ] {
        let refused = project.apply_all(&group(last));
        assert!(refused.is_err());
        assert_eq!(project, salt());
        assert_eq!(versions(&project), versions(&salt()));
    }

    let (told, back) = project.apply_all(&group(insert(3, 1, "w"))).unwrap();
    assert_eq!(told.len(), 6);
    assert_eq!(back.len(), 5);
    assert_eq!(versions(&project), [8, 1, 0, 2, 2]);
    project.apply_all(&back).unwrap();
    let mut expected = salt();
    expected.apply(&add_part(&draft(9), Some(part(3)))).unwrap();
    assert_eq!(project, expected);
}

#[test]
fn a_stored_project_is_checked() {
    let restore =
        |version, documents| Project::restore(PROJECT, version, Fields::default(), documents);
    assert_eq!(restore(3, vec![draft(1)]).unwrap().version(), 3);
    assert!(restore(0, vec![draft(1), plan(1)]).is_none());
    assert!(restore(0, vec![Document::new(PROJECT, vec![])]).is_none());
    assert!(restore(u64::MAX, vec![]).is_none());
}

/// Nothing else changes, and the project cannot be hidden behind a document.
#[test]
fn one_document_is_put_in_place() {
    let mut project = salt();
    let paras = vec![para(7, Action, "Other")];
    let other = Document::restore(part(2), DocumentKind::Draft, 5, Fields::default(), paras);
    let other = other.unwrap();
    project.restore_document(other.clone()).unwrap();
    project.restore_document(draft(9)).unwrap();
    assert_eq!(versions(&project), [7, 0, 5, 0, 0]);
    assert_eq!(project.document(part(2)), Some(&other));
    assert_eq!(project.document(part(9)), Some(&draft(9)));
    assert_eq!(project.fields(), salt().fields());
    let before = project.clone();
    let hidden = Document::new(PROJECT, vec![]);
    let refused = project.restore_document(hidden);
    assert_eq!(refused, Err(Refusal::DuplicatePart));
    assert_eq!(project, before);
}

/// A session is about one document, and nothing else can come into it.
#[test]
fn a_document_takes_in_no_part() {
    let mut document = draft(3);
    let own = add_part(&document, None);
    assert_eq!(document.apply(&own), Err(Refusal::DuplicatePart));
    let other = add_part(&draft(4), Some(part(3)));
    assert_eq!(document.apply(&other), Err(Refusal::UnknownPart));
}
