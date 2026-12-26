// SPDX-License-Identifier: GPL-3.0-or-later
//! The history of a project as a whole: opening it, what a crash leaves, and what is told.
mod common;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use common::core::long_script;
use common::{
    Life, Scratch, Story, acknowledge, assert_holds, assert_is, assert_script, assert_undone, calm,
    check, flush, known, left_behind, names, put_points, undo_all,
};
use ecrit_core::{
    Command, Document, DocumentKind, Origin, Paragraph, PartId, Place, Project, RECORD_FORMAT,
    Record, Selection, SessionId, StepId,
};
use ecrit_store::history::Fault;
use ecrit_store::history::folder::{Folder, Reach, Said, Step};
use ecrit_store::history::format::{Stored, checksum};
use ecrit_store::history::open::{Beginning, Findings, History};
use ecrit_store::history::point::Point;
use ecrit_store::history::rows::{FileState, Sitting};

#[test]
fn a_history_is_closed_and_opened_again() {
    let life = Life::new("life", Story::new(1, 2).with(2, 60));
    assert!(History::open(&life.folder).unwrap().is_none());
    let mut history = life.begin();
    life.writes_all(&mut history);
    let again = History::begin(&life.folder, &Beginning::default());
    assert!(matches!(again, Err(Fault::Misuse(_))));
    history.second_copy(&calm()).unwrap();
    history.close().unwrap();
    assert_eq!(
        names(life.folder.path()),
        ["flushed", "history-1.db", "second-copy.db"]
    );
    let reach = Reach {
        edit: life.story.len(),
        file: 0,
    };
    assert_eq!(life.folder.read_mark().unwrap(), Said::Flushed(1, reach));

    let (mut history, findings) = life.opens();
    assert_eq!(findings, Findings::default());
    assert_eq!(history.database().project().unwrap(), life.project());
    assert_holds(history.database(), &life.story);
    assert_eq!(check(&mut history), Ok(()));
    // An empty folder is no history either.
    let empty = Scratch::new("empty");
    assert!(History::open(&Folder::new(empty.path())).unwrap().is_none());
}

/// The app is killed while the history is made. Then there is none, or a whole one.
#[test]
fn a_kill_at_any_step_of_beginning_leaves_none_or_a_whole_one() {
    let mut life = Life::new("begun", Story::new(16, 2).with(1, 5));
    let path = life.folder.path().to_owned();
    std::fs::create_dir_all(&path).unwrap();
    let left: Arc<Mutex<Vec<Scratch>>> = Arc::default();
    let (own, kept) = (path.clone(), Arc::clone(&left));
    let watch = Arc::new(move |_: &Step| {
        kept.lock().unwrap().push(left_behind(&own));
        Ok(())
    });
    life.folder = Folder::watched(&path, watch);
    life.begin().abandon();
    left.lock().unwrap().push(left_behind(&path));
    let mut found = vec![];
    for scratch in left.lock().unwrap().iter() {
        let folder = Folder::new(scratch.path());
        let opened = History::open(&folder).unwrap();
        found.push(opened.is_some());
        if let Some((history, findings)) = opened {
            assert_eq!(findings, Findings::default());
            assert_script(history.database(), &life.story, 0);
        } else {
            let beginning = Beginning {
                points: &[life.story.point(0, None)],
                ..Beginning::default()
            };
            History::begin(&folder, &beginning).unwrap();
        }
    }
    found.dedup();
    assert_eq!(found, [false, true]);
}

/// What a killed app leaves is opened without a word about it, except that the session was not closed.
#[test]
fn nothing_is_lost_when_the_app_is_killed() {
    let life = Life::new("killed", Story::new(2, 2).with(1, 150));
    let mut history = life.begin();
    let sitting = Sitting {
        session: life.story.records[0].record.session,
        app: "0.1.0".to_owned(),
        opened_ms: 5,
        closed_ms: None,
    };
    history.database().open_session(&sitting).unwrap();
    for id in 1..=life.story.len() {
        life.writes(&mut history, id);
        if id % 40 == 0 {
            flush(&history);
        }
        if id % 13 == 0 {
            let left = left_behind(life.folder.path());
            let (killed, findings) = History::open(&Folder::new(left.path())).unwrap().unwrap();
            assert_eq!(findings, Findings::default());
            assert_eq!(killed.database().newest(), life.story.whole(id));
            assert_script(killed.database(), &life.story, id);
            assert_eq!(
                killed.database().sessions().unwrap(),
                std::slice::from_ref(&sitting)
            );
        }
    }
}

/// SQLite opens a database without its `-wal` file, and says nothing about what is missing.
#[test]
fn a_lost_wal_file_is_noticed_and_the_numbers_go_on() {
    let damages: [fn(&Path); 4] = [
        |wal| std::fs::remove_file(wal).unwrap(),
        |wal| cut(wal, 100),
        |wal| cut(wal, std::fs::metadata(wal).unwrap().len() / 2),
        |wal| {
            let mut bytes = std::fs::read(wal).unwrap();
            let half = bytes.len() / 2;
            bytes[half..].iter_mut().for_each(|byte| *byte ^= 0x55);
            std::fs::write(wal, bytes).unwrap();
        },
    ];
    for (n, damage) in damages.into_iter().enumerate() {
        let mut life = Life::new("no-wal", Story::of(3, 1, 100));
        let mut history = life.begin();
        life.writes(&mut history, 30);
        history.close().unwrap();
        let (mut history, _) = life.opens();
        life.writes_all(&mut history);
        let file = known(life.story.drafts[0], 1, FileState::Started, 100, "A");
        history.database_mut().add_file(&file).unwrap();
        flush(&history);
        let newest = life.story.len();
        let left = left_behind(life.folder.path());
        damage(&left.path().join("history-1.db-wal"));

        let folder = Folder::new(left.path());
        let (history, findings) = History::open(&folder).unwrap().unwrap();
        let first = findings.lost.runs()[0].0;
        assert_eq!(findings.lost.runs(), [(first, newest)], "damage {n}");
        assert!((31..=newest).contains(&first));
        assert_eq!(first == 31, n < 2);
        assert_eq!(findings.lost_files.count(), 1);
        assert_eq!(findings.damaged, None);
        assert_script(history.database(), &life.story, first - 1);
        // Everything up to what is missing is there, and the next edit gets a new number.
        assert_eq!(history.database().newest(), newest);
        assert_eq!(history.database().newest_file(), 0);
        drop(history);

        // It is said until it was shown, and known from then on.
        let (mut history, again) = History::open(&folder).unwrap().unwrap();
        assert_eq!(again, findings);
        acknowledge(&mut history);
        drop(history);
        let (mut history, findings) = History::open(&folder).unwrap().unwrap();
        assert_eq!(findings, Findings::default());
        assert_eq!(history.database().lost().runs(), [(first, newest)]);
        assert_eq!(check(&mut history), Ok(()));

        // The history goes on from a new point, and undo goes back to it.
        let point = life.story.point(newest, None);
        history.database_mut().put(&point).unwrap();
        life.story.reopen();
        life.story.goes_on(20);
        life.writes_all(&mut history);
        assert_script(history.database(), &life.story, life.story.len());
        assert_undone(&undo_all(&history), &life.story, newest);
        assert_eq!(check(&mut history), Ok(()));
    }
}

fn cut(path: &Path, to: u64) {
    let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_len(to).unwrap();
}

/// The mark may be older than the history after a power cut, and that means nothing. If it is not there,
/// nobody knows.
#[test]
fn a_mark_that_is_missing_or_damaged_is_told() {
    let life = Life::new("mark", Story::of(4, 1, 20));
    let mut history = life.begin();
    life.writes(&mut history, 10);
    flush(&history);
    let old = std::fs::read(life.folder.mark()).unwrap();
    life.writes_all(&mut history);
    history.close().unwrap();
    std::fs::write(life.folder.mark(), &old).unwrap();
    let (history, findings) = life.opens();
    assert_eq!(findings, Findings::default());
    history.close().unwrap();
    let new = std::fs::read(life.folder.mark()).unwrap();
    assert_ne!(old, new);
    for damaged in [&b""[..], &new[..30], &[0; 100]] {
        std::fs::write(life.folder.mark(), damaged).unwrap();
        let (history, findings) = life.opens();
        let expected = Findings {
            is_mark_lost: true,
            ..Findings::default()
        };
        assert_eq!(findings, expected);
        history.close().unwrap();
        let (mut history, again) = life.opens();
        assert_eq!(again, expected);
        acknowledge(&mut history);
        history.close().unwrap();
        assert_eq!(life.opens().1, Findings::default());
    }
    std::fs::remove_file(life.folder.mark()).unwrap();
    assert!(life.opens().1.is_mark_lost);
}

#[test]
fn a_mark_without_a_history_says_that_it_is_gone() {
    let life = Life::new("gone", Story::of(5, 1, 20));
    let mut history = life.begin();
    let whole = left_behind(life.folder.path());
    life.writes_all(&mut history);
    history.close().unwrap();
    std::fs::remove_file(life.folder.history(1)).unwrap();
    let (mut history, findings) = life.opens();
    let last = life.story.len();
    assert!(findings.damaged.is_some());
    assert_eq!(findings.lost.runs(), [(1, last)]);
    assert_eq!(history.drafts().unwrap(), []);
    assert!(history.recall(None, 10).unwrap().is_none());
    assert_eq!(history.database().newest(), last);
    assert_eq!(history.database().number(), 2);
    history
        .database_mut()
        .put(&life.story.point(last, None))
        .unwrap();
    acknowledge(&mut history);
    history.close().unwrap();
    let (history, findings) = life.opens();
    assert_eq!(findings, Findings::default());
    assert_script(history.database(), &life.story, last);

    // A history that was only just begun, and has lost nothing.
    let folder = Folder::new(whole.path());
    std::fs::remove_file(folder.history(1)).unwrap();
    for name in names(whole.path()) {
        if name != "flushed" {
            std::fs::remove_file(whole.path().join(name)).unwrap();
        }
    }
    assert!(History::open(&folder).unwrap().is_none());
}

/// A killed app may leave more files than the one that counts, also in the middle of a change.
#[test]
fn what_was_interrupted_is_cleared_away() {
    let life = Life::new("remains", Story::of(6, 1, 30));
    let mut history = life.begin();
    life.writes_all(&mut history);
    history.close().unwrap();
    let at = |name: &str| life.folder.path().join(name);
    for name in [
        "history-2.db.new",
        "history-2.db.new-wal",
        "second-copy.db.new-journal",
    ] {
        std::fs::write(at(name), "half").unwrap();
    }
    std::fs::write(at("history-9.db-wal"), "of a file that is gone").unwrap();
    std::fs::write(at("history-8.db-wal"), "").unwrap();
    std::fs::write(at("notes.txt"), "not ours").unwrap();
    std::fs::write(at("my history-7.db"), "not ours").unwrap();
    let (history, findings) = life.opens();
    assert_eq!(findings, Findings::default());
    assert_holds(history.database(), &life.story);
    history.close().unwrap();
    // What is in the `-wal` file may be nowhere else, and may be read again when its database is put back.
    let left = [
        "flushed",
        "history-1.db",
        "history-9.db-wal",
        "my history-7.db",
        "notes.txt",
    ];
    assert_eq!(names(life.folder.path()), left);
}

#[test]
fn a_history_of_a_newer_app_is_left_alone() {
    let life = Life::new("newer", Story::of(7, 1, 30));
    let mut history = life.begin();
    life.writes_all(&mut history);
    history.close().unwrap();
    let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
    let crc = checksum(&[b"format", b"2"]);
    conn.execute_batch(&format!(
        "PRAGMA user_version=2; UPDATE meta SET value = '2', crc = {crc} WHERE key = 'format'"
    ))
    .unwrap();
    drop(conn);
    for name in [
        "history-2.db.new",
        "set-aside-20270101T000000Z-history-1.db-wal",
    ] {
        std::fs::write(life.folder.path().join(name), "newer").unwrap();
    }
    let everything = || -> Vec<(String, Vec<u8>)> {
        let names = names(life.folder.path()).into_iter();
        names
            .map(|name| {
                (
                    name.clone(),
                    std::fs::read(life.folder.path().join(name)).unwrap(),
                )
            })
            .collect()
    };
    let before = everything();
    let opened = History::open(&life.folder);
    assert_eq!(opened.err(), Some(Fault::Newer(2)));
    let begun = History::begin(&life.folder, &Beginning::default());
    assert!(matches!(begun, Err(Fault::Misuse(_))));
    let begun = History::begin_again(&life.folder, &Beginning::default());
    assert_eq!(begun.err(), Some(Fault::Newer(2)));
    assert_eq!(everything(), before);
}

/// The number of the version is damaged, and nothing else.
#[test]
fn a_history_that_only_seems_newer_is_repaired() {
    let life = Life::new("seems-newer", Story::of(7, 1, 30));
    let mut history = life.begin();
    life.writes_all(&mut history);
    history.close().unwrap();
    let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
    conn.execute_batch("PRAGMA user_version=769").unwrap();
    drop(conn);
    let (history, findings) = life.opens();
    assert!(findings.damaged.is_some() && findings.lost.is_empty());
    assert_eq!(findings.unfinished, None);
    assert_holds(history.database(), &life.story);
}

#[test]
fn a_second_process_is_refused_and_changes_nothing() {
    let life = Life::new("second", Story::of(8, 1, 30));
    let mut history = life.begin();
    life.writes_all(&mut history);
    std::fs::write(life.folder.path().join("history-2.db.new"), "half").unwrap();
    let before = names(life.folder.path());
    assert_eq!(History::open(&life.folder).err(), Some(Fault::InUse));
    let begun = History::begin_again(&life.folder, &Beginning::default());
    assert_eq!(begun.err(), Some(Fault::InUse));
    assert_eq!(names(life.folder.path()), before);
    assert_holds(history.database(), &life.story);
}

/// The mark says how far a history was flushed, and must not say that of another one or of none.
#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn closing_says_when_the_file_is_gone() {
    let ways: [fn(&std::path::Path); 3] = [
        |file| std::fs::remove_file(file).unwrap(),
        |file| std::fs::write(file.with_extension("new"), "another").unwrap(),
        |file| std::fs::remove_dir_all(file.parent().unwrap()).unwrap(),
    ];
    for (n, way) in ways.into_iter().enumerate() {
        let life = Life::new("closed-gone", Story::of(13, 2, 60));
        let mut history = life.begin();
        life.writes_all(&mut history);
        let file = history.database().path().to_owned();
        let before = life.folder.read_mark().unwrap();
        way(&file);
        let new = file.with_extension("new");
        if new.exists() {
            std::fs::rename(new, &file).unwrap();
        }
        assert_eq!(history.close(), Err(Fault::Gone), "{n}");
        let expected = if n == 2 { Said::Nothing } else { before };
        assert_eq!(life.folder.read_mark().unwrap(), expected, "{n}");
    }
}

/// A session that wrote nothing may have been killed too, and so may the one before it.
#[test]
fn it_shows_whether_the_last_session_crashed() {
    let mut life = Life::new("crashed", Story::new(12, 2));
    let mut history = life.begin();
    let crashed = |history: &History| history.database().ended_in_crash().unwrap();
    assert!(!crashed(&history));
    let first = life.sitting().session;
    let later = life.sitting_of(SessionId::from_u128(1));
    for sitting in [life.sitting(), later.clone()] {
        history.database().open_session(&sitting).unwrap();
        assert!(crashed(&history));
    }
    life.story.goes_on(30);
    life.writes_all(&mut history);
    let database = history.database();
    assert!(database.close_session(later.session, 7).unwrap());
    assert!(crashed(&history), "the one that was written in is open");
    assert!(database.close_session(first, 8).unwrap());
    assert!(!crashed(&history));
}

#[test]
#[cfg_attr(
    windows,
    ignore = "Windows takes no file away that is open: see files_in_use_can_only_be_taken_away_where_they_are_held"
)]
fn it_shows_when_the_files_are_moved_or_deleted() {
    let begin = || {
        let life = Life::new("moved", Story::of(9, 1, 30));
        let mut history = life.begin();
        life.writes_all(&mut history);
        assert!(history.is_in_place() && history.flusher().unwrap().is_in_place());
        (life, history)
    };
    let (life, history) = begin();
    let flusher = history.flusher().unwrap();
    std::fs::remove_file(life.folder.history(1)).unwrap();
    assert!(!history.is_in_place() && !flusher.is_in_place());
    let (life, history) = begin();
    std::fs::remove_file(life.folder.path().join("history-1.db-wal")).unwrap();
    assert!(!history.is_in_place());
    // Another file under the same name.
    let (life, history) = begin();
    let path = life.folder.history(1);
    let moved = life.folder.path().join("elsewhere.db");
    std::fs::rename(&path, &moved).unwrap();
    std::fs::copy(&moved, &path).unwrap();
    assert!(!history.is_in_place());
    let (life, history) = begin();
    std::fs::rename(life.folder.path(), life.scratch.path().join("moved")).unwrap();
    assert!(!history.is_in_place());
}

#[test]
fn the_second_copy_holds_everything_and_gives_way() {
    let mut life = Life::new("copy", Story::new(10, 2).with(1, 400));
    let mut history = life.begin();
    life.writes_all(&mut history);
    let second = life.folder.second_copy();
    let hurry = Arc::new(AtomicBool::new(true));
    assert_eq!(history.second_copy(&hurry), Err(Fault::Interrupted));
    assert!(!second.exists());
    hurry.store(false, Ordering::Relaxed);
    history.second_copy(&hurry).unwrap();
    let first = std::fs::read(&second).unwrap();

    life.story.goes_on(10);
    life.writes_all(&mut history);
    hurry.store(true, Ordering::Relaxed);
    assert_eq!(history.second_copy(&hurry), Err(Fault::Interrupted));
    assert_eq!(std::fs::read(&second).unwrap(), first);
    // A `-wal` file beside the old copy must not be taken for one of the new.
    std::fs::write(life.folder.path().join("second-copy.db-wal"), &first).unwrap();
    history.second_copy(&calm()).unwrap();
    history.close().unwrap();
    assert_eq!(
        names(life.folder.path()),
        ["flushed", "history-1.db", "second-copy.db"]
    );

    // It takes the place of the history when that is gone.
    std::fs::remove_file(life.folder.history(1)).unwrap();
    let (mut history, findings) = life.opens();
    assert!(findings.damaged.is_some());
    assert!(findings.lost.is_empty());
    assert_holds(history.database(), &life.story);
    assert_eq!(check(&mut history), Ok(()));
}

/// Otherwise a byte that has changed unnoticed would be in both.
#[test]
fn damage_does_not_get_into_the_second_copy() {
    let mut life = Life::new("copy-damage", Story::of(11, 1, 100));
    let mut history = life.begin();
    life.writes_all(&mut history);
    history.second_copy(&calm()).unwrap();
    history.close().unwrap();
    let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
    conn.execute_batch("UPDATE records SET at_ms = 1 WHERE id = 50")
        .unwrap();
    drop(conn);
    let before = std::fs::read(life.folder.second_copy()).unwrap();
    let (mut history, _) = life.opens();
    life.story.goes_on(5);
    life.writes_all(&mut history);
    assert!(matches!(
        history.second_copy(&calm()),
        Err(Fault::Damaged(_))
    ));
    assert_eq!(std::fs::read(life.folder.second_copy()).unwrap(), before);
    assert_eq!(names(life.folder.path()).len(), 4);
    // And so the edit comes back.
    let (mut history, findings) = history.repair().unwrap();
    assert!(findings.damaged.is_some() && findings.lost.is_empty());
    assert_holds(history.database(), &life.story);
    history.second_copy(&calm()).unwrap();
}

#[test]
fn a_project_is_recalled_as_far_as_it_is_needed() {
    let story = Story::new(12, 2).with(4, 100);
    let life = Life::new("recall", story);
    let mut history = life.begin();
    life.writes_all(&mut history);
    let last = life.story.len();
    let points: Vec<u64> = (50..last).step_by(50).collect();
    put_points(history.database_mut(), &life.story, &points);
    let drafts = history.drafts().unwrap();
    assert_eq!(drafts[0], life.story.open(last));
    let all = life.story.project(last).documents();
    let all = all.filter(|own| own.kind() == DocumentKind::Draft);
    assert_eq!(drafts.len(), all.count());
    for draft in drafts {
        let recalled = history.recall(draft, 20).unwrap().unwrap();
        assert!(!recalled.is_older() && !recalled.is_damaged);
        assert!(recalled.start > 0);
        let start = life.story.project(recalled.start);
        assert_is(&recalled.first, start, "where it starts");
        assert_eq!(recalled.past.document().part(), draft);
        assert_is(recalled.past.project(), life.story.project(last), "the end");
        assert_eq!(history.recall(draft, 10_000).unwrap().unwrap().start, 0);
    }
    // Without a wish it is the draft that was open.
    let recalled = history.recall(None, 20).unwrap().unwrap();
    assert_eq!(recalled.past.document().part(), life.story.open(last));
    assert_undone(&undo_all(&history), &life.story, 0);
    let stranger = PartId::from_u128(1);
    assert!(history.recall(stranger, 1).unwrap().is_none());
    let plan = life.story.project(0).documents();
    let plan = plan.filter(|own| own.kind() == DocumentKind::Plan).last();
    let plan = plan.unwrap().part();
    assert!(history.recall(plan, 1).unwrap().is_none(), "it is no draft");
}

/// Somebody has written in one draft for a long time. The steps of the other are far back, and they are read when
/// they are needed.
#[test]
fn the_steps_of_a_draft_are_found_however_long_ago_they_were() {
    let mut story = Story::new(13, 2);
    for n in 0..30 {
        story.pastes(1, &format!("old {n} "), false);
    }
    for n in 0..200 {
        story.pastes(0, &format!("new {n} "), false);
    }
    let life = Life::new("long-ago", story);
    let mut history = life.begin();
    life.writes_all(&mut history);
    let points: Vec<u64> = (25..230).step_by(25).collect();
    put_points(history.database_mut(), &life.story, &points);
    let own = history.recall(life.story.drafts[0], 10).unwrap().unwrap();
    assert!(own.start >= 175, "{}", own.start);
    // Undo in the other one begins at once.
    let other = history.recall(life.story.drafts[1], 10).unwrap().unwrap();
    assert_eq!(other.start, 0);
    let mut session = ecrit_core::Session::resume(other.past);
    for n in (0..30).rev() {
        assert_eq!(session.document(), life.story.script(1, n + 1));
        session.undo(0).unwrap();
    }
    assert_eq!(session.document(), life.story.script(1, 0));
    assert_undone(&undo_all(&history), &life.story, 0);
}

/// A history of one draft in which someone types one letter after another, at the end of one paragraph and
/// then of the next, without a point on the way.
fn typed(name: &str, script: Vec<Paragraph>, edits: u64, in_each: u64) -> (Life, PartId, History) {
    let life = Life::new(name, Story::new(1, 1));
    let draft = PartId::random();
    let document = Document::new(draft, script);
    let project = Project::of(document.clone());
    let beginning = Beginning {
        points: &[Point::of(&project, draft, 0, 0, None).unwrap()],
        ..Beginning::default()
    };
    let mut history = History::begin(&life.folder, &beginning).unwrap();
    let session = SessionId::random();
    let edit = |n: u64| {
        let para = &document.paragraphs()[(n / in_each) as usize];
        let end = para.text.chars().count() + (n % in_each) as usize;
        let place = |at| Place { para: para.id, at };
        let number = n / in_each;
        let insert = Command::InsertText {
            part: draft,
            at: place(end),
            text: "a".to_owned(),
        };
        let record = Record {
            format: RECORD_FORMAT,
            session,
            seq: n,
            rest: 0,
            base: n,
            origin: Origin::Typing,
            now_ms: n,
            step: Some(StepId { session, number }),
            open: draft,
            before: Selection::cursor(place(end)).within(draft),
            after: Selection::cursor(place(end + 1)).within(draft),
            commands: vec![insert],
        };
        Stored {
            id: n + 1,
            at_ms: 0,
            parts: vec![],
            record: Arc::new(record),
        }
    };
    let database = history.database_mut();
    let written =
        database.at_once(|database| (0..edits).try_for_each(|n| database.append(&edit(n))));
    written.unwrap();
    (life, draft, history)
}

/// What keeps a stranger from holding up the app must never stand in the way of someone who writes a lot.
#[test]
fn many_edits_since_the_last_point_are_all_read_back() {
    let (_life, draft, history) = typed("many", long_script(4_000), 30_000, 100);
    let recalled = history.recall(draft, 10_000).unwrap().unwrap();
    assert_eq!((recalled.bad, recalled.is_damaged), (None, false));
    assert_eq!(recalled.past.document().version(), 30_000);
}

/// The history holds every deleted line, so other users of the computer have no business in it.
#[test]
#[cfg_attr(
    windows,
    ignore = "there the folder gets its rights from the one above, which is the user's own, and Écrit sets none"
)]
fn only_the_owner_can_look_into_the_folder() {
    let life = Life::new("private", Story::of(13, 1, 3));
    drop(life.begin());
    let rights = std::fs::metadata(life.folder.path()).unwrap().permissions();
    #[cfg(unix)]
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&rights) & 0o777,
        0o700
    );
    #[cfg(not(unix))]
    panic!("nothing is known about {rights:?}");
}

const HELD: &str = "ECRIT_HOLDS_HISTORY";

/// Not a test of its own: the second process of the one below. It writes until it is killed.
#[test]
fn a_process_that_holds_a_history() {
    let Some(path) = std::env::var_os(HELD) else {
        return;
    };
    let life = Life::new("held", Story::of(14, 1, 200));
    let life = Life {
        folder: Folder::new(Path::new(&path)),
        ..life
    };
    let mut history = life.begin();
    life.writes_all(&mut history);
    flush(&history);
    println!("newest {}", life.story.len());
    std::thread::sleep(std::time::Duration::from_secs(60));
}

#[test]
fn another_process_is_kept_out_and_leaves_everything_when_it_is_killed() {
    let scratch = Scratch::new("process");
    let folder = Folder::new(&scratch.path().join("salt"));
    let mut other = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "a_process_that_holds_a_history", "--nocapture"])
        .env(HELD, folder.path())
        // What it leaves behind goes with everything else.
        .env("ECRIT_TEST_DISK", scratch.path())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let said = std::io::BufReader::new(other.stdout.take().unwrap());
    let newest = std::io::BufRead::lines(said).find_map(|line| {
        let line = line.unwrap();
        line.split_once("newest ")?.1.parse::<u64>().ok()
    });
    let refused = History::open(&folder).map(|_| ());
    other.kill().unwrap();
    other.wait().unwrap();
    assert_eq!(refused, Err(Fault::InUse));
    let (mut history, findings) = History::open(&folder).unwrap().unwrap();
    assert_eq!(findings, Findings::default());
    assert_eq!(Some(history.database().newest()), newest);
    assert_eq!(check(&mut history), Ok(()));
}

/// A file from a backup may have become read-only.
#[test]
fn a_file_that_may_not_be_written_is_opened_all_the_same() {
    let mut life = Life::new("read-only", Story::of(15, 1, 60));
    let mut history = life.begin();
    life.writes_all(&mut history);
    history.close().unwrap();
    let path = life.folder.history(1);
    let mut permissions = std::fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&path, permissions).unwrap();
    let (mut history, findings) = life.opens();
    assert_eq!(findings, Findings::default());
    assert_holds(history.database(), &life.story);
    life.story.goes_on(10);
    life.writes_all(&mut history);
    history.close().unwrap();
    assert_holds(life.opens().0.database(), &life.story);
}
