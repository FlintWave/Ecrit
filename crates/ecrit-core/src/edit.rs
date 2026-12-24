// SPDX-License-Identifier: GPL-3.0-or-later
//! Turns what a writer does into named commands. Typing, erasing, pasting and finishing an input
//! method are all "replace this range with this text". Dragging moves a range.
//!
//! A scene is its heading's ID, so identity follows the words. A paragraph that has words left keeps
//! its ID and kind, and a whole paragraph stays the same one wherever it goes. When what is left of two
//! paragraphs becomes one, the first wins.
//!
//! The functions here only plan. They give the commands, and the place where the cursor belongs once
//! those are applied. They change nothing.

use std::ops::Range;
use std::sync::Arc;

use crate::command::{Command, Refusal};
use crate::document::Document;
use crate::ids::{DraftId, ParaId};
use crate::paragraph::{ParaKind, Paragraph, Place};
use crate::text::{byte_at, clean_lines, length};

/// Replaces everything between two places, which may come in either order, with text from outside.
///
/// New paragraphs take the kind of the first one in the range. Erasing everything in a script of
/// several paragraphs leaves one empty Action. Text that has nothing usable in it is refused, so that
/// a damaged clipboard cannot erase anything.
pub fn replace_range(
    document: &Document,
    draft: DraftId,
    start: Place,
    end: Place,
    text: &str,
    new_ids: &mut dyn FnMut() -> ParaId,
) -> Result<(Vec<Command>, Place), Refusal> {
    let mut plan = Plan::new(document, draft, new_ids)?;
    let span = Span::new(document, start, end)?;
    let mut lines = clean_lines(text);
    let last_line = lines.pop().unwrap_or_default();
    let erasing = lines.is_empty() && last_line.is_empty();
    if erasing && (start == end || !text.is_empty()) {
        return Err(Refusal::Nothing);
    }
    let cursor = if span.first == span.last {
        plan.replace_inside(span, lines, last_line)
    } else if lines.is_empty() {
        plan.replace_and_join(span, last_line)
    } else {
        plan.replace_with_lines(span, lines, last_line)
    };
    if erasing && plan.is_everything(span) {
        plan.make_action(document.row(cursor.para)?);
    }
    plan.finish(cursor)
}

/// Starts a new paragraph of the given kind at a place: below, with the words after the place, or
/// above when the place is at the start of the words.
pub fn split(
    document: &Document,
    draft: DraftId,
    at: Place,
    kind: ParaKind,
    new_ids: &mut dyn FnMut() -> ParaId,
) -> Result<(Vec<Command>, Place), Refusal> {
    let mut plan = Plan::new(document, draft, new_ids)?;
    let row = document.check(at)?;
    let cursor = if at.at == 0 && plan.length(row) > 0 {
        let empty = plan.new_para(kind, String::new());
        plan.insert_paras(plan.above(row), vec![empty]);
        at
    } else {
        start_of(plan.split(at, kind))
    };
    plan.finish(cursor)
}

/// Moves everything between two places, which may come in either order, to a third. Whole paragraphs
/// stay paragraphs of their own, and part the words they are dropped into. Words from a paragraph that
/// is not selected whole join the words they are dropped at.
///
/// Dropping a selection into itself, or where it already stands, is refused with
/// [`Refusal::Nothing`].
pub fn move_range(
    document: &Document,
    draft: DraftId,
    start: Place,
    end: Place,
    to: Place,
    new_ids: &mut dyn FnMut() -> ParaId,
) -> Result<(Vec<Command>, Place), Refusal> {
    let mut plan = Plan::new(document, draft, new_ids)?;
    let span = Span::new(document, start, end)?;
    let row = document.check(to)?;
    if start == end || span.holds(row, to.at) {
        return Err(Refusal::Nothing);
    }
    let cursor = plan.move_span(plan.without_edge_breaks(span), row, to.at);
    plan.finish(cursor)
}

/// A range in the order of the script: rows, and code points in the text of those rows.
#[derive(Clone, Copy)]
struct Span {
    first: usize,
    start: usize,
    last: usize,
    end: usize,
}

impl Span {
    fn new(document: &Document, start: Place, end: Place) -> Result<Self, Refusal> {
        let from = (document.check(start)?, start.at);
        let to = (document.check(end)?, end.at);
        let ((first, start), (last, end)) = (from.min(to), from.max(to));
        Ok(Self {
            first,
            start,
            last,
            end,
        })
    }

    fn holds(self, row: usize, at: usize) -> bool {
        (self.first, self.start) <= (row, at) && (row, at) <= (self.last, self.end)
    }
}

/// The commands gathered so far, and the script they are for as it is before them. The small helpers
/// leave out commands that would change nothing.
struct Plan<'a> {
    draft: DraftId,
    paras: &'a [Arc<Paragraph>],
    new_ids: &'a mut dyn FnMut() -> ParaId,
    commands: Vec<Command>,
}

impl<'a> Plan<'a> {
    fn new(
        document: &'a Document,
        draft: DraftId,
        new_ids: &'a mut dyn FnMut() -> ParaId,
    ) -> Result<Self, Refusal> {
        if draft != document.draft() {
            return Err(Refusal::UnknownDraft);
        }
        Ok(Self {
            draft,
            paras: document.paragraphs(),
            new_ids,
            commands: vec![],
        })
    }

    fn finish(self, cursor: Place) -> Result<(Vec<Command>, Place), Refusal> {
        if self.commands.is_empty() {
            return Err(Refusal::Nothing);
        }
        Ok((self.commands, cursor))
    }

    /// A range inside one paragraph. The first of several lines goes where the range began and the
    /// last in front of the words that followed it. When no words are left before the range, the ones
    /// after it are the paragraph, and the other lines go above.
    fn replace_inside(&mut self, span: Span, mut lines: Vec<String>, last_line: String) -> Place {
        let row = span.first;
        let kind = self.paras[row].kind;
        let at = self.place(row, span.start);
        self.delete_text(row, span.start..span.end);
        if lines.is_empty() {
            return self.insert_text(at, last_line);
        }
        if span.start == 0 && span.end < self.length(row) {
            let new = self.new_paras(kind, lines);
            self.insert_paras(self.above(row), new);
            return self.insert_text(at, last_line);
        }
        let first_line = lines.remove(0);
        let below = self.split(at, kind);
        self.insert_text(at, first_line);
        let new = self.new_paras(kind, lines);
        self.insert_paras(Some(at.para), new);
        self.insert_text(start_of(below), last_line)
    }

    /// A range over several paragraphs that leaves one.
    fn replace_and_join(&mut self, span: Span, line: String) -> Place {
        let Span { first, last, .. } = span;
        let both_empty = last == first + 1 && self.length(first) == 0 && self.length(last) == 0;
        let last_is_left = span.end == 0 || span.end < self.length(last);
        if span.start == 0 && last_is_left && !both_empty {
            self.delete_text(last, 0..span.end);
            self.delete_paras(first..last);
            return self.insert_text(self.place(last, 0), line);
        }
        self.delete_text(first, span.start..self.length(first));
        self.delete_text(last, 0..span.end);
        self.delete_paras(first + 1..last);
        self.join(self.paras[first].id, last);
        self.insert_text(self.place(first, span.start), line)
    }

    /// A range over several paragraphs with several lines to put in. The first paragraph takes the
    /// first line. The last takes the last line if anything of it is left.
    fn replace_with_lines(
        &mut self,
        span: Span,
        mut lines: Vec<String>,
        last_line: String,
    ) -> Place {
        let Span { first, last, .. } = span;
        let kind = self.paras[first].kind;
        let at = self.place(first, span.start);
        let first_line = lines.remove(0);
        self.delete_text(first, span.start..self.length(first));
        self.insert_text(at, first_line);
        let mut new = self.new_paras(kind, lines);
        if span.end == 0 || span.end < self.length(last) {
            self.delete_text(last, 0..span.end);
            self.delete_paras(first + 1..last);
            self.insert_paras(Some(at.para), new);
            return self.insert_text(self.place(last, 0), last_line);
        }
        self.delete_paras(first + 1..last + 1);
        let below = self.new_para(kind, last_line);
        let cursor = end_of(&below);
        new.push(below);
        self.insert_paras(Some(at.para), new);
        cursor
    }

    /// Whether a range covers a script of several paragraphs. Two empty ones do not count: taking back
    /// Enter in an empty script is not erasing it.
    fn is_everything(&self, span: Span) -> bool {
        let rows = self.paras.len();
        let whole = (span.first, span.start) == (0, 0)
            && (span.last, span.end) == (rows - 1, self.length(rows - 1));
        whole && rows > 1 && !(rows == 2 && self.paras.iter().all(|para| para.text.is_empty()))
    }

    fn make_action(&mut self, row: usize) {
        if self.paras[row].kind != ParaKind::Action {
            self.commands.push(Command::ChangeKind {
                draft: self.draft,
                para: self.paras[row].id,
                kind: ParaKind::Action,
            });
        }
    }

    /// The range without a paragraph break at either edge of it. People select those by accident, and
    /// they would make whole paragraphs look like parts.
    fn without_edge_breaks(&self, mut span: Span) -> Span {
        if span.first < span.last && span.end == 0 {
            span.last -= 1;
            span.end = self.length(span.last);
        }
        if span.first < span.last && span.start > 0 && span.start == self.length(span.first) {
            span.first += 1;
            span.start = 0;
        }
        span
    }

    /// Moves a range to a place outside it. `row` and `at` are the place.
    fn move_span(&mut self, span: Span, row: usize, mut at: usize) -> Place {
        let Span { first, last, .. } = span;
        // Words before the range stay in the first paragraph, words after it in the last.
        let stays_above = span.start > 0;
        let stays_below = span.end < self.length(last);
        if first == last && (stays_above || stays_below) {
            let text = self.words(first, span.start..span.end);
            self.delete_text(first, span.start..span.end);
            if row == first && at > span.end {
                at -= span.end - span.start;
            }
            return self.insert_text(self.place(row, at), text);
        }

        if stays_above && stays_below && (row == first || row == last) {
            // The place is among the words left at an edge. Moving the range past them is the same as
            // moving them past the range, and that leaves every paragraph where it is.
            let (words, other_side) = if row == first {
                (at..span.start, self.place(last, span.end))
            } else {
                (span.end..at, self.place(first, span.start))
            };
            let text = self.words(row, words.clone());
            self.delete_text(row, words);
            self.insert_text(other_side, text);
            return self.place(last, span.end);
        }

        // Take out the words at both edges. What lies between them is whole paragraphs.
        let words_follow = at < self.length(row);
        let top = stays_above.then(|| self.words(first, span.start..self.length(first)));
        if stays_above {
            self.delete_text(first, span.start..self.length(first));
        }
        let bottom = stays_below.then(|| self.words(last, 0..span.end));
        if stays_below {
            self.delete_text(last, 0..span.end);
            if row == last {
                at -= span.end;
            }
        }
        let whole = first + usize::from(stays_above)..last + usize::from(!stays_below);

        // Open the place, and put them in. Words join the words on their side of it. Where there are
        // none, they become a paragraph.
        let to = self.place(row, at);
        let parted = (at > 0 && words_follow).then(|| self.split(to, self.paras[row].kind));
        let mut after = if at == 0 {
            self.above(row)
        } else {
            Some(to.para)
        };
        match top {
            Some(text) if at == 0 => {
                let new = self.new_para(self.paras[first].kind, text);
                let above = after.replace(new.id);
                self.insert_paras(above, vec![new]);
            }
            Some(text) => {
                self.insert_text(to, text);
            }
            None => {}
        }
        self.move_paras(whole.clone(), after);
        let mut cursor = to;
        if let Some(row) = whole.last() {
            cursor = end_of(&self.paras[row]);
            after = Some(cursor.para);
        }
        if let Some(text) = bottom {
            let words_below = if at == 0 { Some(to.para) } else { parted };
            cursor = if let Some(para) = words_below {
                self.insert_text(start_of(para), text)
            } else {
                let new = self.new_para(self.paras[last].kind, text);
                let end = end_of(&new);
                self.insert_paras(after, vec![new]);
                end
            };
        }

        // Close the gap when both edges have left words behind.
        if stays_above && stays_below {
            self.join(self.paras[first].id, last);
        }
        cursor
    }

    fn length(&self, row: usize) -> usize {
        length(&self.paras[row].text)
    }

    fn words(&self, row: usize, range: Range<usize>) -> String {
        let text = &self.paras[row].text;
        let byte = |at| byte_at(text, at).unwrap_or(text.len());
        text[byte(range.start)..byte(range.end)].to_owned()
    }

    fn place(&self, row: usize, at: usize) -> Place {
        Place {
            para: self.paras[row].id,
            at,
        }
    }

    fn above(&self, row: usize) -> Option<ParaId> {
        row.checked_sub(1).map(|above| self.paras[above].id)
    }

    fn new_para(&mut self, kind: ParaKind, text: String) -> Paragraph {
        Paragraph {
            id: (self.new_ids)(),
            kind,
            text,
        }
    }

    fn new_paras(&mut self, kind: ParaKind, lines: Vec<String>) -> Vec<Paragraph> {
        let lines = lines.into_iter();
        lines.map(|text| self.new_para(kind, text)).collect()
    }

    fn delete_text(&mut self, row: usize, range: Range<usize>) {
        if !range.is_empty() {
            self.commands.push(Command::DeleteText {
                draft: self.draft,
                para: self.paras[row].id,
                start: range.start,
                end: range.end,
            });
        }
    }

    /// Gives the place where the text ends.
    fn insert_text(&mut self, at: Place, text: String) -> Place {
        let end = Place {
            at: at.at + length(&text),
            ..at
        };
        if !text.is_empty() {
            self.commands.push(Command::InsertText {
                draft: self.draft,
                at,
                text,
            });
        }
        end
    }

    /// Gives the ID of the paragraph below.
    fn split(&mut self, at: Place, new_kind: ParaKind) -> ParaId {
        let new_id = (self.new_ids)();
        self.commands.push(Command::Split {
            draft: self.draft,
            at,
            new_id,
            new_kind,
        });
        new_id
    }

    fn join(&mut self, first: ParaId, second_row: usize) {
        self.commands.push(Command::Join {
            draft: self.draft,
            first,
            second: self.paras[second_row].id,
        });
    }

    fn insert_paras(&mut self, after: Option<ParaId>, paras: Vec<Paragraph>) {
        if !paras.is_empty() {
            self.commands.push(Command::InsertParas {
                draft: self.draft,
                after,
                paras,
            });
        }
    }

    fn ids(&self, rows: Range<usize>) -> Vec<ParaId> {
        self.paras[rows].iter().map(|para| para.id).collect()
    }

    fn delete_paras(&mut self, rows: Range<usize>) {
        if !rows.is_empty() {
            self.commands.push(Command::DeleteParas {
                draft: self.draft,
                ids: self.ids(rows),
            });
        }
    }

    /// Leaves the paragraphs alone if they already stand there. A paragraph just split off, or put in,
    /// may stand between them and the place, so only the commands so far can tell.
    fn move_paras(&mut self, rows: Range<usize>, after: Option<ParaId>) {
        let grown = self
            .commands
            .iter()
            .any(|command| matches!(command, Command::Split { .. } | Command::InsertParas { .. }));
        let ids = self.ids(rows.clone());
        let is_there = !grown && (after == self.above(rows.start) || after == ids.last().copied());
        if !ids.is_empty() && !is_there {
            self.commands.push(Command::MoveParas {
                draft: self.draft,
                ids,
                after,
            });
        }
    }
}

fn start_of(para: ParaId) -> Place {
    Place { para, at: 0 }
}

fn end_of(para: &Paragraph) -> Place {
    Place {
        para: para.id,
        at: length(&para.text),
    }
}
