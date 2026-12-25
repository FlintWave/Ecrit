// SPDX-License-Identifier: GPL-3.0-or-later
//! A full copy and the edits that follow it, on the way from the file to the core.

use std::collections::HashMap;
use std::sync::Arc;

use ecrit_core::{Command, Document, Misfit, ParaId, Past, Record};

use super::format::{FORMAT, Row, Stored, Unreadable, unpack_copy};
use super::numbers::{HIGHEST, Numbers};
use super::rows::{Copy, Kept, Pack};

/// A full copy and the edits of its draft after it, taken out of the file but not looked at yet. Going
/// through them takes longer than fetching them, and can be done on another thread.
#[derive(Debug)]
pub struct Stretch {
    copy: Copy,

    /// The number of the last edit that belongs to it.
    to: u64,
    /// The number of the next edit to fetch.
    next: u64,
    packs: Vec<Pack>,
    /// The edits of this draft that lie there one by one.
    rows: Vec<Row>,
    /// The edits that lie there one by one, whatever draft they are of.
    there: Numbers,
    is_damaged: bool,
    /// So many portions one after another had nothing in them. Each one is twice as wide as the one before,
    /// so that numbers without edits take no time.
    empty: u32,
    /// How many packs and rows there were before the last portion.
    before: u64,
}

/// How much is read back at once. A few bytes from a stranger can unpack to a great deal, and every edit of a
/// very long script takes a while. Nothing that Écrit has written comes near this.
#[derive(Debug, Default)]
pub(super) struct Room {
    /// The bytes that the edits took on the disk, and those that they take now.
    packed: u64,
    taken: u64,
    /// How much of the script was passed over on the way to the places of all edits.
    work: u64,
}

impl Room {
    /// There is always room for so many bytes, and for more if they came from more on the disk.
    const BYTES: u64 = 32 << 20;
    const TIMES: u64 = 16;
    /// Some seconds. Ten thousand letters typed at the end of a paragraph that is as long as a novel take less.
    const WORK: u64 = 40_000_000_000;

    /// Whether something was left out because of this.
    pub(super) fn is_full(&self) -> bool {
        let most = Self::BYTES.max(self.packed.saturating_mul(Self::TIMES));
        self.taken > most || self.work > Self::WORK
    }

    fn takes(&mut self, row: &Row, record: &Record, script: &Document) -> bool {
        self.taken += row.size() as u64;
        let most_work = Self::WORK.saturating_sub(self.work);
        let mut way = Way {
            script,
            lengths: HashMap::new(),
            rows: script.paragraphs().len(),
            row: 0,
            work: 0,
        };
        for selected in [record.before, record.after] {
            way.to(selected.anchor.para);
            way.to(selected.cursor.para);
        }
        let mut commands = record.commands.iter();
        // Whatever is left of a very long edit does not have to be counted.
        let _ = commands.all(|command| {
            way.through(command);
            way.work <= most_work
        });
        self.work = self.work.saturating_add(way.work);
        !self.is_full()
    }
}

/// How much of a script the commands of an edit pass over, without applying them, in bytes: the paragraphs
/// themselves, because places are counted from the start, and the rows from one paragraph to the next.
struct Way<'a> {
    script: &'a Document,
    /// The paragraphs that this edit has changed. None of them is longer than this.
    lengths: HashMap<ParaId, usize>,
    rows: usize,
    /// Where it is now.
    row: usize,
    work: u64,
}

impl Way<'_> {
    /// Looking at a row takes as long as counting so many bytes.
    const ROW: usize = 16;

    /// Goes to a paragraph, and says how long it is at most.
    fn to(&mut self, para: ParaId) -> usize {
        let row = self.script.row(para).ok();
        let rows = row.map_or(self.rows, |row| row.abs_diff(self.row));
        self.row = row.unwrap_or(self.row);
        let before = row.map_or(0, |row| self.script.paragraphs()[row].text.len());
        let length = self.lengths.get(&para).copied().unwrap_or(before);
        self.work += ((1 + rows) * Self::ROW + length) as u64;
        length
    }

    fn through(&mut self, command: &Command) {
        match command {
            Command::InsertText { at, text, .. } => {
                let length = self.to(at.para) + text.len();
                self.lengths.insert(at.para, length);
            }
            Command::DeleteText {
                para, start, end, ..
            } => {
                let length = self.to(*para);
                let gone = end.saturating_sub(*start);
                self.lengths.insert(*para, length.saturating_sub(gone));
            }
            Command::Split { at, new_id, .. } => {
                let length = self.to(at.para);
                self.lengths.insert(*new_id, length.saturating_sub(at.at));
                let kept = length.min(at.at.saturating_mul(4));
                self.lengths.insert(at.para, kept);
                self.all_rows(1);
            }
            Command::Join { first, second, .. } => {
                let length = self.to(*first) + self.to(*second);
                self.lengths.insert(*first, length);
                self.all_rows(0);
            }
            Command::ChangeKind { para, .. } => {
                self.to(*para);
            }
            Command::InsertParas { after, paras, .. } => {
                after.map(|para| self.to(para));
                for para in paras {
                    self.lengths.insert(para.id, para.text.len());
                    self.work += para.text.len() as u64;
                }
                self.all_rows(paras.len());
            }
            Command::DeleteParas { ids, .. } | Command::MoveParas { ids, .. } => {
                ids.iter().for_each(|para| {
                    self.to(*para);
                });
                self.all_rows(0);
            }
        }
    }

    /// Every row is looked at or moved, and so many new ones come.
    fn all_rows(&mut self, new: usize) {
        self.rows += new;
        self.work += (self.rows * Self::ROW) as u64;
    }
}

/// An edit that is missing, damaged, or does not fit to the ones before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadEdit {
    pub id: u64,
    pub misfit: Option<Misfit>,
}

impl Stretch {
    pub(super) fn new(copy: Copy, to: u64, damaged_copies: usize) -> Self {
        Self {
            to: to.max(copy.after),
            next: copy.after + 1,
            copy,
            packs: vec![],
            rows: vec![],
            there: Numbers::default(),
            is_damaged: damaged_copies > 0,
            empty: 0,
            before: 0,
        }
    }

    pub(super) fn up_to(self, to: u64) -> Self {
        Self { to, ..self }
    }

    pub(super) fn to(&self) -> u64 {
        self.to
    }

    /// The number of the last edit before its full copy. What is older leads up to there.
    pub fn copy_after(&self) -> u64 {
        self.copy.after
    }

    /// The time of its full copy.
    pub(super) fn copied_ms(&self) -> i64 {
        self.copy.at_ms
    }

    /// Something damaged was passed over on the way. The script may be whole all the same, by way of an
    /// earlier copy, but the file has to be repaired.
    pub fn is_damaged(&self) -> bool {
        self.is_damaged
    }

    /// The range of edits to fetch now.
    pub(super) fn next(&self, most: u64) -> Option<(u64, u64)> {
        let most = most.clamp(1, HIGHEST >> 32) << self.empty.min(32);
        let last = self.next.saturating_add(most - 1).min(self.to);
        (self.next <= self.to).then_some((self.next, last))
    }

    /// Says whether there is more to fetch.
    pub(super) fn fetched_up_to(&mut self, last: u64) -> bool {
        self.next = last + 1;
        let now = self.packs.len() as u64 + self.there.count();
        self.empty = if now == self.before {
            self.empty + 1
        } else {
            0
        };
        self.before = now;
        self.next <= self.to
    }

    pub(super) fn add_pack(&mut self, pack: Pack) {
        self.packs.push(pack);
    }

    pub(super) fn has_pack(&self, first: u64) -> bool {
        self.packs.last().is_some_and(|pack| pack.first == first)
    }

    pub(super) fn add_row(&mut self, row: Row) {
        self.there.add(row.id, row.id);
        if row.draft == self.copy.draft {
            self.rows.push(row);
        }
    }

    /// Takes note that something was damaged, with what could be read of it all the same.
    pub(super) fn add_damaged(&mut self, rest: Vec<Row>) {
        self.is_damaged = true;
        rest.into_iter().for_each(|row| self.add_row(row));
    }

    /// Goes through it. When an edit is bad, the stretch up to the one before it is still good and comes
    /// back too. An edit that is missing is only bad if it was of this draft, which the edits after it
    /// tell. If none come after it, that is not known, and it counts as bad.
    ///
    /// `Err` means that the full copy itself cannot be read, or that some of it is of a later format.
    pub fn read(self) -> Result<(Past, Option<BadEdit>), Unreadable> {
        self.read_into(&mut Room::default())
    }

    /// As [`Stretch::read`], for several stretches that are to be in memory together.
    pub(super) fn read_into(
        mut self,
        room: &mut Room,
    ) -> Result<(Past, Option<BadEdit>), Unreadable> {
        let document = unpack_copy(&self.copy.data)?;
        let packs = self.packs.iter().map(|pack| pack.data.len());
        let rows = self.rows.iter().map(Kept::size);
        room.packed += (packs.sum::<usize>() + rows.sum::<usize>()) as u64;
        if Some(document.draft().to_string()) != self.copy.draft {
            return Err(Unreadable::Damaged("A full copy is of another draft."));
        }
        // An undo may take back a step from before the copy, even if nothing else is known of it. So it
        // is called the first only at the end.
        let mut past = Past::new(document, false);
        // A damaged pack gives all that is left of it, also from beyond the end.
        self.rows.retain(|row| row.id <= self.to);
        self.rows.sort_unstable_by_key(|row| row.id);
        let mut rows = self.rows.into_iter().peekable();
        let mut packs = self.packs.into_iter().peekable();
        let mut reading = Reading {
            after: self.copy.after,
            next: self.copy.after + 1,
            to: self.to,
            missing: None,
            room,
        };
        let mut bad = None;
        while bad.is_none() {
            let row_is_next = match (rows.peek(), packs.peek()) {
                (Some(row), Some(pack)) => row.id < pack.first,
                (Some(_), None) => true,
                (None, Some(_)) => false,
                (None, None) => break,
            };
            if row_is_next {
                let Some(row) = rows.next() else { break };
                reading.pass(&self.there, row.id, row.id);
                bad = reading.take(&mut past, &row)?;
            } else {
                let Some(pack) = packs.next() else { break };
                let Ok(edits) = pack.rows() else {
                    continue;
                };
                reading.pass(&self.there, pack.first, pack.last);
                for row in edits.iter().filter(|row| row.draft == self.copy.draft) {
                    bad = reading.take(&mut past, row)?;
                    if bad.is_some() {
                        break;
                    }
                }
            }
        }
        if bad.is_none() {
            reading.pass(&self.there, self.to + 1, self.to);
            bad = reading.missing.map(|id| BadEdit { id, misfit: None });
        }
        if self.copy.starts {
            past.set_first();
        }
        Ok((past, bad))
    }
}

/// Where the reading of a stretch stands.
struct Reading<'a> {
    /// The edits after this one and up to that one are looked at. A pack may hold others too.
    after: u64,
    to: u64,
    next: u64,
    /// The first of the missing edits that may have been of this draft.
    missing: Option<u64>,
    room: &'a mut Room,
}

impl Reading<'_> {
    /// Goes on to edits that are there, and takes note of what is missing before them.
    fn pass(&mut self, there: &Numbers, first: u64, last: u64) {
        if first > self.next {
            let missing = there.missing(self.next, first - 1);
            let first_missing = missing.runs().first().map(|run| run.0);
            self.missing = self.missing.or(first_missing);
        }
        self.next = self.next.max(last.saturating_add(1));
    }

    fn take(&mut self, past: &mut Past, row: &Row) -> Result<Option<BadEdit>, Unreadable> {
        if row.id <= self.after || row.id > self.to {
            return Ok(None);
        }
        if row.format > FORMAT {
            return Err(Unreadable::Newer(row.format));
        }
        let mut bad = BadEdit {
            id: row.id,
            misfit: None,
        };
        // Every edit makes a new version. If this one goes on where the last one stopped, what is missing
        // between them was of another draft.
        if let Some(id) = self.missing {
            if row.base != past.document().version() {
                bad.id = id;
                return Ok(Some(bad));
            }
            self.missing = None;
        }
        let Ok(stored) = Stored::from_row(row) else {
            return Ok(Some(bad));
        };
        if !self.room.takes(row, &stored.record, past.document()) {
            return Ok(Some(bad));
        }
        bad.misfit = past.add(Arc::unwrap_or_clone(stored.record)).err();
        Ok(bad.misfit.map(|_| bad))
    }
}

#[cfg(test)]
mod tests {
    use ecrit_core::{
        DraftId, Origin, ParaKind, Paragraph, Place, RECORD_FORMAT, Selection, SessionId, StepId,
    };

    use super::*;

    const DRAFT: DraftId = DraftId::from_u128(1);
    const LONG: ParaId = ParaId::from_u128(2);
    const SHORT: ParaId = ParaId::from_u128(3);

    /// A paragraph of a thousand letters and an empty one.
    fn script() -> Document {
        script_of(1_000)
    }

    fn script_of(letters: usize) -> Document {
        let para = |id, text| Paragraph {
            id,
            kind: ParaKind::Action,
            text,
        };
        let paras = vec![para(LONG, "a".repeat(letters)), para(SHORT, String::new())];
        Document::new(DRAFT, paras)
    }

    /// Two edits, each of which joins the paragraphs and takes them apart again.
    fn stretch() -> Stretch {
        let mut stretch = Stretch::new(Copy::of(&script(), 0, 0, true).unwrap(), 2, 0);
        let session = SessionId::from_u128(4);
        let cursor = Selection::cursor(Place { para: SHORT, at: 0 });
        for n in 0..2 {
            let join = Command::Join {
                draft: DRAFT,
                first: LONG,
                second: SHORT,
            };
            let split = Command::Split {
                draft: DRAFT,
                at: Place {
                    para: LONG,
                    at: 1_000,
                },
                new_id: SHORT,
                new_kind: ParaKind::Action,
            };
            let record = Record {
                format: RECORD_FORMAT,
                session,
                seq: n,
                base: 2 * n,
                origin: Origin::Typing,
                now_ms: 0,
                step: Some(StepId { session, number: n }),
                before: cursor,
                after: cursor,
                commands: vec![join, split],
            };
            let stored = Stored {
                id: n + 1,
                at_ms: 0,
                record: Arc::new(record),
            };
            stretch.add_row(stored.to_row().unwrap());
        }
        assert!(!stretch.fetched_up_to(2));
        stretch
    }

    #[test]
    fn edits_that_take_for_ever_are_given_up() {
        let mut room = Room::default();
        let (past, bad) = stretch().read_into(&mut room).unwrap();
        assert_eq!((past.document().version(), bad), (4, None));
        // Every command counts the long paragraph once, and hardly anything else.
        assert!((4_000..5_000).contains(&room.work), "{}", room.work);
        // Half of that is enough for the first edit.
        room.work = Room::WORK - room.work * 3 / 4;
        let (past, bad) = stretch().read_into(&mut room).unwrap();
        assert_eq!(past.document().version(), 2);
        assert_eq!(
            bad,
            Some(BadEdit {
                id: 2,
                misfit: None
            })
        );
    }

    /// The most that is ever read back at once is all that was typed since the last full copy.
    #[test]
    fn a_novel_in_one_paragraph_is_read_back_and_much_more_is_not() {
        let mut letter = stretch().rows.remove(0);
        for (letters, is_too_much) in [(600_000, false), (2_000_000, true)] {
            let script = script_of(letters);
            let place = |at| Place { para: LONG, at };
            let mut record = Record::clone(&Stored::from_row(&letter).unwrap().record);
            record.before = Selection::cursor(place(letters));
            record.after = Selection::cursor(place(letters + 1));
            record.commands = vec![Command::InsertText {
                draft: DRAFT,
                at: place(letters),
                text: "b".to_owned(),
            }];
            letter = Stored {
                id: 1,
                at_ms: 0,
                record: Arc::new(record),
            }
            .to_row()
            .unwrap();
            let edit = Stored::from_row(&letter).unwrap().record;
            let mut room = Room::default();
            for _ in 0..10_000 {
                room.takes(&letter, &edit, &script);
            }
            assert_eq!(room.is_full(), is_too_much, "{letters}: {}", room.work);
        }
    }

    /// Text that an edit has only just put together is as long as any other.
    #[test]
    fn what_an_edit_makes_longer_counts_from_then_on() {
        let script = script();
        let mut way = Way {
            script: &script,
            lengths: HashMap::new(),
            rows: 2,
            row: 0,
            work: 0,
        };
        let at = |para, at| Place { para, at };
        let new = ParaId::from_u128(9);
        for (command, para, length) in [
            (
                Command::InsertText {
                    draft: DRAFT,
                    at: at(SHORT, 0),
                    text: "b".repeat(500),
                },
                SHORT,
                500,
            ),
            (
                Command::Join {
                    draft: DRAFT,
                    first: LONG,
                    second: SHORT,
                },
                LONG,
                1_500,
            ),
            (
                Command::Split {
                    draft: DRAFT,
                    at: at(LONG, 10),
                    new_id: new,
                    new_kind: ParaKind::Action,
                },
                new,
                1_490,
            ),
            (
                Command::DeleteText {
                    draft: DRAFT,
                    para: new,
                    start: 90,
                    end: 190,
                },
                new,
                1_390,
            ),
        ] {
            way.through(&command);
            assert_eq!(way.to(para), length, "{command:?}");
        }
        // Four times what the commands and four times what this test went to.
        assert!(way.work > 9_000, "{}", way.work);
    }
}
