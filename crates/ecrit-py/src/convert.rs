// SPDX-License-Identifier: GPL-3.0-or-later
//! IDs, names, positions and text on their way in and out.
//!
//! The core counts code points and Qt counts UTF-16, where some letters count as two. Inside a
//! paragraph a line break is `\n` in the core and U+2028 in Qt.

use std::borrow::Cow;

use ecrit_core::fountain::Unreadable;
use ecrit_core::{Document, Notice, Origin, ParaId, ParaKind, Paragraph, Place, Refusal};
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::pybacked::PyBackedStr;
use pyo3::types::{PyString, PyTuple};

pyo3::create_exception!(
    ecrit._core,
    CoreRefusal,
    PyValueError,
    "The core did not do what was asked, and nothing changed. `reason` says why in one word."
);

/// Why something was not done.
#[derive(Debug)]
pub enum Refused {
    Core(Refusal),
    /// A position between the two halves of a letter that UTF-16 counts as two.
    InsideLetter,
    BadId,
    UnknownKind,
    UnknownOrigin,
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
            Self::UnknownOrigin => "There is no such origin of a change.".to_owned(),
            Self::Unreadable(unreadable) => unreadable.to_string(),
            Self::Stopped(_) => "The script core stopped.".to_owned(),
        }
    }

    fn reason(&self) -> &'static str {
        match self {
            Self::Core(Refusal::UnknownDraft) => "unknown_draft",
            Self::Core(Refusal::UnknownParagraph) | Self::BadId => "unknown_paragraph",
            Self::Core(Refusal::OutOfRange) | Self::InsideLetter => "out_of_range",
            Self::Core(Refusal::DuplicateId) => "duplicate_id",
            Self::Core(Refusal::NotNeighbors) => "not_neighbors",
            Self::Core(Refusal::NotTogether) => "not_together",
            Self::Core(Refusal::WouldEmpty) => "would_empty",
            Self::Core(Refusal::Nothing) => "nothing",
            Self::Core(Refusal::NotYet) => "not_yet",
            Self::Core(Refusal::BadText) => "bad_text",
            Self::UnknownKind => "unknown_kind",
            Self::UnknownOrigin => "unknown_origin",
            Self::Unreadable(Unreadable::NotUtf8 { .. }) => "not_utf8",
            Self::Unreadable(Unreadable::NotText) => "not_text",
            Self::Unreadable(Unreadable::TooLarge) => "too_large",
            Self::Stopped(_) => "stopped",
        }
    }

    /// The exception for it. After a panic, what the core said is attached as the cause.
    pub fn raise(self, py: Python<'_>) -> PyErr {
        let error = CoreRefusal::new_err(self.words());
        if let Self::Stopped(Some(said)) = &self {
            error.set_cause(py, Some(PyRuntimeError::new_err(said.clone())));
        }
        match error.value(py).setattr("reason", self.reason()) {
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

/// The name of a kind. Sections carry their depth in it, as in `section_2`.
pub struct Kind(pub ParaKind);

impl FromPyObject<'_, '_> for Kind {
    type Error = PyErr;

    fn extract(value: Borrowed<'_, '_, PyAny>) -> PyResult<Self> {
        let name: PyBackedStr = value.extract()?;
        let kind = kind_in(&name).ok_or_else(|| Refused::UnknownKind.raise(value.py()))?;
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

const KINDS: [(ParaKind, &str); 14] = [
    (ParaKind::SceneHeading, "scene_heading"),
    (ParaKind::Action, "action"),
    (ParaKind::Character, "character"),
    (ParaKind::Dialogue, "dialogue"),
    (ParaKind::Parenthetical, "parenthetical"),
    (ParaKind::Transition, "transition"),
    (ParaKind::Lyric, "lyric"),
    (ParaKind::Centered, "centered"),
    (ParaKind::Synopsis, "synopsis"),
    (ParaKind::Note, "note"),
    (ParaKind::PageBreak, "page_break"),
    (ParaKind::CutText, "cut_text"),
    (ParaKind::ComicPage, "comic_page"),
    (ParaKind::ComicPanel, "comic_panel"),
];

fn kind_in(name: &str) -> Option<ParaKind> {
    if let Some((kind, _)) = KINDS.iter().find(|(_, known)| *known == name) {
        return Some(*kind);
    }
    let kind = ParaKind::Section(name.strip_prefix("section_")?.parse().ok()?);
    // Each kind has one name, so "section_02" and "section_+2" are not names.
    (kind_out(kind) == name).then_some(kind)
}

pub fn kind_out(kind: ParaKind) -> Cow<'static, str> {
    if let ParaKind::Section(depth) = kind {
        return Cow::Owned(format!("section_{depth}"));
    }
    let known = KINDS.iter().find(|(known, _)| *known == kind);
    Cow::Borrowed(known.expect("every kind but sections is in the table").1)
}

/// Undo and redo are missing, because only the core itself may use them.
fn origin_in(name: &str) -> Option<Origin> {
    Some(match name {
        "typing" => Origin::Typing,
        "paste" => Origin::Paste,
        "drop" => Origin::Drop,
        "input_method" => Origin::InputMethod,
        "menu" => Origin::Menu,
        "story_map" => Origin::StoryMap,
        "outside_file" => Origin::OutsideFile,
        "restore" => Origin::Restore,
        "dictation" => Origin::Dictation,
        "co_writer" => Origin::CoWriter,
        _ => return None,
    })
}

/// A place as `(id, position)`.
pub fn place_out(py: Python<'_>, place: WidePlace) -> PyResult<Bound<'_, PyTuple>> {
    (place.para.to_string(), place.at).into_pyobject(py)
}

/// A paragraph as `(id, kind, text)`.
pub fn para_out<'py>(py: Python<'py>, para: &Paragraph) -> PyResult<Bound<'py, PyTuple>> {
    let (kind, text) = (kind_out(para.kind), text_out(&para.text));
    (para.id.to_string(), kind, text).into_pyobject(py)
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

/// A notice as a tuple that starts with its name.
pub fn notice_out<'py>(py: Python<'py>, notice: &Notice) -> PyResult<Bound<'py, PyTuple>> {
    let id = |id: &ParaId| id.to_string();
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
        } => ("split", id(para), at + wide_before, para_out(py, new)?).into_pyobject(py),
        Notice::Joined {
            first,
            at,
            wide_before,
            second,
        } => ("joined", id(first), at + wide_before, id(second)).into_pyobject(py),
        Notice::KindChanged { para, kind } => {
            ("kind_changed", id(para), kind_out(*kind)).into_pyobject(py)
        }
        Notice::ParasInserted { after, paras } => {
            let paras = tuple(py, paras.iter(), |para| para_out(py, para))?;
            ("paras_inserted", after.as_ref().map(id), paras).into_pyobject(py)
        }
        Notice::ParasDeleted { ids: gone } => ("paras_deleted", ids(gone)?).into_pyobject(py),
        Notice::ParasMoved { ids: moved, after } => {
            ("paras_moved", ids(moved)?, after.as_ref().map(id)).into_pyobject(py)
        }
    }
}
