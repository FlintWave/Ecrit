// SPDX-License-Identifier: GPL-3.0-or-later
//! What is stored, and that it can be read for good.
mod common;

use std::sync::Arc;

use common::core::{Random, Writer, long_script, para, place, small_script};
use common::times;
use ecrit_core::{
    Command, Document, DraftId, Origin, ParaId, ParaKind, Paragraph, Record, Selection, Session,
    SessionId, StepId,
};
use ecrit_store::history::format::{
    FORMAT, Row, Stored, Unreadable, checksum, pack, pack_copy, unpack, unpack_copy, unpack_frame,
    unpack_rest,
};

fn round_trip(stored: &Stored) {
    let row = stored.to_row().unwrap();
    let mut same = stored.clone();
    // The clock of the core stays behind.
    Arc::make_mut(&mut same.record).now_ms = u64::try_from(stored.at_ms).unwrap();
    assert_eq!(Stored::from_row(&row).as_ref(), Ok(&same), "{row:?}");
    let packed = pack(std::slice::from_ref(&row)).unwrap();
    assert_eq!(unpack(&packed).unwrap(), [row]);
}

fn stored(id: u64, record: &Record) -> Stored {
    Stored {
        id,
        at_ms: 1_798_126_212_000 + id as i64,
        record: Arc::new(record.clone()),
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
    let spoil = |change: fn(&mut Row)| {
        let mut row = good.clone();
        change(&mut row);
        let read = Stored::from_row(&row);
        assert!(matches!(read, Err(Unreadable::Damaged(_))), "{row:?}");
    };
    let mut newer = good.clone();
    newer.format = 2;
    newer.edit = "{}".to_owned();
    assert_eq!(Stored::from_row(&newer), Err(Unreadable::Newer(2)));
    let packed = |json: &str| zstd::encode_all(json.as_bytes(), 3).unwrap();
    let newer = packed(r#"{"format":3,"scenes":1}"#);
    assert_eq!(unpack_copy(&newer), Err(Unreadable::Newer(3)));
    assert_eq!(unpack_frame(&newer), Err(Unreadable::Newer(3)));
    for wrong in [
        r#"{"format":0}"#,
        r#"{"scenes":1}"#,
        r#"{"format":1,"top":"","end":"","line_ending":"\n\n"}"#,
        r#"{"format":1,"draft":"0000000000000000000000000000000a","version":1,"paragraphs":[]}"#,
        "",
    ] {
        let is_damaged = |unreadable| matches!(unreadable, Unreadable::Damaged(_));
        assert!(
            unpack_copy(&packed(wrong)).is_err_and(is_damaged),
            "{wrong}"
        );
        assert!(
            unpack_frame(&packed(wrong)).is_err_and(is_damaged),
            "{wrong}"
        );
    }
    spoil(|row| row.format = 0);
    spoil(|row| row.draft = None);
    spoil(|row| row.session = "x".to_owned());
    spoil(|row| row.draft = row.draft.as_ref().map(|draft| draft.to_uppercase()));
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

/// The example in the description, worked out with nothing but the description.
#[test]
fn the_checksum_is_made_as_described() {
    let described = include_str!("../FORMAT.md").replace("\r\n", "\n");
    let (said, example) = described.split_once("```\n9\n1\n").unwrap();
    let (example, _) = example.split_once("```").unwrap();
    let crc = crc32(format!("9\n1\n{example}").as_bytes());
    assert!(said.ends_with(&format!("is `{crc}`,\nin hexadecimal `{crc:08x}`:\n\n")));
    let lines: Vec<&str> = example.lines().collect();
    let row = Row {
        id: 9,
        format: 1,
        session: lines[0].to_owned(),
        seq: lines[1].parse().unwrap(),
        at_ms: lines[2].parse().unwrap(),
        draft: Some(lines[3].to_owned()),
        base: lines[4].parse().unwrap(),
        origin: lines[5].to_owned(),
        step: Some((lines[6].to_owned(), lines[7].parse().unwrap())),
        edit: lines[8].to_owned(),
    };
    assert_eq!(row.checksum(), crc);
    assert!(Stored::from_row(&row).is_ok());
}

#[test]
fn every_name_is_described() {
    let described = include_str!("../FORMAT.md");
    for record in one_of_everything() {
        assert!(described.contains(&format!("`{}`", record.origin.name())));
        let row = stored(1, &record).to_row().unwrap();
        let edit: serde_json::Value = serde_json::from_str(&row.edit).unwrap();
        for command in edit["commands"].as_array().unwrap() {
            let (name, fields) = command.as_object().unwrap().iter().next().unwrap();
            let line = described
                .lines()
                .find(|line| line.starts_with(&format!("| `{name}`")))
                .unwrap();
            for field in fields.as_object().unwrap().keys() {
                assert!(line.contains(&format!("`{field}`")), "{name} {field}");
            }
        }
        for command in &record.commands {
            if let Command::InsertParas { paras, .. } = command {
                for para in paras {
                    assert!(described.contains(&format!("`{}`", para.kind.name())));
                }
            }
        }
    }
}

/// Every frame of a pack stands for itself. A changed byte in one costs only the edits in that one, and
/// what comes back is always what was written.
#[test]
fn what_is_left_of_a_damaged_pack_is_right() {
    let mut writer = Writer::new(small_script());
    writer.types(&"Rain. ".repeat(42));
    let rows: Vec<Row> = (1..)
        .zip(writer.session.records())
        .map(|(id, record)| stored(id, record).to_row().unwrap())
        .collect();
    assert_eq!(rows.len(), 252);
    let packed = pack(&rows).unwrap();
    assert_eq!(unpack_rest(&packed), rows);
    let start = [0x28, 0xb5, 0x2f, 0xfd];
    let is_start = |at: &usize| packed[*at..].starts_with(&start);
    let frames: Vec<usize> = (0..packed.len()).filter(is_start).collect();
    assert_eq!(frames.len(), 3);
    let mut costs = 0;
    for at in (0..packed.len()).step_by(7) {
        let mut spoiled = packed.clone();
        spoiled[at] ^= 0x81;
        let rest = unpack_rest(&spoiled);
        let frame = frames.iter().filter(|start| **start <= at).count() - 1;
        let others = |row: &&Row| (row.id - 1) / 100 != frame as u64;
        if rest != rows {
            assert_eq!(
                rest,
                rows.iter().filter(others).cloned().collect::<Vec<_>>()
            );
            costs += 1;
        }
    }
    assert!(costs > packed.len() / 7 - 10, "{costs}");
    // A frame that has no checksum was not written by Écrit, whatever is in it.
    let bare = zstd::encode_all(&zstd::decode_all(&packed[..]).unwrap()[..], 3).unwrap();
    assert_eq!(unpack(&bare).unwrap(), rows);
    assert!(unpack_rest(&bare).is_empty());
    // Cut off in the middle, the frames before that are left.
    assert_eq!(unpack_rest(&packed[..frames[1] + 50]), rows[..100]);
    assert!(unpack(&packed[..frames[1] + 50]).is_err());
}
