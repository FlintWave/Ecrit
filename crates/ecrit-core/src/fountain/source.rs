// SPDX-License-Identifier: GPL-3.0-or-later
//! Remembers how each paragraph was spelled in a file, so that what nobody touched goes back as it came.

use std::collections::HashMap;
use std::sync::Arc;

use super::TitlePage;
use super::read::{View, read_lines};
use super::rustwell::parser::scanner::holds_blank_line;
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

/// What stands in a file.
#[derive(Debug)]
pub(super) struct File {
    /// Everything before the first paragraph: a byte order mark, the title page and blank lines.
    pub top: String,
    /// Everything after the last paragraph: line endings and the hidden blocks of other programs.
    pub end: String,
    pub has_title_page: bool,
    /// Whether there is no paragraph at all.
    pub is_bare: bool,
    pub line_ending: &'static str,
    pub paras: HashMap<ParaId, Kept>,
}

impl Default for File {
    fn default() -> Self {
        Self {
            top: String::new(),
            end: String::new(),
            has_title_page: false,
            is_bare: true,
            line_ending: "\n",
            paras: HashMap::new(),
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

pub(super) fn is_nothing(letter: char) -> bool {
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

impl Source {
    pub(super) fn opened(file: File) -> Self {
        Self {
            opened: Arc::new(file),
        }
    }

    /// The same with another title page. The space around it stays.
    pub fn with_title_page(&self, page: &TitlePage) -> Self {
        let old = &self.opened;
        let was = read_lines(&old.top).title_page.text;
        let ending = old.line_ending;
        let text = View::new(&page.text).text.replace('\n', ending);
        let (above, below) = match old.top.split_once(&was) {
            Some(around) if !was.is_empty() => around,
            _ => {
                let mark = old.top.strip_prefix('\u{feff}').map_or("", |_| "\u{feff}");
                (mark, &old.top[mark.len()..])
            }
        };
        let below = if text.is_empty() {
            below.trim_start_matches(['\r', '\n']).to_owned()
        } else if was.is_empty() {
            ending.repeat(2) + below
        } else {
            below.to_owned()
        };
        let file = File {
            top: [above, &text, &below].concat(),
            end: old.end.clone(),
            has_title_page: !page.entries.is_empty(),
            is_bare: old.is_bare,
            line_ending: ending,
            paras: old.paras.clone(),
        };
        Self::opened(file)
    }

    /// How a paragraph stood in the opened file, with its marks and without the space around it.
    pub fn written(&self, para: ParaId) -> Option<&str> {
        let kept = self.opened.paras.get(&para);
        kept.map(|kept| kept.written.as_str())
    }
}
