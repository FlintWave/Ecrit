// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes a script and checks it by reading it again.
//!
//! Every paragraph starts with the simplest spelling there is for it: its own bytes, if nobody touched
//! it. Then the whole file is read. Where a paragraph does not come back as itself, it gets the next
//! safer spelling, and the file is read again, until nothing is left that could be better.

use std::borrow::Cow;

use super::look::is_text;
use super::read::{Line, Script, View, is_control, paragraphs_of, read_lines};
use super::rustwell::parser::scanner::{breaks_note, is_blank};
use super::source::{Kept, Source, ends_everything, holds_speech, is_blank_text, is_held};
use super::spell::{JOINER, open_marks, spell};
use super::title::Top;
use super::{Reshaped, Saved, Written, source::Space};
use crate::combine::made_for;
use crate::ids::ParaId;
use crate::paragraph::{ParaKind, Paragraph};
use crate::snapshot::Snapshot;

/// Ways to spell a paragraph, from the one that changes least to the one that always works.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Way {
    /// As it stood in the file that was opened.
    Opened,
    Plain,
    /// With the mark that forces its kind.
    Marked,
    /// As action, or in a speech as part of the speech. Notes and cut text stay what they are.
    Words,
    MarkedWords,
}

impl Way {
    fn next(self) -> Option<Self> {
        match self {
            Self::Opened => Some(Self::Plain),
            Self::Plain => Some(Self::Marked),
            Self::Marked => Some(Self::Words),
            Self::Words => Some(Self::MarkedWords),
            Self::MarkedWords => None,
        }
    }
}

/// Where a paragraph stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    /// An empty paragraph, which is a blank line.
    Blank,
    /// An empty paragraph inside a speech, which two spaces hold together.
    Held,
    Name,
    /// Part of the speech above it, with no blank line between.
    Speech,
    /// A lyric directly below a name or a speech, with no more of the speech after it.
    Sung,
    Alone,
}

impl Role {
    fn is_in_speech(self) -> bool {
        matches!(self, Self::Held | Self::Name | Self::Speech | Self::Sung)
    }
}

/// How a paragraph came back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Same,
    /// Its words are there, as this kind or as several paragraphs, and it cannot be helped.
    Differs(ParaKind),
    /// Its words are there, but not the spaces that a new spelling would have.
    Worse(ParaKind),
    /// Not as it was meant.
    Wrong(ParaKind),
}

/// The two marks that open something.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct OpenMarks {
    notes: bool,
    cuts: bool,
}

/// One paragraph on its way into the file.
struct Part<'a> {
    para: &'a Paragraph,
    /// What the opened file has of this paragraph, if it still has the kind and text it had there.
    opened: Option<&'a Kept>,
    way: Way,
    role: Role,
    /// What its spelling is meant to be read as.
    kind: ParaKind,
    written: Cow<'a, str>,
    /// Marks in it that nothing closes and that have to be kept from finding an end further down.
    joined: OpenMarks,
    has_ordinary_space: bool,
    /// Where it stands in the file.
    start: usize,
    end: usize,
    outcome: Outcome,
}

struct Writer<'a> {
    source: &'a Source,
    /// Whether control characters are left out of everything that is copied.
    is_clean: bool,
    /// Whether this is the script that the opened file was written from.
    is_untouched: bool,
    top: Top<'a>,
    parts: Vec<Part<'a>>,
}

pub(super) fn write(script: &Snapshot, source: &Source) -> Written {
    let (writer, file) = Writer::settled(script, source);
    writer.finish(file)
}

/// Writes a script and reads it again. Each paragraph has the ID of the one that was written where it
/// stands.
pub(super) fn as_saved(script: &Snapshot, source: &Source) -> Saved {
    let (writer, file) = Writer::settled(script, source);
    let read = read_lines(&file);
    let (mut paras, places) = paragraphs_of(&read.lines);
    let parts = writer.parts.iter();
    let parts: Vec<_> = parts.map(|part| (part.start, part.para.id)).collect();
    let reshaped = give_ids(&mut paras, &places, &parts);
    Saved {
        paras,
        fields: read.title.fields,
        reshaped,
    }
}

/// Gives the paragraphs of a file the IDs of those that were written where they stand, and tells which ones begin or end elsewhere.
/// `parts` are the paragraphs of the script: where each starts in the file, and its ID.
pub(super) fn give_ids(
    paras: &mut [Paragraph],
    places: &[std::ops::Range<usize>],
    parts: &[(usize, ParaId)],
) -> Vec<Reshaped> {
    // The part of the script that was written where a paragraph starts.
    let part_at = |place: &std::ops::Range<usize>| {
        let above = parts.partition_point(|(start, _)| *start <= place.start);
        above.checked_sub(1)
    };
    // The parts that each paragraph is made of, and with it those that share one of them.
    let mut reshaped: Vec<(std::ops::Range<usize>, Vec<ParaId>)> = vec![];
    let mut last: Option<usize> = None;
    let mut pieces = 0;
    for (para, place) in paras.iter_mut().zip(places) {
        let Some(written) = part_at(place) else {
            continue;
        };
        let id = parts[written].1;
        if last == Some(written) {
            pieces += 1;
            para.id = made_for(id, &format!("piece {pieces}"));
        } else {
            pieces = 0;
            para.id = id;
        }
        last = Some(written);
        // What was written further down in the same paragraph has become a part of it.
        let inside = parts[written + 1..].iter();
        let inside = inside.take_while(|(start, _)| *start < place.end);
        let end = written + 1 + inside.count();
        match reshaped
            .last_mut()
            .filter(|(parts, _)| parts.contains(&written))
        {
            Some((parts, ids)) => {
                parts.end = parts.end.max(end);
                ids.push(para.id);
            }
            None => reshaped.push((written..end, vec![para.id])),
        }
    }
    let reshaped = reshaped
        .into_iter()
        .filter(|(parts, ids)| parts.len() > 1 || ids.len() > 1);
    let reshaped = reshaped.map(|(range, in_file)| Reshaped {
        in_script: parts[range].iter().map(|(_, id)| *id).collect(),
        in_file,
    });
    reshaped.collect()
}

impl<'a> Writer<'a> {
    /// The finished file, and the writer that knows where everything stands in it.
    fn settled(script: &'a Snapshot, source: &'a Source) -> (Self, String) {
        let mut writer = Self::new(script, source, false);
        if writer.is_untouched {
            // Where Fountain cannot say what a paragraph is, there are several ways to store it. It stays with the one that the
            // file has, also if today another one would be found first.
            writer.find_roles();
            writer.spell_all();
            let file = writer.assemble();
            writer.review(&read_lines(&file), 0);
            return (writer, file);
        }
        let mut file = writer.settle();
        if !is_text(&file) {
            // Copied control characters do no harm among enough words. When most of the words are gone,
            // the file would not pass for text any more, and could not be opened again.
            writer = Self::new(script, source, true);
            file = writer.settle();
        }
        (writer, file)
    }

    fn new(script: &'a Snapshot, source: &'a Source, is_clean: bool) -> Self {
        let file = &source.opened;
        let mut top = file
            .title
            .top_with(&file.top, script.fields(), file.line_ending);
        if is_clean {
            top.title = without_controls(top.title);
            top.space = without_controls(top.space);
        }
        let parts = script.paragraphs().iter().map(|para| {
            let opened = source.opened.paras.get(&para.id);
            let opened = opened.filter(|kept| kept.is_of(para));
            Part {
                para,
                opened,
                way: if opened.is_some() {
                    Way::Opened
                } else {
                    Way::Plain
                },
                role: Role::Alone,
                kind: para.kind,
                written: Cow::Borrowed(""),
                joined: OpenMarks::default(),
                has_ordinary_space: false,
                start: 0,
                end: 0,
                outcome: Outcome::Same,
            }
        });
        let parts: Vec<Part<'_>> = parts.collect();
        let above = [None]
            .into_iter()
            .chain(parts.iter().map(|part| Some(part.para.id)));
        let is_in_place = |(part, above): (&Part<'_>, Option<ParaId>)| {
            let space = part
                .opened
                .map(|kept| kept.space.as_ref().map(|space| space.after));
            space == Some(above)
        };
        Self {
            source,
            is_clean,
            is_untouched: file.is_from_script
                && top.is_as_opened
                && parts.len() == file.paras.len()
                && parts.iter().zip(above).all(is_in_place),
            top,
            parts,
        }
    }

    /// Finds the best spelling of everything, and gives the file.
    fn settle(&mut self) -> String {
        self.find_roles();
        self.spell_all();
        let mut round = 0;
        loop {
            let file = self.assemble();
            if self.part_open_marks(&file) {
                continue;
            }
            let script = read_lines(&file);
            round += 1;
            if !self.review(&script, round) {
                return file;
            }
            self.find_roles();
            self.spell_all();
        }
    }

    /// How this paragraph stood in the opened file, if that is the way to spell it.
    fn copy(&self, row: usize, way: Way) -> Option<&'a str> {
        let kept = self.parts[row].opened.filter(|_| way == Way::Opened);
        kept.map(|kept| kept.written.as_str())
    }

    /// Finds out where every paragraph stands. A name starts a speech, and the speech goes down to the
    /// last paragraph that has to be in it. Notes, cut text, lyrics and empty lines may stand between.
    fn find_roles(&mut self) {
        // The first paragraph that is not in the speech yet, but could be.
        let mut open: Option<usize> = None;
        for row in 0..self.parts.len() {
            let kind = self.parts[row].para.kind;
            let is_empty = self.is_empty(row);
            let role = if is_empty { Role::Blank } else { Role::Alone };
            self.parts[row].role = role;
            // A blank line that was held in a speech of the file holds this one, too.
            let is_held = self.copy(row, self.parts[row].way).is_some_and(is_held);
            match kind {
                ParaKind::Character if !is_empty => {
                    self.parts[row].role = Role::Name;
                    open = Some(row + 1);
                }
                ParaKind::Dialogue | ParaKind::Parenthetical if !is_empty || is_held => {
                    let Some(from) = open else { continue };
                    for between in &mut self.parts[from..=row] {
                        let is_empty = between.role == Role::Blank;
                        between.role = if is_empty { Role::Held } else { Role::Speech };
                    }
                    open = Some(row + 1);
                }
                ParaKind::Lyric if open == Some(row) && !is_empty => {
                    let stood_apart = |space: &Space| space.blank_lines > 0;
                    if !self.space_as_opened(row).is_some_and(stood_apart) {
                        self.parts[row].role = Role::Sung;
                    }
                }
                ParaKind::Lyric | ParaKind::Note | ParaKind::CutText => {}
                ParaKind::Action | ParaKind::Dialogue | ParaKind::Parenthetical if is_empty => {}
                _ => open = None,
            }
        }
    }

    /// Whether a paragraph is written as a blank line. A mark with nothing behind it, copied from the
    /// file, is not.
    fn is_empty(&self, row: usize) -> bool {
        let part = &self.parts[row];
        let copy = self.copy(row, part.way);
        part.para.kind != ParaKind::PageBreak
            && is_blank_text(&part.para.text)
            && copy.is_none_or(is_blank_text)
    }

    fn spell_all(&mut self) {
        for row in 0..self.parts.len() {
            let way = self.parts[row].way;
            let (kind, written) = self.spelling(row, way);
            let part = &mut self.parts[row];
            part.kind = kind;
            part.written = written;
            // Which marks need something in them is found out anew each time. It depends on the others.
            part.joined = OpenMarks::default();
        }
    }

    /// The kind that a paragraph is meant to be read as when it is spelled this way, and the spelling.
    fn spelling(&self, row: usize, way: Way) -> (ParaKind, Cow<'a, str>) {
        let part = &self.parts[row];
        let text = &part.para.text;
        let is_words = way >= Way::Words;
        let kind = match part.para.kind {
            ParaKind::Dialogue | ParaKind::Parenthetical if part.role != Role::Speech => {
                ParaKind::Action
            }
            // Their words would be printed.
            kind @ (ParaKind::Note | ParaKind::CutText) => kind,
            _ if is_words && matches!(part.role, Role::Speech | Role::Sung) => ParaKind::Dialogue,
            _ if is_words => ParaKind::Action,
            ParaKind::ComicPage | ParaKind::ComicPanel => ParaKind::SceneHeading,
            ParaKind::Section(0) => ParaKind::Section(1),
            kind => kind,
        };
        let copy = self.copy(row, way);
        match part.role {
            Role::Blank if copy.is_some_and(is_blank_text) => {}
            Role::Held if copy.is_some_and(is_held) => {}
            _ if self.is_untouched => {}
            Role::Blank | Role::Held => {
                let line = if part.role == Role::Held { "  " } else { "" };
                let lines = vec![line; text.split('\n').count()];
                return (kind, Cow::Owned(lines.join(self.line_ending())));
            }
            _ => {}
        }
        if let Some(copy) = copy {
            return (kind, self.copied(copy));
        }
        let marked =
            matches!(way, Way::Marked | Way::MarkedWords) || is_words && kind == part.para.kind;
        let mut written = spell(kind, text, marked);
        if self.line_ending() != "\n" {
            written = written.replace('\n', self.line_ending());
        }
        (kind, Cow::Owned(written))
    }

    fn line_ending(&self) -> &'static str {
        self.source.opened.line_ending
    }

    fn copied(&self, text: &'a str) -> Cow<'a, str> {
        if self.is_clean {
            without_controls(Cow::Borrowed(text))
        } else {
            Cow::Borrowed(text)
        }
    }

    /// Puts the file together and notes where everything stands.
    fn assemble(&mut self) -> String {
        let mut file = self.top();
        for row in 0..self.parts.len() {
            if row > 0 {
                let space = self.space_above(row);
                push(&mut file, &space);
            }
            let part = &mut self.parts[row];
            part.start = file.len();
            push(&mut file, &part.written);
            part.end = file.len();
        }
        push(&mut file, &self.end());
        file
    }

    /// Whether the script has nothing in it that needs a place in the file.
    fn is_bare(&self) -> bool {
        self.parts.iter().all(|part| part.role == Role::Blank)
    }

    /// What stands before the first paragraph.
    fn top(&self) -> String {
        let file = &self.source.opened;
        if self.is_untouched {
            return file.top.clone();
        }
        let Top { title, space, .. } = &self.top;
        // In the opened file everything stands as it should, unless there was no paragraph yet.
        let is_new = if self.top.is_as_opened {
            file.is_bare && !self.is_bare()
        } else {
            !self.is_bare() || !file.end.is_empty()
        };
        let mut top = title.clone().into_owned();
        if !title.is_empty() {
            if is_new && !title.ends_with(['\n', '\r']) {
                push(&mut top, self.line_ending());
            }
            // The title page needs a blank line below it. One with a word joiner in it is none there.
            // An empty paragraph may have been that line, and it is gone or has words now.
            let first = space.split(['\n', '\r']).next().unwrap_or_default();
            let is_blank = |part: &Part<'_>| part.role == Role::Blank;
            let is_near = is_new || !self.parts.first().is_none_or(is_blank);
            if is_near && space.is_empty() || first.contains(JOINER) {
                push(&mut top, self.line_ending());
            }
        }
        push(&mut top, space);
        // And a paragraph needs a line of its own. Only a byte order mark at the start of the file may stand in it.
        let is_mark = title.is_empty() && space == "\u{feff}";
        if is_new && !space.is_empty() && !is_mark && !space.ends_with(['\n', '\r']) {
            push(&mut top, self.line_ending());
        }
        top
    }

    /// What stands after the last paragraph.
    fn end(&self) -> Cow<'a, str> {
        let file = &self.source.opened;
        let end = self.copied(&file.end);
        if self.is_untouched {
            return end;
        }
        let last = self.parts.last();
        let missing = if file.is_bare && !self.is_bare() {
            if end.is_empty() { 1 } else { 2 }
        } else {
            let is_in_speech = last.is_some_and(|part| part.role.is_in_speech());
            usize::from(is_in_speech && holds_speech(&end))
        };
        if missing == 0 {
            return end;
        }
        let mut space = self.line_ending().repeat(missing);
        push(&mut space, &end);
        Cow::Owned(space)
    }

    /// The space above a paragraph in the opened file, if the paragraph above it is still the same.
    fn space_as_opened(&self, row: usize) -> Option<&'a Space> {
        let (above, below) = (&self.parts[row - 1], &self.parts[row]);
        let space = self
            .source
            .opened
            .paras
            .get(&below.para.id)?
            .space
            .as_ref()?;
        (space.after == above.para.id && !below.has_ordinary_space).then_some(space)
    }

    /// The space between a paragraph and the one above it. It is copied if it was between the same two
    /// paragraphs and still means the same.
    fn space_above(&self, row: usize) -> Cow<'a, str> {
        let (above, below) = (&self.parts[row - 1], &self.parts[row]);
        if self.is_untouched
            && let Some(space) = self.space_as_opened(row)
        {
            return Cow::Borrowed(&space.text);
        }
        let fitting = self.blank_lines_between(row);
        // An empty paragraph that got no line of its own in the file has nothing between it and the next one.
        if let Some(space) = self
            .space_as_opened(row)
            .filter(|space| ends_line(&space.text))
            && !(above.role.is_in_speech() && space.blank_lines > 0 && space.holds_speech)
            && (fitting.contains(&space.blank_lines)
                || !is_part_of_speech(below)
                    && self.is_as_opened(row - 1)
                    && self.is_as_opened(row))
        {
            return self.copied(&space.text);
        }
        // A second blank line above a heading belongs to the heading, wherever that goes.
        let kept = self.source.opened.paras.get(&below.para.id);
        let space = kept.and_then(|kept| kept.space.as_ref());
        let is_wide = |space: &Space| fitting.contains(&2) && space.blank_lines == 2;
        let blank_lines = if space.is_some_and(is_wide) {
            2
        } else {
            *fitting.start()
        };
        Cow::Owned(self.line_ending().repeat(blank_lines + 1))
    }

    /// How many blank lines may stand between a paragraph and the one above it, so that both stay what
    /// they are and none is taken for an empty paragraph.
    fn blank_lines_between(&self, row: usize) -> std::ops::RangeInclusive<usize> {
        let (above, below) = (&self.parts[row - 1], &self.parts[row]);
        let is_heading = below.role == Role::Alone && below.kind == ParaKind::SceneHeading;
        match (above.role, below.role) {
            (_, Role::Held | Role::Speech) => 0..=0,
            (_, Role::Sung) => 0..=1,
            (Role::Blank, _) if is_heading => 1..=1,
            (Role::Blank, _) => 0..=0,
            _ if is_heading => 1..=2,
            _ => 1..=1,
        }
    }

    /// Whether a paragraph is the same kind of thing that it was in the opened file, whatever its words.
    fn is_as_opened(&self, row: usize) -> bool {
        let part = &self.parts[row];
        let kept = self.source.opened.paras.get(&part.para.id);
        kept.is_some_and(|kept| {
            let was_blank = is_blank_text(&kept.written);
            let is_still = match part.role {
                Role::Blank => was_blank && kept.kind != ParaKind::Dialogue,
                Role::Held => was_blank && kept.kind == ParaKind::Dialogue,
                // Words on a page break end up below it.
                _ if part.kind == ParaKind::PageBreak => is_blank_text(&part.para.text),
                _ => !was_blank && part.kind == part.para.kind,
            };
            is_still && kept.kind == part.para.kind
        })
    }

    /// A mark that opens a note or cut text and is not closed in its paragraph is text. If an end for it
    /// comes further down, it would swallow everything up to there. Puts something invisible into such
    /// marks, and tells whether there were any.
    fn part_open_marks(&mut self, file: &str) -> bool {
        let last_close = file.rfind("*/");
        let mut found = false;
        // From the bottom up, so that the search for the end of a note never goes over a line twice.
        let mut known: Option<(usize, bool)> = None;
        for part in self.parts.iter_mut().rev() {
            if !part.written.contains("[[") && !part.written.contains("/*") {
                continue;
            }
            let view = View::new(&part.written);
            let (notes, cuts) = open_marks(&view.text);
            let is_below = |close| close >= part.end;
            let mut closed = OpenMarks {
                notes: false,
                cuts: !cuts.is_empty() && last_close.is_some_and(is_below),
            };
            let reaches_end = notes.last().is_some_and(|open| {
                let mut below = view.text[*open..].split('\n').skip(1);
                !below.any(breaks_note)
            });
            if reaches_end {
                let closes = note_closes(file, part.end, known);
                known = Some((part.end, closes));
                closed.notes = closes;
            }
            if closed.notes || closed.cuts {
                part.joined.notes |= closed.notes;
                part.joined.cuts |= closed.cuts;
                part.written = Cow::Owned(with_joiners(part.written.clone(), closed).into_owned());
                found = true;
            }
        }
        found
    }

    /// Compares what was read with what was meant. Gives paragraphs that came back wrong their next way,
    /// and tells whether anything changed.
    fn review(&mut self, script: &Script, round: usize) -> bool {
        let mut lines = script.lines.as_slice();
        // How far the lines so far reach. A paragraph that starts before that was swallowed.
        let mut reach = 0;
        let mut name_is_wrong = false;
        let mut above_is_wrong = false;
        let mut wrong = vec![];
        let mut odd_space = vec![];
        for row in 0..self.parts.len() {
            let part = &self.parts[row];
            let before = lines.partition_point(|line| line.start < part.start);
            let (stray, rest) = lines.split_at(before);
            let count = rest.partition_point(|line| line.start <= part.end);
            let (own, rest) = rest.split_at(count);
            lines = rest;
            reach = stray.iter().map(|line| line.end).fold(reach, usize::max);

            let is_swallowed = reach > part.start;
            // Outside a speech, one that came back as part of the same kind above only needs a blank line.
            let goes_on = |line: &Line| !line.starts && line.kind == part.kind;
            let is_joined = own.first().is_some_and(goes_on) && !part.role.is_in_speech();
            let outcome = if is_joined {
                Outcome::Wrong(part.para.kind)
            } else {
                judge(part, own)
            };
            let is_wrong = matches!(outcome, Outcome::Wrong(_) | Outcome::Worse(_));
            // Only the one that misled the reader is changed, and not those that it misled about.
            let touches = above_is_wrong && self.touches_above(row);
            let is_misled = is_swallowed
                || part.role.is_in_speech() && part.role != Role::Name && name_is_wrong
                || touches;
            if is_wrong && !is_misled && !is_joined {
                wrong.push(row);
            }
            // In a long row of lines without a blank one between, each would wait for the one above.
            if is_wrong && touches && round > 8 {
                odd_space.push(row);
            }
            if part.role == Role::Name {
                name_is_wrong = is_wrong;
            }
            // A paragraph that was taken for a name starts a speech. That goes on through everything that
            // may stand in one and looks right there.
            let goes_through = match part.kind {
                ParaKind::Lyric | ParaKind::Note | ParaKind::CutText => true,
                _ => part.role == Role::Blank && is_held(&part.written),
            };
            above_is_wrong = is_wrong || touches && goes_through;
            reach = own.iter().map(|line| line.end).fold(reach, usize::max);
            if !stray.is_empty() || is_joined {
                odd_space.push(row);
            }
            self.parts[row].outcome = outcome;
        }
        let mut changed = false;
        for row in wrong {
            changed |= self.raise(row, round);
        }
        // Something was read in the space between two paragraphs. While a paragraph is still wrong,
        // that is the likelier reason.
        if !changed || round > 8 {
            changed |= self.use_ordinary_space(&odd_space);
        }
        changed
    }

    /// Whether the paragraph above could go on in this one if it is misread, because no blank line that
    /// ends everything stands between them.
    fn touches_above(&self, row: usize) -> bool {
        let part = &self.parts[row];
        let is_free = !part.role.is_in_speech() || part.role == Role::Name;
        is_free && row > 0 && !ends_everything(&self.space_above(row))
    }

    /// Makes sure that a paragraph does not touch the ones above and below.
    fn part_from_neighbors(&mut self, row: usize) -> bool {
        let rows = [row, row + 1]
            .into_iter()
            .filter(|row| *row < self.parts.len());
        let touching: Vec<usize> = rows.filter(|row| self.touches_above(*row)).collect();
        self.use_ordinary_space(&touching)
    }

    fn use_ordinary_space(&mut self, rows: &[usize]) -> bool {
        let mut changed = false;
        for row in rows {
            if let Some(part) = self.parts.get_mut(*row) {
                changed |= !part.has_ordinary_space;
                part.has_ordinary_space = true;
            }
        }
        changed
    }

    /// Gives a paragraph its next way. When there is none, the space around it may be at fault.
    fn raise(&mut self, row: usize, round: usize) -> bool {
        let mut way = self.parts[row].way;
        while let Some(next) = way.next() {
            way = next;
            // Nothing takes this many rounds. If something ever does, it is cut short.
            if round > 40 && way != Way::MarkedWords {
                continue;
            }
            // Before it is stored as something else, it gets a blank line on both sides.
            if way == Way::Words && self.part_from_neighbors(row) {
                return true;
            }
            let current = &self.parts[row];
            let (kind, written) = self.spelling(row, way);
            let written = with_joiners(written, current.joined);
            if kind != current.kind || written != current.written {
                self.parts[row].way = way;
                return true;
            }
        }
        self.use_ordinary_space(&[row, row + 1])
    }

    fn finish(self, file: String) -> Written {
        let differing = self.parts.iter().filter_map(|part| match part.outcome {
            Outcome::Same => None,
            Outcome::Differs(kind) | Outcome::Worse(kind) | Outcome::Wrong(kind) => {
                Some((part.para.id, part.para.kind, kind))
            }
        });
        Written {
            file: file.into_bytes(),
            source: self.source.clone(),
            stored_differently: differing.collect(),
        }
    }
}

fn without_controls(text: Cow<'_, str>) -> Cow<'_, str> {
    if !text.contains(is_control) {
        return text;
    }
    let mut clean = String::with_capacity(text.len());
    text.split(is_control)
        .for_each(|piece| push(&mut clean, piece));
    Cow::Owned(clean)
}

fn ends_line(space: &str) -> bool {
    space.contains(['\n', '\r'])
}

/// Adds a piece to the file. Where an old Mac line ending and a Unix one meet, they would become a single
/// Windows one, and a blank line would be gone.
pub(super) fn push(file: &mut String, piece: &str) {
    if file.ends_with('\r') && piece.starts_with('\n') {
        file.push('\r');
    }
    file.push_str(piece);
}

/// Whether a paragraph has to stand directly below the one above it.
fn is_part_of_speech(part: &Part<'_>) -> bool {
    matches!(part.role, Role::Held | Role::Speech)
}

/// Whether a note opened in the line that ends at `from` finds its end further down. `known` is the
/// answer for a place further down.
fn note_closes(file: &str, from: usize, known: Option<(usize, bool)>) -> bool {
    let mut start = from;
    loop {
        // To the start of the next line.
        let Some(end) = file[start..].find(['\r', '\n']) else {
            return false;
        };
        start += end;
        start += if file[start..].starts_with("\r\n") {
            2
        } else {
            1
        };
        if let Some((_, closes)) = known.filter(|(place, _)| start > *place) {
            return closes;
        }
        let line = file[start..].split(['\r', '\n']).next().unwrap_or_default();
        if breaks_note(line) {
            return false;
        }
        if line.contains("]]") {
            return true;
        }
    }
}

/// Puts something invisible into marks that open a note or cut text and are not closed.
fn with_joiners(written: Cow<'_, str>, which: OpenMarks) -> Cow<'_, str> {
    if which == OpenMarks::default() {
        return written;
    }
    let view = View::new(&written);
    let (notes, cuts) = open_marks(&view.text);
    let mut places = vec![];
    places.extend(notes.into_iter().filter(|_| which.notes));
    places.extend(cuts.into_iter().filter(|_| which.cuts));
    places.sort_unstable();
    let mut text = String::with_capacity(written.len() + places.len() * JOINER.len_utf8());
    let mut from = 0;
    for place in places {
        let place = view.place(place);
        text.push_str(&written[from..place]);
        text.push(JOINER);
        from = place;
    }
    text.push_str(&written[from..]);
    Cow::Owned(text)
}

/// Compares a paragraph with the lines that were read in its place.
fn judge(part: &Part<'_>, lines: &[Line]) -> Outcome {
    let para = part.para;
    if matches!(part.role, Role::Blank | Role::Held) {
        return Outcome::Same;
    }
    let Some(first) = lines.first() else {
        return Outcome::Wrong(ParaKind::Action);
    };
    let is_one = first.starts && lines[1..].iter().all(|line| !line.starts);
    let read: Cow<'_, str> = match lines {
        [line] => Cow::Borrowed(&line.text),
        _ => Cow::Owned(
            lines
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        ),
    };
    if is_one && first.kind == para.kind && is_same_text(para.kind, &read, &para.text) {
        return Outcome::Same;
    }
    let is_other = |line: &&Line| line.kind != para.kind && !is_blank_text(&line.text);
    let other = lines
        .iter()
        .find(is_other)
        .map_or(para.kind, |line| line.kind);
    let is_meant = |(row, line): (usize, &Line)| match part.kind {
        ParaKind::PageBreak if row > 0 => line.kind == ParaKind::Action,
        kind => line.kind == kind,
    };
    let is_as_meant = lines.iter().enumerate().all(is_meant);
    if is_as_meant && words(&read).eq(words(&para.text)) {
        // A copy has all the words, too, if another program has changed only the spaces.
        if part.way == Way::Opened && !has_same_spaces(part, &read) {
            return Outcome::Worse(other);
        }
        Outcome::Differs(other)
    } else {
        Outcome::Wrong(other)
    }
}

/// Whether what was read has the spaces of a paragraph, as far as a file can say them: those in front of a line of action or in
/// a note, and the blank lines inside a speech.
fn has_same_spaces(part: &Part<'_>, read: &str) -> bool {
    let is_exact = matches!(
        part.para.kind,
        ParaKind::Action | ParaKind::Note | ParaKind::CutText
    );
    let settled = |text: &str| {
        let lines = text.split('\n').map(|line| match line {
            _ if is_blank_text(line) => "",
            _ if is_exact => line,
            _ => line.trim_matches(is_blank),
        });
        let is_word = |line: &&str| part.role == Role::Speech || !line.is_empty();
        let lines: Vec<&str> = lines.filter(is_word).collect();
        lines.join("\n").trim_matches('\n').to_owned()
    };
    settled(read) == settled(&part.para.text)
}

/// The lines of a text that have something in them.
pub(super) fn words(text: &str) -> impl Iterator<Item = &str> {
    let lines = text.split('\n').map(|line| line.trim_matches(is_blank));
    lines.filter(|line| !line.is_empty())
}

/// Whether two texts of a kind are the same, apart from what means nothing in it.
fn is_same_text(kind: ParaKind, one: &str, other: &str) -> bool {
    one == other || settled(kind, one).eq(settled(kind, other))
}

/// The lines of a text without what means nothing in a paragraph of this kind: spaces in a line that has
/// nothing else, spaces around centered text, and in a kind that is one line, spaces and blank lines
/// before it and blank lines behind it.
fn settled(kind: ParaKind, text: &str) -> impl Iterator<Item = &str> {
    let is_one_line = matches!(
        kind,
        ParaKind::SceneHeading
            | ParaKind::Character
            | ParaKind::Transition
            | ParaKind::Section(_)
            | ParaKind::Synopsis
    );
    let edges: &[char] = if is_one_line { &['\n', ' ', '\t'] } else { &[] };
    let start = text.trim_start_matches(edges);
    // Spaces at the end of the last line are words, but a blank line below it is nothing.
    let last = start.rfind(|letter| !edges.contains(&letter)).unwrap_or(0);
    let end = start[last..].find('\n').filter(|_| is_one_line);
    let text = end.map_or(start, |end| &start[..last + end]);
    text.split('\n').map(move |line| {
        let rest = line.trim_start_matches(is_blank);
        match kind {
            _ if rest.is_empty() => rest,
            ParaKind::Centered => rest.trim_end_matches(is_blank),
            _ if is_one_line => rest,
            _ => line,
        }
    })
}
