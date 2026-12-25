// SPDX-License-Identifier: GPL-3.0-or-later
//! The threads that keep the history while someone writes: nothing that was handed over is lost, and the
//! writer never waits.
mod common;

use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use common::core::{cursor, place, small_script};
use common::desk::{Desk, Disk, Does, LONG, impatient, opens, quick};
use common::{known, left_behind, names};
use ecrit_core::{Command, Document, FieldChange, Fields, Origin, PartId, Project, Session};
use ecrit_store::history::Fault;
use ecrit_store::history::folder::{Folder, Reach, Said};
use ecrit_store::history::keeper::{Chore, Keeping, Pace};
use ecrit_store::history::open::Findings;
use ecrit_store::history::rows::FileState;

const SOON: Duration = Duration::from_millis(20);

#[test]
fn everything_that_was_handed_over_is_there_afterwards() {
    let mut desk = Desk::new("keeps", 1, quick());
    assert!(desk.keeper.found().is_new && !desk.keeper.found().has_crashed);
    desk.writes(700);
    let standing = desk.standing();
    assert_eq!(standing.handed_over, 700);
    assert_eq!(desk.flush(), Ok(700));
    desk.until_kept();
    assert_eq!(desk.standing().troubles, 0);
    assert_eq!(desk.keeper.close(LONG), Ok(vec![]));
    let path = desk.folder.path().to_owned();
    assert_eq!(names(&path), ["flushed", "history-1.db", "second-copy.db"]);
    // The session is packed, and was not a crash.
    let history = ecrit_store::history::open::History::open(&Folder::new(&path));
    let (history, findings) = history.unwrap().unwrap();
    assert_eq!(findings, Findings::default());
    assert_eq!(history.database().packed(), Ok(700));
    assert_eq!(history.database().ended_in_crash(), Ok(false));
    drop(history);
    assert_eq!(desk.problems(path), Vec::<String>::new());
}

/// What a killed app leaves is all that was committed, and that is told.
#[test]
fn what_is_committed_survives_a_crash() {
    let mut desk = Desk::new("crash", 2, quick());
    for _ in 0..10 {
        desk.writes(30);
        let handed = desk.standing().handed_over;
        desk.until("it is written", |now| now.committed == handed);
        // The disk stops, so that the files stay as they are while they are copied.
        desk.flush().unwrap();
        let left = left_behind(desk.folder.path());
        assert_eq!(desk.problems(left.path().to_owned()), Vec::<String>::new());
    }
    let left = left_behind(desk.folder.path());
    let keeper = opens(&Folder::new(left.path()), quick(), &desk.bell).unwrap();
    let found = keeper.found();
    assert!(found.has_crashed && !found.is_new);
    keeper.close(LONG).unwrap();
    desk.close_and_check();
}

/// `Ok` means that it was flushed since. The disk here notes when that was.
#[test]
fn a_flush_is_done_when_everything_before_it_is_on_the_disk() {
    let mut desk = Desk::new("flush", 3, quick());
    for _ in 0..20 {
        desk.writes(7);
        let last = desk.flush().unwrap();
        assert_eq!(last, desk.handed.len() as u64);
        assert!(desk.standing().flushed >= last);
        let Said::Flushed(1, reach) = desk.folder.read_mark().unwrap() else {
            panic!("nothing is remembered");
        };
        assert!(reach.edit >= last);
    }
    desk.disk.flushes(Does::Hangs);
    desk.writes(5);
    desk.disk.is_stuck();
    assert_eq!(desk.keeper.flush(SOON), Err(Fault::NoAnswer));
    let standing = desk.standing();
    // Another flush cannot make up for that one, but writing goes on.
    let handed = standing.handed_over;
    desk.until("it is written", |now| now.committed == handed);
    assert!(desk.standing().flushed < handed);
    desk.disk.flushes(Does::Works);
    assert_eq!(desk.flush(), Ok(handed));
    desk.close_and_check();
}

/// An app that was killed leaves edits that only the system has. A power cut soon after the next opening would
/// lose them, so they are not called safe before they are flushed too.
#[test]
fn what_a_killed_app_left_is_flushed_before_it_is_called_safe() {
    let mut desk = Desk::new("reopened", 3, quick());
    desk.writes(50);
    desk.flush().unwrap();
    desk.disk.flusher(Does::Hangs);
    desk.writes(50);
    desk.until("it is written", |now| now.committed == 100);
    let killed = || left_behind(desk.folder.path());

    let (left, disk) = (killed(), Disk::new());
    disk.flusher(Does::Hangs);
    let keeper = opens(&disk.folder(left.path()), quick(), &desk.bell).unwrap();
    assert_eq!(keeper.flush(SOON), Err(Fault::NoAnswer));
    assert_eq!(keeper.close(SOON), Err(Fault::NoAnswer));
    let standing = keeper.standing();
    assert_eq!((standing.committed, standing.flushed), (100, 50));
    disk.flusher(Does::Works);
    assert_eq!(keeper.flush(LONG), Ok(100));
    assert_eq!(keeper.standing().flushed, 100);

    // When that flush fails, they are only safe once they are in another file.
    let (left, disk) = (killed(), Disk::new());
    disk.flusher(Does::RefusesOnce(std::io::ErrorKind::Other));
    let keeper = opens(&disk.folder(left.path()), quick(), &desk.bell).unwrap();
    desk.bell
        .until("it is flushed", || keeper.flush(LONG).is_ok());
    assert_eq!(keeper.standing().troubles, 1);
    assert_eq!(
        names(left.path()),
        ["flushed", "history-2.db", "history-2.db-wal"]
    );
    keeper.close(LONG).unwrap();
    assert_eq!(desk.problems(left.path().to_owned()), Vec::<String>::new());
    desk.disk.flusher(Does::Works);
    desk.close_and_check();
}

/// What is written while a flush is going on is not part of it.
#[test]
fn a_flush_counts_only_for_what_was_written_before_it_began() {
    let mut desk = Desk::new("counts", 16, quick());
    desk.writes(20);
    desk.flush().unwrap();
    desk.disk.flushes(Does::Hangs);
    desk.writes(1);
    desk.disk.is_stuck();
    let begun = desk.standing().handed_over;
    desk.writes(30);
    let handed = desk.standing().handed_over;
    desk.until("it is written", |now| now.committed == handed);
    desk.disk.flushes(Does::WorksOnce);
    desk.until("it is flushed", |now| now.flushed > 20);
    assert_eq!(desk.standing().flushed, begun);
    assert_eq!(desk.keeper.flush(SOON), Err(Fault::NoAnswer));
    desk.disk.flushes(Does::Works);
    desk.close_and_check();
}

/// The thread that writes, the one that flushes, or both are stuck. If handing over waited for any of them,
/// this test would never end.
#[test]
fn handing_over_does_not_wait_for_a_disk_that_hangs() {
    for (n, stuck) in ["writes", "flushes", "both"].into_iter().enumerate() {
        let mut desk = Desk::new("hangs", 4 + n as u64, impatient());
        desk.writes(20);
        desk.flush().unwrap();
        match stuck {
            "writes" => desk.disk.writes(Does::Hangs),
            "flushes" => desk.disk.flushes(Does::Hangs),
            _ => desk.disk.does(Does::Hangs),
        }
        desk.writes(1);
        desk.disk.is_stuck();
        desk.writes(3_000);
        assert_eq!(desk.standing().handed_over, 3_021, "{stuck}");
        assert!(desk.standing().flushed <= 20, "{stuck}");
        desk.until_not_kept(&Fault::NoAnswer);
        assert!(desk.standing().troubles > 0, "{stuck}");
        desk.disk.does(Does::Works);
        desk.until_kept();
        assert_eq!(desk.standing().last_trouble, Some(Fault::NoAnswer));
        desk.close_and_check();
    }
}

/// The control for the test above: whoever does wait for the disk gets nowhere until it answers.
#[test]
fn what_waits_for_a_disk_that_hangs_is_stuck() {
    let desk = Desk::new("waits", 8, quick());
    desk.flush().unwrap();
    desk.disk.does(Does::Hangs);
    let keeper = desk.keeper.clone();
    let draft = desk.writer.session.draft();
    let file = known(draft, 1, FileState::Started, 0, "A");
    keeper.add_file(file).unwrap();
    let (done, is_done) = mpsc::channel();
    let waits = std::thread::spawn(move || {
        let flushed = keeper.flush(LONG);
        done.send(()).unwrap();
        flushed
    });
    desk.disk.is_stuck();
    assert!(is_done.recv_timeout(SOON).is_err());
    desk.disk.does(Does::Works);
    assert_eq!(waits.join().unwrap(), Ok(0));
}

#[test]
fn a_second_draft_is_kept_in_the_same_history() {
    let mut desk = Desk::new("drafts", 9, quick());
    let mut other = common::core::Writer::new(common::core::long_script(40));
    desk.writes(20);
    let kept = desk.keeper.begin(&other.session).unwrap();
    let again = desk.keeper.begin(&other.session);
    assert!(matches!(again, Err(Fault::Misuse(_))));
    let mut handed = 0;
    for round in 0..60 {
        desk.writes(3);
        let _ = other.anything(&mut desk.random);
        for record in &other.session.records()[handed..] {
            let number = kept.hand_over(record).unwrap();
            desk.handed.push((number, Arc::clone(record)));
        }
        handed = other.session.records().len();
        if round == 30 {
            desk.flush().unwrap();
        }
    }
    // An edit of the other draft, or one that was handed over before, does not belong here.
    let own = desk.kept.as_ref().unwrap();
    for record in &other.session.records()[handed - 1..] {
        assert!(matches!(own.hand_over(record), Err(Fault::Misuse(_))));
        assert!(matches!(kept.hand_over(record), Err(Fault::Misuse(_))));
    }
    // What is refused is not kept, and nobody may miss that.
    let now = desk.standing().keeping;
    assert!(matches!(now, Keeping::NotKept(Fault::Misuse(_))));
    drop(kept);
    // It is over now, so it can be opened again.
    let resumed = desk.keeper.resume(other.session.draft(), LONG);
    let resumed = resumed.unwrap().unwrap();
    assert_eq!(resumed.session.document(), other.session.document());
    assert!(!resumed.is_older);
    desk.close_and_check();
}

/// An edit that is left out would make a hole that nobody sees until the script is read back.
#[test]
fn an_edit_that_does_not_follow_is_refused() {
    let mut desk = Desk::new("follows", 17, quick());
    desk.writes(5);
    desk.writer.types("a");
    desk.writer.types("b");
    let records = desk.writer.session.records().to_vec();
    let kept = desk.kept.as_ref().unwrap();
    let refused = Err(Fault::Misuse("An edit does not follow the one before."));
    // The one before it was not handed over.
    assert_eq!(kept.hand_over(&records[records.len() - 1]), refused);
    // It would follow, but it is of another draft.
    let mut other = common::core::Writer::new(common::core::small_script());
    other.types("a");
    let base = records[records.len() - 2].base;
    let other = ecrit_core::Record {
        base,
        ..ecrit_core::Record::clone(&other.session.records()[0])
    };
    assert_eq!(kept.hand_over(&Arc::new(other)), refused);
    assert_eq!(desk.standing().handed_over, desk.handed.len() as u64);
    // All that was taken is flushed, and still a flush must not sound as if the refused ones were safe.
    assert_eq!(desk.flush(), refused);
    desk.hand_over();
    desk.close_and_check();
}

/// Format 1 has no place for a part that is added. If it were left out in silence, the edits after it would be
/// about something that nobody knows.
#[test]
fn a_part_that_is_added_is_refused() {
    let desk = Desk::new("adds", 18, quick());
    let session = &desk.writer.session;
    let at = desk.writer.spot();
    for part in [ecrit_core::PartId::from_u128(1), session.draft()] {
        let added = ecrit_core::Record {
            format: ecrit_core::RECORD_FORMAT,
            session: session.id(),
            seq: 0,
            rest: 0,
            base: 0,
            origin: ecrit_core::Origin::Menu,
            now_ms: 0,
            step: None,
            open: session.draft(),
            before: at,
            after: at,
            commands: vec![common::core::add_part(
                &ecrit_core::Document::new(part, common::core::small_script()),
                None,
            )],
        };
        let refused = desk.kept.as_ref().unwrap().hand_over(&Arc::new(added));
        assert!(matches!(refused, Err(Fault::Misuse(_))), "{refused:?}");
        assert_eq!(desk.standing().handed_over, 0);
        assert_eq!(desk.flush(), refused);
    }
}

/// A draft with its plan, and a session on both.
fn with_a_plan() -> (Session, PartId) {
    let [draft, plan, project] = [1, 2, 3].map(PartId::from_u128);
    let documents = vec![
        Document::new(draft, small_script()),
        Document::new_plan(plan, small_script()),
    ];
    let project = Project::restore(project, 0, Fields::default(), documents).unwrap();
    (Session::of_project(project, draft).unwrap(), plan)
}

/// The history has room for one draft so far. A project that has more is refused, because what was left out would be
/// missing the next time.
#[test]
fn a_project_of_several_parts_is_refused() {
    let desk = Desk::new("project", 20, quick());
    let (session, _) = with_a_plan();
    let refused = desk.keeper.begin(&session).err();
    assert!(matches!(refused, Some(Fault::Misuse(_))), "{refused:?}");
    // Nor is there room for what the project itself says, nor for its ID.
    let draft = Document::new(PartId::from_u128(1), small_script());
    let mut project = Project::of(draft.clone());
    project
        .apply(&Command::SetField {
            part: project.part(),
            name: "Title".to_owned(),
            change: FieldChange::Add {
                text: "Salt".to_owned(),
                after: None,
            },
        })
        .unwrap();
    let other = Project::restore(
        PartId::from_u128(3),
        0,
        Fields::default(),
        vec![draft.clone()],
    );
    for project in [project, other.unwrap()] {
        let session = Session::of_project(project, draft.part()).unwrap();
        let refused = desk.keeper.begin(&session).err();
        assert!(matches!(refused, Some(Fault::Misuse(_))), "{refused:?}");
    }
    desk.keeper.begin(&Session::of(draft)).unwrap();
    desk.close_and_check();
}

/// The same for the edits of a session that a history keeps already.
#[test]
fn an_edit_of_more_than_the_open_draft_is_refused() {
    let (mut session, plan) = with_a_plan();
    let draft = session.draft();
    let types = |part| Command::InsertText {
        part,
        at: place(1, 0),
        text: "a".to_owned(),
    };
    let at = |part| cursor(1, 0).within(part);
    let edits = [
        (vec![types(plan)], at(plan)),
        (vec![types(draft)], at(plan)),
        (vec![types(draft), types(plan)], at(draft)),
    ];
    for (n, (commands, at)) in edits.into_iter().enumerate() {
        let desk = Desk::new(&format!("parts-{n}"), 21, quick());
        let kept = &desk.keeper;
        let kept = kept
            .begin(&Session::of(session.document().clone()))
            .unwrap();
        let made = session.records().len();
        session.run(commands, Origin::Menu, 0, at, at).unwrap();
        let refused = kept.hand_over(&session.records()[made]);
        assert!(matches!(refused, Err(Fault::Misuse(_))), "{n}: {refused:?}");
        assert_eq!(desk.standing().handed_over, 0);
        assert_eq!(desk.flush().map(|_| ()), refused.map(|_| ()));
    }
}

/// An edit that comes too late is nowhere, so no flush says that everything is safe.
#[test]
fn nothing_is_called_safe_once_the_history_is_closed() {
    let mut desk = Desk::new("closed", 19, quick());
    desk.writes(10);
    desk.flush().unwrap();
    // Everything in the file is flushed, and then the second copy hangs.
    desk.disk.in_use(Does::Works);
    desk.disk.flushes(Does::Works);
    desk.disk.writes(Does::Hangs);
    let keeper = desk.keeper.clone();
    let closes = std::thread::spawn(move || keeper.close(LONG));
    desk.disk.is_stuck();
    let closed = Fault::Misuse("The history is closed.");
    let is_refused = |desk: &mut Desk| {
        desk.writer.types("late");
        let records = desk.writer.session.records();
        let late = desk
            .kept
            .as_ref()
            .unwrap()
            .hand_over(&records[records.len() - 1]);
        assert_eq!(late, Err(closed.clone()));
        assert_eq!(desk.flush(), Err(closed.clone()));
        assert_eq!(
            desk.standing().keeping,
            Keeping::NotKept(closed.clone()),
            "and that is what is told"
        );
        let asked = desk.keeper.ask(LONG, |history| history.database().newest());
        assert_eq!(asked, Err(closed.clone()));
        let erased = desk.keeper.erase(1, &[], LONG).err();
        assert!(matches!(erased, Some(Fault::Misuse(_))), "{erased:?}");
    };
    is_refused(&mut desk);
    desk.disk.writes(Does::Works);
    assert_eq!(closes.join().unwrap(), Ok(vec![]));
    is_refused(&mut desk);
}

/// Whoever waits for an answer while the history is closed is told so, and not that something broke.
#[test]
fn a_question_that_comes_too_late_is_told_why() {
    let mut desk = Desk::new("late-question", 20, quick());
    desk.writes(10);
    desk.flush().unwrap();
    // The thread that writes is busy, a question waits, and then the history is closed.
    let (go, waits) = mpsc::channel::<()>();
    let (begun, is_busy) = mpsc::channel();
    let keeper = desk.keeper.clone();
    let busy = std::thread::spawn(move || {
        keeper.ask(LONG, move |_| {
            begun.send(()).is_ok() && waits.recv().is_ok()
        })
    });
    is_busy.recv().unwrap();
    let keeper = desk.keeper.clone();
    let ask = move || keeper.ask(LONG, |history| history.database().newest());
    let late = std::thread::spawn(ask);
    // Most often it is waiting by then. If not, it is refused at once, with the same words.
    std::thread::sleep(SOON);
    let keeper = desk.keeper.clone();
    let closes = std::thread::spawn(move || keeper.close(LONG));
    desk.bell.until("it closes", || {
        matches!(desk.standing().keeping, Keeping::NotKept(_))
    });
    go.send(()).unwrap();
    assert_eq!(busy.join().unwrap(), Ok(true));
    closes.join().unwrap().unwrap();
    let late = late.join().unwrap();
    assert_eq!(late, Err(Fault::Misuse("The history is closed.")));
}

/// Closing and opening again and again is as if nobody had ever closed anything.
#[test]
fn a_session_goes_on_where_the_last_one_ended() {
    let mut desk = Desk::new("goes-on", 10, quick());
    for round in 0..6 {
        desk.writes(80);
        let draft = desk.writer.session.draft();
        if round % 2 == 0 {
            desk.keeper.close(LONG).unwrap();
        } else {
            // The threads end by themselves when nobody is there any more.
            let nobody = opens(&desk.folder, quick(), &desk.bell);
            assert_eq!(nobody.err(), Some(Fault::InUse));
            desk.kept = None;
        }
        let bell = Arc::clone(&desk.bell);
        let path = desk.folder.path().to_owned();
        let old = std::mem::replace(&mut desk.keeper, Desk::new("other", 1, quick()).keeper);
        drop((desk.kept.take(), old));
        let mut opened = None;
        bell.until("it can be opened again", || {
            opened = opens(&desk.disk.folder(&path), quick(), &bell).ok();
            opened.is_some()
        });
        desk.keeper = opened.unwrap();
        let found = desk.keeper.found();
        assert_eq!(found, Default::default(), "round {round}");
        let resumed = desk.keeper.resume(draft, LONG).unwrap().unwrap();
        assert_eq!(resumed.session.labels(), desk.writer.session.labels());
        assert_eq!(resumed.session.document(), desk.writer.session.document());
        desk.writer.session = resumed.session;
        desk.kept = Some(resumed.kept);
    }
    desk.writes(20);
    desk.close_and_check();
}

/// The app looks when it is told to, and is not told about every key.
#[test]
fn the_app_is_not_called_while_all_is_well() {
    let mut desk = Desk::new("calm", 11, quick());
    for _ in 0..50 {
        desk.writes(10);
        desk.flush().unwrap();
    }
    assert_eq!(desk.bell.rang(), 0);
    desk.close_and_check();
}

/// What is known about script files goes the same way as the edits.
#[test]
fn files_are_safe_when_a_flush_says_so() {
    let mut desk = Desk::new("files", 12, quick());
    let draft = desk.writer.session.draft();
    for n in 1..=5 {
        desk.writes(4);
        let after = desk.standing().handed_over;
        let file = known(draft, n, FileState::Started, after, "A");
        let number = desk.keeper.add_file(file.clone()).unwrap();
        assert_eq!(number, u64::from(n));
        desk.flush().unwrap();
        let reach = Reach {
            edit: after,
            file: number,
        };
        assert_eq!(desk.folder.read_mark().unwrap(), Said::Flushed(1, reach));
        desk.keeper.finish_file(number, file).unwrap();
    }
    let hash = [3; 32];
    let found = desk.keeper.ask(LONG, move |history| {
        let database = history.database();
        let row = database.files_with_hash(&hash)?.remove(0);
        let mut stretch = database.script_in(&row.file)?.unwrap();
        while database.fetch(&mut stretch, 100)? {}
        let frame = database.frame_of(draft, row.id)?.unwrap().0;
        Ok::<_, Fault>((row, stretch.read()?.0, frame))
    });
    let (row, past, frame) = found.unwrap().unwrap();
    assert_eq!((row.id, row.file.state), (3, FileState::Finished));
    assert_eq!(row.file.after, 12);
    let version = desk.handed[..12]
        .iter()
        .map(|(_, r)| r.commands.len())
        .sum::<usize>();
    assert_eq!(past.document().version(), version as u64);
    assert_eq!(frame, common::frame("A"));
    let without = known(draft, 1, FileState::Started, 0, "A");
    let without = ecrit_store::history::rows::KnownFile {
        frame: None,
        ..without
    };
    assert!(matches!(
        desk.keeper.add_file(without.clone()),
        Err(Fault::Misuse(_))
    ));
    assert!(matches!(
        desk.keeper.finish_file(99, without),
        Err(Fault::Misuse(_))
    ));
    desk.close_and_check();
}

/// Someone who asks something wrong gets an answer, and the history goes on.
#[test]
fn a_question_that_panics_does_no_harm() {
    let mut desk = Desk::new("question", 13, quick());
    desk.writes(5);
    let asked = desk.keeper.ask(LONG, |_| panic!("a test asked for this"));
    assert!(
        matches!(asked, Err::<(), _>(Fault::Panicked(_))),
        "{asked:?}"
    );
    desk.writes(5);
    assert_eq!(desk.keeper.ask(LONG, |h| h.database().newest()), Ok(10));
    assert_eq!(desk.standing().troubles, 0);
    desk.close_and_check();
}

#[test]
fn closing_does_not_wait_longer_than_it_may() {
    // The disk hangs before the edits are safe. Nothing is closed, and it goes on.
    let mut desk = Desk::new("close", 14, quick());
    desk.writes(10);
    desk.flush().unwrap();
    desk.disk.does(Does::Hangs);
    desk.writes(10);
    assert_eq!(desk.keeper.close(SOON), Err(Fault::NoAnswer));
    desk.disk.does(Does::Works);
    desk.writes(10);
    desk.until_kept();

    // It hangs afterwards. The edits are safe, and it is told what is left to do.
    desk.disk.writes(Does::Hangs);
    let left = desk.keeper.close(SOON).unwrap();
    let all = [
        Chore::EndSessions,
        Chore::Pack,
        Chore::SecondCopy,
        Chore::CloseFile,
    ];
    assert_eq!(left, all);
    let late = desk.kept.as_ref().unwrap().hand_over(&desk.handed[0].1);
    assert_eq!(late, Err(Fault::Misuse("The history is closed.")));
    assert!(matches!(
        desk.standing().keeping,
        Keeping::NotKept(Fault::Misuse(_))
    ));
    let copy = left_behind(desk.folder.path());
    assert_eq!(desk.problems(copy.path().to_owned()), Vec::<String>::new());
    desk.disk.writes(Does::Works);
    // Without time only what is quick is done.
    let keeper = desk.keeper.clone();
    let left = Ok(vec![Chore::Pack, Chore::SecondCopy]);
    desk.bell
        .until("it is closed", || keeper.close(LONG) == left);
    desk.close_and_check();
}

/// Everything is safe already. Only a look whether it is there is needed, and there is always time for that.
#[test]
fn closing_without_any_time_works_when_everything_is_safe() {
    // A computer that is very busy does not get to a look as soon as it should.
    let pace = Pace {
        last_look: LONG,
        ..quick()
    };
    for round in 0..40 {
        let mut desk = Desk::new("close-at-once", 19 + round, pace);
        desk.writes(10);
        desk.until_kept();
        let closed = desk.keeper.close(Duration::ZERO);
        assert!(closed.is_ok(), "{round}: {closed:?}");
        desk.close_and_check();
    }
}

/// The file is not closed under the hands of the thread that flushes it.
#[test]
fn closing_waits_for_a_flush_that_is_going_on() {
    let mut desk = Desk::new("close-flush", 18, quick());
    desk.writes(10);
    desk.until_kept();
    // That the session has ended is still written, and then flushed. The second copy hangs until then.
    desk.disk.in_use(Does::Works);
    desk.disk.does(Does::Hangs);
    let keeper = desk.keeper.clone();
    let closes = std::thread::spawn(move || keeper.close(LONG));
    desk.disk.are_stuck(2);
    desk.disk.flusher(Does::Hangs);
    desk.disk.does(Does::Works);
    std::thread::sleep(SOON * 5);
    assert!(!closes.is_finished());
    desk.disk.flusher(Does::Works);
    assert_eq!(closes.join().unwrap(), Ok(vec![]));
    desk.close_and_check();
}

/// Nobody closes anything, and the disk hangs. Dropping everything does not wait.
#[test]
fn dropping_does_not_wait() {
    let disk: Arc<Disk>;
    let (path, bell);
    {
        let mut desk = Desk::new("dropped", 15, quick());
        desk.writes(10);
        desk.disk.does(Does::Hangs);
        desk.writes(10);
        desk.disk.is_stuck();
        disk = Arc::clone(&desk.disk);
        bell = Arc::clone(&desk.bell);
        path = desk.folder.path().to_owned();
        std::mem::forget(std::mem::replace(
            &mut desk.scratch,
            common::Scratch::new("x"),
        ));
    }
    disk.does(Does::Works);
    let folder = Folder::new(&path);
    bell.until("the threads have ended", || {
        opens(&folder, quick(), &bell).is_ok()
    });
    // The last one is still being closed, and Windows does not remove what is open.
    let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
}
