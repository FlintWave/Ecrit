// SPDX-License-Identifier: GPL-3.0-or-later
//! A history of format 1 that is kept in the repository, so that no later version can lose the ability to
//! read it. It holds every table, command, kind and origin. Beside it is what it says, in plain text.
//!
//! Neither file ever changes. They were made with `ECRIT_MAKE_SAMPLE=1 cargo test -p ecrit-store sample`.
mod common;

use std::collections::HashMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use common::core::{para, place, small_script};
use common::{Scratch, known};
use ecrit_core::{
    Command, Document, Origin, ParaId, ParaKind, Paragraph, PartId, Past, Place, Record, Selection,
    Session, SessionId, StepId,
};
use ecrit_store::history::database::{Database, Made};
use ecrit_store::history::format::{Stored, pack_copy, pack_frame};
use ecrit_store::history::rows::{Copy, FileState, Sitting};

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
        Command::AddPart { .. } => unreachable!("no history of format 1 holds one"),
    }
}

fn describe_edit(text: &mut String, stored: &Stored) {
    let record = &stored.record;
    let step = record.step.map_or("no step".to_owned(), |step| {
        format!("step {} of {}", step.number, short(step.session))
    });
    let (id, at_ms, seq, base) = (stored.id, stored.at_ms, record.seq, record.base);
    let (session, origin) = (short(record.session), record.origin.name());
    let draft = short(record.commands[0].part());
    writeln!(
        text,
        "edit {id}: {origin}, {step}, draft {draft} version {base}, session {session} number {seq}, at {at_ms}"
    )
    .unwrap();
    let (before, after) = (
        selection(record.before.selection),
        selection(record.after.selection),
    );
    writeln!(text, "  selected {before}, then {after}").unwrap();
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
    let mut drafts = database.drafts().unwrap();
    drafts.sort_unstable();
    for draft in drafts {
        for after in 0..=database.newest() {
            let (past, bad) = common::read(database, draft, after);
            let document = past.document();
            let version = document.version();
            writeln!(
                text,
                "draft {} after {after}: version {version}, missing {:?}",
                short(draft),
                bad.map(|bad| bad.id)
            )
            .unwrap();
            for para in document.paragraphs() {
                writeln!(text, "  {}", paragraph(para)).unwrap();
            }
        }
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
                let stretch = database.script_in(file).unwrap().unwrap();
                let (past, _) = stretch.read().unwrap();
                for para in past.document().paragraphs() {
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
    for detail in ["no step", "to None", "to Some(", "\\r\\n", "missing Some("] {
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
        ("packs", 1),
        ("copies", 4),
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
const START_MS: i64 = 1_798_126_212_000;

/// Writes edits into two drafts at a time. The sessions of the core have random IDs, which are replaced.
struct Maker {
    drafts: [Session; 2],
    kept: [usize; 2],
    names: HashMap<SessionId, SessionId>,
    edits: Vec<Stored>,
    next: u64,
}

impl Maker {
    fn new() -> Self {
        let other = vec![para(0x21, ParaKind::Action, "Another ending.")];
        let drafts = [(DRAFT, small_script()), (OTHER, other)];
        let drafts = drafts
            .map(|(draft, paras)| Session::resume(Past::new(Document::new(draft, paras), true)));
        Self {
            drafts,
            kept: [0, 0],
            names: HashMap::new(),
            edits: vec![],
            next: 1,
        }
    }

    fn does(&mut self, draft: usize, origin: Origin, commands: Vec<Command>, after: Selection) {
        let now = self.next * 10_000;
        let first = &self.drafts[draft].document().paragraphs()[0];
        let before = Selection::cursor(Place {
            para: first.id,
            at: first.text.len().min(1),
        });
        let session = &mut self.drafts[draft];
        let (before, after) = (
            before.within(session.draft()),
            after.within(session.draft()),
        );
        session.run(commands, origin, now, before, after).unwrap();
        self.keep(draft);
    }

    fn keep(&mut self, draft: usize) {
        for record in &self.drafts[draft].records()[self.kept[draft]..] {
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
            self.edits.push(Stored {
                id: self.next,
                at_ms: START_MS + 1_000 * self.next as i64,
                record: Arc::new(record),
            });
            self.next += 1;
        }
        self.kept[draft] = self.drafts[draft].records().len();
    }

    fn copy(&self, draft: usize, starts: bool) -> Copy {
        let after = self.next - 1;
        let at_ms = START_MS + 1_000 * after as i64;
        Copy::of(self.drafts[draft].document(), after, at_ms, starts).unwrap()
    }
}

/// What the sample holds: the full copies and the edits, in the order in which they were written.
fn sample_edits() -> (Vec<Copy>, Vec<Stored>) {
    let draft = DRAFT;
    let id = ParaId::from_u128;
    let text = |para: u128, at: usize, text: &str| Command::InsertText {
        part: draft,
        at: place(para, at),
        text: text.to_owned(),
    };
    let cursor = |para: u128, at: usize| Selection::cursor(place(para, at));
    let mut maker = Maker::new();
    let mut copies = vec![maker.copy(0, true), maker.copy(1, true)];

    maker.does(0, Origin::Typing, vec![text(4, 5, " F")], cursor(4, 7));
    maker.does(0, Origin::Typing, vec![text(4, 7, "og.")], cursor(4, 10));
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
    maker.does(0, Origin::Typing, vec![split, delete], cursor(5, 0));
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
    maker.does(0, Origin::Menu, changes.collect(), both);
    let other = Command::InsertText {
        part: OTHER,
        at: place(0x21, 0),
        text: "Not yet: ".to_owned(),
    };
    maker.does(1, Origin::Dictation, vec![other], cursor(0x21, 9));
    let line = "a \"quoted\" \\ line\nand\ta tab 😀 e\u{301} 漢字 «é»";
    let pasted = (0x10..)
        .zip(all_kinds())
        .map(|(n, kind)| para(n, kind, line));
    let pasted = Command::InsertParas {
        part: draft,
        after: Some(id(5)),
        paras: pasted.collect(),
    };
    maker.does(0, Origin::Paste, vec![pasted], cursor(0x20, 0));
    maker.drafts[0].undo(70_000).unwrap();
    maker.keep(0);

    // Both drafts are closed and opened again, and the paste comes back.
    let past = |maker: &Maker, draft: usize| {
        let mut document = Document::new(DRAFT, small_script());
        if draft == 1 {
            document = Document::new(OTHER, vec![para(0x21, ParaKind::Action, "Another ending.")]);
        }
        let records = maker.drafts[draft].records().iter();
        Past::read(document, true, records.map(|r| Record::clone(r))).unwrap()
    };
    maker.drafts = [past(&maker, 0), past(&maker, 1)].map(Session::resume);
    maker.kept = [0, 0];
    copies.push(maker.copy(0, false));
    maker.drafts[0].redo(80_000).unwrap();
    maker.keep(0);
    let gone = Command::DeleteText {
        part: draft,
        para: id(0x11),
        start: 0,
        end: 20,
    };
    let dropped = vec![gone, text(0x12, 1, " \"quoted\"")];
    maker.does(0, Origin::Drop, dropped, cursor(0x12, 10));
    maker.does(0, Origin::InputMethod, vec![text(4, 0, "漢")], cursor(4, 1));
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
    maker.does(0, Origin::StoryMap, vec![up, down], cursor(0x10, 0));
    let join = Command::Join {
        part: draft,
        first: id(4),
        second: id(5),
    };
    maker.does(0, Origin::OutsideFile, vec![join], cursor(4, 0));
    let delete = Command::DeleteParas {
        part: draft,
        ids: vec![id(0x1f), id(0x20)],
    };
    let first = Command::InsertParas {
        part: draft,
        after: None,
        paras: vec![para(0x30, ParaKind::Note, "")],
    };
    maker.does(0, Origin::Restore, vec![delete, first], cursor(0x30, 0));
    maker.does(
        0,
        Origin::CoWriter,
        vec![text(2, 4, " (V.O.)")],
        cursor(2, 11),
    );

    // Two edits are lost, and the history goes on from a new copy.
    let whole = maker.edits.len();
    maker.does(0, Origin::Typing, vec![text(1, 0, "lost")], cursor(1, 4));
    maker.does(0, Origin::Typing, vec![text(1, 4, "lost")], cursor(1, 8));
    maker.edits.truncate(whole);
    copies.push(maker.copy(0, true));
    maker.does(0, Origin::Typing, vec![text(1, 0, "Not ")], cursor(1, 4));
    (copies, maker.edits)
}

fn make_sample() {
    let _ = std::fs::remove_file(sample("format-1.db"));
    let path = sample("format-1.db");
    let project = "0000000000000000000000000000cafe";
    let mut database = Database::create(&path, 1, project, Made::New, None).unwrap();
    let (copies, edits) = sample_edits();
    let mut copies = copies.into_iter().peekable();
    let mut due = |database: &mut Database, id: u64| {
        while let Some(copy) = copies.next_if(|copy| copy.after < id) {
            database.put(&copy).unwrap();
        }
    };
    for edit in &edits {
        due(&mut database, edit.id);
        database.append(edit).unwrap();
    }
    let sessions: Vec<SessionId> = (0..4).map(|n| SessionId::from_u128(0x5e5510 + n)).collect();
    // The sessions of the first sitting are closed and packed. The last one ended in a crash.
    for (n, session) in sessions.iter().take(3).enumerate() {
        let sitting = Sitting {
            session: *session,
            app: "0.1.0".to_owned(),
            opened_ms: START_MS + 500 * n as i64,
            closed_ms: None,
        };
        database.open_session(&sitting).unwrap();
    }
    for session in &sessions[..2] {
        assert!(database.close_session(*session, START_MS + 7_500).unwrap());
    }
    while database.pack_some(&sessions[2..], 5).unwrap() {}
    database.add_lost(&"15-16".parse().unwrap()).unwrap();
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
        known(DRAFT, 0xa3, FileState::Combined, 12, "Salt"),
        known(DRAFT, 0xa4, FileState::Started, 17, "Salt"),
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
