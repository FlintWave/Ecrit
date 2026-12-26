// SPDX-License-Identifier: GPL-3.0-or-later
//! IDs, names, positions and text on their way in and out.
//!
//! The core counts code points and Qt counts UTF-16, where some letters count as two. Inside a
//! paragraph a line break is `\n` in the core and U+2028 in Qt.

use std::borrow::Cow;
use std::convert::Infallible;

use ecrit_core::fountain::Unreadable;
use ecrit_core::scenes::To;
use ecrit_core::{
    Document, DocumentKind, FieldChange, Fields, Notice, Origin, ParaId, ParaKind, Paragraph,
    PartId, Place, Project, Refusal, Selection, Spot,
};
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::pybacked::PyBackedStr;
use pyo3::types::{PyString, PyTuple};

pyo3::create_exception!(
    ecrit._core,
    CoreRefusal,
    PyValueError,
    "The core did not do what was asked, and nothing changed. `reason` says why in one word. `draft` is the ID of the \
     draft to open first, if that is the reason, and otherwise None."
);

/// Why something was not done.
#[derive(Debug)]
pub enum Refused {
    Core(Refusal),
    /// A position between the two halves of a letter that UTF-16 counts as two.
    InsideLetter,
    BadId,
    BadPartId,
    UnknownKind,
    UnknownPartKind,
    UnknownOrigin,
    UnknownCommand,
    Unreadable(Unreadable),
    /// The core panicked, now or earlier. The text is what it said, if that was now.
    Stopped(Option<String>),
}

impl From<Refusal> for Refused {
    fn from(refusal: Refusal) -> Self {
        Self::Core(refusal)
    }
}

impl From<Unreadable> for Refused {
    fn from(unreadable: Unreadable) -> Self {
        Self::Unreadable(unreadable)
    }
}

impl Refused {
    fn words(&self) -> String {
        match self {
            Self::Core(refusal) => refusal.to_string(),
            Self::InsideLetter => "That place is in the middle of a letter.".to_owned(),
            Self::BadId => "That is not the ID of a paragraph.".to_owned(),
            Self::UnknownKind => "There is no such type of paragraph.".to_owned(),
            Self::BadPartId => "That is not the ID of a part.".to_owned(),
            Self::UnknownPartKind => "There is no such type of document.".to_owned(),
            Self::UnknownOrigin => "There is no such origin of a change.".to_owned(),
            Self::UnknownCommand => "There is no such command.".to_owned(),
            Self::Unreadable(unreadable) => unreadable.to_string(),
            Self::Stopped(_) => "The script core stopped.".to_owned(),
        }
    }

    fn reason(&self) -> &'static str {
        match self {
            Self::Core(Refusal::UnknownPart) | Self::BadPartId => "unknown_part",
            Self::Core(Refusal::UnknownParagraph) | Self::BadId => "unknown_paragraph",
            Self::Core(Refusal::UnknownField) => "unknown_field",
            Self::Core(Refusal::OutOfRange) | Self::InsideLetter => "out_of_range",
            Self::Core(Refusal::DuplicateId) => "duplicate_id",
            Self::Core(Refusal::DuplicatePart) => "duplicate_part",
            Self::Core(Refusal::DuplicateField) => "duplicate_field",
            Self::Core(Refusal::NotNeighbors) => "not_neighbors",
            Self::Core(Refusal::NotTogether) => "not_together",
            Self::Core(Refusal::WouldEmpty) => "would_empty",
            Self::Core(Refusal::Nothing) => "nothing",
            Self::Core(Refusal::NotYet) => "not_yet",
            Self::Core(Refusal::BadText) => "bad_text",
            Self::Core(Refusal::BadName) => "bad_name",
            Self::Core(Refusal::NoParagraphs) => "no_paragraphs",
            Self::Core(Refusal::WrongNeighbor) => "wrong_neighbor",
            Self::Core(Refusal::NoDraft) => "no_draft",
            Self::Core(Refusal::NoPlan) => "no_plan",
            Self::Core(Refusal::NoScene) => "no_scene",
            Self::Core(Refusal::OtherDraft(_)) => "other_draft",
            Self::Core(Refusal::TwoDrafts) => "two_drafts",
            Self::Core(Refusal::NotAlone) => "not_alone",
            Self::UnknownKind | Self::UnknownPartKind => "unknown_kind",
            Self::UnknownOrigin => "unknown_origin",
            Self::UnknownCommand => "unknown_command",
            Self::Unreadable(Unreadable::NotUtf8 { .. }) => "not_utf8",
            Self::Unreadable(Unreadable::NotText) => "not_text",
            Self::Stopped(_) => "stopped",
        }
    }

    /// The exception for it. After a panic, what the core said is attached as the cause.
    pub fn raise(self, py: Python<'_>) -> PyErr {
        let error = CoreRefusal::new_err(self.words());
        if let Self::Stopped(Some(said)) = &self {
            error.set_cause(py, Some(PyRuntimeError::new_err(said.clone())));
        }
        let draft = match self {
            Self::Core(Refusal::OtherDraft(draft)) => Some(draft.to_string()),
            _ => None,
        };
        let value = error.value(py);
        let told = value.setattr("reason", self.reason());
        match told.and_then(|()| value.setattr("draft", draft)) {
            Ok(()) => error,
            Err(other) => other,
        }
    }
}

/// The ID of a paragraph: 32 hexadecimal characters.
pub struct Id(pub ParaId);

impl FromPyObject<'_, '_> for Id {
    type Error = PyErr;

    fn extract(value: Borrowed<'_, '_, PyAny>) -> PyResult<Self> {
        let text: PyBackedStr = value.extract()?;
        let id = text.parse().map_err(|_| Refused::BadId.raise(value.py()))?;
        Ok(Self(id))
    }
}

/// The ID of a part, which looks the same.
pub struct Part(pub PartId);

impl FromPyObject<'_, '_> for Part {
    type Error = PyErr;

    fn extract(value: Borrowed<'_, '_, PyAny>) -> PyResult<Self> {
        let text: PyBackedStr = value.extract()?;
        let id = text.parse();
        let id = id.map_err(|_| Refused::BadPartId.raise(value.py()))?;
        Ok(Self(id))
    }
}

/// An ID on its way out. Every letter that somebody types sends five of them, and this takes a fraction of the time
/// of `to_string`.
pub struct IdOut(u128);

impl From<ParaId> for IdOut {
    fn from(id: ParaId) -> Self {
        Self(id.as_u128())
    }
}

impl From<PartId> for IdOut {
    fn from(id: PartId) -> Self {
        Self(id.as_u128())
    }
}

impl<'py> IntoPyObject<'py> for IdOut {
    type Target = PyString;
    type Output = Bound<'py, PyString>;
    type Error = Infallible;

    fn into_pyobject(self, py: Python<'py>) -> Result<Self::Output, Infallible> {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let mut text = [0; 32];
        let (pairs, _) = text.as_chunks_mut();
        for (pair, byte) in pairs.iter_mut().zip(self.0.to_be_bytes()) {
            *pair = [byte >> 4, byte & 15].map(|digit| DIGITS[usize::from(digit)]);
        }
        let text = str::from_utf8(&text).expect("digits and letters");
        Ok(PyString::new(py, text))
    }
}

/// What a part is called. The project itself has no kind in the core.
pub fn kind_of_part(kind: Option<DocumentKind>) -> &'static str {
    match kind {
        Some(DocumentKind::Draft) => "draft",
        Some(DocumentKind::Plan) => "plan",
        None => "project",
    }
}

/// The kind of a document that is to be added.
pub struct PartKind(pub DocumentKind);

impl FromPyObject<'_, '_> for PartKind {
    type Error = PyErr;

    fn extract(value: Borrowed<'_, '_, PyAny>) -> PyResult<Self> {
        let name: PyBackedStr = value.extract()?;
        match &*name {
            "draft" => Ok(Self(DocumentKind::Draft)),
            "plan" => Ok(Self(DocumentKind::Plan)),
            _ => Err(Refused::UnknownPartKind.raise(value.py())),
        }
    }
}

/// The name of a kind. Sections carry their depth in it, as in `section_2`.
pub struct Kind(pub ParaKind);

impl FromPyObject<'_, '_> for Kind {
    type Error = PyErr;

    fn extract(value: Borrowed<'_, '_, PyAny>) -> PyResult<Self> {
        let name: PyBackedStr = value.extract()?;
        let kind =
            ParaKind::from_name(&name).ok_or_else(|| Refused::UnknownKind.raise(value.py()))?;
        Ok(Self(kind))
    }
}

/// The name of an origin.
pub struct Source(pub Origin);

impl FromPyObject<'_, '_> for Source {
    type Error = PyErr;

    fn extract(value: Borrowed<'_, '_, PyAny>) -> PyResult<Self> {
        let name: PyBackedStr = value.extract()?;
        let origin = origin_in(&name).ok_or_else(|| Refused::UnknownOrigin.raise(value.py()))?;
        Ok(Self(origin))
    }
}

/// Where a scene goes: a word, or a word and the ID of another scene.
pub struct Goal(pub To);

impl FromPyObject<'_, '_> for Goal {
    type Error = PyErr;

    fn extract(value: Borrowed<'_, '_, PyAny>) -> PyResult<Self> {
        let to = if let Ok(way) = value.extract::<PyBackedStr>() {
            match &*way {
                "up" => Some(To::Up),
                "down" => Some(To::Down),
                _ => None,
            }
        } else {
            let (side, Id(scene)) = value.extract::<(PyBackedStr, Id)>()?;
            match &*side {
                "above" => Some(To::Above(scene)),
                "below" => Some(To::Below(scene)),
                _ => None,
            }
        };
        to.map(Self)
            .ok_or_else(|| Refused::UnknownCommand.raise(value.py()))
    }
}

/// A place as Python counts it: the ID of a paragraph and a position in UTF-16.
#[derive(Clone, Copy)]
pub struct WidePlace {
    pub para: ParaId,
    pub at: usize,
}

impl FromPyObject<'_, '_> for WidePlace {
    type Error = PyErr;

    fn extract(value: Borrowed<'_, '_, PyAny>) -> PyResult<Self> {
        let (Id(para), at) = value.extract()?;
        Ok(Self { para, at })
    }
}

impl WidePlace {
    pub fn new(document: &Document, place: Place) -> Result<Self, Refused> {
        let row = document.row(place.para)?;
        let letters = document.paragraphs()[row].text.chars().take(place.at);
        let twice = letters.filter(|letter| letter.len_utf16() == 2).count();
        Ok(Self {
            para: place.para,
            at: place.at + twice,
        })
    }

    pub fn find(self, document: &Document) -> Result<Place, Refused> {
        let row = document.row(self.para)?;
        Ok(Place {
            para: self.para,
            at: code_points(&document.paragraphs()[row].text, self.at)?,
        })
    }
}

/// What is selected, and in which document, as Python counts it.
#[derive(Clone, Copy)]
pub struct WideSpot {
    pub part: PartId,
    pub anchor: WidePlace,
    pub cursor: WidePlace,
}

impl FromPyObject<'_, '_> for WideSpot {
    type Error = PyErr;

    fn extract(value: Borrowed<'_, '_, PyAny>) -> PyResult<Self> {
        let (Part(part), anchor, cursor) = value.extract()?;
        Ok(Self {
            part,
            anchor,
            cursor,
        })
    }
}

impl WideSpot {
    pub fn new(project: &Project, spot: Spot) -> Result<Self, Refused> {
        let document = document_of(project, spot.part)?;
        let Selection { anchor, cursor } = spot.selection;
        let wide = WidePlace::new(document, anchor)?;
        Ok(Self {
            part: spot.part,
            anchor: wide,
            cursor: if cursor == anchor {
                wide
            } else {
                WidePlace::new(document, cursor)?
            },
        })
    }

    pub fn find(self, project: &Project) -> Result<Spot, Refused> {
        self.find_in(document_of(project, self.part)?)
    }

    /// The same in a copy of the document.
    pub fn find_in(self, document: &Document) -> Result<Spot, Refused> {
        let selection = Selection {
            anchor: self.anchor.find(document)?,
            cursor: self.cursor.find(document)?,
        };
        Ok(selection.within(self.part))
    }

    pub fn out(self, py: Python<'_>) -> PyResult<Bound<'_, PyTuple>> {
        let (anchor, cursor) = (place_out(py, self.anchor)?, place_out(py, self.cursor)?);
        (IdOut::from(self.part), anchor, cursor).into_pyobject(py)
    }
}

/// A document to write in, or the reason why there is none.
pub fn document_of(project: &Project, part: PartId) -> Result<&Document, Refused> {
    let document = project.document(part);
    let is_itself = part == project.part();
    let refusal = || match is_itself {
        true => Refusal::NoParagraphs,
        false => Refusal::UnknownPart,
    };
    document.ok_or_else(|| refusal().into())
}

/// Turns a position in UTF-16 into code points. The core refuses one past the end of the text.
fn code_points(text: &str, wide_at: usize) -> Result<usize, Refused> {
    let has_wide_letters = text.bytes().any(|byte| byte >= 0xf0);
    if !has_wide_letters {
        return Ok(wide_at);
    }
    let mut left = wide_at;
    let mut at = 0;
    for letter in text.chars() {
        if left == 0 {
            return Ok(at);
        }
        left = left
            .checked_sub(letter.len_utf16())
            .ok_or(Refused::InsideLetter)?;
        at += 1;
    }
    Ok(at + left)
}

/// Text from Python. It can hold half a letter there, which no text in Rust can.
pub fn text_in<'a>(text: &'a Bound<'_, PyString>) -> PyResult<&'a str> {
    let bad = |_| Refused::Core(Refusal::BadText).raise(text.py());
    text.to_str().map_err(bad)
}

pub fn text_out(text: &str) -> Cow<'_, str> {
    if text.contains('\n') {
        Cow::Owned(text.replace('\n', "\u{2028}"))
    } else {
        Cow::Borrowed(text)
    }
}

/// Undo and redo are missing, because only the core itself may use them.
fn origin_in(name: &str) -> Option<Origin> {
    let origin = Origin::from_name(name);
    origin.filter(|origin| !matches!(origin, Origin::Undo | Origin::Redo))
}

/// A place as `(id, position)`.
pub fn place_out(py: Python<'_>, place: WidePlace) -> PyResult<Bound<'_, PyTuple>> {
    (IdOut::from(place.para), place.at).into_pyobject(py)
}

/// A paragraph as `(id, kind, text)`.
pub fn para_out<'py>(py: Python<'py>, para: &Paragraph) -> PyResult<Bound<'py, PyTuple>> {
    let (kind, text) = (para.kind.name(), text_out(&para.text));
    (IdOut::from(para.id), kind, text).into_pyobject(py)
}

/// Many of something as a tuple. An outcome holds no list anywhere, because someone could put the
/// outcome itself into a list, and Python could never free such a circle.
pub fn tuple<'py, T>(
    py: Python<'py>,
    items: impl Iterator<Item = T>,
    convert: impl Fn(T) -> PyResult<Bound<'py, PyTuple>>,
) -> PyResult<Bound<'py, PyTuple>> {
    let items = items.map(convert).collect::<PyResult<Vec<_>>>()?;
    PyTuple::new(py, items)
}

/// The fields of a part, each as its name and its text.
pub fn fields_out<'py>(py: Python<'py>, fields: &Fields) -> PyResult<Bound<'py, PyTuple>> {
    let fields = fields.as_slice().iter();
    tuple(py, fields, |own| (&own.name, &own.text).into_pyobject(py))
}

/// A notice as a tuple that starts with its name.
pub fn notice_out<'py>(py: Python<'py>, notice: &Notice) -> PyResult<Bound<'py, PyTuple>> {
    let id = |id: &ParaId| IdOut::from(*id);
    let ids = |ids: &[ParaId]| PyTuple::new(py, ids.iter().map(id));
    match notice {
        Notice::TextInserted {
            para,
            at,
            wide_before,
            text,
        } => ("text_inserted", id(para), at + wide_before, text_out(text)).into_pyobject(py),
        Notice::TextDeleted {
            para,
            start,
            end,
            wide_before,
            wide_inside,
        } => {
            let (start, end) = (start + wide_before, end + wide_before + wide_inside);
            ("text_deleted", id(para), start, end).into_pyobject(py)
        }
        Notice::Split {
            para,
            at,
            wide_before,
            new,
            kind,
        } => {
            let new = (id(new), kind.name());
            ("split", id(para), at + wide_before, new).into_pyobject(py)
        }
        Notice::Joined {
            first,
            at,
            wide_before,
            second,
        } => ("joined", id(first), at + wide_before, id(second)).into_pyobject(py),
        Notice::KindChanged { para, kind } => {
            ("kind_changed", id(para), kind.name()).into_pyobject(py)
        }
        Notice::ParasInserted { after, paras } => {
            let paras = tuple(py, paras.iter(), |para| para_out(py, para))?;
            ("paras_inserted", after.as_ref().map(id), paras).into_pyobject(py)
        }
        Notice::ParasDeleted { ids: gone } => ("paras_deleted", ids(gone)?).into_pyobject(py),
        Notice::ParasMoved { ids: moved, after } => {
            ("paras_moved", ids(moved)?, after.as_ref().map(id)).into_pyobject(py)
        }
        Notice::FieldSet { name, change } => match change {
            FieldChange::Set(text) => ("field_set", name, text).into_pyobject(py),
            FieldChange::Add { text, after } => {
                ("field_added", after.as_ref(), name, text).into_pyobject(py)
            }
            FieldChange::Remove => ("field_removed", name).into_pyobject(py),
        },
    }
}
