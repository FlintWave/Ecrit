// SPDX-License-Identifier: GPL-3.0-or-later
//! Points: the places in the history where the whole project is known. How they are written, and how the last one is
//! found of which everything can be read.

use std::collections::BTreeMap;

use ecrit_core::{Document, PartId, Project};

use super::Fault;
use super::database::{Database, damaged_row, forgive_damage};
use super::findings::LostCopies;
use super::folder::Reach;
use super::format::{Listed, Overview, Unreadable, pack_copy, pack_point, unpack_copy};
use super::numbers::{HIGHEST, Numbers};
use super::rows::{Copy, Kept, PointRow, number_out, number_to_find};
use super::stretch::Stretch;

/// The version of every part of a project, with that of the project itself.
pub type Versions = BTreeMap<PartId, u64>;

/// So many points are tried one after another, and so many documents are looked for in all of them but the first. Behind
/// that much damage everything is gone through, which finds as much and takes no longer.
pub(super) const POINTS: usize = 100;
const LOOKS: usize = 100_000;

/// The whole project after an edit, ready to be written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Point {
    pub row: PointRow,
    /// The documents that have changed since their last copy, or all of them if the history begins anew.
    pub copies: Vec<Copy>,
}

impl Point {
    /// The project as it is after an edit, with the draft that is open. `known` are the versions that the point before
    /// lists and of which there are copies. Without it the history begins anew here, and every document gets one.
    ///
    /// Packing takes some milliseconds for a long script, and can be done on any thread.
    pub fn of(
        project: &Project,
        open: PartId,
        after: u64,
        at_ms: i64,
        known: Option<&Versions>,
    ) -> Result<Self, Fault> {
        let is_known = |own: &&Document| {
            known.is_some_and(|known| known.get(&own.part()) == Some(&own.version()))
        };
        let changed = project.documents().filter(|own| !is_known(own));
        let copies = changed.map(|own| Copy::of(own, after, at_ms));
        Ok(Self {
            copies: copies.collect::<Result<_, _>>()?,
            row: PointRow {
                after,
                at_ms,
                open,
                starts: known.is_none(),
                data: pack_point(&Overview::of(project))?,
            },
        })
    }
}

impl Copy {
    /// A full copy of a document after an edit.
    pub fn of(document: &Document, after: u64, at_ms: i64) -> Result<Self, Fault> {
        Ok(Self {
            part: document.part(),
            after,
            version: document.version(),
            at_ms,
            data: pack_copy(document)?,
        })
    }

    /// The document in it, which has to be the one that the columns name.
    pub fn document(&self) -> Result<Document, Unreadable> {
        let document = unpack_copy(&self.data)?;
        let is_it = (document.part(), document.version()) == (self.part, self.version);
        let other = Unreadable::Damaged("A full copy is of something else.");
        is_it.then_some(document).ok_or(other)
    }
}

/// The copy of a document that a point lists.
enum Has {
    Copy(Copy),
    /// There is none. `is_news` says that nobody has been told of that yet.
    Nothing {
        is_news: bool,
    },
}

impl Database {
    /// Writes down where the whole project is known. It takes the place of a point after the same edit.
    pub fn put(&mut self, point: &Point) -> Result<(), Fault> {
        if self.is_alone() {
            return self.at_once(|database| database.put(point));
        }
        let after = number_out(point.row.after)?;
        self.run("DELETE FROM points WHERE after_id = ?1", [after])?;
        if point.row.starts {
            // It has a copy of everything. Any other one there is of what was before.
            self.run("DELETE FROM copies WHERE after_id = ?1", [after])?;
        }
        for copy in &point.copies {
            let query = "DELETE FROM copies WHERE part = ?1 AND after_id = ?2";
            self.run(query, (copy.part.to_string(), after))?;
            self.insert(copy)?;
        }
        self.insert_point(&point.row)?;
        self.go_on_after(Reach {
            edit: point.row.after,
            file: 0,
        });
        Ok(())
    }

    /// Whether there is a point after an edit, damaged or not.
    pub fn has_point(&self, after: u64) -> Result<bool, Fault> {
        let query = "SELECT EXISTS(SELECT 1 FROM points WHERE after_id = ?1)";
        self.asks(query, [number_to_find(after)])
    }

    /// Whether there is a full copy of a document that was made after an edit, damaged or not.
    pub(super) fn has_copy(&self, part: &str, after: u64) -> Result<bool, Fault> {
        let query = "SELECT EXISTS(SELECT 1 FROM copies WHERE part = ?1 AND after_id = ?2)";
        self.asks(query, (part, number_to_find(after)))
    }

    /// The edits after which there is a point, and whether the history begins anew there.
    pub fn points(&self) -> Result<Vec<(u64, bool)>, Fault> {
        let mut query = self.prepare("SELECT after_id, starts FROM points ORDER BY after_id")?;
        let points = query.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get(1)?)))?;
        points
            .map(|point| {
                let (after, starts) = point?;
                let after = u64::try_from(after).map_err(|_| damaged_row::<PointRow>())?;
                Ok((after, starts))
            })
            .collect()
    }

    /// Goes through the points from one on, for as long as `goes_on` says so, and writes down where a copy is missing
    /// that is listed there, and copies whose point is missing. Nobody can say more of a row that has vanished without
    /// a sign. Returns what is new, and the point to go on with.
    pub(super) fn note_missing_copies(
        &mut self,
        from: u64,
        goes_on: &dyn Fn() -> bool,
    ) -> Result<(LostCopies, Option<u64>), Fault> {
        let (mut new, mut next) = (LostCopies::default(), Some(from));
        if from == 0 {
            let mut copied = Numbers::default();
            for (_, after) in self.keys::<Copy>("after_id")?.0 {
                if !copied.holds(after) && !self.has_point(after)? {
                    new.points.add(after, after);
                }
                copied.add(after, after);
            }
        }
        while let Some(after) = next {
            if !goes_on() {
                break;
            }
            next = None;
            let mut point = None;
            self.walk::<PointRow>(after, u64::MAX, |key, row| {
                (next, point) = (key.checked_add(1), row);
                false
            })?;
            let Some(point) = point else { continue };
            // What a later version has written there is for that one to judge.
            let Ok(overview) = point.overview() else {
                continue;
            };
            for listed in overview.documents {
                if !self.has_listed(&listed, &point)? {
                    new.add_copy(Some(listed.part), point.after);
                }
            }
        }
        let new = new.without(self.lost_copies());
        self.add_lost_copies(&new)?;
        Ok((new, next))
    }

    /// Takes the place of a point after the same edit, where the project is the same. The copies stay.
    pub(super) fn put_row(&mut self, row: &PointRow) -> Result<(), Fault> {
        if self.is_alone() {
            return self.at_once(|database| database.put_row(row));
        }
        let after = number_out(row.after)?;
        self.run("DELETE FROM points WHERE after_id = ?1", [after])?;
        self.insert_point(row)
    }

    /// The ID of the project, by what the file says of itself or else by a point in it. `None` if nobody knows.
    pub(super) fn known_project(&self) -> Option<String> {
        let said = self.project().ok().filter(|project| !project.is_empty());
        said.or_else(|| {
            let mut next = HIGHEST;
            for _ in 0..POINTS {
                let (after, row) = self.point_until(next).ok()??;
                if let Some(Ok(overview)) = row.map(|row| row.overview()) {
                    return Some(overview.part.to_string());
                }
                next = after.checked_sub(1)?;
            }
            None
        })
    }

    /// The last point up to an edit, and the version of every document that it lists and that has a copy. Those need no
    /// new one. If it cannot be read, nothing is known.
    pub(super) fn last_point(&self, to: u64) -> Result<Option<(PointRow, Versions)>, Fault> {
        let Some((_, Some(row))) = self.point_until(to)? else {
            return Ok(None);
        };
        let Ok(overview) = row.overview() else {
            return Ok(None);
        };
        let mut known = Versions::new();
        for listed in overview.documents {
            let copied = self.last_copied(listed.part, row.after)?;
            if let Some(last) = copied
                && self.is_listed(&listed, row.after, last)?
            {
                known.insert(listed.part, listed.version);
            }
        }
        Ok(Some((row, known)))
    }

    /// The version in the last full copy of a document up to an edit, and after which edit that was made, by what it
    /// says of itself.
    fn last_copied(&self, part: PartId, to: u64) -> Result<Option<(u64, u64)>, Fault> {
        let mut query = self.prepare(
            "SELECT version, after_id FROM copies WHERE part = ?1 AND after_id <= ?2
             ORDER BY after_id DESC LIMIT 1",
        )?;
        let mut found = query.query((part.to_string(), number_to_find(to)))?;
        let Some(row) = found.next()? else {
            return Ok(None);
        };
        // What makes no sense is no version of anything, and is found when the copy is read.
        let number = |column| {
            let number = row.get::<_, i64>(column)?;
            Ok::<_, Fault>(u64::try_from(number).unwrap_or(u64::MAX))
        };
        Ok(Some((number(0)?, number(1)?.min(to))))
    }

    /// The number of the last point up to an edit, and all of it unless it is damaged.
    pub(super) fn point_until(&self, to: u64) -> Result<Option<(u64, Option<PointRow>)>, Fault> {
        let (columns, key) = (PointRow::COLUMNS, PointRow::KEY);
        let query = format!(
            "SELECT {columns}, {key} FROM points WHERE {key} <= ?1 ORDER BY {key} DESC LIMIT 1"
        );
        let to = number_to_find(to);
        let mut query = self.prepare(&query)?;
        let last = query.column_count() - 1;
        let mut found = query.query([to])?;
        let Some(row) = found.next()? else {
            return Ok(None);
        };
        // Damaged pages can lead to any row. Then there would be no end to going down.
        let after = row.get::<_, i64>(last)?;
        let after = u64::try_from(after).ok().filter(|_| after <= to);
        let after = after.ok_or_else(damaged_row::<PointRow>)?;
        Ok(Some((after, PointRow::read(row)?)))
    }

    /// What leads to the project after an edit: the last point up to there of which everything can be read, and room
    /// for the edits since, which [`Database::fetch`] brings. `None` if there is no point, because all of that was
    /// erased or nothing was ever written, or none that is not known to be lost. If something else is wrong with all
    /// of them, that is damage.
    ///
    /// Documents that `known` has at the version that is needed are taken from there.
    pub fn stretch(&self, to: u64, known: Option<&Project>) -> Result<Option<Stretch>, Fault> {
        let (mut next, mut is_damaged) = (Some(to), false);
        let mut looks = LOOKS;
        for passed in 0..POINTS {
            let Some(until) = next else { break };
            let Some((after, row)) = self.point_until(until)? else {
                break;
            };
            // It has to say at least two bytes about each of them.
            let looks = if passed == 0 {
                &mut { usize::MAX }
            } else {
                &mut looks
            };
            match row.map(|row| self.whole(row, known, looks)) {
                Some(whole) => match whole? {
                    Ok(stretch) => {
                        let stretch = stretch.leading_to(to, is_damaged);
                        // One that is known to be gone may have said something else too.
                        let points = &self.lost_copies().points;
                        let passes = passed > 0 || points.holds_any(after + 1, to);
                        return Ok(Some(match passes {
                            false => stretch,
                            true => stretch.passing_a_point(),
                        }));
                    }
                    Err(is_news) => is_damaged |= is_news,
                },
                None => is_damaged = true,
            }
            next = after.checked_sub(1);
        }
        match is_damaged {
            true => Err(damaged_row::<PointRow>()),
            false => Ok(None),
        }
    }

    /// The project at a point and nothing else. `None` if there is no point, or if something is missing there.
    pub(super) fn stretch_at(&self, after: u64) -> Result<Option<Stretch>, Fault> {
        let Some((_, Some(row))) = self.point_until(after)?.filter(|(own, _)| *own == after) else {
            return Ok(None);
        };
        Ok(self.whole(row, None, &mut { usize::MAX })?.ok())
    }

    /// Whether a point can be read with all of its documents, when those that `known` has at the version that is needed are
    /// taken from there.
    pub(super) fn is_whole_at(&self, after: u64, known: &Project) -> Result<bool, Fault> {
        let point = self.point_until(after)?.filter(|(own, _)| *own == after);
        let Some((_, Some(row))) = point else {
            return Ok(false);
        };
        let Ok(overview) = row.overview() else {
            return Ok(false);
        };
        for listed in &overview.documents {
            let own = known.document(listed.part);
            let is_known = own.is_some_and(|own| own.version() == listed.version);
            if !is_known && !matches!(self.copy_of(listed, after)?, Has::Copy(_)) {
                return Ok(false);
            }
        }
        Ok(overview.has_draft(row.open))
    }

    /// A point with all of its documents. If something is missing there, `Err` says whether that is news.
    fn whole(
        &self,
        row: PointRow,
        known: Option<&Project>,
        looks: &mut usize,
    ) -> Result<Result<Stretch, bool>, Fault> {
        let overview = match row.overview() {
            Err(Unreadable::Damaged(_)) => return Ok(Err(true)),
            overview => overview?,
        };
        if !overview.has_draft(row.open) {
            return Ok(Err(true));
        }
        let (mut copies, mut same) = (vec![], vec![]);
        for listed in &overview.documents {
            let own = known.and_then(|known| known.document(listed.part));
            if let Some(own) = own.filter(|own| own.version() == listed.version) {
                same.push(own.clone());
                continue;
            }
            *looks = looks.saturating_sub(1);
            if *looks == 0 {
                return Ok(Err(true));
            }
            match self.copy_of(listed, row.after)? {
                Has::Copy(copy) => copies.push(copy),
                Has::Nothing { is_news } => return Ok(Err(is_news)),
            }
        }
        Ok(Ok(Stretch::new(row, overview, copies, same)))
    }

    /// The copy of a document that the point after an edit lists. The document has not changed after its last copy up to
    /// there, so it is that one or none.
    fn copy_of(&self, listed: &Listed, after: u64) -> Result<Has, Fault> {
        let query = format!(
            "SELECT {} FROM copies WHERE part = ?1 AND after_id <= ?2 ORDER BY after_id DESC LIMIT 1",
            Copy::COLUMNS
        );
        let found = (|| {
            let mut query = self.prepare(&query)?;
            let mut found = query.query((listed.part.to_string(), number_to_find(after)))?;
            let found = found.next()?.map(Copy::read).transpose()?;
            Ok(found)
        })();
        let last = match found {
            Err(fault) => {
                forgive_damage(Err(fault))?;
                return Ok(Has::Nothing { is_news: true });
            }
            Ok(None) => None,
            // The index may be damaged and lead to another one.
            Ok(Some(copy)) => match copy.filter(|copy| copy.part == listed.part) {
                Some(copy) if self.is_listed(listed, after, (copy.version, copy.after))? => {
                    return Ok(Has::Copy(copy));
                }
                Some(copy) => Some(copy.after),
                None => return Ok(Has::Nothing { is_news: true }),
            },
        };
        let is_news = !self.is_copy_lost(listed.part, last, after);
        Ok(Has::Nothing { is_news })
    }

    /// Whether a copy of a document that has to have been there after the last one that is known, and not after the edit
    /// `to`, was found missing before.
    fn is_copy_lost(&self, part: PartId, last: Option<u64>, to: u64) -> bool {
        let next = last.map_or(0, |last| last.saturating_add(1));
        self.lost_copies().may_hold(part, next, to)
    }

    /// Whether the last copy of a document, with this version and made after this edit, is what a point lists. An older
    /// one can have the same version and say something else, if the history has begun anew since. That is known from the
    /// points, or from a later copy that was found missing: none is made of a document that has not changed.
    fn is_listed(
        &self,
        listed: &Listed,
        after: u64,
        (version, copied): (u64, u64),
    ) -> Result<bool, Fault> {
        Ok(version == listed.version
            && copied >= self.begins(after)?
            && !self.is_copy_lost(listed.part, Some(copied), after))
    }

    /// Whether there is a copy of a document at the version that a point lists, by what the copies say of themselves,
    /// or was told to be lost.
    pub(super) fn has_listed(&self, listed: &Listed, point: &PointRow) -> Result<bool, Fault> {
        let last = self.last_copied(listed.part, point.after)?;
        if let Some(last) = last
            && self.is_listed(listed, point.after, last)?
        {
            return Ok(true);
        }
        let last = last.map(|(_, copied)| copied);
        Ok(self.is_copy_lost(listed.part, last, point.after))
    }

    /// What comes before a point: the stretch that leads to it. `None` if the history begins there. `known` is the
    /// project at the point.
    pub fn older(&self, start: u64, known: &Project) -> Result<Option<Stretch>, Fault> {
        let point = self
            .point_until(start)?
            .filter(|(after, _)| *after == start);
        let Some(before) = start.checked_sub(1) else {
            return Ok(None);
        };
        match point {
            Some((_, None)) => return Err(damaged_row::<PointRow>()),
            Some((_, Some(point))) if point.starts => return Ok(None),
            _ => {}
        }
        let stretch = self.stretch(before, Some(known))?;
        Ok(stretch.map(|stretch| stretch.leading_to(start, false)))
    }
}
