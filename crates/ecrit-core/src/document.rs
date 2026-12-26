// SPDX-License-Identifier: GPL-3.0-or-later
//! A live script or plan document: an ordered list of paragraphs that only commands can change.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::command::{Command, Refusal};
use crate::fields::{FieldChange, Fields, LiveFields};
use crate::ids::{ParaId, PartId};
use crate::large::{BLOCK, List, LongText, PIECE};
use crate::notice::Notice;
use crate::paragraph::{ParaKind, Paragraph, Place, admit};
use crate::snapshot::Snapshot;
use crate::text::{Before, is_clean};

/// The parts of a project that have paragraphs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DocumentKind {
    /// One draft of the script. Its fields are its title page.
    Draft,
    /// A document of the plan, which all drafts share.
    Plan,
}

/// A draft of the script or a plan document. It always has at least one paragraph, no two share an ID,
/// and the text holds no character that the page would show as something else.
#[derive(Debug)]
pub struct Document {
    part: PartId,
    kind: DocumentKind,
    /// Goes up by one with every command applied.
    version: u64,
    fields: LiveFields,
    paras: Vec<Arc<Paragraph>>,
    /// Only while an edit goes on, see [`Document::settle`].
    large: Large,
    /// The row where the last search ended, tried first by the next one. It is only a guess: every
    /// search checks the ID found there, so a wrong guess costs time and nothing else.
    guess: AtomicUsize,
    /// The place that was found last, and the paragraph it is in. The next one is mostly close to it, and a
    /// paragraph can be as long as a novel. This is no guess: whatever changes a paragraph moves it along or
    /// drops it.
    mark: Mutex<Option<(ParaId, Before)>>,
    /// See [`Document::work`].
    work: AtomicU64,
}

/// Looking at a row takes about as long as counting so many bytes.
pub(crate) const ROW: usize = 16;

/// What an edit goes on with once it has gone over the document very often. How quick that is does not depend on the
/// order of its commands.
#[derive(Debug, Default)]
struct Large {
    /// All paragraphs. [`Document::paras`] is empty then.
    rows: Option<List<Arc<Paragraph>>>,
    /// The texts of long paragraphs. The paragraphs themselves have none then.
    texts: HashMap<ParaId, LongText>,
    /// How many rows this edit has looked at or moved so far.
    passed: usize,
    /// How often it has changed each long paragraph. One that comes out of another by a split goes on counting.
    changes: HashMap<ParaId, usize>,
}

/// So often an edit goes over all rows before it makes a [`List`] of them, which takes about as long. A few rows more
/// than there are make no difference in a short script.
const PASSES: usize = if cfg!(test) { 2 } else { 64 };
const FEW: usize = if cfg!(test) { 0 } else { 100 };

/// A paragraph with more bytes than this is long.
const LONG: usize = 2 * PIECE;

/// So often an edit changes a long paragraph before it takes the text to pieces, which takes about as long.
const CHANGES: usize = if cfg!(test) { 2 } else { 32 };

impl Document {
    fn of(
        part: PartId,
        kind: DocumentKind,
        version: u64,
        fields: Fields,
        paras: Vec<Arc<Paragraph>>,
    ) -> Self {
        Self {
            part,
            kind,
            version,
            fields: fields.into(),
            paras,
            large: Large::default(),
            guess: AtomicUsize::new(0),
            mark: Mutex::default(),
            work: AtomicU64::new(0),
        }
    }

    /// A draft without a title page. An empty list becomes one empty Action paragraph. If two paragraphs share an ID, the later one
    /// keeps its text and gets a new ID. Text is cleaned as pasted text is, except that `\n` is a line
    /// break inside the paragraph. A paragraph cut in two keeps its ID on the first part.
    pub fn new(part: PartId, paras: Vec<Paragraph>) -> Self {
        let mut paras = admit(paras, HashSet::new(), &mut ParaId::random);
        if paras.is_empty() {
            paras.push(Paragraph::empty());
        }
        let paras = paras.into_iter().map(Arc::new).collect();
        Self::of(part, DocumentKind::Draft, 0, Fields::default(), paras)
    }

    /// A plan document without fields. The paragraphs are treated as in [`Document::new`].
    pub fn new_plan(part: PartId, paras: Vec<Paragraph>) -> Self {
        Self {
            kind: DocumentKind::Plan,
            ..Self::new(part, paras)
        }
    }

    /// The same with these fields, such as the title page that a file has.
    pub fn with_fields(self, fields: Fields) -> Self {
        let fields = fields.into();
        Self { fields, ..self }
    }

    /// A document exactly as it was stored. `None` if it is none: without a paragraph, with an ID that
    /// comes twice, with text that no paragraph can hold, or with a version that nobody can have reached.
    pub fn restore(
        part: PartId,
        kind: DocumentKind,
        version: u64,
        fields: Fields,
        paras: Vec<Paragraph>,
    ) -> Option<Self> {
        let document = Self::exactly(part, kind, version, fields, paras);
        document.ok().filter(|_| version < 1 << 60)
    }

    /// A document of just these paragraphs, or the reason why they are none.
    pub(crate) fn exactly(
        part: PartId,
        kind: DocumentKind,
        version: u64,
        fields: Fields,
        paras: Vec<Paragraph>,
    ) -> Result<Self, Refusal> {
        if paras.is_empty() {
            return Err(Refusal::WouldEmpty);
        }
        let mut seen = HashSet::with_capacity(paras.len());
        if !paras.iter().all(|para| seen.insert(para.id)) {
            return Err(Refusal::DuplicateId);
        }
        if !paras.iter().all(|para| is_clean(&para.text)) {
            return Err(Refusal::BadText);
        }
        let paras = paras.into_iter().map(Arc::new).collect();
        Ok(Self::of(part, kind, version, fields, paras))
    }

    pub fn from_snapshot(snapshot: &Snapshot) -> Self {
        Self::of(
            snapshot.part(),
            snapshot.kind(),
            snapshot.version(),
            snapshot.fields().clone(),
            snapshot.paragraphs().to_vec(),
        )
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot::of(self)
    }

    pub fn part(&self) -> PartId {
        self.part
    }

    pub fn kind(&self) -> DocumentKind {
        self.kind
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn fields(&self) -> &Fields {
        self.fields.as_fields()
    }

    /// Every paragraph in order. There is always at least one.
    pub fn paragraphs(&self) -> &[Arc<Paragraph>] {
        debug_assert!(self.is_settled(), "an edit is under way");
        &self.paras
    }

    /// The row a paragraph stands in, counted from 0.
    pub fn row(&self, id: ParaId) -> Result<usize, Refusal> {
        let is_here = |row: &usize| self.paras.get(*row).is_some_and(|para| para.id == id);
        let guess = self.guess.load(Ordering::Relaxed);
        // Outward from there, so that a group which works its way down the script, or back up it,
        // looks at every paragraph only a few times. Rows that do not exist are never the right one.
        let near = |away| [guess.wrapping_add(away), guess.wrapping_sub(away)];
        let row = (0..=self.paras.len()).flat_map(near).find(is_here);
        self.passed(ROW * row.map_or(self.paras.len(), |row| row.abs_diff(guess)));
        let row = row.ok_or(Refusal::UnknownParagraph)?;
        self.guess.store(row, Ordering::Relaxed);
        Ok(row)
    }

    /// Checks that a place exists and gives its row.
    pub fn check(&self, place: Place) -> Result<usize, Refusal> {
        let row = self.row(place.para)?;
        self.find(row, place.at)?;
        Ok(row)
    }

    /// How much was gone through in this document so far, in bytes: text that was passed over on the way to a
    /// place, text that was moved to make room, and [`ROW`] for every row that was looked at. Going through the
    /// same edits again takes about as long as it did here.
    pub fn work(&self) -> u64 {
        self.work.load(Ordering::Relaxed)
    }

    fn is_settled(&self) -> bool {
        self.large.rows.is_none() && self.large.texts.is_empty()
    }

    /// Ends an edit: everything is in plain lists again. Whoever calls [`Document::change`] has to do this before anyone
    /// reads the document.
    pub(crate) fn settle(&mut self) {
        self.fields.settle();
        self.large.passed = 0;
        if self.is_settled() && self.large.changes.is_empty() {
            return;
        }
        self.large.changes.clear();
        if let Some(rows) = self.large.rows.take() {
            self.paras = rows.into_items();
            self.guess = AtomicUsize::new(0);
        }
        if self.large.texts.is_empty() {
            return;
        }
        for para in &mut self.paras {
            // Only a paragraph without a text can be one of these.
            if para.text.is_empty()
                && let Some(text) = self.large.texts.remove(&para.id)
            {
                Arc::make_mut(para).text = text.into_text();
            }
        }
        debug_assert!(self.is_settled(), "each text is that of a paragraph");
    }

    fn passed(&self, bytes: usize) {
        self.work.fetch_add(bytes as u64, Ordering::Relaxed);
    }

    /// The text of a paragraph up to a place in it.
    pub(crate) fn text_before(&self, place: Place) -> Result<&str, Refusal> {
        let row = self.row(place.para)?;
        let before = self.find(row, place.at)?;
        Ok(&self.paras[row].text[..before.bytes])
    }

    /// Applies one command, or refuses it and changes nothing. Returns what changed, and the commands
    /// that take it back exactly.
    pub fn apply(&mut self, command: &Command) -> Result<(Vec<Notice>, Vec<Command>), Refusal> {
        let changed = self.change(command);
        self.settle();
        let (notice, reverse) = changed?;
        Ok((vec![notice], vec![reverse]))
    }

    /// As [`Document::apply`]. Every command gives one notice and is taken back by one command. After the last one of an
    /// edit comes [`Document::settle`].
    pub(crate) fn change(&mut self, command: &Command) -> Result<(Notice, Command), Refusal> {
        if command.part() != self.part {
            return Err(Refusal::UnknownPart);
        }
        // Each of these checks everything first and only then changes the script.
        let changed = match command {
            Command::InsertText { at, text, .. } => self.insert_text(*at, text),
            Command::DeleteText {
                para, start, end, ..
            } => self.delete_text(*para, *start, *end),
            Command::Split {
                at,
                new_id,
                new_kind,
                ..
            } => self.split(*at, *new_id, *new_kind),
            Command::Join { first, second, .. } => self.join(*first, *second),
            Command::ChangeKind { para, kind, .. } => self.change_kind(*para, *kind),
            Command::InsertParas { after, paras, .. } => self.insert_paras(*after, paras),
            Command::DeleteParas { ids, .. } => self.delete_paras(ids),
            Command::MoveParas { ids, after, .. } => self.move_paras(ids, *after),
            Command::SetField { name, change, .. } => self.set_field(name, change),
            // Only a project can take in a part, and this one it has already.
            Command::AddPart { .. } => Err(Refusal::DuplicatePart),
        }?;
        #[cfg(feature = "test-panic")]
        crate::test_panic::count();
        self.version += 1;
        Ok(changed)
    }

    /// Applies every command in order, or none of them. The commands returned take back the whole
    /// group and are to be applied in the order given.
    pub fn apply_all(
        &mut self,
        commands: &[Command],
    ) -> Result<(Vec<Notice>, Vec<Command>), Refusal> {
        let version = self.version;
        let mut notices = Vec::with_capacity(commands.len());
        let mut reverse = Vec::with_capacity(commands.len());
        for command in commands {
            match self.change(command) {
                Ok((notice, back)) => {
                    notices.push(notice);
                    reverse.push(back);
                }
                Err(refusal) => {
                    for command in reverse.iter().rev() {
                        self.change(command)
                            .expect("the reverse of a command that was just applied always fits");
                    }
                    self.settle();
                    self.version = version;
                    return Err(refusal);
                }
            }
        }
        self.settle();
        reverse.reverse();
        Ok((notices, reverse))
    }

    pub(crate) fn set_version(&mut self, version: u64) {
        self.version = version;
    }

    /// The row a paragraph stands in while an edit goes on.
    fn go_to(&mut self, id: ParaId) -> Result<usize, Refusal> {
        if let Some(rows) = &mut self.large.rows {
            let row = rows.row_of(&id);
            self.passed(ROW * BLOCK);
            return row.ok_or(Refusal::UnknownParagraph);
        }
        let guess = self.guess.load(Ordering::Relaxed);
        let row = self.row(id);
        let passed = row
            .as_ref()
            .map_or(self.paras.len(), |row| row.abs_diff(guess));
        self.passes(passed);
        row
    }

    /// An edit has looked at so many rows of the plain list, or moved them.
    fn passes(&mut self, rows: usize) {
        self.large.passed += rows;
        if self.large.passed > PASSES * (self.paras.len() + FEW) && self.large.rows.is_none() {
            self.large.rows = Some(List::new(std::mem::take(&mut self.paras)));
        }
    }

    fn len(&self) -> usize {
        self.large.rows.as_ref().map_or(self.paras.len(), List::len)
    }

    fn para(&self, row: usize) -> &Arc<Paragraph> {
        match &self.large.rows {
            Some(rows) => rows.get(row),
            None => &self.paras[row],
        }
    }

    /// All paragraphs from a row on.
    fn paras_from(&self, row: usize) -> impl Iterator<Item = &Arc<Paragraph>> {
        let listed = self
            .large
            .rows
            .iter()
            .flat_map(move |rows| rows.starting_at(row));
        self.paras
            .get(row..)
            .unwrap_or_default()
            .iter()
            .chain(listed)
    }

    /// Whether one of these is there. No ID may come twice among them.
    fn has_any(&mut self, ids: &mut [ParaId]) -> bool {
        if self.large.rows.is_none() {
            self.passes(self.paras.len());
        }
        if let Some(rows) = &self.large.rows {
            self.passed(ROW * ids.len());
            return ids.iter().any(|id| rows.holds(id));
        }
        self.passed(ROW * self.paras.len());
        ids.sort_unstable();
        let mut paras = self.paras.iter();
        match ids {
            [id] => paras.any(|para| para.id == *id),
            ids => paras.any(|para| ids.binary_search(&para.id).is_ok()),
        }
    }

    /// Puts paragraphs in, so that the first of them stands in this row.
    fn put(&mut self, row: usize, paras: Vec<Arc<Paragraph>>) {
        if self.large.rows.is_none() {
            self.passes(self.paras.len() - row);
        }
        let passed = match &mut self.large.rows {
            Some(rows) => {
                let count = paras.len();
                rows.insert(row, paras);
                BLOCK + count
            }
            None => {
                self.paras.splice(row..row, paras);
                self.paras.len() - row
            }
        };
        self.passed(ROW * passed);
    }

    /// Takes so many out from a row on.
    fn take(&mut self, row: usize, count: usize) -> Vec<Arc<Paragraph>> {
        if self.large.rows.is_none() {
            self.passes(self.paras.len() - row);
        }
        let (passed, gone) = match &mut self.large.rows {
            Some(rows) => (BLOCK + count, rows.remove(row, count)),
            None => (
                self.paras.len() - row,
                self.paras.drain(row..row + count).collect(),
            ),
        };
        self.passed(ROW * passed);
        gone
    }

    /// Someone is about to change the text in a row, or to add so many bytes from another paragraph. If it is long and was
    /// changed very often in this edit, it is taken to pieces.
    fn touch(&mut self, row: usize, more: usize) {
        let (id, length) = (self.para(row).id, self.para(row).text.len() + more);
        if length <= LONG || self.pieces(id).is_some() {
            return;
        }
        let changes = self.large.changes.entry(id).or_default();
        *changes += 1;
        if *changes > CHANGES {
            self.passed(length);
            self.take_to_pieces(row);
        }
    }

    fn take_to_pieces(&mut self, row: usize) {
        let para = self.edit(row);
        let (id, text) = (para.id, std::mem::take(&mut para.text));
        self.large.texts.insert(id, LongText::new(text));
    }

    /// The text of a paragraph if it is in pieces.
    fn pieces(&mut self, id: ParaId) -> Option<&mut LongText> {
        if self.large.texts.is_empty() {
            return None;
        }
        self.large.texts.get_mut(&id)
    }

    /// What comes before a place in the paragraph of a row, while an edit goes on.
    fn find_in(&mut self, row: usize, at: usize) -> Result<Before, Refusal> {
        if self.large.texts.is_empty() {
            return self.find(row, at);
        }
        let id = self.para(row).id;
        let Some(pieces) = self.large.texts.get_mut(&id) else {
            return self.find(row, at);
        };
        let found = pieces.find(at);
        self.passed(PIECE);
        found.ok_or(Refusal::OutOfRange)
    }

    /// What comes before a place in the paragraph of a row.
    fn find(&self, row: usize, at: usize) -> Result<Before, Refusal> {
        let para = self.para(row);
        let mut mark = self.mark.lock().unwrap_or_else(PoisonError::into_inner);
        let near = mark.filter(|(id, _)| *id == para.id);
        let near = near.map_or(Before::default(), |(_, before)| before);
        let found = near.go_to(&para.text, at);
        let to = found.map_or(para.text.len(), |found| found.bytes);
        self.passed(to.min(to.abs_diff(near.bytes)));
        let found = found.ok_or(Refusal::OutOfRange)?;
        *mark = Some((para.id, found));
        Ok(found)
    }

    /// The paragraph in a row, ready to change. If a snapshot still holds it, the snapshot keeps the
    /// old one.
    fn edit(&mut self, row: usize) -> &mut Paragraph {
        self.mark = Mutex::default();
        Arc::make_mut(match &mut self.large.rows {
            Some(rows) => rows.get_mut(row),
            None => &mut self.paras[row],
        })
    }

    fn insert_text(&mut self, at: Place, text: &str) -> Result<(Notice, Command), Refusal> {
        let row = self.go_to(at.para)?;
        let before = self.find_in(row, at.at)?;
        if text.is_empty() {
            return Err(Refusal::Nothing);
        }
        if !is_clean(text) {
            return Err(Refusal::BadText);
        }
        let after = before.and(Before::all_of(text));
        self.touch(row, 0);
        let moved = if let Some(pieces) = self.pieces(at.para) {
            pieces.insert(at.at, text);
            PIECE + text.len()
        } else {
            let para = self.edit(row);
            para.text.insert_str(before.bytes, text);
            let moved = para.text.len() - before.bytes;
            self.mark = Mutex::new(Some((at.para, after)));
            moved
        };
        self.passed(moved);
        Ok((
            Notice::TextInserted {
                para: at.para,
                at: at.at,
                wide_before: before.wide,
                text: text.to_owned(),
            },
            Command::DeleteText {
                part: self.part,
                para: at.para,
                start: at.at,
                end: after.letters,
            },
        ))
    }

    fn delete_text(
        &mut self,
        para: ParaId,
        start: usize,
        end: usize,
    ) -> Result<(Notice, Command), Refusal> {
        let row = self.go_to(para)?;
        let (before, until) = (self.find_in(row, start)?, self.find_in(row, end)?);
        if start > end {
            return Err(Refusal::OutOfRange);
        }
        if start == end {
            return Err(Refusal::Nothing);
        }
        self.touch(row, 0);
        let (text, moved) = if let Some(pieces) = self.pieces(para) {
            (
                pieces.remove(start, end),
                PIECE + until.bytes - before.bytes,
            )
        } else {
            let edited = self.edit(row);
            let moved = edited.text.len() - before.bytes;
            let text: String = edited.text.drain(before.bytes..until.bytes).collect();
            self.mark = Mutex::new(Some((para, before)));
            (text, moved)
        };
        self.passed(moved);
        Ok((
            Notice::TextDeleted {
                para,
                start,
                end,
                wide_before: before.wide,
                wide_inside: until.wide - before.wide,
            },
            Command::InsertText {
                part: self.part,
                at: Place { para, at: start },
                text,
            },
        ))
    }

    fn split(
        &mut self,
        at: Place,
        new_id: ParaId,
        new_kind: ParaKind,
    ) -> Result<(Notice, Command), Refusal> {
        let row = self.go_to(at.para)?;
        let before = self.find_in(row, at.at)?;
        if self.has_any(&mut [new_id]) {
            return Err(Refusal::DuplicateId);
        }
        self.touch(row, 0);
        let mut new = Paragraph {
            id: new_id,
            kind: new_kind,
            text: String::new(),
        };
        let passed = if let Some(pieces) = self.pieces(at.para) {
            let below = pieces.split_off(at.at);
            self.large.texts.insert(new_id, below);
            2 * PIECE
        } else {
            let text = &mut self.edit(row).text;
            let whole = text.len();
            new.text = text.split_off(before.bytes);
            // Or each line that is cut from the front of a long text would go on taking the memory of all of it.
            text.shrink_to_fit();
            whole
        };
        if let Some(changes) = self.large.changes.get(&at.para) {
            self.large.changes.insert(new_id, *changes);
        }
        self.passed(passed);
        self.put(row + 1, vec![Arc::new(new)]);
        Ok((
            Notice::Split {
                para: at.para,
                at: at.at,
                wide_before: before.wide,
                new: new_id,
                kind: new_kind,
            },
            Command::Join {
                part: self.part,
                first: at.para,
                second: new_id,
            },
        ))
    }

    fn join(&mut self, first: ParaId, second: ParaId) -> Result<(Notice, Command), Refusal> {
        let row = self.go_to(first)?;
        if self.go_to(second)? != row + 1 {
            return Err(Refusal::NotNeighbors);
        }
        let gone = self.take(row + 1, 1).remove(0);
        let below = self.large.texts.remove(&second);
        let changes = &mut self.large.changes;
        if let Some(more) = changes.remove(&second) {
            let own = changes.entry(first).or_default();
            *own = more.max(*own);
        }
        self.touch(row, gone.text.len());
        if below.is_some() && self.pieces(first).is_none() {
            self.take_to_pieces(row);
        }
        let (before, length) = if let Some(pieces) = self.pieces(first) {
            let before = pieces.all();
            // It cannot be shared, or it would have a text.
            pieces.append(below.unwrap_or_else(|| LongText::new(gone.text.clone())));
            (before, 2 * PIECE + gone.text.len())
        } else {
            let kept = self.edit(row);
            let before = Before::all_of(&kept.text);
            kept.text.push_str(&gone.text);
            (before, kept.text.len())
        };
        self.passed(length);
        Ok((
            Notice::Joined {
                first,
                at: before.letters,
                wide_before: before.wide,
                second,
            },
            Command::Split {
                part: self.part,
                at: Place {
                    para: first,
                    at: before.letters,
                },
                new_id: second,
                new_kind: gone.kind,
            },
        ))
    }

    fn change_kind(&mut self, para: ParaId, kind: ParaKind) -> Result<(Notice, Command), Refusal> {
        let row = self.go_to(para)?;
        let old = self.para(row).kind;
        if old == kind {
            return Err(Refusal::Nothing);
        }
        self.edit(row).kind = kind;
        Ok((
            Notice::KindChanged { para, kind },
            Command::ChangeKind {
                part: self.part,
                para,
                kind: old,
            },
        ))
    }

    fn insert_paras(
        &mut self,
        after: Option<ParaId>,
        paras: &[Paragraph],
    ) -> Result<(Notice, Command), Refusal> {
        let row = self.row_after(after)?;
        if paras.is_empty() {
            return Err(Refusal::Nothing);
        }
        if !paras.iter().all(|para| is_clean(&para.text)) {
            return Err(Refusal::BadText);
        }
        let ids: Vec<ParaId> = paras.iter().map(|para| para.id).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        let repeated = sorted.windows(2).any(|pair| pair[0] == pair[1]);
        if repeated || self.has_any(&mut sorted) {
            return Err(Refusal::DuplicateId);
        }
        self.put(row, paras.iter().cloned().map(Arc::new).collect());
        self.passed(paras.iter().map(|para| para.text.len()).sum());
        Ok((
            Notice::ParasInserted {
                after,
                paras: paras.to_vec(),
            },
            Command::DeleteParas {
                part: self.part,
                ids,
            },
        ))
    }

    fn delete_paras(&mut self, ids: &[ParaId]) -> Result<(Notice, Command), Refusal> {
        let row = self.first_row(ids)?;
        if ids.len() == self.len() {
            return Err(Refusal::WouldEmpty);
        }
        let after = self.id_above(row);
        // One of them may come back later with other text.
        self.mark = Mutex::default();
        let gone = self.take(row, ids.len());
        let mut paras: Vec<Paragraph> = gone.into_iter().map(Arc::unwrap_or_clone).collect();
        if !self.large.texts.is_empty() {
            for para in &mut paras {
                if let Some(text) = self.large.texts.remove(&para.id) {
                    para.text = text.into_text();
                }
            }
        }
        self.passed(paras.iter().map(|para| para.text.len()).sum());
        Ok((
            Notice::ParasDeleted { ids: ids.to_vec() },
            Command::InsertParas {
                part: self.part,
                after,
                paras,
            },
        ))
    }

    fn move_paras(
        &mut self,
        ids: &[ParaId],
        after: Option<ParaId>,
    ) -> Result<(Notice, Command), Refusal> {
        let start = self.first_row(ids)?;
        let end = start + ids.len();
        let to = self.row_after(after)?;
        let old_after = self.id_above(start);
        if (start..=end).contains(&to) {
            // Already there, or `after` is one of the paragraphs to move.
            return Err(Refusal::Nothing);
        }
        if self.large.rows.is_none() {
            let passed = to.max(end) - to.min(start);
            self.passed(ROW * passed);
            self.passes(passed);
        }
        if let Some(rows) = &mut self.large.rows {
            let moved = rows.remove(start, ids.len());
            rows.insert(if to < start { to } else { to - ids.len() }, moved);
            self.passed(ROW * (2 * BLOCK + ids.len()));
        } else if to < start {
            self.paras[to..end].rotate_right(ids.len());
        } else {
            self.paras[start..to].rotate_left(ids.len());
        }
        Ok((
            Notice::ParasMoved {
                ids: ids.to_vec(),
                after,
            },
            Command::MoveParas {
                part: self.part,
                ids: ids.to_vec(),
                after: old_after,
            },
        ))
    }

    fn set_field(
        &mut self,
        name: &str,
        change: &FieldChange,
    ) -> Result<(Notice, Command), Refusal> {
        let before = self.fields.size();
        let applied = self.fields.set(self.part, name, change)?;
        self.passed(before.max(self.fields.size()));
        Ok(applied)
    }

    /// Where the paragraphs named begin, which must be one unbroken run in order.
    fn first_row(&mut self, ids: &[ParaId]) -> Result<usize, Refusal> {
        let first = ids.first().ok_or(Refusal::Nothing)?;
        let start = self.go_to(*first)?;
        self.passed(ids.len() * ROW);
        let mut paras = self.paras_from(start);
        let mut ids = ids.iter();
        match ids.find(|id| paras.next().is_none_or(|para| para.id != **id)) {
            Some(other) => {
                drop(paras);
                self.go_to(*other)?;
                Err(Refusal::NotTogether)
            }
            None => Ok(start),
        }
    }

    /// The row directly below `after`, or the first row.
    fn row_after(&mut self, after: Option<ParaId>) -> Result<usize, Refusal> {
        after.map_or(Ok(0), |id| Ok(self.go_to(id)? + 1))
    }

    fn id_above(&self, row: usize) -> Option<ParaId> {
        row.checked_sub(1).map(|above| self.para(above).id)
    }
}

impl Clone for Document {
    fn clone(&self) -> Self {
        Self::from_snapshot(&self.snapshot())
    }
}

/// Two documents are equal when they are the same part with the same fields and paragraphs. How they came
/// to be that way, and so the version, does not count.
impl PartialEq for Document {
    fn eq(&self, other: &Self) -> bool {
        (self.part, self.kind) == (other.part, other.kind)
            && self.fields() == other.fields()
            && self.paragraphs() == other.paragraphs()
    }
}

impl Eq for Document {}
