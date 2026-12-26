// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads a file whose script is known already.
//!
//! A file has no IDs, and it cannot say everything that a script can: two speeches in a row become one, one without a name
//! becomes action, and an empty paragraph is a blank line. But whatever became of them, the words of a script stand in the file
//! that was written from it line for line, in the same order. So its paragraphs are laid over the lines of the file, and each
//! one remembers the bytes in which it stands there.
//!
//! In a file that another program has changed, the paragraphs that are still the same are found by their words.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::AtomicBool;

use super::read::{Line, Script, as_text, paragraphs_of, read_lines};
use super::rustwell::parser::scanner::is_blank;
use super::source::{Stand, is_blank_text, is_held};
use super::write::{as_saved, give_ids, words};
use super::{Opened, Source, Unreadable};
use crate::combine::match_paras;
use crate::ids::ParaId;
use crate::paragraph::{ParaKind, Paragraph};
use crate::snapshot::Snapshot;

/// `is_from_script` says that the file was written from this very script.
pub(super) fn read_again(
    file: &[u8],
    script: &Snapshot,
    is_from_script: bool,
) -> Result<Opened, Unreadable> {
    let file = as_text(file)?;
    let read = read_lines(file);
    let (mut paras, places) = paragraphs_of(&read.lines);
    let mut layout = Layout {
        file,
        read: &read,
        known: script.paragraphs().iter().map(AsRef::as_ref).collect(),
        stands: vec![None; script.paragraphs().len()],
        new: vec![],
    };
    let laid = layout.lay_words(0..layout.known.len(), &read.lines);
    let is_from_script = is_from_script && laid.is_some();
    if let Some(laid) = laid {
        layout.stand_at(laid);
        layout.lay_blanks();
        if is_from_script {
            layout.lay_rest();
        }
        let parts = layout.in_order();
        let parts = parts.iter().map(|part| (part.place.start, part.para.id));
        give_ids(&mut paras, &places, &parts.collect::<Vec<_>>());
    } else {
        layout.find(&mut paras, &places, script);
        layout.lay_blanks();
    }
    let source = Source::of(file, &read, &layout.in_order(), is_from_script);
    let fields = source.fields();
    Ok(Opened {
        paras,
        source,
        fields,
    })
}

/// The paragraphs of a script and where they stand in a file.
struct Layout<'a> {
    file: &'a str,
    read: &'a Script,
    known: Vec<&'a Paragraph>,
    /// Those of the known ones that were found. One that somebody has changed is here as it is in the file.
    stands: Vec<Option<Stand<'a>>>,
    /// What stands in the file and is not in the script.
    new: Vec<Stand<'a>>,
}

/// What a paragraph or a line has in it, line for line, without what may be different in the file. `None` is a page break.
///
/// A note has its marks here. If one is typed into a speech or into action, they are words there, and in the file it is a note.
fn pieces(kind: ParaKind, text: &str) -> impl Iterator<Item = Option<Cow<'_, str>>> {
    let mark = (kind == ParaKind::PageBreak).then_some(None);
    let text = match kind {
        _ if is_blank_text(text) => Cow::Borrowed(""),
        ParaKind::Note => Cow::Owned(format!("[[{text}]]")),
        ParaKind::CutText => Cow::Owned(format!("/*{text}*/")),
        _ => Cow::Borrowed(text),
    };
    let words = match text {
        Cow::Borrowed(text) => words(text).map(Cow::Borrowed).collect(),
        Cow::Owned(text) => words(&text)
            .map(|word| Cow::Owned(word.to_owned()))
            .collect::<Vec<_>>(),
    };
    mark.into_iter().chain(words.into_iter().map(Some))
}

/// Whether this is a line of the script. In the middle of a speech the mark for action is a word, and a line may have one in
/// the file that it does not have in the script.
fn is_piece(read: &Option<Cow<'_, str>>, wanted: &Option<Cow<'_, str>>) -> bool {
    match (read, wanted) {
        (Some(read), Some(wanted)) => {
            let rest = read.strip_prefix('!');
            let rest = rest.map(|rest| rest.trim_start_matches(is_blank));
            read == wanted || rest == Some(wanted.as_ref())
        }
        (read, wanted) => read == wanted,
    }
}

fn has_nothing(kind: ParaKind, text: &str) -> bool {
    pieces(kind, text).next().is_none()
}

fn is_same(one: &Paragraph, other: &Paragraph) -> bool {
    one.kind == other.kind && one.text == other.text
}

fn is_spoken(kind: ParaKind) -> bool {
    matches!(kind, ParaKind::Dialogue | ParaKind::Parenthetical)
}

impl<'a> Layout<'a> {
    /// Finds the lines in which these paragraphs stand, or nothing if they are not the words of these lines. Empty
    /// paragraphs are left out.
    fn lay_words(&self, rows: Range<usize>, lines: &[Line]) -> Option<Vec<(usize, Range<usize>)>> {
        // The marks of an empty note are words if just those come next, and so is a mark in a speech.
        let is_nothing = |line: &Line, next: Option<&Option<Cow<'_, str>>>| {
            let may_be_words = !has_nothing(line.kind, &line.text)
                || matches!(line.kind, ParaKind::Note | ParaKind::CutText);
            // A note may have only empty lines, and then its marks stand in two of them.
            let is_next = |mark| match (lines_with_words(mark).next(), next) {
                (Some(mark), Some(next)) => next.as_deref() == Some(mark),
                _ => false,
            };
            let mark = self.mark_of(line);
            mark.is_some_and(|mark| !(may_be_words && is_next(mark)))
        };
        let mut lines = lines.iter().peekable();
        let mut laid = vec![];
        let mut above = 0;
        for row in rows {
            let para = self.known[row];
            let mut left = pieces(para.kind, &para.text).peekable();
            if left.peek().is_none() {
                continue;
            }
            while lines
                .next_if(|line| is_nothing(line, left.peek()))
                .is_some()
            {}
            let first = lines.peek().copied();
            // Where a page break has no place, its words are there alone, or nothing.
            if first.is_none_or(|first| first.kind != ParaKind::PageBreak)
                && left.next_if_eq(&None).is_some()
                && left.peek().is_none()
            {
                continue;
            }
            let first = first?;
            let mut last = first;
            let mut place = first.start..first.end;
            while left.peek().is_some() {
                let line = lines.next()?;
                if is_nothing(line, left.peek()) {
                    continue;
                }
                if has_nothing(line.kind, &line.text) {
                    for mark in lines_with_words(&self.file[line.start..line.end]) {
                        left.next_if(|wanted| wanted.as_deref() == Some(mark))?;
                    }
                }
                for piece in pieces(line.kind, &line.text) {
                    left.next_if(|wanted| is_piece(&piece, wanted))?;
                }
                place.end = line.end;
                last = line;
            }
            let place = self.with_blank_edges(para, [first, last], place, above);
            above = place.end;
            laid.push((row, place));
        }
        lines.all(|line| is_nothing(line, None)).then_some(laid)
    }

    /// Adds the blank lines with which a paragraph starts and ends. A mark holds them in the file, and in a speech two spaces do.
    /// `ends` are its first and last line that have words.
    fn with_blank_edges(
        &self,
        para: &Paragraph,
        ends: [&Line; 2],
        mut place: Range<usize>,
        above: usize,
    ) -> Range<usize> {
        let blank_above = |text: &str| {
            text.split('\n')
                .take_while(|line| is_blank_text(line))
                .count()
        };
        let blank_below = |text: &str| {
            text.split('\n')
                .rev()
                .take_while(|line| is_blank_text(line))
                .count()
        };
        if is_blank_text(&para.text) {
            return place;
        }
        // Some other characters for the end of a line leave a blank one inside a line of the file.
        let above_it = blank_above(&para.text).saturating_sub(blank_above(&ends[0].text));
        let below_it = blank_below(&para.text).saturating_sub(blank_below(&ends[1].text));
        let is_edge = |kind: ParaKind, line: &Range<usize>| {
            let text = &self.file[line.clone()];
            if is_blank_text(text) {
                (is_spoken(kind) || is_spoken(para.kind)) && is_held(text)
            } else {
                self.mark_at(line).is_some_and(|line| line.kind == kind)
            }
        };
        // The mark of a page break is above its words.
        let above_it = if para.kind == ParaKind::PageBreak {
            0
        } else {
            above_it
        };
        for _ in 0..above_it {
            match line_above(self.file, place.start).filter(|line| is_edge(ends[0].kind, line)) {
                Some(line) if line.start >= above => place.start = line.start,
                _ => break,
            }
        }
        for _ in 0..below_it {
            match line_below(self.file, place.end).filter(|line| is_edge(ends[1].kind, line)) {
                Some(line) => place.end = line.end,
                None => break,
            }
        }
        place
    }

    /// What stands in a line that has no words: nothing, or a mark with nothing behind it.
    fn mark_of(&self, line: &Line) -> Option<&str> {
        let mark = self.file[line.start..line.end].trim_matches(is_blank);
        // The mark that holds a blank line of action is a word in a speech.
        (has_nothing(line.kind, &line.text) || mark == "!").then_some(mark)
    }

    /// The line that stands here, if it has only a mark.
    fn mark_at(&self, place: &Range<usize>) -> Option<&'a Line> {
        let lines = &self.read.lines;
        let line = lines.get(lines.partition_point(|line| line.start < place.start))?;
        let is_here = line.start <= place.end && self.mark_of(line).is_some();
        is_here.then_some(line)
    }

    fn rows(&self) -> HashMap<ParaId, usize> {
        let rows = self.known.iter().enumerate();
        rows.map(|(row, para)| (para.id, row)).collect()
    }

    fn stand_at(&mut self, laid: Vec<(usize, Range<usize>)>) {
        for (row, place) in laid {
            let para = Cow::Borrowed(self.known[row]);
            self.stands[row] = Some(Stand { para, place });
        }
    }

    /// Finds the paragraphs of a file that somebody has changed, and gives them the IDs that they have in the script.
    fn find(&mut self, read: &mut [Paragraph], places: &[Range<usize>], script: &Snapshot) {
        let saved = as_saved(script, &Source::default());
        let never = AtomicBool::new(false);
        let matches = match_paras(&saved.paras, read, &never).expect("nobody stops it");
        let pairs = matches.pairs;
        let rows = self.rows();
        let groups = saved.reshaped.iter().map(|group| (group.in_file[0], group));
        let groups: HashMap<ParaId, _> = groups.collect();
        let mut n = 0;
        while n < read.len() {
            let row = n;
            n += 1;
            let old = pairs[row].map(|old| &saved.paras[old]);
            if let Some(old) = old {
                read[row].id = old.id;
            }
            if has_nothing(read[row].kind, &read[row].text)
                && is_blank_text(&self.file[places[row].clone()])
            {
                continue;
            }
            if let (Some(first), Some(group)) =
                (pairs[row], old.and_then(|old| groups.get(&old.id)))
            {
                let (count, start) = (group.in_file.len(), rows[&group.in_script[0]]);
                let is_whole = (0..count).all(|n| {
                    let pair = pairs.get(row + n).copied().flatten();
                    pair == Some(first + n) && is_same(&read[row + n], &saved.paras[first + n])
                });
                let laid = is_whole.then(|| {
                    let place = places[row].start..places[row + count - 1].end;
                    let lines = &self.read.lines;
                    let from = lines.partition_point(|line| line.start < place.start);
                    let to = lines.partition_point(|line| line.start <= place.end);
                    self.lay_words(start..start + group.in_script.len(), &lines[from..to])
                });
                if let Some(laid) = laid.flatten() {
                    self.stand_at(laid);
                    for n in 1..count {
                        read[row + n].id = saved.paras[first + n].id;
                    }
                    n += count - 1;
                    continue;
                }
            }
            let known = rows.get(&read[row].id).filter(|_| old.is_some());
            let place = places[row].clone();
            match known {
                Some(known) if old.is_some_and(|old| is_same(old, &read[row])) => {
                    self.stand_at(vec![(*known, place)]);
                }
                Some(known) => {
                    let para = Cow::Owned(read[row].clone());
                    self.stands[*known] = Some(Stand { para, place });
                }
                None => {
                    let para = Cow::Owned(read[row].clone());
                    self.new.push(Stand { para, place });
                }
            }
        }
    }

    /// Finds the empty paragraphs between those that were found. They are blank lines, which are only told apart by
    /// counting them, or lines with nothing but a mark.
    fn lay_blanks(&mut self) {
        let stands = self.stands.iter().flatten().chain(&self.new);
        let mut starts: Vec<usize> = stands.map(|stand| stand.place.start).collect();
        starts.sort_unstable();
        let mut row = 0;
        while row < self.known.len() {
            let start = row;
            let is_empty = |row: &usize| {
                let para = self.known[*row];
                self.stands[*row].is_none() && has_nothing(para.kind, &para.text)
            };
            row += (start..self.known.len()).take_while(is_empty).count();
            let rows = start..row;
            row += 1;
            if rows.is_empty() {
                continue;
            }
            let above = rows
                .start
                .checked_sub(1)
                .map(|above| self.stands[above].as_ref());
            let below = self.stands.get(rows.end).map(Option::as_ref);
            // Next to one that was not found nobody can tell where they are.
            let (Some(above), Some(below)) = (
                above.map_or(Some(None), |above| above.map(Some)),
                below.map_or(Some(None), |below| below.map(Some)),
            ) else {
                continue;
            };
            let from = above.map(|above| above.place.end);
            let to = below.map(|below| below.place.start);
            let next = starts.partition_point(|start| from.is_some_and(|from| *start < from));
            if starts.get(next).copied() != to {
                continue;
            }
            let gap = from.unwrap_or_else(|| self.start())..to.unwrap_or(self.read.hidden);
            if gap.start > gap.end {
                continue;
            }
            let mut lines = lines_in(self.file, gap);
            if from.is_some() {
                lines.remove(0);
            }
            if to.is_some() {
                lines.pop();
            }
            let below = below.and_then(|below| self.kind_at(below.place.start));
            self.lay_blanks_on(rows, &lines, from.is_some(), below);
        }
    }

    /// Where the script starts, below the title page or behind a byte order mark.
    fn start(&self) -> usize {
        let has_mark = self.file.starts_with('\u{feff}');
        let mark = if has_mark { '\u{feff}'.len_utf8() } else { 0 };
        let start = self.read.title.end().max(mark);
        // Without words nothing asks for a line of its own, and the first empty paragraph may be the end of the title page.
        match line_above(self.file, start) {
            Some(line) if self.read.lines.is_empty() => line.end,
            _ => start,
        }
    }

    fn kind_at(&self, start: usize) -> Option<ParaKind> {
        let lines = &self.read.lines;
        let line = lines.get(lines.partition_point(|line| line.start < start));
        line.map(|line| line.kind)
    }

    fn lay_blanks_on(
        &mut self,
        mut rows: Range<usize>,
        mut lines: &[Range<usize>],
        mut has_above: bool,
        below: Option<ParaKind>,
    ) {
        let count = |text: &str| text.split('\n').count();
        let is_mark = |line: &Range<usize>| !is_blank_text(&self.file[line.clone()]);
        while let Some(at) = lines.iter().position(is_mark) {
            let Some(mark) = self.mark_at(&lines[at]) else {
                return;
            };
            let kind = mark.kind;
            let Some(row) = self.row_of_mark(rows.clone(), kind, at, lines.len(), has_above) else {
                return;
            };
            // Cut text and some other characters may have several lines of the paragraph before the mark ends.
            let last = lines.partition_point(|line| line.end < mark.end);
            let left = count(&self.known[row].text).saturating_sub(count(&mark.text));
            let end = lines.len().min(last + 1 + left);
            self.count_blanks(rows.start..row, &lines[..at], has_above, Some(kind));
            self.stand_at(vec![(row, lines[at].start..lines[end - 1].end)]);
            (rows, lines, has_above) = (row + 1..rows.end, &lines[end..], true);
        }
        self.count_blanks(rows, lines, has_above, below);
    }

    /// Which of these empty paragraphs is the line with nothing but a mark of this kind, the one with the number `at` of `count`.
    /// All those before it need blank lines above it, and those behind it below.
    fn row_of_mark(
        &self,
        rows: Range<usize>,
        kind: ParaKind,
        at: usize,
        count: usize,
        has_above: bool,
    ) -> Option<usize> {
        let lines_of = |row: usize| self.known[row].text.split('\n').count();
        let mut left: usize = if has_above {
            0
        } else {
            rows.clone().map(lines_of).sum()
        };
        let mut taken = usize::from(has_above);
        let mut found = None;
        for row in rows {
            // Above the first paragraph of a script there may be more blank lines than it has, but not elsewhere.
            let is_enough = if has_above {
                taken > at
            } else {
                left < count - at
            };
            if found.is_some() && is_enough {
                break;
            }
            if self.known[row].kind == kind {
                found = Some(row);
            }
            taken += lines_of(row);
            left = left.saturating_sub(lines_of(row));
        }
        found
    }

    /// Of the blank lines, the first one below another paragraph is only space, and so is the last one above a heading. In a
    /// speech there is no such space.
    fn count_blanks(
        &mut self,
        rows: Range<usize>,
        lines: &[Range<usize>],
        has_above: bool,
        below: Option<ParaKind>,
    ) {
        let count = |row: usize| self.known[row].text.split('\n').count();
        let Some(spare) = lines.len().checked_sub(rows.clone().map(count).sum()) else {
            return;
        };
        let is_spoken = |row: usize| is_spoken(self.known[row].kind);
        let is_held = |line: &Range<usize>| is_held(&self.file[line.clone()]);
        let is_in_speech =
            has_above && lines.first().is_some_and(is_held) && rows.clone().any(is_spoken);
        let mut at = match below {
            _ if is_in_speech => 0,
            _ if has_above => spare.min(1),
            Some(ParaKind::SceneHeading) => spare.saturating_sub(1),
            _ => spare,
        };
        // The line that ends the speech.
        let last = rows.clone().rfind(|row| is_in_speech && is_spoken(*row));
        let mut laid = vec![];
        for row in rows {
            let end = at + count(row);
            laid.push((row, lines[at].start..lines[end - 1].end));
            let ends_speech = last == Some(row) && spare > 0;
            at = end + usize::from(ends_speech && !lines.get(end).is_some_and(is_held));
        }
        self.stand_at(laid);
    }

    /// An empty paragraph that did not get a line of its own in the file stands at the end of the one above it.
    fn lay_rest(&mut self) {
        let mut above = self.start();
        for row in 0..self.known.len() {
            if self.stands[row].is_none() {
                self.stand_at(vec![(row, above..above)]);
            }
            above = self.stands[row]
                .as_ref()
                .map_or(above, |stand| stand.place.end);
        }
    }

    fn in_order(&self) -> Vec<Stand<'a>> {
        let mut stands: Vec<_> = self
            .stands
            .iter()
            .flatten()
            .chain(&self.new)
            .cloned()
            .collect();
        stands.sort_by_key(|stand| stand.place.start);
        stands
    }
}

/// Like `words`, for a piece of a file, whose lines may end in another way.
fn lines_with_words(piece: &str) -> impl Iterator<Item = &str> {
    let lines = piece.split(['\r', '\n']);
    let lines = lines.map(|line| line.trim_matches(is_blank));
    lines.filter(|line| !line.is_empty())
}

/// The lines of a piece of a file, without their endings. The first and the last one may be parts of lines.
fn lines_in(file: &str, piece: Range<usize>) -> Vec<Range<usize>> {
    let mut lines = vec![];
    let mut start = piece.start;
    while let Some(length) = file[start..piece.end].find(['\r', '\n']) {
        let end = start + length;
        lines.push(start..end);
        start = end
            + if file[end..piece.end].starts_with("\r\n") {
                2
            } else {
                1
            };
    }
    lines.push(start..piece.end);
    lines
}

/// The line below the one that ends here.
fn line_below(file: &str, end: usize) -> Option<Range<usize>> {
    let rest = &file[end..];
    let start = end
        + if rest.starts_with("\r\n") {
            2
        } else {
            usize::from(rest.starts_with(['\r', '\n']))
        };
    let length = file[start..].find(['\r', '\n']);
    (start > end).then(|| start..length.map_or(file.len(), |length| start + length))
}

/// The line above the one that starts here.
fn line_above(file: &str, start: usize) -> Option<Range<usize>> {
    let above = file[..start]
        .strip_suffix('\n')
        .map(|above| above.strip_suffix('\r').unwrap_or(above));
    let above = above.or_else(|| file[..start].strip_suffix('\r'))?;
    Some(above.rfind(['\r', '\n']).map_or(0, |end| end + 1)..above.len())
}
