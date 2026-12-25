// SPDX-License-Identifier: GPL-3.0-or-later
//! Format 1: how edits and full copies are written down. `FORMAT.md` describes it for people.
//!
//! What was written once has to be read for good. So nothing here follows from the types of the core:
//! they are spelled out again, and a change there does not reach the disk by itself.

use std::fmt;
use std::io::Read;

use ecrit_core::{
    Command, Document, DraftId, Origin, ParaId, ParaKind, Paragraph, Place, Record, Selection,
    SessionId, StepId,
};
use serde::{Deserialize, Serialize};

/// The number of this format.
pub const FORMAT: u16 = 1;

/// Something on the disk cannot be read as format 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unreadable(pub &'static str);

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Unreadable {}

type Parsed<T> = Result<T, Unreadable>;

/// An edit as it is stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stored {
    /// Its number in the history, from 1. Numbers go up by one with every edit, for as long as the
    /// project exists.
    pub id: u64,
    /// The time of day when it was made, in milliseconds since 1970 (UTC).
    pub at_ms: i64,
    /// The clock of the core is not stored. A record that is read back has the time of day there.
    pub record: Record,
}

/// The columns of a stored edit, without its checksum. A pack holds them as JSON, one edit in a line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub id: u64,
    pub format: u16,
    pub session: String,
    pub seq: u64,
    pub at_ms: i64,
    pub draft: String,
    pub base: u64,
    pub origin: String,
    /// The session and the number of the step.
    pub step: Option<(String, u64)>,
    #[serde(with = "raw")]
    pub edit: String,
}

/// JSON that stands in other JSON as it is.
mod raw {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error, ser};
    use serde_json::value::RawValue;

    pub fn serialize<S: Serializer>(text: &str, serializer: S) -> Result<S::Ok, S::Error> {
        let raw: &RawValue = serde_json::from_str(text).map_err(ser::Error::custom)?;
        raw.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
        let raw = <&RawValue>::deserialize(deserializer).map_err(D::Error::custom)?;
        Ok(raw.get().to_owned())
    }
}

/// `["8c1f…", 5]`: a paragraph and a number of code points from its start.
#[derive(Serialize, Deserialize)]
struct PlaceJson(String, usize);

/// A place when nothing is selected, and otherwise both ends.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum SelectionJson {
    Cursor(PlaceJson),
    Range {
        anchor: PlaceJson,
        cursor: PlaceJson,
    },
}

#[derive(Serialize, Deserialize)]
struct ParagraphJson {
    id: String,
    kind: String,
    text: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CommandJson {
    InsertText {
        at: PlaceJson,
        text: String,
    },
    DeleteText {
        paragraph: String,
        start: usize,
        end: usize,
    },
    Split {
        at: PlaceJson,
        new_id: String,
        new_kind: String,
    },
    Join {
        first: String,
        second: String,
    },
    ChangeKind {
        paragraph: String,
        kind: String,
    },
    InsertParagraphs {
        after: Option<String>,
        paragraphs: Vec<ParagraphJson>,
    },
    DeleteParagraphs {
        ids: Vec<String>,
    },
    MoveParagraphs {
        ids: Vec<String>,
        after: Option<String>,
    },
}

#[derive(Serialize, Deserialize)]
struct EditJson {
    before: SelectionJson,
    after: SelectionJson,
    commands: Vec<CommandJson>,
}

#[derive(Serialize, Deserialize)]
struct CopyJson {
    format: u16,
    draft: String,
    version: u64,
    paragraphs: Vec<ParagraphJson>,
}

impl Stored {
    /// The columns to store. `None` for a record that no core makes: one with commands for another draft
    /// than its first, or without any.
    pub fn to_row(&self) -> Option<Row> {
        let record = &self.record;
        let draft = record.commands.first()?.draft();
        if record
            .commands
            .iter()
            .any(|command| command.draft() != draft)
        {
            return None;
        }
        let edit = EditJson {
            before: selection_out(record.before),
            after: selection_out(record.after),
            commands: record.commands.iter().map(command_out).collect(),
        };
        let step = record.step;
        Some(Row {
            id: self.id,
            format: record.format,
            session: record.session.to_string(),
            seq: record.seq,
            at_ms: self.at_ms,
            draft: draft.to_string(),
            base: record.base,
            origin: record.origin.name().to_owned(),
            step: step.map(|step| (step.session.to_string(), step.number)),
            edit: json(&edit),
        })
    }

    pub fn from_row(row: &Row) -> Parsed<Self> {
        if row.format != FORMAT {
            return Err(Unreadable("An edit is of a format that is not known."));
        }
        let draft = id::<DraftId>(&row.draft)?;
        let edit: EditJson = parse(row.edit.as_bytes())?;
        let commands = edit.commands.into_iter();
        let commands = commands.map(|command| command_in(command, draft));
        let step = match &row.step {
            Some((session, number)) => Some(StepId {
                session: id(session)?,
                number: *number,
            }),
            None => None,
        };
        let origin = Origin::from_name(&row.origin);
        let record = Record {
            format: row.format,
            session: id::<SessionId>(&row.session)?,
            seq: row.seq,
            base: row.base,
            origin: origin.ok_or(Unreadable("An edit is of an origin that is not known."))?,
            now_ms: u64::try_from(row.at_ms).unwrap_or_default(),
            step,
            before: selection_in(edit.before)?,
            after: selection_in(edit.after)?,
            commands: commands.collect::<Parsed<_>>()?,
        };
        Ok(Self {
            id: row.id,
            at_ms: row.at_ms,
            record,
        })
    }
}

impl Row {
    /// What the checksum of the row is made over: every column before it.
    pub fn checksum(&self) -> u32 {
        let (session, number) = match &self.step {
            Some((session, number)) => (session.as_str(), number.to_string()),
            None => ("", String::new()),
        };
        checksum(&[
            self.id.to_string().as_bytes(),
            self.format.to_string().as_bytes(),
            self.session.as_bytes(),
            self.seq.to_string().as_bytes(),
            self.at_ms.to_string().as_bytes(),
            self.draft.as_bytes(),
            self.base.to_string().as_bytes(),
            self.origin.as_bytes(),
            session.as_bytes(),
            number.as_bytes(),
            self.edit.as_bytes(),
        ])
    }
}

/// CRC-32 over the columns of a row, each followed by a line feed. Whole numbers are written in decimal,
/// and a column without a value is empty.
pub fn checksum(columns: &[&[u8]]) -> u32 {
    let mut hasher = crc32fast::Hasher::new();
    for column in columns {
        hasher.update(column);
        hasher.update(b"\n");
    }
    hasher.finalize()
}

/// Packs edits: one JSON object in a line, compressed.
pub fn pack(rows: &[Row]) -> Parsed<Vec<u8>> {
    let mut lines = Vec::new();
    for row in rows {
        serde_json::to_writer(&mut lines, row).map_err(|_| Unreadable("An edit is no JSON."))?;
        lines.push(b'\n');
    }
    compress(&lines)
}

pub fn unpack(data: &[u8]) -> Parsed<Vec<Row>> {
    let lines = decompress(data)?;
    let lines = lines.split(|byte| *byte == b'\n');
    lines.filter(|line| !line.is_empty()).map(parse).collect()
}

/// A full copy of the script with its IDs, compressed.
pub fn pack_copy(document: &Document) -> Parsed<Vec<u8>> {
    let paragraphs = document.paragraphs().iter();
    let copy = CopyJson {
        format: FORMAT,
        draft: document.draft().to_string(),
        version: document.version(),
        paragraphs: paragraphs.map(|para| paragraph_out(para)).collect(),
    };
    compress(json(&copy).as_bytes())
}

pub fn unpack_copy(data: &[u8]) -> Parsed<Document> {
    let copy: CopyJson = parse(&decompress(data)?)?;
    if copy.format != FORMAT {
        return Err(Unreadable("A full copy is of a format that is not known."));
    }
    let paragraphs = copy.paragraphs.into_iter().map(paragraph_in);
    let paragraphs = paragraphs.collect::<Parsed<_>>()?;
    let document = Document::restore(id(&copy.draft)?, copy.version, paragraphs);
    document.ok_or(Unreadable("A full copy is no script."))
}

/// Level 3 packs a session of 3,000 edits in a few milliseconds. The frame has a checksum of its own.
fn compress(data: &[u8]) -> Parsed<Vec<u8>> {
    let failed = |_| Unreadable("Compressing failed.");
    let mut encoder = zstd::Encoder::new(Vec::new(), 3).map_err(failed)?;
    encoder.include_checksum(true).map_err(failed)?;
    encoder.include_contentsize(true).map_err(failed)?;
    std::io::Write::write_all(&mut encoder, data).map_err(failed)?;
    encoder.finish().map_err(failed)
}

/// Nothing that Écrit packs is larger than this. A damaged number must not fill the memory.
const LARGEST: u64 = 1 << 30;

fn decompress(data: &[u8]) -> Parsed<Vec<u8>> {
    let failed = |_| Unreadable("Packed data is damaged.");
    let mut decoder = zstd::Decoder::new(data).map_err(failed)?;
    let mut out = Vec::new();
    let read = decoder.by_ref().take(LARGEST).read_to_end(&mut out);
    if read.map_err(failed)? as u64 >= LARGEST {
        return Err(Unreadable(
            "Packed data is larger than anything Écrit packs.",
        ));
    }
    Ok(out)
}

/// Everything written here has text for keys and holds nothing that JSON cannot say.
fn json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

fn parse<'a, T: Deserialize<'a>>(text: &'a [u8]) -> Parsed<T> {
    serde_json::from_slice(text)
        .map_err(|_| Unreadable("An edit or a copy is not what was written."))
}

fn id<T: std::str::FromStr>(text: &str) -> Parsed<T> {
    text.parse().map_err(|_| Unreadable("An ID is none."))
}

fn kind(name: &str) -> Parsed<ParaKind> {
    ParaKind::from_name(name).ok_or(Unreadable("A paragraph is of a kind that is not known."))
}

fn place_out(place: Place) -> PlaceJson {
    PlaceJson(place.para.to_string(), place.at)
}

fn place_in(PlaceJson(para, at): PlaceJson) -> Parsed<Place> {
    Ok(Place {
        para: id(&para)?,
        at,
    })
}

fn selection_out(selection: Selection) -> SelectionJson {
    let cursor = place_out(selection.cursor);
    if selection.anchor == selection.cursor {
        SelectionJson::Cursor(cursor)
    } else {
        SelectionJson::Range {
            anchor: place_out(selection.anchor),
            cursor,
        }
    }
}

fn selection_in(selection: SelectionJson) -> Parsed<Selection> {
    match selection {
        SelectionJson::Cursor(cursor) => Ok(Selection::cursor(place_in(cursor)?)),
        SelectionJson::Range { anchor, cursor } => Ok(Selection {
            anchor: place_in(anchor)?,
            cursor: place_in(cursor)?,
        }),
    }
}

fn paragraph_out(para: &Paragraph) -> ParagraphJson {
    ParagraphJson {
        id: para.id.to_string(),
        kind: para.kind.name().into_owned(),
        text: para.text.clone(),
    }
}

fn paragraph_in(para: ParagraphJson) -> Parsed<Paragraph> {
    Ok(Paragraph {
        id: id(&para.id)?,
        kind: kind(&para.kind)?,
        text: para.text,
    })
}

fn command_out(command: &Command) -> CommandJson {
    let ids = |ids: &[ParaId]| ids.iter().map(ParaId::to_string).collect();
    match command {
        Command::InsertText { at, text, .. } => CommandJson::InsertText {
            at: place_out(*at),
            text: text.clone(),
        },
        Command::DeleteText {
            para, start, end, ..
        } => CommandJson::DeleteText {
            paragraph: para.to_string(),
            start: *start,
            end: *end,
        },
        Command::Split {
            at,
            new_id,
            new_kind,
            ..
        } => CommandJson::Split {
            at: place_out(*at),
            new_id: new_id.to_string(),
            new_kind: new_kind.name().into_owned(),
        },
        Command::Join { first, second, .. } => CommandJson::Join {
            first: first.to_string(),
            second: second.to_string(),
        },
        Command::ChangeKind { para, kind, .. } => CommandJson::ChangeKind {
            paragraph: para.to_string(),
            kind: kind.name().into_owned(),
        },
        Command::InsertParas { after, paras, .. } => CommandJson::InsertParagraphs {
            after: after.map(|id| id.to_string()),
            paragraphs: paras.iter().map(paragraph_out).collect(),
        },
        Command::DeleteParas { ids: gone, .. } => CommandJson::DeleteParagraphs { ids: ids(gone) },
        Command::MoveParas {
            ids: moved, after, ..
        } => CommandJson::MoveParagraphs {
            ids: ids(moved),
            after: after.map(|id| id.to_string()),
        },
    }
}

fn command_in(command: CommandJson, draft: DraftId) -> Parsed<Command> {
    let ids = |ids: Vec<String>| {
        ids.iter()
            .map(|text| id(text))
            .collect::<Parsed<Vec<ParaId>>>()
    };
    let after = |after: Option<String>| after.map(|text| id(&text)).transpose();
    Ok(match command {
        CommandJson::InsertText { at, text } => Command::InsertText {
            draft,
            at: place_in(at)?,
            text,
        },
        CommandJson::DeleteText {
            paragraph,
            start,
            end,
        } => Command::DeleteText {
            draft,
            para: id(&paragraph)?,
            start,
            end,
        },
        CommandJson::Split {
            at,
            new_id,
            new_kind,
        } => Command::Split {
            draft,
            at: place_in(at)?,
            new_id: id(&new_id)?,
            new_kind: kind(&new_kind)?,
        },
        CommandJson::Join { first, second } => Command::Join {
            draft,
            first: id(&first)?,
            second: id(&second)?,
        },
        CommandJson::ChangeKind {
            paragraph,
            kind: name,
        } => Command::ChangeKind {
            draft,
            para: id(&paragraph)?,
            kind: kind(&name)?,
        },
        CommandJson::InsertParagraphs {
            after: above,
            paragraphs,
        } => Command::InsertParas {
            draft,
            after: after(above)?,
            paras: paragraphs
                .into_iter()
                .map(paragraph_in)
                .collect::<Parsed<_>>()?,
        },
        CommandJson::DeleteParagraphs { ids: gone } => Command::DeleteParas {
            draft,
            ids: ids(gone)?,
        },
        CommandJson::MoveParagraphs {
            ids: moved,
            after: above,
        } => Command::MoveParas {
            draft,
            ids: ids(moved)?,
            after: after(above)?,
        },
    })
}
