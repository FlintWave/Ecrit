// SPDX-License-Identifier: GPL-3.0-or-later
//! No size is too large: a script beyond any real one, and more edits than anybody makes while a disk hangs.
//!
//! On CI both are smaller than what `openspec/changes/archive/2026-12-26-project-backbone/specs/app-backbone/spec.md` says, so that they take
//! seconds. The whole size, a script of 100 MB and a million edits, runs by hand, and has to fit in 4 GB:
//! `ECRIT_WHOLE_SIZE=1 cargo test --release -p ecrit-store --test size -- --nocapture --test-threads=1`
mod common;

use std::sync::Arc;
use std::time::Instant;

use common::Scratch;
use common::core::{DRAFT, long_script};
use common::desk::{Bell, Desk, Does, LONG, older, opens, quick};
use ecrit_core::{Command, Document, Origin, Place, Refusal, Selection, Session};
use ecrit_store::history::folder::Folder;
use ecrit_store::history::keeper::Pace;

fn sized(whole: usize, on_ci: usize) -> usize {
    let is_whole = std::env::var_os("ECRIT_WHOLE_SIZE").is_some();
    if is_whole { whole } else { on_ci }
}

/// Says how long each step has taken, and the most memory that the process has had so far.
struct Clock(Instant);

impl Clock {
    fn says(&mut self, what: &str) {
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let line = status.lines().find(|line| line.starts_with("VmHWM:"));
        let peak = line.and_then(|line| line.split_whitespace().nth(1)?.parse::<u64>().ok());
        let peak = peak.unwrap_or_default() / 1024;
        println!("{what}: {:.1?}, at most {peak} MB", self.0.elapsed());
        self.0 = Instant::now();
    }
}

/// A script of so many bytes, in paragraphs as long as they are in most scripts.
fn long_file(bytes: usize) -> String {
    let mut file = String::with_capacity(bytes + 1_000);
    let mut scene = 0;
    while file.len() < bytes {
        scene += 1;
        file += &format!(
            "INT. LIGHTHOUSE, ROOM {scene} - NIGHT\n\nThe lamp turns, étoile. She waits for the boat that \
             does not come, and counts the seconds from one flash to the next.\n\nMARA\nNobody comes back \
             from there in a storm like this one, and nobody ever has.\n\n"
        );
    }
    file
}

/// Puts another word in every place where one stands, in one edit.
fn replaced(document: &Document, word: &str, other: &str) -> Vec<Command> {
    let part = document.part();
    let mut commands = vec![];
    for para in document.paragraphs() {
        let mut before = 0;
        for (n, words) in para.text.split(word).enumerate() {
            if n > 0 {
                let (id, end) = (para.id, before + word.chars().count());
                commands.push(Command::DeleteText {
                    part,
                    para: id,
                    start: before,
                    end,
                });
                commands.push(Command::InsertText {
                    part,
                    at: Place {
                        para: id,
                        at: before,
                    },
                    text: other.to_owned(),
                });
                before += other.chars().count();
            }
            before += words.chars().count();
        }
    }
    commands
}

/// A script is opened, a word is replaced everywhere, and the project is closed and opened again. All of it is there, and one
/// undo takes the replacement back.
#[test]
fn a_script_beyond_any_real_one() {
    let scratch = Scratch::new("beyond");
    let folder = Folder::new(scratch.path());
    let bell = Arc::new(Bell::default());
    let mut clock = Clock(Instant::now());
    let first = {
        let file = long_file(sized(100_000_000, 2_000_000));
        let opened = ecrit_core::fountain::read(file.as_bytes()).unwrap();
        clock.says("read from the file");
        opened.draft(DRAFT)
    };
    println!("{} paragraphs", first.paragraphs().len());

    let keeper = opens(&folder, Pace::default(), &bell).unwrap();
    let mut session = Session::of(first.clone());
    let kept = keeper.begin(&session).unwrap();
    keeper.flush(LONG).unwrap();
    clock.says("its history begun and flushed");

    let commands = replaced(&first, "Nobody", "No one at all");
    println!("{} commands in one edit", commands.len());
    let start = Place {
        para: first.paragraphs()[0].id,
        at: 0,
    };
    let here = Selection::cursor(start).within(DRAFT);
    session.run(commands, Origin::Menu, 0, here, here).unwrap();
    clock.says("replaced everywhere");
    kept.hand_over(session.records().last().unwrap()).unwrap();
    keeper.flush(LONG).unwrap();
    clock.says("that flushed");
    let replaced = session.document().clone();
    assert!(replaced != first);
    let text = |document: &Document| document.paragraphs()[3].text.clone();
    assert!(
        text(&replaced).starts_with("No one at all comes"),
        "{}",
        text(&replaced)
    );
    drop((kept, session));
    keeper.close(LONG).unwrap();
    drop(keeper);
    clock.says("closed");

    let keeper = opens(&folder, Pace::default(), &bell).unwrap();
    let resumed = keeper.resume(Some(DRAFT), LONG).unwrap().unwrap();
    clock.says("opened again");
    let (mut session, kept) = (resumed.session, resumed.kept);
    assert!(*session.document() == replaced, "it is not all there");
    bell.until("the older steps arrive", || {
        assert_eq!(older(&mut session, &kept), None);
        session.undo(0) != Err(Refusal::NotYet)
    });
    clock.says("undone");
    assert!(*session.document() == first, "it is not taken back");
    kept.hand_over(session.records().last().unwrap()).unwrap();
    drop(kept);
    keeper.close(LONG).unwrap();
    clock.says("closed");
}

/// The disk hangs or refuses, and the writer goes on for longer than anybody ever would. Every edit is kept and can be undone,
/// and all of them are written as soon as the disk is back.
#[test]
fn a_disk_that_is_away_for_hours() {
    let count = sized(1_000_000, 10_000);
    for away in [Does::Hangs, Does::Refuses(std::io::ErrorKind::Other)] {
        println!("{away:?}");
        let mut clock = Clock(Instant::now());
        let mut desk = Desk::with("away", 1, quick(), long_script(1_000));
        desk.flush().unwrap();
        desk.disk.does(away);
        let ids: Vec<_> = desk
            .writer
            .session
            .document()
            .paragraphs()
            .iter()
            .map(|para| para.id)
            .collect();
        let kept = desk.kept.as_ref().unwrap();
        let session = &mut desk.writer.session;
        for n in 0..count {
            // Never twice in the same paragraph, so that each of them is a step of its own.
            let at = Place {
                para: ids[n % ids.len()],
                at: 0,
            };
            let here = Selection::cursor(at).within(session.draft());
            let text = ["a", "b", " "][n % 3].to_owned();
            let edit = vec![Command::InsertText {
                part: session.draft(),
                at,
                text,
            }];
            session.run(edit, Origin::Menu, 0, here, here).unwrap();
            kept.hand_over(session.records().last().unwrap()).unwrap();
        }
        clock.says("written while the disk is away");
        let standing = desk.keeper.standing();
        assert_eq!((standing.handed_over, standing.flushed), (count as u64, 0));
        let written = session.document().clone();
        let first = desk.first.document(session.draft()).unwrap().clone();

        desk.disk.does(Does::Works);
        assert_eq!(desk.flush(), Ok(count as u64));
        clock.says("flushed");
        desk.reopens(quick());
        clock.says("closed and opened again");
        assert!(
            *desk.writer.session.document() == written,
            "it is not all there"
        );
        let mut undone = 0;
        while undone < count {
            let kept = desk.kept.as_ref().unwrap();
            let session = &mut desk.writer.session;
            assert_eq!(older(session, kept), None);
            match session.undo(0) {
                Ok(_) => undone += 1,
                Err(Refusal::NotYet) => desk.bell.until("the older steps arrive", || {
                    assert_eq!(older(session, kept), None);
                    !session.wants_older()
                }),
                Err(other) => panic!("{undone} undone, then {other:?}"),
            }
        }
        assert_eq!(desk.writer.session.undo(0), Err(Refusal::Nothing));
        assert!(
            *desk.writer.session.document() == first,
            "it is not taken back"
        );
        clock.says("undone one by one");
        desk.keeper.close(LONG).unwrap();
        clock.says("closed");
    }
}
