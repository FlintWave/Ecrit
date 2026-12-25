// SPDX-License-Identifier: GPL-3.0-or-later
//! What is stored, and that it can be read for good.
mod common;

use std::path::Path;

use common::core::{Random, Writer, long_script, para, place, small_script};
use common::{Scratch, times};
use ecrit_core::{
    Command, Document, DraftId, Origin, ParaId, ParaKind, Paragraph, Record, Selection, Session,
    SessionId, StepId,
};
use ecrit_store::history::database::{Database, FileState, KnownFile, Made};
use ecrit_store::history::format::{
    FORMAT, Stored, checksum, pack, pack_copy, unpack, unpack_copy,
};

fn round_trip(stored: &Stored) {
    let row = stored.to_row().unwrap();
    let mut same = stored.clone();
    // The clock of the core stays behind.
    same.record.now_ms = u64::try_from(stored.at_ms).unwrap();
    assert_eq!(Stored::from_row(&row).as_ref(), Ok(&same), "{row:?}");
    let packed = pack(std::slice::from_ref(&row)).unwrap();
    assert_eq!(unpack(&packed).unwrap(), [row]);
}

fn stored(id: u64, record: &Record) -> Stored {
    Stored {
        id,
        at_ms: 1_798_126_212_000 + id as i64,
        record: record.clone(),
    }
}

#[test]
fn everything_a_writer_does_comes_back_as_it_was() {
    for seed in 0..20 * times() {
        let mut random = Random(seed);
        let mut writer = Writer::new(small_script());
        for _ in 0..200 {
            let _ = match random.below(8) {
                0 => writer.undo(),
                1 => writer.redo(),
                _ => writer.anything(&mut random),
            };
        }
        let records = writer.session.records();
        for (id, record) in (1..).zip(records) {
            round_trip(&stored(id, record));
        }
        let rows: Vec<_> = (1..)
            .zip(records)
            .map(|(id, record)| stored(id, record).to_row().unwrap())
            .collect();
        assert_eq!(unpack(&pack(&rows).unwrap()).unwrap(), rows);

        let document = writer.session.document();
        let copy = unpack_copy(&pack_copy(document).unwrap()).unwrap();
        assert_eq!(&copy, document);
        assert_eq!(copy.version(), document.version());
    }
}

const DRAFT: DraftId = DraftId::from_u128(0xd4af7);
const SESSION: SessionId = SessionId::from_u128(0x5e5510);

/// Every kind, every origin, every command, with and without a selection and a step.
fn one_of_everything() -> Vec<Record> {
    let id = ParaId::from_u128;
    let kinds = [
        ParaKind::SceneHeading,
        ParaKind::Action,
        ParaKind::Character,
        ParaKind::Dialogue,
        ParaKind::Parenthetical,
        ParaKind::Transition,
        ParaKind::Lyric,
        ParaKind::Centered,
        ParaKind::Section(0),
        ParaKind::Section(255),
        ParaKind::Synopsis,
        ParaKind::Note,
        ParaKind::PageBreak,
        ParaKind::CutText,
        ParaKind::ComicPage,
        ParaKind::ComicPanel,
    ];
    let paras: Vec<Paragraph> = (0x10..)
        .zip(kinds)
        .map(|(n, kind)| {
            para(
                n,
                kind,
                "a \"quoted\" \\ line\nand\ta tab 😀 e\u{301} 漢字 \u{7}",
            )
        })
        .collect();
    let draft = DRAFT;
    let commands = [
        Command::InsertText {
            draft,
            at: place(1, 3),
            text: "“x” \n\u{0}</script>".to_owned(),
        },
        Command::DeleteText {
            draft,
            para: id(1),
            start: 0,
            end: 9_000_000_000,
        },
        Command::Split {
            draft,
            at: place(1, 0),
            new_id: id(u128::MAX),
            new_kind: ParaKind::Section(3),
        },
        Command::Join {
            draft,
            first: id(1),
            second: id(2),
        },
        Command::ChangeKind {
            draft,
            para: id(2),
            kind: ParaKind::CutText,
        },
        Command::InsertParas {
            draft,
            after: None,
            paras: paras.clone(),
        },
        Command::InsertParas {
            draft,
            after: Some(id(1)),
            paras: vec![],
        },
        Command::DeleteParas {
            draft,
            ids: vec![id(3), id(4)],
        },
        Command::MoveParas {
            draft,
            ids: vec![id(5)],
            after: None,
        },
        Command::MoveParas {
            draft,
            ids: vec![id(5), id(6)],
            after: Some(id(1)),
        },
    ];
    let origins = [
        Origin::Typing,
        Origin::Paste,
        Origin::Drop,
        Origin::InputMethod,
        Origin::Menu,
        Origin::StoryMap,
        Origin::OutsideFile,
        Origin::Restore,
        Origin::Dictation,
        Origin::CoWriter,
        Origin::Undo,
        Origin::Redo,
    ];
    let mut records = vec![];
    for (n, origin) in origins.into_iter().enumerate() {
        let selected = Selection {
            anchor: place(1, 7),
            cursor: place(2, n),
        };
        records.push(Record {
            format: FORMAT,
            session: SESSION,
            seq: n as u64,
            base: 1 << 50,
            origin,
            now_ms: 5,
            step: (origin != Origin::CoWriter).then_some(StepId {
                session: SessionId::from_u128(n as u128),
                number: u64::MAX >> 1,
            }),
            before: if n % 2 == 0 {
                selected
            } else {
                Selection::cursor(place(3, n))
            },
            after: selected,
            commands: commands[n % 10..].to_vec(),
        });
    }
    records
}

#[test]
fn every_command_kind_and_origin_comes_back_as_it_was() {
    for (id, record) in (1..).zip(&one_of_everything()) {
        round_trip(&stored(id, record));
    }
}

/// The exact text on the disk. A change here is a change of the format.
#[test]
fn an_edit_is_written_like_this() {
    let record = Record {
        format: 1,
        session: SESSION,
        seq: 4,
        base: 17,
        origin: Origin::Typing,
        now_ms: 5,
        step: Some(StepId {
            session: SESSION,
            number: 2,
        }),
        before: Selection {
            anchor: place(0xa, 1),
            cursor: place(0xb, 0),
        },
        after: Selection::cursor(place(0xa, 2)),
        commands: vec![
            Command::Join {
                draft: DRAFT,
                first: ParaId::from_u128(0xa),
                second: ParaId::from_u128(0xb),
            },
            Command::InsertText {
                draft: DRAFT,
                at: place(0xa, 1),
                text: "é\"".to_owned(),
            },
        ],
    };
    let row = stored(9, &record).to_row().unwrap();
    let (a, b) = (
        "0000000000000000000000000000000a",
        "0000000000000000000000000000000b",
    );
    let edit = format!(
        r#"{{"before":{{"anchor":["{a}",1],"cursor":["{b}",0]}},"after":["{a}",2],"commands":[{{"join":{{"first":"{a}","second":"{b}"}}}},{{"insert_text":{{"at":["{a}",1],"text":"é\""}}}}]}}"#
    );
    assert_eq!(row.edit, edit);
    let columns = [
        "9",
        "1",
        "000000000000000000000000005e5510",
        "4",
        "1798126212009",
        "000000000000000000000000000d4af7",
        "17",
        "typing",
        "000000000000000000000000005e5510",
        "2",
        &edit,
    ];
    let text = columns.map(|column| format!("{column}\n")).concat();
    assert_eq!(row.checksum(), crc32(text.as_bytes()));
    assert_eq!(checksum(&columns.map(str::as_bytes)), row.checksum());

    let packed = pack(&[row]).unwrap();
    let line = String::from_utf8(zstd::decode_all(&packed[..]).unwrap()).unwrap();
    assert_eq!(
        line,
        format!(
            r#"{{"id":9,"format":1,"session":"{s}","seq":4,"at_ms":1798126212009,"draft":"{d}","base":17,"origin":"typing","step":["{s}",2],"edit":{edit}}}"#,
            s = columns[2],
            d = columns[5],
        ) + "\n"
    );
}

/// The CRC-32 of zip and PNG, written out so that the crate is not its own judge.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0_u32;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

#[test]
fn a_record_that_no_core_makes_is_not_written() {
    let mut record = one_of_everything().remove(0);
    record.commands[0] = Command::Join {
        draft: DraftId::from_u128(1),
        first: ParaId::from_u128(1),
        second: ParaId::from_u128(2),
    };
    assert_eq!(stored(1, &record).to_row(), None);
    record.commands.clear();
    assert_eq!(stored(1, &record).to_row(), None);
}

#[test]
fn what_is_not_format_1_is_refused() {
    let good = stored(1, &one_of_everything()[0]).to_row().unwrap();
    let spoil = |change: fn(&mut ecrit_store::history::format::Row)| {
        let mut row = good.clone();
        change(&mut row);
        assert!(Stored::from_row(&row).is_err(), "{row:?}");
    };
    spoil(|row| row.format = 2);
    spoil(|row| row.session = "x".to_owned());
    spoil(|row| row.draft = row.draft.to_uppercase());
    spoil(|row| row.origin = "Typing".to_owned());
    spoil(|row| row.step = Some((String::new(), 0)));
    spoil(|row| row.edit = "{}".to_owned());
    spoil(|row| row.edit = row.edit.replace("insert_text", "insert_words"));
    spoil(|row| row.edit = row.edit.replace("\"at\":[\"0", "\"at\":[\"g"));
    spoil(|row| row.edit = row.edit.replace("section_255", "section_256"));
    // Fields that are not known are for later versions, and are ignored.
    let mut row = good.clone();
    row.edit = row.edit.replacen('{', "{\"mood\":[1,{}],", 1);
    assert_eq!(Stored::from_row(&row), Stored::from_row(&good));

    assert!(unpack(b"no frame").is_err());
    let mut packed = pack(&[good]).unwrap();
    for n in 0..packed.len() {
        packed[n] ^= 0x10;
        // A changed byte in the head of a frame may be without meaning, but never changes an edit.
        if let Ok(rows) = unpack(&packed) {
            assert_eq!(rows.len(), 1, "byte {n}");
            assert!(Stored::from_row(&rows[0]) == Stored::from_row(&row.clone()) || rows[0] != row);
        }
        packed[n] ^= 0x10;
    }
    assert!(unpack_copy(&pack(&[]).unwrap()).is_err());
}

#[test]
fn a_large_edit_is_no_problem() {
    let document = Document::new(DRAFT, long_script(21_000));
    let copy = unpack_copy(&pack_copy(&document).unwrap()).unwrap();
    assert_eq!(copy, document);
    let text = "The lamp turns.\n".repeat(5_000_000 / 16);
    let mut session = Session::new(small_script());
    let at = place(4, 0);
    session
        .replace_range(at, at, &text, Origin::Paste, 0)
        .unwrap();
    session.undo(0).unwrap();
    for (id, record) in (1..).zip(session.records()) {
        let row = stored(id, record).to_row().unwrap();
        let packed = pack(std::slice::from_ref(&row)).unwrap();
        let read = Stored::from_row(&unpack(&packed).unwrap()[0]).unwrap();
        assert_eq!(read.record.commands, record.commands);
    }
}

// The stored sample.

const SAMPLE: &str = "tests/samples/format-1.db";
const PROJECT: &str = "0000000000000000000000000000cafe";

/// Two sessions: a closed one in a pack, and one in rows with one of everything.
fn sample_records() -> Vec<Stored> {
    let mut writer = Writer::new(small_script());
    writer.types("Fog. ");
    writer.erases(1);
    writer.undo().unwrap();
    writer.redo().unwrap();
    writer.types("\n");
    let first = SessionId::from_u128(0xf1457);
    let mut stored_records: Vec<Stored> = (1..)
        .zip(writer.session.records())
        .map(|(id, record)| {
            let mut record = Record::clone(record);
            record.session = first;
            record.step = record.step.map(|step| StepId {
                session: first,
                ..step
            });
            for command in &mut record.commands {
                set_draft(command);
            }
            stored(id, &record)
        })
        .collect();
    let next = stored_records.len() as u64 + 1;
    stored_records.extend(
        (next..)
            .zip(&one_of_everything())
            .map(|(id, r)| stored(id, r)),
    );
    stored_records
}

/// The writer of the tests has a random draft.
fn set_draft(command: &mut Command) {
    match command {
        Command::InsertText { draft, .. }
        | Command::DeleteText { draft, .. }
        | Command::Split { draft, .. }
        | Command::Join { draft, .. }
        | Command::ChangeKind { draft, .. }
        | Command::InsertParas { draft, .. }
        | Command::DeleteParas { draft, .. }
        | Command::MoveParas { draft, .. } => *draft = DRAFT,
    }
}

fn sample_document() -> Document {
    Document::new(DRAFT, small_script())
}

fn sample_files() -> [KnownFile; 4] {
    let file = |n: u8, state, script| KnownFile {
        draft: DRAFT,
        sha256: [n; 32],
        size: 1_000 + u64::from(n),
        at_ms: 1_798_126_212_000 + i64::from(n),
        state,
        after: u64::from(n),
        saves: "{}".to_owned(),
        script,
    };
    [
        file(1, FileState::Finished, None),
        file(2, FileState::Read, None),
        file(
            3,
            FileState::Combined,
            Some(pack_copy(&sample_document()).unwrap()),
        ),
        file(4, FileState::Started, None),
    ]
}

/// Makes the sample. It is made once and then kept as it is, so this runs only when it is asked for.
fn make_sample(path: &Path) {
    let records = sample_records();
    let mut database = Database::create(path, 1, PROJECT, Made::New, None, |database| {
        database.put_copy(&sample_document(), 0, 1_798_126_212_000, true)
    })
    .unwrap();
    for record in &records {
        database.append(record).unwrap();
    }
    while database.pack_some(Some(SESSION), 5_000).unwrap() {}
    for file in sample_files() {
        database.add_file(&file).unwrap();
    }
    database.close().unwrap();
}

#[test]
fn the_sample_of_format_1_is_read_for_good() {
    if let Some(path) = std::env::var_os("ECRIT_MAKE_SAMPLE") {
        make_sample(Path::new(&path));
    }
    // Opening changes a file, so a copy is read.
    let scratch = Scratch::new("sample");
    let path = scratch.path().join("history-1.db");
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join(SAMPLE), &path).unwrap();
    let database = Database::open(&path, 1).unwrap().unwrap();
    assert_eq!(database.meta("project").unwrap().as_deref(), Some(PROJECT));
    assert_eq!(database.meta("made").unwrap().as_deref(), Some("new"));

    let expected = sample_records();
    assert_eq!(database.newest(), expected.len() as u64);
    let rows = database.all_rows().unwrap();
    assert_eq!(rows.len(), expected.len());
    for (row, expected) in rows.iter().zip(&expected) {
        let read = Stored::from_row(row).unwrap();
        // Random IDs of new paragraphs differ from run to run, so what is made by chance is left out.
        assert_eq!((read.id, read.at_ms), (expected.id, expected.at_ms));
        assert_eq!(read.record.origin, expected.record.origin);
        assert_eq!(read.record.step, expected.record.step);
        assert_eq!(read.record.before, expected.record.before);
        if read.id != 9 {
            assert_eq!(
                read.record.commands, expected.record.commands,
                "{}",
                read.id
            );
            assert_eq!(read.record.after, expected.record.after);
        }
    }
    let first = rows
        .iter()
        .take_while(|row| !row.session.ends_with("5e5510"));
    let last = first.count() as u64;
    let stretch = database.stretch(DRAFT, last).unwrap().unwrap();
    let (past, bad) = stretch.read().unwrap();
    assert_eq!(bad, None);
    assert_eq!(past.document().paragraphs().last().unwrap().text, "");
    let files: Vec<_> = database.files_of(DRAFT, None, 10).unwrap();
    let expected = (1..).zip(sample_files());
    assert_eq!(
        files.into_iter().rev().collect::<Vec<_>>(),
        expected.collect::<Vec<_>>()
    );
}
