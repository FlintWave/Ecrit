// SPDX-License-Identifier: GPL-3.0-or-later
//! Helpers shared by the tests of the store. The random writer comes from the tests of the core.
#![allow(dead_code)]

#[path = "../../../ecrit-core/tests/common/mod.rs"]
pub mod core;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use ecrit_core::fountain::Frame;
use ecrit_core::{Document, DraftId, Past, Record, Session, SessionId};
use ecrit_store::history::database::{Database, Made};
use ecrit_store::history::format::{Stored, pack_frame};
use ecrit_store::history::rows::{Copy, FileState, KnownFile};
use ecrit_store::history::stretch::BadEdit;

use self::core::{Random, Writer, small_script};

/// A folder of its own for one test, which is gone afterwards.
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let base = std::env::var_os("ECRIT_TEST_DISK").map(PathBuf::from);
        let base = base.unwrap_or_else(std::env::temp_dir);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = base.join(format!("ecrit-{name}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// How many times more than usual, for long series by hand.
pub fn times() -> u64 {
    let times = std::env::var("ECRIT_TIMES").ok();
    times.and_then(|times| times.parse().ok()).unwrap_or(1)
}

/// Edits of several sessions and drafts, and every script on the way.
pub struct Story {
    pub records: Vec<Stored>,
    pub drafts: Vec<DraftId>,
    /// The scripts of each draft, each with the number of the edit that made it.
    scripts: Vec<Vec<(u64, Document)>>,
    writers: Vec<Writer>,
    random: Random,
}

impl Story {
    /// Scripts in which nothing has happened yet.
    pub fn new(seed: u64, drafts: usize) -> Self {
        let writers: Vec<Writer> = (0..drafts).map(|_| Writer::new(small_script())).collect();
        let start = |writer: &Writer| (0, writer.session.document().clone());
        Self {
            records: vec![],
            drafts: writers.iter().map(|w| w.session.draft()).collect(),
            scripts: writers.iter().map(|w| vec![start(w)]).collect(),
            writers,
            random: Random(seed),
        }
    }

    /// A story of one draft with so many sessions of so many edits.
    pub fn of(seed: u64, sessions: usize, edits: usize) -> Self {
        let mut story = Self::new(seed, 1);
        for _ in 0..sessions {
            story.reopen();
            story.goes_on(edits);
        }
        story
    }

    /// Someone writes in the drafts, going from one to the other.
    pub fn goes_on(&mut self, edits: usize) {
        let mut draft = 0;
        let wanted = self.records.len() + edits;
        while self.records.len() < wanted {
            if self.random.one_in(6) {
                draft = self.random.below(self.drafts.len());
            }
            let writer = &mut self.writers[draft];
            let before = writer.session.records().len();
            let _ = match self.random.below(8) {
                0 => writer.undo(),
                1 => writer.redo(),
                _ => writer.anything(&mut self.random),
            };
            // Erasing and typing in one go makes two edits.
            for record in &writer.session.records()[before..] {
                let made = &mut self.scripts[draft];
                let mut script = made[made.len() - 1].1.clone();
                script.apply_all(&record.commands).unwrap();
                let id = self.records.len() as u64 + 1;
                made.push((id, script));
                self.records.push(Stored {
                    id,
                    at_ms: 1_000 * id as i64,
                    record: Record::clone(record),
                });
            }
        }
    }

    /// The project is closed and opened again.
    pub fn reopen(&mut self) {
        for (draft, writer) in self.writers.iter_mut().enumerate() {
            let id = self.drafts[draft];
            let own = self.records.iter().map(|stored| &stored.record);
            let own = own.filter(|record| record.commands[0].draft() == id);
            let past = Past::read(self.scripts[draft][0].1.clone(), true, own.cloned()).unwrap();
            writer.session = Session::resume(past);
        }
    }

    pub fn len(&self) -> u64 {
        self.records.len() as u64
    }

    pub fn session(&self, draft: usize) -> &Session {
        &self.writers[draft].session
    }

    pub fn open_sessions(&self) -> Vec<SessionId> {
        self.writers.iter().map(|w| w.session.id()).collect()
    }

    /// A draft as it was after an edit.
    pub fn script(&self, draft: usize, after: u64) -> &Document {
        let scripts = &self.scripts[draft];
        &scripts[scripts.partition_point(|(id, _)| *id <= after) - 1].1
    }

    /// The numbers of the edits of a draft.
    pub fn edits_of(&self, draft: usize) -> Vec<u64> {
        self.scripts[draft][1..].iter().map(|(id, _)| *id).collect()
    }

    pub fn copy(&self, draft: usize, after: u64, starts: bool) -> Copy {
        Copy::of(self.script(draft, after), after, 0, starts).unwrap()
    }
}

/// A history file with all of a story in rows, and one full copy of each draft from before it.
pub fn filled(folder: &Scratch, story: &Story) -> Database {
    let path = folder.path().join("history-1.db");
    let mut database = Database::create(&path, 1, "", Made::New, None).unwrap();
    database
        .at_once(|database| {
            for draft in 0..story.drafts.len() {
                database.put(&story.copy(draft, 0, true))?;
            }
            story.records.iter().try_for_each(|s| database.append(s))
        })
        .unwrap();
    database
}

/// Reads a draft back as it was after an edit.
pub fn read(database: &Database, draft: DraftId, to: u64) -> (Past, Option<BadEdit>) {
    let mut stretch = database.stretch(draft, to).unwrap().unwrap();
    while database.fetch(&mut stretch, 37).unwrap() {}
    stretch.read().unwrap()
}

/// Checks that every edit is there, and the script after some of them.
#[track_caller]
pub fn assert_holds(database: &Database, story: &Story) {
    let rows = database.all_rows().unwrap();
    assert_eq!(rows.len(), story.records.len());
    for (row, stored) in rows.iter().zip(&story.records) {
        assert_eq!(row, &stored.to_row().unwrap());
    }
    for after in (0..=story.len()).step_by(29).chain([story.len()]) {
        assert_script(database, story, after);
    }
}

#[track_caller]
pub fn assert_script(database: &Database, story: &Story, after: u64) {
    for (n, draft) in story.drafts.iter().enumerate() {
        let (past, bad) = read(database, *draft, after);
        assert_eq!(bad, None);
        assert_eq!(past.document(), story.script(n, after), "after {after}");
        assert_eq!(past.document().version(), story.script(n, after).version());
    }
}

pub fn frame(title: &str) -> Frame {
    Frame {
        top: format!("Title: {title}\n\n"),
        end: "\n".to_owned(),
        line_ending: "\n",
    }
}

/// A file with a hash that is easy to recognize.
pub fn known(draft: DraftId, hash: u8, state: FileState, after: u64, title: &str) -> KnownFile {
    KnownFile {
        draft: Some(draft),
        sha256: [hash; 32],
        size: 10 + u64::from(hash),
        at_ms: i64::from(hash),
        state,
        after,
        saves: "{}".to_owned(),
        script: None,
        frame: Some(pack_frame(&frame(title)).unwrap()),
    }
}
