// SPDX-License-Identifier: GPL-3.0-or-later
//! Spells one paragraph in Fountain, with `\n` for every line ending.

use super::rustwell::parser::scanner::{Segment, is_blank, scan_from};
use super::source::is_blank_text;
use crate::paragraph::ParaKind;

/// Stands between the two halves of a mark that is meant as words. Nobody can see it, no program takes
/// the halves for a mark, and it is dropped when the file is read.
pub(super) const JOINER: char = '\u{2060}';

/// One line of a text, or several that a note or cut text ties together.
struct Row {
    text: String,
    /// What is left without notes and cut text, and without spaces around it.
    shown: String,
    is_empty: bool,
}

/// Cuts a text into its lines. A blank line inside a note is held with two spaces, because without them
/// it would end the note. One inside cut text stays as it is.
fn rows(text: &str) -> Vec<Row> {
    let lines: Vec<&str> = text.split('\n').collect();
    let hold = |line: &&str| if is_blank_text(line) { "  " } else { *line }.to_owned();
    let held: Vec<String> = lines.iter().map(hold).collect();
    let joined: &str = &held.join("\n");
    let mut row = 0;
    let rows = scan_from(joined, 0).lines.into_iter().map(|logical| {
        let fragments: Vec<_> = logical.fragments().collect();
        let mut start = logical.range.start;
        let mut text = String::new();
        while start <= logical.range.end {
            let before = fragments.partition_point(|fragment| fragment.start < start);
            let around = before.checked_sub(1).map(|n| fragments[n]);
            let is_in_note =
                around.is_some_and(|range| start < range.end && joined[range].starts_with("[["));
            if start > logical.range.start {
                text.push('\n');
            }
            text.push_str(if is_in_note { &held[row] } else { lines[row] });
            start += held[row].len() + 1;
            row += 1;
        }
        let shown = logical.text(joined).trim_matches(is_blank).to_owned();
        Row {
            is_empty: shown.is_empty() && fragments.is_empty(),
            text,
            shown,
        }
    });
    rows.collect()
}

/// Spells a paragraph of this kind. `marked` adds the force mark to a kind that can do without one.
///
/// A kind that is a single line in Fountain gets a paragraph for each line of the text. Speeches and
/// parentheticals are spelled as lines of a speech.
pub(super) fn spell(kind: ParaKind, text: &str, marked: bool) -> String {
    let mark = |mark| if marked { mark } else { "" };
    match kind {
        ParaKind::Action => action(&rows(text), marked),
        ParaKind::SceneHeading | ParaKind::ComicPage | ParaKind::ComicPanel => {
            // Its mark has to stand right before a letter, so it goes behind a note at the start.
            let lines = rows(text).into_iter().filter(|row| !row.is_empty);
            let lines = lines.map(|row| {
                let line = without_indent(&row.text);
                let (note, words) = line.split_at(first_letter(line));
                [note, mark("."), words].concat()
            });
            join(lines, "\n\n")
        }
        ParaKind::Character => each_alone(text, mark("@")),
        ParaKind::Transition => each_alone(text, mark("> ")),
        ParaKind::Section(depth) => each_alone(text, &("#".repeat(depth.max(1).into()) + " ")),
        ParaKind::Synopsis => each_alone(text, "= "),
        ParaKind::PageBreak if is_blank_text(text) => "===".to_owned(),
        ParaKind::PageBreak => "===\n\n".to_owned() + &action(&rows(text), marked),
        ParaKind::Lyric => {
            let lines = rows(text).into_iter();
            join(
                lines.map(|row| "~".to_owned() + without_indent(&row.text)),
                "\n",
            )
        }
        ParaKind::Centered => {
            let lines = rows(text).into_iter();
            let lines = lines.map(|row| match row.text.trim_matches(is_blank) {
                "" => "> <".to_owned(),
                text => format!("> {text} <"),
            });
            join(lines, "\n")
        }
        ParaKind::Dialogue | ParaKind::Parenthetical => {
            let lines = rows(text).into_iter();
            let lines = lines.map(|row| match without_indent(&row.text) {
                "" => "  ".to_owned(),
                // A lyric, whatever we do. With a second mark at least the first one is a word.
                text if row.shown.starts_with('~') => "~".to_owned() + text,
                text => text.to_owned(),
            });
            join(lines, "\n")
        }
        ParaKind::Note => {
            let lines: Vec<&str> = text.split('\n').collect();
            let last = lines.len() - 1;
            let lines = lines.into_iter().enumerate();
            let lines = lines.map(|(n, line)| {
                let is_inside = 0 < n && n < last;
                if is_inside && is_blank_text(line) {
                    "  "
                } else {
                    line
                }
                .to_owned()
            });
            let lines = join(lines, "\n");
            format!("[[{}]]", without_end(&lines, (']', ']')))
        }
        ParaKind::CutText => {
            let text = without_end(text, ('*', '/'));
            // The mark is for cut text that would be taken for the hidden settings of Beat.
            let settings = format!("BEAT{JOINER}:");
            let text = if marked {
                text.replace("BEAT:", &settings)
            } else {
                text
            };
            format!("/*{text}*/")
        }
    }
}

/// Parts every mark in a note or in cut text that would end it too early, and the one that its last
/// letter would make together with the end. What is hidden must never become something that can be seen.
fn without_end(text: &str, end: (char, char)) -> String {
    let mut parted = String::with_capacity(text.len());
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        parted.push(letter);
        if (letter, *letters.peek().unwrap_or(&end.0)) == end {
            parted.push(JOINER);
        }
    }
    parted
}

/// Action keeps its lines together. A blank line parts it in two, except at the start and at the end,
/// where a mark holds it.
fn action(rows: &[Row], marked: bool) -> String {
    let first = rows.iter().position(|row| !row.is_empty).unwrap_or(0);
    let last = rows.iter().rposition(|row| !row.is_empty).unwrap_or(0);
    let mut starts_block = true;
    let lines = rows.iter().enumerate().map(|(n, row)| {
        let is_edge = n < first || n > last;
        let looks_special =
            row.shown.is_empty() || row.shown.starts_with(['!', '@', '~', '>', '=', '#']);
        let needs_mark = is_edge || marked && !row.is_empty && (starts_block || looks_special);
        starts_block = row.is_empty && !is_edge;
        match (needs_mark, row.is_empty) {
            (true, true) => "!".to_owned(),
            (false, true) => String::new(),
            (true, false) => "!".to_owned() + &row.text,
            (false, false) => row.text.clone(),
        }
    });
    join(lines, "\n")
}

/// Every line as a paragraph of its own. Blank ones are left out.
fn each_alone(text: &str, mark: &str) -> String {
    let lines = rows(text).into_iter().filter(|row| !row.is_empty);
    join(
        lines.map(|row| mark.to_owned() + without_indent(&row.text)),
        "\n\n",
    )
}

/// Where the first letter is that is not in a note or cut text.
fn first_letter(line: &str) -> usize {
    let lines = scan_from(line, 0).lines;
    let mut segments = lines.iter().flat_map(|line| &line.segments);
    let letter = segments.find_map(|segment| match segment {
        Segment::Text(range) => {
            let at = line[range.start..range.end].find(|letter| !is_blank(letter))?;
            Some(range.start + at)
        }
        _ => None,
    });
    letter.unwrap_or(0)
}

fn without_indent(line: &str) -> &str {
    line.trim_start_matches(is_blank)
}

fn join(lines: impl Iterator<Item = String>, between: &str) -> String {
    lines.collect::<Vec<_>>().join(between)
}

/// The places in a text where a note or cut text is opened and not closed, between the two halves of the
/// mark: those of notes, and those of cut text.
pub(super) fn open_marks(text: &str) -> (Vec<usize>, Vec<usize>) {
    let find = |mark: &[u8]| -> Vec<usize> {
        let lines = scan_from(text, 0).lines.into_iter();
        let segments = lines.flat_map(|line| line.segments);
        let places = segments.flat_map(|segment| {
            let Segment::Text(range) = segment else {
                return vec![];
            };
            let pairs = text.as_bytes()[range.start..range.end]
                .windows(2)
                .enumerate();
            let pairs = pairs.filter(|(_, pair)| *pair == mark);
            pairs.map(|(at, _)| range.start + at + 1).collect()
        });
        places.collect()
    };
    (find(b"[["), find(b"/*"))
}
