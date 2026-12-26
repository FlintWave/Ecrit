// SPDX-License-Identifier: GPL-3.0-or-later
//! Erased words are in no file afterwards, wherever they were, and also when the app was killed in the
//! middle. And nothing else is gone.
mod common;

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::core::{add_part, para};
use common::search::found;
use common::{
    Life, Scratch, Story, acknowledge, assert_is, assert_script, calm, check, flush, known,
    left_behind, names, number_of_copy, put_points, read, seal, times, undo_all, undo_known,
};
use ecrit_core::{
    Command, Document, DocumentKind, FieldChange, ParaId, ParaKind, Paragraph, PartId, Project,
    Session, SessionId,
};
use ecrit_store::history::Fault;
use ecrit_store::history::database::Database;
use ecrit_store::history::erase::Stays;
use ecrit_store::history::folder::{Folder, Reach, Step};
use ecrit_store::history::format::pack_copy;
use ecrit_store::history::numbers::Numbers;
use ecrit_store::history::open::{Beginning, Erasing, Findings, History};
use ecrit_store::history::point::Point;
use ecrit_store::history::rows::FileState;

/// All that is known of the words in a history.
struct Words {
    life: Life,
    /// Every word that was pasted or written somewhere else, with the number of the edit.
    pasted: Vec<(u64, String)>,
    /// The words in the frames and in the full copies of files, with the last edit in the file.
    in_files: Vec<(u64, String)>,
    /// The words in the newest frame of each draft.
    newest: Vec<String>,
    /// The edits after which there is a point.
    points: Vec<u64>,
}

/// Three sessions in a project with two drafts. Every tenth edit brings a word that comes nowhere else, and it does
/// not stay for long. There are packs, rows, points, files with title pages, a second copy, and a file that was set
/// aside.
fn words(seed: u64) -> (Words, History) {
    let life = Life::new("words", Story::new(seed, 2));
    let mut words = Words {
        life,
        pasted: vec![],
        in_files: vec![],
        newest: vec![String::new(), String::new()],
        points: vec![0],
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
        words.writes_elsewhere(round);
        words.life.writes_all(&mut history);
        if round == 2 {
            break;
        }
        while history.database_mut().pack_some(&[], 45).unwrap() {}
        history.second_copy(&calm()).unwrap();
        history.close().unwrap();
        words.life.story.reopen();
        history = words.life.opens().0;
        words.puts_point(&mut history);
    }
    // As after trouble that could not be put right.
    let aside = "set-aside-20260101T000000Z-history-0.db";
    let aside = words.life.folder.path().join(aside);
    std::fs::copy(words.life.folder.second_copy(), aside).unwrap();
    flush(&history);
    (words, history)
}

impl Words {
    /// As at every opening.
    fn puts_point(&mut self, history: &mut History) {
        let (story, last) = (&self.life.story, *self.points.last().unwrap());
        let point = story.point(story.len(), Some(last));
        history.database_mut().put(&point).unwrap();
        self.points.push(story.len());
    }

    /// A word each in a field of the project, on a title page and in the plan, in the place of the one that was there before.
    fn writes_elsewhere(&mut self, round: usize) {
        let story = &mut self.life.story;
        let (project, draft) = (story.project(0).part(), story.drafts[round % 2]);
        for (part, name) in [(project, "Genre"), (draft, "Title")] {
            let word = format!("{name}{round}xfieldx");
            let now = story.project(story.len());
            let fields = now.document(part).map_or(now.fields(), Document::fields);
            let is_there = fields.as_slice().iter().any(|field| field.name == name);
            let text = word.clone();
            let change = match is_there {
                true => FieldChange::Set(text),
                false => FieldChange::Add { text, after: None },
            };
            let name = name.to_owned();
            story.runs(vec![Command::SetField { part, name, change }]);
            self.pasted.push((story.len(), word));
        }
        let now = story.project(story.len());
        let is_plan = |own: &&Document| own.kind() == DocumentKind::Plan;
        let plan = now.documents().find(is_plan).unwrap().part();
        let card = |round: usize| ParaId::from_u128(9_000 + round as u128);
        let word = format!("Card{round}x");
        let mut commands = vec![Command::InsertParas {
            part: plan,
            after: None,
            paras: vec![para(9_000 + round as u128, ParaKind::Action, &word)],
        }];
        let before = round.checked_sub(1).map(card);
        let is_there = |id: &ParaId| now.document(plan).unwrap().row(*id).is_ok();
        if let Some(before) = before.filter(is_there) {
            let ids = vec![before];
            commands.push(Command::DeleteParas { part: plan, ids });
        }
        story.runs(commands);
        self.pasted.push((story.len(), word));
    }

    fn adds_files(&mut self, history: &mut History, draft: usize, round: usize, n: usize) {
        let newest = self.life.story.len();
        let title = format!("Title{round}x{n}x");
        let id = self.life.story.drafts[draft];
        let mut file = known(id, n as u8, FileState::Combined, newest, &title);
        if n % 4 < 2 {
            let word = format!("Foreign{round}x{n}x");
            let para = para(1, ParaKind::Action, &word);
            file.script = Some(pack_copy(&Document::new(id, vec![para])).unwrap());
            self.in_files.push((newest, word));
        }
        history.database_mut().add_file(&file).unwrap();
        self.in_files.push((newest, title.clone()));
        self.newest[draft] = title;
    }

    /// The words that have to be gone when everything up to an edit is erased: those that are in no part of the
    /// project from then on, and in no later edit.
    fn gone(&self, until: u64) -> Vec<String> {
        let story = &self.life.story;
        let mut left = String::new();
        // A word that a line break cuts in two is whole again when that goes, so the project after every edit counts.
        for after in [until].into_iter().chain(story.edits_from(until + 1)) {
            let project = story.project(after);
            let paras = project.documents().flat_map(Document::paragraphs);
            let fields = project.documents().map(Document::fields);
            let fields = fields.chain([project.fields()]);
            let fields = fields.flat_map(|fields| fields.as_slice());
            let texts = paras.map(|para| &para.text);
            for text in texts.chain(fields.map(|field| &field.text)) {
                left.push_str(text);
                left.push('\n');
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
    for portion in 0.. {
        assert!(portion < 5_000, "it does not come to an end");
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

/// What has to be true after everything up to an edit was erased, and with it the rest of that edit.
fn assert_erased(words: &Words, folder: &Path, history: &mut History, until: u64) {
    let until = words.life.story.end(until);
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
    let is_before = |after| history.database().stretch(after, None).unwrap().is_some();
    assert!(until == 0 || !is_before(until - 1));
    // Undo goes back to there and ends.
    story.assert_undone_to(&undo_all(history), until);
    for (n, draft) in story.drafts.iter().enumerate() {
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
    let gone = words.gone(words.life.story.end(until));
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
        let gone = words.gone(words.life.story.end(until));
        let newest = words.life.story.len();
        is_held.store(!can_go_later, Ordering::Relaxed);
        let mut history = if is_damaged {
            history.close().unwrap();
            let conn = rusqlite::Connection::open(folder.history(2)).unwrap();
            conn.execute_batch("UPDATE points SET at_ms = 1").unwrap();
            drop(conn);
            let (history, findings) = History::open(&folder).unwrap().unwrap();
            assert!(findings.damaged.is_some());
            assert!(findings.lost.is_empty(), "{}", findings.lost);
            history
        } else {
            history.abandon();
            let beginning = Beginning {
                points: &[words.life.story.point(newest, None)],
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
        assert_eq!(rows[0].id, words.life.story.end(until) + 1);
        let recalled = history.recall(None, 1).unwrap().unwrap();
        let project = words.life.story.project(newest);
        if is_damaged {
            // Only the points said what the project itself was.
            assert_eq!(
                (recalled.older, recalled.missing),
                (vec![project.part()], vec![])
            );
        } else {
            assert_is(recalled.past.project(), project, "after trouble");
        }
        assert!(recalled.past.project().documents().eq(project.documents()));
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
    let beginning = Beginning {
        points: &[words.life.story.point(newest, None)],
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
fn erases_a_damaged_history(drafts: usize) {
    let mut outcomes = [0, 0];
    let mut life = Life::new("erase-damaged", Story::new(51, drafts).with(1, 170));
    let mut history = life.begin();
    let first = life.story.len();
    life.writes_all(&mut history);
    life.story.goes_on(5);
    let mut lost = Numbers::default();
    lost.add(first + 1, life.story.len());
    history.database_mut().add_lost(&lost).unwrap();
    let begins_anew = life.story.len();
    life.story.goes_on(65);
    // Behind what is to be erased, nothing but the last of these points leads to the project.
    let mut known = 0;
    for after in [20, 90, 140, begins_anew, 200, 240] {
        let after = life.story.whole(after);
        life.writes(&mut history, after);
        while after < 190 && history.database_mut().pack_some(&[], 1).unwrap() {}
        if after <= begins_anew {
            let known = (after < begins_anew).then_some(std::mem::replace(&mut known, after));
            let point = life.story.point(after, known);
            history.database_mut().put(&point).unwrap();
        }
    }
    history.close().unwrap();
    let until = life.story.whole(140);
    let newest = life.story.whole(240);
    let project = life.story.project(newest);
    let whole = std::fs::read(life.folder.history(1)).unwrap();
    let pages = whole.len() / 4_096;
    assert!(pages > 10, "{pages}");
    let changes = [
        "DELETE FROM records WHERE id = 195",
        &format!("UPDATE packs SET last_id = 5 WHERE last_id > {until}"),
        &format!("UPDATE copies SET at_ms = 5 WHERE after_id = {begins_anew}"),
        &format!("UPDATE points SET at_ms = 5 WHERE after_id = {begins_anew}"),
    ];
    // The row says that it is an old one, and only the index knows better.
    let point = life.story.point(begins_anew, None);
    let number = number_of_copy(&whole, &point.copies[0]);
    // Without the first page nothing at all can be read.
    for n in 1..pages + changes.len() + 1 {
        let left = left_behind(life.folder.path());
        let folder = Folder::new(left.path());
        let mut bytes = whole.clone();
        let what = if n < pages {
            bytes[n * 4_096..][..4_096].fill(0);
            format!("without page {n}")
        } else if n == pages {
            bytes[number.clone()].copy_from_slice(&[0, 5]);
            "with a wrong number".to_owned()
        } else {
            changes[n - pages - 1].to_owned()
        };
        std::fs::write(folder.history(1), bytes).unwrap();
        if n > pages {
            let conn = rusqlite::Connection::open(folder.history(1)).unwrap();
            assert!(conn.execute(&what, []).unwrap() > 0, "{what}");
        }
        let what = format!("{what}, {drafts} drafts");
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
        let recalled = history.recall(None, 1).unwrap().unwrap();
        let named = || recalled.older.iter().chain(&recalled.missing);
        for (part, version) in project.versions() {
            let own = recalled.past.project();
            let is_there = own.version_of(part) == Some(version)
                && own.document(part) == project.document(part);
            // Edits behind the point may be lost, and that was told.
            let bad = recalled.bad;
            let is_told = named().any(|own| *own == part)
                || bad.is_some_and(|bad| findings.lost.holds(bad.id));
            assert!(is_there || is_told, "{what}: {part} is gone");
        }
    }
    assert!(outcomes.iter().all(|times| *times > 2), "{outcomes:?}");
}

#[test]
fn erasing_a_damaged_history_leaves_nothing_out() {
    erases_a_damaged_history(1);
}

#[test]
fn erasing_a_damaged_history_with_other_drafts_leaves_nothing_out() {
    erases_a_damaged_history(3);
}

/// A later point lists a draft as it was before, and its copy was lost in the part that is erased. That was told, and it
/// is no new damage in the new file.
#[test]
fn a_copy_that_was_lost_is_not_found_missing_again_after_erasing() {
    let mut story = Story::new(53, 2);
    for (draft, text) in [
        (1, "One"),
        (1, "Two"),
        (0, "Three"),
        (0, "Four"),
        (0, "Five"),
    ] {
        story.pastes(draft, text, false);
    }
    assert_eq!(story.len(), 5);
    let life = Life::new("lost-before", story);
    let mut history = life.begin();
    life.writes_all(&mut history);
    put_points(history.database_mut(), &life.story, &[2, 4]);
    history.close().unwrap();
    let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
    for change in [
        "DELETE FROM records WHERE id = 1",
        "DELETE FROM copies WHERE after_id = 2",
    ] {
        assert_eq!(conn.execute(change, []), Ok(1), "{change}");
    }
    drop(conn);
    let (mut history, _) = life.opens().0.repair().unwrap();
    let older = |history: &History| history.recall(None, 10).unwrap().unwrap().older;
    let draft = life.story.drafts[1];
    assert_eq!(older(&history), [draft]);
    erase(&mut history, 3, 1_000).unwrap();
    assert_eq!(check(&mut history), Ok(()));
    assert_eq!(older(&history), [draft]);
}

/// An edit is known to be lost, and that is no reason to refuse. Another one has gone since and nobody knows that yet. The
/// second copy may still have it, so it is repaired first.
#[test]
fn new_damage_behind_an_edit_that_is_known_to_be_lost_is_repaired_first() {
    let mut life = Life::new("behind-lost", Story::new(54, 1));
    life.story.goes_on(29);
    let mut history = life.begin();
    life.writes_all(&mut history);
    let mut lost = Numbers::default();
    lost.add(life.story.len() + 1, life.story.len() + 1);
    life.story.pastes(0, "Lost", false);
    history.database_mut().add_lost(&lost).unwrap();
    life.story.goes_on(40);
    life.writes_all(&mut history);
    history.second_copy(&calm()).unwrap();
    history.close().unwrap();
    let gone = lost.last().unwrap() + 15;
    let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
    let change = "DELETE FROM records WHERE id = ?1";
    assert_eq!(conn.execute(change, [gone as i64]), Ok(1));
    drop(conn);
    let (mut history, findings) = life.opens();
    assert_eq!(findings, Findings::default());
    let refused = erase(&mut history, gone + 5, 1_000);
    assert!(matches!(refused, Err(Fault::Damaged(_))), "{refused:?}");
    let (mut history, findings) = history.repair().unwrap();
    assert!(findings.lost.is_empty() && !history.database().lost().holds(gone));
    assert_eq!(erase(&mut history, gone + 5, 1_000), Ok(vec![]));
}

/// The disk has refused something, so everything began anew in another file, and what was before comes over from the old one a
/// little at a time. Nothing is damaged. Much is missing in the new file until then, so nothing can be erased, and afterwards
/// all that stays is there.
#[test]
fn nothing_is_erased_before_everything_has_come_over() {
    for (seed, drafts) in [(60, 1), (61, 3)] {
        let life = Life::new("coming-over", Story::new(seed, drafts).with(1, 150));
        let mut history = life.begin();
        life.writes_all(&mut history);
        put_points(history.database_mut(), &life.story, &[30, 60, 90, 120]);
        history.abandon();
        let mut history = life.begins_again(100).unwrap();
        let mut portions = 0;
        loop {
            let before = names(life.folder.path());
            let refused = erase(&mut history, 45, 20);
            assert!(matches!(refused, Err(Fault::Misuse(_))), "{refused:?}");
            assert_eq!(names(life.folder.path()), before);
            if history.take_over_some(20).unwrap().is_none() {
                break;
            }
            portions += 1;
            if history.database().takes_over().unwrap().is_none() {
                break;
            }
        }
        assert!(portions > 3, "{portions}");
        assert_eq!(erase(&mut history, 45, 20), Ok(vec![]));
        assert_eq!(check(&mut history), Ok(()));
        let first = life.story.end(45) + 1;
        let rows = history.database().all_rows().unwrap();
        let ids: Vec<u64> = rows.iter().map(|row| row.id).collect();
        assert_eq!(ids, (first..=life.story.len()).collect::<Vec<_>>());
        for after in [first - 1, 60, 90, 120, life.story.len()] {
            assert_script(history.database(), &life.story, after);
        }
    }
}

/// However many edits are lost, they are no work, and the others still come a few at a time.
#[test]
fn edits_that_are_lost_are_passed_over_at_once() {
    let life = Life::new("gap", Story::of(62, 1, 60));
    let story = &life.story;
    let (gap, behind) = (story.whole(20), story.whole(40));
    let mut history = life.begin();
    life.writes(&mut history, gap);
    let mut lost = Numbers::default();
    lost.add(gap + 1, behind);
    history.database_mut().add_lost(&lost).unwrap();
    for stored in &story.records[behind as usize..] {
        history.database_mut().append(stored).unwrap();
    }
    let point = story.point(behind, None);
    history.database_mut().put(&point).unwrap();
    let mut erasure = history.start_erasing(10, &[]).unwrap();
    let mut portions = 1;
    while history.erase_some(&mut erasure, 1).unwrap() {
        portions += 1;
    }
    let stay = gap - story.end(10) + story.len() - behind;
    assert_eq!(portions, stay);
    history.finish_erasing(erasure, &[]).unwrap();
    assert_eq!(history.database().all_rows().unwrap().len() as u64, stay);
    assert_eq!(check(&mut history), Ok(()));
    assert_script(history.database(), story, story.len());
}

/// A row has vanished without a sign, or one has come that belongs nowhere. The project opens all the same, so only the look
/// through the whole file would find it, and somebody erases before that. The new file must not have the same damage,
/// and the second copy, which goes with the old file, may be the only one that still has what is missing.
#[test]
fn what_nobody_has_looked_at_yet_is_repaired_before_the_old_files_go() {
    let mut story = Story::new(59, 2);
    story.goes_on(12);
    let until = story.len();
    story.pastes(0, "Lost", false);
    let mut lost = Numbers::default();
    lost.add(until + 1, story.len());
    story.pastes(1, "Only the copy at the next point has these words.", false);
    let begins_anew = story.len();
    story.pastes(1, "More", false);
    story.pastes(0, "And more", false);
    let newest = story.len();
    let life = Life::new("vanished", story);
    let mut history = life.begin();
    life.writes(&mut history, until);
    history.database_mut().add_lost(&lost).unwrap();
    for stored in &life.story.records[lost.last().unwrap() as usize..] {
        history.database_mut().append(stored).unwrap();
    }
    for (after, known) in [(begins_anew, None), (newest, Some(begins_anew))] {
        let point = life.story.point(after, known);
        history.database_mut().put(&point).unwrap();
    }
    history.second_copy(&calm()).unwrap();
    history.close().unwrap();
    let whole = left_behind(life.folder.path());
    let draft = life.story.drafts[1];
    let changes = [
        format!("DELETE FROM copies WHERE after_id = {begins_anew} AND part = '{draft}'"),
        format!("DELETE FROM points WHERE after_id = {newest}"),
        "INSERT INTO copies SELECT part, 9007199254740000, version, at_ms, data, crc FROM copies
         LIMIT 1"
            .to_owned(),
    ];
    // With portions as small as the gap, there is one in which nothing is left.
    let ways = [(false, 1_000), (false, 1), (true, 1)].into_iter();
    for (change, (packs, most)) in changes
        .iter()
        .flat_map(|c| ways.clone().map(move |w| (c, w)))
    {
        let left = left_behind(whole.path());
        let folder = Folder::new(left.path());
        let conn = rusqlite::Connection::open(folder.history(1)).unwrap();
        assert_eq!(conn.execute(change, []), Ok(1), "{change}");
        seal(&conn, "copies");
        drop(conn);
        let (mut history, findings) = History::open(&folder).unwrap().unwrap();
        assert_eq!(findings, Findings::default(), "{change}");
        assert!(check(&mut history).is_err(), "{change}");
        while packs && history.database_mut().pack_some(&[], 45).unwrap() {}
        // The app does the same: it repairs what is damaged, and then it is tried again.
        if let Err(fault) = erase(&mut history, until, most) {
            assert!(matches!(fault, Fault::Damaged(_)), "{change}: {fault:?}");
            assert!(folder.second_copy().exists(), "{change}");
            history = history.repair().unwrap().0;
            while packs && history.database_mut().pack_some(&[], 45).unwrap() {}
            assert_eq!(erase(&mut history, until, most), Ok(vec![]), "{change}");
        }
        assert_eq!(check(&mut history), Ok(()), "{change}");
        for after in [until, begins_anew, newest] {
            assert_script(history.database(), &life.story, after);
        }
        acknowledge(&mut history);
        history.close().unwrap();
        let (_, findings) = History::open(&folder).unwrap().unwrap();
        assert_eq!(findings, Findings::default(), "{change}");
    }
}

/// An edit says that so many records of it are still to come, and that is made up. A later point says what the project
/// was, so nothing else would notice it, and everything would be erased.
#[test]
fn an_edit_that_never_ends_does_not_take_the_others_with_it() {
    for names_parts in [false, true] {
        let life = Life::new("no-end", Story::of(55, 1, 200));
        let mut history = life.begin();
        life.writes_all(&mut history);
        put_points(history.database_mut(), &life.story, &[150]);
        history.close().unwrap();
        let conn = rusqlite::Connection::open(life.folder.history(1)).unwrap();
        let until = life.story.whole(100);
        let mut stored = life.story.records[until as usize - 1].clone();
        let mut edit = stored.to_row().unwrap().edit;
        if names_parts {
            stored.parts = vec![stored.record.part().unwrap()];
            stored.parts.extend((0..90).map(|_| PartId::random()));
            let mut record = ecrit_core::Record::clone(&stored.record);
            record.rest = 90;
            stored.record = Arc::new(record);
            edit = stored.to_row().unwrap().edit;
        }
        let change = "UPDATE records SET rest = 90, edit = ?2 WHERE id = ?1";
        assert_eq!(conn.execute(change, (until as i64, edit)), Ok(1));
        common::seal(&conn, "records");
        drop(conn);
        let (mut history, _) = life.opens();
        let refused = erase(&mut history, until, 1_000);
        assert!(matches!(refused, Err(Fault::Damaged(_))), "{refused:?}");
        // Afterwards only the edit itself is gone. If it could be one, it stays, and only what is after a later point can
        // still be told from what is before.
        let (mut history, _) = history.repair().unwrap();
        let until = if names_parts {
            assert!(history.database().lost().is_empty());
            assert!(erase(&mut history, until, 1_000).is_err());
            life.story.whole(150)
        } else {
            assert_eq!(history.database().lost().runs(), [(until, until)]);
            until
        };
        assert_eq!(erase(&mut history, until, 1_000), Ok(vec![]));
        let rows = history.database().all_rows().unwrap();
        assert_eq!(rows.len() as u64, life.story.len() - until);
    }
}

/// The writer goes on writing while it is erased, and goes on with the session afterwards.
#[test]
fn edits_arrive_while_older_ones_are_erased() {
    let (mut words, mut history) = words(23);
    let until = words.life.story.whole(words.life.story.len() - 40);
    let mut erasure = history.start_erasing(until, &[]).unwrap();
    let sitting = words.life.sitting();
    // Nothing is known of the other one yet.
    let sessions = [sitting.session, SessionId::from_u128(1)];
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
    let erased = history.finish_erasing(erasure, &sessions).unwrap();
    assert!(erased.left.is_empty());
    assert_eq!(history.database().sessions().unwrap(), [sitting]);
    assert!(history.database_mut().finish_file(id).unwrap());

    // The session forgets the same, and what it does from then on fits.
    let versions = words.life.story.project(until).versions();
    assert_eq!(erased.versions, versions);
    words.life.story.goes_on(30);
    words.life.writes_all(&mut history);
    let gone = words.gone(until);
    assert_eq!(found(words.life.folder.path(), &gone), BTreeSet::new());
    let story = &words.life.story;
    story.assert_undone_to(&undo_all(&history), until);
    story.assert_undone_to(&story.forgotten(until), until);
    assert_script(history.database(), story, story.len());
}

/// Packing goes on meanwhile, also over the place where the erasing stands.
#[test]
fn edits_are_packed_while_older_ones_are_erased() {
    let life = Life::new("packed", Story::new(27, 2).with(1, 120));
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
    let first = life.story.end(10) + 1;
    assert_eq!(ids, (first..=life.story.len()).collect::<Vec<_>>());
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

/// A project without one of its drafts.
fn without(project: &Project, draft: PartId) -> Project {
    let documents = project.documents().filter(|own| own.part() != draft);
    let documents = documents.cloned().collect();
    let (part, version, fields) = (project.part(), project.version(), project.fields());
    Project::restore(part, version, fields.clone(), documents).unwrap()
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
        assert_eq!(erased.versions.contains_key(&other), until < newest);
        let stays = [(other, Stays::IsNeeded)].into_iter();
        let stays = stays.filter(|_| until < newest).collect();
        assert_eq!(erased.stay, stays);
        if until < newest {
            assert_erased(&words, left.path(), &mut history, until);
            continue;
        }
        let expected = without(story.project(newest), other);
        assert_eq!(erased.versions, expected.versions());
        assert!(!history.drafts().unwrap().contains(&other));
        let (past, bad) = read(history.database(), newest);
        assert_eq!(bad, None);
        assert_is(past.project(), &expected, "without it");
        assert_eq!(found(left.path(), &words.newest[1..]), BTreeSet::new());
        assert_eq!(check(&mut history), Ok(()));
    }
}

/// The history has begun anew since, or the draft was changed before the last point, so there is a full copy of it from
/// after the line. And a file of it was found with a script of its own.
#[test]
fn a_draft_that_is_left_out_does_not_stay_in_a_later_copy() {
    for begins_anew in [true, false] {
        let mut words = words(26).0;
        let (keep, other) = (0, words.life.story.drafts[1]);
        for n in 0..3 {
            words.life.story.pastes(1, &format!("Word{n}y "), false);
        }
        let until = words.life.story.len();
        let mut history = words.life.opens().0;
        words.life.writes_all(&mut history);
        for n in 0..5 {
            words.life.story.pastes(keep, &format!("later {n} "), false);
        }
        words.life.writes_all(&mut history);
        let newest = words.life.story.len();
        let known = words.points.last().copied();
        let point = words
            .life
            .story
            .point(newest, known.filter(|_| !begins_anew));
        assert!(point.copies.iter().any(|copy| copy.part == other));
        history.database_mut().put(&point).unwrap();
        words.adds_files(&mut history, 1, 9, 0);
        let script = words.life.story.script(1, newest).paragraphs();
        let mut gone: Vec<String> = script.iter().map(|para| para.text.clone()).collect();
        gone.retain(|text| text.contains("Word"));
        gone.extend(["Foreign9x0x".to_owned(), "Title9x0x".to_owned()]);
        assert!(gone.len() > 2, "there is nothing to look for");
        let there = found(words.life.folder.path(), &gone);
        let is_there = |word: &String| there.iter().any(|(_, found)| found == word);
        assert!(gone.iter().all(is_there));
        let erasure = history.start_erasing(until, &[other]).unwrap();
        let erased = history.finish_erasing(erasure, &[]).unwrap();
        assert!(!erased.versions.contains_key(&other));
        let left = found(words.life.folder.path(), &gone);
        assert_eq!(left, BTreeSet::new());
        let expected = without(words.life.story.project(newest), other);
        let recalled = history.recall(None, 1).unwrap().unwrap();
        assert!(!recalled.is_older() && !recalled.is_damaged);
        assert_is(recalled.past.project(), &expected, "without it");
        assert_eq!(check(&mut history), Ok(()));
    }
}

/// Later edits can name a draft without changing it, and a point says that it was open. Then it has to stay.
#[test]
fn a_draft_that_is_needed_later_is_not_left_out() {
    let mut life = Life::new("needed", Story::new(29, 3).with(1, 60));
    let until = life.story.len();
    let [_, second, third] = life.story.drafts[..] else {
        panic!("there are three");
    };
    // The one that is open has no part in it.
    life.story.opens(0);
    let own = life.story.project(until).document(second).unwrap();
    let paras = own.paragraphs().iter().map(|para| Paragraph::clone(para));
    let copy = Document::new(PartId::random(), paras.collect());
    life.story.runs(vec![add_part(&copy, Some(second))]);
    let newest = life.story.len();
    let mut history = life.begin();
    life.writes_all(&mut history);
    let story = &life.story;
    let known = story.project(0).versions();
    let point = Point::of(story.project(newest), third, newest, 0, Some(&known)).unwrap();
    history.database_mut().put(&point).unwrap();
    let folder = history.abandon();
    for forget in [second, third] {
        let left = left_behind(folder.path());
        let (mut history, _) = History::open(&Folder::new(left.path())).unwrap().unwrap();
        let erasure = history.start_erasing(until, &[forget]).unwrap();
        let erased = history.finish_erasing(erasure, &[]).unwrap();
        assert_eq!(erased.versions, story.project(until).versions());
        assert_eq!(erased.stay, [(forget, Stays::IsNeeded)].into());
        assert_script(history.database(), story, newest);
        assert_eq!(check(&mut history), Ok(()));
    }
    // Nobody could open a project without any draft.
    let (mut history, _) = History::open(&folder).unwrap().unwrap();
    let all = common::drafts_of(story.project(newest));
    let erasure = history.start_erasing(newest, &all).unwrap();
    let erased = history.finish_erasing(erasure, &[]).unwrap();
    let left: Vec<PartId> = all
        .into_iter()
        .filter(|part| erased.versions.contains_key(part))
        .collect();
    assert_eq!(
        (history.drafts().unwrap(), left),
        (vec![third], vec![third])
    );
    assert_eq!(erased.stay, [(third, Stays::IsLast)].into());
    assert_eq!(check(&mut history), Ok(()));
}

/// If one of the drafts is needed later, there is a draft in any case, and the one that was open can go.
#[test]
fn the_open_draft_goes_if_another_one_stays() {
    let mut story = Story::new(30, 2);
    story.pastes(1, "before ", false);
    story.pastes(0, "open ", false);
    let until = story.len();
    story.pastes(1, "after ", false);
    let life = Life::new("open-goes", story);
    let mut history = life.begin();
    life.writes_all(&mut history);
    let [open, other] = life.story.drafts[..] else {
        panic!("there are two");
    };
    assert_eq!(life.story.open(until), open);
    let erasure = history.start_erasing(until, &[open, other]).unwrap();
    let erased = history.finish_erasing(erasure, &[]).unwrap();
    assert_eq!(erased.stay, [(other, Stays::IsNeeded)].into());
    assert_eq!(history.drafts().unwrap(), [other]);
    let (past, bad) = read(history.database(), life.story.len());
    assert_eq!(bad, None);
    let expected = without(life.story.project(life.story.len()), open);
    assert_is(past.project(), &expected, "without the open one");
    assert_eq!(check(&mut history), Ok(()));
}

/// Undo may take back in the later part what was written in the earlier one, wherever the line is drawn.
#[test]
fn undo_across_the_line_stays_readable() {
    for (seed, drafts) in [(40, 1), (41, 2)] {
        let mut story = Story::new(seed, drafts);
        for n in 0..12 {
            story.pastes(n % drafts, &format!("word {n} "), false);
        }
        story.goes_on(40);
        undo_stays_readable(Life::new("across", story));
    }
}

fn undo_stays_readable(life: Life) {
    let mut history = life.begin();
    life.writes_all(&mut history);
    let folder = history.abandon();
    for until in 0..=life.story.len() {
        let left = left_behind(folder.path());
        let (mut history, _) = History::open(&Folder::new(left.path())).unwrap().unwrap();
        assert_eq!(erase(&mut history, until, 1_000), Ok(vec![]));
        let until = life.story.end(until);
        for after in [until].into_iter().chain(life.story.edits_from(until + 1)) {
            assert_script(history.database(), &life.story, after);
        }
        // The session as it was goes on in the same way when it forgets the same.
        let recalled = history.recall(None, 10).unwrap().unwrap();
        assert_eq!(recalled.bad, None);
        let mut session = Session::resume(recalled.past);
        undo_known(&mut session);
        life.story.assert_undone_to(&session, until);
        life.story
            .assert_undone_to(&life.story.forgotten(until), until);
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
    let (from, to) = words.life.story.records[newest as usize - 6].edit();
    let spoil = format!("UPDATE records SET seq = 999 WHERE id = {from}");
    conn.execute_batch(&spoil).unwrap();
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
    assert_eq!(findings.lost.runs(), [(from, to)]);
    // The gap stays known, and the script from before it is the last that there is.
    assert_eq!(erase(&mut history, 20, 50), Ok(vec![]));
    assert_eq!(history.database().lost().runs(), [(from, to)]);
    assert_eq!(check(&mut history), Ok(()));
    assert_script(history.database(), &words.life.story, from - 1);
    assert_eq!(erase(&mut history, newest, 50), Ok(vec![]));
    assert!(history.database().lost().is_empty());
    assert_eq!(check(&mut history), Ok(()));
    let gone = words.gone(newest);
    let allowed: Vec<String> = words.gone(from - 1);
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
