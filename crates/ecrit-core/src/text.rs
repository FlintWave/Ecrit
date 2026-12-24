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
    let starts = text.char_indices().map(|(byte, _)| byte);
    starts.chain([text.len()]).nth(at)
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
