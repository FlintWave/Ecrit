// SPDX-License-Identifier: GPL-3.0-or-later
//! Turns what a writer does into named commands. Typing, erasing, pasting and finishing an input
//! method are all "replace this range with this text". Dragging moves a range.
//!
//! A scene is its heading's ID, so identity follows the words. A paragraph that has words left keeps
//! its ID and kind, and a whole paragraph stays the same one wherever it goes. When what is left of two
//! paragraphs becomes one, the first wins. A paragraph that was taken out together with what follows it
//! is gone, and nothing written in its place has its ID.
//!
//! The functions here only plan. They give the commands, and the place where the cursor belongs once
//! those are applied. They change nothing.

use std::ops::Range;
use std::sync::Arc;

use crate::command::{Command, Refusal};
use crate::document::Document;
use crate::ids::{ParaId, PartId};
use crate::paragraph::{ParaKind, Paragraph, Place, admit};
use crate::text::{byte_at, clean_lines, length};

/// Replaces everything between two places, which may come in either order, with text from outside.
///
/// The first line takes the kind of the first paragraph in the range, and the lines after it the kind
/// that follows that one. Whole lines are replaced by whole lines: the paragraph after them is left
/// alone. Where nothing is left of several paragraphs, an empty Action remains. Text that has nothing
/// usable in it is refused, so that a damaged clipboard cannot erase anything.
pub fn replace_range(
    document: &Document,
    part: PartId,
    start: Place,
    end: Place,
    text: &str,
    new_ids: &mut dyn FnMut() -> ParaId,
) -> Result<(Vec<Command>, Place), Refusal> {
    let mut plan = Plan::new(document, part, new_ids)?;
    let span = Span::new(document, start, end)?;
    let lines = clean_lines(text);
    let erasing = lines == [""];
    if erasing && (start == end || !text.is_empty()) {
        return Err(Refusal::Nothing);
    }
    let only_a_break = plan.is_only_a_break(span);
    if only_a_break && lines == ["", ""] {
        return Err(Refusal::Nothing);
    }
    // Taking out the break between two empty paragraphs is Backspace right after Enter, and has to
    // give back the first of them.
    let takes_back_enter = erasing && only_a_break && plan.length(span.last) == 0;
    let cursor = if span.first == span.last {
        plan.replace_inside(span, lines)
    } else if span.start == 0 && !takes_back_enter {
        plan.replace_whole(span, lines)
    } else {
        plan.replace_after_words(span, lines)
    };
    plan.finish(cursor)
}

/// Starts a new paragraph of the given kind at a place: below, with the words after the place, or
/// above when the place is at the start of the words.
pub fn split(
    document: &Document,
    part: PartId,
    at: Place,
    kind: ParaKind,
    new_ids: &mut dyn FnMut() -> ParaId,
) -> Result<(Vec<Command>, Place), Refusal> {
    let mut plan = Plan::new(document, part, new_ids)?;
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

/// Replaces everything between two places, which may come in either order, with whole paragraphs. Words
/// left at either end of the range stay what they are, and are parted when both ends are in one
/// paragraph. A paragraph that nothing is left of is gone, also when it was empty before.
///
/// An ID that is in the script is replaced by a new one, unless only a paragraph that goes has it.
pub fn insert_paras(
    document: &Document,
    part: PartId,
    start: Place,
    end: Place,
    paras: Vec<Paragraph>,
    new_ids: &mut dyn FnMut() -> ParaId,
) -> Result<(Vec<Command>, Place), Refusal> {
    let mut plan = Plan::new(document, part, new_ids)?;
    let span = Span::new(document, start, end)?;
    if paras.is_empty() {
        return Err(Refusal::Nothing);
    }
    let cursor = plan.replace_with_paras(span, paras);
    plan.finish(cursor)
}

/// Moves everything between two places, which may come in either order, to a third. Whole paragraphs
/// stay paragraphs of their own, and part the words they are dropped into. Words from a paragraph that
/// is not selected whole join the words they are dropped at. So do all the words of one paragraph when
/// they are selected without a line break and dropped among other words.
///
/// Dropping a selection into itself is refused with [`Refusal::Nothing`]. So is dropping whole
/// paragraphs, or a range over several, right beside where they stand, with only a paragraph break
/// between.
pub fn move_range(
    document: &Document,
    part: PartId,
    start: Place,
    end: Place,
    to: Place,
    new_ids: &mut dyn FnMut() -> ParaId,
) -> Result<(Vec<Command>, Place), Refusal> {
    let mut plan = Plan::new(document, part, new_ids)?;
    let span = Span::new(document, start, end)?;
    let row = document.check(to)?;
    if start == end || span.holds(row, to.at) {
        return Err(Refusal::Nothing);
    }
    let among_words = 0 < to.at && to.at < plan.length(row);
    let as_words = span.first == span.last && among_words;
    let span = plan.without_edge_breaks(span);
    let starts_para = span.start == 0;
    let ends_para = span.end == plan.length(span.last);
    let is_part_of_one = span.first == span.last && !(starts_para && ends_para);
    let is_right_below = ends_para && (row, to.at) == (span.last + 1, 0);
    let is_right_above = starts_para && row + 1 == span.first && to.at == plan.length(row);
    if !is_part_of_one && (is_right_below || is_right_above) {
        return Err(Refusal::Nothing);
    }
    let cursor = plan.move_span(span, row, to.at, as_words);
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
        // The two are the same for nearly every letter that is typed.
        let to = if end == start {
            from
        } else {
            (document.check(end)?, end.at)
        };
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
    part: PartId,
    paras: &'a [Arc<Paragraph>],
    new_ids: &'a mut dyn FnMut() -> ParaId,
    commands: Vec<Command>,
}

impl<'a> Plan<'a> {
    fn new(
        document: &'a Document,
        part: PartId,
        new_ids: &'a mut dyn FnMut() -> ParaId,
    ) -> Result<Self, Refusal> {
        if part != document.part() {
            return Err(Refusal::UnknownPart);
        }
        Ok(Self {
            part,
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
    /// after it are the paragraph, and the other lines go above. Those are Action when the paragraph is
    /// of a kind that does not repeat, so that nothing pasted in front of a heading is a new scene.
    fn replace_inside(&mut self, span: Span, mut lines: Vec<String>) -> Place {
        let row = span.first;
        let kind = self.paras[row].kind;
        let next = kind_of_next(kind, &lines);
        let last_line = lines.pop().unwrap_or_default();
        let words_follow = span.end < self.length(row);
        let at = self.place(row, span.start);
        self.delete_text(row, span.start..span.end);
        if lines.is_empty() {
            return self.insert_text(at, last_line);
        }
        if span.start == 0 && words_follow {
            let above = if next == kind { kind } else { ParaKind::Action };
            let new = self.new_paras(above, above, lines);
            self.insert_paras(self.above(row), new);
            return self.insert_text(at, last_line);
        }
        // Words that are only pushed down stay what they are.
        let is_pushed = words_follow && last_line.is_empty();
        let below = self.split(at, if is_pushed { kind } else { next });
        self.insert_text(at, lines.remove(0));
        let new = self.new_paras(next, next, lines);
        self.insert_paras(Some(at.para), new);
        self.insert_text(start_of(below), last_line)
    }

    /// Whether a range is nothing but the break between two paragraphs.
    fn is_only_a_break(&self, span: Span) -> bool {
        span.last == span.first + 1 && span.start == self.length(span.first) && span.end == 0
    }

    /// A range over several paragraphs that starts with the whole of the first. That one is gone, with
    /// all the others that nothing is left of, and new paragraphs take their place.
    fn replace_whole(&mut self, span: Span, mut lines: Vec<String>) -> Place {
        let Span { first, last, .. } = span;
        let has_words = lines.iter().any(|line| !line.is_empty());
        let (kind, next) = if has_words {
            let kind = self.paras[first].kind;
            (kind, kind.next_line())
        } else {
            (ParaKind::Action, ParaKind::Action)
        };
        let last_line = lines.pop().unwrap_or_default();

        let words_follow = 0 < span.end && span.end < self.length(last);
        let is_untouched = span.end == 0 && !self.is_everything(span);
        let last_is_left = words_follow || is_untouched;

        // The last line goes in front of the words that are left. If the paragraph after the range was
        // not touched, it stays that way, and the last line is a paragraph too.
        let last_kind = if lines.is_empty() { kind } else { next };
        let mut new = self.new_paras(kind, next, lines);
        let line = if words_follow || is_untouched && last_line.is_empty() {
            self.paras[last].id
        } else {
            let para = self.new_para(last_kind, String::new());
            let id = para.id;
            new.push(para);
            id
        };
        self.insert_paras(self.above(first), new);
        if words_follow {
            self.delete_text(last, 0..span.end);
        }
        self.delete_paras(first..last + usize::from(!last_is_left));
        self.insert_text(start_of(line), last_line)
    }

    /// A range over several paragraphs with words left in the first. The first line goes behind those,
    /// and the last in front of what is left of the last paragraph.
    fn replace_after_words(&mut self, span: Span, mut lines: Vec<String>) -> Place {
        let Span { first, last, .. } = span;
        let next = kind_of_next(self.paras[first].kind, &lines);
        let last_line = lines.pop().unwrap_or_default();
        let at = self.place(first, span.start);
        self.delete_text(first, span.start..self.length(first));
        if lines.is_empty() {
            self.delete_text(last, 0..span.end);
            self.delete_paras(first + 1..last);
            self.join(at.para, last);
            return self.insert_text(at, last_line);
        }
        self.insert_text(at, lines.remove(0));
        let mut new = self.new_paras(next, next, lines);
        if span.end == 0 || span.end < self.length(last) {
            self.delete_text(last, 0..span.end);
            self.delete_paras(first + 1..last);
            self.insert_paras(Some(at.para), new);
            return self.insert_text(self.place(last, 0), last_line);
        }
        self.delete_paras(first + 1..last + 1);
        let below = self.new_para(next, last_line);
        let cursor = end_of(&below);
        new.push(below);
        self.insert_paras(Some(at.para), new);
        cursor
    }

    /// Whether a range covers the whole script.
    fn is_everything(&self, span: Span) -> bool {
        (span.first, span.start) == (0, 0)
            && span.last + 1 == self.paras.len()
            && span.end == self.length(span.last)
    }

    /// A range that whole paragraphs take the place of.
    fn replace_with_paras(&mut self, span: Span, paras: Vec<Paragraph>) -> Place {
        let Span { first, last, .. } = span;
        // Words before the range stay in the first paragraph, words after it in the last. If the range
        // ends where a paragraph starts, that one is after the range, even if it is empty.
        let stays_above = span.start > 0;
        let is_untouched = first < last && span.end == 0 && !self.is_everything(span);
        let stays_below = span.end < self.length(last) || is_untouched;
        let gone = first + usize::from(stays_above)..last + usize::from(!stays_below);

        let rows = self.paras.iter().enumerate();
        let kept = rows.filter(|(row, _)| !gone.contains(row));
        let taken = kept.map(|(_, para)| para.id).collect();
        let paras = admit(paras, taken, self.new_ids);
        let cursor = paras.last().map(end_of);

        if first < last {
            if stays_above {
                self.delete_text(first, span.start..self.length(first));
            }
            if stays_below {
                self.delete_text(last, 0..span.end);
            }
        } else if stays_above || stays_below {
            self.delete_text(first, span.start..span.end);
            if stays_above && stays_below {
                self.split(self.place(first, span.start), self.paras[first].kind);
            }
        }
        // The old ones go first, because the new ones may have their IDs. A script is never without a
        // paragraph, so when all of it goes, an empty one holds the place meanwhile.
        let holder = (gone.len() == self.paras.len())
            .then(|| self.new_para(ParaKind::Action, String::new()));
        self.insert_paras(None, holder.iter().cloned().collect());
        self.delete_paras(gone);
        let after = if stays_above {
            Some(self.paras[first].id)
        } else {
            self.above(first)
        };
        self.insert_paras(after, paras);
        if let Some(holder) = holder {
            self.commands.push(Command::DeleteParas {
                part: self.part,
                ids: vec![holder.id],
            });
        }
        cursor.unwrap_or(self.place(first, span.start))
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

    /// Moves a range to a place outside it. `row` and `at` are the place. `as_words` makes words even
    /// of a whole paragraph.
    fn move_span(&mut self, span: Span, row: usize, mut at: usize, as_words: bool) -> Place {
        let Span { first, last, .. } = span;
        // Words before the range stay in the first paragraph, words after it in the last.
        let stays_above = span.start > 0;
        let stays_below = span.end < self.length(last);
        if first == last && (stays_above || stays_below || as_words) {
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

    /// Makes a paragraph of every line, the first of one kind and the others of the next.
    fn new_paras(&mut self, kind: ParaKind, next: ParaKind, lines: Vec<String>) -> Vec<Paragraph> {
        let kinds = std::iter::once(kind).chain(std::iter::repeat(next));
        let lines = kinds.zip(lines);
        lines
            .map(|(kind, text)| self.new_para(kind, text))
            .collect()
    }

    fn delete_text(&mut self, row: usize, range: Range<usize>) {
        if !range.is_empty() {
            self.commands.push(Command::DeleteText {
                part: self.part,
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
                part: self.part,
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
            part: self.part,
            at,
            new_id,
            new_kind,
        });
        new_id
    }

    fn join(&mut self, first: ParaId, second_row: usize) {
        self.commands.push(Command::Join {
            part: self.part,
            first,
            second: self.paras[second_row].id,
        });
    }

    fn insert_paras(&mut self, after: Option<ParaId>, paras: Vec<Paragraph>) {
        if !paras.is_empty() {
            self.commands.push(Command::InsertParas {
                part: self.part,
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
                part: self.part,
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
                part: self.part,
                ids,
                after,
            });
        }
    }
}

/// The kind of the lines after the first. Line breaks alone are Enter, which repeats the kind.
fn kind_of_next(kind: ParaKind, lines: &[String]) -> ParaKind {
    let has_words = lines.iter().any(|line| !line.is_empty());
    if has_words { kind.next_line() } else { kind }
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
