// SPDX-License-Identifier: GPL-3.0-or-later
//! Counting and cleaning text.

/// How many code points `text` holds.
pub(crate) fn length(text: &str) -> usize {
    text.chars().count()
}

/// How many of them UTF-16 counts as two.
pub(crate) fn wide(text: &str) -> usize {
    text.bytes().filter(|&byte| byte >= 0xf0).count()
}

/// Turns a count of code points into a byte position, or `None` when the text is shorter than that.
pub(crate) fn byte_at(text: &str, at: usize) -> Option<usize> {
    Some(Before::default().go_to(text, at)?.bytes)
}

/// What comes before a place in a text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Before {
    /// Code points.
    pub letters: usize,
    pub bytes: usize,
    /// How many of the code points UTF-16 counts as two.
    pub wide: usize,
}

impl Before {
    /// So many bytes are counted at a time. That goes many times faster than walking, and a paragraph can be
    /// very long.
    const STRIDE: usize = 512;

    pub fn all_of(text: &str) -> Self {
        Self {
            letters: length(text),
            bytes: text.len(),
            wide: wide(text),
        }
    }

    pub fn and(self, more: Self) -> Self {
        Self {
            letters: self.letters + more.letters,
            bytes: self.bytes + more.bytes,
            wide: self.wide + more.wide,
        }
    }

    /// What is left of this when that much is taken out.
    pub fn without(self, less: Self) -> Self {
        Self {
            letters: self.letters - less.letters,
            bytes: self.bytes - less.bytes,
            wide: self.wide - less.wide,
        }
    }

    /// The place in the same text that so many code points come before, or `None` when the text is shorter
    /// than that. This takes as long as the way from here is, or from the start if that is nearer.
    pub fn go_to(self, text: &str, at: usize) -> Option<Self> {
        if at < self.letters / 2 {
            return Self::default().go_to(text, at);
        }
        let mut here = self;
        while here.letters != at {
            let left = here.letters.abs_diff(at);
            let is_back = at < here.letters;
            let mut part = if is_back {
                here.bytes.saturating_sub(Self::STRIDE)..here.bytes
            } else {
                here.bytes..text.len().min(here.bytes + Self::STRIDE)
            };
            // The end that lies on the way may be inside of a letter.
            while !text.is_char_boundary(part.start) {
                part.start += 1;
            }
            while !text.is_char_boundary(part.end) {
                part.end -= 1;
            }
            if part.is_empty() {
                return None;
            }
            let letters = length(&text[part.clone()]);
            if letters > left {
                let first = if is_back { letters - left } else { left };
                let mut starts = text[part.clone()].char_indices();
                let byte = part.start + starts.nth(first)?.0;
                part = if is_back {
                    byte..part.end
                } else {
                    part.start..byte
                };
            }
            let passed = Self::all_of(&text[part]);
            here = if is_back {
                here.without(passed)
            } else {
                here.and(passed)
            };
        }
        Some(here)
    }
}

/// Whether a character has no place in the text of a paragraph.
pub(crate) fn is_foreign(letter: char) -> bool {
    match letter {
        '\n' | '\t' => false,
        '\u{2028}' | '\u{2029}' => true,
        // Qt takes these two for the ends of paragraphs. Unicode keeps them free for such inside use.
        '\u{fdd0}' | '\u{fdd1}' => true,
        // Nobody can see these: the byte order mark, the zero width space, the word joiner, and the
        // marks that turn the direction of writing. The joiners U+200C and U+200D are not among them,
        // because emoji and several alphabets are spelled with them.
        '\u{feff}' | '\u{200b}' | '\u{2060}' | '\u{202a}'..='\u{202e}' => true,
        _ => letter.is_control(),
    }
}

/// Whether text can stand in a paragraph as it is.
pub(crate) fn is_clean(text: &str) -> bool {
    !text.chars().any(is_foreign)
}

/// Text from a file without the characters that cannot stand in a paragraph. Those that end a line or a
/// paragraph elsewhere become `\n`, so that they still keep words apart. A form feed is only dropped.
pub(crate) fn without_foreign(text: &str) -> String {
    if is_clean(text) {
        return text.to_owned();
    }
    let letters = text.chars().filter_map(|letter| match letter {
        '\u{b}' | '\u{85}' | '\u{2028}' | '\u{2029}' => Some('\n'),
        _ => (!is_foreign(letter)).then_some(letter),
    });
    letters.collect()
}

/// Cuts text from outside into clean paragraphs. There is always at least one, which may be empty.
/// Every kind of line ending starts a new one. U+2028 and the vertical tab, which word processors use
/// for a line break inside a paragraph, become `\n`. Other characters that cannot stand in a paragraph
/// are dropped.
pub(crate) fn clean_lines(text: &str) -> Vec<String> {
    let mut lines = vec![];
    let mut line = String::new();
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '\r' | '\n' | '\u{c}' | '\u{85}' | '\u{2029}' => {
                if letter == '\r' {
                    letters.next_if_eq(&'\n');
                }
                lines.push(std::mem::take(&mut line));
            }
            '\u{b}' | '\u{2028}' => line.push('\n'),
            _ if is_foreign(letter) => {}
            _ => line.push(letter),
        }
    }
    lines.push(line);
    lines
}

#[cfg(test)]
mod tests {
    use super::{Before, byte_at};

    #[test]
    fn every_place_in_a_long_text_is_found() {
        // Letters of one to four bytes, so that a stride ends inside of some of them.
        for unit in ["a", "é", "a—", "😀é", "abcdefg😀"] {
            for letters in [0, 1, 511, 512, 513, 1_500] {
                let text: String = unit.chars().cycle().take(letters).collect();
                let starts = text.char_indices().map(|(byte, _)| byte);
                let places: Vec<usize> = starts.chain([text.len()]).collect();
                for (at, byte) in places.iter().enumerate() {
                    assert_eq!(byte_at(&text, at), Some(*byte), "{unit} {letters} {at}");
                }
                assert_eq!(byte_at(&text, letters + 1), None);
            }
        }
    }

    #[test]
    fn a_place_is_the_same_wherever_one_comes_from() {
        for unit in ["a", "a—", "abcdefg😀", "😀é"] {
            let text: String = unit.chars().cycle().take(1_500).collect();
            let starts = text.char_indices().map(|(byte, _)| byte);
            let places = starts.chain([text.len()]);
            let places: Vec<Before> = places.map(|byte| Before::all_of(&text[..byte])).collect();
            for from in places.iter().step_by(83).chain(places.last()) {
                for (at, to) in places.iter().enumerate().step_by(7) {
                    assert_eq!(from.go_to(&text, at), Some(*to), "{unit} {from:?}");
                }
                assert_eq!(from.go_to(&text, 1_500), places.last().copied());
                assert_eq!(from.go_to(&text, 1_501), None);
            }
        }
    }
}
