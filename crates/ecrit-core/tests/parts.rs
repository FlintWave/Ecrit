// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules of undo over the parts of a project, one after another.
mod common;

use std::collections::BTreeMap;
use std::sync::Arc;

use common::*;
use ecrit_core::undo::Labels;
use ecrit_core::{
    Command, Document, FieldChange, Misfit, Origin, ParaId, ParaKind, PartId, Past, Project,
    Record, Refusal, Selection, Session, Spot, StepId,
};

const OTHER: PartId = PartId::from_u128(0xe);
const PLAN: PartId = PartId::from_u128(0x91a);

/// Two drafts and a plan, all with the same paragraphs, as after making a copy. The first draft is open.
fn film() -> Session {
    let mut project = Project::new(PROJECT, fields(&[(":name", "Film")]));
    for document in [
        Document::new(DRAFT, small_script()),
        Document::new(OTHER, small_script()),
        Document::new_plan(PLAN, small_script()),
    ] {
        project.apply(&add_part(&document, None)).unwrap();
    }
    Session::of_project(project, DRAFT).unwrap()
}

fn at(part: PartId, para: u128, at: usize) -> Spot {
    cursor(para, at).within(part)
}

fn insert(part: PartId, text: &str) -> Command {
    Command::InsertText {
        part,
        at: place(1, 0),
        text: text.to_owned(),
    }
}

fn runs(session: &mut Session, commands: Vec<Command>) {
    let spot = at(commands[0].part(), 1, 0);
    let result = session.run(commands, Origin::Menu, 0, spot, spot);
    result.unwrap();
}

/// Types a letter into the first paragraph of a part. Says whether it went on with the step before.
fn types(session: &mut Session, part: PartId, at_letter: usize, now_ms: u64) -> bool {
    let place = place(1, at_letter);
    let last = session.records().last().and_then(|last| last.step);
    let spot = at(part, 1, at_letter);
    let typed = session.replace_range_from(spot, place, place, "a", Origin::Typing, now_ms);
    typed.unwrap();
    let step = session.records().last().unwrap().step;
    assert!(step.is_some());
    step == last
}

fn text(session: &Session, part: PartId, row: usize) -> &str {
    &session.project().document(part).unwrap().paragraphs()[row].text
}

/// The first words of the two drafts and the plan.
fn heads(session: &Session) -> [&str; 3] {
    [DRAFT, OTHER, PLAN].map(|part| text(session, part, 0).split("INT").next().unwrap())
}

fn set_aside(session: &Session) -> Vec<bool> {
    let steps = session.steps();
    steps.iter().map(|step| step.is_set_aside()).collect()
}

fn sets(part: PartId, name: &str, change: FieldChange) -> Command {
    Command::SetField {
        part,
        name: name.to_owned(),
        change,
    }
}

fn adds(part: PartId, name: &str, text: &str, after: Option<&str>) -> Command {
    let change = FieldChange::Add {
        text: text.to_owned(),
        after: after.map(str::to_owned),
    };
    sets(part, name, change)
}

/// Everything that can be seen of a session, to tell that nothing has changed.
type Seen = (Project, Vec<u64>, usize, Labels, Vec<bool>);

fn seen(session: &Session) -> Seen {
    let project = session.project();
    let versions = project.documents().map(Document::version);
    (
        project.clone(),
        versions.chain([project.version()]).collect(),
        session.records().len(),
        session.labels(),
        set_aside(session),
    )
}

/// The history of a session that began with [`film`], read back.
fn read_back(session: &Session) -> Past {
    let mut past = Past::of_project(film().project().clone(), DRAFT, true).unwrap();
    for record in session.records() {
        past.add(Record::clone(record)).unwrap();
    }
    past.open_draft(session.draft()).unwrap();
    past
}

#[test]
fn undo_reaches_the_open_draft_the_plan_and_the_project() {
    let mut film = film();
    runs(&mut film, vec![insert(DRAFT, "1 ")]);
    runs(&mut film, vec![insert(PLAN, "2 ")]);
    film.open_draft(OTHER).unwrap();
    runs(&mut film, vec![insert(OTHER, "3 ")]);
    runs_in_draft(&mut film, adds(PROJECT, "Genre", "Drama", None));
    film.open_draft(DRAFT).unwrap();
    assert_eq!(film.labels().undo, Some("Change Details"));
    film.undo(0).unwrap();
    assert_eq!(film.project().fields().get("Genre"), None);
    film.undo(0).unwrap();
    assert_eq!(heads(&film), ["1 ", "3 ", ""]);
    film.undo(0).unwrap();
    assert_eq!(heads(&film), ["", "3 ", ""]);
    // What is left is in a draft that is not open.
    assert_eq!(film.labels().undo, None);
    assert_eq!(film.undo(0), Err(Refusal::Nothing));
    film.open_draft(OTHER).unwrap();
    assert_eq!(film.labels().undo, Some("Insert"));
    film.undo(0).unwrap();
    assert_eq!(heads(&film), ["", "", ""]);
    // Redo goes the other way. The one that was undone last comes first, and that of the first draft is out of reach.
    film.redo(0).unwrap();
    assert_eq!(heads(&film), ["", "3 ", ""]);
    film.redo(0).unwrap();
    assert_eq!(heads(&film), ["", "3 ", "2 "]);
    film.redo(0).unwrap();
    assert_eq!(film.project().fields().get("Genre"), Some("Drama"));
    assert_eq!(film.redo(0), Err(Refusal::Nothing));
    assert_eq!(heads(&film), ["", "3 ", "2 "]);
}

/// The one that was done last goes first, and doing it again counts.
#[test]
fn undo_takes_back_what_redo_has_brought() {
    let mut film = film();
    runs(&mut film, vec![insert(PLAN, "1 ")]);
    runs(&mut film, vec![insert(OTHER, "2 ")]);
    film.undo(0).unwrap();
    film.open_draft(OTHER).unwrap();
    film.redo(0).unwrap();
    assert_eq!(heads(&film), ["", "2 ", "1 "]);
    film.undo(0).unwrap();
    assert_eq!(heads(&film), ["", "2 ", ""]);
}

#[test]
fn a_step_that_changed_another_draft_too_is_refused_with_its_name() {
    let mut film = film();
    runs(&mut film, vec![insert(DRAFT, "1 ")]);
    film.open_draft(OTHER).unwrap();
    runs(&mut film, vec![insert(PLAN, "2 "), insert(OTHER, "2 ")]);
    film.open_draft(DRAFT).unwrap();
    for undo in [true, false] {
        let before = seen(&film);
        let result = if undo { film.undo(0) } else { film.redo(0) };
        assert_eq!(result, Err(Refusal::OtherDraft(OTHER)));
        assert!(result.unwrap_err().to_string().contains("another draft"));
        assert_eq!(seen(&film), before);
        // The menu names it all the same, so that the app can offer to go there.
        let labels = film.labels();
        let label = if undo { labels.undo } else { labels.redo };
        assert_eq!(label, Some("Insert"));
        film.open_draft(OTHER).unwrap();
        let result = if undo { film.undo(0) } else { film.redo(0) };
        result.unwrap();
        assert_eq!(
            heads(&film)[1..],
            if undo { ["", ""] } else { ["2 ", "2 "] }
        );
        film.open_draft(DRAFT).unwrap();
    }
    assert_eq!(heads(&film)[0], "1 ");
}

/// A line is typed in a scene that was made from an idea. Both are undone, and then the plan is changed. The idea
/// could be another one now, so the scene cannot be made from it again, and the line has no scene to stand in.
#[test]
fn a_scene_made_from_an_idea_and_the_line_in_it_are_set_aside_together() {
    let mut film = film();
    film.open_draft(OTHER).unwrap();
    runs(&mut film, vec![insert(OTHER, "before ")]);
    let scene = para(7, ParaKind::SceneHeading, "EXT. PIER");
    let idea = vec![
        Command::DeleteParas {
            part: PLAN,
            ids: vec![id(4)],
        },
        Command::InsertParas {
            part: OTHER,
            after: Some(id(4)),
            paras: vec![scene],
        },
    ];
    runs(&mut film, idea);
    let line = Command::InsertText {
        part: OTHER,
        at: place(7, 9),
        text: " - DAY".to_owned(),
    };
    runs(&mut film, vec![line]);
    for _ in 0..3 {
        film.undo(0).unwrap();
    }
    film.open_draft(DRAFT).unwrap();
    runs(&mut film, vec![insert(DRAFT, "elsewhere ")]);
    film.undo(0).unwrap();
    // The scene was in reach, because it touches the plan. So the edit in the first draft has set it aside.
    assert_eq!(set_aside(&film), [false, true, true, false]);
    // It is kept, and so is the line.
    let steps = film.steps();
    assert_eq!(steps[1].commands().count(), 2);
    assert_eq!(steps[1].touched().draft, Some(OTHER));
    assert!(steps[1].touched().shared && !steps[2].touched().shared);
    assert!(
        matches!(steps[2].commands().next(), Some(Command::InsertText { text, .. }) if text == " - DAY")
    );
    // What was written before the scene does not build on it.
    film.open_draft(OTHER).unwrap();
    film.redo(0).unwrap();
    assert_eq!(heads(&film), ["", "before ", ""]);
    assert_eq!(film.redo(0), Err(Refusal::Nothing));
    film.open_draft(DRAFT).unwrap();
    film.redo(0).unwrap();
    assert_eq!(heads(&film), ["elsewhere ", "before ", ""]);
}

#[test]
fn an_edit_sets_aside_what_is_in_reach_and_what_it_changes_and_nothing_else() {
    // Undone are a step in each draft and one in the plan.
    for (open, changed, gone) in [
        (DRAFT, DRAFT, [true, false, true]),
        (DRAFT, PLAN, [true, false, true]),
        (DRAFT, PROJECT, [true, false, true]),
        (DRAFT, OTHER, [true, true, true]),
        (OTHER, PLAN, [false, true, true]),
        (OTHER, DRAFT, [true, true, true]),
    ] {
        let mut film = film();
        for (part, words) in [(DRAFT, "1 "), (OTHER, "2 "), (PLAN, "3 ")] {
            runs(&mut film, vec![insert(part, words)]);
        }
        for part in [OTHER, DRAFT] {
            film.open_draft(part).unwrap();
            while film.undo(0).is_ok() {}
        }
        assert_eq!(heads(&film), ["", "", ""]);
        assert_eq!(set_aside(&film), [false; 4][..3]);

        film.open_draft(open).unwrap();
        let spot = at(open, 1, 0);
        let new = if changed == PROJECT {
            adds(PROJECT, "Genre", "Drama", None)
        } else {
            insert(changed, "new ")
        };
        film.run(vec![new], Origin::Menu, 0, spot, spot).unwrap();
        assert_eq!(set_aside(&film)[..3], gone, "{open:?} {changed:?}");
        assert!(!film.steps()[3].is_set_aside());
        // What was left can still be redone, and what was set aside cannot.
        for (n, part) in [DRAFT, OTHER].into_iter().enumerate() {
            film.open_draft(part).unwrap();
            assert_eq!(film.labels().redo, (!gone[n]).then_some("Insert"));
            assert_eq!(film.redo(0).is_ok(), !gone[n]);
            assert_eq!(film.redo(0), Err(Refusal::Nothing));
        }
    }
}

#[test]
fn typing_goes_on_only_in_the_same_part_and_with_the_same_draft_open() {
    let renames = |film: &mut Session| runs_in_draft(film, rename("Movie"));
    let adds_a_part = |film: &mut Session| {
        let part = Document::new(PartId::from_u128(5), small_script());
        runs_in_draft(film, add_part(&part, None));
    };
    let goes_away_and_back = |film: &mut Session| {
        film.open_draft(OTHER).unwrap();
        film.open_draft(DRAFT).unwrap();
    };
    let nothing = |_: &mut Session| {};
    let writes_in_the_plan = |film: &mut Session| assert!(!types(film, PLAN, 9, 0));
    type Between<'a> = &'a dyn Fn(&mut Session);
    let cases: [(Between, bool); 5] = [
        (&nothing, true),
        (&renames, false),
        (&adds_a_part, false),
        (&goes_away_and_back, false),
        (&writes_in_the_plan, false),
    ];
    for (n, (between, goes_on)) in cases.into_iter().enumerate() {
        for part in [DRAFT, PLAN] {
            let mut film = film();
            types(&mut film, part, 0, 0);
            between(&mut film);
            assert_eq!(types(&mut film, part, 1, 1), goes_on, "{n} in {part:?}");
        }
    }
    // The paragraphs of a copy have the same IDs. So this looks as if it stood right behind the letter before.
    let mut film = film();
    types(&mut film, DRAFT, 0, 0);
    assert!(!types(&mut film, PLAN, 1, 1));
    assert!(!types(&mut film, DRAFT, 1, 2));
    assert_eq!(film.steps().len(), 3);
    // Nor does it when the letter comes into this part while the cursor is in the other.
    let letter = Command::InsertText {
        part: DRAFT,
        at: place(1, 2),
        text: "a".to_owned(),
    };
    let spot = at(PLAN, 1, 2);
    let typed = film.run(vec![letter], Origin::Typing, 3, spot, spot);
    typed.unwrap();
    assert_eq!(film.steps().len(), 4);
}

/// An edit of anything with the cursor in the open draft.
fn runs_in_draft(session: &mut Session, command: Command) {
    let spot = at(session.draft(), 1, 0);
    let result = session.run(vec![command], Origin::Menu, 0, spot, spot);
    result.unwrap();
}

fn rename(name: &str) -> Command {
    sets(PROJECT, ":name", FieldChange::Set(name.to_owned()))
}

#[test]
fn adding_a_part_and_changing_our_own_fields_are_no_steps() {
    let mut film = film();
    runs(&mut film, vec![insert(DRAFT, "1 ")]);
    runs(&mut film, vec![insert(PLAN, "2 ")]);
    film.undo(0).unwrap();
    let new = Document::new(PartId::from_u128(5), small_script());
    let others = [
        rename("Movie"),
        adds(DRAFT, ":name", "First", None),
        sets(PROJECT, ":name", FieldChange::Remove),
        add_part(&new, Some(DRAFT)),
        adds(new.part(), ":main", "", None),
    ];
    for command in others {
        let (labels, steps) = (film.labels(), set_aside(&film));
        runs_in_draft(&mut film, command.clone());
        let record = film.records().last().unwrap();
        assert_eq!((record.step, &record.commands), (None, &vec![command]));
        assert_eq!((film.labels(), set_aside(&film)), (labels, steps));
    }
    film.redo(0).unwrap();
    assert_eq!(heads(&film), ["1 ", "", "2 "]);
    film.undo(0).unwrap();
    film.undo(0).unwrap();
    assert_eq!(film.undo(0), Err(Refusal::Nothing));
    // Nothing of it was undone.
    let project = film.project();
    assert_eq!(project.fields().get(":name"), None);
    let draft = project.document(DRAFT).unwrap();
    assert_eq!(draft.fields().get(":name"), Some("First"));
    assert!(project.document(new.part()).is_some());
}

/// The title page goes back and forth exactly, whatever is renamed between two presses of Undo. A field of it is put
/// back below its neighbor, which must not be one that can be gone by then.
#[test]
fn a_renamed_draft_does_not_get_in_the_way_of_its_title_page() {
    let mut film = film();
    let title = |film: &Session| -> Vec<(String, String)> {
        let own = film.document().fields().as_slice().iter();
        let own = own.filter(|field| !field.is_own());
        own.map(|field| (field.name.clone(), field.text.clone()))
            .collect()
    };
    let changes = [
        adds(DRAFT, "Title", "Salt", None),
        adds(DRAFT, "Author", "Mara", Some("Title")),
        sets(DRAFT, "Title", FieldChange::Remove),
        adds(DRAFT, "Credit", "by", None),
        sets(DRAFT, "Author", FieldChange::Remove),
    ];
    let mut names = 0;
    let mut renames = |film: &mut Session| {
        names += 1;
        let command = match (names % 4, film.document().fields().get(":name")) {
            (0, Some(_)) => sets(DRAFT, ":name", FieldChange::Remove),
            (_, Some(_)) => sets(DRAFT, ":name", FieldChange::Set(format!("Draft {names}"))),
            (_, None) => adds(DRAFT, ":name", "Draft", None),
        };
        runs_in_draft(film, command);
    };
    let mut pages = vec![title(&film)];
    for change in changes {
        renames(&mut film);
        runs_in_draft(&mut film, change);
        pages.push(title(&film));
    }
    for _ in 0..3 {
        for page in pages.iter().rev().skip(1) {
            renames(&mut film);
            film.undo(0).unwrap();
            assert_eq!(&title(&film), page);
        }
        for page in &pages[1..] {
            renames(&mut film);
            film.redo(0).unwrap();
            assert_eq!(&title(&film), page);
        }
    }
}

#[test]
fn an_edit_of_several_parts_has_a_record_for_each_and_one_step() {
    let mut film = film();
    let commands = vec![
        insert(PLAN, "1 "),
        insert(DRAFT, "2 "),
        adds(PROJECT, "Genre", "Drama", None),
        insert(PLAN, "3 "),
    ];
    let (before, after) = (at(PLAN, 2, 1), at(DRAFT, 1, 2));
    let outcome = film.run(commands.clone(), Origin::Drop, 7, before, after);
    let outcome = outcome.unwrap();
    assert_eq!(heads(&film), ["2 ", "", "3 1 "]);
    assert_eq!((outcome.selection, outcome.version), (Some(after), 2));
    assert_eq!(outcome.notices.len(), 4);

    let records: Vec<Record> = film.records().iter().map(|r| Record::clone(r)).collect();
    assert_eq!(records.len(), 3);
    let step = records[0].step;
    assert!(step.is_some());
    for (n, (record, part)) in records.iter().zip([PLAN, DRAFT, PROJECT]).enumerate() {
        assert_eq!(record.part(), Some(part));
        assert_eq!((record.seq, record.rest), (n as u64, 2 - n as u32));
        assert_eq!((record.step, record.open), (step, DRAFT));
        assert_eq!((record.before, record.after), (before, after));
        assert_eq!((record.origin, record.now_ms), (Origin::Drop, 7));
        assert_eq!(record.base, if part == PROJECT { 0 } else { 1 });
    }
    assert_eq!(
        records[0].commands,
        [&commands[0], &commands[3]].map(Command::clone)
    );
    // One press of Undo takes back all of it, and one of Redo brings it back.
    film.undo(8).unwrap();
    assert_eq!(film.project().fields().get("Genre"), None);
    assert_eq!(heads(&film), ["", "", ""]);
    assert_eq!(film.undo(8), Err(Refusal::Nothing));
    let undone = &film.records()[3..];
    assert!(
        undone
            .iter()
            .all(|r| r.step == step && r.origin == Origin::Undo)
    );
    let rests: Vec<u32> = undone.iter().map(|record| record.rest).collect();
    assert_eq!(rests, [2, 1, 0]);
    film.redo(9).unwrap();
    assert_eq!(heads(&film), ["2 ", "", "3 1 "]);
    assert_eq!(film.records().len(), 9);
}

#[test]
fn an_edit_that_cannot_be_changes_no_part() {
    let mut film = film();
    runs(&mut film, vec![insert(PLAN, "1 ")]);
    film.undo(0).unwrap();
    let here = at(DRAFT, 1, 0);
    let bad = Command::InsertText {
        part: DRAFT,
        at: place(1, 1_000),
        text: "a".to_owned(),
    };
    let new = Document::new(PartId::from_u128(5), small_script());
    let unknown = PartId::from_u128(6);
    let cases = [
        // The last command does not fit, or the place that is to be selected is not there.
        (
            vec![insert(PLAN, "a"), bad],
            here,
            here,
            Refusal::OutOfRange,
        ),
        (
            vec![insert(PLAN, "a"), insert(unknown, "a")],
            here,
            here,
            Refusal::UnknownPart,
        ),
        (
            vec![insert(PLAN, "a"), insert(DRAFT, "a")],
            here,
            at(PLAN, 1, 99),
            Refusal::OutOfRange,
        ),
        (
            vec![insert(PLAN, "a")],
            at(PLAN, 99, 0),
            here,
            Refusal::UnknownParagraph,
        ),
        (
            vec![insert(PLAN, "a")],
            at(unknown, 1, 0),
            here,
            Refusal::UnknownPart,
        ),
        // The project itself has no places.
        (
            vec![insert(PLAN, "a")],
            here,
            at(PROJECT, 1, 0),
            Refusal::NoParagraphs,
        ),
        // Undo could reach it from neither draft.
        (
            vec![insert(DRAFT, "a"), insert(PLAN, "a"), insert(OTHER, "a")],
            here,
            here,
            Refusal::TwoDrafts,
        ),
        // Half of it would be no step.
        (
            vec![insert(PLAN, "a"), rename("a")],
            here,
            here,
            Refusal::NotAlone,
        ),
        (
            vec![add_part(&new, None), insert(new.part(), "a")],
            here,
            here,
            Refusal::NotAlone,
        ),
        (vec![], here, here, Refusal::Nothing),
    ];
    for (n, (commands, before, after, refusal)) in cases.into_iter().enumerate() {
        let so_far = seen(&film);
        let result = film.run(commands, Origin::Menu, 0, before, after);
        assert_eq!(result, Err(refusal), "{n}");
        assert_eq!(seen(&film), so_far, "{n}");
    }
    film.redo(0).unwrap();
    assert_eq!(heads(&film), ["", "", "1 "]);
    // What is no step may change both drafts, and add a part and name it.
    let names = |part| adds(part, ":name", "a", None);
    let commands = vec![
        names(DRAFT),
        add_part(&new, None),
        names(OTHER),
        names(new.part()),
    ];
    film.run(commands, Origin::Menu, 0, here, here).unwrap();
    let last = &film.records()[film.records().len() - 3..];
    assert!(last.iter().all(|record| record.step.is_none()));
    assert_eq!(last[1].commands.len(), 2);
}

#[test]
fn only_a_draft_can_be_open() {
    let mut film = film();
    let unknown = PartId::from_u128(6);
    for (part, refusal) in [
        (PLAN, Refusal::NoDraft),
        (PROJECT, Refusal::NoDraft),
        (unknown, Refusal::UnknownPart),
    ] {
        assert_eq!(film.open_draft(part), Err(refusal));
        assert_eq!(film.draft(), DRAFT);
        let project = film.project().clone();
        assert_eq!(
            Session::of_project(project.clone(), part).err(),
            Some(refusal)
        );
        let mut past = Past::of_project(project.clone(), OTHER, true).unwrap();
        assert_eq!(past.open_draft(part), Err(refusal));
        assert_eq!(past.document().part(), OTHER);
        assert_eq!(Past::of_project(project, part, true).err(), Some(refusal));
    }
}

/// Every record says which draft was open, also when it changes another part.
#[test]
fn every_record_names_the_open_draft() {
    let mut film = film();
    film.open_draft(OTHER).unwrap();
    runs(&mut film, vec![insert(PLAN, "1 ")]);
    film.open_draft(DRAFT).unwrap();
    film.undo(0).unwrap();
    runs(&mut film, vec![insert(OTHER, "2 ")]);
    film.open_draft(OTHER).unwrap();
    runs_in_draft(&mut film, rename("Movie"));
    let open: Vec<PartId> = film.records().iter().map(|record| record.open).collect();
    assert_eq!(open, [OTHER, DRAFT, DRAFT, OTHER]);
}

/// Undo gives back the selection from before, unless it is in a draft that is not open, or no longer there. Then the
/// cursor stays where it is.
#[test]
fn the_selection_is_given_back_only_where_it_can_be() {
    let mut film = film();
    // The writer stands in the first draft while the plan changes.
    let here = at(DRAFT, 3, 2);
    let edit = vec![insert(PLAN, "1 ")];
    film.run(edit, Origin::Menu, 0, here, here).unwrap();
    assert_eq!(film.undo(0).unwrap().selection, Some(here));
    assert_eq!(film.redo(0).unwrap().selection, Some(here));
    film.open_draft(OTHER).unwrap();
    assert_eq!(film.undo(0).unwrap().selection, None);
    // The paragraph goes away. Because that is in another draft, the step in the plan is not affected.
    let delete = Command::DeleteParas {
        part: DRAFT,
        ids: vec![id(3)],
    };
    film.redo(0).unwrap();
    runs(&mut film, vec![delete]);
    film.undo(0).unwrap();
    film.open_draft(DRAFT).unwrap();
    assert_eq!(film.redo(0).unwrap().selection, None);
    assert_eq!(heads(&film)[2], "1 ");
    // Whoever writes in the plan gets the place in the plan, whatever draft is open.
    let there = at(PLAN, 2, 1);
    let edit = vec![insert(PLAN, "2 ")];
    film.run(edit, Origin::Menu, 0, there, there).unwrap();
    film.open_draft(OTHER).unwrap();
    assert_eq!(film.undo(0).unwrap().selection, Some(there));
}

/// Backspace has joined two paragraphs, and Enter gives the second one back. In a copy with the same IDs it does not.
#[test]
fn enter_gives_a_paragraph_back_only_where_it_was_joined() {
    for part in [PLAN, OTHER] {
        let mut film = film();
        let (seam, start) = (place(3, 7), place(4, 0));
        let mut types = |part, start, end, text| {
            let spot = Selection::cursor(end).within(part);
            let typed = film.replace_range_from(spot, start, end, text, Origin::Typing, 0);
            typed.unwrap();
        };
        types(PLAN, seam, start, "");
        types(part, seam, seam, "\n");
        let document = film.project().document(part).unwrap();
        let ids: Vec<ParaId> = document.paragraphs().iter().map(|para| para.id).collect();
        assert!(ids.contains(&id(4)));
        assert_eq!(ids.len(), if part == PLAN { 4 } else { 5 });
    }
}

/// A project with some of everything: done, undone and set aside, over several parts and with either draft open.
fn busy_film() -> Session {
    let mut film = film();
    runs(&mut film, vec![insert(DRAFT, "1 ")]);
    runs(&mut film, vec![insert(PLAN, "2 "), insert(DRAFT, "2 ")]);
    film.undo(0).unwrap();
    film.open_draft(OTHER).unwrap();
    // This sets the last one aside, because the plan is always in reach.
    runs(&mut film, vec![insert(OTHER, "3 ")]);
    runs_in_draft(&mut film, rename("Movie"));
    runs(&mut film, vec![insert(PLAN, "4 "), insert(OTHER, "4 ")]);
    runs(&mut film, vec![insert(OTHER, "5 ")]);
    film.undo(0).unwrap();
    film.undo(0).unwrap();
    film
}

#[test]
fn a_whole_project_goes_on_from_its_records() {
    let mut film = busy_film();
    let mut same = Session::resume(read_back(&film));
    assert_eq!(set_aside(&film), [false, true, false, false, false]);
    for part in [DRAFT, OTHER] {
        film.open_draft(part).unwrap();
        same.open_draft(part).unwrap();
        assert_eq!(
            (same.project(), same.labels()),
            (film.project(), film.labels())
        );
        let ids = |film: &Session| -> Vec<_> {
            let steps = film.steps();
            steps
                .iter()
                .map(|step| (step.id(), step.is_set_aside()))
                .collect()
        };
        assert_eq!(ids(&same), ids(&film));
        for undo in [true, true, false, false, false, false, true] {
            let press = |film: &mut Session| if undo { film.undo(0) } else { film.redo(0) };
            assert_eq!(press(&mut same), press(&mut film));
        }
    }
    // Without the open draft in its records a session could not tell which step was meant.
    let mut past = Past::of_project(self::film().project().clone(), DRAFT, true).unwrap();
    let wrong = film.records().iter().find_map(|record| {
        let mut record = Record::clone(record);
        if record.origin == Origin::Undo && record.open == OTHER {
            record.open = DRAFT;
        }
        past.add(record).err()
    });
    assert_eq!(wrong, Some(Misfit::Step));
}

/// A crash can leave an edit of several parts without its last records. They must not do half of it.
#[test]
fn a_piece_of_an_edit_does_nothing() {
    let mut film = film();
    runs(&mut film, vec![insert(DRAFT, "1 ")]);
    runs(
        &mut film,
        vec![
            insert(PLAN, "2 "),
            insert(OTHER, "2 "),
            adds(PROJECT, "Genre", "", None),
        ],
    );
    runs(&mut film, vec![insert(DRAFT, "3 ")]);
    let records: Vec<Record> = film.records().iter().map(|r| Record::clone(r)).collect();
    let start = self::film();
    let read = |count: usize| {
        let mut past = Past::of_project(start.project().clone(), DRAFT, true).unwrap();
        for record in &records[..count] {
            past.add(record.clone()).unwrap();
        }
        past
    };
    for (count, waiting) in [(1, 0), (2, 1), (3, 2), (4, 0), (5, 0)] {
        let past = read(count);
        assert_eq!(past.waiting(), waiting);
        let plan = past.project().document(PLAN).unwrap();
        assert_eq!(plan.version(), if count < 4 { 1 } else { 2 });
    }
    type Spoil = fn(&mut Record, &Record);
    let spoil: [Spoil; 9] = [
        |record, _| record.rest += 1,
        |record, _| record.rest -= 1,
        |record, _| record.seq += 1,
        |record, _| record.now_ms += 1,
        |record, _| record.origin = Origin::Drop,
        |record, _| record.step = None,
        |record, _| record.open = OTHER,
        |record, _| record.after = record.after.selection.within(DRAFT),
        // Two for the same part.
        |record, last| record.commands.clone_from(&last.commands),
    ];
    for (n, spoil) in spoil.into_iter().enumerate() {
        let mut past = read(2);
        let mut bad = records[2].clone();
        spoil(&mut bad, &records[1]);
        assert_eq!(past.add(bad), Err(Misfit::Torn), "{n}");
        // The next edit does not come before this one is whole.
        assert_eq!(past.add(records[4].clone()), Err(Misfit::Torn));
        assert_eq!(past.waiting(), 1);
        for record in &records[2..] {
            past.add(record.clone()).unwrap();
        }
        assert_eq!(past.project(), film.project());
    }
    // The last record does not fit, so nothing has happened, and the right one can still come.
    let mut past = read(3);
    let mut bad = records[3].clone();
    bad.commands
        .push(sets(PROJECT, "Author", FieldChange::Remove));
    assert_eq!(past.add(bad), Err(Misfit::Refused(Refusal::UnknownField)));
    assert_eq!((past.waiting(), past.project()), (2, read(2).project()));
    past.add(records[3].clone()).unwrap();
    // The last record will never come. Without the others the project is what it was before this edit.
    let mut past = read(3);
    past.drop_waiting();
    assert_eq!((past.waiting(), past.project()), (0, read(1).project()));
    for record in &records[1..] {
        past.add(record.clone()).unwrap();
    }
    assert_eq!(past.project(), film.project());
    // Nothing can follow a stretch that ends in the middle of an edit.
    let newer = |n: usize| Past::of_project(read(n).project().clone(), DRAFT, false).unwrap();
    assert_eq!(newer(1).put_before(read(2)), Err(Misfit::Version));
    newer(1).put_before(read(1)).unwrap();
}

/// A stretch that begins anew somewhere is the same as one that has never begun before, and so is one that goes on behind
/// an edit that does not fit, or behind a document that was put in place.
#[test]
fn a_stretch_that_begins_anew_knows_nothing_of_before() {
    let film = busy_film();
    let start = self::film().project().clone();
    let records = film.records();
    let read = |past: &mut Past, records: &[Arc<Record>]| {
        for record in records {
            // A step from before may be taken back, but nobody can write in one.
            if past.add(Record::clone(record)).is_err() {
                past.take_in(std::slice::from_ref(record)).unwrap();
            }
        }
    };
    // A clone does not take over what is counted and remembered only to be quick.
    let said = |past: &Past| format!("{:?}", past.clone());
    let begins = |project: &Project| Past::of_project(project.clone(), DRAFT, false).unwrap();
    let ends = (0..records.len()).filter(|n| records[*n].rest == 0);
    for end in ends.map(|n| n + 1) {
        let mut past = Past::of_project(start.clone(), DRAFT, true).unwrap();
        read(&mut past, &records[..end]);
        let project = past.project().clone();
        let mut expected = begins(&project);
        past.begin_anew();
        assert_eq!(said(&past), said(&expected));
        read(&mut past, &records[end..]);
        read(&mut expected, &records[end..]);
        assert_eq!(said(&past), said(&expected));
        assert_eq!(past.clone().into_project(), *film.project());

        // The plan is put back to what it was here. The edits since then are not in it any more.
        let plan = project.document(PLAN).unwrap();
        past.restore_document(plan.clone()).unwrap();
        let mut project = film.project().clone();
        project.restore_document(plan.clone()).unwrap();
        assert_eq!(said(&past), said(&begins(&project)));
    }
    // It begins where older stretches lead to, also when one of them has been put before it.
    let half = records.len() / 2;
    let half = half
        + records[half..]
            .iter()
            .position(|one| one.rest == 0)
            .unwrap()
        + 1;
    let mut older = Past::of_project(start.clone(), DRAFT, true).unwrap();
    read(&mut older, &records[..half]);
    let mut past = begins(older.project());
    records[half..]
        .iter()
        .for_each(|record| past.add(Record::clone(record)).unwrap());
    past.put_before(older).unwrap();
    past.begin_anew();
    assert_eq!(said(&past), said(&begins(film.project())));

    // Without an edit that is missing nothing of the next one is done, and the steps stay.
    let mut past = Past::of_project(start, DRAFT, true).unwrap();
    past.add(Record::clone(&records[0])).unwrap();
    let before = said(&past);
    assert!(past.take_in(&records[..1]).is_err());
    let itself = Document::new(PROJECT, vec![]);
    assert_eq!(past.restore_document(itself), Err(Refusal::DuplicatePart));
    assert_eq!(said(&past), before);
}

/// When others are missing, what is left of a history can still be told by its commands and versions.
#[test]
fn an_edit_can_be_taken_in_without_its_step_and_what_was_selected() {
    let film = busy_film();
    let start = self::film().project().clone();
    let mut edits: Vec<Vec<Arc<Record>>> = vec![vec![]];
    for record in film.records() {
        let last = edits.len() - 1;
        edits[last].push(Arc::clone(record));
        if record.rest == 0 {
            edits.push(vec![]);
        }
    }
    assert_eq!(edits.pop(), Some(vec![]));
    let mut project = start.clone();
    for edit in &mut edits {
        // Nobody has made these steps, and there is no such place.
        for record in edit.iter_mut() {
            let record = Arc::make_mut(record);
            record.step = record.step.map(|step| StepId { number: 99, ..step });
            (record.before, record.after) = (at(OTHER, 99, 9), at(PLAN, 98, 9));
        }
        project.take_in(edit).unwrap();
    }
    assert_eq!(project, *film.project());
    assert_eq!(project.versions(), film.project().versions());
    for part in [PROJECT, DRAFT, PLAN] {
        assert_eq!(project.version_of(part), Some(project.versions()[&part]));
    }
    assert_eq!(project.version_of(PartId::from_u128(1)), None);

    // The same project can be put together from its documents and from what it says about itself.
    let (version, fields) = (project.version(), project.fields().clone());
    let documents: Vec<Document> = project.clone().into_documents().collect();
    let again = Project::restore(PROJECT, version, fields, documents).unwrap();
    assert_eq!((&again, again.versions()), (&project, project.versions()));

    // The second edit changes two parts. All of it happens or nothing.
    let mut before = start;
    before.take_in(&edits[0]).unwrap();
    let refused = |spoil: &dyn Fn(&mut Vec<Arc<Record>>), misfit| {
        let mut edit = edits[1].clone();
        assert_eq!(edit.len(), 2);
        spoil(&mut edit);
        let mut now = before.clone();
        assert_eq!(now.take_in(&edit), Err(misfit));
        assert_eq!((&now, now.versions()), (&before, before.versions()));
    };
    refused(
        &|edit| Arc::make_mut(&mut edit[1]).base += 1,
        Misfit::Version,
    );
    refused(
        &|edit| Arc::make_mut(&mut edit[1]).commands.clear(),
        Misfit::Empty,
    );
    refused(&|edit| edit[1] = Arc::clone(&edit[0]), Misfit::Torn);
    let foreign = |edit: &mut Vec<Arc<Record>>| {
        let command = edit[0].commands[0].clone();
        Arc::make_mut(&mut edit[1]).commands.push(command);
    };
    refused(&foreign, Misfit::Torn);
    let unknown = |edit: &mut Vec<Arc<Record>>| {
        let part = edit[1].part().unwrap();
        let remove = sets(part, "Author", FieldChange::Remove);
        Arc::make_mut(&mut edit[1]).commands.push(remove);
    };
    refused(&unknown, Misfit::Refused(Refusal::UnknownField));
}

/// What no session makes is not read back either.
#[test]
fn a_history_with_wrong_steps_is_refused() {
    let mut film = film();
    runs(&mut film, vec![insert(DRAFT, "1 ")]);
    let good = Record::clone(&film.records()[0]);
    let start = self::film();
    let add = |record: Record| {
        let mut past = Past::of_project(start.project().clone(), DRAFT, true).unwrap();
        let added = past.add(record);
        assert_eq!(past.project() == start.project(), added.is_err());
        added
    };
    let with = |change: &dyn Fn(&mut Record)| {
        let mut record = good.clone();
        change(&mut record);
        add(record)
    };
    let base = |record: &mut Record, part: PartId, command: Command| {
        let document = start.project().document(part).map(Document::version);
        record.base = document.unwrap_or_default();
        record.commands = vec![command];
    };
    assert_eq!(with(&|_| {}), Ok(()));
    // Our own fields and new parts are no steps.
    let own = |record: &mut Record| base(record, PROJECT, rename("Movie"));
    assert_eq!(with(&own), Err(Misfit::Step));
    let without_step = |record: &mut Record| {
        own(record);
        record.step = None;
    };
    assert_eq!(with(&without_step), Ok(()));
    let new = Document::new(PartId::from_u128(5), small_script());
    let part = |record: &mut Record| base(record, new.part(), add_part(&new, None));
    assert_eq!(with(&part), Err(Misfit::Step));
    let unknown = |record: &mut Record| base(record, new.part(), insert(new.part(), "a"));
    let refused = Err(Misfit::Refused(Refusal::UnknownPart));
    assert_eq!(with(&unknown), refused);
    // One record is about one part.
    let mixed = |record: &mut Record| record.commands.push(insert(PLAN, "a"));
    assert_eq!(with(&mixed), Err(Misfit::Torn));
    assert_eq!(with(&|record| record.commands.clear()), Err(Misfit::Empty));
    // The open draft is one.
    let no_draft = Err(Misfit::Refused(Refusal::NoDraft));
    assert_eq!(with(&|record| record.open = PLAN), no_draft);
    assert_eq!(
        with(&|record| record.before.part = PROJECT),
        Err(Misfit::Selection)
    );
    // A step in two drafts could never be undone.
    let mut two = Past::of_project(start.project().clone(), DRAFT, true).unwrap();
    let mut first = good.clone();
    first.rest = 1;
    let mut last = good.clone();
    base(&mut last, OTHER, insert(OTHER, "1 "));
    last.seq += 1;
    two.add(first).unwrap();
    assert_eq!(two.add(last), Err(Misfit::Refused(Refusal::TwoDrafts)));
    // Undo of what is in another draft than the open one.
    film.undo(0).unwrap();
    let mut undo = Record::clone(&film.records()[1]);
    let mut past = Past::of_project(start.project().clone(), DRAFT, true).unwrap();
    past.add(good.clone()).unwrap();
    undo.open = OTHER;
    assert_eq!(past.add(undo.clone()), Err(Misfit::Step));
    undo.open = DRAFT;
    past.add(undo).unwrap();
    // Nor of one that changed the plan and another draft than the open one.
    let mut film = self::film();
    film.open_draft(OTHER).unwrap();
    runs(&mut film, vec![insert(PLAN, "1 "), insert(OTHER, "1 ")]);
    film.undo(0).unwrap();
    let mut past = Past::of_project(start.project().clone(), DRAFT, true).unwrap();
    let mut undo: Vec<Record> = film.records().iter().map(|r| Record::clone(r)).collect();
    for record in undo.drain(..2) {
        past.add(record).unwrap();
    }
    let mut wrong = past.clone();
    let from_the_draft = undo.iter().map(|record| Record {
        open: DRAFT,
        ..record.clone()
    });
    let added = from_the_draft.map(|record| wrong.add(record));
    assert_eq!(added.last(), Some(Err(Misfit::Step)));
    undo.into_iter()
        .for_each(|record| past.add(record).unwrap());
    // Typing goes on only with the same draft open.
    let mut film = self::film();
    types(&mut film, PLAN, 0, 0);
    assert!(types(&mut film, PLAN, 1, 1));
    let mut past = Past::of_project(start.project().clone(), DRAFT, true).unwrap();
    let [first, second] = [0, 1].map(|n| Record::clone(&film.records()[n]));
    past.add(first).unwrap();
    let wrong = Record {
        open: OTHER,
        ..second.clone()
    };
    assert_eq!(past.add(wrong), Err(Misfit::Step));
    past.add(second).unwrap();
}

/// What comes before a stretch may be lost. An undo in it tells the whole of its step all the same, part by part.
#[test]
fn a_step_that_only_its_undo_tells_of_can_be_redone() {
    let mut film = film();
    let commands = vec![
        insert(PLAN, "1 "),
        insert(DRAFT, "2 "),
        adds(PROJECT, "Genre", "Drama", None),
    ];
    runs(&mut film, commands);
    let after = film.project().clone();
    film.undo(0).unwrap();
    let mut past = Past::of_project(after.clone(), DRAFT, false).unwrap();
    for record in &film.records()[3..] {
        past.add(Record::clone(record)).unwrap();
    }
    let mut same = Session::resume(past);
    assert!(same.wants_older());
    same.give_up_older();
    let told = |film: &Session| -> Vec<(Option<PartId>, u32, Vec<Command>)> {
        let steps = film.steps();
        let records = steps[0].records().iter();
        records
            .map(|record| (record.part(), record.rest, record.commands.clone()))
            .collect()
    };
    assert_eq!(told(&same), told(&film));
    // Once it is given up, it stays so.
    let mut older = Past::of_project(self::film().project().clone(), DRAFT, true).unwrap();
    for record in &film.records()[..3] {
        older.add(Record::clone(record)).unwrap();
    }
    assert_eq!(same.add_older(older), Err(Misfit::Version));
    assert_eq!(same.steps().len(), 1);
    same.redo(0).unwrap();
    assert_eq!(same.project(), &after);
}

/// Everything before a point is let go in every part, and what is left still goes back and forth.
#[test]
fn a_project_forgets_what_came_before_a_point() {
    let mut film = busy_film();
    let point: BTreeMap<PartId, u64> = [(DRAFT, 2), (OTHER, 1), (PLAN, 1), (PROJECT, 0)].into();
    let words = |film: &Session| -> Vec<Vec<Command>> {
        let steps = film.steps();
        steps
            .iter()
            .map(|step| step.commands().cloned().collect())
            .collect()
    };
    let before = words(&film);
    let records = film.records().len();
    film.forget_before_point(&point);
    // The first step was made before it. The second was made after it.
    assert_eq!(words(&film), before[1..]);
    assert_eq!(film.records().len(), records - 1);
    assert_eq!(
        (film.start_of(DRAFT), film.start_of(OTHER), film.start()),
        (2, 1, 1)
    );
    assert!(!film.wants_older());
    film.open_draft(DRAFT).unwrap();
    assert_eq!(film.undo(0), Err(Refusal::Nothing));
    assert_eq!(heads(&film)[0], "1 ");
    film.open_draft(OTHER).unwrap();
    film.redo(0).unwrap();
    film.redo(0).unwrap();
    assert_eq!(heads(&film), ["1 ", "5 4 3 ", "4 "]);
    // Now the step in both parts is old, and with it goes the one that builds on it.
    film.undo(0).unwrap();
    film.undo(0).unwrap();
    let project = film.project();
    let versions = project.documents().map(|own| (own.part(), own.version()));
    let versions = versions.chain([(PROJECT, project.version())]);
    let now: BTreeMap<PartId, u64> = versions.collect();
    runs(&mut film, vec![insert(DRAFT, "6 ")]);
    film.forget_before_point(&now);
    assert_eq!(words(&film), [[insert(DRAFT, "6 ")]]);
    assert_eq!(
        film.labels(),
        Labels {
            undo: None,
            redo: None
        }
    );
    assert_eq!(film.records().len(), 1);
}
