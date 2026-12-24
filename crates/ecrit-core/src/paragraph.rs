// SPDX-License-Identifier: GPL-3.0-or-later
//! Paragraphs and places in them. All positions count Unicode code points.

use crate::ids::ParaId;

/// What a paragraph is. The kind never limits the text: a paragraph that becomes a page break keeps
/// its words, so that changing it back loses nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParaKind {
    SceneHeading,
    Action,
    Character,
    Dialogue,
    Parenthetical,
    Transition,
    Lyric,
    Centered,
    /// A section heading and its depth.
    Section(u8),
    Synopsis,
    Note,
    PageBreak,
    CutText,
    ComicPage,
    ComicPanel,
}

/// One paragraph. A `\n` in the text is a line break inside the paragraph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paragraph {
    pub id: ParaId,
    pub kind: ParaKind,
    pub text: String,
}

impl Paragraph {
    /// An empty Action paragraph with a new ID.
    pub fn empty() -> Self {
        Self {
            id: ParaId::random(),
            kind: ParaKind::Action,
            text: String::new(),
        }
    }
}

/// A place between two characters: `at` code points from the start of the paragraph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    pub para: ParaId,
    pub at: usize,
}

/// What is selected. Both ends are the same place when nothing is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Place,
    pub cursor: Place,
}

impl Selection {
    /// A cursor with nothing selected.
    pub const fn cursor(at: Place) -> Self {
        Self {
            anchor: at,
            cursor: at,
        }
    }
}

/// How many code points `text` holds.
pub(crate) fn length(text: &str) -> usize {
    text.chars().count()
}

/// Turns a count of code points into a byte position, or `None` when the text is shorter than that.
pub(crate) fn byte_at(text: &str, at: usize) -> Option<usize> {
    let starts = text.char_indices().map(|(byte, _)| byte);
    starts.chain([text.len()]).nth(at)
}
