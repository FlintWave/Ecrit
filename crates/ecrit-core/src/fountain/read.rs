// SPDX-License-Identifier: GPL-3.0-or-later
//! Turns what the parser found into the lines of a script.
//!
//! The parser says what each line is and where it stands. The text of a paragraph is taken from the
//! file itself, without the marks that only say what a line is.

use std::borrow::Cow;

use super::rustwell::parser::scanner::{LogicalLine, Segment, is_blank, scan_from};
use super::rustwell::parser::{parse_lines, parse_title};
use super::rustwell::range::Range as Span;
use super::rustwell::screenplay::{Dialogue, DialogueElement, Element};
use super::source::{File, Kept, Space, line_ending};
use super::spell::open_marks;
use super::{Encoding, Opened, Source, TitleBlock, TitlePage, Unreadable};
use crate::ids::ParaId;
use crate::paragraph::{ParaKind, Paragraph};
use crate::text::{is_foreign, without_foreign};

/// More than a hundred feature films. What is larger was picked by mistake.
const MOST_BYTES: usize = 32 * 1024 * 1024;

pub fn read(file: &[u8]) -> Result<Opened, Unreadable> {
    if file.len() > MOST_BYTES {
        return Err(Unreadable::TooLarge);
    }
    let file = std::str::from_utf8(file).map_err(|error| not_utf8(file, error.valid_up_to()))?;
    if !is_text(file) {
        return Err(Unreadable::NotText);
    }
    Ok(open(file))
}

fn not_utf8(file: &[u8], at: usize) -> Unreadable {
    let has_mark = file.starts_with(&[0xff, 0xfe]) || file.starts_with(&[0xfe, 0xff]);
    // Every second byte of most text in UTF-16 is one of these. In the old encodings none is.
    let is_odd = |byte: &&u8| **byte < 0x20 && !b"\t\n\r\x0c\x1a".contains(byte);
    let odd = file.iter().filter(is_odd).count();
    let looks_like = if has_mark || odd * 4 >= file.len() {
        Some(Encoding::Utf16)
    } else {
        (odd == 0).then_some(Encoding::OldWindows)
    };
    let before = View::new(std::str::from_utf8(&file[..at]).unwrap_or_default());
    Unreadable::NotUtf8 {
        at,
        line: before.text.matches('\n').count() + 1,
        looks_like,
    }
}

/// Whether a character has no place in a text file.
pub(super) fn is_control(letter: char) -> bool {
    letter.is_control() && !matches!(letter, '\t' | '\n' | '\r')
}

/// A file in UTF-16 can pass for UTF-8 that is full of control characters. A few of them are found in
/// real scripts and do no harm.
pub(super) fn is_text(file: &str) -> bool {
    let odd = file.chars().filter(|letter| is_control(*letter)).count();
    odd * 10 <= file.chars().count()
}

/// A file as the parser sees it: without a byte order mark, and with `\n` for every line ending.
pub(super) struct View<'a> {
    pub text: Cow<'a, str>,
    /// Where it starts in the file.
    start: usize,
    /// Every `\n` that stands for a `\r\n`.
    shortened: Vec<usize>,
}

impl<'a> View<'a> {
    pub fn new(file: &'a str) -> Self {
        let whole = file.strip_prefix('\u{feff}').unwrap_or(file);
        let start = file.len() - whole.len();
        let mut shortened = vec![];
        if !whole.contains('\r') {
            return Self {
                text: Cow::Borrowed(whole),
                start,
                shortened,
            };
        }
        let mut text = String::with_capacity(whole.len());
        let mut rest = whole;
        while let Some(at) = rest.find('\r') {
            text.push_str(&rest[..at]);
            rest = &rest[at + 1..];
            if let Some(after) = rest.strip_prefix('\n') {
                shortened.push(text.len());
                rest = after;
            }
            text.push('\n');
        }
        text.push_str(rest);
        Self {
            text: Cow::Owned(text),
            start,
            shortened,
        }
    }

    /// Where a place in the view is in the file.
    pub fn place(&self, at: usize) -> usize {
        self.start + at + self.shortened.partition_point(|shortened| *shortened < at)
    }
}

/// One line of the script, or several that a note or cut text ties together. The places are those in
/// the file, from the start of the line to its end without the line ending.
#[derive(Debug)]
pub(super) struct Line {
    pub kind: ParaKind,
    /// Whether it starts a paragraph. Otherwise it belongs to the one above.
    pub starts: bool,
    pub text: String,
    pub start: usize,
    pub end: usize,
}

pub(super) struct Script {
    pub title_page: TitlePage,
    pub lines: Vec<Line>,
    /// Where the hidden block at the end starts, if there is one, and otherwise the end of the file.
    pub hidden: usize,
}

/// Reads a whole file.
pub(super) fn read_lines(file: &str) -> Script {
    let view = View::new(file);
    let src: &str = &view.text;
    let (title, start) = parse_title(src);
    let scanned = scan_from(src, start).lines;
    let shown = without_hidden_blocks(src, &scanned);
    let elements = parse_lines(src, &scanned);
    let mut found = vec![];
    for element in &elements {
        lines_of(&element.inner, element.span, &mut found);
    }
    let mut found = found.into_iter().peekable();

    let mut lines: Vec<Line> = vec![];
    let mut blank: Vec<Span<usize>> = vec![];
    // Marks in the paragraph so far that open a note or cut text only once their joiners are gone.
    let (mut opens_note, mut opens_cut) = (false, false);
    for logical in &scanned[..shown] {
        let (kind, starts) = match found.next_if(|(_, _, range)| *range == logical.range) {
            Some((kind, starts, _)) => (kind, starts),
            None if logical.is_one_fragment(src) => (hidden_kind(src, logical), true),
            None => {
                blank.push(logical.range);
                continue;
            }
        };
        // A blank line between paragraphs is their spacing, and so is a second one before a heading.
        // Each further one is an empty paragraph. Those before the first paragraph are not shown.
        let after = usize::from(kind == ParaKind::SceneHeading);
        let empty = 1..blank.len().saturating_sub(after).max(1);
        if !lines.is_empty() {
            for range in blank.get(empty).unwrap_or_default() {
                lines.push(Line {
                    kind: ParaKind::Action,
                    starts: true,
                    text: String::new(),
                    start: view.place(range.start),
                    end: view.place(range.end),
                });
            }
        }
        let text = text_of(src, kind, logical);
        // In one paragraph they would find an end that they do not have in the file, and what can be
        // seen would be hidden.
        let would_close = opens_note && text.contains("]]") || opens_cut && text.contains("*/");
        let goes_on =
            |above: &Line| !starts && !would_close && blank.is_empty() && above.kind == kind;
        let starts = !lines.last().is_some_and(goes_on);
        blank.clear();
        if starts {
            (opens_note, opens_cut) = (false, false);
        }
        if text.contains("[[") || text.contains("/*") {
            let (notes, cuts) = open_marks(&text);
            opens_note |= !notes.is_empty();
            opens_cut |= !cuts.is_empty();
        }
        lines.push(Line {
            kind,
            starts,
            text,
            start: view.place(logical.range.start),
            end: view.place(logical.range.end),
        });
    }

    let hidden = scanned
        .get(shown)
        .map_or(src.len(), |line| line.range.start);
    let title_page = title.map_or_else(TitlePage::default, |title| {
        let first = title
            .entries
            .first()
            .map_or(0, |entry| entry.key.span.start);
        let first = src[..first].rfind('\n').map_or(0, |end| end + 1);
        let last = src[..start].strip_suffix('\n').map_or(start, str::len);
        let entries = title.entries.iter().map(|entry| {
            let values = entry.values.iter();
            let values = values.map(|value| without_foreign(&src[value.span]));
            (without_foreign(&src[entry.key.span]), values.collect())
        });
        TitlePage {
            text: file[view.place(first)..view.place(last)].to_owned(),
            entries: entries.collect(),
        }
    });
    Script {
        title_page,
        lines,
        hidden: view.place(hidden),
    }
}

/// The keys of a title page, each with its lines.
pub(super) fn title_blocks(page: &str) -> Vec<TitleBlock> {
    let view = View::new(page);
    let src: &str = &view.text;
    let (title, end) = parse_title(src);
    let entries = title.map_or_else(Vec::new, |title| title.entries);
    let line_start = |at: usize| src[..at].rfind('\n').map_or(0, |end| end + 1);
    let starts = entries.iter().map(|entry| line_start(entry.key.span.start));
    let ends = starts.clone().skip(1).chain([end]);
    let blocks = entries.iter().zip(starts.zip(ends));
    let blocks = blocks.map(|(entry, (start, end))| TitleBlock {
        key: without_foreign(&src[entry.key.span]),
        values: entry
            .values
            .iter()
            .map(|value| without_foreign(&src[value.span]))
            .collect(),
        text: src[start..end].trim_end_matches('\n').to_owned(),
    });
    blocks.collect()
}

/// Every line of an element: its kind, whether it starts a paragraph for sure, and its range.
fn lines_of(element: &Element, range: Span<usize>, found: &mut Vec<(ParaKind, bool, Span<usize>)>) {
    let mut block = |kind, lines: &super::rustwell::screenplay::Lines| {
        let lines = lines.iter().enumerate();
        found.extend(lines.map(|(n, line)| (kind, n == 0, line.span)));
    };
    match element {
        Element::Action { lines, .. } => block(ParaKind::Action, lines),
        Element::Lyrics(lines) => block(ParaKind::Lyric, lines),
        Element::CenteredText(lines) => block(ParaKind::Centered, lines),
        Element::Synopsis(lines) => block(ParaKind::Synopsis, lines),
        Element::Section { depth, .. } => found.push((ParaKind::Section(*depth), true, range)),
        Element::Heading { .. } => found.push((ParaKind::SceneHeading, true, range)),
        Element::Transition { .. } => found.push((ParaKind::Transition, true, range)),
        Element::PageBreak => found.push((ParaKind::PageBreak, true, range)),
        Element::Dialogue(dialogue) => lines_of_dialogue(dialogue, found),
        Element::DualDialogue { primary, dual } => {
            lines_of_dialogue(&primary.inner, found);
            lines_of_dialogue(&dual.inner, found);
        }
    }
}

fn lines_of_dialogue(dialogue: &Dialogue, found: &mut Vec<(ParaKind, bool, Span<usize>)>) {
    found.push((ParaKind::Character, true, dialogue.character.span));
    found.extend(dialogue.elements.iter().map(|part| match &part.inner {
        DialogueElement::Parenthetical(_) => (ParaKind::Parenthetical, true, part.span),
        DialogueElement::Line(_) => (ParaKind::Dialogue, false, part.span),
        DialogueElement::Lyric(_) => (ParaKind::Lyric, false, part.span),
    }));
}

fn hidden_kind(src: &str, line: &LogicalLine) -> ParaKind {
    let first = line.fragments().next();
    if first.is_some_and(|range| src[range].starts_with("[[")) {
        ParaKind::Note
    } else {
        ParaKind::CutText
    }
}

/// How many lines there are without the hidden blocks of Beat at the end of the file.
fn without_hidden_blocks(src: &str, lines: &[LogicalLine]) -> usize {
    let mut shown = lines.len();
    for (n, line) in lines.iter().enumerate().rev() {
        let is_block = line.is_one_fragment(src)
            && line
                .fragments()
                .next()
                .is_some_and(|range| is_settings_of_beat(&src[range]));
        if is_block {
            shown = n;
        } else if line.fragments().next().is_some()
            || !line.text(src).trim_matches(is_blank).is_empty()
        {
            break;
        }
    }
    shown
}

/// Whether cut text is what Beat keeps at the end of a file, and holds nothing else. Its settings stand
/// between two words, behind a sentence for people who open the file elsewhere.
pub(super) fn is_settings_of_beat(cut: &str) -> bool {
    let inside = cut
        .strip_prefix("/*")
        .and_then(|cut| cut.strip_suffix("*/"));
    let Some((before, settings)) = inside.and_then(|inside| inside.split_once("BEAT:")) else {
        return false;
    };
    let sentence = before.trim_start_matches('*').trim().replace('’', "'");
    let is_known = sentence.is_empty() || sentence.starts_with("If you're seeing this");
    is_known && !sentence.contains('\n') && settings.trim_end().ends_with("END_BEAT")
}

/// The text of a line without its marks.
fn text_of(src: &str, kind: ParaKind, line: &LogicalLine) -> String {
    let (mark, most) = match kind {
        ParaKind::PageBreak => return String::new(),
        ParaKind::Note | ParaKind::CutText => {
            let inside = line.fragments().next();
            let inside = inside.map(|range| &src[range.start + 2..range.end - 2]);
            return without_foreign(inside.unwrap_or_default());
        }
        ParaKind::Action => ('!', 1),
        ParaKind::SceneHeading => ('.', 1),
        ParaKind::Character => ('@', 1),
        ParaKind::Transition | ParaKind::Centered => ('>', 1),
        ParaKind::Lyric => ('~', 1),
        ParaKind::Synopsis => ('=', 1),
        ParaKind::Section(depth) => ('#', depth.into()),
        _ => (' ', 0),
    };
    let marks = marks_at_start(src, line, mark, most);
    let mut text = String::with_capacity(line.range.end - line.range.start);
    let mut from = line.range.start;
    for at in &marks {
        text.push_str(&src[from..*at]);
        from = at + mark.len_utf8();
    }
    let mut rest = &src[from..line.range.end];
    if kind == ParaKind::Action {
        return without_foreign(&(text + rest));
    }

    // Spaces at the start of the line mean nothing, and those behind the mark belong to it.
    let skip = |letter: char| is_blank(letter) || is_foreign(letter);
    text.drain(..text.len() - text.trim_start_matches(skip).len());
    if text.is_empty() || !marks.is_empty() {
        rest = rest.trim_start_matches(skip);
    }
    let closer = if kind == ParaKind::Centered {
        last_letter(src, line)
    } else {
        None
    };
    if let Some(closer) = closer {
        let start = line.range.end - rest.len();
        text.push_str(src[start.min(closer)..closer].trim_end_matches(skip));
        rest = src[closer + 1..line.range.end].trim_end_matches(skip);
    }
    text.push_str(rest);
    without_foreign(&text)
}

/// The letters of a line that count when its kind is judged, with their places.
fn letters<'a>(src: &'a str, line: &'a LogicalLine) -> impl Iterator<Item = (usize, char)> {
    let texts = line.segments.iter().filter_map(|segment| match segment {
        Segment::Text(range) => Some(*range),
        _ => None,
    });
    texts.flat_map(|range| {
        let letters = src[range].char_indices();
        letters.map(move |(at, letter)| (range.start + at, letter))
    })
}

fn marks_at_start(src: &str, line: &LogicalLine, mark: char, most: usize) -> Vec<usize> {
    let letters = letters(src, line).skip_while(|(_, letter)| is_blank(*letter));
    let marks = letters.take_while(|(_, letter)| *letter == mark).take(most);
    marks.map(|(at, _)| at).collect()
}

fn last_letter(src: &str, line: &LogicalLine) -> Option<usize> {
    let letters = letters(src, line).filter(|(_, letter)| !is_blank(*letter));
    letters.last().map(|(at, _)| at)
}

/// The paragraphs that lines make up, and where each stands in the file.
pub(super) fn paragraphs_of(lines: Vec<Line>) -> (Vec<Paragraph>, Vec<std::ops::Range<usize>>) {
    let mut paras: Vec<Paragraph> = vec![];
    let mut places: Vec<std::ops::Range<usize>> = vec![];
    for line in lines {
        match (paras.last_mut(), places.last_mut()) {
            (Some(para), Some(place)) if !line.starts => {
                para.text.push('\n');
                para.text.push_str(&line.text);
                place.end = line.end;
            }
            _ => {
                paras.push(Paragraph {
                    id: ParaId::random(),
                    kind: line.kind,
                    text: line.text,
                });
                places.push(line.start..line.end);
            }
        }
    }
    (paras, places)
}

fn open(file: &str) -> Opened {
    let script = read_lines(file);
    let (paras, places) = paragraphs_of(script.lines);

    let kept = paras
        .iter()
        .zip(&places)
        .enumerate()
        .map(|(row, (para, place))| {
            let above = row.checked_sub(1);
            let space = above.map(|above| {
                let space = &file[places[above].end..place.start];
                Space::new(paras[above].id, space)
            });
            (para.id, Kept::read(para, &file[place.clone()], space))
        });
    let (first, last) = (places.first(), places.last());
    let source = Source::opened(File {
        top: file[..first.map_or(script.hidden, |place| place.start)].to_owned(),
        end: file[last.map_or(script.hidden, |place| place.end)..].to_owned(),
        has_title_page: !script.title_page.entries.is_empty(),
        is_bare: paras.is_empty(),
        line_ending: line_ending(file),
        paras: kept.collect(),
    });
    Opened {
        paras,
        source,
        title_page: script.title_page,
    }
}
