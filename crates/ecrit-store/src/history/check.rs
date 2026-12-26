// SPDX-License-Identifier: GPL-3.0-or-later
//! Looks through a whole history file, a little at a time, for rows that are damaged and for edits and full copies
//! that are missing. SQLite does not notice a changed byte, and its own check looks only at the structure.

use super::Fault;
use super::database::{Database, damaged, damaged_row};
use super::format::{Row, Unreadable};
use super::numbers::Numbers;
use super::rows::{Copy, FileRow, Kept, Meta, Pack, PointRow, Sitting};

/// Looking for the copy of a document that a point lists takes as long as reading about so many bytes.
const LOOK: usize = 2_000;

/// Where the looking through stands. It stays good while edits arrive and are packed.
#[derive(Debug, Default)]
pub struct Check {
    table: usize,
    /// The next row of that table.
    next: u64,
    /// The newest edit when it began. Later ones are left for the next time.
    until: u64,
    /// The edits that were seen, and those that are known to be missing.
    seen: Numbers,
}

impl Database {
    pub fn start_check(&self) -> Check {
        Check {
            until: self.newest(),
            seen: self.lost().clone(),
            ..Check::default()
        }
    }

    /// Looks at about so many bytes, at least one row, and says whether there is more. A megabyte takes a
    /// few milliseconds.
    pub fn check_some(&self, check: &mut Check, most: usize) -> Result<bool, Fault> {
        let mut room = most.max(1);
        while room > 0 {
            let is_done = match check.table {
                0 => self.look_at::<Meta>(check, &mut room, |_, _| Ok(0))?,
                1 => self.look_at::<Sitting>(check, &mut room, |_, _| Ok(0))?,
                2 => self.look_at::<FileRow>(check, &mut room, |_, _| Ok(0))?,
                3 => self.look_at::<Copy>(check, &mut room, |_, copy| {
                    self.look_for_point(copy).map(|()| LOOK)
                })?,
                4 => self.look_at::<PointRow>(check, &mut room, |_, point| {
                    self.look_for_copies(point)
                })?,
                // Rows before packs, because edits go from the first into the second meanwhile.
                5 => self.look_at::<Row>(check, &mut room, |check, row| {
                    check.seen.add(row.id, row.id);
                    Ok(0)
                })?,
                6 => self.look_at::<Pack>(check, &mut room, |check, pack| {
                    check.seen.add(pack.first, pack.last);
                    Ok(0)
                })?,
                _ => return self.look_for_missing(check).map(|()| false),
            };
            if is_done {
                check.table += 1;
                check.next = 0;
            }
        }
        Ok(true)
    }

    fn look_at<T: Kept>(
        &self,
        check: &mut Check,
        room: &mut usize,
        note: impl Fn(&mut Check, &T) -> Result<usize, Fault>,
    ) -> Result<bool, Fault> {
        let (mut is_whole, mut is_done, mut noted) = (true, true, Ok(()));
        self.walk::<T>(check.next, u64::MAX, |key, row| {
            let Some(row) = row else {
                is_whole = false;
                return false;
            };
            let more = note(check, &row).unwrap_or_else(|fault| {
                noted = Err(fault);
                usize::MAX
            });
            check.next = key + 1;
            *room = room.saturating_sub(row.size()).saturating_sub(more);
            is_done = *room > 0;
            is_done
        })?;
        noted?;
        is_whole.then_some(is_done).ok_or_else(damaged_row::<T>)
    }

    /// A copy is only ever made at a point, and says nothing about the others without it.
    pub(super) fn look_for_point(&self, copy: &Copy) -> Result<(), Fault> {
        let is_there = self.has_point(copy.after)?
            || self.takes_over()?.is_some()
            || self.lost_copies().points.holds(copy.after);
        let what = || {
            format!(
                "A full copy is after edit {}, but there is no point.",
                copy.after
            )
        };
        is_there.then_some(()).ok_or_else(|| damaged(&what()))
    }

    /// Everything that a point lists has to be there. Says how much work it was to look for that.
    pub(super) fn look_for_copies(&self, point: &PointRow) -> Result<usize, Fault> {
        let documents = match point.overview() {
            // It is of a later version, and that knows what has to be there.
            Err(Unreadable::Newer(_)) => return Ok(LOOK),
            overview => overview?.documents,
        };
        if self.takes_over()?.is_none() {
            for listed in &documents {
                if !self.has_listed(listed, point)? {
                    let what = format!("A full copy is missing at edit {}.", point.after);
                    return Err(damaged(&what));
                }
            }
        }
        Ok(documents.len() * LOOK)
    }

    fn look_for_missing(&self, check: &Check) -> Result<(), Fault> {
        // Until everything is taken over from an earlier file, much is missing here.
        if self.takes_over()?.is_some() {
            return Ok(());
        }
        let missing = check.seen.missing(self.first()?, check.until);
        if missing.is_empty() {
            return Ok(());
        }
        let (count, runs) = (missing.count(), missing.runs());
        let (first, last) = (runs[0].0, runs[runs.len() - 1].1);
        let what = format!("{count} edits are missing between {first} and {last}.");
        Err(Fault::Damaged(what))
    }
}
