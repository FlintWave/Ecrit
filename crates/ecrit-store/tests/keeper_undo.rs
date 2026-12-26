// SPDX-License-Identifier: GPL-3.0-or-later
//! Undo that reaches what was written long ago, read back by the threads while someone goes on, and what
//! happens when it cannot be read.
mod common;

use std::time::Duration;

use common::desk::{Desk, Does, LONG, older, opens, quick};
use common::{drafts_of, known, left_behind};
use ecrit_core::{Origin, PartId, Refusal};
use ecrit_store::history::Fault;
use ecrit_store::history::folder::Folder;
use ecrit_store::history::keeper::{Keeping, Pace};
use ecrit_store::history::open::History;
use ecrit_store::history::rows::FileState;

/// Points are close together, so that every part of the history is small.
fn small() -> Pace {
    Pace {
        copy_every: 150,
        pack: 40,
        known: 400,
        ..quick()
    }
}

/// A project of one draft, or of several parts.
fn desk(name: &str, seed: u64, pace: Pace, is_film: bool) -> Desk {
    match is_film {
        true => Desk::of_film(name, seed, pace),
        false => Desk::new(name, seed, pace),
    }
}

/// A project with a long history, of which only the last part is known.
fn long_ago(name: &str, seed: u64, is_film: bool) -> Desk {
    let mut desk = desk(name, seed, small(), is_film);
    for _ in 0..3 {
        desk.writes(800);
        desk.flush().unwrap();
        desk.reopens(small());
    }
    desk
}

#[test]
fn undo_goes_back_to_the_first_edit_ever_made() {
    for is_film in [false, true] {
        let mut desk = long_ago("undo", 1, is_film);
        let session = &desk.writer.session;
        let first = desk.first.version_of(session.draft()).unwrap_or(1);
        assert!(session.start() > first, "all of it is known already");
        let (_, why) = desk.undoes_all();
        assert_eq!(why, None);
        assert!(desk.is_undone(desk.writer.session.project()));
        // All of that undoing is in the history too, and redo is still there.
        let session = &mut desk.writer.session;
        let mut redone = session.redo(1);
        if let Err(Refusal::OtherDraft(draft)) = redone {
            session.open_draft(draft).unwrap();
            redone = session.redo(1);
        }
        redone.unwrap();
        desk.hand_over();
        assert_eq!(desk.standing().troubles, 0);
        desk.close_and_check();
    }
}

/// A project is opened again and again without an edit. Its history still begins where it began.
#[test]
fn opening_without_writing_changes_nothing_about_undo() {
    for is_film in [false, true] {
        let mut desk = desk("reopened", 8, small(), is_film);
        for edits in [0, 0, 3, 0] {
            desk.writes(edits);
            desk.reopens(small());
            assert!(!desk.writer.session.wants_older(), "after {edits}");
        }
        let (waited, why) = desk.undoes_all();
        assert_eq!((waited, why), (0, None));
        assert!(desk.is_undone(desk.writer.session.project()));
        desk.close_and_check();
    }
}

/// Each time the whole text is in the history once more. Packed it takes hardly any room, and that must not be
/// taken for something that a stranger has made to fill the memory.
#[test]
fn a_large_paste_that_is_taken_back_again_and_again_is_all_there() {
    let line = "The lamp turns. Mara counts the seconds between flashes, lips moving. ";
    let text = vec![line.repeat(40); 400].join("\n\n");
    // Where nothing else was written, all of it is needed at once to know what came before the paste.
    for writes in [1, 0] {
        let mut desk = Desk::new("paste", 5, quick());
        desk.writer.put(&text, Origin::Paste).unwrap();
        for n in 0..30 {
            if u32::is_multiple_of(n, 5) {
                desk.writes(writes);
            }
            desk.writer.undo().unwrap();
            desk.writer.redo().unwrap();
            desk.hand_over();
            desk.flush().unwrap();
        }
        let script = desk.writer.session.document().clone();
        desk.reopens(quick());
        assert_eq!(desk.writer.session.document(), &script);
        assert_eq!(desk.standing().troubles, 0);
        let (_, why) = desk.undoes_all();
        assert!(desk.is_undone(desk.writer.session.project()));
        assert_eq!(why, None);
        assert_eq!(desk.standing().troubles, 0);
        desk.keeper.close(LONG).unwrap();
    }
}

/// The disk hangs while undo needs it. The writer goes on, and undo does too when it answers.
#[test]
fn while_the_disk_hangs_undo_waits_and_nothing_else_does() {
    let mut desk = long_ago("undo-hangs", 2, false);
    let kept = desk.kept.take().unwrap();
    // The next edit is stuck, and what is read comes after it.
    desk.disk.writes(Does::Hangs);
    desk.kept = Some(kept);
    desk.writer.types("a");
    desk.hand_over();
    desk.disk.is_stuck();
    let mut undone = 0;
    let refusal = loop {
        let kept = desk.kept.take().unwrap();
        assert_eq!(older(&mut desk.writer.session, &kept), None);
        desk.kept = Some(kept);
        match desk.writer.session.undo(1) {
            Ok(_) => undone += 1,
            Err(refusal) => break refusal,
        }
        desk.hand_over();
    };
    assert_eq!(refusal, Refusal::NotYet);
    assert!(undone > 20, "{undone}");
    desk.writer.session.redo(1).unwrap();
    desk.hand_over();
    desk.disk.writes(Does::Works);
    let (_, why) = desk.undoes_all();
    assert_eq!(why, None);
    assert!(desk.is_undone(desk.writer.session.project()));
}

/// Changes the history behind the back of the store.
fn spoil(desk: &Desk, file: &str, change: &str) {
    let conn = rusqlite::Connection::open(desk.folder.path().join(file)).unwrap();
    assert!(conn.execute(change, []).unwrap() > 0, "{change}");
}

/// Something old is damaged, and that comes to light when undo gets there. What the second copy has comes
/// back, and the writer sees nothing of it. Otherwise undo ends there, and it is told why.
#[test]
fn damage_that_undo_finds_is_repaired_or_told() {
    let pack = "UPDATE packs SET data = x'00' WHERE first_id BETWEEN 300 AND 380";
    let copies = "UPDATE copies SET data = x'00' WHERE after_id BETWEEN 300 AND 700";
    let damages = [
        ("nothing", "", false),
        ("a pack", pack, true),
        ("a pack, for good", pack, false),
        ("what comes next, for good", "", false),
        ("copies", copies, false),
    ];
    let damages = [false, true].map(|is_film| damages.map(|damage| (is_film, damage)));
    for (is_film, (what, change, has_second_copy)) in damages.into_iter().flatten() {
        let mut desk = long_ago("damaged", 3, is_film);
        desk.keeper.close(LONG).unwrap();
        desk.kept = None;
        let draft = desk.writer.session.draft();
        let folder = Folder::new(desk.folder.path());
        let is_next = what.starts_with("what comes next");
        if is_next {
            let (history, _) = History::open(&folder).unwrap().unwrap();
            let start = history.recall(draft, 400).unwrap().unwrap().start;
            drop(history);
            let last = format!("last_id BETWEEN {} AND {start}", start - 100);
            let change = format!("UPDATE packs SET data = x'00' WHERE {last}");
            spoil(&desk, "history-1.db", &change);
        } else if !change.is_empty() {
            spoil(&desk, "history-1.db", change);
        }
        if !has_second_copy {
            std::fs::remove_file(desk.folder.second_copy()).unwrap();
        }
        // It is not looked through by itself, so that undo is the first to see it.
        let pace = Pace {
            quiet: LONG,
            ..small()
        };
        desk.keeper = opens(&desk.folder, pace, &desk.bell).unwrap();
        desk.resumes();
        let (_, why) = desk.undoes_all();
        let is_for_good = what.ends_with("for good");
        // Where the loss was found before, undo ends as it does at the start of a history.
        assert!(is_for_good || why.is_none(), "{what}: {why:?}");
        assert!(why.is_some() || !is_next, "{what}");
        let is_at_start = desk.is_undone(desk.writer.session.project());
        assert_eq!(is_at_start, !is_for_good, "{what}");
        // Also when nothing was missing in the end, it is repaired.
        assert_eq!(desk.standing().troubles > 0, what != "nothing", "{what}");
        let found = desk.keeper.found().findings;
        assert_eq!(
            found.lost.is_empty(),
            !is_for_good,
            "{what}: {why:?} {found:?}"
        );
        desk.until_kept();
        desk.keeper.close(LONG).unwrap();
        let folder = Folder::new(desk.folder.path());
        let (history, _) = History::open(&folder).unwrap().unwrap();
        let recalled = history
            .recall(desk.writer.session.draft(), 1)
            .unwrap()
            .unwrap();
        assert_eq!(
            recalled.past.project(),
            desk.writer.session.project(),
            "{what}"
        );
    }
}

/// The last edits before the opening are damaged, and so is what leads to the script.
#[test]
fn opening_repairs_what_it_needs_and_says_what_is_missing() {
    for n in 0..4 {
        let (has_second_copy, is_film) = (n % 2 == 0, n > 1);
        let pace = Pace {
            pack: 30,
            ..quick()
        };
        let mut desk = desk("opening", 4, pace, is_film);
        desk.writes(300);
        desk.reopens(pace);
        desk.writes(100);
        desk.keeper.close(LONG).unwrap();
        if !has_second_copy {
            std::fs::remove_file(desk.folder.second_copy()).unwrap();
        }
        // The first pack of the last session. What comes after it cannot be reached without it.
        let first = "SELECT first_id FROM packs WHERE first_id > 300 ORDER BY first_id LIMIT 1";
        spoil(
            &desk,
            "history-1.db",
            &format!("UPDATE packs SET data = x'00' WHERE first_id = ({first})"),
        );
        desk.kept = None;
        desk.keeper = opens(&desk.folder, quick(), &desk.bell).unwrap();
        let draft = desk.writer.session.draft();
        let resumed = desk.keeper.resume(Some(draft), LONG).unwrap().unwrap();
        // In the film some edits change several parts, and each of those has a point. So one behind the damage says what
        // the project was.
        let is_whole = has_second_copy || is_film;
        assert_eq!(resumed.is_older, !is_whole);
        let is_same = resumed.session.project() == desk.writer.session.project();
        assert_eq!(is_same, is_whole);
        assert_eq!(
            desk.keeper.found().findings.lost.is_empty(),
            has_second_copy
        );
        assert!(desk.standing().troubles > 0);
        // It goes on from there, and the next opening finds nothing wrong. If something is missing, the
        // history begins anew there, also when it is opened again without an edit.
        desk.writer.session = resumed.session;
        desk.kept = Some(resumed.kept);
        desk.reopens(quick());
        let project = desk.writer.session.project().clone();
        let begins = move |history: &History| {
            let database = history.database();
            let start = database.stretch(database.newest(), None)?.unwrap().start();
            Ok::<_, Fault>(database.older(start, &project)?.is_none())
        };
        assert_eq!(desk.keeper.ask(LONG, begins), Ok(Ok(!is_whole)));
        let last = desk
            .writer
            .session
            .document()
            .paragraphs()
            .last()
            .unwrap()
            .id;
        let place = ecrit_core::Place { para: last, at: 0 };
        let typing = ecrit_core::Origin::Typing;
        let typed = desk
            .writer
            .session
            .replace_range(place, place, "on", typing, 1);
        typed.unwrap();
        desk.hand_over();
        let project = desk.writer.session.project().clone();
        desk.reopens(quick());
        assert_eq!(desk.standing().troubles, 0);
        assert_eq!(desk.writer.session.project(), &project);
    }
}

/// A draft that nobody has written in for long is there at once, and is not copied again and again.
#[test]
fn drafts_that_do_not_change_need_no_new_copy() {
    let mut desk = Desk::of_film("still", 5, small());
    let [open, still, _] = drafts_of(&desk.first)[..] else {
        panic!("three drafts");
    };
    let script = desk.first.document(still).unwrap().clone();
    for _ in 0..4 {
        for _ in 0..300 {
            desk.writer.types("a");
        }
        desk.hand_over();
        desk.flush().unwrap();
        desk.reopens(small());
    }
    let points = |history: &History| {
        let database = history.database();
        let start = database.stretch(database.newest(), None).unwrap().unwrap();
        (start.start(), database.points().unwrap().len())
    };
    let (start, points) = desk.keeper.ask(LONG, points).unwrap();
    assert!(start >= 1_200 && points >= 8, "{start} {points}");
    let left = left_behind(desk.folder.path());
    let conn = rusqlite::Connection::open(left.path().join("history-1.db")).unwrap();
    let copies = |part: PartId| {
        let count = "SELECT count(*) FROM copies WHERE part = ?1";
        let count = conn.query_row(count, [part.to_string()], |row| row.get::<_, u32>(0));
        count.unwrap() as usize
    };
    assert_eq!(copies(still), 1);
    assert!(copies(open) >= points - 1);
    desk.kept = None;
    let resumed = desk.keeper.resume(Some(still), LONG).unwrap().unwrap();
    assert_eq!(resumed.session.document(), &script);
    drop(resumed);
    desk.close_and_check();
}

/// Damage that nobody asks for is found when there is nothing else to do.
#[test]
fn damage_is_found_while_nothing_else_is_to_do() {
    for n in 0..4 {
        let (is_damaged, is_film) = (n % 2 == 1, n > 1);
        let mut desk = long_ago("looks", 6, is_film);
        desk.keeper.close(LONG).unwrap();
        if is_damaged {
            spoil(
                &desk,
                "history-1.db",
                "UPDATE packs SET last_ms = 1 WHERE first_id = 1",
            );
        }
        desk.kept = None;
        desk.keeper = opens(&desk.folder, small(), &desk.bell).unwrap();
        if is_damaged {
            desk.until("it is found", |now| {
                matches!(now.last_trouble, Some(Fault::Damaged(_)))
            });
            desk.until_kept();
            assert!(desk.keeper.found().findings.lost.is_empty());
        } else {
            std::thread::sleep(Duration::from_millis(200));
            assert_eq!(desk.standing().troubles, 0);
        }
        desk.resumes();
        // That is answered when all of it has come over.
        desk.keeper.ask(LONG, |_| {}).unwrap();
        let found = desk.keeper.found().findings;
        assert_eq!(found.damaged.is_some(), is_damaged);
        desk.keeper.acknowledge(&found).unwrap();
        desk.close_and_check();
    }
}

/// The project after any edit can be had while someone writes.
#[test]
fn the_project_after_any_edit_can_be_asked_for() {
    let mut desk = Desk::of_film("any-edit", 7, small());
    let draft = desk.writer.session.draft();
    let mut scripts = vec![];
    for _ in 0..30 {
        desk.writes(40);
        scripts.push((
            desk.standing().handed_over,
            desk.writer.session.project().clone(),
        ));
    }
    for (after, script) in &scripts {
        let after = *after;
        let read = desk.keeper.ask(LONG, move |history| {
            let database = history.database();
            let mut stretch = database.stretch(after, None).unwrap().unwrap();
            while database.fetch(&mut stretch, 100).unwrap() {}
            stretch.read().unwrap()
        });
        let (past, bad) = read.unwrap();
        assert_eq!((past.project(), bad), (script, None));
    }
    let file = known(draft, 1, FileState::Read, 40, "A");
    assert_eq!(desk.keeper.add_file(file), Ok(1));
    assert_eq!(desk.standing().keeping, Keeping::Kept);
    desk.close_and_check();
}
