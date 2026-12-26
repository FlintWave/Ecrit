// SPDX-License-Identifier: GPL-3.0-or-later
//! Remembers how each paragraph was spelled in a file, so that what nobody touched goes back as it came.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use super::read::{Script, View};
use super::rustwell::parser::scanner::holds_blank_line;
use super::title::Title;
use crate::fields::Fields;
use crate::ids::ParaId;
use crate::paragraph::{ParaKind, Paragraph};
use crate::text::is_foreign;

/// How a script was spelled in the file that was opened. An empty one is that of a new script.
///
/// It does not change when the script is written. So a script in which everything was undone is the file
/// that was opened, and a mark that a paragraph needed for a moment is gone again in the next file.
#[derive(Clone, Debug, Default)]
pub struct Source {
    pub(super) opened: Arc<File>,
}

/// What surrounds the script in a file. The history keeps it, because no paragraph holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    /// Everything before the first paragraph: a byte order mark, the title page and blank lines.
    pub top: String,
    /// Everything after the last paragraph: line endings and the hidden blocks of other programs.
    pub end: String,
    /// The line ending used most: `"\n"`, `"\r\n"` or `"\r"`.
    pub line_ending: &'static str,
}

/// What stands in a file.
#[derive(Debug)]
pub(super) struct File {
    /// Everything before the first paragraph: a byte order mark, the title page and blank lines.
    pub top: String,
    /// Everything after the last paragraph: line endings and the hidden blocks of other programs.
    pub end: String,
    pub title: Title,
    /// Whether there is no paragraph at all.
    pub is_bare: bool,
    pub line_ending: &'static str,
    pub paras: HashMap<ParaId, Kept>,
    /// Whether the file was written from these paragraphs, and has not been touched since.
    pub is_from_script: bool,
}

impl Default for File {
    fn default() -> Self {
        Self {
            top: String::new(),
            end: String::new(),
            title: Title::default(),
            is_bare: true,
            line_ending: "\n",
            paras: HashMap::new(),
            is_from_script: false,
        }
    }
}

/// One paragraph and how it was spelled.
#[derive(Clone, Debug)]
pub(super) struct Kept {
    pub kind: ParaKind,
    pub text: String,
    pub written: String,
    /// What stands before it. The first paragraph of a file has nothing here.
    pub space: Option<Space>,
}

impl Kept {
    pub fn read(para: &Paragraph, written: &str, space: Option<Space>) -> Self {
        Self {
            kind: para.kind,
            text: para.text.clone(),
            written: written.to_owned(),
            space,
        }
    }

    pub fn is_of(&self, para: &Paragraph) -> bool {
        self.kind == para.kind && self.text == para.text
    }
}

/// The space between two paragraphs, from the line ending of the first to the start of the second.
#[derive(Clone, Debug)]
pub(super) struct Space {
    /// The paragraph above it.
    pub after: ParaId,
    pub text: String,
    pub blank_lines: usize,
    /// Whether its first blank line has two spaces or more, which hold a speech together.
    pub holds_speech: bool,
}

impl Space {
    pub fn new(after: ParaId, text: &str) -> Self {
        Self {
            after,
            text: text.to_owned(),
            blank_lines: line_endings(text).saturating_sub(1),
            holds_speech: holds_speech(text),
        }
    }
}

/// Whether a line, or several, hold nothing that can be seen.
pub(super) fn is_blank_text(text: &str) -> bool {
    text.chars().all(is_nothing)
}

fn is_nothing(letter: char) -> bool {
    matches!(letter, ' ' | '\t' | '\n' | '\r') || is_foreign(letter)
}

fn line_endings(text: &str) -> usize {
    View::new(text).text.matches('\n').count()
}

/// Whether the first line of this space, which starts at the end of a line, would go on with a speech.
pub(super) fn holds_speech(space: &str) -> bool {
    let view = View::new(space);
    view.text.split('\n').nth(1).is_some_and(is_held)
}

/// Whether a blank line that nothing holds is in this space between two paragraphs.
pub(super) fn ends_everything(space: &str) -> bool {
    let view = View::new(space);
    let lines: Vec<&str> = view.text.split('\n').collect();
    let blank = lines.get(1..lines.len() - 1).unwrap_or_default();
    blank.iter().any(|line| !is_held(line))
}

/// Whether a line, or each of several, is blank and has the two spaces that hold it in a speech.
pub(super) fn is_held(text: &str) -> bool {
    View::new(text).text.split('\n').all(holds_blank_line)
}

/// The line ending used most in a file.
pub(super) fn line_ending(file: &str) -> &'static str {
    let windows = file.matches("\r\n").count();
    let unix = file.matches('\n').count() - windows;
    let old_mac = file.matches('\r').count() - windows;
    if windows > unix && windows >= old_mac {
        "\r\n"
    } else if old_mac > unix {
        "\r"
    } else {
        "\n"
    }
}

/// A paragraph, and where it stands in a file.
#[derive(Clone, Debug)]
pub(super) struct Stand<'a> {
    pub para: Cow<'a, Paragraph>,
    pub place: Range<usize>,
}

impl Source {
    /// How the paragraphs of a script are spelled in this file. They are given in the order in which they stand there.
    pub(super) fn of(
        file: &str,
        script: &Script,
        stands: &[Stand<'_>],
        is_from_script: bool,
    ) -> Self {
        let above = [None].into_iter().chain(stands.iter().map(Some));
        let kept = stands
            .iter()
            .zip(above)
            .map(|(Stand { para, place }, above)| {
                let space = above.map(|above| {
                    let space = &file[above.place.end..place.start];
                    Space::new(above.para.id, space)
                });
                (para.id, Kept::read(para, &file[place.clone()], space))
            });
        let (first, last) = (stands.first(), stands.last());
        let top = &file[..first.map_or(script.hidden, |stand| stand.place.start)];
        Self {
            opened: Arc::new(File {
                top: top.to_owned(),
                end: file[last.map_or(script.hidden, |stand| stand.place.end)..].to_owned(),
                title: script.title.clone().within(top),
                is_bare: script.lines.is_empty(),
                line_ending: line_ending(file),
                paras: kept.collect(),
                is_from_script,
            }),
        }
    }

    /// The title page of the opened file.
    pub(super) fn fields(&self) -> Fields {
        self.opened.title.fields.clone()
    }

    /// What stood around the script in the opened file.
    pub fn frame(&self) -> Frame {
        Frame {
            top: self.opened.top.clone(),
            end: self.opened.end.clone(),
            line_ending: self.opened.line_ending,
        }
    }

    /// How a paragraph stood in the opened file, with its marks and without the space around it.
    pub fn written(&self, para: ParaId) -> Option<&str> {
        let kept = self.opened.paras.get(&para);
        kept.map(|kept| kept.written.as_str())
    }
}
