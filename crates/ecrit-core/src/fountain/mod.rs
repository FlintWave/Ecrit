// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads and writes Fountain, the plain text format for scripts described at
//! <https://fountain.io/syntax/>.
//!
//! What the writer did not touch goes back exactly as it came, whatever it was. That is what [`Source`]
//! is for: it stands beside the document and remembers how each paragraph was spelled in the file. The
//! document knows nothing about files.

mod again;
mod look;
mod paste;
mod read;
#[allow(dead_code)]
mod rustwell;
mod source;
mod spell;
mod title;
mod write;

use std::borrow::Cow;
use std::fmt;

pub(crate) use paste::as_script;

pub use look::Look;
pub use source::{Frame, Source};

use crate::document::Document;
use crate::fields::Fields;
use crate::ids::{ParaId, PartId};
use crate::paragraph::{ParaKind, Paragraph};
use crate::snapshot::Snapshot;
use rustwell::parser::scanner::scan_from;

/// A file that was read.
#[derive(Clone, Debug)]
pub struct Opened {
    /// The paragraphs, with new IDs. There are none when the file holds no script.
    pub paras: Vec<Paragraph>,
    pub source: Source,
    /// The title page: every key with its lines, in order. A key that comes twice is one field.
    pub fields: Fields,
}

impl Opened {
    /// The draft that is in the file. It has the title page, which [`write()`] would otherwise take away.
    pub fn draft(&self, part: PartId) -> Document {
        Document::new(part, self.paras.clone()).with_fields(self.fields.clone())
    }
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

/// Reads a file of any size. A file that is not UTF-8 text is refused, and nothing in it is guessed at. [`Look`] says so while
/// the file is still on its way from the disk.
///
/// Everything that can be seen in the file is in a field or in one paragraph, except the marks that only
/// say what a line is, and the settings that Beat hides at the end of its files. Those marks, the
/// settings and the blank space between paragraphs are in [`Opened::source`].
pub fn read(file: &[u8]) -> Result<Opened, Unreadable> {
    read::read(file)
}

/// Reads a file that was written from this script and that nobody has touched since, with the IDs that the paragraphs have.
///
/// [`Opened::source`] belongs to the paragraphs of the script, also where the file says something else about them. So while the
/// script stays as it is, [`write()`] gives the same bytes. [`Opened::paras`] are those of the file, as [`as_saved`] names them.
pub fn read_again(file: &[u8], script: &Snapshot) -> Result<Opened, Unreadable> {
    again::read_again(file, script, true)
}

/// Reads a file that another program has changed, after everything new in it has been taken into this script.
///
/// [`Opened::source`] belongs to the paragraphs of the script that are in the file. What the script has and the file does not have
/// yet will be written. A paragraph of [`Opened::paras`] that is not in the script has a new ID.
pub fn read_changed(file: &[u8], script: &Snapshot) -> Result<Opened, Unreadable> {
    again::read_again(file, script, false)
}

/// Writes a script. `source` is that of the file it was opened from, and an empty one for a new script.
///
/// A paragraph with the kind and text it had in that file is copied from there, and so is the space above
/// it if the paragraph above is still the same. Every other one is spelled plainly, and gets a mark if it
/// would be read as something else. What is written has been read again.
///
/// The title page is written from the fields of the script, apart from those of our own. A field that is
/// as it was in the file is copied, too, and all of them come back as they are.
///
/// This never fails and never leaves out a word, and no word of a note or cut text is ever written where
/// it would be printed. Where Fountain cannot say what a paragraph is, its words are stored as something
/// else, and [`Written::stored_differently`] names it.
pub fn write(script: &Snapshot, source: &Source) -> Written {
    write::write(script, source)
}

/// A script as it would come back from its file.
#[derive(Clone, Debug, Default)]
pub struct Saved {
    /// With the IDs that the paragraphs have in the script.
    pub paras: Vec<Paragraph>,
    /// The title page.
    pub fields: Fields,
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
    write::as_saved(script, source)
}

/// The text of a paragraph without the notes and the cut text inside it.
pub(crate) fn without_notes(text: &str) -> Cow<'_, str> {
    if !text.contains("[[") && !text.contains("/*") {
        return Cow::Borrowed(text);
    }
    let lines = scan_from(text, 0).lines;
    let lines: Vec<Cow<'_, str>> = lines.iter().map(|line| line.text(text)).collect();
    Cow::Owned(lines.join("\n"))
}
