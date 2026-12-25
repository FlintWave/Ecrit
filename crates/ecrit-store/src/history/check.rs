// SPDX-License-Identifier: GPL-3.0-or-later
//! Looks through a whole history file, a little at a time, for rows that are damaged and edits that are
//! missing. SQLite does not notice a changed byte, and its own check looks only at the structure.

use super::Fault;
use super::database::{Database, damaged_row};
use super::format::Row;
use super::numbers::Numbers;
use super::rows::{Copy, FileRow, Kept, Meta, Pack, Sitting};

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
    /// The number of the first edit that has to be there.
    first: Option<u64>,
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
                0 => self.look_at::<Meta>(check, &mut room, |_, _| {})?,
                1 => self.look_at::<Sitting>(check, &mut room, |_, _| {})?,
                2 => self.look_at::<FileRow>(check, &mut room, |_, _| {})?,
                3 => self.look_at::<Copy>(check, &mut room, |check, copy| {
                    let first = check.first.unwrap_or(u64::MAX);
                    check.first = Some(first.min(copy.after + 1));
                })?,
                // Rows before packs, because edits go from the first into the second meanwhile.
                4 => self.look_at::<Row>(check, &mut room, |check, row| {
                    check.seen.add(row.id, row.id);
                })?,
                5 => self.look_at::<Pack>(check, &mut room, |check, pack| {
                    check.seen.add(pack.first, pack.last);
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
        note: impl Fn(&mut Check, &T),
    ) -> Result<bool, Fault> {
        let (mut is_whole, mut is_done) = (true, true);
        self.walk::<T>(check.next, u64::MAX, |key, row| {
            let Some(row) = row else {
                is_whole = false;
                return false;
            };
            note(check, &row);
            check.next = key + 1;
            *room = room.saturating_sub(row.size());
            is_done = *room > 0;
            is_done
        })?;
        is_whole.then_some(is_done).ok_or_else(damaged_row::<T>)
    }

    fn look_for_missing(&self, check: &Check) -> Result<(), Fault> {
        // Until everything is taken over from an earlier file, much is missing here.
        if self.takes_over()?.is_some() {
            return Ok(());
        }
        // Without any full copy nobody knows where it began.
        let lowest = check.seen.runs().first().map(|run| run.0);
        let first = check.first.or(lowest).unwrap_or(1);

        let missing = check.seen.missing(first, check.until);
        if missing.is_empty() {
            return Ok(());
        }
        let (count, runs) = (missing.count(), missing.runs());
        let (first, last) = (runs[0].0, runs[runs.len() - 1].1);
        let what = format!("{count} edits are missing between {first} and {last}.");
        Err(Fault::Damaged(what))
    }
}
