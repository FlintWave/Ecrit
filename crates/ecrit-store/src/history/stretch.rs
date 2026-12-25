// SPDX-License-Identifier: GPL-3.0-or-later
//! A full copy and the edits that follow it, on the way from the file to the core.

use std::sync::Arc;

use ecrit_core::{Misfit, Past};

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
    /// For every command, how much of the script it may have to pass over.
    work: u64,
}

impl Room {
    /// There is always room for so many bytes, and for more if they came from more on the disk.
    const BYTES: u64 = 32 << 20;
    const TIMES: u64 = 16;
    const WORK: u64 = 4_000_000_000;

    fn takes(&mut self, row: &Row, commands: usize, length: usize) -> bool {
        self.taken += row.size() as u64;
        let work = (commands as u64).saturating_mul(length as u64);
        self.work = self.work.saturating_add(work);
        let most = Self::BYTES.max(self.packed.saturating_mul(Self::TIMES));
        self.taken <= most && self.work <= Self::WORK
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
        let longest = document.paragraphs().iter().map(|para| para.text.len());
        let longest = longest.max().unwrap_or(0) + document.paragraphs().len();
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
            length: longest,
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
    /// No paragraph, and no way from the first of them to the last, is longer than this.
    length: usize,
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
        self.length += row.edit.len();
        let commands = stored.record.commands.len();
        if !self.room.takes(row, commands, self.length) {
            return Ok(Some(bad));
        }
        bad.misfit = past.add(Arc::unwrap_or_clone(stored.record)).err();
        Ok(bad.misfit.map(|_| bad))
    }
}
