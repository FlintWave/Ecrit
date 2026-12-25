// SPDX-License-Identifier: GPL-3.0-or-later
//! What is stored, and that it can be read for good.
mod common;

use std::sync::Arc;

use common::core::{
    PROJECT, Random, Writer, add_part, fields, long_script, para, place, small_script,
};
use common::{Story, times};
use ecrit_core::{
    Command, Document, DocumentKind, FieldChange, Fields, Origin, ParaId, ParaKind, Paragraph,
    PartId, Project, Record, Selection, Session, SessionId, StepId,
};
use ecrit_store::history::format::{
    FORMAT, Listed, Overview, Row, Stored, Unreadable, checksum, pack, pack_copy, pack_point,
    unpack, unpack_copy, unpack_frame, unpack_point, unpack_rest,
};
use ecrit_store::history::numbers::HIGHEST;
use ecrit_store::history::point::{Point, Versions};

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
        parts: vec![],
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

/// The same with every part of a project, and with edits that change several.
#[test]
fn everything_in_a_project_comes_back_as_it_was() {
    let (mut several, mut added, mut elsewhere) = (0, 0, 0);
    for seed in 0..10 * times() {
        let story = Story::new(seed, 3).with(2, 100);
        for stored in &story.records {
            round_trip(stored);
            let record = &stored.record;
            several += usize::from(!stored.parts.is_empty());
            added += usize::from(matches!(record.commands[0], Command::AddPart { .. }));
            elsewhere += usize::from(record.before.part != record.part().unwrap());
        }
        let rows: Vec<_> = story.records.iter().map(|s| s.to_row().unwrap()).collect();
        let packed = pack(&rows).unwrap();
        assert_eq!(unpack(&packed, 1, rows.len() as u64).unwrap(), rows);
        let project = story.project(story.len());
        let overview = unpack_point(&pack_point(&Overview::of(project)).unwrap()).unwrap();
        assert_eq!(overview, Overview::of(project));
        let documents = project.documents().map(|own| {
            let copy = unpack_copy(&pack_copy(own).unwrap()).unwrap();
            assert_eq!(copy.version(), own.version());
            copy
        });
        let whole = overview.clone().with(documents.collect()).unwrap();
        common::assert_is(&whole, project, "from its point");
    }
    let counts = (several, added, elsewhere);
    assert!(several > 100 && added > 30 && elsewhere > 100, "{counts:?}");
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
    let mut added = Document::new_plan(DRAFT, paras).with_fields(fields(&[("Title", "Salt")]));
    let mut adds = vec![];
    for copied_from in [None, Some(PartId::from_u128(3))] {
        adds.push(add_part(&added, copied_from));
        added = Document::new(DRAFT, small_script());
    }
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
    for command in adds {
        let mut record = records[0].clone();
        (record.base, record.commands) = (0, vec![command]);
        records.push(record);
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
        "0",
        "1798126212009",
        "000000000000000000000000000d4af7",
        "17",
        "typing",
        "000000000000000000000000005e5510",
        "2",
        "",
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
            r#"{{"id":9,"format":1,"session":"{s}","seq":4,"at_ms":1798126212009,"part":"{d}","base":17,"origin":"typing","step":["{s}",2],"edit":{edit}}}"#,
            s = columns[2],
            d = columns[6],
        ) + "\n"
    );
}

/// What is only there when more than the open draft is changed, or something is selected in another document.
#[test]
fn an_edit_of_several_parts_is_written_like_this() {
    let (plan, other) = (PartId::from_u128(0x91a), PartId::from_u128(0x07e));
    let mut first = one_of_everything().remove(0);
    first.commands = vec![Command::Join {
        part: DRAFT,
        first: ParaId::from_u128(0xa),
        second: ParaId::from_u128(0xb),
    }];
    let a = "0000000000000000000000000000000a";
    let selected = Selection::cursor(place(0xa, 1));
    (first.rest, first.origin) = (1, Origin::Menu);
    (first.before, first.after) = (selected.within(plan), selected.within(DRAFT));
    let mut second = first.clone();
    (second.seq, second.rest) = (first.seq + 1, 0);
    second.commands = vec![Command::Join {
        part: plan,
        first: ParaId::from_u128(0xa),
        second: ParaId::from_u128(0xb),
    }];
    second.open = other;
    first.open = other;
    let edit = [first, second].map(Arc::new);
    let stored = Stored::of_edit(9, 1_798_126_212_009, &edit);
    assert_eq!(stored[0].edit(), (9, 10));
    assert_eq!(stored[1].edit(), (9, 10));
    assert_eq!(stored[1].changes(), [DRAFT, plan]);
    let (d, p, o) = (DRAFT.to_string(), plan.to_string(), other.to_string());
    let commands = r#""commands":[{"join":{"first":"0000000000000000000000000000000a","second":"0000000000000000000000000000000b"}}]"#;
    let expected = [
        format!(
            r#"{{"before":["{a}",1],"before_in":"{p}","after":["{a}",1],"parts":["{d}","{p}"],{commands}}}"#
        ),
        format!(
            r#"{{"before":["{a}",1],"after":["{a}",1],"after_in":"{d}","parts":["{d}","{p}"],{commands}}}"#
        ),
    ];
    for (n, stored) in stored.iter().enumerate() {
        round_trip(stored);
        let row = stored.to_row().unwrap();
        assert_eq!(row.edit, expected[n]);
        assert_eq!((row.rest, row.open.as_ref()), (1 - n as u32, Some(&o)));
        let packed = pack(&[row]).unwrap();
        let line = String::from_utf8(zstd::decode_all(&packed[..]).unwrap()).unwrap();
        let seq = if n == 0 {
            r#""seq":0,"rest":1,"at_ms""#
        } else {
            r#""seq":1,"at_ms""#
        };
        assert!(line.contains(seq), "{line}");
        assert!(
            line.contains(&format!(r#"],"open":"{o}","edit":"#)),
            "{line}"
        );
    }
}

/// The exact text of a part that is added.
#[test]
fn a_part_is_added_like_this() {
    let paras = vec![para(0xa, ParaKind::Note, "a")];
    let paragraphs =
        r#""paragraphs":[{"id":"0000000000000000000000000000000a","kind":"note","text":"a"}]"#;
    let draft = Document::new(DRAFT, paras.clone());
    let plan = Document::new_plan(DRAFT, paras).with_fields(fields(&[("Title", "Salt")]));
    let from = "00000000000000000000000000000003";
    for (document, copied_from, json) in [
        (
            draft,
            Some(PartId::from_u128(3)),
            format!(r#"{{{paragraphs},"copied_from":"{from}"}}"#),
        ),
        (
            plan,
            None,
            format!(
                r#"{{"type":"plan","fields":[{{"name":"Title","text":"Salt"}}],{paragraphs},"copied_from":null}}"#
            ),
        ),
    ] {
        let mut record = one_of_everything().remove(0);
        (record.base, record.commands) = (0, vec![add_part(&document, copied_from)]);
        let row = stored(1, &record).to_row().unwrap();
        let expected = format!(r#""commands":[{{"add_part":{json}}}]}}"#);
        assert!(row.edit.ends_with(&expected), "{}", row.edit);
        round_trip(&stored(1, &record));
    }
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
        format!(r#"{{"format":1,"part":"{draft}","version":0,{paragraphs}}}"#)
    );
    let of_plan = Document::new_plan(DRAFT, paras).with_fields(title);
    let fields =
        r#""fields":[{"name":"Title","text":"Salt\nand Water"},{"name":":name","text":""}]"#;
    assert_eq!(
        written(&of_plan),
        format!(
            r#"{{"format":1,"part":"{draft}","type":"plan","version":0,{fields},{paragraphs}}}"#
        )
    );
}

#[test]
fn a_point_is_written_like_this() {
    let paras = vec![para(0xa, ParaKind::Note, "a")];
    let mut project = Project::new(PROJECT, Fields::default());
    let text = |project: &Project| {
        let packed = pack_point(&Overview::of(project)).unwrap();
        String::from_utf8(zstd::decode_all(&packed[..]).unwrap()).unwrap()
    };
    let p = PROJECT.to_string();
    assert_eq!(
        text(&project),
        format!(r#"{{"format":1,"part":"{p}","version":0,"documents":[]}}"#)
    );
    let plan = PartId::from_u128(0x91a);
    let name = Command::SetField {
        part: PROJECT,
        name: ":name".to_owned(),
        change: FieldChange::Add {
            text: "Salt".to_owned(),
            after: None,
        },
    };
    let commands = [
        add_part(&Document::new(DRAFT, paras.clone()), None),
        add_part(&Document::new_plan(plan, paras), None),
        name,
    ];
    project.apply_all(&commands).unwrap();
    let fields = r#""fields":[{"name":":name","text":"Salt"}]"#;
    let documents = format!(
        r#""documents":[{{"part":"{plan}","type":"plan","version":1}},{{"part":"{DRAFT}","version":1}}]"#
    );
    assert_eq!(
        text(&project),
        format!(r#"{{"format":1,"part":"{p}","version":1,{fields},{documents}}}"#)
    );
}

/// A draft that nobody has touched for years does not cost anything at a point but its line in the list.
#[test]
fn a_point_has_copies_only_of_what_has_changed() {
    let story = Story::new(1, 30);
    let mut project = story.project(0).clone();
    let first = Point::of(&project, story.drafts[0], 0, 0, None).unwrap();
    assert!(first.row.starts && first.copies.len() == 31);
    let known = project.versions();
    let nothing = Point::of(&project, story.drafts[0], 1, 0, Some(&known)).unwrap();
    assert!(!nothing.row.starts && nothing.copies.is_empty());
    let change = |part| Command::SetField {
        part,
        name: "Title".to_owned(),
        change: FieldChange::Set("Rain".to_owned()),
    };
    project.apply(&change(story.drafts[7])).unwrap();
    let one = Point::of(&project, story.drafts[0], 2, 0, Some(&known)).unwrap();
    let copied: Vec<_> = one
        .copies
        .iter()
        .map(|own| (own.part, own.version))
        .collect();
    assert_eq!(copied, [(story.drafts[7], 2)]);
    assert_eq!(
        one.copies[0].document().as_ref(),
        Ok(project.document(story.drafts[7]).unwrap())
    );
    let list = one.row.data.len();
    assert!(list < 31 * 35, "{list} bytes for the list");
    // What nobody knows of gets one too.
    let known: Versions = known
        .into_iter()
        .filter(|(part, _)| *part != story.drafts[3])
        .collect();
    let two = Point::of(&project, story.drafts[0], 2, 0, Some(&known)).unwrap();
    assert_eq!(two.copies.len(), 2);
}

/// A list and documents that do not belong together make no project.
#[test]
fn a_point_only_takes_the_documents_that_it_lists() {
    let story = Story::new(2, 2).with(1, 60);
    let project = story.project(story.len());
    let overview = Overview::of(project);
    let documents: Vec<Document> = project.documents().cloned().collect();
    assert!(overview.clone().with(documents.clone()).is_some());
    let spoil: [fn(&mut Vec<Document>, &Story); 4] = [
        |documents, _| drop(documents.pop()),
        |documents, _| documents.push(Document::new(PartId::from_u128(1), small_script())),
        |documents, story| {
            let changed = documents.iter_mut().find_map(|own| {
                let old = story.project(0).document(own.part())?;
                (old.version() != own.version()).then_some((own, old))
            });
            let (own, old) = changed.unwrap();
            *own = old.clone();
        },
        |documents, _| {
            let own = &documents[0];
            let kind = match own.kind() {
                DocumentKind::Draft => DocumentKind::Plan,
                DocumentKind::Plan => DocumentKind::Draft,
            };
            let paras = own.paragraphs().iter().map(|para| (**para).clone());
            let (part, fields) = (own.part(), own.fields().clone());
            let other = Document::restore(part, kind, own.version(), fields, paras.collect());
            documents[0] = other.unwrap();
        },
    ];
    for (n, spoil) in spoil.into_iter().enumerate() {
        let mut documents = documents.clone();
        spoil(&mut documents, &story);
        assert!(overview.clone().with(documents).is_none(), "{n}");
    }
    let mut twice = overview.clone();
    twice.documents.push(Listed {
        ..twice.documents[0]
    });
    let packed = pack_point(&twice).unwrap();
    assert!(matches!(unpack_point(&packed), Err(Unreadable::Damaged(_))));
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
    record.commands.clear();
    assert_eq!(stored(1, &record).to_row(), None);
}

/// A record of an edit of several parts says which one of them it is. What contradicts itself could not be put
/// together again.
#[test]
fn a_record_that_does_not_fit_its_edit_is_not_written_and_not_read() {
    let record = one_of_everything().remove(0);
    let [one, two] = [1, 2].map(PartId::from_u128);
    let with = |id: u64, rest: u32, parts: &[PartId]| {
        let mut record = record.clone();
        record.rest = rest;
        Stored {
            parts: parts.to_vec(),
            ..stored(id, &record)
        }
    };
    for (id, rest, parts) in [
        (1, 0, vec![]),
        (3, 0, vec![one, two, DRAFT]),
        (2, 1, vec![one, DRAFT, two]),
        (1, 2, vec![DRAFT, one, two]),
    ] {
        round_trip(&with(id, rest, &parts));
    }
    for (id, rest, parts) in [
        // An edit of one part is one record, and does not name it.
        (1, 1, vec![]),
        (1, 0, vec![DRAFT]),
        // It is another one of them, or none.
        (3, 1, vec![one, two, DRAFT]),
        (3, 0, vec![one, DRAFT, two]),
        (3, 3, vec![DRAFT, one, two]),
        (3, u32::MAX, vec![DRAFT, one, two]),
        (3, 0, vec![one, two]),
        // One part twice.
        (3, 0, vec![one, one, DRAFT]),
        (3, 0, vec![DRAFT, one, DRAFT]),
        // There are no numbers before the first.
        (2, 0, vec![one, two, DRAFT]),
    ] {
        let stored = with(id, rest, &parts);
        assert_eq!(stored.to_row(), None, "{id} {rest} {parts:?}");
        // The same in a file.
        let mut row = with(1, 0, &[]).to_row().unwrap();
        (row.id, row.rest) = (id, rest);
        let listed: Vec<String> = parts.iter().map(|part| format!("\"{part}\"")).collect();
        let listed = format!("\"parts\":[{}],\"commands\"", listed.join(","));
        row.edit = row.edit.replacen("\"commands\"", &listed, 1);
        let read = Stored::from_row(&row);
        assert!(matches!(read, Err(Unreadable::Damaged(_))), "{row:?}");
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
        format!(r#"{{"format":1,"part":"{id}","version":1,{more},"paragraphs":{paragraphs}}}"#)
    };
    assert!(unpack_copy(&packed(&with(r#""fields":[]"#))).is_ok());
    let newer = packed(r#"{"format":3,"scenes":1}"#);
    assert_eq!(unpack_copy(&newer), Err(Unreadable::Newer(3)));
    assert_eq!(unpack_frame(&newer), Err(Unreadable::Newer(3)));
    assert_eq!(unpack_point(&newer), Err(Unreadable::Newer(3)));
    let point = |more: &str| {
        let project = PROJECT.to_string();
        format!(r#"{{"format":1,"part":"{project}","version":1,{more}}}"#)
    };
    let listed = |part: PartId, more: &str| format!(r#""documents":[{{"part":"{part}"{more}}}]"#);
    let good_point = point(&listed(DRAFT, r#","version":2"#));
    assert!(unpack_point(&packed(&good_point)).is_ok());
    for wrong in [
        point(r#""paragraphs":[]"#),
        point(&listed(DRAFT, "")),
        point(&listed(DRAFT, r#","version":9007199254740992"#)),
        point(&listed(DRAFT, r#","type":"project","version":2"#)),
        point(&listed(PROJECT, r#","version":2"#)),
        good_point.replace(r#""version":1,"#, r#""version":9007199254740992,"#),
        good_point.replace(
            r#""version":1,"#,
            r#""version":1,"fields":[{"name":"","text":""}],"#,
        ),
    ] {
        let read = unpack_point(&packed(&wrong));
        assert!(matches!(read, Err(Unreadable::Damaged(_))), "{wrong}");
    }
    for wrong in [
        r#"{"format":0}"#,
        r#"{"scenes":1}"#,
        r#"{"format":1,"top":"","end":"","line_ending":"\n\n"}"#,
        r#"{"format":1,"part":"0000000000000000000000000000000a","version":1,"paragraphs":[]}"#,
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
        assert!(
            unpack_point(&packed(wrong)).is_err_and(is_damaged),
            "{wrong}"
        );
    }
    spoil(|row| row.format = 0);
    spoil(|row| row.id = HIGHEST + 1);
    spoil(|row| row.seq = HIGHEST + 1);
    spoil(|row| row.base = u64::MAX);
    spoil(|row| row.step = row.step.take().map(|(session, _)| (session, HIGHEST + 1)));
    spoil(|row| row.part.clear());
    spoil(|row| row.open = Some("x".to_owned()));
    spoil(|row| row.edit = row.edit.replacen('{', "{\"before_in\":\"x\",", 1));
    spoil(|row| row.edit = row.edit.replacen('{', "{\"after_in\":\"x\",", 1));
    spoil(|row| row.edit = row.edit.replacen('{', "{\"parts\":[\"x\"],", 1));
    spoil(|row| row.session = "x".to_owned());
    spoil(|row| row.part = row.part.to_uppercase());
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
    assert_eq!(lines[9], "");
    let row = Row {
        id: 9,
        format: 1,
        session: lines[0].to_owned(),
        seq: lines[1].parse().unwrap(),
        rest: lines[2].parse().unwrap(),
        at_ms: lines[3].parse().unwrap(),
        part: lines[4].to_owned(),
        base: lines[5].parse().unwrap(),
        origin: lines[6].to_owned(),
        step: Some((lines[7].to_owned(), lines[8].parse().unwrap())),
        open: None,
        edit: lines[10].to_owned(),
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
    // There can be thousands of copies and points, so each has less room of its own.
    let blank = |size: usize| {
        let mut blank = vec![b' '; size];
        let project = PROJECT.to_string();
        let point = format!(r#"{{"format":1,"part":"{project}","version":1,"documents":[]}}"#);
        blank.extend(point.as_bytes());
        frame(&blank, 1)
    };
    assert!(unpack_point(&blank(100)).is_ok());
    assert!(blank(mebi).len() * 32 < mebi);
    assert!(unpack_point(&blank(mebi)).is_err());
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
