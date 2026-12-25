// SPDX-License-Identifier: GPL-3.0-or-later
//! Someone pastes a text without blank lines, which becomes one paragraph as long as a novel, and writes in
//! it. Every edit costs more there than anywhere else, and all of them have to come back.
mod common;

use std::time::Duration;

use common::core::{para, place};
use common::desk::{Desk, Does, LONG};
use ecrit_core::{Origin, ParaKind};
use ecrit_store::history::keeper::Pace;

const LINE: &str =
    "The lamp turns. Mara counts the seconds between flashes, lips moving, one hand flat. ";

/// So long the writer waits for such a script. It takes a fifth of that on a good computer.
const AT_MOST: Duration = Duration::from_secs(2);

/// Someone types so many letters from a place on, with a pause after every fifty.
fn types(desk: &mut Desk, start: usize, letters: usize) {
    for n in 0..letters {
        let cursor = place(1, start + n);
        let letter = if n % 6 == 5 { " " } else { "x" };
        if n % 50 == 0 {
            desk.writer.session.end_step();
        }
        let session = &mut desk.writer.session;
        let typed = session.replace_range(cursor, cursor, letter, Origin::Typing, 0);
        typed.unwrap();
        desk.hand_over();
    }
}

/// A script of one paragraph with so many letters in it, all of them pasted.
fn novel(letters: usize) -> Desk {
    let first = vec![para(1, ParaKind::Action, "")];
    let mut desk = Desk::with("novel", 3, Pace::default(), first);
    let text = LINE.repeat(letters / LINE.len());
    desk.writer.put(&text, Origin::Paste).unwrap();
    desk.hand_over();
    desk
}

/// Closes the history, opens it the next day, and looks whether the script is the same.
fn next_day(desk: &mut Desk) -> Duration {
    let script = desk.writer.session.document().clone();
    let took = desk.reopens(Pace::default());
    let length = |script: &ecrit_core::Document| script.paragraphs()[0].text.len();
    let read = desk.writer.session.document();
    assert_eq!(length(read), length(&script), "letters are gone");
    assert!(read == &script);
    assert_eq!(desk.standing().troubles, 0);
    took
}

/// After which edits there is a full copy.
fn copies(desk: &Desk) -> Vec<u32> {
    let conn = rusqlite::Connection::open(desk.folder.path().join("history-1.db")).unwrap();
    let mut copies = conn
        .prepare("SELECT after_id FROM copies ORDER BY 1")
        .unwrap();
    let copies = copies.query_map([], |row| row.get(0)).unwrap();
    copies.map(Result::unwrap).collect()
}

#[test]
fn what_is_typed_in_a_novel_is_all_there() {
    let letters = 5_000_000 / LINE.len() * LINE.len();
    for (at, start, needs_a_copy) in [
        ("end", letters, false),
        ("middle", letters / 2, false),
        ("start", 0, true),
    ] {
        let mut desk = novel(letters);
        types(&mut desk, start, 2_000);
        desk.flush().unwrap();
        types(&mut desk, start + 2_000, 1_000);
        // Something else may keep the computer busy once, but not every time.
        let mut took = (0..3).map(|_| next_day(&mut desk));
        let took = took.find(|took| *took < AT_MOST);
        println!("3,000 letters at the {at}: read back in {took:.0?}");
        assert!(took.is_some(), "{at}: longer than {AT_MOST:?} every time");
        desk.keeper.close(LONG).unwrap();
        let copies = copies(&desk);
        let is_between = copies.iter().any(|after| (2..3_001).contains(after));
        assert_eq!(is_between, needs_a_copy, "{at}: {copies:?}");
    }
}

/// A day of writing at the start of a long paragraph, where every edit moves all of it.
#[test]
fn undo_goes_back_to_before_the_novel() {
    let mut desk = novel(1_500_000);
    types(&mut desk, 0, 10_100);
    let took = next_day(&mut desk);
    let begun = std::time::Instant::now();
    let (waited, why) = desk.undoes_all();
    println!(
        "read back in {took:.0?}, undone in {:.0?}, waited {waited} times",
        begun.elapsed()
    );
    assert_eq!(why, None);
    let first: Vec<_> = desk.first.iter().collect();
    let paras = desk.writer.session.document().paragraphs().iter();
    assert!(paras.map(|para| &**para).eq(first));
    // All of that undoing is work again.
    next_day(&mut desk);
    desk.keeper.close(LONG).unwrap();
}

/// The disk hangs while someone pastes a chapter and takes it back again and again. All of it is written at once
/// then, and still there is never more between two full copies than can be read back quickly.
#[test]
fn full_copies_come_early_enough_when_much_has_been_waiting() {
    let mut desk = novel(1_000);
    desk.flush().unwrap();
    desk.disk.writes(Does::Hangs);
    let chapter = LINE.repeat(10_000);
    for _ in 0..60 {
        desk.writer.put(&chapter, Origin::Paste).unwrap();
        desk.writer.undo().unwrap();
        desk.hand_over();
    }
    desk.disk.writes(Does::Works);
    desk.flush().unwrap();
    desk.keeper.close(LONG).unwrap();
    let copies = copies(&desk);
    // Every chapter counts for about a thousand edits.
    let far = copies.windows(2).map(|pair| pair[1] - pair[0]).max();
    assert!(far.is_some_and(|far| far <= 40), "{copies:?}");
}
