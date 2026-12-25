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
    let (mut passed, mut left) = (0, at);
    // Counting goes many times faster than walking, and a paragraph can be very long.
    while text.len() - passed > 512 {
        let mut next = passed + 512;
        while !text.is_char_boundary(next) {
            next -= 1;
        }
        let letters = length(&text[passed..next]);
        if letters > left {
            break;
        }
        (passed, left) = (next, left - letters);
    }
    let starts = text[passed..].char_indices().map(|(byte, _)| passed + byte);
    starts.chain([text.len()]).nth(left)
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
    use super::byte_at;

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
}
