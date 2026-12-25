// SPDX-License-Identifier: GPL-3.0-or-later
//! Undo that reaches what was written long ago, read back by the threads while someone goes on, and what
//! happens when it cannot be read.
mod common;

use std::sync::Arc;
use std::time::Duration;

use common::core::Writer;
use common::desk::{Desk, Does, LONG, opens, quick};
use common::known;
use ecrit_core::{Origin, Refusal, Session};
use ecrit_store::history::Fault;
use ecrit_store::history::folder::Folder;
use ecrit_store::history::keeper::{Keeper, Keeping, Pace, Session as Kept};
use ecrit_store::history::open::History;
use ecrit_store::history::rows::FileState;

/// Full copies are close together, so that every part of the history is small.
fn small() -> Pace {
    Pace {
        copy_every: 150,
        pack: 40,
        known: 400,
        ..quick()
    }
}

/// What the binding does before and after each undo. Says whether undo ended because of a fault.
fn older(session: &mut Session, kept: &Kept) -> Option<Fault> {
    let mut why = None;
    match kept.take_older() {
        Some(Ok(past)) => session.add_older(past).unwrap(),
        Some(Err(fault)) => {
            session.give_up_older();
            why = Some(fault);
        }
        None => {}
    }
    if session.wants_older() {
        kept.want_older();
    }
    why
}

/// Undoes everything there is, and waits only where the core says that older steps are not there yet.
/// Returns how often that was, and why undo ended, if there was a fault.
fn undo_all(desk: &mut Desk) -> (usize, Option<Fault>) {
    let (mut waited, mut why) = (0, None);
    loop {
        let kept = desk.kept.take().unwrap();
        why = older(&mut desk.writer.session, &kept).or(why);
        let undone = desk.writer.session.undo(1);
        if undone == Err(Refusal::NotYet) {
            waited += 1;
            let session = &mut desk.writer.session;
            desk.bell.until("the older steps arrive", || {
                why = older(session, &kept).or(why.clone());
                session.undo(1) != Err(Refusal::NotYet)
            });
        }
        desk.kept = Some(kept);
        desk.hand_over();
        if undone == Err(Refusal::Nothing) {
            return (waited, why);
        }
    }
}

/// Closes the history and opens it again, with as many edits to undo as there are in one part.
fn reopens(desk: &mut Desk, pace: Pace) {
    desk.keeper.close(LONG).unwrap();
    desk.kept = None;
    desk.keeper = opens(&desk.folder, pace, &desk.bell).unwrap();
    resumes(desk);
}

fn resumes(desk: &mut Desk) {
    let draft = desk.writer.session.draft();
    let resumed = desk.keeper.resume(draft, LONG).unwrap().unwrap();
    desk.writer.session = resumed.session;
    desk.kept = Some(resumed.kept);
}

/// A draft with a long history, of which only the last part is known.
fn long_ago(name: &str, seed: u64) -> Desk {
    let mut desk = Desk::new(name, seed, small());
    for _ in 0..3 {
        desk.writes(800);
        desk.flush().unwrap();
        reopens(&mut desk, small());
    }
    desk
}

#[test]
fn undo_goes_back_to_the_first_edit_ever_made() {
    let mut desk = long_ago("undo", 1);
    let start = desk.writer.session.start();
    assert!(start > 0, "all of it is known already");
    let (_, why) = undo_all(&mut desk);
    assert_eq!(why, None);
    assert_eq!(desk.writer.session.start(), 0);
    let paras = desk.writer.session.document().paragraphs().iter();
    assert!(paras.map(|para| &**para).eq(&desk.first));
    // All of that undoing is in the history too, and redo is still there.
    desk.writer.session.redo(1).unwrap();
    desk.hand_over();
    assert_eq!(desk.standing().troubles, 0);
    desk.keeper.close(LONG).unwrap();
}

/// A draft is opened again and again without an edit. Its history still begins where it began.
#[test]
fn opening_without_writing_changes_nothing_about_undo() {
    let mut desk = Desk::new("reopened", 8, small());
    for edits in [0, 0, 3, 0] {
        desk.writes(edits);
        reopens(&mut desk, small());
        assert!(!desk.writer.session.wants_older(), "after {edits}");
    }
    let (waited, why) = undo_all(&mut desk);
    assert_eq!((waited, why), (0, None));
    let paras = desk.writer.session.document().paragraphs().iter();
    assert!(paras.map(|para| &**para).eq(&desk.first));
    desk.keeper.close(LONG).unwrap();
}

/// Each time the whole text is in the history once more. Packed it takes hardly any room, and that must not be
/// taken for something that a stranger has made to fill the memory.
#[test]
fn a_large_paste_that_is_taken_back_again_and_again_is_all_there() {
    let line = "The lamp turns. Mara counts the seconds between flashes, lips moving. ";
    let text = vec![line.repeat(40); 400].join("\n\n");
    for (is_all_known, writes) in [(true, 1), (false, 0)] {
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
        reopens(&mut desk, quick());
        assert_eq!(desk.writer.session.document(), &script);
        assert_eq!(desk.standing().troubles, 0);
        let (_, why) = undo_all(&mut desk);
        let paras = desk.writer.session.document().paragraphs().iter();
        assert!(paras.map(|para| &**para).eq(&desk.first));
        // Where nothing else was written, all of it would be needed to know what came before the paste.
        assert_eq!(why.is_none(), is_all_known, "{why:?}");
        desk.keeper.close(LONG).unwrap();
    }
}

/// The disk hangs while undo needs it. The writer goes on, and undo does too when it answers.
#[test]
fn while_the_disk_hangs_undo_waits_and_nothing_else_does() {
    let mut desk = long_ago("undo-hangs", 2);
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
    let (_, why) = undo_all(&mut desk);
    assert_eq!(why, None);
    let paras = desk.writer.session.document().paragraphs().iter();
    assert!(paras.map(|para| &**para).eq(&desk.first));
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
    for (what, change, has_second_copy) in damages {
        let mut desk = long_ago("damaged", 3);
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
        resumes(&mut desk);
        let (_, why) = undo_all(&mut desk);
        let is_for_good = what.ends_with("for good");
        // Where the loss was found before, undo ends as it does at the start of a history.
        assert!(is_for_good || why.is_none(), "{what}: {why:?}");
        assert!(why.is_some() || !is_next, "{what}");
        let is_at_start = {
            let paras = desk.writer.session.document().paragraphs().iter();
            paras.map(|para| &**para).eq(&desk.first)
        };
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
            recalled.past.document(),
            desk.writer.session.document(),
            "{what}"
        );
    }
}

/// The last edits before the opening are damaged, and so is what leads to the script.
#[test]
fn opening_repairs_what_it_needs_and_says_what_is_missing() {
    for has_second_copy in [true, false] {
        let pace = Pace {
            pack: 30,
            ..quick()
        };
        let mut desk = Desk::new("opening", 4, pace);
        desk.writes(300);
        reopens(&mut desk, pace);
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
        let resumed = desk.keeper.resume(draft, LONG).unwrap().unwrap();
        assert_eq!(resumed.is_older, !has_second_copy);
        let is_same = resumed.session.document() == desk.writer.session.document();
        assert_eq!(is_same, has_second_copy);
        assert_eq!(
            desk.keeper.found().findings.lost.is_empty(),
            has_second_copy
        );
        assert!(desk.standing().troubles > 0);
        // It goes on from there, and the next opening finds nothing wrong. If something is missing, the
        // history begins anew there, also when it is opened again without an edit.
        desk.writer.session = resumed.session;
        desk.kept = Some(resumed.kept);
        reopens(&mut desk, quick());
        let begins = move |history: &History| {
            let newest = history.database().newest();
            let copied = history
                .database()
                .stretch(draft, newest)?
                .unwrap()
                .copy_after();
            Ok::<_, Fault>(history.database().older(draft, copied)?.is_none())
        };
        assert_eq!(desk.keeper.ask(LONG, begins), Ok(Ok(!has_second_copy)));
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
        let script = desk.writer.session.document().clone();
        reopens(&mut desk, quick());
        assert_eq!(desk.standing().troubles, 0);
        assert_eq!(desk.writer.session.document(), &script);
    }
}

/// A draft that nobody has opened for long gets a new full copy when much was written in others since.
#[test]
fn drafts_that_are_not_open_get_a_new_copy_when_the_history_is_opened() {
    let mut desk = Desk::new("stale", 5, quick());
    let mut other = Writer::new(common::core::small_script());
    let kept = desk.keeper.begin(&other.session).unwrap();
    other.types("Something else.");
    for record in other.session.records() {
        let number = kept.hand_over(record).unwrap();
        desk.handed.push((number, Arc::clone(record)));
    }
    drop(kept);
    let draft = other.session.draft();
    let copied = |keeper: &Keeper| {
        let newest = |history: &History| history.database().newest();
        let after = move |history: &History| {
            let stretch = history.database().stretch(draft, newest(history)).unwrap();
            (stretch.unwrap().copy_after(), newest(history))
        };
        keeper.ask(LONG, after).unwrap()
    };
    desk.writes(500);
    reopens(&mut desk, quick());
    assert_eq!(copied(&desk.keeper).0, 0);
    desk.writes(700);
    reopens(&mut desk, quick());
    let bell = Arc::clone(&desk.bell);
    bell.until("it is copied", || copied(&desk.keeper).0 > 1_000);
    let resumed = desk.keeper.resume(draft, LONG).unwrap().unwrap();
    assert_eq!(resumed.session.document(), other.session.document());
    drop(resumed);
    desk.close_and_check();
}

/// Damage that nobody asks for is found when there is nothing else to do.
#[test]
fn damage_is_found_while_nothing_else_is_to_do() {
    for is_damaged in [false, true] {
        let mut desk = long_ago("looks", 6);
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
        resumes(&mut desk);
        // That is answered when all of it has come over.
        desk.keeper.ask(LONG, |_| {}).unwrap();
        let found = desk.keeper.found().findings;
        assert_eq!(found.damaged.is_some(), is_damaged);
        desk.keeper.acknowledge(&found).unwrap();
        desk.close_and_check();
    }
}

/// The script after any edit can be had while someone writes.
#[test]
fn the_script_after_any_edit_can_be_asked_for() {
    let mut desk = Desk::new("any-edit", 7, small());
    let draft = desk.writer.session.draft();
    let mut scripts = vec![];
    for _ in 0..30 {
        desk.writes(40);
        scripts.push((
            desk.standing().handed_over,
            desk.writer.session.document().clone(),
        ));
    }
    for (after, script) in &scripts {
        let after = *after;
        let read = desk.keeper.ask(LONG, move |history| {
            let database = history.database();
            let mut stretch = database.stretch(draft, after).unwrap().unwrap();
            while database.fetch(&mut stretch, 100).unwrap() {}
            stretch.read().unwrap()
        });
        let (past, bad) = read.unwrap();
        assert_eq!((past.document(), bad), (script, None));
    }
    let file = known(draft, 1, FileState::Read, 40, "A");
    assert_eq!(desk.keeper.add_file(file), Ok(1));
    assert_eq!(desk.standing().keeping, Keeping::Kept);
    desk.close_and_check();
}
