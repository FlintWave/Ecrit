// SPDX-License-Identifier: GPL-3.0-or-later
//! A history of format 1 that is kept in the repository, so that no later version can lose the ability to
//! read it. It holds every table, command, kind and origin. Beside it is what it says, in plain text.
//!
//! When format 1 is final, neither file ever changes again (see the top of `FORMAT.md`). They were made with `ECRIT_MAKE_SAMPLE=1 cargo test -p ecrit-store sample`.
mod common;

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use common::core::{add_part, fields, para, place, small_script};
use common::{Scratch, known};
use ecrit_core::{
    Command, Document, FieldChange, Fields, Origin, ParaId, ParaKind, Paragraph, PartId, Past,
    Place, Project, Record, Selection, Session, SessionId, Spot, StepId,
};
use ecrit_store::history::database::{Database, Made, Script};
use ecrit_store::history::format::{Stored, pack_copy, pack_frame};
use ecrit_store::history::point::Point;
use ecrit_store::history::rows::{FileState, Sitting};

fn sample(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples");
    folder.join(name)
}

fn selection(selection: Selection) -> String {
    let place = |place: Place| format!("{}:{}", short(place.para), place.at);
    if selection.anchor == selection.cursor {
        return place(selection.cursor);
    }
    format!("{} to {}", place(selection.anchor), place(selection.cursor))
}

fn spot(spot: Spot) -> String {
    format!("{} in {}", selection(spot.selection), short(spot.part))
}

fn field_list(fields: &Fields) -> String {
    let fields = fields.as_slice().iter();
    let fields: Vec<String> = fields
        .map(|field| format!("{:?} is {:?}", field.name, field.text))
        .collect();
    format!("fields [{}]", fields.join(", "))
}

/// The end of an ID. In the sample that is enough to tell them apart.
fn short(id: impl ToString) -> String {
    id.to_string().trim_start_matches('0').to_owned()
}

fn paragraph(para: &Paragraph) -> String {
    format!("{} {} {:?}", short(para.id), para.kind.name(), para.text)
}

fn command(command: &Command) -> String {
    let ids = |ids: &[ParaId]| ids.iter().map(short).collect::<Vec<_>>().join(" ");
    let after = |after: &Option<ParaId>| after.map_or("the start".to_owned(), short);
    match command {
        Command::InsertText { at, text, .. } => {
            format!("insert text at {}:{} {text:?}", short(at.para), at.at)
        }
        Command::DeleteText {
            para, start, end, ..
        } => format!("delete text in {} from {start} to {end}", short(para)),
        Command::Split {
            at,
            new_id,
            new_kind,
            ..
        } => {
            let (id, kind) = (short(new_id), new_kind.name());
            format!("split at {}:{} into {id} {kind}", short(at.para), at.at)
        }
        Command::Join { first, second, .. } => {
            format!("join {} and {}", short(first), short(second))
        }
        Command::ChangeKind { para, kind, .. } => {
            format!("change kind of {} to {}", short(para), kind.name())
        }
        Command::InsertParas {
            after: above,
            paras,
            ..
        } => {
            let paras: Vec<String> = paras.iter().map(paragraph).collect();
            format!("insert after {}: {}", after(above), paras.join(", "))
        }
        Command::DeleteParas { ids: gone, .. } => format!("delete {}", ids(gone)),
        Command::MoveParas {
            ids: moved,
            after: above,
            ..
        } => format!("move {} after {}", ids(moved), after(above)),
        Command::SetField { name, change, .. } => format!("field {name:?}: {change:?}"),
        Command::AddPart {
            kind,
            fields,
            paras,
            copied_from,
            ..
        } => {
            let paras: Vec<String> = paras.iter().map(paragraph).collect();
            let (fields, paras) = (field_list(fields), paras.join(", "));
            let from = copied_from.map(short);
            format!("add a part: {kind:?}, copy of {from:?}, {fields}, {paras}")
        }
    }
}

fn describe_edit(text: &mut String, stored: &Stored) {
    let record = &stored.record;
    let step = record.step.map_or("no step".to_owned(), |step| {
        format!("step {} of {}", step.number, short(step.session))
    });
    let (id, at_ms, seq, base) = (stored.id, stored.at_ms, record.seq, record.base);
    let (session, origin) = (short(record.session), record.origin.name());
    let (part, open, rest) = (
        short(record.part().unwrap()),
        short(record.open),
        record.rest,
    );
    writeln!(
        text,
        "edit {id}: {origin}, {step}, part {part} version {base}, {rest} to come, open {open}, session {session} number {seq}, at {at_ms}"
    )
    .unwrap();
    writeln!(
        text,
        "  selected {}, then {}",
        spot(record.before),
        spot(record.after)
    )
    .unwrap();
    for one in &record.commands {
        writeln!(text, "  {}", command(one)).unwrap();
    }
}

/// Everything that is in a history, in plain text.
fn describe(database: &Database) -> String {
    let mut text = String::new();
    for key in ["format", "number", "project", "made", "follows", "lost"] {
        writeln!(text, "{key} {}", database.meta(key).unwrap().unwrap()).unwrap();
    }
    for sitting in database.sessions().unwrap() {
        let (session, app) = (short(sitting.session), sitting.app);
        let (opened, closed) = (sitting.opened_ms, sitting.closed_ms);
        writeln!(text, "session {session} of {app}: {opened} to {closed:?}").unwrap();
    }
    for row in database.all_rows().unwrap() {
        describe_edit(&mut text, &Stored::from_row(&row).unwrap());
    }
    for (after, starts) in database.points().unwrap() {
        let how = if starts { "begins anew" } else { "goes on" };
        writeln!(text, "point after {after}: the history {how}").unwrap();
    }
    let mut known = BTreeMap::new();
    for after in 0..=database.newest() {
        let (past, bad) = common::read(database, after);
        let project = past.project();
        writeln!(
            text,
            "project {} after {after}: version {}, open {}, missing {:?}, {}",
            short(project.part()),
            project.version(),
            short(past.document().part()),
            bad.map(|bad| bad.id),
            field_list(project.fields())
        )
        .unwrap();
        // All others are as they were after the edit before.
        let versions = project.versions();
        for own in project.documents() {
            if known.get(&own.part()) == Some(&own.version()) {
                continue;
            }
            writeln!(
                text,
                "  {:?} {} version {}, {}",
                own.kind(),
                short(own.part()),
                own.version(),
                field_list(own.fields())
            )
            .unwrap();
            for para in own.paragraphs() {
                writeln!(text, "    {}", paragraph(para)).unwrap();
            }
        }
        known = versions;
    }
    for draft in [DRAFT, OTHER] {
        for row in database.files_of(draft, None, 100).unwrap().iter().rev() {
            let file = &row.file;
            let hash: String = file.sha256.iter().map(|b| format!("{b:02x}")).collect();
            writeln!(
                text,
                "file {} of draft {}: {:?} at {}, {} bytes, {hash}, after {}, saves {}",
                row.id,
                short(draft),
                file.state,
                file.at_ms,
                file.size,
                file.after,
                file.saves
            )
            .unwrap();
            let (frame, _) = database.frame_of(draft, row.id).unwrap().unwrap();
            let (top, end, ending) = (frame.top, frame.end, frame.line_ending);
            writeln!(
                text,
                "  top {top:?}, end {end:?}, lines end with {ending:?}"
            )
            .unwrap();
            if file.script.is_some() {
                let Some(Script::Own(own)) = database.script_in(file).unwrap() else {
                    panic!("it has a script of its own");
                };
                for para in own.paragraphs() {
                    writeln!(text, "  {}", paragraph(para)).unwrap();
                }
            }
        }
    }
    text
}

#[test]
fn the_sample_of_format_1_is_read_for_good() {
    if std::env::var_os("ECRIT_MAKE_SAMPLE").is_some() {
        make_sample();
    }
    // Opening changes a file, so a copy is read.
    let folder = Scratch::new("sample");
    let path = folder.path().join("history-1.db");
    std::fs::copy(sample("format-1.db"), &path).unwrap();
    let mut database = Database::open(&path, 1).unwrap();
    let expected = std::fs::read_to_string(sample("format-1.txt")).unwrap();
    for (found, expected) in describe(&database).lines().zip(expected.lines()) {
        assert_eq!(found, expected);
    }
    assert_eq!(describe(&database), expected);
    let mut check = database.start_check();
    while database.check_some(&mut check, 1 << 20).unwrap() {}
    let hurry = Arc::new(AtomicBool::new(false));
    assert_eq!(database.check_structure(&hurry), Ok(()));
}

#[test]
fn the_sample_holds_one_of_everything() {
    let text = std::fs::read_to_string(sample("format-1.txt")).unwrap();
    let origins = [
        "typing",
        "paste",
        "drop",
        "input_method",
        "menu",
        "story_map",
        "outside_file",
        "restore",
        "dictation",
        "co_writer",
        "undo",
        "redo",
    ];
    for origin in origins {
        assert!(text.contains(&format!(": {origin}, ")), "{origin}");
    }
    for command in [
        "insert text",
        "delete text",
        "split",
        "join",
        "change kind",
        "insert after",
        "delete ",
        "move",
        "field \"Title\": Set",
        "field \"Author\": Remove",
        "field \":kept\": Add",
        "add a part: Draft, copy of Some",
    ] {
        assert!(text.contains(&format!("\n  {command}")), "{command}");
    }
    for kind in all_kinds() {
        assert!(text.contains(&format!(" {} \"", kind.name())), "{kind:?}");
        assert!(text.contains(&format!(" to {}\n", kind.name())), "{kind:?}");
    }
    for state in ["Started", "Finished", "Read", "Combined"] {
        assert!(text.contains(&format!(": {state} at ")), "{state}");
    }
    for detail in [
        "no step",
        "to None",
        "to Some(",
        "\\r\\n",
        "missing Some(",
        "2 to come",
        "Plan ",
        "begins anew",
        "goes on",
    ] {
        assert!(text.contains(detail), "{detail}");
    }
    // Every table has a row, and some edits are packed.
    let folder = Scratch::new("sample-tables");
    let path = folder.path().join("sample.db");
    std::fs::copy(sample("format-1.db"), &path).unwrap();
    let conn = rusqlite::Connection::open(&path).unwrap();
    for (table, least) in [
        ("meta", 6),
        ("sessions", 2),
        ("records", 5),
        ("packs", 3),
        ("points", 3),
        ("copies", 8),
        ("files", 5),
    ] {
        let query = format!("SELECT count(*) FROM {table}");
        let count: i64 = conn.query_row(&query, [], |row| row.get(0)).unwrap();
        assert!(count >= least, "{table} {count}");
    }
}

fn all_kinds() -> [ParaKind; 17] {
    [
        ParaKind::SceneHeading,
        ParaKind::Action,
        ParaKind::Character,
        ParaKind::Dialogue,
        ParaKind::Parenthetical,
        ParaKind::Transition,
        ParaKind::Lyric,
        ParaKind::Centered,
        ParaKind::Section(0),
        ParaKind::Section(2),
        ParaKind::Section(255),
        ParaKind::Synopsis,
        ParaKind::Note,
        ParaKind::PageBreak,
        ParaKind::CutText,
        ParaKind::ComicPage,
        ParaKind::ComicPanel,
    ]
}

// How the sample was made.

const DRAFT: PartId = PartId::from_u128(0xd4af7);
const OTHER: PartId = PartId::from_u128(0xd4af8);
const COPY: PartId = PartId::from_u128(0xd4af9);
const PLAN: PartId = PartId::from_u128(0x91a4);
const FILM: PartId = PartId::from_u128(0xcafe);
const START_MS: i64 = 1_798_126_212_000;

/// Writes edits into a project. The sessions of the core have random IDs, which are replaced.
struct Maker {
    session: Session,
    kept: usize,
    names: HashMap<SessionId, SessionId>,
    edits: Vec<Stored>,
    points: Vec<Point>,
    next: u64,
}

impl Maker {
    fn new() -> Self {
        let mut film = Project::new(FILM, fields(&[(":name", "Salt")]));
        let draft = Document::new(DRAFT, small_script());
        let draft = draft.with_fields(fields(&[("Title", "Salt"), ("Author", "Mara")]));
        let other = Document::new(OTHER, vec![para(0x21, ParaKind::Action, "Another ending.")]);
        let plan = Document::new_plan(PLAN, vec![para(0x41, ParaKind::Note, "Who is Mara?")]);
        for document in [draft, other, plan] {
            film.apply(&add_part(&document, None)).unwrap();
        }
        let mut maker = Self {
            session: Session::of_project(film, DRAFT).unwrap(),
            kept: 0,
            names: HashMap::new(),
            edits: vec![],
            points: vec![],
            next: 1,
        };
        maker.puts_point(true);
        maker
    }

    fn does(&mut self, draft: PartId, origin: Origin, commands: Vec<Command>, after: Selection) {
        self.session.open_draft(draft).unwrap();
        let now = self.next * 10_000;
        let first = &self.session.document().paragraphs()[0];
        let before = Selection::cursor(Place {
            para: first.id,
            at: first.text.len().min(1),
        });
        let (before, after) = (before.within(draft), after.within(draft));
        let session = &mut self.session;
        session.run(commands, origin, now, before, after).unwrap();
        self.keep();
    }

    fn undoes(&mut self) {
        self.session.undo(self.next * 10_000).unwrap();
        self.keep();
    }

    fn redoes(&mut self) {
        self.session.redo(self.next * 10_000).unwrap();
        self.keep();
    }

    fn keep(&mut self) {
        let mut new = vec![];
        for record in &self.session.records()[self.kept..] {
            let mut record = Record::clone(record);
            let mut name = |id: SessionId| {
                let next = SessionId::from_u128(0x5e5510 + self.names.len() as u128);
                *self.names.entry(id).or_insert(next)
            };
            record.session = name(record.session);
            record.step = record.step.map(|step| StepId {
                session: name(step.session),
                ..step
            });
            // What a co-writer does is no step of this writer.
            if record.origin == Origin::CoWriter {
                record.step = None;
            }
            new.push(Arc::new(record));
        }
        for edit in new.split_inclusive(|record| record.rest == 0) {
            let at_ms = START_MS + 1_000 * self.next as i64;
            self.edits.extend(Stored::of_edit(self.next, at_ms, edit));
            self.next += edit.len() as u64;
        }
        self.kept = self.session.records().len();
    }

    /// With copies of what has changed since the last one, or of everything.
    fn puts_point(&mut self, starts: bool) {
        let after = self.next - 1;
        let at_ms = START_MS + 1_000 * after as i64;
        let (project, open) = (self.session.project(), self.session.draft());
        let known = self.points.last().filter(|_| !starts);
        let known = known.map(|last| {
            let listed = last.row.overview().unwrap().documents.into_iter();
            listed.map(|own| (own.part, own.version)).collect()
        });
        let point = Point::of(project, open, after, at_ms, known.as_ref()).unwrap();
        self.points.push(point);
    }

    /// The project is closed and opened again.
    fn reopens(&mut self) {
        let mut past = Past::of_project(self.first(), DRAFT, true).unwrap();
        for record in self.session.records() {
            past.add(Record::clone(record)).unwrap();
        }
        past.open_draft(self.session.draft()).unwrap();
        self.session = Session::resume(past);
        self.kept = 0;
        self.puts_point(false);
    }

    /// The project before the first edit.
    fn first(&self) -> Project {
        let point = &self.points[0];
        let documents = point.copies.iter().map(|copy| copy.document().unwrap());
        let overview = point.row.overview().unwrap();
        overview.with(documents.collect()).unwrap()
    }
}

/// What the sample holds: the points and the edits, in the order in which they were written.
fn sample_edits() -> (Vec<Point>, Vec<Stored>) {
    let draft = DRAFT;
    let id = ParaId::from_u128;
    let text = |para: u128, at: usize, text: &str| Command::InsertText {
        part: draft,
        at: place(para, at),
        text: text.to_owned(),
    };
    let cursor = |para: u128, at: usize| Selection::cursor(place(para, at));
    let set = |part: PartId, name: &str, change: FieldChange| Command::SetField {
        part,
        name: name.to_owned(),
        change,
    };
    let add = |text: &str, after: Option<&str>| FieldChange::Add {
        text: text.to_owned(),
        after: after.map(str::to_owned),
    };
    let mut maker = Maker::new();

    maker.does(DRAFT, Origin::Typing, vec![text(4, 5, " F")], cursor(4, 7));
    maker.does(
        DRAFT,
        Origin::Typing,
        vec![text(4, 7, "og.")],
        cursor(4, 10),
    );
    let split = Command::Split {
        part: draft,
        at: place(4, 5),
        new_id: id(5),
        new_kind: ParaKind::Action,
    };
    let delete = Command::DeleteText {
        part: draft,
        para: id(5),
        start: 0,
        end: 1,
    };
    maker.does(DRAFT, Origin::Typing, vec![split, delete], cursor(5, 0));
    let kinds = all_kinds().into_iter().chain([ParaKind::Action]);
    let changes = kinds.map(|kind| Command::ChangeKind {
        part: draft,
        para: id(5),
        kind,
    });
    let both = Selection {
        anchor: place(4, 1),
        cursor: place(5, 2),
    };
    maker.does(DRAFT, Origin::Menu, changes.collect(), both);
    let other = Command::InsertText {
        part: OTHER,
        at: place(0x21, 0),
        text: "Not yet: ".to_owned(),
    };
    maker.does(OTHER, Origin::Dictation, vec![other], cursor(0x21, 9));
    let line = "a \"quoted\" \\ line\nand\ta tab 😀 e\u{301} 漢字 «é»";
    let pasted = (0x10..)
        .zip(all_kinds())
        .map(|(n, kind)| para(n, kind, line));
    let pasted = Command::InsertParas {
        part: draft,
        after: Some(id(5)),
        paras: pasted.collect(),
    };
    maker.does(DRAFT, Origin::Paste, vec![pasted], cursor(0x20, 0));
    // One edit in three parts, and one that adds a part.
    let question = Command::InsertText {
        part: PLAN,
        at: place(0x41, 12),
        text: " And the island?".to_owned(),
    };
    let several = vec![
        question,
        set(DRAFT, "Title", FieldChange::Set("Salt and iron".to_owned())),
        set(DRAFT, "Author", FieldChange::Remove),
        set(FILM, "Genre", add("Drama", None)),
    ];
    maker.does(DRAFT, Origin::Menu, several, cursor(1, 2));
    let own = maker.session.document();
    let paras = own.paragraphs().iter().map(|para| Paragraph::clone(para));
    let copy = Document::new(COPY, paras.collect());
    let copy = copy.with_fields(fields(&[(":name", "Before the storm")]));
    let added = vec![
        add_part(&copy, Some(DRAFT)),
        set(DRAFT, ":kept", add("yes", None)),
    ];
    maker.does(DRAFT, Origin::Menu, added, cursor(1, 2));
    maker.undoes();
    maker.undoes();

    // The project is closed and opened again, and what was undone comes back.
    maker.reopens();
    maker.redoes();
    maker.redoes();
    let gone = Command::DeleteText {
        part: draft,
        para: id(0x11),
        start: 0,
        end: 20,
    };
    let dropped = vec![gone, text(0x12, 1, " \"quoted\"")];
    maker.does(DRAFT, Origin::Drop, dropped, cursor(0x12, 10));
    maker.does(
        DRAFT,
        Origin::InputMethod,
        vec![text(4, 0, "漢")],
        cursor(4, 1),
    );
    let up = Command::MoveParas {
        part: draft,
        ids: vec![id(0x10), id(0x11)],
        after: None,
    };
    let down = Command::MoveParas {
        part: draft,
        ids: vec![id(0x12)],
        after: Some(id(1)),
    };
    maker.does(DRAFT, Origin::StoryMap, vec![up, down], cursor(0x10, 0));
    let join = Command::Join {
        part: draft,
        first: id(4),
        second: id(5),
    };
    maker.does(DRAFT, Origin::OutsideFile, vec![join], cursor(4, 0));
    let delete = Command::DeleteParas {
        part: draft,
        ids: vec![id(0x1f), id(0x20)],
    };
    let first = Command::InsertParas {
        part: draft,
        after: None,
        paras: vec![para(0x30, ParaKind::Note, "")],
    };
    maker.does(DRAFT, Origin::Restore, vec![delete, first], cursor(0x30, 0));
    maker.does(
        DRAFT,
        Origin::CoWriter,
        vec![text(2, 4, " (V.O.)")],
        cursor(2, 11),
    );

    // Two edits are lost, and the history goes on from a new point.
    let whole = maker.edits.len();
    maker.does(
        DRAFT,
        Origin::Typing,
        vec![text(1, 0, "lost")],
        cursor(1, 4),
    );
    maker.does(
        DRAFT,
        Origin::Typing,
        vec![text(1, 4, "lost")],
        cursor(1, 8),
    );
    maker.edits.truncate(whole);
    maker.puts_point(true);
    maker.does(
        DRAFT,
        Origin::Typing,
        vec![text(1, 0, "Not ")],
        cursor(1, 4),
    );
    (maker.points, maker.edits)
}

fn make_sample() {
    let _ = std::fs::remove_file(sample("format-1.db"));
    let path = sample("format-1.db");
    let project = FILM.to_string();
    let mut database = Database::create(&path, 1, &project, Made::New, None).unwrap();
    let (points, edits) = sample_edits();
    let lost = points[2].row.after;
    let mut points = points.into_iter().peekable();
    let mut due = |database: &mut Database, id: u64| {
        while let Some(point) = points.next_if(|point| point.row.after < id) {
            database.put(&point).unwrap();
        }
    };
    for edit in &edits {
        due(&mut database, edit.id);
        database.append(edit).unwrap();
    }
    let sessions: Vec<SessionId> = (0..2).map(|n| SessionId::from_u128(0x5e5510 + n)).collect();
    // The first session is closed and packed. The last one ended in a crash.
    for (n, session) in sessions.iter().enumerate() {
        let sitting = Sitting {
            session: *session,
            app: "0.1.0".to_owned(),
            opened_ms: START_MS + 500 * n as i64,
            closed_ms: None,
        };
        database.open_session(&sitting).unwrap();
    }
    let closed = START_MS + 14_500;
    assert!(database.close_session(sessions[0], closed).unwrap());
    // One of them ends in the middle of an edit.
    while database.pack_some(&sessions[1..], 4).unwrap() {}
    let lost = format!("{}-{lost}", lost - 1).parse().unwrap();
    database.add_lost(&lost).unwrap();
    let script = |text: &str| {
        let paras = vec![para(1, ParaKind::SceneHeading, text)];
        Some(pack_copy(&Document::new(DRAFT, paras)).unwrap())
    };
    let mut files = [
        known(DRAFT, 0xa1, FileState::Finished, 4, "Salt"),
        known(DRAFT, 0xa1, FileState::Read, 4, "Salt"),
        known(
            OTHER,
            0xb1,
            FileState::Finished,
            5,
            "Salt, the other ending",
        ),
        known(DRAFT, 0xa3, FileState::Combined, 20, "Salt"),
        known(
            DRAFT,
            0xa4,
            FileState::Started,
            edits.len() as u64 + 2,
            "Salt",
        ),
    ];
    files[3].script = script("EXT. HARBOR - DAY");
    files[3].frame = Some(
        pack_frame(&ecrit_core::fountain::Frame {
            top: "\u{feff}Title: Salt\r\nAuthor: Mara\r\n\r\n".to_owned(),
            end: "\r\n\r\n/* BEAT: {} END_BEAT */\r\n".to_owned(),
            line_ending: "\r\n",
        })
        .unwrap(),
    );
    files[4].frame = files[3].frame.clone();
    for (n, mut file) in files.into_iter().enumerate() {
        file.at_ms = START_MS + 1_000 * file.after as i64 + n as i64;
        file.size += 1_000;
        database.add_file(&file).unwrap();
    }
    std::fs::write(sample("format-1.txt"), describe(&database)).unwrap();
    database.close().unwrap();
}
