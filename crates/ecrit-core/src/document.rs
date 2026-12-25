// SPDX-License-Identifier: GPL-3.0-or-later
//! The live script: an ordered list of paragraphs that only commands can change.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::command::{Command, Refusal};
use crate::ids::{DraftId, ParaId};
use crate::notice::Notice;
use crate::paragraph::{ParaKind, Paragraph, Place, admit};
use crate::snapshot::Snapshot;
use crate::text::{Before, is_clean};

/// One draft of the script. It always has at least one paragraph, no two share an ID, and the text
/// holds no character that the page would show as something else.
#[derive(Debug)]
pub struct Document {
    draft: DraftId,
    /// Goes up by one with every command applied.
    version: u64,
    paras: Vec<Arc<Paragraph>>,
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

impl Document {
    fn of(draft: DraftId, version: u64, paras: Vec<Arc<Paragraph>>) -> Self {
        Self {
            draft,
            version,
            paras,
            guess: AtomicUsize::new(0),
            mark: Mutex::default(),
            work: AtomicU64::new(0),
        }
    }

    /// An empty list becomes one empty Action paragraph. If two paragraphs share an ID, the later one
    /// keeps its text and gets a new ID. Text is cleaned as pasted text is, except that `\n` is a line
    /// break inside the paragraph. A paragraph cut in two keeps its ID on the first part.
    pub fn new(draft: DraftId, paras: Vec<Paragraph>) -> Self {
        let mut paras = admit(paras, HashSet::new(), &mut ParaId::random);
        if paras.is_empty() {
            paras.push(Paragraph::empty());
        }
        Self::of(draft, 0, paras.into_iter().map(Arc::new).collect())
    }

    /// A document exactly as it was stored. `None` if it is none: without a paragraph, with an ID that
    /// comes twice, with text that no paragraph can hold, or with a version that nobody can have reached.
    pub fn restore(draft: DraftId, version: u64, paras: Vec<Paragraph>) -> Option<Self> {
        let mut seen = HashSet::with_capacity(paras.len());
        let is_sound = !paras.is_empty()
            && version < 1 << 60
            && paras
                .iter()
                .all(|para| seen.insert(para.id) && is_clean(&para.text));
        is_sound.then(|| Self::of(draft, version, paras.into_iter().map(Arc::new).collect()))
    }

    pub fn from_snapshot(snapshot: &Snapshot) -> Self {
        let paras = snapshot.paragraphs().to_vec();
        Self::of(snapshot.draft(), snapshot.version(), paras)
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot::new(self.draft, self.version, &self.paras)
    }

    pub fn draft(&self) -> DraftId {
        self.draft
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    /// Every paragraph in order. There is always at least one.
    pub fn paragraphs(&self) -> &[Arc<Paragraph>] {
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
        if command.draft() != self.draft {
            return Err(Refusal::UnknownDraft);
        }
        // Each of these checks everything first and only then changes the script.
        let (notice, reverse) = match command {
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
        }?;
        #[cfg(feature = "test-panic")]
        crate::test_panic::count();
        self.version += 1;
        Ok((vec![notice], vec![reverse]))
    }

    /// Applies every command in order, or none of them. The commands returned take back the whole
    /// group and are to be applied in the order given.
    pub fn apply_all(
        &mut self,
        commands: &[Command],
    ) -> Result<(Vec<Notice>, Vec<Command>), Refusal> {
        let mut notices = Vec::with_capacity(commands.len());
        let reverse = self.apply_each(commands, |_, told| {
            notices.extend(told);
            Ok::<_, Refusal>(())
        })?;
        Ok((notices, reverse))
    }

    /// Applies every command in order and says after each what has changed. When that is answered with an
    /// error, or a command is refused, none of them stays applied.
    pub(crate) fn apply_each<E: From<Refusal>>(
        &mut self,
        commands: &[Command],
        mut tell: impl FnMut(&Self, Vec<Notice>) -> Result<(), E>,
    ) -> Result<Vec<Command>, E> {
        let version = self.version;
        let mut reverse = Vec::with_capacity(commands.len());
        for command in commands {
            let applied = self.apply(command).map_err(E::from);
            let told = applied.and_then(|(notices, back)| {
                reverse.extend(back.into_iter().rev());
                tell(self, notices)
            });
            if let Err(error) = told {
                reverse.reverse();
                self.roll_back(&reverse, version);
                return Err(error);
            }
        }
        reverse.reverse();
        Ok(reverse)
    }

    /// Takes back commands that were just applied, as if they had never been.
    pub(crate) fn roll_back(&mut self, reverse: &[Command], version: u64) {
        for command in reverse {
            self.apply(command)
                .expect("the reverse of a command that was just applied always fits");
        }
        self.version = version;
    }

    /// What comes before a place in the paragraph of a row.
    fn find(&self, row: usize, at: usize) -> Result<Before, Refusal> {
        let para = &self.paras[row];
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
        Arc::make_mut(&mut self.paras[row])
    }

    fn insert_text(&mut self, at: Place, text: &str) -> Result<(Notice, Command), Refusal> {
        let row = self.row(at.para)?;
        let before = self.find(row, at.at)?;
        if text.is_empty() {
            return Err(Refusal::Nothing);
        }
        if !is_clean(text) {
            return Err(Refusal::BadText);
        }
        let para = self.edit(row);
        para.text.insert_str(before.bytes, text);
        let moved = para.text.len() - before.bytes;
        self.passed(moved);
        let after = before.and(Before::all_of(text));
        self.mark = Mutex::new(Some((at.para, after)));
        Ok((
            Notice::TextInserted {
                para: at.para,
                at: at.at,
                wide_before: before.wide,
                text: text.to_owned(),
            },
            Command::DeleteText {
                draft: self.draft,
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
        let row = self.row(para)?;
        let (before, until) = (self.find(row, start)?, self.find(row, end)?);
        if start > end {
            return Err(Refusal::OutOfRange);
        }
        if start == end {
            return Err(Refusal::Nothing);
        }
        let edited = self.edit(row);
        let moved = edited.text.len() - before.bytes;
        let text: String = edited.text.drain(before.bytes..until.bytes).collect();
        self.passed(moved);
        self.mark = Mutex::new(Some((para, before)));
        Ok((
            Notice::TextDeleted {
                para,
                start,
                end,
                wide_before: before.wide,
                wide_inside: until.wide - before.wide,
            },
            Command::InsertText {
                draft: self.draft,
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
        let row = self.row(at.para)?;
        let before = self.find(row, at.at)?;
        if self.row(new_id).is_ok() {
            return Err(Refusal::DuplicateId);
        }
        let new = Paragraph {
            id: new_id,
            kind: new_kind,
            text: self.edit(row).text.split_off(before.bytes),
        };
        self.passed(new.text.len());
        self.paras.insert(row + 1, Arc::new(new.clone()));
        Ok((
            Notice::Split {
                para: at.para,
                at: at.at,
                wide_before: before.wide,
                new,
            },
            Command::Join {
                draft: self.draft,
                first: at.para,
                second: new_id,
            },
        ))
    }

    fn join(&mut self, first: ParaId, second: ParaId) -> Result<(Notice, Command), Refusal> {
        let row = self.row(first)?;
        if self.row(second)? != row + 1 {
            return Err(Refusal::NotNeighbors);
        }
        let gone = self.paras.remove(row + 1);
        let kept = self.edit(row);
        let before = Before::all_of(&kept.text);
        kept.text.push_str(&gone.text);
        let length = kept.text.len();
        self.passed(length);
        Ok((
            Notice::Joined {
                first,
                at: before.letters,
                wide_before: before.wide,
                second,
            },
            Command::Split {
                draft: self.draft,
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
        let row = self.row(para)?;
        let old = self.paras[row].kind;
        if old == kind {
            return Err(Refusal::Nothing);
        }
        self.edit(row).kind = kind;
        Ok((
            Notice::KindChanged { para, kind },
            Command::ChangeKind {
                draft: self.draft,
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
        let mut present = self.paras.iter();
        if repeated || present.any(|para| sorted.binary_search(&para.id).is_ok()) {
            return Err(Refusal::DuplicateId);
        }
        let new = paras.iter().cloned().map(Arc::new);
        self.paras.splice(row..row, new);
        let text = paras.iter().map(|para| para.text.len());
        self.passed(self.paras.len() * ROW + text.sum::<usize>());
        Ok((
            Notice::ParasInserted {
                after,
                paras: paras.to_vec(),
            },
            Command::DeleteParas {
                draft: self.draft,
                ids,
            },
        ))
    }

    fn delete_paras(&mut self, ids: &[ParaId]) -> Result<(Notice, Command), Refusal> {
        let row = self.first_row(ids)?;
        if ids.len() == self.paras.len() {
            return Err(Refusal::WouldEmpty);
        }
        let after = self.id_above(row);
        // One of them may come back later with other text.
        self.mark = Mutex::default();
        let gone = self.paras.drain(row..row + ids.len());
        let paras = gone.map(Arc::unwrap_or_clone).collect();
        Ok((
            Notice::ParasDeleted { ids: ids.to_vec() },
            Command::InsertParas {
                draft: self.draft,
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
        if to < start {
            self.paras[to..end].rotate_right(ids.len());
        } else if to > end {
            self.paras[start..to].rotate_left(ids.len());
        } else {
            // Already there, or `after` is one of the paragraphs to move.
            return Err(Refusal::Nothing);
        }
        Ok((
            Notice::ParasMoved {
                ids: ids.to_vec(),
                after,
            },
            Command::MoveParas {
                draft: self.draft,
                ids: ids.to_vec(),
                after: old_after,
            },
        ))
    }

    /// Where the paragraphs named begin, which must be one unbroken run in order.
    fn first_row(&self, ids: &[ParaId]) -> Result<usize, Refusal> {
        let first = ids.first().ok_or(Refusal::Nothing)?;
        let start = self.row(*first)?;
        self.passed(ids.len() * ROW);
        for (n, id) in ids.iter().enumerate() {
            if self.paras.get(start + n).is_none_or(|para| para.id != *id) {
                self.row(*id)?;
                return Err(Refusal::NotTogether);
            }
        }
        Ok(start)
    }

    /// The row directly below `after`, or the first row.
    fn row_after(&self, after: Option<ParaId>) -> Result<usize, Refusal> {
        after.map_or(Ok(0), |id| Ok(self.row(id)? + 1))
    }

    fn id_above(&self, row: usize) -> Option<ParaId> {
        row.checked_sub(1).map(|above| self.paras[above].id)
    }
}

impl Clone for Document {
    fn clone(&self) -> Self {
        Self::from_snapshot(&self.snapshot())
    }
}

/// Two documents are equal when they are the same draft with the same paragraphs. How they came to be
/// that way, and so the version, does not count.
impl PartialEq for Document {
    fn eq(&self, other: &Self) -> bool {
        self.draft == other.draft && self.paras == other.paras
    }
}

impl Eq for Document {}
