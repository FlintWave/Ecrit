// SPDX-License-Identifier: GPL-3.0-or-later
//! A full copy and the edits that follow it, on the way from the file to the core.

use std::iter::Peekable;
use std::sync::Arc;
use std::vec::IntoIter;

use ecrit_core::{Document, Misfit, Past};

use super::format::{FORMAT, PACK_TIMES, Row, Stored, Unreadable, unpack_copy};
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

/// How much is read back at once. A few bytes from a stranger can unpack to a great deal.
#[derive(Debug, Default)]
pub(super) struct Room {
    /// The bytes that the edits took on the disk, and those that they take now.
    packed: u64,
    taken: u64,
    /// See [`Document::work`](ecrit_core::Document::work).
    work: u64,
}

/// Between a tenth of a second and one and a half on a good computer: text is moved much faster than counted. Full
/// copies are made so often that it is not much more to go through the edits after one.
pub(super) const WORK: u64 = 8_000_000_000;

impl Room {
    /// There is always room for so many bytes, and for more if they came from more on the disk.
    const BYTES: u64 = 32 << 20;

    /// Whether something was left out because of this. That never happens to what Écrit has written, however much
    /// it is: a pack takes at least a [`PACK_TIMES`]th of the edits in it, and a row as much as the edit.
    pub(super) fn is_full(&self) -> bool {
        let most = self.packed.saturating_mul(PACK_TIMES as u64);
        self.taken > most.max(Self::BYTES)
    }

    /// Whether it took so long or so much room by now that only what is needed is worth more of it.
    pub(super) fn is_enough(&self) -> bool {
        self.taken > Self::BYTES || self.work > WORK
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
        let mut room = Room::default();
        let mut reading = self.start(&mut room)?;
        while reading.go_on(&mut room, &|| true)? {}
        Ok(reading.end())
    }

    /// Begins to do what [`Stretch::read`] does. What is read into the same room is to be in memory together.
    pub(super) fn start(mut self, room: &mut Room) -> Result<Reading, Unreadable> {
        let document = unpack_copy(&self.copy.data)?;
        let packs = self.packs.iter().map(|pack| pack.data.len());
        let rows = self.rows.iter().map(Kept::size);
        room.packed += (packs.sum::<usize>() + rows.sum::<usize>()) as u64;
        if Some(document.part().to_string()) != self.copy.draft {
            return Err(Unreadable::Damaged("A full copy is of another draft."));
        }
        // A damaged pack gives all that is left of it, also from beyond the end.
        self.rows.retain(|row| row.id <= self.to);
        self.rows.sort_unstable_by_key(|row| row.id);
        Ok(Reading {
            // An undo may take back a step from before the copy, even if nothing else is known of it. So it
            // is called the first only at the end.
            past: Past::new(document, false),
            draft: self.copy.draft,
            starts: self.copy.starts,
            rows: self.rows.into_iter().peekable(),
            packs: self.packs.into_iter().peekable(),
            pack: vec![].into_iter(),
            there: self.there,
            after: self.copy.after,
            to: self.to,
            next: self.copy.after + 1,
            missing: None,
            bad: None,
        })
    }
}

/// A stretch that somebody is going through. That can be interrupted between any two edits.
#[derive(Debug)]
pub(super) struct Reading {
    past: Past,
    draft: Option<String>,
    starts: bool,
    rows: Peekable<IntoIter<Row>>,
    packs: Peekable<IntoIter<Pack>>,
    /// What is left of the pack that was opened last.
    pack: IntoIter<Row>,
    /// The edits that lie there one by one, whatever draft they are of.
    there: Numbers,
    /// The edits after this one and up to that one are looked at. A pack may hold others too.
    after: u64,
    to: u64,
    next: u64,
    /// The first of the missing edits that may have been of this draft.
    missing: Option<u64>,
    bad: Option<BadEdit>,
}

impl Reading {
    /// Goes through more of it for as long as `goes_on` says so, and says whether there is more.
    pub(super) fn go_on(
        &mut self,
        room: &mut Room,
        goes_on: &dyn Fn() -> bool,
    ) -> Result<bool, Unreadable> {
        while self.bad.is_none() {
            if !goes_on() {
                return Ok(true);
            }
            if let Some(row) = self.pack.next() {
                self.bad = self.take(&row, room)?;
                continue;
            }
            let row_is_next = match (self.rows.peek(), self.packs.peek()) {
                (Some(row), Some(pack)) => row.id < pack.first,
                (Some(_), None) => true,
                (None, Some(_)) => false,
                (None, None) => {
                    self.pass(self.to + 1, self.to);
                    self.bad = self.missing.map(|id| BadEdit { id, misfit: None });
                    break;
                }
            };
            if row_is_next {
                let Some(row) = self.rows.next() else { break };
                self.pass(row.id, row.id);
                self.bad = self.take(&row, room)?;
            } else {
                let Some(pack) = self.packs.next() else { break };
                let Ok(mut edits) = pack.rows() else {
                    continue;
                };
                self.pass(pack.first, pack.last);
                edits.retain(|row| row.draft == self.draft);
                self.pack = edits.into_iter();
            }
        }
        Ok(false)
    }

    /// The script up to where it was read.
    pub(super) fn document(&self) -> &Document {
        self.past.document()
    }

    /// As [`Reading::document`], with the steps that lead there, and the first edit that is bad.
    pub(super) fn end(mut self) -> (Past, Option<BadEdit>) {
        if self.starts {
            self.past.set_first();
        }
        (self.past, self.bad)
    }

    /// Goes on to edits that are there, and takes note of what is missing before them.
    fn pass(&mut self, first: u64, last: u64) {
        if first > self.next {
            let missing = self.there.missing(self.next, first - 1);
            let first_missing = missing.runs().first().map(|run| run.0);
            self.missing = self.missing.or(first_missing);
        }
        self.next = self.next.max(last.saturating_add(1));
    }

    fn take(&mut self, row: &Row, room: &mut Room) -> Result<Option<BadEdit>, Unreadable> {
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
            if row.base != self.past.document().version() {
                bad.id = id;
                return Ok(Some(bad));
            }
            self.missing = None;
        }
        let Ok(stored) = Stored::from_row(row) else {
            return Ok(Some(bad));
        };
        room.taken += row.size() as u64;
        if room.is_full() {
            return Ok(Some(bad));
        }
        let before = self.past.document().work();
        bad.misfit = self.past.add(Arc::unwrap_or_clone(stored.record)).err();
        room.work += self.past.document().work() - before;
        Ok(bad.misfit.map(|_| bad))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use ecrit_core::{
        Command, Origin, ParaId, ParaKind, Paragraph, PartId, Place, RECORD_FORMAT, Record,
        Selection, SessionId, StepId,
    };

    use super::*;

    const DRAFT: PartId = PartId::from_u128(1);
    const LONG: ParaId = ParaId::from_u128(2);
    const SHORT: ParaId = ParaId::from_u128(3);

    /// A paragraph of a thousand letters and an empty one.
    fn script() -> Document {
        let para = |id, text| Paragraph {
            id,
            kind: ParaKind::Action,
            text,
        };
        let paras = vec![para(LONG, "a".repeat(1_000)), para(SHORT, String::new())];
        Document::new(DRAFT, paras)
    }

    /// Two edits, each of which joins the paragraphs and takes them apart again.
    fn stretch() -> Stretch {
        let mut stretch = Stretch::new(Copy::of(&script(), 0, 0, true).unwrap(), 2, 0);
        let session = SessionId::from_u128(4);
        let cursor = Selection::cursor(Place { para: SHORT, at: 0 });
        for n in 0..2 {
            let join = Command::Join {
                part: DRAFT,
                first: LONG,
                second: SHORT,
            };
            let split = Command::Split {
                part: DRAFT,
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
                rest: 0,
                base: 2 * n,
                origin: Origin::Typing,
                now_ms: 0,
                step: Some(StepId { session, number: n }),
                open: DRAFT,
                before: cursor.within(DRAFT),
                after: cursor.within(DRAFT),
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
    fn it_can_be_interrupted_between_any_two_edits() {
        let mut room = Room::default();
        let whole = stretch().read().unwrap();
        assert_eq!((whole.0.document().version(), whole.1), (4, None));
        let mut reading = stretch().start(&mut room).unwrap();
        for version in [0, 2] {
            assert_eq!(reading.document().version(), version);
            assert!(reading.go_on(&mut room, &|| false).unwrap());
            assert_eq!(reading.document().version(), version);
            // Every edit goes through the long paragraph three times, and hardly anything else.
            let work = 1_500 * version;
            assert!((work..=work * 5 / 4).contains(&room.work), "{}", room.work);
            let looked = Cell::new(0);
            let one = || looked.replace(looked.get() + 1) == 0;
            assert!(reading.go_on(&mut room, &one).unwrap());
        }
        assert!(!reading.go_on(&mut room, &|| true).unwrap());
        let (past, bad) = reading.end();
        assert_eq!((past.document(), bad), (whole.0.document(), None));
        assert_eq!(past.document().version(), 4);
        assert_eq!(past.start(), whole.0.start());
    }

    /// What Écrit has written always fits, so there is something wrong with what does not.
    #[test]
    fn more_than_its_bytes_can_hold_is_not_read_back() {
        for (packed, taken, is_full) in [
            (0, Room::BYTES, false),
            (0, Room::BYTES + 1, true),
            (2 << 20, 64 << 20, false),
            (2 << 20, (64 << 20) + 1, true),
        ] {
            let room = Room {
                packed,
                taken,
                work: u64::MAX,
            };
            assert_eq!(room.is_full(), is_full, "{room:?}");
        }
        let edit = stretch().rows[0].size() as u64;
        for (left, last) in [(2 * edit, 4), (2 * edit - 1, 2), (edit - 1, 0)] {
            let mut room = Room {
                taken: Room::BYTES - left,
                ..Room::default()
            };
            let mut reading = stretch().start(&mut room).unwrap();
            room.packed = 0;
            assert!(!reading.go_on(&mut room, &|| true).unwrap());
            let (past, bad) = reading.end();
            assert_eq!(past.document().version(), last);
            let expected = (last < 4).then_some(BadEdit {
                id: last / 2 + 1,
                misfit: None,
            });
            assert_eq!(bad, expected);
        }
    }
}
