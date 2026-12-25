// SPDX-License-Identifier: GPL-3.0-or-later
//! What is stored, and that it can be read for good.
mod common;

use std::sync::Arc;

use common::core::{Random, Writer, add_part, fields, long_script, para, place, small_script};
use common::times;
use ecrit_core::{
    Command, Document, FieldChange, Origin, ParaId, ParaKind, Paragraph, PartId, Record, Selection,
    Session, SessionId, StepId,
};
use ecrit_store::history::format::{
    FORMAT, Row, Stored, Unreadable, checksum, pack, pack_copy, unpack, unpack_copy, unpack_frame,
    unpack_rest,
};
use ecrit_store::history::numbers::HIGHEST;

fn round_trip(stored: &Stored) {
    let row = stored.to_row().unwrap();
    let mut same = stored.clone();
    // The clock of the core stays behind.
    Arc::make_mut(&mut same.record).now_ms = u64::try_from(stored.at_ms).unwrap();
    assert_eq!(Stored::from_row(&row).as_ref(), Ok(&same), "{row:?}");
    let packed = pack(std::slice::from_ref(&row)).unwrap();
    assert_eq!(unpack(&packed, row.id, row.id).unwrap(), [row]);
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
        let packed = pack(&rows).unwrap();
        assert_eq!(unpack(&packed, 1, rows.len() as u64).unwrap(), rows);

        let document = writer.session.document();
        let copy = unpack_copy(&pack_copy(document).unwrap()).unwrap();
        assert_eq!(&copy, document);
        assert_eq!(copy.version(), document.version());
    }
}

const DRAFT: PartId = PartId::from_u128(0xd4af7);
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
            part: draft,
            at: place(1, 3),
            text: "“x” \n\u{0}</script>".to_owned(),
        },
        Command::DeleteText {
            part: draft,
            para: id(1),
            start: 0,
            end: 9_000_000_000,
        },
        Command::Split {
            part: draft,
            at: place(1, 0),
            new_id: id(u128::MAX),
            new_kind: ParaKind::Section(3),
        },
        Command::Join {
            part: draft,
            first: id(1),
            second: id(2),
        },
        Command::ChangeKind {
            part: draft,
            para: id(2),
            kind: ParaKind::CutText,
        },
        Command::InsertParas {
            part: draft,
            after: None,
            paras: paras.clone(),
        },
        Command::InsertParas {
            part: draft,
            after: Some(id(1)),
            paras: vec![],
        },
        Command::DeleteParas {
            part: draft,
            ids: vec![id(3), id(4)],
        },
        Command::MoveParas {
            part: draft,
            ids: vec![id(5)],
            after: None,
        },
        Command::MoveParas {
            part: draft,
            ids: vec![id(5), id(6)],
            after: Some(id(1)),
        },
        set_field("Author", FieldChange::Set("\"M\"\n\tJ é".to_owned())),
        set_field(":name", FieldChange::Remove),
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
            rest: 0,
            base: 1 << 50,
            origin,
            now_ms: 5,
            step: (origin != Origin::CoWriter).then_some(StepId {
                session: SessionId::from_u128(n as u128),
                number: HIGHEST,
            }),
            open: DRAFT,
            before: if n % 2 == 0 {
                selected.within(DRAFT)
            } else {
                Selection::cursor(place(3, n)).within(DRAFT)
            },
            after: selected.within(DRAFT),
            commands: commands[n % commands.len()..].to_vec(),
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
        rest: 0,
        base: 17,
        origin: Origin::Typing,
        now_ms: 5,
        step: Some(StepId {
            session: SESSION,
            number: 2,
        }),
        open: DRAFT,
        before: Selection {
            anchor: place(0xa, 1),
            cursor: place(0xb, 0),
        }
        .within(DRAFT),
        after: Selection::cursor(place(0xa, 2)).within(DRAFT),
        commands: vec![
            Command::Join {
                part: DRAFT,
                first: ParaId::from_u128(0xa),
                second: ParaId::from_u128(0xb),
            },
            Command::InsertText {
                part: DRAFT,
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

fn set_field(name: &str, change: FieldChange) -> Command {
    Command::SetField {
        part: DRAFT,
        name: name.to_owned(),
        change,
    }
}

/// The exact text again, for what is not in the sample that is kept in the repository.
#[test]
fn a_field_is_written_like_this() {
    let add = |after: Option<&str>| FieldChange::Add {
        text: "Mara\nJonas".to_owned(),
        after: after.map(str::to_owned),
    };
    let changes = [
        (
            FieldChange::Set("Mara".to_owned()),
            r#"{"set":"Mara"}"#.to_owned(),
        ),
        (
            add(Some("Title")),
            r#"{"add":{"text":"Mara\nJonas","after":"Title"}}"#.to_owned(),
        ),
        (
            add(None),
            r#"{"add":{"text":"Mara\nJonas","after":null}}"#.to_owned(),
        ),
        (FieldChange::Remove, r#""remove""#.to_owned()),
    ];
    let mut record = one_of_everything().remove(0);
    for (change, json) in changes {
        record.commands = vec![set_field("Author", change)];
        let row = stored(1, &record).to_row().unwrap();
        let expected =
            format!(r#""commands":[{{"set_field":{{"name":"Author","change":{json}}}}}]}}"#);
        assert!(row.edit.ends_with(&expected), "{}", row.edit);
        round_trip(&stored(1, &record));
    }
}

#[test]
fn a_full_copy_is_written_like_this() {
    let paras = vec![para(0xa, ParaKind::Note, "a")];
    let title = fields(&[("Title", "Salt\nand Water"), (":name", "")]);
    let written = |document: &Document| {
        let packed = pack_copy(document).unwrap();
        let copy = unpack_copy(&packed).unwrap();
        assert_eq!(&copy, document);
        String::from_utf8(zstd::decode_all(&packed[..]).unwrap()).unwrap()
    };
    let draft = "000000000000000000000000000d4af7";
    let paragraphs =
        r#""paragraphs":[{"id":"0000000000000000000000000000000a","kind":"note","text":"a"}]"#;
    let plain = Document::new(DRAFT, paras.clone());
    assert_eq!(
        written(&plain),
        format!(r#"{{"format":1,"draft":"{draft}","version":0,{paragraphs}}}"#)
    );
    let of_plan = Document::new_plan(DRAFT, paras).with_fields(title);
    let fields =
        r#""fields":[{"name":"Title","text":"Salt\nand Water"},{"name":":name","text":""}]"#;
    assert_eq!(
        written(&of_plan),
        format!(
            r#"{{"format":1,"draft":"{draft}","type":"plan","version":0,{fields},{paragraphs}}}"#
        )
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
        part: PartId::from_u128(1),
        first: ParaId::from_u128(1),
        second: ParaId::from_u128(2),
    };
    assert_eq!(stored(1, &record).to_row(), None);
    let itself = Document::new(DRAFT, small_script());
    record.commands = vec![add_part(&itself, None)];
    assert_eq!(stored(1, &record).to_row(), None);
    record.commands.clear();
    assert_eq!(stored(1, &record).to_row(), None);
}

/// Only the draft that is open has a place in format 1. A column that is left out in silence would be gone for good.
#[test]
fn what_is_about_more_than_the_open_draft_is_not_written() {
    let good = one_of_everything().remove(0);
    assert!(stored(1, &good).to_row().is_some());
    let other = PartId::from_u128(1);
    type Spoil = fn(&mut Record, PartId);
    let spoil: [Spoil; 4] = [
        |record, other| record.open = other,
        |record, other| record.before.part = other,
        |record, other| record.after.part = other,
        |record, _| record.rest = 1,
    ];
    for (n, spoil) in spoil.iter().enumerate() {
        let mut record = good.clone();
        spoil(&mut record, other);
        assert_eq!(stored(1, &record).to_row(), None, "{n}");
    }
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
    let with = |more: &str| {
        let id = "0000000000000000000000000000000a";
        let paragraphs = format!(r#"[{{"id":"{id}","kind":"note","text":"a"}}]"#);
        format!(r#"{{"format":1,"draft":"{id}","version":1,{more},"paragraphs":{paragraphs}}}"#)
    };
    assert!(unpack_copy(&packed(&with(r#""fields":[]"#))).is_ok());
    let newer = packed(r#"{"format":3,"scenes":1}"#);
    assert_eq!(unpack_copy(&newer), Err(Unreadable::Newer(3)));
    assert_eq!(unpack_frame(&newer), Err(Unreadable::Newer(3)));
    for wrong in [
        r#"{"format":0}"#,
        r#"{"scenes":1}"#,
        r#"{"format":1,"top":"","end":"","line_ending":"\n\n"}"#,
        r#"{"format":1,"draft":"0000000000000000000000000000000a","version":1,"paragraphs":[]}"#,
        &with(r#""type":"project""#),
        &with(r#""fields":[{"name":"a:b","text":""}]"#),
        &with(r#""fields":[{"name":"a","text":"\r"}]"#),
        &with(r#""fields":[{"name":"a","text":""},{"name":"A","text":""}]"#),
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
    spoil(|row| row.id = HIGHEST + 1);
    spoil(|row| row.seq = HIGHEST + 1);
    spoil(|row| row.base = u64::MAX);
    spoil(|row| row.step = row.step.take().map(|(session, _)| (session, HIGHEST + 1)));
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

    assert!(unpack(b"no frame", 1, 1).is_err());
    let id = good.id;
    let mut packed = pack(&[good]).unwrap();
    for n in 0..packed.len() {
        packed[n] ^= 0x10;
        // A changed byte in the head of a frame may be without meaning, but never changes an edit.
        if let Ok(rows) = unpack(&packed, id, id) {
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
        let read = Stored::from_row(&unpack(&packed, id, id).unwrap()[0]).unwrap();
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
    assert_eq!(unpack(&bare, 1, 252).unwrap(), rows);
    assert!(unpack_rest(&bare).is_empty());
    // Cut off in the middle, the frames before that are left.
    assert_eq!(unpack_rest(&packed[..frames[1] + 50]), rows[..100]);
    assert!(unpack(&packed[..frames[1] + 50], 1, 252).is_err());
}

/// A pack holds just the edits that it says. Whatever else is in there is refused at the first that differs.
#[test]
fn a_pack_with_other_edits_is_refused() {
    let mut writer = Writer::new(small_script());
    writer.types("Rain.");
    let rows: Vec<Row> = (1..)
        .zip(writer.session.records())
        .map(|(id, record)| stored(id, record).to_row().unwrap())
        .collect();
    let packed = pack(&rows).unwrap();
    assert_eq!(unpack(&packed, 1, 5).unwrap(), rows);
    let others = [(1, 4), (1, 6), (2, 5), (0, 5), (1, HIGHEST), (1, u64::MAX)];
    for (first, last) in others {
        assert!(unpack(&packed, first, last).is_err(), "{first} {last}");
    }
}

/// Packed data of a few bytes that unpacks to a great deal comes from someone who wants to fill the memory.
#[test]
fn a_few_bytes_do_not_fill_the_memory() {
    let mebi = 1 << 20;
    let frame = |data: &[u8], times: usize| {
        let mut encoder = zstd::Encoder::new(vec![], 3).unwrap();
        encoder.include_checksum(true).unwrap();
        for _ in 0..times {
            std::io::Write::write_all(&mut encoder, data).unwrap();
        }
        encoder.finish().unwrap()
    };
    let zeros = |size: usize| frame(&vec![b'\n'; mebi], size / mebi);
    // Empty lines are none, so this is just as much as may be, and then more.
    assert_eq!(unpack(&zeros(16 * mebi), 1, 0), Ok(vec![]));
    let bomb = zeros(17 * mebi);
    assert!(bomb.len() < 10_000);
    assert!(unpack(&bomb, 1, 0).is_err());
    assert!(unpack_copy(&bomb).is_err() && unpack_frame(&bomb).is_err());
    // Many that stand behind each other count together, also when it is tried to save what is left.
    let line = serde_json::to_string(&row_with(&"a".repeat(200_000))).unwrap() + "\n";
    let many = frame(line.as_bytes(), 1).repeat(400);
    assert!(many.len() < 200_000);
    assert!(unpack(&many, 1, 400).is_err());
    let rest: usize = unpack_rest(&many).iter().map(|row| row.edit.len()).sum();
    assert!((14 * mebi..=16 * mebi).contains(&rest), "{rest}");
    // Nor does looking back a long way. This says it needs 128 MB for that.
    let mut far = zstd::Encoder::new(vec![], 3).unwrap();
    far.window_log(27).unwrap();
    std::io::Write::write_all(&mut far, b"\n").unwrap();
    assert!(unpack(&far.finish().unwrap(), 1, 0).is_err());
}

fn row_with(text: &str) -> Row {
    let mut session = Session::new(small_script());
    let at = place(4, 0);
    session
        .replace_range(at, at, text, Origin::Paste, 0)
        .unwrap();
    stored(1, &session.records()[0]).to_row().unwrap()
}

/// What can be written can be read again, also when it packs far better than any script.
#[test]
fn megabytes_of_the_same_letter_come_back() {
    let row = row_with(&"a".repeat(17 << 20));
    let packed = pack(std::slice::from_ref(&row)).unwrap();
    assert!(packed.len() > (17 << 20) / 16 && packed.len() < 2 << 20);
    assert_eq!(unpack_rest(&packed).as_slice(), std::slice::from_ref(&row));
    let back = unpack(&packed, 1, 1).unwrap();
    assert!(back == [row], "it is not the same");
    // Any other program can read it too.
    let lines = zstd::decode_all(&packed[..]).unwrap();
    assert_eq!(lines.iter().filter(|byte| **byte == b'\n').count(), 1);
    // None of these two frames is large, but both together are.
    let rows = (1..=200).map(|id| Row {
        id,
        ..row_with(&"a".repeat(100_000))
    });
    let rows: Vec<Row> = rows.collect();
    assert!(unpack(&pack(&rows).unwrap(), 1, 200).unwrap() == rows);
}

/// All packs of a year are read back into the same room, so each has to be as large as what is in it allows, also
/// when it holds little.
#[test]
fn no_pack_is_smaller_than_what_is_in_it_allows() {
    for letters in [1, 1_000, 30_000] {
        let rows = (1..=300).map(|id| Row {
            id,
            ..row_with(&"a".repeat(letters))
        });
        let rows: Vec<Row> = rows.collect();
        let lines: usize = rows
            .iter()
            .map(|row| serde_json::to_string(row).unwrap().len() + 1)
            .sum();
        let packed = pack(&rows).unwrap();
        assert!(packed.len() * 32 >= lines, "{letters}: {}", packed.len());
        assert!(unpack(&packed, 1, 300).unwrap() == rows);
        assert_eq!(unpack_rest(&packed).len(), 300);
    }
}

/// Damage can look like the start of a frame, thousands of times. That takes no longer than reading.
#[test]
fn what_only_looks_like_a_frame_costs_little() {
    let start = [0x28, 0xb5, 0x2f, 0xfd, 0x04];
    let mut data = start.repeat(400_000);
    let good = pack(&[row_with("Rain.")]).unwrap();
    let begun = std::time::Instant::now();
    assert!(unpack_rest(&data).is_empty());
    assert!(begun.elapsed().as_secs() < 5);
    data.truncate(500);
    data.extend(&good);
    assert_eq!(unpack_rest(&data).len(), 1);
}
