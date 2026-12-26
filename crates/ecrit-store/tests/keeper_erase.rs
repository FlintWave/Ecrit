// SPDX-License-Identifier: GPL-3.0-or-later
//! Erasing while someone writes: the words are gone from every file and from memory, and what is written
//! meanwhile is kept.
mod common;

use std::io::ErrorKind;

use common::desk::{Desk, Does, LONG, opens, quick};
use common::search::found;
use common::{Undoing, check, seal};
use ecrit_core::{Origin, Refusal};
use ecrit_store::history::Fault;
use ecrit_store::history::keeper::Pace;
use ecrit_store::history::open::{Findings, History};

/// Someone writes a few words and takes them out again.
fn with_a_secret(name: &str, seed: u64) -> (Desk, Vec<String>) {
    let pace = Pace {
        copy_every: 70,
        pack: 30,
        ..quick()
    };
    let mut desk = Desk::either(name, seed, pace);
    desk.writes(200);
    desk.writer.put("Xylophone", Origin::Paste).unwrap();
    desk.writer.session.end_step();
    desk.writer.erases(9);
    desk.hand_over();
    desk.writes(100);
    desk.flush().unwrap();
    (desk, vec!["Xylophone".to_owned()])
}

#[test]
fn erased_words_are_gone_while_the_writer_goes_on() {
    erases_while_someone_writes(1);
}

#[test]
fn erased_words_are_gone_while_the_writer_goes_on_in_one_draft() {
    erases_while_someone_writes(6);
}

fn erases_while_someone_writes(seed: u64) {
    let (mut desk, words) = with_a_secret("erase", seed);
    assert!(!found(desk.folder.path(), &words).is_empty());
    let until = desk.standing().handed_over;
    let keeper = desk.keeper.clone();
    let erases = std::thread::spawn(move || keeper.erase(until, &[], LONG).unwrap());
    while !erases.is_finished() {
        desk.writes(1);
        // Nobody writes faster than the disk.
        std::thread::sleep(std::time::Duration::from_micros(200));
    }
    let erased = erases.join().unwrap();
    assert!(erased.left.is_empty());
    let project = desk.writer.session.project();
    for (part, version) in &erased.versions {
        assert!(project.version_of(*part) >= Some(*version), "{part}");
    }
    let is_there = |part| erased.versions.contains_key(&part);
    assert!(desk.first.versions().into_keys().all(is_there));
    desk.writer.session.forget_before_point(&erased.versions);
    desk.writes(50);
    desk.flush().unwrap();
    // The second copy is made anew, without the words.
    let second = desk.folder.second_copy();
    desk.bell
        .until("there is a second copy", || second.exists());
    let later: Vec<_> = desk
        .handed
        .iter()
        .filter(|(n, _)| *n > until)
        .cloned()
        .collect();
    let rows = desk
        .keeper
        .ask(LONG, |history| history.database().all_rows().unwrap());
    let numbers: Vec<u64> = rows.unwrap().iter().map(|row| row.id).collect();
    assert_eq!(numbers, later.iter().map(|(n, _)| *n).collect::<Vec<_>>());
    let project = desk.writer.session.project().clone();
    let resumes = |desk: &Desk| {
        let recalled = desk
            .keeper
            .ask(LONG, move |history| history.recall(None, 1));
        recalled.unwrap().unwrap().unwrap()
    };
    assert_eq!(resumes(&desk).past.project(), &project);
    assert_eq!(desk.standing().troubles, 0);

    // What is in memory does not bring the words back, also not when a new file is begun from it.
    desk.disk.writes(Does::RefusesOnce(ErrorKind::Other));
    desk.writes(20);
    desk.flush().unwrap();
    // In every draft that is there.
    let mut undoing = Undoing::of(&desk.writer.session);
    let mut undone = 0;
    loop {
        match desk.writer.session.undo(1) {
            Ok(_) => undone += 1,
            Err(refusal) if undoing.goes_on(&mut desk.writer.session, refusal) => {}
            Err(_) => break,
        }
    }
    assert!(undone > 10, "{undone}");
    desk.hand_over();
    desk.keeper.close(LONG).unwrap();
    assert_eq!(found(desk.folder.path(), &words), Default::default());
}

/// Nothing is erased, everything goes on, and it can be tried again.
#[test]
fn erasing_that_fails_changes_nothing() {
    for (seed, kind) in [(2, ErrorKind::StorageFull), (3, ErrorKind::Other)] {
        let (mut desk, words) = with_a_secret("erase-fails", seed);
        assert!(matches!(
            desk.keeper.erase(9_999, &[], LONG),
            Err(Fault::Misuse(_))
        ));
        assert_eq!(desk.standing().troubles, 0);
        let until = desk.standing().handed_over;
        // The only thing that is flushed now is what erasing writes.
        desk.until_kept();
        desk.disk.flushes(Does::RefusesOnce(kind));
        assert!(desk.keeper.erase(until, &[], LONG).is_err());
        desk.writes(20);
        desk.flush().unwrap();
        desk.until_kept();
        desk.keeper.ask(LONG, |_| {}).unwrap();
        let erased = desk.keeper.erase(until, &[], LONG).unwrap();
        desk.writer.session.forget_before_point(&erased.versions);
        desk.writes(5);
        desk.keeper.close(LONG).unwrap();
        assert_eq!(found(desk.folder.path(), &words), Default::default());
    }
}

/// The app looks through the whole file in a quiet moment after opening. Here somebody erases before there is one. What the
/// look would have found is repaired first all the same, and the new file is whole.
#[test]
fn erasing_right_after_opening_takes_no_damage_along() {
    for change in [
        "DELETE FROM points WHERE after_id = (SELECT max(after_id) FROM points)",
        "INSERT INTO copies SELECT part, 9007199254740000, version, at_ms, data, crc FROM copies
         LIMIT 1",
    ] {
        let (mut desk, _) = with_a_secret("erase-at-once", 4);
        let until = desk.standing().handed_over / 2;
        desk.keeper.close(LONG).unwrap();
        desk.kept = None;
        let conn = rusqlite::Connection::open(desk.folder.history(1)).unwrap();
        assert_eq!(conn.execute(change, []), Ok(1), "{change}");
        seal(&conn, "copies");
        drop(conn);
        let never = Pace {
            quiet: 10 * LONG,
            ..quick()
        };
        desk.keeper = opens(&desk.folder, never, &desk.bell).unwrap();
        desk.resumes();
        desk.writes(5);
        desk.flush().unwrap();
        assert_eq!(desk.keeper.found().findings, Findings::default());
        let refused = desk.keeper.erase(until, &[], LONG);
        assert!(matches!(refused, Err(Fault::Damaged(_))), "{refused:?}");
        let erased = desk.keeper.erase(until, &[], LONG).unwrap();
        desk.writer.session.forget_before_point(&erased.versions);
        assert_eq!(desk.standing().troubles, 1, "{change}");
        let found = desk.keeper.found().findings;
        assert!(
            found.damaged.is_some() && found.lost.is_empty(),
            "{found:?}"
        );
        desk.keeper.acknowledge(&found).unwrap();
        desk.writes(5);
        desk.kept = None;
        desk.keeper.close(LONG).unwrap();
        let (mut history, findings) = History::open(&desk.folder).unwrap().unwrap();
        assert_eq!(findings, Findings::default(), "{change}");
        assert_eq!(check(&mut history), Ok(()), "{change}");
        let rows = history.database().all_rows().unwrap();
        assert_eq!(
            rows.len() as u64,
            desk.handed.last().unwrap().0 - rows[0].id + 1
        );
        let last = history.recall(None, 1).unwrap().unwrap().past;
        assert_eq!(last.project(), desk.writer.session.project());
    }
}

/// The disk has refused something while nothing was damaged, so a new file was begun. Somebody erases while the old one is
/// still being taken over, and nobody looks through the new one before. It is whole all the same.
#[test]
fn erasing_waits_until_everything_has_come_over() {
    for seed in [2, 3] {
        let (mut desk, words) = with_a_secret("erase-over", seed);
        let until = desk.standing().handed_over;
        desk.writes(50);
        desk.flush().unwrap();
        desk.keeper.close(LONG).unwrap();
        desk.kept = None;
        let never = Pace {
            quiet: 10 * LONG,
            ..quick()
        };
        desk.keeper = opens(&desk.folder, never, &desk.bell).unwrap();
        desk.resumes();
        desk.disk.takes_over(Does::Hangs);
        desk.disk.in_use(Does::RefusesOnce(ErrorKind::Other));
        desk.writes(20);
        desk.until("there was trouble", |now| now.troubles > 0);
        desk.disk.is_stuck();
        let keeper = desk.keeper.clone();
        let erases = std::thread::spawn(move || keeper.erase(until, &[], LONG));
        desk.disk.takes_over(Does::Works);
        let erased = erases.join().unwrap().unwrap();
        desk.writer.session.forget_before_point(&erased.versions);
        desk.writes(5);
        desk.kept = None;
        desk.keeper.close(LONG).unwrap();
        assert_eq!(found(desk.folder.path(), &words), Default::default());
        let (mut history, findings) = History::open(&desk.folder).unwrap().unwrap();
        assert_eq!(findings, Findings::default());
        assert_eq!(check(&mut history), Ok(()));
        let rows = history.database().all_rows().unwrap();
        let ids: Vec<u64> = rows.iter().map(|row| row.id).collect();
        let last = desk.handed.last().unwrap().0;
        assert_eq!(ids, (ids[0]..=last).collect::<Vec<_>>());
        assert!(ids[0] <= until + 10, "{}", ids[0]);
        let recalled = history.recall(None, 1).unwrap().unwrap().past;
        assert_eq!(recalled.project(), desk.writer.session.project());
    }
}

/// Older steps have been read for undo, and nobody has taken them yet when they are erased.
#[test]
fn steps_that_were_read_before_do_not_arrive_after_erasing() {
    let (mut desk, words) = with_a_secret("erase-older", 4);
    let pace = Pace {
        known: 1,
        copy_every: 70,
        ..quick()
    };
    for _ in 0..8 {
        // There is a point after each of them, so only the last ones are read at first.
        desk.writes(80);
        desk.flush().unwrap();
        desk.keeper.ask(LONG, |_| {}).unwrap();
    }
    desk.keeper.close(LONG).unwrap();
    desk.kept = None;
    desk.keeper = opens(&desk.folder, pace, &desk.bell).unwrap();
    let draft = desk.writer.session.draft();
    let resumed = desk.keeper.resume(Some(draft), LONG).unwrap().unwrap();
    let (mut session, kept) = (resumed.session, resumed.kept);
    assert!(session.wants_older());
    let rang = desk.bell.rang();
    kept.want_older();
    desk.bell.until("they arrive", || desk.bell.rang() > rang);
    let until = desk.standing().handed_over;
    let erased = desk.keeper.erase(until, &[], LONG).unwrap();
    session.forget_before_point(&erased.versions);
    assert!(kept.take_older().is_none());
    assert!(!session.wants_older());
    assert_eq!(session.undo(1), Err(Refusal::Nothing));
    desk.keeper.close(LONG).unwrap();
    assert_eq!(found(desk.folder.path(), &words), Default::default());
}
