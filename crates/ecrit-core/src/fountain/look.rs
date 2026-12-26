// SPDX-License-Identifier: GPL-3.0-or-later
//! Tells a text from everything else, piece by piece while the file is read.

use std::borrow::Cow;

use super::read::is_control;
use super::{Encoding, Unreadable};

/// After so many bytes a file is judged by its beginning, too. A disk that was picked by mistake can be nothing but zeros,
/// and those are UTF-8.
const ENOUGH: usize = 16 << 20;

/// Looks at a file while it is read. A script can have any size, and a film that was picked by mistake is refused at its first
/// bytes, however long it is.
#[derive(Clone, Debug, Default)]
pub struct Look {
    bytes: usize,
    /// Every `\n`, `\r\n` or `\r` so far.
    line_ends: usize,
    /// The last letter was a `\r`, so a `\n` behind it belongs to the same line end.
    is_after_return: bool,
    letters: usize,
    /// Letters that have no place in a text file.
    controls: usize,
    /// Bytes that the old encodings have no use for. They count what most of a text in UTF-16 has at every second place.
    odd: usize,
    /// The first bytes of a letter whose others are in the next piece.
    cut: Vec<u8>,
}

impl Look {
    /// Looks at the next piece, however long it is. After an error there is no need to read any further.
    pub fn take(&mut self, piece: &[u8]) -> Result<(), Unreadable> {
        let piece = if self.cut.is_empty() {
            Cow::Borrowed(piece)
        } else {
            Cow::Owned([&std::mem::take(&mut self.cut), piece].concat())
        };
        match std::str::from_utf8(&piece) {
            Ok(text) => self.count(text),
            Err(error) => {
                let (text, rest) = piece.split_at(error.valid_up_to());
                self.count(std::str::from_utf8(text).unwrap_or_default());
                if error.error_len().is_some() {
                    return Err(self.not_utf8(rest));
                }
                self.cut = rest.to_owned();
            }
        }
        if self.bytes >= ENOUGH && self.controls * 3 > self.letters {
            return Err(Unreadable::NotText);
        }
        Ok(())
    }

    /// There is no other piece.
    ///
    /// A file in UTF-16 can pass for UTF-8 that is full of control characters. A few of them are found in real scripts and do
    /// no harm.
    pub fn end(self) -> Result<(), Unreadable> {
        if !self.cut.is_empty() {
            return Err(self.not_utf8(&self.cut));
        }
        if self.controls * 10 > self.letters {
            return Err(Unreadable::NotText);
        }
        Ok(())
    }

    fn count(&mut self, text: &str) {
        for letter in text.chars() {
            let ends_line = letter == '\r' || letter == '\n' && !self.is_after_return;
            self.line_ends += usize::from(ends_line);
            self.is_after_return = letter == '\r';
            self.letters += 1;
            self.controls += usize::from(is_control(letter));
        }
        self.odd += text.bytes().filter(is_odd).count();
        self.bytes += text.len();
    }

    /// Says what is wrong with what comes next.
    fn not_utf8(&self, rest: &[u8]) -> Unreadable {
        let has_mark = rest.starts_with(&[0xff, 0xfe]) || rest.starts_with(&[0xfe, 0xff]);
        let odd = self.odd + rest.iter().copied().filter(is_odd).count();
        let looks_like = if has_mark && self.bytes == 0 || odd * 4 >= self.bytes + rest.len() {
            Some(Encoding::Utf16)
        } else {
            (odd == 0).then_some(Encoding::OldWindows)
        };
        Unreadable::NotUtf8 {
            at: self.bytes,
            line: self.line_ends + 1,
            looks_like,
        }
    }
}

/// Whether a text would be refused for its control characters.
pub(super) fn is_text(text: &str) -> bool {
    let mut look = Look::default();
    look.count(text);
    look.end().is_ok()
}

fn is_odd(byte: &u8) -> bool {
    *byte < 0x20 && !b"\t\n\r\x0c\x1a".contains(byte)
}
