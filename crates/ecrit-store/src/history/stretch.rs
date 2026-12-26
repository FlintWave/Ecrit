// SPDX-License-Identifier: GPL-3.0-or-later
//! A point and the edits that follow it, on the way from the file to the core.

use std::iter::Peekable;
use std::sync::Arc;
use std::vec::IntoIter;

use ecrit_core::{Document, Misfit, PartId, Past, Project};

use super::format::{FORMAT, Overview, PACK_TIMES, Row, Stored, Unreadable};
use super::numbers::HIGHEST;
use super::rows::{Copy, Kept, Pack, PointRow};

/// A point and the edits after it, taken out of the file but not looked at yet. Going through them takes longer than
/// fetching them, and can be done on another thread.
#[derive(Debug)]
pub struct Stretch {
    point: PointRow,
    overview: Overview,
    /// The documents that the point lists: those that were found in the file, and those that somebody had already.
    copies: Vec<Copy>,
    known: Vec<Document>,
    /// The number of the last edit that belongs to it.
    to: u64,
    /// The number of the next edit to fetch.
    next: u64,
    packs: Vec<Pack>,
    /// The edits that lie there one by one.
    rows: Vec<Row>,
    is_damaged: bool,
    has_passed: bool,
    /// So many portions one after another had nothing in them. Each one is twice as wide as the one before,
    /// so that numbers without edits take no time.
    empty: u32,
    /// How many packs and rows there were before the last portion.
    before: usize,
}

/// How much is read back at once. A few bytes from a stranger can unpack to a great deal.
#[derive(Debug, Default)]
pub(super) struct Room {
    /// The bytes that the edits took on the disk, and those that they take now.
    pub packed: u64,
    pub taken: u64,
    /// See [`Document::work`](ecrit_core::Document::work).
    pub work: u64,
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
    /// Only the point, with every document that it lists.
    pub(super) fn new(
        point: PointRow,
        overview: Overview,
        copies: Vec<Copy>,
        known: Vec<Document>,
    ) -> Self {
        Self {
            to: point.after,
            next: point.after + 1,
            point,
            overview,
            copies,
            known,
            packs: vec![],
            rows: vec![],
            is_damaged: false,
            has_passed: false,
            empty: 0,
            before: 0,
        }
    }

    /// With the edits up to one, which are to be fetched. `is_damaged` says that something was passed over on the way
    /// to this point.
    pub(super) fn leading_to(self, to: u64, is_damaged: bool) -> Self {
        Self {
            to: to.max(self.to),
            is_damaged: self.is_damaged || is_damaged,
            ..self
        }
    }

    /// There is a later point on the way, of which not everything can be read.
    pub(super) fn passing_a_point(self) -> Self {
        Self {
            has_passed: true,
            ..self
        }
    }

    /// Whether the edits may lead to something else than what a later point lists. Nobody has compared that.
    pub(super) fn has_passed_a_point(&self) -> bool {
        self.has_passed
    }

    pub(super) fn to(&self) -> u64 {
        self.to
    }

    /// The number of the last edit before its point. What is older leads up to there.
    pub fn start(&self) -> u64 {
        self.point.after
    }

    /// Something damaged was passed over on the way. The project may be whole all the same, by way of an
    /// earlier point, but the file has to be repaired.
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
        let now = self.packs.len() + self.rows.len();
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
        self.rows.push(row);
    }

    /// Takes note that something was damaged, with what could be read of it all the same.
    pub(super) fn add_damaged(&mut self, rest: Vec<Row>) {
        self.is_damaged = true;
        self.rows.extend(rest);
    }

    /// Goes through it. When an edit is bad or missing, the stretch up to the one before it is still good and comes back
    /// too. An edit of several parts is there with all of its records or not at all.
    ///
    /// `Err` means that the point itself cannot be read, or that some of it is of a later format.
    pub fn read(self) -> Result<(Past, Option<BadEdit>), Unreadable> {
        let mut room = Room::default();
        let mut reading = self.begin(&mut room)?;
        while reading.go_on(&mut room, &|| true)? {}
        Ok(reading.end())
    }

    /// Begins to do what [`Stretch::read`] does. What is read into the same room is to be in memory together.
    pub(super) fn begin(mut self, room: &mut Room) -> Result<Reading, Unreadable> {
        let mut documents = self.known;
        for copy in &self.copies {
            documents.push(copy.document()?);
        }
        let packs = self.packs.iter().map(|pack| pack.data.len());
        let rows = self.rows.iter().map(Kept::size);
        room.packed += (packs.sum::<usize>() + rows.sum::<usize>()) as u64;
        let no_project = Unreadable::Damaged("A point is no project.");
        let first = self.overview.with(documents).ok_or(no_project.clone())?;
        room.work += work_of_noting(&first);
        // An undo may take back a step from before the point, even if nothing else is known of it. So it is called the
        // first only at the end.
        let past = Past::of_project(first.clone(), self.point.open, false);
        // A damaged pack gives all that is left of it, also from beyond the end.
        self.rows.retain(|row| row.id <= self.to);
        self.rows.sort_unstable_by_key(|row| row.id);
        Ok(Reading {
            past: past.map_err(|_| no_project)?,
            first,
            open: self.point.open,
            starts: self.point.starts,
            rows: self.rows.into_iter().peekable(),
            packs: self.packs.into_iter().peekable(),
            pack: vec![].into_iter(),
            after: self.point.after,
            to: self.to,
            next: self.point.after + 1,
            bad: None,
        })
    }
}

/// A stretch that somebody is going through. That can be interrupted between any two edits.
#[derive(Debug)]
pub(super) struct Reading {
    past: Past,
    /// The project at the point.
    first: Project,
    /// The draft that was open at the last edit.
    open: PartId,
    starts: bool,
    rows: Peekable<IntoIter<Row>>,
    packs: Peekable<IntoIter<Pack>>,
    /// What is left of the pack that was opened last.
    pack: IntoIter<Row>,
    /// The edits after this one and up to that one are looked at. A pack may hold others too.
    after: u64,
    to: u64,
    /// The number of the next record that has to be there.
    next: u64,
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
                    let is_whole = self.next > self.to && self.past.waiting() == 0;
                    self.bad = (!is_whole).then(|| self.bad(None));
                    break;
                }
            };
            if row_is_next {
                let Some(row) = self.rows.next() else { break };
                self.bad = self.take(&row, room)?;
            } else {
                let Some(pack) = self.packs.next() else { break };
                // If it is damaged, its edits are missing.
                self.pack = pack.rows().unwrap_or_default().into_iter();
            }
        }
        Ok(false)
    }

    /// The project up to where it was read.
    pub(super) fn project(&self) -> &Project {
        self.past.project()
    }

    /// The project at the point.
    pub(super) fn first(&self) -> &Project {
        &self.first
    }

    /// The draft that was open at the last edit, or at the point if there is none.
    pub(super) fn open(&self) -> PartId {
        self.open
    }

    /// As [`Reading::project`], with the steps that lead there, and the first edit that is bad.
    pub(super) fn end(mut self) -> (Past, Option<BadEdit>) {
        if self.starts {
            self.past.set_first();
        }
        self.past.drop_waiting();
        (self.past, self.bad)
    }

    /// The edit that the next record belongs to is not good.
    fn bad(&self, misfit: Option<Misfit>) -> BadEdit {
        let id = self.next - self.past.waiting() as u64;
        BadEdit { id, misfit }
    }

    fn take(&mut self, row: &Row, room: &mut Room) -> Result<Option<BadEdit>, Unreadable> {
        if row.id <= self.after || row.id > self.to {
            return Ok(None);
        }
        if row.format > FORMAT {
            return Err(Unreadable::Newer(row.format));
        }
        let bad = self.bad(None);
        let Ok(stored) = Stored::from_row(row) else {
            return Ok(Some(bad));
        };
        room.taken += row.size() as u64;
        if row.id != self.next || stored.edit().0 != bad.id || room.is_full() {
            return Ok(Some(bad));
        }
        let own = stored.record.part();
        let parts = match stored.parts.is_empty() {
            true => own.as_slice(),
            false => &stored.parts,
        };
        let before = work_in(self.past.project(), parts);
        let open = stored.record.open;
        let added = self.past.add(Arc::unwrap_or_clone(stored.record));
        room.work += work_in(self.past.project(), parts) - before;
        if let Err(misfit) = added {
            return Ok(Some(self.bad(Some(misfit))));
        }
        self.next += 1;
        if self.past.waiting() == 0 {
            self.open = open;
        }
        Ok(None)
    }
}

/// See [`Document::work`](ecrit_core::Document::work).
pub(super) fn work_in(project: &Project, parts: &[PartId]) -> u64 {
    let documents = parts.iter().filter_map(|part| project.document(*part));
    documents.map(Document::work).sum()
}

/// What it takes to note what a whole project is, on the same scale. Very many points of a very long script or of very many
/// documents would take for ever, even if there are no edits between them.
pub(super) fn work_of_noting(project: &Project) -> u64 {
    let documents = project.documents();
    let size: usize = documents
        .map(|own| own.paragraphs().len() * 100 + 1_000)
        .sum();
    size as u64
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use ecrit_core::{
        Command, Origin, ParaId, ParaKind, Paragraph, PartId, Place, RECORD_FORMAT, Record,
        Selection, SessionId, StepId,
    };

    use super::*;
    use crate::history::point::Point;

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

    fn at_start() -> Stretch {
        let point = Point::of(&Project::of(script()), DRAFT, 0, 0, None).unwrap();
        let overview = point.row.overview().unwrap();
        Stretch::new(point.row, overview, point.copies, vec![])
    }

    /// Two edits, each of which joins the paragraphs and takes them apart again.
    fn stretch() -> Stretch {
        let mut stretch = at_start().leading_to(2, false);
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
                parts: vec![],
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
        let mut reading = stretch().begin(&mut room).unwrap();
        // One document of two paragraphs is noted where it begins.
        let begun = room.work;
        assert_eq!(begun, 1_200);
        for version in [0, 2] {
            assert_eq!(
                reading.project().document(DRAFT).unwrap().version(),
                version
            );
            assert!(reading.go_on(&mut room, &|| false).unwrap());
            assert_eq!(
                reading.project().document(DRAFT).unwrap().version(),
                version
            );
            // Every edit goes through the long paragraph three times, and hardly anything else.
            let work = 1_500 * version;
            let took = room.work - begun;
            assert!((work..=work * 5 / 4).contains(&took), "{took}");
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
            let mut reading = stretch().begin(&mut room).unwrap();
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
