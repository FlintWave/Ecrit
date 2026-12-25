// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads and writes Fountain, the plain text format for scripts described at
//! <https://fountain.io/syntax/>.
//!
//! What the writer did not touch goes back exactly as it came, whatever it was. That is what [`Source`]
//! is for: it stands beside the document and remembers how each paragraph was spelled in the file. The
//! document knows nothing about files.

mod paste;
mod read;
#[allow(dead_code)]
mod rustwell;
mod source;
mod spell;
mod write;

use std::borrow::Cow;
use std::fmt;

pub(crate) use paste::as_script;

pub use source::Source;

use crate::ids::ParaId;
use crate::paragraph::{ParaKind, Paragraph};
use crate::snapshot::Snapshot;

/// A file that was read.
#[derive(Clone, Debug)]
pub struct Opened {
    /// The paragraphs, with new IDs. There are none when the file holds no script.
    pub paras: Vec<Paragraph>,
    pub source: Source,
    pub title_page: TitlePage,
}

/// The lines at the top that name the script and its authors.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TitlePage {
    /// The lines as they stand in the file. Empty when there is no title page.
    pub text: String,
    /// Every key and its values, in order.
    pub entries: Vec<(String, Vec<String>)>,
}

/// What an old file is probably written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf16,
    OldWindows,
}

/// Why a file was not read. Nothing is guessed at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreadable {
    NotUtf8 {
        /// The first byte that does not fit.
        at: usize,
        /// The line it is in, counted from 1.
        line: usize,
        looks_like: Option<Encoding>,
    },
    /// The bytes are UTF-8, but too many of them are control characters.
    NotText,
    TooLarge,
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotUtf8 {
                line, looks_like, ..
            } => {
                write!(
                    f,
                    "This file is not UTF-8 text. The first fault is in line {line}."
                )?;
                match looks_like {
                    Some(Encoding::Utf16) => f.write_str(" It looks like UTF-16."),
                    Some(Encoding::OldWindows) => {
                        f.write_str(" It may have been saved in an old Windows encoding.")
                    }
                    None => Ok(()),
                }
            }
            Self::NotText => f.write_str(
                "This does not look like a text file. It may have been saved as UTF-16.",
            ),
            Self::TooLarge => f.write_str("This file is far too large to be a script."),
        }
    }
}

impl std::error::Error for Unreadable {}

/// A script on its way to a file.
#[derive(Clone, Debug)]
pub struct Written {
    pub file: Vec<u8>,
    /// What to give to the next [`write()`]: the same one again.
    pub source: Source,
    /// Every paragraph that will not come back as it is, with its kind and the kind that it, or the
    /// first part of it that differs, is stored as. Its words are in the file all the same. Both kinds
    /// are the same when the words come back as several paragraphs, or join the paragraph above, as a
    /// speech does that follows a speech. So they are when spaces in front of a spoken or sung line are
    /// lost, because Fountain has no way to keep those.
    ///
    /// Empty paragraphs are not named here. One is a blank line in the file, and a blank line is an
    /// empty Action. At either end of the script it is not shown again.
    pub stored_differently: Vec<(ParaId, ParaKind, ParaKind)>,
}

/// Reads a file. A file that is not UTF-8 text is refused, and nothing in it is guessed at.
///
/// Everything that can be seen in the file is in the title page or in one paragraph, except the marks
/// that only say what a line is, and the settings that Beat hides at the end of its files. Those marks,
/// the title page, the settings and the blank space between paragraphs are in [`Opened::source`].
pub fn read(file: &[u8]) -> Result<Opened, Unreadable> {
    read::read(file)
}

/// Writes a script. `source` is that of the file it was opened from, and an empty one for a new script.
///
/// A paragraph with the kind and text it had in that file is copied from there, and so is the space above
/// it if the paragraph above is still the same. Every other one is spelled plainly, and gets a mark if it
/// would be read as something else. What is written has been read again.
///
/// This never fails and never leaves out a word, and no word of a note or cut text is ever written where
/// it would be printed. Where Fountain cannot say what a paragraph is, its words are stored as something
/// else, and [`Written::stored_differently`] names it.
pub fn write(script: &Snapshot, source: &Source) -> Written {
    write::write(script.paragraphs(), source)
}

/// A script as it would come back from its file.
#[derive(Clone, Debug, Default)]
pub struct Saved {
    /// With the IDs that the paragraphs have in the script.
    pub paras: Vec<Paragraph>,
    pub title_page: TitlePage,
    /// Paragraphs that begin and end elsewhere in the file.
    pub reshaped: Vec<Reshaped>,
}

/// Some neighbors in the script, and the paragraphs that they are in the file. Several of a speech become
/// one, and a transition with two lines becomes two. Those that are new in the file have IDs that follow from
/// the one they were cut from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reshaped {
    pub in_script: Vec<ParaId>,
    pub in_file: Vec<ParaId>,
}

/// Gives a script as it would come back from its file.
///
/// A file cannot say everything that a script can: a speech without a name comes back as action, and one
/// below another joins it. When a file is compared with the script it was written from, only what is still
/// different then was changed by somebody. A paragraph that comes back in several pieces keeps its ID on the
/// first one.
pub fn as_saved(script: &Snapshot, source: &Source) -> Saved {
    write::as_saved(script.paragraphs(), source)
}

/// One key of a title page.
#[derive(Clone, Debug)]
pub(crate) struct TitleBlock {
    pub key: String,
    pub values: Vec<String>,
    /// Its lines as they stand in the file, with `\n` for every line ending and none at the end.
    pub text: String,
}

pub(crate) fn title_blocks(page: &TitlePage) -> Vec<TitleBlock> {
    read::title_blocks(&page.text)
}

/// Reads a title page that stands alone.
pub(crate) fn title_page_of(text: &str) -> TitlePage {
    read::read_lines(text).title_page
}

/// The text of a paragraph without the notes and cut text inside it.
pub(crate) fn without_notes(text: &str) -> Cow<'_, str> {
    if !text.contains("[[") && !text.contains("/*") {
        return Cow::Borrowed(text);
    }
    let lines = rustwell::parser::scanner::scan_from(text, 0).lines;
    let lines: Vec<_> = lines.iter().map(|line| line.text(text)).collect();
    Cow::Owned(lines.join("\n"))
}
