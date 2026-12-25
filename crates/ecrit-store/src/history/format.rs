// SPDX-License-Identifier: GPL-3.0-or-later
//! Format 1: how edits, points and full copies are written down. `FORMAT.md` describes it for people.
//!
//! What was written once has to be read for good. So nothing here follows from the types of the core:
//! they are spelled out again, and a change there does not reach the disk by itself.

use std::fmt;
use std::io::Read;
use std::sync::Arc;

use ecrit_core::fountain::Frame;
use ecrit_core::{
    Command, Document, DocumentKind, Field, FieldChange, Fields, Origin, ParaId, ParaKind,
    Paragraph, PartId, Place, Project, Record, Selection, SessionId, StepId,
};
use serde::{Deserialize, Serialize};

use super::numbers::HIGHEST;

/// The number of this format.
pub const FORMAT: u16 = 1;

/// Something on the disk cannot be read as format 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// It is whole, and of a later format, the one with this number.
    Newer(u16),
    Damaged(&'static str),
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Newer(format) => write!(f, "This is of format {format}, which is not known."),
            Self::Damaged(what) => f.write_str(what),
        }
    }
}

impl std::error::Error for Unreadable {}

type Parsed<T> = Result<T, Unreadable>;

/// An edit as it is stored, or the piece of one that is about one part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stored {
    /// Its number in the history, from 1. Numbers go up by one with every edit, for as long as the
    /// project exists.
    pub id: u64,
    /// The time of day when it was made, in milliseconds since 1970 (UTC).
    pub at_ms: i64,
    /// The parts of an edit that changes several, in the order of its records. Nothing for any other.
    pub parts: Vec<PartId>,
    /// As the session has it, which may be long. The clock of the core is not stored, and a record that is
    /// read back has the time of day there.
    pub record: Arc<Record>,
}

/// The columns of a stored edit, without its checksum. A pack holds them as JSON, one edit in a line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub id: u64,
    pub format: u16,
    pub session: String,
    pub seq: u64,
    /// So many records of the same edit come after this one.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rest: u32,
    pub at_ms: i64,
    pub part: String,
    pub base: u64,
    pub origin: String,
    /// The session and the number of the step.
    pub step: Option<(String, u64)>,
    /// The draft that was open, if it was not this part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
    #[serde(with = "raw")]
    pub edit: String,
}

fn is_zero(number: &u32) -> bool {
    *number == 0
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
    SetField {
        name: String,
        change: ChangeJson,
    },
    AddPart {
        /// Left out for a draft.
        #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
        kind: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        fields: Vec<FieldJson>,
        paragraphs: Vec<ParagraphJson>,
        copied_from: Option<String>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ChangeJson {
    Set(String),
    Add { text: String, after: Option<String> },
    Remove,
}

#[derive(Serialize, Deserialize)]
struct FieldJson {
    name: String,
    text: String,
}

#[derive(Serialize, Deserialize)]
struct EditJson {
    before: SelectionJson,
    /// The documents that the selections are in, where that is not the part of the record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    before_in: Option<String>,
    after: SelectionJson,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    after_in: Option<String>,
    /// See [`Stored::parts`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    parts: Vec<String>,
    commands: Vec<CommandJson>,
}

#[derive(Serialize, Deserialize)]
struct CopyJson {
    format: u16,
    part: String,
    /// Left out for a draft.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    kind: Option<String>,
    version: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    fields: Vec<FieldJson>,
    paragraphs: Vec<ParagraphJson>,
}

#[derive(Serialize, Deserialize)]
struct PointJson {
    format: u16,
    part: String,
    version: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    fields: Vec<FieldJson>,
    documents: Vec<ListedJson>,
}

#[derive(Serialize, Deserialize)]
struct ListedJson {
    part: String,
    /// Left out for a draft.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    kind: Option<String>,
    version: u64,
}

#[derive(Serialize, Deserialize)]
struct FrameJson {
    format: u16,
    top: String,
    end: String,
    line_ending: String,
}

/// All that is looked at before it is clear that the rest can be understood.
#[derive(Deserialize)]
struct FormatJson {
    format: u16,
}

impl Stored {
    /// The records of one edit, which get numbers from `first` on.
    pub fn of_edit(first: u64, at_ms: i64, edit: &[Arc<Record>]) -> Vec<Self> {
        let parts: Vec<PartId> = match edit {
            [_] => vec![],
            pieces => pieces.iter().filter_map(|piece| piece.part()).collect(),
        };
        let numbered = edit.iter().zip(first..);
        let stored = numbered.map(|(record, id)| Self {
            id,
            at_ms,
            parts: parts.clone(),
            record: Arc::clone(record),
        });
        stored.collect()
    }

    /// The numbers of the first and the last record of the edit that this one belongs to.
    pub fn edit(&self) -> (u64, u64) {
        let rest = u64::from(self.record.rest);
        let before = (self.parts.len() as u64).saturating_sub(1 + rest);
        (self.id.saturating_sub(before), self.id + rest)
    }

    /// The parts that the whole edit changes.
    pub fn changes(&self) -> Vec<PartId> {
        match self.parts.is_empty() {
            true => self.record.part().into_iter().collect(),
            false => self.parts.clone(),
        }
    }

    /// The columns to store. `None` for a record that no session makes, because it could not be read again.
    pub fn to_row(&self) -> Option<Row> {
        let record = &self.record;
        let part = record.part()?;
        let is_of_it = |command: &Command| command.part() == part;
        if !record.commands.iter().all(is_of_it) || !self.is_piece_of(part, record.rest) {
            return None;
        }
        let other = |own: PartId| Some(own).filter(|own| *own != part);
        let edit = EditJson {
            before: selection_out(record.before.selection),
            before_in: other(record.before.part).map(|part| part.to_string()),
            after: selection_out(record.after.selection),
            after_in: other(record.after.part).map(|part| part.to_string()),
            parts: self.parts.iter().map(PartId::to_string).collect(),
            commands: record.commands.iter().map(command_out).collect(),
        };
        let step = record.step;
        Some(Row {
            id: self.id,
            format: record.format,
            session: record.session.to_string(),
            seq: record.seq,
            rest: record.rest,
            at_ms: self.at_ms,
            part: part.to_string(),
            base: record.base,
            origin: record.origin.name().to_owned(),
            step: step.map(|step| (step.session.to_string(), step.number)),
            open: other(record.open).map(|open| open.to_string()),
            edit: json(&edit),
        })
    }

    /// Whether this can be the record about a part in an edit of these parts, with so many still to come. An edit of
    /// one part does not name it.
    fn is_piece_of(&self, part: PartId, rest: u32) -> bool {
        if self.parts.is_empty() {
            return rest == 0;
        }
        let mut sorted = self.parts.clone();
        sorted.sort_unstable();
        sorted.dedup();
        let before = self.parts.len().checked_sub(1 + rest as usize);
        let fits = |before: usize| self.parts[before] == part && self.id > before as u64;
        sorted.len() == self.parts.len() && sorted.len() > 1 && before.is_some_and(fits)
    }

    pub fn from_row(row: &Row) -> Parsed<Self> {
        check_format(row.format)?;
        let part = id::<PartId>(&row.part)?;
        let edit: EditJson = parse(row.edit.as_bytes())?;
        let named = |name: &Option<String>| name.as_deref().map_or(Ok(part), id::<PartId>);
        let parts = edit.parts.iter().map(|part| id::<PartId>(part));
        let commands = edit.commands.into_iter();
        let commands = commands.map(|command| command_in(command, part));
        let step = match &row.step {
            Some((session, step)) => Some(StepId {
                session: id(session)?,
                number: number(*step)?,
            }),
            None => None,
        };
        let origin = Origin::from_name(&row.origin);
        let record = Record {
            format: row.format,
            session: id::<SessionId>(&row.session)?,
            seq: number(row.seq)?,
            rest: row.rest,
            base: number(row.base)?,
            origin: origin.ok_or(Unreadable::Damaged("An edit has no known origin."))?,
            now_ms: u64::try_from(row.at_ms).unwrap_or_default(),
            step,
            open: named(&row.open)?,
            before: selection_in(edit.before)?.within(named(&edit.before_in)?),
            after: selection_in(edit.after)?.within(named(&edit.after_in)?),
            commands: commands.collect::<Parsed<_>>()?,
        };
        let stored = Self {
            id: number(row.id)?,
            at_ms: row.at_ms,
            parts: parts.collect::<Parsed<_>>()?,
            record: Arc::new(record),
        };
        let is_piece = stored.is_piece_of(part, row.rest);
        let torn = Unreadable::Damaged("The records of an edit do not fit.");
        is_piece.then_some(stored).ok_or(torn)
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
            self.rest.to_string().as_bytes(),
            self.at_ms.to_string().as_bytes(),
            self.part.as_bytes(),
            self.base.to_string().as_bytes(),
            self.origin.as_bytes(),
            session.as_bytes(),
            number.as_bytes(),
            self.open.as_deref().unwrap_or_default().as_bytes(),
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

/// How many edits are compressed together. Damage costs all of them, and with fewer the packs would
/// become larger.
const TOGETHER: usize = 100;

/// Packs edits: one JSON object in a line, and up to 100 lines in each frame.
pub fn pack(rows: &[Row]) -> Parsed<Vec<u8>> {
    let (mut data, mut size) = (vec![], 0);
    for rows in rows.chunks(TOGETHER) {
        let mut lines = vec![];
        for row in rows {
            let written = serde_json::to_writer(&mut lines, row);
            written.map_err(|_| Unreadable::Damaged("An edit is no JSON."))?;
            lines.push(b'\n');
        }
        size += lines.len();
        data.append(&mut compress_some(&lines)?);
    }
    Ok(filled_up(data, least_for(size)))
}

/// The edits of a pack, which have to be just those from the first up to and including the last.
pub fn unpack(data: &[u8], first: u64, last: u64) -> Parsed<Vec<Row>> {
    let lines = decompress(data)?;
    let others = Unreadable::Damaged("A pack does not hold the edits it should.");
    let mut rows: Vec<Row> = vec![];
    let mut next = first;
    for line in lines_in(&lines) {
        let row: Row = parse(line)?;
        if row.id != next || row.id > last {
            return Err(others);
        }
        next += 1;
        rows.push(row);
    }
    let is_whole = next == last.saturating_add(1);
    is_whole.then_some(rows).ok_or(others)
}

fn lines_in(lines: &[u8]) -> impl Iterator<Item = &[u8]> {
    let lines = lines.split(|byte| *byte == b'\n');
    lines.filter(|line| !line.is_empty())
}

/// What can still be read of a damaged pack: the edits of every frame that is whole. All of them together
/// have no more room than those of a pack that is good.
pub fn unpack_rest(data: &[u8]) -> Vec<Row> {
    let (mut rows, mut at) = (vec![], 0);
    let mut room = room_for(data.len());
    // What looks like the start of a frame may stand inside of another one that is damaged. Each of them costs
    // time as well as room.
    let mut tries = TRIES;
    while let Some(start) = next_frame(&data[at..]).filter(|_| tries > 0) {
        at += start;
        tries -= 1;
        // Without its checksum a frame says nothing about what it holds.
        let has_checksum = data.get(at + FRAME_START.len()).is_some_and(|f| f & 4 != 0);
        let unpacked = has_checksum.then(|| decompress_one(&data[at..], room));
        let Some(Ok((lines, length))) = unpacked else {
            at += 1;
            continue;
        };
        room -= lines.len() as u64;
        at += length.max(1);
        let read: Parsed<Vec<Row>> = lines_in(&lines).map(parse).collect();
        rows.extend(read.into_iter().flatten());
    }
    rows
}

/// So many times something in a damaged pack is taken for the start of a frame. A pack that Écrit writes has
/// ten.
const TRIES: usize = 1_000;

fn next_frame(data: &[u8]) -> Option<usize> {
    let mut starts = data.windows(FRAME_START.len());
    starts.position(|start| start == FRAME_START)
}

/// The first bytes of every zstd frame.
const FRAME_START: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];

/// A full copy of a document with its IDs, compressed.
pub fn pack_copy(document: &Document) -> Parsed<Vec<u8>> {
    let paragraphs = document.paragraphs().iter();
    let copy = CopyJson {
        format: FORMAT,
        part: document.part().to_string(),
        kind: type_out(document.kind()),
        version: document.version(),
        fields: fields_out(document.fields()),
        paragraphs: paragraphs.map(|para| paragraph_out(para)).collect(),
    };
    compress(json(&copy).as_bytes())
}

pub fn unpack_copy(data: &[u8]) -> Parsed<Document> {
    let copy: CopyJson = parse_whole(&decompress_alone(data)?)?;
    number(copy.version)?;
    let paragraphs = copy.paragraphs.into_iter().map(paragraph_in);
    let paragraphs = paragraphs.collect::<Parsed<_>>()?;
    let (kind, fields) = (type_in(copy.kind)?, fields_in(copy.fields)?);
    let document = Document::restore(id(&copy.part)?, kind, copy.version, fields, paragraphs);
    document.ok_or(Unreadable::Damaged("A full copy is no document."))
}

/// What a point says of the whole project: all of the project itself, and which documents there are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overview {
    /// The ID, the version and the fields of the project itself.
    pub part: PartId,
    pub version: u64,
    pub fields: Fields,
    pub documents: Vec<Listed>,
}

/// A document in the list of a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listed {
    pub part: PartId,
    pub kind: DocumentKind,
    pub version: u64,
}

impl Overview {
    pub fn of(project: &Project) -> Self {
        let documents = project.documents().map(|own| Listed {
            part: own.part(),
            kind: own.kind(),
            version: own.version(),
        });
        Self {
            part: project.part(),
            version: project.version(),
            fields: project.fields().clone(),
            documents: documents.collect(),
        }
    }

    /// Whether there is a draft with this ID.
    pub fn has_draft(&self, part: PartId) -> bool {
        let mut documents = self.documents.iter();
        documents.any(|own| own.part == part && own.kind == DocumentKind::Draft)
    }

    /// The project with these documents. `None` if they are not those of the list.
    pub fn with(self, documents: Vec<Document>) -> Option<Project> {
        let project = Project::restore(self.part, self.version, self.fields, documents)?;
        let is_there = |listed: &Listed| {
            let own = project.document(listed.part);
            own.is_some_and(|own| (own.kind(), own.version()) == (listed.kind, listed.version))
        };
        let is_same = self.documents.len() == project.documents().count();
        (is_same && self.documents.iter().all(is_there)).then_some(project)
    }
}

/// What a point says, compressed.
pub fn pack_point(overview: &Overview) -> Parsed<Vec<u8>> {
    let documents = overview.documents.iter().map(|own| ListedJson {
        part: own.part.to_string(),
        kind: type_out(own.kind),
        version: own.version,
    });
    let point = PointJson {
        format: FORMAT,
        part: overview.part.to_string(),
        version: overview.version,
        fields: fields_out(&overview.fields),
        documents: documents.collect(),
    };
    compress(json(&point).as_bytes())
}

pub fn unpack_point(data: &[u8]) -> Parsed<Overview> {
    let point: PointJson = parse_whole(&decompress_alone(data)?)?;
    let documents = point.documents.into_iter().map(|own| {
        Ok(Listed {
            part: id(&own.part)?,
            kind: type_in(own.kind)?,
            version: number(own.version)?,
        })
    });
    let overview = Overview {
        part: id(&point.part)?,
        version: number(point.version)?,
        fields: fields_in(point.fields)?,
        documents: documents.collect::<Parsed<_>>()?,
    };
    let listed = overview.documents.iter().map(|own| own.part);
    let mut parts: Vec<PartId> = listed.chain([overview.part]).collect();
    parts.sort_unstable();
    parts.dedup();
    if parts.len() != overview.documents.len() + 1 {
        return Err(Unreadable::Damaged("A point names a part twice."));
    }
    Ok(overview)
}

/// What surrounds the script in a file, compressed.
pub fn pack_frame(frame: &Frame) -> Parsed<Vec<u8>> {
    let frame = FrameJson {
        format: FORMAT,
        top: frame.top.clone(),
        end: frame.end.clone(),
        line_ending: frame.line_ending.to_owned(),
    };
    compress(json(&frame).as_bytes())
}

pub fn unpack_frame(data: &[u8]) -> Parsed<Frame> {
    let frame: FrameJson = parse_whole(&decompress_alone(data)?)?;
    let mut known = ["\n", "\r\n", "\r"].into_iter();
    let line_ending = known.find(|known| *known == frame.line_ending);
    Ok(Frame {
        top: frame.top,
        end: frame.end,
        line_ending: line_ending.ok_or(Unreadable::Damaged("A line ending is none."))?,
    })
}

fn compress(data: &[u8]) -> Parsed<Vec<u8>> {
    Ok(filled_up(compress_some(data)?, least_for(data.len())))
}

/// Level 3 packs a session of 3,000 edits in a few milliseconds. The frame has a checksum of its own.
fn compress_some(data: &[u8]) -> Parsed<Vec<u8>> {
    let failed = |_| Unreadable::Damaged("Compressing failed.");
    let mut encoder = zstd::Encoder::new(Vec::new(), 3).map_err(failed)?;
    encoder.include_checksum(true).map_err(failed)?;
    encoder.include_contentsize(true).map_err(failed)?;
    std::io::Write::write_all(&mut encoder, data).map_err(failed)?;
    encoder.finish().map_err(failed)
}

/// Megabytes of the same letter become so small that nobody would believe them. Then there comes an empty
/// frame behind them that is large enough.
fn filled_up(mut packed: Vec<u8>, least: usize) -> Vec<u8> {
    if packed.len() < least {
        let empty = (least - packed.len()) as u32;
        packed.extend(SKIPPED);
        packed.extend(empty.to_le_bytes());
        packed.resize(packed.len() + empty as usize, 0);
    }
    packed
}

/// The start of a frame that holds nothing. Every zstd passes over it.
const SKIPPED: [u8; 4] = [0x50, 0x2a, 0x4d, 0x18];

/// What is packed never unpacks to more than this, or than so many times its own size if that is more. A few
/// bytes from a stranger must not fill the memory.
const ROOM: u64 = 16 << 20;
const TIMES: u64 = 16;

/// Many packs and copies come together when a project is read back, so nothing is ever packed to less than this part
/// of its size. Typing packs to a twentieth or a thirtieth, and a script to about a fifth.
pub(super) const PACK_TIMES: usize = 32;

/// How many bytes data of this size has to be packed into.
fn least_for(size: usize) -> usize {
    if size as u64 > ROOM {
        size.div_ceil(TIMES as usize)
    } else {
        size.div_ceil(PACK_TIMES)
    }
}

/// How large data can be that was packed into so many bytes.
pub(super) fn room_for(packed: usize) -> u64 {
    ROOM.max((packed as u64).saturating_mul(TIMES))
}

/// Unpacking never looks back further than this many bytes, as a power of two. Écrit needs 2 MB, and this is
/// what everyone who packs for others is asked to stay below.
const WINDOW: u32 = 23;

/// Unpacks all frames that follow each other.
fn decompress(data: &[u8]) -> Parsed<Vec<u8>> {
    let decoder = zstd::Decoder::with_buffer(data);
    Ok(unpacked(decoder, room_for(data.len()))?.0)
}

/// The same for what has no room in common with others: a copy, a point, or a frame. There may be thousands of
/// them, and each of a few bytes could become megabytes.
fn decompress_alone(data: &[u8]) -> Parsed<Vec<u8>> {
    let own = (data.len() as u64).saturating_mul(PACK_TIMES as u64);
    let decoder = zstd::Decoder::with_buffer(data);
    Ok(unpacked(decoder, own.min(room_for(data.len())))?.0)
}

/// Unpacks only the first frame, and says how long it is.
fn decompress_one(data: &[u8], room: u64) -> Parsed<(Vec<u8>, usize)> {
    let decoder = zstd::Decoder::with_buffer(data);
    let (out, left) = unpacked(decoder.map(zstd::Decoder::single_frame), room)?;
    Ok((out, data.len() - left))
}

/// Also says how many bytes were not needed.
fn unpacked(
    decoder: std::io::Result<zstd::Decoder<'_, &[u8]>>,
    room: u64,
) -> Parsed<(Vec<u8>, usize)> {
    let failed = |_| Unreadable::Damaged("Packed data is damaged.");
    let mut decoder = decoder.map_err(failed)?;
    decoder.window_log_max(WINDOW).map_err(failed)?;
    let mut out = Vec::new();
    let read = decoder.by_ref().take(room + 1).read_to_end(&mut out);
    if read.map_err(failed)? as u64 > room {
        return Err(Unreadable::Damaged(
            "Packed data is larger than anything Écrit packs.",
        ));
    }
    Ok((out, decoder.finish().len()))
}

/// Everything written here has text for keys and holds nothing that JSON cannot say.
fn json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

fn parse<'a, T: Deserialize<'a>>(text: &'a [u8]) -> Parsed<T> {
    serde_json::from_slice(text)
        .map_err(|_| Unreadable::Damaged("Something is not what was written."))
}

/// Reads JSON that says its own format. A later one may hold anything else, so that is looked at first.
fn parse_whole<'a, T: Deserialize<'a>>(text: &'a [u8]) -> Parsed<T> {
    check_format(parse::<FormatJson>(text)?.format)?;
    parse(text)
}

fn check_format(format: u16) -> Parsed<()> {
    match format {
        FORMAT => Ok(()),
        0 => Err(Unreadable::Damaged("There is no format 0.")),
        newer => Err(Unreadable::Newer(newer)),
    }
}

fn number(number: u64) -> Parsed<u64> {
    let fitting = Some(number).filter(|number| *number <= HIGHEST);
    fitting.ok_or(Unreadable::Damaged("A number is too large."))
}

fn id<T: std::str::FromStr>(text: &str) -> Parsed<T> {
    text.parse()
        .map_err(|_| Unreadable::Damaged("An ID is none."))
}

fn kind(name: &str) -> Parsed<ParaKind> {
    ParaKind::from_name(name).ok_or(Unreadable::Damaged("A paragraph is of no known kind."))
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

fn field_out(field: &Field) -> FieldJson {
    FieldJson {
        name: field.name.clone(),
        text: field.text.clone(),
    }
}

fn field_in(field: FieldJson) -> Field {
    Field {
        name: field.name,
        text: field.text,
    }
}

fn fields_out(fields: &Fields) -> Vec<FieldJson> {
    fields.as_slice().iter().map(field_out).collect()
}

fn fields_in(fields: Vec<FieldJson>) -> Parsed<Fields> {
    let fields = Fields::new(fields.into_iter().map(field_in).collect());
    fields.map_err(|_| Unreadable::Damaged("There cannot be such fields."))
}

/// The type of a document. For a draft it is left out.
fn type_out(kind: DocumentKind) -> Option<String> {
    let kind = Some(kind).filter(|kind| *kind != DocumentKind::Draft);
    kind.map(|kind| kind.name().to_owned())
}

fn type_in(name: Option<String>) -> Parsed<DocumentKind> {
    let kind = name.map_or(Some(DocumentKind::Draft), |name| {
        DocumentKind::from_name(&name)
    });
    kind.ok_or(Unreadable::Damaged("A document is of no known type."))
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
        Command::SetField { name, change, .. } => CommandJson::SetField {
            name: name.clone(),
            change: match change.clone() {
                FieldChange::Set(text) => ChangeJson::Set(text),
                FieldChange::Add { text, after } => ChangeJson::Add { text, after },
                FieldChange::Remove => ChangeJson::Remove,
            },
        },
        Command::AddPart {
            kind,
            fields,
            paras,
            copied_from,
            ..
        } => CommandJson::AddPart {
            kind: type_out(*kind),
            fields: fields_out(fields),
            paragraphs: paras.iter().map(paragraph_out).collect(),
            copied_from: copied_from.map(|from| from.to_string()),
        },
    }
}

fn command_in(command: CommandJson, part: PartId) -> Parsed<Command> {
    let ids = |ids: Vec<String>| {
        ids.iter()
            .map(|text| id(text))
            .collect::<Parsed<Vec<ParaId>>>()
    };
    let after = |after: Option<String>| after.map(|text| id(&text)).transpose();
    Ok(match command {
        CommandJson::InsertText { at, text } => Command::InsertText {
            part,
            at: place_in(at)?,
            text,
        },
        CommandJson::DeleteText {
            paragraph,
            start,
            end,
        } => Command::DeleteText {
            part,
            para: id(&paragraph)?,
            start,
            end,
        },
        CommandJson::Split {
            at,
            new_id,
            new_kind,
        } => Command::Split {
            part,
            at: place_in(at)?,
            new_id: id(&new_id)?,
            new_kind: kind(&new_kind)?,
        },
        CommandJson::Join { first, second } => Command::Join {
            part,
            first: id(&first)?,
            second: id(&second)?,
        },
        CommandJson::ChangeKind {
            paragraph,
            kind: name,
        } => Command::ChangeKind {
            part,
            para: id(&paragraph)?,
            kind: kind(&name)?,
        },
        CommandJson::InsertParagraphs {
            after: above,
            paragraphs,
        } => Command::InsertParas {
            part,
            after: after(above)?,
            paras: paragraphs
                .into_iter()
                .map(paragraph_in)
                .collect::<Parsed<_>>()?,
        },
        CommandJson::DeleteParagraphs { ids: gone } => Command::DeleteParas {
            part,
            ids: ids(gone)?,
        },
        CommandJson::MoveParagraphs {
            ids: moved,
            after: above,
        } => Command::MoveParas {
            part,
            ids: ids(moved)?,
            after: after(above)?,
        },
        CommandJson::SetField { name, change } => Command::SetField {
            part,
            name,
            change: match change {
                ChangeJson::Set(text) => FieldChange::Set(text),
                ChangeJson::Add { text, after } => FieldChange::Add { text, after },
                ChangeJson::Remove => FieldChange::Remove,
            },
        },
        CommandJson::AddPart {
            kind,
            fields,
            paragraphs,
            copied_from,
        } => Command::AddPart {
            part,
            kind: type_in(kind)?,
            fields: fields_in(fields)?,
            paras: paragraphs
                .into_iter()
                .map(paragraph_in)
                .collect::<Parsed<_>>()?,
            copied_from: copied_from.map(|from| id(&from)).transpose()?,
        },
    })
}
