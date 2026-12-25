// SPDX-License-Identifier: GPL-3.0-or-later
//! Helpers shared by the tests of the store. The random writer comes from the tests of the core.
#![allow(dead_code)]

#[path = "../../../ecrit-core/tests/common/mod.rs"]
pub mod core;
pub mod desk;
pub mod search;

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Instant;

use ecrit_core::fountain::Frame;
use ecrit_core::{Document, DraftId, Origin, Past, Session, SessionId};
use ecrit_store::history::Fault;
use ecrit_store::history::database::{Database, Made};
use ecrit_store::history::folder::{Folder, Reach};
use ecrit_store::history::format::{Stored, pack_frame};
use ecrit_store::history::open::{Beginning, Findings, History};
use ecrit_store::history::rows::{Copy, FileState, KnownFile, Sitting};
use ecrit_store::history::stretch::BadEdit;

use self::core::{Mirror, Random, Writer, small_script};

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

    /// Somebody else goes on with a copy of it.
    pub fn copied(&self, seed: u64) -> Self {
        let writers = self.writers.iter().map(|writer| Writer {
            session: Session::new(small_script()),
            now: writer.now,
            selection: writer.selection,
            mirror: Mirror(writer.mirror.0.clone()),
        });
        let mut copied = Self {
            records: self.records.clone(),
            drafts: self.drafts.clone(),
            scripts: self.scripts.clone(),
            writers: writers.collect(),
            random: Random(seed),
        };
        copied.reopen();
        copied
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
            self.keep(draft, before);
        }
    }

    /// Takes in what was written in a draft. Erasing and typing in one go makes two edits.
    fn keep(&mut self, draft: usize, before: usize) {
        for record in &self.writers[draft].session.records()[before..] {
            let made = &mut self.scripts[draft];
            let mut script = made[made.len() - 1].1.clone();
            script.apply_all(&record.commands).unwrap();
            let id = self.records.len() as u64 + 1;
            made.push((id, script));
            self.records.push(Stored {
                id,
                at_ms: 1_000 * id as i64,
                record: Arc::clone(record),
            });
        }
    }

    /// Someone pastes something, and may take it back at once.
    pub fn pastes(&mut self, draft: usize, text: &str, and_undoes: bool) {
        let writer = &mut self.writers[draft];
        let before = writer.session.records().len();
        writer.put(text, Origin::Paste).unwrap();
        if and_undoes {
            writer.undo().unwrap();
        }
        self.keep(draft, before);
    }

    /// The project is closed and opened again.
    pub fn reopen(&mut self) {
        for (draft, writer) in self.writers.iter_mut().enumerate() {
            let id = self.drafts[draft];
            let own = self.records.iter().map(|stored| &*stored.record);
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

/// A copy of a folder as it lies there, which is what an app leaves that is killed at this moment.
pub fn left_behind(folder: &Path) -> Scratch {
    left_behind_of(folder, |_| true)
}

/// Only of the files with some names. A keeper may be at work in the folder, and files that were copied before
/// and after it has changed something would show a state that never was. So everything is read once more, and
/// if anything is different by then, or gone, it is begun again.
pub fn left_behind_of(folder: &Path, is_one: impl Fn(&str) -> bool) -> Scratch {
    let start = Instant::now();
    loop {
        let files = contents_of(folder, &is_one);
        if files.is_ok() && files == contents_of(folder, &is_one) {
            let copy = Scratch::new("left-behind");
            for (name, bytes) in files.into_iter().flatten() {
                std::fs::write(copy.path().join(name), bytes).unwrap();
            }
            return copy;
        }
        let fault = files.err();
        assert!(start.elapsed() < desk::LONG, "it never rests: {fault:?}");
    }
}

/// The fault is that of a file that has gone since its name was read, or that nobody may read just now.
fn contents_of(
    folder: &Path,
    is_one: impl Fn(&str) -> bool,
) -> Result<BTreeMap<String, Vec<u8>>, ErrorKind> {
    let names = names(folder).into_iter().filter(|name| is_one(name));
    let read = |name: String| Ok((name.clone(), std::fs::read(folder.join(name))?));
    let files: std::io::Result<_> = names.map(read).collect();
    files.map_err(|error| error.kind())
}

pub fn names(folder: &Path) -> Vec<String> {
    let names = std::fs::read_dir(folder).unwrap();
    let mut names: Vec<String> = names
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// A session that no edit is of.
pub const NOBODY: SessionId = SessionId::from_u128(0);

/// A history of a story, written as the app writes it.
pub struct Life {
    pub scratch: Scratch,
    pub folder: Folder,
    pub story: Story,
}

impl Life {
    pub fn new(name: &str, story: Story) -> Self {
        let scratch = Scratch::new(name);
        // One that has to be made first.
        let folder = Folder::new(&scratch.path().join("projects/salt"));
        Self {
            scratch,
            folder,
            story,
        }
    }

    pub fn begin(&self) -> History {
        let scripts: Vec<Copy> = (0..self.story.drafts.len())
            .map(|draft| self.story.copy(draft, 0, true))
            .collect();
        let beginning = Beginning {
            project: "cafe",
            scripts: &scripts,
            ..Beginning::default()
        };
        History::begin(&self.folder, &beginning).unwrap()
    }

    /// The session of a draft, which is open.
    pub fn sitting(&self, draft: usize) -> Sitting {
        Sitting {
            session: *self.story.open_sessions().get(draft).unwrap_or(&NOBODY),
            app: "0.1.0".to_owned(),
            opened_ms: 1,
            closed_ms: None,
        }
    }

    /// Writes the edits that are not there yet, up to one of them.
    pub fn writes(&self, history: &mut History, to: u64) {
        let database = history.database_mut();
        for stored in &self.story.records {
            if stored.id > database.newest() && stored.id <= to {
                database.append(stored).unwrap();
            }
        }
    }

    pub fn writes_all(&self, history: &mut History) {
        self.writes(history, self.story.len());
    }

    pub fn opens(&self) -> (History, Findings) {
        History::open(&self.folder).unwrap().unwrap()
    }

    /// Begins a new file from what is in memory: the scripts, and the edits from one on.
    pub fn begins_again(&self, waiting_from: u64) -> Result<History, Fault> {
        let last = self.story.len();
        let scripts: Vec<Copy> = (0..self.story.drafts.len())
            .map(|draft| self.story.copy(draft, last, true))
            .collect();
        let beginning = Beginning {
            project: "cafe",
            scripts: &scripts,
            waiting: &self.story.records[waiting_from as usize - 1..],
            sittings: &[self.sitting(1)],
            reach: Reach {
                edit: last,
                file: 0,
            },
            ..Beginning::default()
        };
        History::begin_again(&self.folder, &beginning)
    }
}

/// Everything that was found has been shown to the writer.
pub fn acknowledge(history: &mut History) {
    let nothing = Findings::default();
    history.database_mut().set_found(&nothing).unwrap();
}

/// Writes down that everything so far is flushed, as the thread does that flushes.
pub fn flush(history: &History) {
    let reach = history.database().reach();
    let mut flusher = history.flusher().unwrap();
    flusher.flush().unwrap();
    flusher.remember(reach).unwrap();
}

/// Looks through all of a file.
pub fn check(history: &mut History) -> Result<(), Fault> {
    let database = history.database_mut();
    let mut check = database.start_check();
    while database.check_some(&mut check, 10_000)? {}
    database.check_structure(&calm())
}

/// Nothing is in a hurry.
pub fn calm() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

/// Undoes everything in a session, as far as it goes, reading older parts as they are wanted.
pub fn undo_all(history: &History, draft: DraftId) -> Session {
    let recalled = history.recall(draft, 10).unwrap().unwrap();
    let mut start = recalled.start;
    let mut session = Session::resume(recalled.past);
    loop {
        while session.wants_older() {
            let Some(mut older) = history.database().older(draft, start).unwrap() else {
                session.give_up_older();
                break;
            };
            while history.database().fetch(&mut older, 50).unwrap() {}
            start = older.copy_after();
            if session.add_older(older.read().unwrap().0).is_err() {
                session.give_up_older();
            }
        }
        if session.undo(0).is_err() {
            return session;
        }
    }
}

/// The columns of a row of a later format, with a checksum that is right.
pub fn write_later_row(path: &Path, id: u64, draft: Option<DraftId>, base: u64) {
    let draft = draft.map(|draft| draft.to_string());
    let session = SessionId::from_u128(5).to_string();
    let edit = r#"{"whatever":["comes",{"later":1}]}"#;
    let columns = [
        &id.to_string(),
        "2",
        &session,
        "0",
        "7",
        draft.as_deref().unwrap_or_default(),
        &base.to_string(),
        "dream",
        "",
        "",
        edit,
    ];
    let crc = ecrit_store::history::format::checksum(&columns.map(str::as_bytes));
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute(
        "INSERT INTO records VALUES(?1, 2, ?2, 0, 7, ?3, ?4, 'dream', NULL, NULL, ?5, ?6)",
        rusqlite::params![id as i64, session, draft, base as i64, edit, crc],
    )
    .unwrap();
}
