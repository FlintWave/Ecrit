// SPDX-License-Identifier: GPL-3.0-or-later
//! Paragraphs and places in them. All positions count Unicode code points.

use std::collections::HashSet;

use crate::ids::ParaId;
use crate::text::{clean_lines, is_clean};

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

impl ParaKind {
    /// The kind of the lines pasted after a paragraph of this kind.
    pub(crate) fn next_line(self) -> Self {
        match self {
            Self::SceneHeading
            | Self::Transition
            | Self::Section(_)
            | Self::Synopsis
            | Self::ComicPage
            | Self::ComicPanel => Self::Action,
            Self::Character | Self::Parenthetical => Self::Dialogue,
            Self::Action
            | Self::Dialogue
            | Self::Lyric
            | Self::Centered
            | Self::Note
            | Self::PageBreak
            | Self::CutText => self,
        }
    }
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

/// Makes paragraphs from outside fit to stand in a script where some IDs are `taken`.
///
/// Text is cleaned as pasted text is, except that `\n` is a line break inside the paragraph. A
/// paragraph that is cut in two by that keeps its ID on the first part. An ID that is taken, or comes
/// twice, is replaced by a new one, and the words stay.
pub(crate) fn admit(
    paras: Vec<Paragraph>,
    mut taken: HashSet<ParaId>,
    new_ids: &mut dyn FnMut() -> ParaId,
) -> Vec<Paragraph> {
    let mut admitted = Vec::with_capacity(paras.len());
    for mut para in paras {
        while !taken.insert(para.id) {
            para.id = new_ids();
        }
        if is_clean(&para.text) {
            admitted.push(para);
            continue;
        }
        let text = para.text.replace("\r\n", "\r").replace('\n', "\u{2028}");
        for (n, text) in clean_lines(&text).into_iter().enumerate() {
            let id = if n == 0 { para.id } else { new_ids() };
            taken.insert(id);
            admitted.push(Paragraph {
                id,
                kind: para.kind,
                text,
            });
        }
    }
    admitted
}
