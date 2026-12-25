// SPDX-License-Identifier: GPL-3.0-or-later
//! A project of several drafts that is kept while someone writes: when there are points, what they cost, and that
//! damage in one part leaves the others whole.
mod common;

use std::collections::BTreeSet;
use std::path::Path;

use common::core::{DRAFT, Writer, add_part, para};
use common::desk::{Desk, LONG, opens, quick};
use common::{drafts_of, left_behind};
use ecrit_core::{Document, Origin, ParaKind, PartId, Project};
use ecrit_store::history::Fault;
use ecrit_store::history::folder::Folder;
use ecrit_store::history::keeper::Pace;
use ecrit_store::history::open::Findings;

/// One number from a copy of the file, which the keeper has open.
fn number(desk: &Desk, query: &str) -> u64 {
    let left = left_behind(desk.folder.path());
    let conn = rusqlite::Connection::open(left.path().join("history-1.db")).unwrap();
    let number: i64 = conn.query_row(query, [], |row| row.get(0)).unwrap();
    number.unsigned_abs()
}

/// After which edits there is a point.
fn points(desk: &Desk) -> Vec<u64> {
    let points = |history: &ecrit_store::history::open::History| history.database().points();
    let points = desk.keeper.ask(LONG, points).unwrap().unwrap();
    points.into_iter().map(|(after, _)| after).collect()
}

/// Changes a file that nobody has open.
fn changes(history: &Path, change: &str, part: PartId) -> usize {
    let conn = rusqlite::Connection::open(history).unwrap();
    let changed = conn.execute(change, [part.to_string()]);
    changed.unwrap()
}

/// There is one at every opening and one after so many edits. Whoever only looks at a script leaves none.
#[test]
fn a_point_comes_when_it_is_due_and_never_without_an_edit() {
    let pace = Pace {
        copy_every: 50,
        ..quick()
    };
    let mut desk = Desk::of_film("due", 11, pace);
    for _ in 0..12 {
        desk.writes(20);
        desk.flush().unwrap();
        desk.keeper.ask(LONG, |_| {}).unwrap();
    }
    let newest = desk.standing().handed_over;
    let due = points(&desk);
    let far = due.windows(2).map(|pair| pair[1] - pair[0]);
    assert_eq!(due[0], 0);
    // What is handed over together is written together, and an edit of several parts is not cut.
    assert!(far.clone().all(|far| (50..80).contains(&far)), "{due:?}");
    assert!(
        newest - due[due.len() - 1] < 80 && due.len() >= 4,
        "{due:?}"
    );

    desk.reopens(pace);
    let opened = points(&desk);
    assert_eq!(opened[..due.len()], due);
    assert_eq!(opened[due.len()..], [newest]);
    // The draft that is open is noted without a new point.
    for draft in drafts_of(&desk.first).into_iter().rev() {
        desk.writer.session.open_draft(draft).unwrap();
        desk.reopens(pace);
        assert_eq!(points(&desk), opened);
        desk.kept = None;
        let resumed = desk.keeper.resume(None, LONG).unwrap().unwrap();
        assert_eq!(resumed.session.draft(), draft);
        drop(resumed);
        desk.resumes();
        // Trouble would be over by now, and all of it would be in a new file.
        let standing = desk.standing();
        assert_eq!((standing.troubles, standing.last_trouble), (0, None));
    }
    desk.close_and_check();
}

/// Someone writes in one draft of many. What that takes on the disk does not go up with every draft that is there.
#[test]
fn thirty_other_drafts_cost_nothing_while_one_is_written_in() {
    let pace = Pace {
        copy_every: 100,
        ..quick()
    };
    let costs = [0, 30].map(|others| {
        let script: Vec<_> = (1..=400)
            .map(|n| {
                para(
                    n,
                    ParaKind::Action,
                    &format!("Rain on day {n}. {}", n * n * 7_919),
                )
            })
            .collect();
        let mut project = Project::of(Document::new(DRAFT, script.clone()));
        for n in 0..others {
            let part = PartId::from_u128(0xf00 + n);
            let command = add_part(&Document::new(part, script.clone()), Some(DRAFT));
            project.apply(&command).unwrap();
        }
        let mut desk = Desk::of_project("others", pace, project, DRAFT);
        desk.flush().unwrap();
        let bytes = "SELECT (SELECT sum(length(data)) FROM copies)";
        let before = number(&desk, bytes);
        for _ in 0..4 {
            for _ in 0..200 {
                desk.writer.types("a");
            }
            desk.hand_over();
            desk.flush().unwrap();
            desk.reopens(pace);
        }
        let points = points(&desk).len() as u64;
        assert!(points >= 5, "{points}");
        let copies = number(&desk, "SELECT count(*) FROM copies");
        assert_eq!(copies, 1 + others as u64 + points - 1);
        let listed = number(&desk, "SELECT max(length(data)) FROM points");
        let written = number(&desk, bytes) - before;
        desk.close_and_check();
        (written / (points - 1), listed)
    });
    let [(alone, _), (among_others, listed)] = costs;
    // Each new copy is of the draft that was changed. How many letters are in it depends on when it was due.
    assert!(
        alone.abs_diff(among_others) < alone / 50,
        "{alone} {among_others}"
    );
    // The point has a line for each document.
    assert!(listed < 1_500, "{listed} bytes");
}

/// Nothing of one draft can be read any more. Everything else is there, and the app goes on with it.
#[test]
fn a_draft_that_is_gone_takes_nothing_with_it() {
    let mut desk = Desk::of_film("gone", 13, quick());
    desk.writes(120);
    let drafts = drafts_of(&desk.first);
    let gone = drafts[1];
    // The one that is open is another one.
    desk.writer.session.open_draft(drafts[0]).unwrap();
    desk.writer = Writer::of(desk.writer.session);
    desk.writer.put("Here", Origin::Paste).unwrap();
    desk.hand_over();
    desk.kept = None;
    desk.keeper.close(LONG).unwrap();
    std::fs::remove_file(desk.folder.second_copy()).unwrap();
    let change = "UPDATE copies SET data = x'00' WHERE part = ?1";
    assert!(changes(&desk.folder.history(1), change, gone) > 0);

    desk.keeper = opens(&desk.folder, quick(), &desk.bell).unwrap();
    let mut resumed = desk.keeper.resume(None, LONG).unwrap().unwrap();
    assert!(resumed.is_older);
    assert_eq!(resumed.session.draft(), drafts[0]);
    let read = resumed.session.project();
    let whole = desk.writer.session.project();
    assert!(read.document(gone).is_none());
    assert_eq!(read.fields(), whole.fields());
    for document in whole.documents().filter(|own| own.part() != gone) {
        assert_eq!(read.document(document.part()), Some(document));
    }
    let found = desk.keeper.found().findings;
    assert!(found.damaged.is_some(), "{found:?}");
    assert_eq!(found.missing, [gone].into());
    assert_eq!(found.older, [].into());
    assert!(
        found.lost.is_empty(),
        "every edit is still there: {found:?}"
    );

    // The writer has seen it and goes on.
    desk.keeper.acknowledge(&found).unwrap();
    resumed.session.open_draft(drafts[2]).unwrap();
    desk.writer = Writer::of(resumed.session);
    desk.kept = Some(resumed.kept);
    desk.writer.put("There", Origin::Paste).unwrap();
    let last = desk.writer.session.records().last().unwrap();
    desk.kept.as_ref().unwrap().hand_over(last).unwrap();
    desk.kept = None;
    desk.keeper.close(LONG).unwrap();
    desk.keeper = opens(&desk.folder, quick(), &desk.bell).unwrap();
    assert_eq!(desk.keeper.found().findings, Findings::default());
    let resumed = desk.keeper.resume(None, LONG).unwrap().unwrap();
    assert!(!resumed.is_older);
    assert_eq!(resumed.session.project(), desk.writer.session.project());
    drop(resumed);
    assert!(desk.keeper.resume(Some(gone), LONG).unwrap().is_none());
    desk.keeper.close(LONG).unwrap();
}

/// An edit changed several parts, and the row about the last of them is gone. It is told like any other lost edit.
#[test]
fn an_edit_that_lost_its_end_is_told_and_nothing_of_it_is_there() {
    let mut desk = Desk::of_film("half", 17, quick());
    desk.writes(20);
    let (first, newest) = loop {
        desk.writes(1);
        let newest = desk.standing().handed_over;
        let first = (1..=newest).find(|n| desk.end(*n) == newest).unwrap();
        if first < newest {
            break (first, newest);
        }
    };
    let before = desk.before(first);
    // The app is killed, so nothing has been packed since.
    desk.flush().unwrap();
    let left = left_behind(desk.folder.path());
    let folder = Folder::new(left.path());
    let conn = rusqlite::Connection::open(folder.history(1)).unwrap();
    let gone = conn.execute("DELETE FROM records WHERE id = ?1", [newest as i64]);
    assert_eq!(gone, Ok(1));
    drop(conn);
    let keeper = opens(&folder, quick(), &desk.bell).unwrap();
    let resumed = keeper.resume(None, LONG).unwrap().unwrap();
    assert!(resumed.is_older);
    assert_eq!(resumed.session.project(), &before);
    let found = keeper.found().findings;
    assert!(found.lost.runs().contains(&(first, newest)), "{found:?}");
    // They are named, also those that the edit was to add.
    let changed = desk.handed[first as usize - 1..].iter();
    let changed: BTreeSet<_> = changed.map(|(_, own)| own.part().unwrap()).collect();
    let named: BTreeSet<_> = found.older.union(&found.missing).copied().collect();
    assert_eq!(named, changed);
    keeper.close(LONG).unwrap();
}

/// Nothing of a draft was written since its last copy but what can be read, and one edit before that is gone.
#[test]
fn a_draft_that_is_older_than_it_was_is_named() {
    let mut desk = Desk::of_film("older", 27, quick());
    let drafts = drafts_of(&desk.first);
    for (draft, text) in [(1, "One"), (1, "Two"), (0, "Three")] {
        desk.writer.session.open_draft(drafts[draft]).unwrap();
        desk.writer = Writer::of(desk.writer.session);
        desk.writer.put(text, Origin::Paste).unwrap();
        desk.hand_over();
    }
    desk.flush().unwrap();
    let left = left_behind(desk.folder.path());
    let folder = Folder::new(left.path());
    let conn = rusqlite::Connection::open(folder.history(1)).unwrap();
    assert_eq!(conn.execute("DELETE FROM records WHERE id = 1", []), Ok(1));
    drop(conn);
    let keeper = opens(&folder, quick(), &desk.bell).unwrap();
    let resumed = keeper.resume(None, LONG).unwrap().unwrap();
    assert!(resumed.is_older);
    let (read, whole) = (resumed.session.project(), desk.writer.session.project());
    assert_eq!(read.document(drafts[1]), desk.first.document(drafts[1]));
    assert_eq!(read.document(drafts[0]), whole.document(drafts[0]));
    let found = keeper.found().findings;
    assert_eq!(found.older, [drafts[1]].into());
    assert_eq!(found.missing, [].into());
    keeper.close(LONG).unwrap();
}

/// The copy that a point lists is gone, and the edits lead to the same words from an older one. So nothing is lost, and
/// there is a new copy at once: every opening would have to go that way otherwise.
#[test]
fn a_copy_that_is_gone_is_made_again() {
    let mut desk = Desk::of_film("again", 29, quick());
    let draft = drafts_of(&desk.first)[1];
    desk.writer.session.open_draft(draft).unwrap();
    desk.writer = Writer::of(desk.writer.session);
    desk.writer.put("One", Origin::Paste).unwrap();
    desk.hand_over();
    desk.reopens(quick());
    desk.kept = None;
    desk.keeper.close(LONG).unwrap();
    std::fs::remove_file(desk.folder.second_copy()).unwrap();
    let change = "DELETE FROM copies WHERE part = ?1 AND after_id > 0";
    assert_eq!(changes(&desk.folder.history(1), change, draft), 1);

    desk.keeper = opens(&desk.folder, quick(), &desk.bell).unwrap();
    let resumed = desk.keeper.resume(None, LONG).unwrap().unwrap();
    assert!(!resumed.is_older);
    assert_eq!(resumed.session.project(), desk.writer.session.project());
    desk.flush().unwrap();
    let start = |history: &ecrit_store::history::open::History| {
        let stretch = history.database().stretch(1, None).unwrap().unwrap();
        (stretch.start(), stretch.is_damaged())
    };
    assert_eq!(desk.keeper.ask(LONG, start), Ok((1, false)));
    drop(resumed);
    desk.keeper.close(LONG).unwrap();
}

/// A session has the whole project, so there is only one, whichever draft is asked for.
#[test]
fn a_project_is_open_only_once() {
    let mut desk = Desk::of_film("once", 33, quick());
    desk.writes(20);
    let open = Fault::Misuse("The project is open already.");
    for draft in drafts_of(&desk.first).into_iter().map(Some).chain([None]) {
        assert_eq!(desk.keeper.resume(draft, LONG).err(), Some(open.clone()));
    }
    let other = ecrit_core::Session::new(vec![]);
    assert_eq!(desk.keeper.begin(&other).err(), Some(open));
    // The one that is open is as good as before.
    desk.writes(20);
    desk.close_and_check();
}

/// What is written in a draft next would follow from nothing if it were left out while the project is open.
#[test]
fn a_draft_is_only_left_out_while_the_project_is_closed() {
    let mut desk = Desk::of_film("left-out", 19, quick());
    desk.writes(60);
    let drafts = drafts_of(desk.writer.session.project());
    let open = desk.writer.session.draft();
    let out = *drafts.iter().find(|draft| **draft != open).unwrap();
    let until = desk.standing().handed_over;
    let refused = desk.keeper.erase(until, &[out], LONG);
    assert!(matches!(refused, Err(Fault::Misuse(_))), "{refused:?}");
    desk.kept = None;
    let erased = desk.keeper.erase(until, &[out], LONG).unwrap();
    assert!(!erased.versions.contains_key(&out));
    assert!(desk.keeper.resume(Some(out), LONG).unwrap().is_none());
    let resumed = desk.keeper.resume(None, LONG).unwrap().unwrap();
    assert!(!resumed.is_older);
    let left: Vec<PartId> = drafts_of(resumed.session.project());
    assert_eq!(
        left,
        drafts
            .into_iter()
            .filter(|own| *own != out)
            .collect::<Vec<_>>()
    );
    desk.keeper.close(LONG).unwrap();
}
