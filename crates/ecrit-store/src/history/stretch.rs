// SPDX-License-Identifier: GPL-3.0-or-later
//! A full copy and the edits that follow it, on the way from the file to the core.

use ecrit_core::{Misfit, Past};

use super::format::{FORMAT, Row, Stored, Unreadable, unpack_copy};
use super::numbers::Numbers;
use super::rows::{Copy, Pack};

/// A full copy and the edits of its draft after it, taken out of the file but not looked at yet. Going
/// through them takes longer than fetching them, and can be done on another thread.
#[derive(Debug)]
pub struct Stretch {
    copy: Copy,
    /// Nothing leads to the copy.
    is_first: bool,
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
}

/// An edit that is missing, damaged, or does not fit to the ones before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadEdit {
    pub id: u64,
    pub misfit: Option<Misfit>,
}

impl Stretch {
    pub(super) fn new(copy: Copy, is_first: bool, to: u64, damaged_copies: usize) -> Self {
        Self {
            is_first,
            to: to.max(copy.after),
            next: copy.after + 1,
            copy,
            packs: vec![],
            rows: vec![],
            there: Numbers::default(),
            is_damaged: damaged_copies > 0,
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
        let last = self.next.saturating_add(most.max(1) - 1).min(self.to);
        (self.next <= self.to).then_some((self.next, last))
    }

    /// Says whether there is more to fetch.
    pub(super) fn fetched_up_to(&mut self, last: u64) -> bool {
        self.next = last + 1;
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
    pub fn read(mut self) -> Result<(Past, Option<BadEdit>), Unreadable> {
        let document = unpack_copy(&self.copy.data)?;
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
        if self.is_first {
            past.set_first();
        }
        Ok((past, bad))
    }
}

/// Where the reading of a stretch stands.
struct Reading {
    /// The edits after this one and up to that one are looked at. A pack may hold others too.
    after: u64,
    to: u64,
    next: u64,
    /// The first of the missing edits that may have been of this draft.
    missing: Option<u64>,
}

impl Reading {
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
        bad.misfit = past.add(stored.record).err();
        Ok(bad.misfit.map(|_| bad))
    }
}
