// SPDX-License-Identifier: GPL-3.0-or-later
//! Erased words are in no file afterwards, wherever they were, and also when the app was killed in the
//! middle. And nothing else is gone.
mod common;

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::search::found;
use common::{
    Life, Scratch, Story, acknowledge, assert_script, calm, check, flush, known, left_behind,
    names, read, times, undo_all,
};
use ecrit_core::{Document, ParaKind, Session};
use ecrit_store::history::Fault;
use ecrit_store::history::database::Database;
use ecrit_store::history::folder::{Folder, Reach, Step};
use ecrit_store::history::format::pack_copy;
use ecrit_store::history::numbers::Numbers;
use ecrit_store::history::open::{Beginning, Erasing, Findings, History};
use ecrit_store::history::rows::{FileState, Sitting};
use ecrit_store::history::stretch::BadEdit;

/// All that is known of the words in a history.
struct Words {
    life: Life,
    /// Every word that was pasted, with the number of the edit.
    pasted: Vec<(u64, String)>,
    /// The words in the frames and in the full copies of files, with the last edit in the file.
    in_files: Vec<(u64, String)>,
    /// The words in the newest frame of each draft.
    newest: Vec<String>,
}

/// Three sessions in two drafts. Every tenth edit brings a word that comes nowhere else, and it does not
/// stay for long. There are packs, rows, full copies, files with title pages, a second copy, and a file
/// that was set aside.
fn words(seed: u64) -> (Words, History) {
    let life = Life::new("words", Story::new(seed, 2));
    let mut words = Words {
        life,
        pasted: vec![],
        in_files: vec![],
        newest: vec![String::new(), String::new()],
    };
    let mut history = words.life.begin();
    for round in 0..3 {
        for n in 0..8 {
            let draft = n % 2;
            let word = format!("Word{}x{round}x{n}x", (b'a' + seed as u8 % 26) as char);
            let edit = words.life.story.len() + 1;
            words
                .life
                .story
                .pastes(draft, &format!("{word} "), n % 3 > 0);
            words.pasted.push((edit, word));
            words.life.story.goes_on(8);
            words.life.writes_all(&mut history);
            words.adds_files(&mut history, draft, round, n);
        }
        if round == 2 {
            break;
        }
        while history.database_mut().pack_some(&[], 45).unwrap() {}
        history.second_copy(&calm()).unwrap();
        history.close().unwrap();
        words.life.story.reopen();
        history = words.life.opens().0;
        let newest = words.life.story.len();
        for draft in 0..2 {
            let copy = words.life.story.copy(draft, newest, false);
            history.database_mut().put(&copy).unwrap();
        }
    }
    // As after trouble that could not be put right.
    let aside = "set-aside-20260101T000000Z-history-0.db";
    let aside = words.life.folder.path().join(aside);
    std::fs::copy(words.life.folder.second_copy(), aside).unwrap();
    flush(&history);
    (words, history)
}

impl Words {
    fn adds_files(&mut self, history: &mut History, draft: usize, round: usize, n: usize) {
        let newest = self.life.story.len();
        let title = format!("Title{round}x{n}x");
        let id = self.life.story.drafts[draft];
        let mut file = known(id, n as u8, FileState::Combined, newest, &title);
        if n % 4 < 2 {
            let word = format!("Foreign{round}x{n}x");
            let para = common::core::para(1, ParaKind::Action, &word);
            file.script = Some(pack_copy(&Document::new(id, vec![para])).unwrap());
            self.in_files.push((newest, word));
        }
        history.database_mut().add_file(&file).unwrap();
        self.in_files.push((newest, title.clone()));
        self.newest[draft] = title;
    }

    /// The words that have to be gone when everything up to an edit is erased: those that are in no script
    /// from then on, and in no later edit.
    fn gone(&self, until: u64) -> Vec<String> {
        let story = &self.life.story;
        let mut left = String::new();
        // A word that a line break cuts in two is whole again when that goes, so all later scripts count.
        for after in until..=story.len() {
            for draft in 0..2 {
                for para in story.script(draft, after).paragraphs() {
                    left.push_str(&para.text);
                    left.push('\n');
                }
            }
        }
        for stored in &story.records[until as usize..] {
            left.push_str(&stored.to_row().unwrap().edit);
        }
        let pasted = self.pasted.iter().filter(|(_, word)| !left.contains(word));
        let in_files = self.in_files.iter().filter(|(after, word)| {
            *after <= until && !self.newest.contains(word) || word.starts_with("Title")
        });
        let in_files = in_files.filter(|(_, word)| !self.newest.contains(word));
        pasted
            .chain(in_files)
            .map(|(_, word)| word.clone())
            .collect()
    }

    fn all(&self) -> Vec<String> {
        let all = self.pasted.iter().chain(&self.in_files);
        all.map(|(_, word)| word.clone()).collect()
    }
}

fn erase(history: &mut History, until: u64, most: u64) -> Result<Vec<PathBuf>, Fault> {
    let mut erasure = history.start_erasing(until, &[])?;
    loop {
        match history.erase_some(&mut erasure, most) {
            Ok(true) => {}
            Ok(false) => break,
            Err(fault) => {
                history.stop_erasing(erasure);
                return Err(fault);
            }
        }
    }
    Ok(history.finish_erasing(erasure, &[])?.left)
}

/// Undo goes back as far as something is known of. That is a script from after the line, and not always
/// the first one: a step from before it that was taken back since cannot come again.
#[track_caller]
fn assert_undone(session: &Session, story: &Story, draft: usize, until: u64) {
    let mut scripts = (until..=story.len()).map(|after| story.script(draft, after));
    assert!(scripts.any(|script| script == session.document()));
}

/// What has to be true after everything up to an edit was erased.
fn assert_erased(words: &Words, folder: &Path, history: &mut History, until: u64) {
    let gone = words.gone(until);
    assert_eq!(found(folder, &gone), BTreeSet::new(), "until {until}");
    let story = &words.life.story;
    assert_eq!(check(history), Ok(()));
    let rows = history.database().all_rows().unwrap();
    assert_eq!(rows.len() as u64, story.len() - until);
    for (row, stored) in rows.iter().zip(&story.records[until as usize..]) {
        assert_eq!(row, &stored.to_row().unwrap());
    }
    assert_eq!(history.database().newest(), story.len());
    for after in (until..=story.len())
        .step_by(17)
        .chain([until, story.len()])
    {
        assert_script(history.database(), story, after);
    }
    for (n, draft) in story.drafts.iter().enumerate() {
        assert!(
            until == 0
                || history
                    .database()
                    .stretch(*draft, until - 1)
                    .unwrap()
                    .is_none()
        );
        // Undo goes back to there and ends.
        assert_undone(&undo_all(history, *draft), story, n, until);
        let files = history.database().files_of(*draft, None, 100).unwrap();
        assert_eq!(files.len(), 12);
        let (frame, _) = history
            .database()
            .frame_of(*draft, files[0].id)
            .unwrap()
            .unwrap();
        assert!(frame.top.contains(&words.newest[n]));
        for row in files {
            let has_script = row.file.script.is_some();
            assert!(!has_script || row.file.after > until);
        }
    }
}

#[test]
fn erased_words_are_nowhere_and_nothing_else_is_gone() {
    for seed in 0..5 * times() {
        let (words, history) = words(seed);
        let folder = words.life.folder.path().to_owned();
        // They can be found, in every kind of file.
        let all = found(&folder, &words.all());
        for (_, word) in words.pasted.iter().chain(&words.in_files) {
            assert!(all.iter().any(|(_, found)| found == word), "{word}");
        }
        let files: BTreeSet<&str> = all.iter().map(|(name, _)| &name[..9]).collect();
        assert_eq!(files.len(), 3, "{files:?}");
        history.abandon();
        let newest = words.life.story.len();
        for until in [0, 1, 44, 45, 46, 100, newest - 30, newest - 1, newest] {
            let left = left_behind(&folder);
            let (mut history, _) = History::open(&Folder::new(left.path())).unwrap().unwrap();
            let most = 1 + seed * 20 + until % 13;
            assert_eq!(erase(&mut history, until, most), Ok(vec![]));
            assert_eq!(
                names(left.path()),
                ["flushed", "history-2.db", "history-2.db-wal"]
            );
            assert_erased(&words, left.path(), &mut history, until);
            // The new second copy holds nothing of it either, and neither does what a crash leaves.
            history.second_copy(&calm()).unwrap();
            assert_erased(&words, left.path(), &mut history, until);
            let (mut history, findings) =
                History::open(&Folder::new(left_behind(left.path()).path()))
                    .unwrap()
                    .unwrap();
            assert_eq!(findings, Findings::default());
            assert_eq!(check(&mut history), Ok(()));
        }
    }
}

type Moments = Arc<Mutex<Vec<(Step, Scratch)>>>;

/// A folder that keeps a copy of itself from before every step.
fn filmed(path: &Path) -> (Folder, Moments) {
    let moments: Moments = Arc::default();
    let (kept, own) = (Arc::clone(&moments), path.to_owned());
    let watch = Arc::new(move |step: &Step| {
        kept.lock().unwrap().push((step.clone(), left_behind(&own)));
        Ok(())
    });
    (Folder::watched(path, watch), moments)
}

#[test]
fn a_kill_at_any_step_erases_all_or_nothing_and_says_which() {
    let (words, history) = words(20);
    let path = history.abandon().path().to_owned();
    let (folder, moments) = filmed(&path);
    let (mut history, _) = History::open(&folder).unwrap().unwrap();
    moments.lock().unwrap().clear();
    let until = 100;
    let gone = words.gone(until);
    let mut erasure = history.start_erasing(until, &[]).unwrap();
    let moment = || {
        let copy = left_behind(&path);
        moments.lock().unwrap().push((Step::FlushNames, copy));
    };
    moment();
    while history.erase_some(&mut erasure, 40).unwrap() {
        moment();
    }
    moment();
    let erased = history.finish_erasing(erasure, &[]).unwrap();
    assert!(erased.left.is_empty());
    moments
        .lock()
        .unwrap()
        .push((Step::FlushNames, left_behind(&path)));

    let moments = std::mem::take(&mut *moments.lock().unwrap());
    assert!(moments.len() > 15, "{}", moments.len());
    let mut outcomes = vec![];
    for (step, left) in moments {
        let (mut history, findings) = History::open(&Folder::new(left.path())).unwrap().unwrap();
        outcomes.push(findings.erasing);
        let rest = Findings {
            erasing: findings.erasing,
            ..Findings::default()
        };
        assert_eq!(findings, rest, "{step:?}");
        if history.database().number() == 2 {
            assert!(
                names(left.path()).len() == 3,
                "{step:?} {:?}",
                names(left.path())
            );
            assert_erased(&words, left.path(), &mut history, until);
        } else {
            // Everything is as it was, and it can be done again.
            assert_ne!(findings.erasing, Some(Erasing::Finished), "{step:?}");
            assert_script(history.database(), &words.life.story, 60);
            assert_script(
                history.database(),
                &words.life.story,
                words.life.story.len(),
            );
            assert!(!found(left.path(), &gone).is_empty());
            assert!(
                names(left.path()).iter().all(|name| !name.contains(".new")),
                "{step:?}"
            );
            assert_eq!(erase(&mut history, until, 1_000), Ok(vec![]));
            assert_erased(&words, left.path(), &mut history, until);
        }
        acknowledge(&mut history);
        history.close().unwrap();
        let (_, findings) = History::open(&Folder::new(left.path())).unwrap().unwrap();
        assert_eq!(findings, Findings::default(), "{step:?}");
    }
    // First it is not done, then it is finished, and at the end there is nothing to say.
    outcomes.dedup();
    let expected = [None, Some(Erasing::NotDone), Some(Erasing::Finished), None];
    assert_eq!(outcomes[outcomes.len() - 3..], expected[1..]);
    assert!(outcomes.len() <= 4, "{outcomes:?}");
}

/// Nothing may be removed before what takes its place is on the disk for good, under its own name.
#[test]
fn the_steps_of_erasing_stand_in_the_right_order() {
    let (words, history) = words(21);
    let path = history.abandon().path().to_owned();
    let steps: Arc<Mutex<Vec<Step>>> = Arc::default();
    let kept = Arc::clone(&steps);
    let watch = Arc::new(move |step: &Step| {
        kept.lock().unwrap().push(step.clone());
        Ok(())
    });
    let (mut history, _) = History::open(&Folder::watched(&path, watch))
        .unwrap()
        .unwrap();
    let mut erasure = history.start_erasing(50, &[]).unwrap();
    while history.erase_some(&mut erasure, 100).unwrap() {}
    steps.lock().unwrap().clear();
    history.finish_erasing(erasure, &[]).unwrap();
    let steps = steps.lock().unwrap();
    let at = |wanted: &dyn Fn(&Step) -> bool| steps.iter().position(wanted).unwrap();
    let ends = |path: &Path, name: &str| path.file_name().unwrap() == name;
    let new = "history-2.db.erasing.new";
    let commit = at(&|step| matches!(step, Step::Commit(path) if ends(path, new)));
    let flushed = at(&|step| matches!(step, Step::Flush(path) if ends(path, new)));
    let renamed = at(&|step| matches!(step, Step::Rename(_, to) if ends(to, "history-2.db")));
    let names = at(&|step| matches!(step, Step::FlushNames));
    let is_old = |path: &Path| !path.to_str().unwrap().contains(".new");
    let removed = at(&|step| matches!(step, Step::Remove(path) if is_old(path)));
    assert!(commit < flushed && flushed < renamed && renamed < names && names < removed);
    // And the names are flushed again before it says that all is done.
    let last = steps
        .iter()
        .rposition(|step| matches!(step, Step::Remove(_)));
    assert!(steps[last.unwrap()..].contains(&Step::FlushNames));
    assert_eq!(words.life.folder.path(), path);
}

/// The disk refuses one step after the other. Either everything is as before, or it is erased and says
/// what is left, and the next opening finishes it.
#[test]
fn a_refused_step_leaves_nothing_half_done() {
    let until = 100;
    let mut outcomes = [0, 0, 0];
    for refused in 0.. {
        let (words, history) = words(22);
        let path = history.abandon().path().to_owned();
        let count = Arc::new(AtomicUsize::new(usize::MAX / 2));
        let counted = Arc::clone(&count);
        let watch = Arc::new(move |_: &Step| {
            if counted.fetch_add(1, Ordering::Relaxed) == refused {
                return Err(io::Error::from(io::ErrorKind::PermissionDenied));
            }
            Ok(())
        });
        let (mut history, _) = History::open(&Folder::watched(&path, watch))
            .unwrap()
            .unwrap();
        count.store(0, Ordering::Relaxed);
        let erased = erase(&mut history, until, 60);
        let steps = count.swap(usize::MAX / 2, Ordering::Relaxed);
        match erased {
            Ok(left) => {
                outcomes[usize::from(!left.is_empty())] += 1;
                for path in &left {
                    assert!(path.exists());
                }
                history.close().unwrap();
                let (mut history, findings) = History::open(&Folder::new(&path)).unwrap().unwrap();
                let finished = (!left.is_empty()).then_some(Erasing::Finished);
                assert_eq!(findings.erasing, finished);
                assert_erased(&words, &path, &mut history, until);
            }
            Err(_) => {
                outcomes[2] += 1;
                // What counts is what the next opening finds. The words are all there or all gone.
                history.abandon();
                let (mut history, findings) = History::open(&Folder::new(&path)).unwrap().unwrap();
                let expected = Findings {
                    erasing: findings.erasing,
                    ..Findings::default()
                };
                assert_eq!(findings, expected);
                if history.database().number() == 1 {
                    assert_script(
                        history.database(),
                        &words.life.story,
                        words.life.story.len(),
                    );
                    assert_script(history.database(), &words.life.story, 60);
                } else {
                    assert_erased(&words, &path, &mut history, until);
                }
            }
        }
        if refused >= steps {
            break;
        }
    }
    let [clean, left, failed] = outcomes;
    assert!(clean == 1 && left >= 4 && failed >= 4, "{outcomes:?}");
}

/// A file that could not be removed still holds what was erased. If there is trouble with the new file, or
/// it is damaged, nothing may come back from there.
#[test]
fn erased_words_do_not_come_back_from_a_file_that_was_left() {
    for (is_damaged, can_go_later) in [(true, true), (true, false), (false, true), (false, false)] {
        let (words, history) = words(26);
        let path = history.abandon().path().to_owned();
        let is_held = Arc::new(AtomicBool::new(true));
        let held = Arc::clone(&is_held);
        let watch = Arc::new(move |step: &Step| match step {
            Step::Remove(path)
                if held.load(Ordering::Relaxed)
                    && (path.ends_with("second-copy.db") || path.ends_with("history-1.db")) =>
            {
                Err(io::Error::from(io::ErrorKind::PermissionDenied))
            }
            _ => Ok(()),
        });
        let folder = Folder::watched(&path, watch);
        let (mut history, _) = History::open(&folder).unwrap().unwrap();
        let until = 100;
        assert_eq!(erase(&mut history, until, 60).unwrap().len(), 2);
        let gone = words.gone(until);
        is_held.store(!can_go_later, Ordering::Relaxed);
        let mut history = if is_damaged {
            history.close().unwrap();
            let conn = rusqlite::Connection::open(folder.history(2)).unwrap();
            conn.execute_batch("UPDATE copies SET at_ms = 1").unwrap();
            drop(conn);
            let (history, findings) = History::open(&folder).unwrap().unwrap();
            assert!(findings.damaged.is_some());
            assert!(findings.lost.is_empty(), "{}", findings.lost);
            history
        } else {
            history.abandon();
            let newest = words.life.story.len();
            let scripts: Vec<_> = (0..2)
                .map(|draft| words.life.story.copy(draft, newest, true))
                .collect();
            let beginning = Beginning {
                scripts: &scripts,
                reach: Reach {
                    edit: newest,
                    file: 24,
                },
                ..Beginning::default()
            };
            let mut history = History::begin_again(&folder, &beginning).unwrap();
            while let Some(taken) = history.take_over_some(50).unwrap() {
                assert_eq!(taken, Findings::default());
            }
            history
        };
        let rows = history.database().all_rows().unwrap();
        assert_eq!(rows[0].id, until + 1);
        assert_eq!(check(&mut history), Ok(()));
        acknowledge(&mut history);
        history.close().unwrap();
        let found_in = |folder: &Path| -> BTreeSet<String> {
            found(folder, &gone)
                .into_iter()
                .map(|(name, _)| name)
                .collect()
        };
        if can_go_later {
            assert_eq!(found_in(&path), BTreeSet::new());
        } else {
            let left = ["history-1.db", "second-copy.db"].map(str::to_owned);
            let found = found_in(&path);
            assert!(
                found
                    .iter()
                    .all(|name| name.ends_with(&left[0]) || *name == left[1])
            );
            assert!(found.contains(&left[1]));
        }
        // When nothing holds on to them any more, the next opening removes them.
        is_held.store(false, Ordering::Relaxed);
        let (mut history, findings) = History::open(&folder).unwrap().unwrap();
        let finished = (!can_go_later).then_some(Erasing::Finished);
        assert_eq!(findings.erasing, finished);
        assert_eq!(found_in(&path), BTreeSet::new());
        acknowledge(&mut history);
        drop(history);
        assert_eq!(
            History::open(&folder).unwrap().unwrap().1,
            Findings::default()
        );
    }
}

/// A file that cannot be removed is told at every opening, because it still holds the words. That erasing is finished
/// is no news any more once the app has shown it.
#[test]
fn that_erasing_was_finished_is_told_once() {
    let (words, history) = words(27);
    let path = history.abandon().path().to_owned();
    let is_held = Arc::new(AtomicBool::new(true));
    let held = Arc::clone(&is_held);
    let is_first = |path: &Path| path.to_str().unwrap().ends_with("history-1.db");
    let watch = Arc::new(move |step: &Step| match step {
        Step::Remove(path) if held.load(Ordering::Relaxed) && is_first(path) => {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        }
        _ => Ok(()),
    });
    let folder = Folder::watched(&path, watch);
    let (mut history, _) = History::open(&folder).unwrap().unwrap();
    assert_eq!(erase(&mut history, 100, 60).unwrap(), [folder.history(1)]);
    history.close().unwrap();
    // It gets another name after trouble.
    let opens = |erasing, left| {
        let (history, findings) = History::open(&folder).unwrap().unwrap();
        let are_first = findings.left.iter().all(|path| is_first(path));
        assert!(are_first, "{:?}", findings.left);
        assert_eq!((findings.erasing, findings.left.len()), (erasing, left));
        history
    };
    // The app may be killed before it has shown it.
    drop(opens(Some(Erasing::Finished), 1));
    let mut history = opens(Some(Erasing::Finished), 1);
    acknowledge(&mut history);
    drop(history);
    drop(opens(None, 1));
    let history = opens(None, 1);

    // A new file after trouble knows it too.
    history.abandon();
    let newest = words.life.story.len();
    let scripts: Vec<_> = (0..2)
        .map(|draft| words.life.story.copy(draft, newest, true))
        .collect();
    let beginning = Beginning {
        scripts: &scripts,
        reach: Reach {
            edit: newest,
            file: 24,
        },
        ..Beginning::default()
    };
    let mut history = History::begin_again(&folder, &beginning).unwrap();
    while history.take_over_some(50).unwrap().is_some() {}
    history.close().unwrap();
    let mut history = opens(None, 1);

    // Erasing once more is something new.
    assert_eq!(erase(&mut history, 110, 60).unwrap().len(), 1);
    drop(history);
    let mut history = opens(Some(Erasing::Finished), 1);
    acknowledge(&mut history);
    drop(history);
    is_held.store(false, Ordering::Relaxed);
    assert_eq!(check(&mut opens(None, 0)), Ok(()));
    let listing = Folder::new(&path).list().unwrap();
    assert_eq!((listing.histories.len(), listing.set_aside.len()), (1, 0));
}

/// Whatever erasing does not bring over is gone with the old files. So when a page cannot be read, or an edit is
/// missing that nobody has told, it has to stop before that, and say so.
#[test]
fn erasing_a_damaged_history_leaves_nothing_out() {
    let mut outcomes = [0, 0];
    for has_other_drafts in [true, false] {
        let mut life = Life::new("erase-damaged", Story::of(51, 1, 170));
        let mut history = life.begin();
        life.writes(&mut history, 170);
        let mut lost = Numbers::default();
        lost.add(171, 175);
        history.database_mut().add_lost(&lost).unwrap();
        life.story.goes_on(70);
        // Behind what is to be erased, nothing but these copies leads to the scripts.
        let mut only = vec![];
        for after in [20, 90, 140, 175, 200, 240] {
            life.writes(&mut history, after);
            while after < 200 && history.database_mut().pack_some(&[], 1).unwrap() {}
            if after <= 175 {
                let copy = life.story.copy(0, after, after == 175);
                history.database_mut().put(&copy).unwrap();
            }
            if has_other_drafts {
                let other = Story::new(after, 1);
                let mut copy = other.copy(0, 0, true);
                copy.after = after;
                history.database_mut().put(&copy).unwrap();
                only.push((after, other.drafts[0]));
            } else if after == 175 {
                only.push((after, life.story.drafts[0]));
            }
        }
        history.close().unwrap();
        let until = 140;
        only.retain(|(after, _)| *after > until);
        let newest = 240;
        let whole = std::fs::read(life.folder.history(1)).unwrap();
        let pages = whole.len() / 4_096;
        assert!(pages > 10, "{pages}");
        let changes = [
            "DELETE FROM records WHERE id = 190",
            "UPDATE packs SET last_id = 5 WHERE last_id > 140",
            "UPDATE copies SET at_ms = 5 WHERE after_id = 175",
        ];
        // The row says that it is an old one, and only the index knows better. The packed script comes next.
        let draft = life.story.drafts[0].to_string();
        let row = [&[0, 175], draft.as_bytes(), &[0x28, 0xb5, 0x2f, 0xfd]].concat();
        let mut rows = whole.windows(row.len()).enumerate();
        let (number, _) = rows.find(|(_, bytes)| *bytes == row).unwrap();
        // Without the first page nothing at all can be read.
        for n in 1..pages + changes.len() + 1 {
            if n < pages && (has_other_drafts || n % 3 > 0) {
                continue;
            }
            let left = left_behind(life.folder.path());
            let folder = Folder::new(left.path());
            let mut bytes = whole.clone();
            let what = if n < pages {
                bytes[n * 4_096..][..4_096].fill(0);
                format!("without page {n}")
            } else if n == pages {
                bytes[number + 1] = 5;
                "with a wrong number".to_owned()
            } else {
                changes[n - pages - 1].to_owned()
            };
            std::fs::write(folder.history(1), bytes).unwrap();
            if n > pages {
                let conn = rusqlite::Connection::open(folder.history(1)).unwrap();
                assert!(conn.execute(&what, []).unwrap() > 0, "{what}");
            }
            let what = format!("{what}, other drafts {has_other_drafts}");
            // Every edit was made a second after the one before.
            let last = Database::open(&folder.history(1), 1)
                .and_then(|database| database.last_before(1_000 * (until as i64 + 1)));
            let is_right = matches!(last, Err(Fault::Damaged(_))) || last == Ok(until);
            assert!(is_right, "{what}: {last:?}");
            let (mut history, findings) = History::open(&folder).unwrap().unwrap();
            let number = history.database().number();
            let erased = erase(&mut history, until, 1_000);
            outcomes[usize::from(erased.is_err())] += 1;
            if let Err(fault) = erased {
                assert!(matches!(fault, Fault::Damaged(_)), "{what}: {fault:?}");
                assert_eq!(history.database().number(), number, "{what}");
                assert!(folder.history(number).exists(), "{what}");
                continue;
            }
            // What was lost before was told, and is no reason to refuse.
            let rows = history.database().all_rows().unwrap();
            for id in (until + 1..=newest).filter(|id| !lost.holds(*id)) {
                let is_there = rows.iter().any(|row| row.id == id);
                assert!(is_there || findings.lost.holds(id), "{what}: {id} is gone");
            }
            for (after, draft) in &only {
                let recalled = history.recall(*draft, 1).unwrap();
                // Edits behind it may be lost, and that was told.
                let is_whole = |bad: BadEdit| findings.lost.holds(bad.id);
                let is_there = recalled.is_some_and(|script| script.bad.is_none_or(is_whole));
                let is_told = findings.lost_copies.holds(*after);
                assert!(is_there || is_told, "{what}: the script of {after} is gone");
            }
        }
    }
    assert!(outcomes.iter().all(|times| *times > 2), "{outcomes:?}");
}

/// The writer goes on writing while it is erased, and goes on with the session afterwards.
#[test]
fn edits_arrive_while_older_ones_are_erased() {
    let (mut words, mut history) = words(23);
    let until = words.life.story.len() - 40;
    let mut erasure = history.start_erasing(until, &[]).unwrap();
    let mut sessions = vec![words.life.story.open_sessions()[0]];
    let sitting = Sitting {
        session: sessions[0],
        app: "0.1.0".to_owned(),
        opened_ms: 1,
        closed_ms: None,
    };
    history.database().open_session(&sitting).unwrap();
    let mut portions = 0;
    while history.erase_some(&mut erasure, 9).unwrap() {
        portions += 1;
        words.life.story.goes_on(3);
        words.life.writes_all(&mut history);
    }
    assert!(portions > 2);
    words.life.story.goes_on(5);
    words.life.writes_all(&mut history);
    let file = known(
        words.life.story.drafts[0],
        3,
        FileState::Started,
        until + 1,
        &words.newest[0],
    );
    let id = history.database_mut().add_file(&file).unwrap();
    sessions.push(words.life.story.open_sessions()[1]);
    let erased = history.finish_erasing(erasure, &sessions).unwrap();
    assert!(erased.left.is_empty());
    assert_eq!(history.database().sessions().unwrap(), [sitting]);
    assert!(history.database_mut().finish_file(id).unwrap());

    // The session forgets the same, and what it does from then on fits.
    for (draft, version) in &erased.versions {
        let n = words
            .life
            .story
            .drafts
            .iter()
            .position(|own| own == draft)
            .unwrap();
        assert_eq!(words.life.story.script(n, until).version(), *version);
    }
    assert_eq!(erased.versions.len(), 2);
    words.life.story.goes_on(30);
    words.life.writes_all(&mut history);
    let gone = words.gone(until);
    assert_eq!(found(words.life.folder.path(), &gone), BTreeSet::new());
    for (n, draft) in words.life.story.drafts.iter().enumerate() {
        let undone = undo_all(&history, *draft);
        assert_undone(&undone, &words.life.story, n, until);
        assert_script(
            history.database(),
            &words.life.story,
            words.life.story.len(),
        );
    }
}

/// Packing goes on meanwhile, also over the place where the erasing stands.
#[test]
fn edits_are_packed_while_older_ones_are_erased() {
    let life = Life::new("packed", Story::of(27, 1, 120));
    let mut history = life.begin();
    life.writes_all(&mut history);
    let mut erasure = history.start_erasing(10, &[]).unwrap();
    for most in [30, 25, 40] {
        assert!(history.erase_some(&mut erasure, 15).unwrap());
        assert!(history.database_mut().pack_some(&[], most).unwrap());
    }
    let erased = history.finish_erasing(erasure, &[]).unwrap();
    assert!(erased.left.is_empty());
    let rows = history.database().all_rows().unwrap();
    let ids: Vec<u64> = rows.iter().map(|row| row.id).collect();
    assert_eq!(ids, (11..=life.story.len()).collect::<Vec<_>>());
    assert_eq!(check(&mut history), Ok(()));
    assert_script(history.database(), &life.story, 64);
}

/// SQLite would take a `-wal` file for one of the new history if that got the same name.
#[test]
fn the_new_file_never_gets_a_number_that_was_used() {
    let life = Life::new("used", Story::of(28, 1, 40));
    let mut history = life.begin();
    life.writes_all(&mut history);
    let path = life.folder.path();
    std::fs::copy(path.join("history-1.db-wal"), path.join("history-2.db-wal")).unwrap();
    assert_eq!(erase(&mut history, 30, 100), Ok(vec![]));
    assert_eq!(history.database().number(), 3);
    assert_script(history.database(), &life.story, 35);
    assert_eq!(names(path), ["flushed", "history-3.db", "history-3.db-wal"]);
}

/// A draft that the writer has removed can go altogether, unless something was written in it since.
#[test]
fn a_draft_can_be_left_out() {
    let (words, history) = words(24);
    let folder = history.abandon();
    let story = &words.life.story;
    let newest = story.len();
    let other = story.drafts[1];
    for until in [newest, 100] {
        let left = left_behind(folder.path());
        let (mut history, _) = History::open(&Folder::new(left.path())).unwrap().unwrap();
        let mut erasure = history.start_erasing(until, &[other]).unwrap();
        while history.erase_some(&mut erasure, 30).unwrap() {}
        let erased = history.finish_erasing(erasure, &[]).unwrap();
        assert_eq!(erased.versions.len(), if until == newest { 1 } else { 2 });
        if until < newest {
            assert_erased(&words, left.path(), &mut history, until);
            continue;
        }
        assert_eq!(history.database().drafts().unwrap(), [story.drafts[0]]);
        let (past, bad) = read(history.database(), story.drafts[0], newest);
        assert_eq!((past.document(), bad), (story.script(0, newest), None));
        assert_eq!(found(left.path(), &words.newest[1..]), BTreeSet::new());
        assert_eq!(check(&mut history), Ok(()));
    }
}

/// Someone has looked at the draft once more before it is left out, so there is a full copy of it from after
/// the line, and a file of it was found with a script of its own.
#[test]
fn a_draft_that_is_left_out_does_not_stay_in_a_later_copy() {
    let mut words = words(26).0;
    let (keep, forget) = (0, words.life.story.drafts[1]);
    let until = words.life.story.len();
    let mut history = words.life.opens().0;
    for n in 0..5 {
        words.life.story.pastes(keep, &format!("later {n} "), false);
    }
    words.life.writes_all(&mut history);
    let newest = words.life.story.len();
    let copy = words.life.story.copy(1, newest, false);
    history.database_mut().put(&copy).unwrap();
    words.adds_files(&mut history, 1, 9, 0);
    let script = words.life.story.script(1, newest).paragraphs();
    let mut gone: Vec<String> = script.iter().map(|para| para.text.clone()).collect();
    gone.retain(|text| text.contains("Word"));
    gone.extend(["Foreign9x0x".to_owned(), "Title9x0x".to_owned()]);
    assert!(gone.len() > 2, "there is nothing to look for");
    let there = found(words.life.folder.path(), &gone);
    let is_there = |word: &String| there.iter().any(|(_, found)| found == word);
    assert!(gone.iter().all(is_there));
    let erasure = history.start_erasing(until, &[forget]).unwrap();
    let erased = history.finish_erasing(erasure, &[]).unwrap();
    assert_eq!(erased.versions.len(), 1);
    let left = found(words.life.folder.path(), &gone);
    assert_eq!(left, BTreeSet::new());
    let known = history.database().drafts().unwrap();
    assert_eq!(known, [words.life.story.drafts[keep]]);
    assert_eq!(check(&mut history), Ok(()));
}

/// Undo may take back in the later part what was written in the earlier one, wherever the line is drawn.
#[test]
fn undo_across_the_line_stays_readable() {
    let mut story = Story::new(40, 1);
    let life = {
        for n in 0..12 {
            story.pastes(0, &format!("word {n} "), false);
        }
        for _ in 0..40 {
            story.goes_on(1);
        }
        Life::new("across", story)
    };
    let mut history = life.begin();
    life.writes_all(&mut history);
    let folder = history.abandon();
    for until in 0..=life.story.len() {
        let left = left_behind(folder.path());
        let (mut history, _) = History::open(&Folder::new(left.path())).unwrap().unwrap();
        assert_eq!(erase(&mut history, until, 1_000), Ok(vec![]));
        for after in until..=life.story.len() {
            assert_script(history.database(), &life.story, after);
        }
        // The session as it was goes on in the same way when it forgets the same.
        let recalled = history.recall(life.story.drafts[0], 10).unwrap().unwrap();
        assert_eq!(recalled.bad, None);
        let mut session = Session::resume(recalled.past);
        while session.undo(0).is_ok() {}
        assert_undone(&session, &life.story, 0, until);
        while session.redo(0).is_ok() {}
    }
}

#[test]
fn what_cannot_be_erased_is_refused() {
    let (words, mut history) = words(25);
    let newest = words.life.story.len();
    let beyond = history.start_erasing(newest + 1, &[]);
    assert!(matches!(beyond, Err(Fault::Misuse(_))));
    // Given up in the middle, nothing has happened.
    let before = names(words.life.folder.path());
    let mut erasure = history.start_erasing(50, &[]).unwrap();
    assert!(history.erase_some(&mut erasure, 10).unwrap());
    history.stop_erasing(erasure);
    assert_eq!(names(words.life.folder.path()), before);
    assert_script(history.database(), &words.life.story, 20);
    history.close().unwrap();

    // Damage has to be repaired first.
    let path = words.life.folder.history(1);
    let conn = rusqlite::Connection::open(&path).unwrap();
    let last = "(SELECT max(id) - 5 FROM records)";
    conn.execute_batch(&format!("UPDATE records SET seq = 999 WHERE id = {last}"))
        .unwrap();
    drop(conn);
    let (mut history, _) = words.life.opens();
    for until in [20, newest] {
        let refused = erase(&mut history, until, 50);
        assert!(
            matches!(refused, Err(Fault::Damaged(_))),
            "{until} {refused:?}"
        );
        let names = names(words.life.folder.path());
        assert!(names.iter().all(|name| !name.contains(".new")));
    }
    let (mut history, findings) = history.repair().unwrap();
    assert_eq!(findings.lost.runs(), [(newest - 5, newest - 5)]);
    // The gap stays known, and the script from before it is the last that there is.
    assert_eq!(erase(&mut history, 20, 50), Ok(vec![]));
    assert_eq!(history.database().lost().runs(), [(newest - 5, newest - 5)]);
    assert_eq!(check(&mut history), Ok(()));
    assert_script(history.database(), &words.life.story, newest - 6);
    assert_eq!(erase(&mut history, newest, 50), Ok(vec![]));
    assert!(history.database().lost().is_empty());
    assert_eq!(check(&mut history), Ok(()));
    let gone = words.gone(newest);
    let allowed: Vec<String> = words.gone(newest - 6);
    let both: Vec<String> = gone
        .into_iter()
        .filter(|word| allowed.contains(word))
        .collect();
    assert_eq!(found(words.life.folder.path(), &both), BTreeSet::new());
}

/// The clock was wrong for a while. Everything that claims to be older goes, and what lies before that.
#[test]
fn a_date_is_found_whatever_the_clock_did() {
    let mut story = Story::of(50, 1, 40);
    let count = story.records.len();
    let times: Vec<i64> = (0..count as i64)
        .map(|n| match n {
            10..20 => 500_000 + n,
            30 => 5,
            _ => 1_000 * n,
        })
        .collect();
    for (stored, at_ms) in story.records.iter_mut().zip(&times) {
        stored.at_ms = *at_ms;
    }
    let life = Life::new("clock", story);
    let mut history = life.begin();
    life.writes_all(&mut history);
    for most in [0, 7, 13, 100] {
        if most > 0 {
            history.database_mut().pack_some(&[], most).unwrap();
        }
        for at_ms in [
            0, 5, 6, 3_000, 9_000, 25_000, 31_001, 38_000, 500_005, 900_000,
        ] {
            let expected = times.iter().rposition(|time| *time < at_ms);
            let expected = expected.map_or(0, |n| n as u64 + 1);
            assert_eq!(
                history.database().last_before(at_ms),
                Ok(expected),
                "{at_ms}"
            );
        }
    }
}
