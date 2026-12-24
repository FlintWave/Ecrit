// SPDX-License-Identifier: MIT
//! Offset-preserving scan of Fountain source.
//!
//! [`scan`] splits the source into logical lines that borrow byte ranges from
//! the original string instead of rewriting it into owned per-line [`String`]s.
//! Boneyards (`/* */`) and notes (`[[ ]]`) are recorded rather than deleted.

use std::borrow::Cow;

use super::super::range::Range;
use super::super::screenplay::{Boneyard, Note};
use crate::text::is_foreign;

/// A byte range into the source.
pub type Span = Range<usize>;

/// A Fountain source string split into logical lines, with the boneyards and
/// notes that were removed from them kept aside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    pub lines: Vec<LogicalLine>,
    pub boneyards: Vec<Boneyard>,
    pub notes: Vec<Note>,
}

/// One logical line of the source.
///
/// Usually one physical line, but a boneyard or note that contains newlines
/// fuses the physical lines it spans into a single logical line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogicalLine {
    /// 1-based physical line number where the logical line begins.
    pub start_line: usize,
    /// Byte range of the logical line, excluding the terminating newline.
    pub range: Span,
    /// The above `range` split into visible text and removed fragments.
    /// Concatenating the [`Segment::Text`] pieces gives the line's content.
    pub segments: Vec<Segment>,
    /// Every [`Segment::Text`], with the length of the visible text before it.
    texts: Vec<(usize, Span)>,
}

impl LogicalLine {
    fn new(start_line: usize, range: Span, segments: Vec<Segment>) -> Self {
        let mut texts = Vec::new();
        let mut before = 0;
        for segment in &segments {
            if let Segment::Text(span) = segment {
                texts.push((before, *span));
                before += span.end - span.start;
            }
        }
        LogicalLine {
            start_line,
            range,
            segments,
            texts,
        }
    }

    /// The notes and boneyards in the line, in order.
    pub fn fragments(&self) -> impl Iterator<Item = Span> {
        self.segments.iter().filter_map(|segment| match segment {
            Segment::Ignored(span) => Some(*span),
            _ => None,
        })
    }

    /// Whether the line has no visible text and is not empty either, but one note or boneyard.
    pub fn is_one_fragment(&self, src: &str) -> bool {
        self.fragments().take(2).count() == 1 && self.text(src).trim_matches(is_blank).is_empty()
    }

    /// The visible content of the line, that is its [`Segment::Text`] pieces joined.
    ///
    /// Borrows when possible, that is with zero or one [`Segment::Text`].
    pub fn text<'s>(&self, src: &'s str) -> Cow<'s, str> {
        let mut texts = self.segments.iter().filter_map(|segment| match segment {
            Segment::Text(span) => Some(&src[*span]),
            Segment::Ignored(_) | Segment::Foreign(_) => None,
        });
        match (texts.next(), texts.next()) {
            (None, _) => Cow::Borrowed(""),
            (Some(only), None) => Cow::Borrowed(only),
            (Some(first), Some(second)) => {
                let mut joined = String::from(first);
                joined.push_str(second);
                joined.extend(texts);
                Cow::Owned(joined)
            }
        }
    }
}

impl LogicalLine {
    /// The range in the source corresponding to the byte range of some visible text.
    ///
    /// The visible text has its notes and boneyards removed, so an offset into it is only an
    /// offset into the source up to the first removed fragment. This translates other ranges into
    /// their source positions.
    ///
    /// A range that sits next to or between removed fragments includes only the visible parts of it, but a range that spans a fragment includes it.
    pub fn source_range(&self, text: Range<usize>) -> Span {
        Span::from(self.source_offset(text.start, false)..self.source_offset(text.end, true))
    }

    /// The source offset of a byte offset in the visible text. An offset at the seam between two
    /// text pieces is the start of the next piece for a range start, and the end of the previous
    /// piece for a range end (`is_end`).
    ///
    /// The offset at the very end of the visible text is the end of the last text piece for both a
    /// start and an end, so that an empty range there stays empty rather than reaching past a
    /// trailing removed fragment.
    fn source_offset(&self, offset: usize, is_end: bool) -> usize {
        let after = self
            .texts
            .partition_point(|(before, _)| *before < offset || (!is_end && *before == offset));
        match self.texts.get(after.saturating_sub(1)) {
            Some((before, span)) => (span.start + offset - before).min(span.end),
            None => self.range.end,
        }
    }
}

/// A slice of a [`LogicalLine`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Segment {
    /// Visible screenplay text.
    Text(Span),
    /// A removed fragment of the text.
    ///
    /// Either a boneyard or a note, these are also tracked on the
    /// resulting [`Scan`] struct.
    Ignored(Span),
    /// Characters that nobody can see and that the document cannot hold.
    Foreign(Span),
}

/// Whether a character is blank space to Fountain. Other kinds of space, like the non-breaking one,
/// were put there on purpose.
pub fn is_blank(letter: char) -> bool {
    letter == ' ' || letter == '\t'
}

/// Splits `src` into logical lines without allocating a rewritten copy, pulling
/// boneyards and notes aside as it goes.
///
/// Tabs are left as-is and expanding them is left to the caller.
#[cfg(test)]
pub fn scan(src: &str) -> Scan {
    scan_from(src, 0)
}

/// Like [`scan`], starting at `from`, where a line has to start.
pub fn scan_from(src: &str, from: usize) -> Scan {
    let mut lines = Vec::new();
    let mut boneyards = Vec::new();
    let mut notes = Vec::new();

    let mut physical_line = 1 + newlines(&src[..from]);
    let mut line_start = from;
    let mut line_start_line = physical_line;

    let mut segments: Vec<Segment> = Vec::new();
    let mut segment_text_start = from;

    // Where the last boneyard can close, and how far there is no end for a note. Without them, a file
    // with many marks that are never closed would be searched to its end for each.
    let last_boneyard_close = src.rfind("*/");
    let mut no_note_close_before = from;

    let mut pos = from;
    loop {
        match find_marker(src, pos) {
            Some(Marker::Note(open)) if open < no_note_close_before => pos = open + 2,
            Some(Marker::Note(open)) => match note_close(src, open) {
                Ok(close) => {
                    push_text(&mut segments, segment_text_start, open);
                    let span = Span::from(open..close);
                    let inner = Span::from(open + 2..close - 2);
                    physical_line += newlines(&src[span]);
                    segments.push(Segment::Ignored(span));
                    notes.push(Note {
                        span,
                        inner,
                        text: src[inner].to_string(),
                    });
                    segment_text_start = close;
                    pos = close;
                }
                // Not a note so the `[[` is literal, keep it in the pending text run.
                Err(end) => {
                    no_note_close_before = end;
                    pos = open + 2;
                }
            },
            // Not a boneyard so the `/*` is literal.
            Some(Marker::Boneyard(open)) if last_boneyard_close.is_none_or(|c| c < open + 2) => {
                pos = open + 2;
            }
            Some(Marker::Boneyard(open)) => {
                push_text(&mut segments, segment_text_start, open);
                let close = src[open + 2..]
                    .find("*/")
                    .map_or(src.len(), |i| open + 2 + i);
                let span = Span::from(open..close + 2);
                let inner = Span::from(open + 2..close);
                physical_line += newlines(&src[inner]);
                segments.push(Segment::Ignored(span));
                boneyards.push(Boneyard {
                    span,
                    inner,
                    text: src[inner].to_string(),
                });
                segment_text_start = span.end;
                pos = span.end;
            }
            Some(Marker::Foreign(start, end)) => {
                push_text(&mut segments, segment_text_start, start);
                segments.push(Segment::Foreign(Span::from(start..end)));
                segment_text_start = end;
                pos = end;
            }
            Some(Marker::Newline(nl)) => {
                push_text(&mut segments, segment_text_start, nl);
                lines.push(LogicalLine::new(
                    line_start_line,
                    Span::from(line_start..nl),
                    std::mem::take(&mut segments),
                ));
                physical_line += 1;
                line_start = nl + 1;
                line_start_line = physical_line;
                segment_text_start = nl + 1;
                pos = nl + 1;
            }
            None => {
                push_text(&mut segments, segment_text_start, src.len());
                let range = Span::from(line_start..src.len());
                let line = LogicalLine::new(line_start_line, range, segments);
                // Drop the final line when there is nothing in it:
                // a trailing newline or empty input.
                if range.start < range.end {
                    lines.push(line);
                }
                break;
            }
        }
    }

    Scan {
        lines,
        boneyards,
        notes,
    }
}

/// If the `[[` at `open` starts a closed note, returns the offset just past the
/// closing `]]`. When the `[[` is only literal text, because no `]]` arrives
/// before an empty line or end of input, returns where that is.
///
/// An empty line in this context has nothing in it that can be seen. Two spaces
/// or more hold it.
fn note_close(src: &str, open: usize) -> Result<usize, usize> {
    // Never further than to the first `]]`, so that many notes in one line take linear time.
    let bytes = src.as_bytes();
    let mut i = open + 2;
    while i < bytes.len() {
        match bytes[i] {
            b']' if bytes.get(i + 1) == Some(&b']') => return Ok(i + 2),
            // The `[[`'s own line cannot be the blank line that breaks a note.
            b'\n' if breaks_note(&src[i + 1..]) => return Err(i + 1),
            _ => i += 1,
        }
    }
    Err(src.len())
}

/// Whether `src` starts with an empty line, which ends the search for the `]]` of a note.
pub fn breaks_note(src: &str) -> bool {
    let line = src.split('\n').next().unwrap_or_default();
    let is_empty = line
        .chars()
        .all(|letter| is_blank(letter) || is_foreign(letter));
    is_empty && !holds_blank_line(line)
}

/// Whether a line is an intentional blank line in a dialogue or a note: two spaces or more, and nothing
/// else that counts.
pub fn holds_blank_line(line: &str) -> bool {
    let mut letters = line
        .chars()
        .filter(|letter| !is_foreign(*letter))
        .peekable();
    let is_first_a_space = letters.next_if_eq(&' ').is_some();
    is_first_a_space && letters.peek().is_some() && letters.all(|letter| letter == ' ')
}

/// The earliest marker [`find_marker`] found.
enum Marker {
    /// A `[[` note opener.
    Note(usize),
    /// A `/*` boneyard opener.
    Boneyard(usize),
    /// A `\n`.
    Newline(usize),
    /// The start and end of a character that the document cannot hold.
    Foreign(usize, usize),
}

/// Scans `src[from..]` for the earliest `[[` note opener, `/*` boneyard opener,
/// newline, or character that the document cannot hold.
fn find_marker(src: &str, from: usize) -> Option<Marker> {
    let bytes = src.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        match bytes[i] {
            b'\n' => return Some(Marker::Newline(i)),
            b'[' if bytes.get(i + 1) == Some(&b'[') => return Some(Marker::Note(i)),
            b'/' if bytes.get(i + 1) == Some(&b'*') => return Some(Marker::Boneyard(i)),
            // Every foreign character starts with one of these bytes.
            0..0x20 | 0x7f | 0xc2 | 0xe2 | 0xef => {
                let letter = src[i..].chars().next()?;
                let end = i + letter.len_utf8();
                if is_foreign(letter) {
                    return Some(Marker::Foreign(i, end));
                }
                i = end;
            }
            _ => i += 1,
        }
    }
    None
}

/// The number of newlines in a &str.
fn newlines(text: &str) -> usize {
    text.bytes().filter(|&b| b == b'\n').count()
}

/// Pushes a [`Segment::Text`] to the list,
/// guards so that zero size segments aren't appended.
fn push_text(segments: &mut Vec<Segment>, start: usize, end: usize) {
    if start < end {
        segments.push(Segment::Text(Span::from(start..end)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(src: &str) -> Vec<(usize, String)> {
        scan(src)
            .lines
            .iter()
            .map(|l| (l.start_line, l.text(src).into_owned()))
            .collect()
    }

    fn assert_lines(src: &str, expected: &[(usize, &str)]) {
        let expected: Vec<(usize, String)> = expected
            .iter()
            .map(|(n, s)| (*n, (*s).to_string()))
            .collect();
        assert_eq!(lines(src), expected);
    }

    #[test]
    fn splits_on_newlines() {
        assert_lines("Hello\nWorld", &[(1, "Hello"), (2, "World")]);
    }

    #[test]
    fn empty_input_has_no_lines() {
        assert!(scan("").lines.is_empty());
    }

    #[test]
    fn trailing_newline_adds_no_line() {
        assert_lines("Hello\n", &[(1, "Hello")]);
    }

    #[test]
    fn blank_lines_are_kept() {
        assert_lines(
            "\n\na\n\nb",
            &[(1, ""), (2, ""), (3, "a"), (4, ""), (5, "b")],
        );
    }

    #[test]
    fn tabs_are_not_expanded() {
        assert_lines("a\tb", &[(1, "a\tb")]);
    }

    #[test]
    fn line_ranges_are_byte_offsets() {
        // "café " is 6 bytes, the em dash is 3.
        let s = scan("café —\nx");
        assert_eq!(s.lines[0].range, Span::from(0..9));
        assert_eq!(s.lines[1].range, Span::from(10..11));
        assert!(s.boneyards.is_empty());
        assert!(s.notes.is_empty());
    }

    #[test]
    fn boneyard_mid_line_joins_the_surrounding_text() {
        assert_lines("Hello /* removed */ World", &[(1, "Hello  World")]);
        let s = scan("Hello /* removed */ World");
        assert_eq!(
            s.boneyards,
            [Boneyard {
                span: Span::from(6..19),
                inner: Span::from(8..17),
                text: " removed ".to_string(),
            }]
        );
        assert_eq!(
            s.lines[0].segments,
            [
                Segment::Text(Span::from(0..6)),
                Segment::Ignored(Span::from(6..19)),
                Segment::Text(Span::from(19..25)),
            ]
        );
    }

    #[test]
    fn boneyard_on_its_own_line_leaves_an_empty_line() {
        assert_lines(
            "Hello\n/* removed */\nWorld",
            &[(1, "Hello"), (2, ""), (3, "World")],
        );
    }

    #[test]
    fn multiline_boneyard_fuses_the_lines_it_spans() {
        assert_lines(
            "Hello\n/* multi\nline\nboneyard */\nWorld",
            &[(1, "Hello"), (2, ""), (5, "World")],
        );
    }

    #[test]
    fn multiline_boneyard_mid_line() {
        assert_lines("Hello /* multi\nline */ World", &[(1, "Hello  World")]);
    }

    #[test]
    fn blank_source_lines_inside_a_boneyard_do_not_count_as_lines() {
        assert_lines(
            "Line1\n/*\n\n\n*/\nLine2",
            &[(1, "Line1"), (2, ""), (6, "Line2")],
        );
    }

    #[test]
    fn unterminated_boneyard_is_text() {
        assert_lines("foo /* bar", &[(1, "foo /* bar")]);
        assert!(scan("foo /* bar").boneyards.is_empty());
    }

    #[test]
    fn closed_note_is_removed_and_recorded() {
        assert_lines("Hello [[a note]] World", &[(1, "Hello  World")]);
        let s = scan("Hello [[a note]] World");
        assert_eq!(
            s.notes,
            [Note {
                span: Span::from(6..16),
                inner: Span::from(8..14),
                text: "a note".to_string(),
            }]
        );
    }

    #[test]
    fn multiline_note_fuses_the_lines_it_spans() {
        assert_lines("Hello [[a\nnote]] World", &[(1, "Hello  World")]);
    }

    #[test]
    fn source_lines_are_preserved_after_a_multiline_note() {
        assert_lines(
            "Line1\n[[a\nmultiline\nnote]]\nLine2",
            &[(1, "Line1"), (2, ""), (5, "Line2")],
        );
    }

    #[test]
    fn a_blank_line_breaks_an_unclosed_note_which_reverts_to_text() {
        assert_lines(
            "Hello [[a note\n\nWorld",
            &[(1, "Hello [[a note"), (2, ""), (3, "World")],
        );
        assert!(scan("Hello [[a note\n\nWorld").notes.is_empty());
    }

    #[test]
    fn a_single_space_line_also_breaks_an_unclosed_note() {
        assert_lines(
            "Hello [[a note\n \nWorld",
            &[(1, "Hello [[a note"), (2, " "), (3, "World")],
        );
    }

    #[test]
    fn a_line_with_a_letter_does_not_break_an_unclosed_note() {
        assert_lines(
            "Hello [[a note,\na\nWorld",
            &[(1, "Hello [[a note,"), (2, "a"), (3, "World")],
        );
    }

    #[test]
    fn note_unclosed_at_end_of_input_reverts_to_text() {
        assert_lines("Hello [[a note", &[(1, "Hello [[a note")]);
        assert!(scan("Hello [[a note").notes.is_empty());
    }

    #[test]
    fn boneyards_inside_a_closed_note_are_part_of_the_note() {
        let src = "Hello [[a /* b1 */ note /* b2 */ here]] World";
        assert_lines(src, &[(1, "Hello  World")]);
        let s = scan(src);
        assert_eq!(s.notes.len(), 1);
        assert_eq!(s.boneyards.len(), 0);
    }

    #[test]
    fn a_boneyard_only_line_inside_a_note_breaks_it() {
        assert_lines(
            "Hello [[a note\n/* boneyard */\nWorld",
            &[(1, "Hello [[a note"), (2, ""), (3, "World")],
        );
    }

    #[test]
    fn a_note_that_opens_at_end_of_line_can_close_on_the_next() {
        // Regression test so that when nothing follows `[[` on its line,
        // that doesn't count as a blank line which ends the note.
        let src = "Some action [[\nTODO fix ]]\nMore action";
        assert_lines(src, &[(1, "Some action "), (3, "More action")]);
        assert_eq!(scan(src).notes.len(), 1);
    }

    #[test]
    fn two_spaces_around_a_boneyard_do_not_break_the_note() {
        // With the boneyard deleted the middle line is "  " (two spaces), which
        // is not a blank line, so the note stays open and closes at `]]`.
        let src = "a [[X\n  /* c */\nY]] z";
        assert_lines(src, &[(1, "a  z")]);
        assert_eq!(scan(src).notes.len(), 1);
    }

    #[test]
    fn boneyard_then_note_on_consecutive_lines() {
        assert_lines(
            "/* boneyard */\n[[a note]]\nWorld",
            &[(1, ""), (2, ""), (3, "World")],
        );
    }

    /// The source slices that the given ranges of the visible text of the first line map to.
    fn mapped<'s>(src: &'s str, texts: &[Range<usize>]) -> Vec<&'s str> {
        let line = &scan(src).lines[0];
        texts
            .iter()
            .map(|text| &src[line.source_range(*text)])
            .collect()
    }

    #[test]
    fn source_range_of_a_clean_line_is_the_text_range() {
        assert_eq!(mapped("BOB (V.O.)", &[Range::from(5..9)]), ["V.O."]);
    }

    #[test]
    fn source_range_skips_a_note_before_the_text() {
        // The visible text is "BOB  (V.O.)".
        let src = "BOB [[loud]] (V.O.)";
        assert_eq!(mapped(src, &[Range::from(6..10)]), ["V.O."]);
    }

    #[test]
    fn source_range_skips_a_boneyard_before_the_text() {
        // The visible text is "BOB (V.O.)".
        let src = "BOB /* x */(V.O.)";
        assert_eq!(mapped(src, &[Range::from(5..9)]), ["V.O."]);
    }

    #[test]
    fn source_range_stays_on_the_text_side_of_a_seam() {
        // The visible text is "ab", with the note between the two letters.
        let src = "a[[n]]b";
        assert_eq!(
            mapped(src, &[Range::from(0..1), Range::from(1..2)]),
            ["a", "b"]
        );
    }

    #[test]
    fn source_range_spanning_a_removed_fragment_includes_it() {
        let src = "a[[n]]b";
        assert_eq!(mapped(src, &[Range::from(0..2)]), [src]);
    }

    #[test]
    fn empty_source_range_at_the_end_before_a_trailing_note_stays_empty() {
        // The visible text is "#", the empty range sits right after it.
        let line = &scan("#[[x]]").lines[0];
        let visible = Range::from(1..1);
        let in_source = Range::from(1..1);
        assert_eq!(line.source_range(visible), in_source);
    }

    #[test]
    fn empty_source_range_at_the_end_before_a_trailing_boneyard_stays_empty() {
        let line = &scan("#/* x */").lines[0];
        let visible = Range::from(1..1);
        let in_source = Range::from(1..1);
        assert_eq!(line.source_range(visible), in_source);
    }

    #[test]
    fn source_range_works_across_fused_lines() {
        // The boneyard fuses both physical lines, the visible text is "ab".
        let src = "a/* x\ny */b";
        assert_eq!(mapped(src, &[Range::from(1..2)]), ["b"]);
    }

    #[test]
    fn a_bare_double_bracket_is_literal_text() {
        assert_lines("This is [[ not right", &[(1, "This is [[ not right")]);
    }
}
