// SPDX-License-Identifier: GPL-3.0-or-later
//! Helpers shared by the tests of the store. The random writer comes from the tests of the core.
#![allow(dead_code)]

#[path = "../../../ecrit-core/tests/common/mod.rs"]
pub mod core;
pub mod desk;
pub mod search;

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Instant;

use ecrit_core::fountain::Frame;
use ecrit_core::{
    Command, Document, DocumentKind, Fields, Origin, PartId, Past, Project, Record, Refusal,
    Session, SessionId, Spot,
};
use ecrit_store::history::Fault;
use ecrit_store::history::database::{Database, Made};
use ecrit_store::history::folder::{Folder, Reach};
use ecrit_store::history::format::{Stored, pack_frame};
use ecrit_store::history::open::{Beginning, Findings, History};
use ecrit_store::history::point::Point;
use ecrit_store::history::rows::{Copy, FileState, KnownFile, Sitting};
use ecrit_store::history::stretch::BadEdit;

use self::core::{Mirror, Op, PROJECT, Random, Writer, add_part, fields, para, small_script};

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

/// Fills a disk up to so many bytes.
pub fn fill(path: &Path, leave: usize) {
    use std::io::Write;
    let mut file = std::fs::File::create(path).unwrap();
    for size in [4_096, 512, 1] {
        while file.write_all(&vec![7; size]).is_ok() {}
    }
    let size = file.metadata().unwrap().len();
    file.set_len(size.saturating_sub(leave as u64)).unwrap();
}

/// How many times more than usual, for long series by hand.
pub fn times() -> u64 {
    let times = std::env::var("ECRIT_TIMES").ok();
    times.and_then(|times| times.parse().ok()).unwrap_or(1)
}

/// A project of so many drafts and a plan, with fields of its own. The same number leads to the same IDs, because
/// what is done to it depends on their order.
pub fn film(seed: u64, drafts: usize) -> Project {
    let mut random = Random(!seed);
    let mut id = || PartId::from_u128(u128::from(random.next()) << 64 | u128::from(random.next()));
    let mut film = Project::new(PROJECT, fields(&[(":name", "Film"), ("Genre", "Drama")]));
    for n in 0..drafts {
        let title = format!("Draft {n}");
        let draft = Document::new(id(), small_script());
        let draft = draft.with_fields(fields(&[("Title", &title)]));
        film.apply(&add_part(&draft, None)).unwrap();
    }
    let plan = para(1, ecrit_core::ParaKind::Action, "Someone is on the island.");
    let plan = Document::new_plan(id(), vec![plan]);
    film.apply(&add_part(&plan, None)).unwrap();
    film
}

/// The drafts of a project, in the order of their IDs.
pub fn drafts_of(project: &Project) -> Vec<PartId> {
    let drafts = project
        .documents()
        .filter(|own| own.kind() == DocumentKind::Draft);
    drafts.map(Document::part).collect()
}

/// Does one random thing that writers do, which may be refused. If there is more than one draft they go from one
/// to the other, and change other parts too, several of them at once.
pub fn does_something(writer: &mut Writer, random: &mut Random) {
    if drafts_of(writer.session.project()).len() < 2 {
        let _ = match random.below(8) {
            0 => writer.undo(),
            1 => writer.redo(),
            _ => writer.anything(random),
        };
        return;
    }
    if random.one_in(6) {
        let drafts = drafts_of(writer.session.project());
        opens(writer, *random.pick(&drafts));
    }
    match random.below(16) {
        0 | 1 => drop(writer.session.undo(writer.now)),
        2 | 3 => drop(writer.session.redo(writer.now)),
        4 | 5 => changes_parts(writer, random),
        _ => drop(writer.anything(random)),
    }
    looks_again(writer);
}

/// Opens a draft and goes to the end of it.
pub fn opens(writer: &mut Writer, draft: PartId) {
    writer.session.open_draft(draft).unwrap();
    looks_again(writer);
}

/// Something has happened that the writer did not follow. The cursor stays where it is, if there is such a place.
pub fn looks_again(writer: &mut Writer) {
    let document = writer.session.document();
    writer.mirror = Mirror::of(document);
    if writer.session.project().check(writer.spot()).is_err() {
        writer.selection = end_of(document).selection;
    }
}

fn end_of(document: &Document) -> Spot {
    let last = &document.paragraphs()[document.paragraphs().len() - 1];
    let end = self::core::place(last.id.as_u128(), last.text.chars().count());
    ecrit_core::Selection::cursor(end).within(document.part())
}

/// Up to four commands for parts of a project as one edit. They may change one draft and everything that is none,
/// or be any number of those that are no step.
fn changes_parts(writer: &mut Writer, random: &mut Random) {
    let is_no_step = |command: &Command| match command {
        Command::AddPart { .. } => true,
        Command::SetField { name, .. } => name.starts_with(':'),
        _ => false,
    };
    let project = writer.session.project();
    let drafts = drafts_of(project);
    let (mut after, mut commands) = (project.clone(), Vec::<Command>::new());
    let wanted = 1 + random.below(4);
    for _ in 0..40 {
        let command = Op::random(random).project_command(&after);
        let fits = commands.iter().all(|own| {
            let is_other = own.part() != command.part();
            let are_drafts = drafts.contains(&own.part()) && drafts.contains(&command.part());
            let is_none = is_no_step(own);
            is_none == is_no_step(&command) && (is_none || !(is_other && are_drafts))
        });
        if fits && after.apply(&command).is_ok() {
            commands.push(command);
        }
        if commands.len() == wanted {
            break;
        }
    }
    let spot = |project: &Project, random: &mut Random| {
        let documents: Vec<&Document> = project.documents().collect();
        end_of(random.pick::<&Document>(&documents))
    };
    let (before, after) = (spot(project, random), spot(&after, random));
    let origin = *random.pick(&[Origin::Menu, Origin::Paste, Origin::Drop]);
    writer.now += 1;
    let now = writer.now;
    writer
        .session
        .run(commands, origin, now, before, after)
        .unwrap();
}

/// What is left when everything is undone: the parts as they began, also those that were added later.
pub fn before_all<'a>(first: &Project, records: impl Iterator<Item = &'a Command>) -> Project {
    let mut project = first.clone();
    for command in records.filter(|own| matches!(own, Command::AddPart { .. })) {
        project.apply(command).unwrap();
    }
    project
}

/// All that undo can change in a project. It leaves Écrit's own fields alone.
pub fn without_own(project: &Project) -> Vec<(PartId, Mirror)> {
    let documents = project.documents().map(Document::part);
    let parts = documents.chain([project.part()]);
    parts
        .map(|part| (part, part_without_own(project, part)))
        .collect()
}

fn part_without_own(project: &Project, part: PartId) -> Mirror {
    if let Some(own) = project.document(part) {
        return Mirror::without_own(own);
    }
    let own = project.fields().as_slice().iter();
    let own = own.filter(|field| !field.is_own()).cloned().collect();
    Mirror(vec![], own)
}

/// Edits of several sessions in one project, and the project after each of them.
pub struct Story {
    pub records: Vec<Stored>,
    /// Those that it began with. More may have been added.
    pub drafts: Vec<PartId>,
    states: Vec<State>,
    writer: Writer,
    random: Random,
}

/// The project after an edit.
#[derive(Clone)]
struct State {
    /// The number of its last record.
    after: u64,
    project: Project,
    open: PartId,
}

impl Story {
    /// A project in which nothing has happened yet. With one draft there is nothing else in it. With several there are
    /// a plan and fields, and some edits change more than one part.
    pub fn new(seed: u64, drafts: usize) -> Self {
        let project = match drafts {
            1 => Session::new(small_script()).project().clone(),
            _ => film(seed, drafts),
        };
        Self::of_project(seed, project)
    }

    pub fn of_project(seed: u64, project: Project) -> Self {
        let drafts = drafts_of(&project);
        let session = Session::of_project(project.clone(), drafts[0]).unwrap();
        let first = State {
            after: 0,
            project,
            open: drafts[0],
        };
        Self {
            records: vec![],
            drafts,
            states: vec![first],
            writer: Writer::of(session),
            random: Random(seed),
        }
    }

    /// A story of one draft with so many sessions of so many edits.
    pub fn of(seed: u64, sessions: usize, edits: usize) -> Self {
        Self::new(seed, 1).with(sessions, edits)
    }

    /// Goes on with so many sessions of so many edits.
    pub fn with(mut self, sessions: usize, edits: usize) -> Self {
        for _ in 0..sessions {
            self.reopen();
            self.goes_on(edits);
        }
        self
    }

    /// Somebody else goes on with a copy of it.
    pub fn copied(&self, seed: u64) -> Self {
        let mut copied = Self {
            records: self.records.clone(),
            drafts: self.drafts.clone(),
            states: self.states.clone(),
            writer: Writer {
                session: Session::new(small_script()),
                now: self.writer.now,
                selection: self.writer.selection,
                mirror: self.writer.mirror.clone(),
            },
            random: Random(seed),
        };
        copied.reopen();
        copied
    }

    /// Someone writes in the project until there are so many more records, or a few more than that.
    pub fn goes_on(&mut self, edits: usize) {
        let wanted = self.records.len() + edits;
        while self.records.len() < wanted {
            let before = self.writer.session.records().len();
            does_something(&mut self.writer, &mut self.random);
            self.keep(before);
        }
    }

    /// Takes in what was written. Erasing and typing in one go makes two edits.
    fn keep(&mut self, before: usize) {
        let new = &self.writer.session.records()[before..];
        for edit in new.split_inclusive(|record| record.rest == 0) {
            let last = &self.states[self.states.len() - 1];
            let mut project = last.project.clone();
            let commands = edit.iter().flat_map(|record| &record.commands);
            let commands: Vec<Command> = commands.cloned().collect();
            project.apply_all(&commands).unwrap();
            let first = last.after + 1;
            let stored = Stored::of_edit(first, 1_000 * first as i64, edit);
            self.states.push(State {
                after: last.after + stored.len() as u64,
                project,
                open: edit[0].open,
            });
            self.records.extend(stored);
        }
    }

    /// Someone pastes something, and may take it back at once.
    pub fn pastes(&mut self, draft: usize, text: &str, and_undoes: bool) {
        self.opens(draft);
        let before = self.writer.session.records().len();
        self.writer.put(text, Origin::Paste).unwrap();
        if and_undoes {
            self.writer.undo().unwrap();
        }
        self.keep(before);
    }

    /// Someone goes to one of the drafts that it began with.
    pub fn opens(&mut self, draft: usize) {
        opens(&mut self.writer, self.drafts[draft]);
    }

    /// One edit of so many records, each of which gives another part a new field.
    pub fn changes(&mut self, parts: &[PartId], name: &str) {
        let commands = parts.iter().map(|part| Command::SetField {
            part: *part,
            name: name.to_owned(),
            change: ecrit_core::FieldChange::Add {
                text: "new".to_owned(),
                after: None,
            },
        });
        self.runs(commands.collect());
    }

    /// One edit from the menu.
    pub fn runs(&mut self, commands: Vec<Command>) {
        let before = self.writer.session.records().len();
        let (now, spot) = (self.writer.now, self.writer.spot());
        let session = &mut self.writer.session;
        session
            .run(commands, Origin::Menu, now, spot, spot)
            .unwrap();
        looks_again(&mut self.writer);
        self.keep(before);
    }

    /// The project is closed and opened again.
    pub fn reopen(&mut self) {
        let (first, last) = (&self.states[0], &self.states[self.states.len() - 1]);
        let mut past = Past::of_project(first.project.clone(), first.open, true).unwrap();
        for stored in &self.records {
            past.add(Record::clone(&stored.record)).unwrap();
        }
        past.open_draft(last.open).unwrap();
        self.writer.session = Session::resume(past);
        looks_again(&mut self.writer);
    }

    pub fn len(&self) -> u64 {
        self.records.len() as u64
    }

    pub fn session(&self) -> &Session {
        &self.writer.session
    }

    pub fn open_sessions(&self) -> Vec<SessionId> {
        vec![self.writer.session.id()]
    }

    fn state(&self, after: u64) -> &State {
        let later = self.states.partition_point(|state| state.after <= after);
        &self.states[later - 1]
    }

    /// The last whole edit up to a record, by the number of its last record.
    pub fn whole(&self, after: u64) -> u64 {
        self.state(after).after
    }

    /// The number of the last record of the edit that a record belongs to.
    pub fn end(&self, id: u64) -> u64 {
        let record = id.checked_sub(1).map(|n| &self.records[n as usize]);
        record.map_or(0, |stored| stored.edit().1)
    }

    /// The numbers of the last records of all edits, from one on.
    pub fn edits_from(&self, first: u64) -> impl Iterator<Item = u64> {
        let all = self.states[1..].iter().map(|state| state.after);
        all.filter(move |after| *after >= first)
    }

    /// The numbers of the first and the last record of every edit.
    pub fn edits(&self) -> impl Iterator<Item = (u64, u64)> {
        let pairs = self.states.windows(2);
        pairs.map(|pair| (pair[0].after + 1, pair[1].after))
    }

    /// The first edit of several parts from a number on, by the numbers of its first and its last record.
    pub fn several_from(&self, first: u64) -> (u64, u64) {
        let edits = self.records.iter().map(Stored::edit);
        let mut several = edits.filter(|(from, to)| *from >= first && to > from);
        several.next().expect("an edit of several parts")
    }

    /// The project as it was after an edit.
    pub fn project(&self, after: u64) -> &Project {
        &self.state(after).project
    }

    /// The project when a part had a version, if there was such a time between two edits.
    pub fn when(&self, part: PartId, version: u64) -> Option<&Project> {
        let mut projects = self.states.iter().map(|state| &state.project);
        projects.find(|project| project.version_of(part) == Some(version))
    }

    /// The draft that was open at an edit.
    pub fn open(&self, after: u64) -> PartId {
        self.state(after).open
    }

    /// A draft as it was after an edit.
    pub fn script(&self, draft: usize, after: u64) -> &Document {
        self.project(after).document(self.drafts[draft]).unwrap()
    }

    /// The numbers of the records about a draft.
    pub fn edits_of(&self, draft: usize) -> Vec<u64> {
        let own = self.records.iter();
        let own = own.filter(|stored| stored.record.part() == Some(self.drafts[draft]));
        own.map(|stored| stored.id).collect()
    }

    /// The project after an edit, with copies of all documents that have changed since the point after the edit `known`.
    /// Without that the history begins anew there.
    pub fn point(&self, after: u64, known: Option<u64>) -> Point {
        assert_eq!(self.whole(after), after, "no point is inside of an edit");
        let known = known.map(|known| self.project(known).versions());
        Point::of(
            self.project(after),
            self.open(after),
            after,
            0,
            known.as_ref(),
        )
        .unwrap()
    }

    /// Checks what is left when everything is undone and the edits up to one were erased. A step from before that which
    /// was taken back since cannot come again, and one that was only taken back and done again since may be as it is.
    #[track_caller]
    pub fn assert_undone_to(&self, undone: &Session, until: u64) {
        let (before, later) = self.records.split_at(until as usize);
        let is_before = |step| before.iter().any(|stored| stored.record.step == step);
        let goes_back =
            |stored: &Stored| matches!(stored.record.origin, Origin::Undo | Origin::Redo);
        let mut later = later.iter().filter(|stored| goes_back(stored));
        let undone = without_own(undone.project());
        self.assert_were(&undone, self.project(until));
        if later.all(|stored| !is_before(stored.record.step)) {
            assert_eq!(undone, self.undone(until), "until {until}");
        }
    }

    /// The session when it has undone everything after it has let go of the edits up to one.
    pub fn forgotten(&self, until: u64) -> Session {
        let mut session = self.copied(0).writer.session;
        session.forget_before_point(&self.project(until).versions());
        undo_known(&mut session);
        session
    }

    /// Checks that each of these parts was just like that once, in the project as it was then or at a later time.
    #[track_caller]
    pub fn assert_were(&self, parts: &[(PartId, Mirror)], since: &Project) {
        for (part, own) in parts {
            let from = since.version_of(*part).unwrap_or(0);
            let mut later = self.states.iter().map(|state| &state.project);
            let is_known = later.any(|project| {
                let version = project.version_of(*part);
                version.is_some_and(|version| version >= from)
                    && part_without_own(project, *part) == *own
            });
            assert!(is_known, "{part} was never like that");
        }
    }

    /// What is left when everything is undone from an edit on.
    pub fn undone(&self, from: u64) -> Vec<(PartId, Mirror)> {
        let later = self.records[from as usize..].iter();
        let commands = later.flat_map(|stored| &stored.record.commands);
        without_own(&before_all(self.project(from), commands))
    }
}

/// A history file with all of a story in rows, and the point from before it.
pub fn filled(folder: &Scratch, story: &Story) -> Database {
    let path = folder.path().join("history-1.db");
    let mut database = Database::create(&path, 1, "", Made::New, None).unwrap();
    database
        .at_once(|database| {
            database.put(&story.point(0, None))?;
            story.records.iter().try_for_each(|s| database.append(s))
        })
        .unwrap();
    database
}

/// Reads the project back as it was after an edit.
pub fn read(database: &Database, to: u64) -> (Past, Option<BadEdit>) {
    let mut stretch = database.stretch(to, None).unwrap().unwrap();
    while database.fetch(&mut stretch, 37).unwrap() {}
    stretch.read().unwrap()
}

/// Checks that every edit is there, and the project after some of them.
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

/// Checks all parts of the project as it was after an edit, or after the last whole one up to there.
#[track_caller]
pub fn assert_script(database: &Database, story: &Story, after: u64) {
    let after = story.whole(after);
    let (past, bad) = read(database, after);
    assert_eq!(bad, None);
    assert_is(
        past.project(),
        story.project(after),
        &format!("after {after}"),
    );
}

/// Reads the project after an edit, or after the piece of one that a crash has left. That does nothing.
#[track_caller]
pub fn assert_script_or_torn(database: &Database, story: &Story, after: u64) {
    let whole = story.whole(after);
    let (past, bad) = read(database, after);
    let torn = (whole < after).then_some(whole + 1);
    assert_eq!(bad.map(|bad| bad.id), torn, "after {after}");
    assert_is(
        past.project(),
        story.project(whole),
        &format!("after {after}"),
    );
}

/// Points after some edits, or after the last whole one up to each, as they are made one after the other.
pub fn put_points(database: &mut Database, story: &Story, edits: &[u64]) {
    let mut known = 0;
    for after in edits {
        let after = story.whole(*after);
        if after > known {
            database.put(&story.point(after, Some(known))).unwrap();
            known = after;
        }
    }
}

/// Checks a project with the versions of all its parts.
#[track_caller]
pub fn assert_is(project: &Project, expected: &Project, what: &str) {
    assert_eq!(project, expected, "{what}");
    assert_eq!(project.versions(), expected.versions(), "{what}");
}

pub fn frame(title: &str) -> Frame {
    Frame {
        top: format!("Title: {title}\n\n"),
        end: "\n".to_owned(),
        line_ending: "\n",
    }
}

/// A file with a hash that is easy to recognize.
pub fn known(part: PartId, hash: u8, state: FileState, after: u64, title: &str) -> KnownFile {
    KnownFile {
        part: Some(part),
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

/// Where in a file the number of a full copy stands: in its row, and not in the index. The ID of the document comes
/// before it, and its version and the packed document after it.
pub fn number_of_copy(file: &[u8], copy: &Copy) -> Range<usize> {
    let in_row = |number: u64| match number {
        0 | 1 => vec![],
        2..=127 => vec![number as u8],
        _ => (number as u16).to_be_bytes().to_vec(),
    };
    assert_eq!(copy.at_ms, 0, "it takes no room");
    let (part, after) = (copy.part.to_string().into_bytes(), in_row(copy.after));
    let row = [&part, &after, &in_row(copy.version), &copy.data[..20]].concat();
    let places = file.windows(row.len()).enumerate();
    let mut places = places.filter(|(_, bytes)| *bytes == row);
    let (start, _) = places.next().expect("the row of the copy");
    assert!(places.next().is_none(), "it is there twice");
    let start = start + part.len();
    start..start + after.len()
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
        let project = self.project();
        let beginning = Beginning {
            project: &project,
            points: &[self.story.point(0, None)],
            ..Beginning::default()
        };
        History::begin(&self.folder, &beginning).unwrap()
    }

    /// The ID of the project, as it stands in the file.
    pub fn project(&self) -> String {
        self.story.project(0).part().to_string()
    }

    /// The session that is open.
    pub fn sitting(&self) -> Sitting {
        self.sitting_of(self.story.session().id())
    }

    pub fn sitting_of(&self, session: SessionId) -> Sitting {
        Sitting {
            session,
            app: "0.1.0".to_owned(),
            opened_ms: 1,
            closed_ms: None,
        }
    }

    /// Writes the edits that are not there yet, up to the last one that is whole up to a number.
    pub fn writes(&self, history: &mut History, to: u64) {
        let to = self.story.whole(to);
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

    /// Begins a new file from what is in memory: the edits from one on, and the project before and after them.
    pub fn begins_again(&self, waiting_from: u64) -> Result<History, Fault> {
        let last = self.story.len();
        let before = self.story.whole(waiting_from - 1);
        let project = self.project();
        let mut points = vec![self.story.point(before, None)];
        if last > before {
            points.push(self.story.point(last, Some(before)));
        }
        let beginning = Beginning {
            project: &project,
            points: &points,
            waiting: &self.story.records[before as usize..],
            sittings: &[self.sitting()],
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

/// The drafts in which something may still be undone.
pub struct Undoing(Vec<PartId>);

impl Undoing {
    pub fn of(session: &Session) -> Self {
        Self(drafts_of(session.project()))
    }

    /// Undo was refused in the open draft. Goes on to one in which it may not be, and says whether there is any.
    pub fn goes_on(&mut self, session: &mut Session, refusal: Refusal) -> bool {
        let next = match refusal {
            Refusal::OtherDraft(other) => Some(other),
            Refusal::Nothing => {
                self.0.retain(|draft| *draft != session.draft());
                self.0.last().copied()
            }
            refusal => panic!("{refusal:?}"),
        };
        if let Some(next) = next {
            session.open_draft(next).unwrap();
        }
        next.is_some()
    }
}

/// Undoes everything in all drafts that a session knows of.
pub fn undo_known(session: &mut Session) {
    session.give_up_older();
    let mut undoing = Undoing::of(session);
    while match session.undo(0) {
        Ok(_) => true,
        Err(refusal) => undoing.goes_on(session, refusal),
    } {}
}

/// Undoes everything in all drafts, as far as it goes, reading older parts as they are wanted.
pub fn undo_all(history: &History) -> Session {
    let recalled = history.recall(None, 10).unwrap().unwrap();
    // Documents that are known already need not be read, but can be.
    let (mut start, mut known) = (recalled.start, recalled.first);
    let mut session = Session::resume(recalled.past);
    let mut undoing = Undoing::of(&session);
    loop {
        while session.wants_older() {
            let Some(mut older) = history.database().older(start, &known).unwrap() else {
                session.give_up_older();
                break;
            };
            while history.database().fetch(&mut older, 50).unwrap() {}
            start = older.start();
            known = Project::new(PROJECT, Fields::default());
            if session.add_older(older.read().unwrap().0).is_err() {
                session.give_up_older();
            }
        }
        if let Err(refusal) = session.undo(0)
            && !undoing.goes_on(&mut session, refusal)
        {
            return session;
        }
    }
}

/// Checks that everything is undone from an edit on, in every part.
#[track_caller]
pub fn assert_undone(undone: &Session, story: &Story, from: u64) {
    assert_eq!(without_own(undone.project()), story.undone(from));
}

/// Gives every row of a table the checksum that belongs to it. Whoever makes such a file can do that too.
pub fn seal(conn: &rusqlite::Connection, table: &str) {
    use rusqlite::types::Value;
    let mut query = conn
        .prepare(&format!("SELECT *, rowid FROM {table}"))
        .unwrap();
    let count = query.column_count();
    let mut rows = query.query([]).unwrap();
    while let Some(row) = rows.next().unwrap() {
        let column = |n: usize| match row.get(n).unwrap() {
            Value::Null => vec![],
            Value::Integer(number) => number.to_string().into_bytes(),
            Value::Real(number) => number.to_string().into_bytes(),
            Value::Text(text) => text.into_bytes(),
            Value::Blob(blob) => blob,
        };
        let columns: Vec<Vec<u8>> = (0..count - 2).map(column).collect();
        let columns: Vec<&[u8]> = columns.iter().map(Vec::as_slice).collect();
        let crc = ecrit_store::history::format::checksum(&columns);
        let key: i64 = row.get(count - 1).unwrap();
        let change = format!("UPDATE {table} SET crc = ?1 WHERE rowid = ?2");
        conn.execute(&change, (crc, key)).unwrap();
    }
}

/// The columns of a row of a later format, with a checksum that is right.
pub fn write_later_row(path: &Path, id: u64, part: PartId, base: u64) {
    let part = part.to_string();
    let session = SessionId::from_u128(5).to_string();
    let edit = r#"{"whatever":["comes",{"later":1}]}"#;
    let columns = [
        &id.to_string(),
        "2",
        &session,
        "0",
        "0",
        "7",
        &part,
        &base.to_string(),
        "dream",
        "",
        "",
        "",
        edit,
    ];
    let crc = ecrit_store::history::format::checksum(&columns.map(str::as_bytes));
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute(
        "INSERT INTO records VALUES(?1, 2, ?2, 0, 0, 7, ?3, ?4, 'dream', NULL, NULL, NULL, ?5, ?6)",
        rusqlite::params![id as i64, session, part, base as i64, edit, crc],
    )
    .unwrap();
}
