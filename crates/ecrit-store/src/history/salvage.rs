// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading back a history of which something is damaged or missing. Everything that can be read is gone through in
//! order, and each part of the project is brought as far as it can be had. What is wrong with one of them never keeps
//! the others back, and every part that is not as it was in the end is named.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::iter::Peekable;
use std::sync::Arc;
use std::vec::IntoIter;

use ecrit_core::{
    Command, Document, DocumentKind, FieldChange, Fields, Misfit, Paragraph, PartId, Past, Project,
    Record,
};

use super::Fault;
use super::database::Database;
use super::format::{Row, Stored, Unreadable};
use super::point::POINTS;
use super::rows::{Copy, Kept, Pack, PointRow};
use super::stretch::{BadEdit, Room, WORK, work_in, work_of_noting};

/// Undo steps take far more room than the project. When there are so many, they are forgotten if they can be read again,
/// as in a history without damage.
const STEPS: u64 = 10_000;

/// The steps begin anew wherever something was put right, and what the project was there is noted for as long as all of
/// that is no more work than this. In a very large and old project, or in a file that someone has made to do harm, there
/// can be so many of these places that it would take for ever. Then everything is gone through once more, up to the last
/// of them.
const NOTING: u64 = WORK / 4;

/// The project as far as it can be read back.
#[derive(Debug)]
pub(super) struct Salvaged {
    pub past: Past,
    /// Where the steps begin: the number of the edit before them, and the project there. If that is just what it was,
    /// older steps lead up to it.
    pub start: u64,
    pub first: Project,
    pub is_first_right: bool,
    /// The draft that was open at the last edit that can be read.
    pub open: Option<PartId>,
    /// The first edit that is not in the project, or may not be.
    pub bad: Option<BadEdit>,
    pub older: Vec<PartId>,
    pub missing: Vec<PartId>,
}

/// What stands in the file, with the number of the edit where it belongs. After an edit comes what was copied there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Item {
    Pack,
    Row,
    /// With the key of its row.
    Copy(u64),
    /// A copy of this document is known to be gone.
    LostCopy(PartId),
    Point,
}

/// The project while it is put together. It has no steps for as long as there is no draft in it.
#[derive(Debug)]
enum Now {
    Bare(Project),
    Past(Box<Past>),
}

impl Now {
    /// Something else than an edit that fits has made this of the project. `draft` may be one in it.
    fn of(project: Project, draft: Option<PartId>) -> Self {
        let Some(draft) = draft else {
            return Self::Bare(project);
        };
        match Past::of_draft(project, draft) {
            Ok(past) => Self::Past(Box::new(past)),
            Err(project) => Self::Bare(*project),
        }
    }

    fn project(&self) -> &Project {
        match self {
            Self::Bare(project) => project,
            Self::Past(past) => past.project(),
        }
    }

    /// Leaves an empty project in its place.
    fn take(&mut self) -> Project {
        let nothing = Project::new(self.project().part(), Fields::default());
        match std::mem::replace(self, Self::Bare(nothing)) {
            Self::Bare(project) => project,
            Self::Past(past) => past.into_project(),
        }
    }

    /// Looks whether a part that has just changed is the first draft.
    fn look_at(&mut self, part: PartId) {
        if matches!(self, Self::Bare(_)) {
            *self = Self::of(self.take(), Some(part));
        }
    }

    /// Applies what one record says, whatever was selected and whichever step it was. The steps begin anew behind it. That
    /// takes no longer because of anything else that is in the project.
    fn take_in(&mut self, part: PartId, record: &Arc<Record>) -> Result<Vec<Command>, Misfit> {
        let edit = std::slice::from_ref(record);
        let way_back = match self {
            Self::Bare(project) => project.take_in(edit),
            Self::Past(past) => past.take_in(edit),
        }?;
        self.look_at(part);
        Ok(way_back)
    }

    /// The same for a document that was copied. None of them has the ID of the project itself.
    fn restore_document(&mut self, document: Document) {
        let part = document.part();
        let _ = match self {
            Self::Bare(project) => project.restore_document(document),
            Self::Past(past) => past.restore_document(document),
        };
        self.look_at(part);
    }
}

/// An edit of several parts that not all of them have.
#[derive(Debug)]
struct Torn {
    /// The number of its first record.
    id: u64,
    /// The parts that it took text from, or may have, when that text is not in another part of it.
    gave: Vec<PartId>,
    /// The parts that did not get it.
    missed: BTreeSet<PartId>,
}

struct Salvage<'a> {
    database: &'a Database,
    goes_on: &'a dyn Fn() -> bool,
    room: &'a mut Room,
    now: Now,
    /// Where the steps begin, as in [`Salvaged`]. What the project was there is not known if that was too much work.
    start: u64,
    first: Option<Project>,
    is_first_right: bool,
    /// How often they have begun, and the time that everything is gone through for once more.
    begun_times: u64,
    wanted: Option<u64>,
    /// How much work it was to note what the project was where they begin.
    noted: u64,
    /// How many edits and points there were since, and whether nobody could read the steps again from there.
    edits: u64,
    points: usize,
    is_only_here: bool,
    /// The parts that something is missing of. Later edits of them are of no use, also when the version fits again by
    /// accident.
    behind: BTreeSet<PartId>,
    /// The history began anew behind this edit, and the point there cannot be read. What was not put right since may be
    /// something else than the edits before have made of it. What was written in it since counts for as long as the versions
    /// fit, but nobody knows whether something is missing.
    begun: Option<u64>,
    /// What was moved by one of these may be nowhere.
    torn: Vec<Torn>,
    /// Up to where a part has everything after all, because a point or a copy said what it was.
    put_right: BTreeMap<PartId, u64>,
    /// The version that a point lists of a draft that cannot be read.
    lost_drafts: BTreeMap<PartId, u64>,
    bad: Option<BadEdit>,
    /// The number of the next record, and that of the last one that counts.
    next: u64,
    to: u64,
    /// What is left of the pack that was opened last.
    pack: Peekable<IntoIter<Row>>,
    /// The records of an edit of several parts that can be read, for as long as more of them may come.
    pieces: Vec<Stored>,
    /// The drafts that were open, from the first to the last by these numbers.
    open: BTreeMap<PartId, u64>,
    opened: u64,
    /// The full copies that were made where it stands now, until the point there is read.
    copies: Vec<Copy>,
    /// The point where it stands now cannot be read, and the history begins anew there.
    begins_anew: bool,
    /// What the index says of every copy: its document, also if the row cannot be read.
    indexed: HashMap<u64, (String, u64)>,
    /// No point was read that says what the project itself was, with its fields.
    is_project_unknown: bool,
    has_anything: bool,
}

/// Goes through all that can be read up to an edit, after a point that is given with the project and the open draft, or
/// from the beginning. `None` if there is nothing.
pub(super) fn salvage(
    database: &Database,
    from: Option<(u64, Project, PartId)>,
    to: u64,
    room: &mut Room,
    goes_on: &dyn Fn() -> bool,
) -> Result<Option<Salvaged>, Fault> {
    let mut salvage = Salvage::new(database, from.clone(), to, room, goes_on)?;
    salvage.goes_through_all()?;
    // Without a draft there are no steps either.
    let mut first = salvage.first.take().filter(|_| salvage.has_steps());
    if first.is_none() && salvage.has_steps() {
        let mut room = Room::default();
        let mut again = Salvage::new(database, from, to, &mut room, goes_on)?;
        again.wanted = Some(salvage.begun_times);
        again.goes_through_all()?;
        first = again.first;
        salvage.room.work += room.work;
    }
    Ok(salvage.end(first))
}

/// All that stands in the file between two numbers, in order. What a row says of itself may be damaged, so it is looked
/// at again when it is read. A copy also stands where the index says that it was made, because then it is still known of
/// which document it was.
fn items_between(
    database: &Database,
    after: u64,
    to: u64,
    indexed: &HashMap<u64, (String, u64)>,
) -> Result<Vec<(u64, Item)>, Fault> {
    let mut items = vec![];
    let numbered = |(number, _), item| (number, item);
    let (rows, _) = database.keys::<Row>(Row::KEY)?;
    items.extend(rows.into_iter().map(|row| numbered(row, Item::Row)));
    let (points, _) = database.keys::<PointRow>(PointRow::KEY)?;
    items.extend(points.into_iter().map(|row| numbered(row, Item::Point)));
    // Of points that are gone one after the other, the last one says as much as all of them.
    let gone = database.lost_copies().starts.runs().iter();
    items.extend(gone.map(|(first, last)| ((*last).min(to.max(*first)), Item::Point)));
    let (copies, _) = database.keys::<Copy>("after_id")?;
    let copies = copies.into_iter();
    items.extend(copies.map(|(key, after)| (after, Item::Copy(key))));
    // Of a run of them the last one says as much as all.
    for (part, lost) in &database.lost_copies().copies {
        let runs = lost.runs().iter();
        items
            .extend(runs.map(|(first, last)| ((*last).min(to.max(*first)), Item::LostCopy(*part))));
    }
    let indexed = indexed.iter();
    items.extend(indexed.map(|(key, (_, after))| (*after, Item::Copy(*key))));
    items.retain(|(number, _)| *number >= after);
    // One that began before may reach into it.
    let (packs, _) = database.keys::<Pack>("last_id")?;
    let packs = packs.into_iter();
    let packs = packs.filter(|(first, last)| (*first).max(*last) >= after);
    items.extend(packs.map(|pack| numbered(pack, Item::Pack)));
    items.retain(|(number, _)| *number <= to);
    items.sort_unstable();
    items.dedup();
    Ok(items)
}

impl<'a> Salvage<'a> {
    fn new(
        database: &'a Database,
        from: Option<(u64, Project, PartId)>,
        to: u64,
        room: &'a mut Room,
        goes_on: &'a dyn Fn() -> bool,
    ) -> Result<Self, Fault> {
        let start = from.as_ref().map(|(start, ..)| *start);
        let first_edit = match start {
            Some(start) => start + 1,
            None => database.first().unwrap_or(1),
        };
        let (project, open) = match from {
            Some((_, project, open)) => (project, Some(open)),
            None => {
                let part = database.project().ok().and_then(|part| part.parse().ok());
                let part = part.unwrap_or_else(PartId::random);
                (Project::new(part, Fields::default()), None)
            }
        };
        let mut salvage = Self {
            database,
            goes_on,
            room,
            now: Now::of(project, open),
            start: start.unwrap_or(0),
            first: None,
            is_first_right: start.is_some(),
            begun_times: 0,
            wanted: None,
            noted: 0,
            edits: 0,
            points: 0,
            is_only_here: false,
            behind: BTreeSet::new(),
            begun: None,
            torn: vec![],
            put_right: BTreeMap::new(),
            lost_drafts: BTreeMap::new(),
            bad: None,
            next: first_edit,
            to,
            pack: vec![].into_iter().peekable(),
            pieces: vec![],
            open: BTreeMap::new(),
            opened: 0,
            copies: vec![],
            begins_anew: false,
            indexed: database.indexed_copies()?,
            is_project_unknown: start.is_none(),
            has_anything: start.is_some(),
        };
        open.into_iter().for_each(|open| salvage.opens(open));
        Ok(salvage)
    }

    /// Goes through everything, or up to what is wanted.
    fn goes_through_all(&mut self) -> Result<(), Fault> {
        let is_from_a_point = self.has_anything;
        self.begin_steps(self.start, is_from_a_point);
        let after = if is_from_a_point { self.start + 1 } else { 0 };
        let items = items_between(self.database, after, self.to, &self.indexed)?;
        let mut items = items.into_iter().peekable();
        while let Some((number, item)) = items.next() {
            if self.has_what_is_wanted() {
                return Ok(());
            }
            self.take(number, item)?;
            if items.peek().is_none_or(|(next, _)| *next != number) {
                self.take_loose_copies(number)?;
            }
        }
        self.catch_up(self.to)?;
        // The last edit there may be one that nobody knows the end of.
        self.end_edit();
        self.pass(self.to + 1);
        Ok(())
    }

    fn has_what_is_wanted(&self) -> bool {
        self.wanted.is_some() && self.first.is_some()
    }

    fn has_steps(&self) -> bool {
        matches!(self.now, Now::Past(_))
    }

    fn project(&self) -> &Project {
        self.now.project()
    }

    /// Takes note of the draft that is open from here on.
    fn opens(&mut self, draft: PartId) {
        self.opened += 1;
        self.open.insert(draft, self.opened);
    }

    /// Of the drafts that were open and can be had, or cannot, the last one.
    fn last_open(&self, is_there: bool) -> Option<PartId> {
        let is_one = |part: PartId| match self.project().document(part) {
            Some(own) => is_there && own.kind() == DocumentKind::Draft,
            None => !is_there && part != self.project().part(),
        };
        let open = self.open.iter().filter(|(part, _)| is_one(**part));
        open.max_by_key(|(_, opened)| **opened)
            .map(|(part, _)| *part)
    }

    /// The steps begin with the project as it is now. `is_right` says that nothing is missing in it.
    fn begin_steps(&mut self, start: u64, is_right: bool) {
        (self.start, self.is_first_right) = (start, is_right);
        (self.edits, self.points, self.is_only_here) = (0, 0, false);
        self.begun_times += 1;
        // Afterwards it is not even looked at how much it would be, because that takes a while too.
        if self.wanted.is_none() && self.noted <= NOTING {
            self.noted += work_of_noting(self.project());
        }
        let is_noted = match self.wanted {
            Some(wanted) => self.begun_times == wanted,
            None => self.noted <= NOTING,
        };
        self.first = is_noted.then(|| self.project().clone());
    }

    /// Whether the steps can be forgotten up to a point, because there are very many, and older ones are read again when
    /// they are needed. They can if nothing had to be put right since they began, and if all that the project was there
    /// can be read or is what it is now. Then whoever looks for a point to begin from finds that one, if no other.
    fn can_be_read_again(&mut self) -> Result<bool, Fault> {
        let are_many = self.edits >= STEPS || self.points + 1 >= POINTS;
        if !are_many || !self.is_first_right || self.is_only_here {
            return Ok(false);
        }
        let can_be =
            self.points < POINTS && self.database.is_whole_at(self.start, self.project())?;
        // Whatever is not the same now will never be again.
        self.is_only_here = !can_be;
        Ok(can_be)
    }

    /// The draft that was open last, or any other.
    fn any_draft(&self) -> Option<PartId> {
        let is_draft = |own: &&Document| own.kind() == DocumentKind::Draft;
        let first = || {
            self.project()
                .documents()
                .find(is_draft)
                .map(Document::part)
        };
        self.last_open(true).or_else(first)
    }

    /// Puts the project together anew: these documents take the place of what they were, and of the others only those
    /// stay for which that is said.
    fn restore(
        &mut self,
        (part, version, fields): (PartId, u64, Fields),
        changed: BTreeMap<PartId, Document>,
        stays: impl Fn(PartId) -> bool,
    ) {
        let own = self.now.take().into_documents();
        let own = own.filter(|own| stays(own.part()) && !changed.contains_key(&own.part()));
        let documents = own.collect::<Vec<_>>().into_iter();
        let documents = documents.chain(changed.into_values()).collect();
        // None of them has the ID of the project itself, and no version in a file is too high for it.
        let now = Project::restore(part, version, fields, documents);
        self.now = Now::Bare(now.unwrap_or_else(|| Project::new(part, Fields::default())));
        let draft = self.any_draft();
        self.now = Now::of(self.now.take(), draft);
    }

    /// These parts are not what they were after this edit.
    fn falls_behind(&mut self, parts: &[PartId], bad: BadEdit) {
        self.behind.extend(parts);
        self.bad.get_or_insert(bad);
    }

    fn take(&mut self, number: u64, item: Item) -> Result<(), Fault> {
        if !(self.goes_on)() {
            return Err(Fault::Interrupted);
        }
        match item {
            Item::Row => {
                self.catch_up(number.saturating_sub(1))?;
                if let Some(row) = self.database.readable::<Row>(number)? {
                    self.room.packed += row.size() as u64;
                    self.take_row(&row)?;
                }
            }
            Item::Pack => {
                self.catch_up(u64::MAX)?;
                let pack = self.database.readable::<Pack>(number)?;
                self.room.packed += pack.as_ref().map_or(0, |pack| pack.data.len() as u64);
                let rows = pack.and_then(|pack| pack.rows().ok());
                let rows = match rows {
                    Some(rows) => rows,
                    None => {
                        let mut rest = self.database.rest_of_pack(number)?;
                        self.room.packed += rest.iter().map(|row| row.size() as u64).sum::<u64>();
                        rest.sort_unstable_by_key(|row| row.id);
                        rest
                    }
                };
                self.pack = rows.into_iter().peekable();
            }
            Item::Copy(key) => {
                self.catch_up(number)?;
                match self.database.readable::<Copy>(key)? {
                    Some(copy) => self.copies.extend(Some(copy).filter(|c| c.after == number)),
                    None => {
                        let part = self.indexed.get(&key);
                        let part = part.and_then(|(part, _)| part.parse().ok());
                        part.into_iter().for_each(|part| self.was_there(part));
                    }
                }
            }
            Item::LostCopy(part) => {
                self.catch_up(number)?;
                self.was_there(part);
            }
            Item::Point => {
                self.catch_up(number)?;
                self.points += 1;
                match self.database.readable::<PointRow>(number)? {
                    Some(point) => self.take_point(&point)?,
                    None => self.begins_anew = self.database.begins(number)? == number,
                }
            }
        }
        Ok(())
    }

    /// A copy of a document cannot be read. If nothing else is known of it here, it is missing.
    fn was_there(&mut self, part: PartId) {
        // The edit before may be the one that has added it.
        self.end_edit();
        if self.project().version_of(part).is_none() {
            self.behind.insert(part);
        }
    }

    /// Goes through the open pack up to an edit.
    fn catch_up(&mut self, to: u64) -> Result<(), Fault> {
        while let Some(row) = self.pack.next_if(|row| row.id <= to) {
            self.take_row(&row)?;
        }
        Ok(())
    }

    /// These parts are what a point or a copy after this edit says.
    fn are_right(&mut self, parts: impl IntoIterator<Item = PartId>, after: u64) {
        let right = parts.into_iter().map(|part| (part, after));
        self.put_right.extend(right);
    }

    /// Whether nothing says what a part of the project is since the history began anew.
    fn is_unsure(&self, part: &PartId) -> bool {
        self.begun.is_some() && self.put_right.get(part).copied() < self.begun
    }

    /// Goes on to a record. Those before it that were not seen are missing, and nobody knows of which parts they were.
    fn pass(&mut self, to: u64) {
        if to > self.next {
            let id = self
                .pieces
                .first()
                .map_or(self.next, |piece| piece.edit().0);
            self.bad.get_or_insert(BadEdit { id, misfit: None });
            self.next = to;
        }
    }

    /// No more records of an edit of several parts can come. What there is of it counts.
    fn end_edit(&mut self) {
        if !self.pieces.is_empty() {
            let edit = std::mem::take(&mut self.pieces);
            self.apply(edit);
        }
    }

    fn take_row(&mut self, row: &Row) -> Result<(), Fault> {
        if !(self.goes_on)() {
            return Err(Fault::Interrupted);
        }
        if row.id < self.next || row.id > self.to {
            return Ok(());
        }
        self.room.taken += row.size() as u64;
        // What cannot be read or is too much counts as missing.
        let stored = match Stored::from_row(row) {
            Err(Unreadable::Damaged(_)) => return Ok(()),
            stored => stored?,
        };
        if self.room.is_full() {
            return Ok(());
        }
        self.has_anything = true;
        let (first, last) = stored.edit();
        let follows = self.pieces.last().is_some_and(|piece| {
            let session = piece.record.session;
            piece.edit() == (first, last)
                && (&piece.parts, session) == (&stored.parts, stored.record.session)
        });
        if !follows {
            self.end_edit();
        }
        self.pass(row.id);
        self.next = row.id + 1;
        self.pieces.push(stored);
        if last == row.id {
            self.end_edit();
        }
        Ok(())
    }

    /// Applies all that there is of an edit. A part stays as it is when its record is missing, or when it is not what it
    /// was before this edit. The others lose nothing by that: whoever wrote in them has nothing to do with what is wrong
    /// with this one.
    fn apply(&mut self, edit: Vec<Stored>) {
        let id = edit[0].edit().0;
        let parts = edit[0].changes();
        self.opens(edit[0].record.open);
        let records = edit.into_iter().map(|stored| stored.record);
        let records = records.filter_map(|record| Some((record.part()?, record)));
        let records: BTreeMap<PartId, Arc<Record>> = records.collect();
        let is_whole = parts.iter().all(|part| records.contains_key(part));
        let before = work_in(self.project(), &parts);
        // What comes new after a new beginning is nothing from before it.
        let new = parts
            .iter()
            .filter(|part| self.project().version_of(**part).is_none());
        let new: Vec<PartId> = new.copied().collect();
        let are_behind = parts.iter().any(|part| self.behind.contains(part));
        if is_whole
            && !are_behind
            && let Now::Past(past) = &mut self.now
        {
            let mut in_order = parts.iter().map(|part| &records[part]);
            if in_order
                .try_for_each(|record| past.add(Record::clone(record)))
                .is_ok()
            {
                self.room.work += work_in(self.project(), &parts) - before;
                self.edits += 1;
                self.are_right(new, id);
                return;
            }
            past.drop_waiting();
        }
        let is_one = |part: &&PartId| records.contains_key(part) && !self.behind.contains(part);
        let fit: Vec<PartId> = parts.iter().filter(is_one).copied().collect();
        let (mut taken, mut misfit) = (BTreeMap::new(), None);
        // It may go back to a step that is missing, or something was selected in a part that is behind. Neither keeps it
        // from being done, but there are no steps before it then.
        for part in fit {
            let record = without_origin(Arc::clone(&records[&part]), self.project());
            match self.now.take_in(part, &record) {
                Ok(way_back) => drop(taken.insert(part, way_back)),
                Err(why) => misfit = misfit.or(Some(why)),
            }
        }
        if !taken.is_empty() {
            self.are_right(new.into_iter().filter(|part| taken.contains_key(part)), id);
            // Where its last records are missing, this is the last one that was gone through.
            self.begin_steps(self.next - 1, false);
        }
        let missed = parts.iter().filter(|part| !taken.contains_key(part));
        let missed: Vec<PartId> = missed.copied().collect();
        if !missed.is_empty() {
            if parts.len() > 1 {
                self.notes_torn(id, &parts, &records, &taken);
            }
            self.falls_behind(&missed, BadEdit { id, misfit });
        }
        self.room.work += work_in(self.project(), &parts).saturating_sub(before);
    }

    /// Takes note of an edit that some of its parts did not get. What a part has given away then may be in none of them,
    /// unless it is seen to be in another one that got the edit.
    fn notes_torn(
        &mut self,
        id: u64,
        parts: &[PartId],
        records: &BTreeMap<PartId, Arc<Record>>,
        taken: &BTreeMap<PartId, Vec<Command>>,
    ) {
        let arrived = taken
            .keys()
            .flat_map(|part| texts_in(&records[part].commands));
        let arrived: HashSet<&str> = arrived.collect();
        let may_have_given = |part: &PartId| match (taken.get(part), records.get(part)) {
            // To take it back puts in what it has taken out.
            (Some(back), _) => texts_in(back).any(|text| !arrived.contains(text)),
            (None, Some(record)) => record.commands.iter().any(takes_text),
            (None, None) => true,
        };
        let gave = parts.iter().copied().filter(may_have_given).collect();
        let missed = parts.iter().filter(|part| !taken.contains_key(part));
        let missed = missed.copied().collect();
        self.torn.push(Torn { id, gave, missed });
    }

    /// The parts that are what they were, but for words that have gone to a part that did not get them.
    fn have_given(&self) -> BTreeSet<PartId> {
        let mut named = BTreeSet::new();
        for torn in &self.torn {
            let is_right = |part: &PartId| self.put_right.get(part) >= Some(&torn.id);
            if torn.missed.iter().all(is_right) {
                continue;
            }
            let has = |part: &&PartId| !torn.missed.contains(part) || is_right(part);
            named.extend(torn.gave.iter().filter(has));
        }
        named
    }

    /// A point says what the project was, and has what has changed since the one before.
    fn take_point(&mut self, point: &PointRow) -> Result<(), Fault> {
        let overview = match point.overview() {
            Err(Unreadable::Damaged(_)) => return Ok(()),
            overview => overview?,
        };
        self.has_anything = true;
        self.end_edit();
        self.pass(point.after + 1);
        self.opens(point.open);
        // What it does not list was gone before, and was told then.
        let listed: BTreeSet<PartId> = overview.documents.iter().map(|own| own.part).collect();
        self.open.retain(|part, _| listed.contains(part));
        let copies = std::mem::take(&mut self.copies).into_iter();
        let mut copies: BTreeMap<PartId, Copy> = copies.map(|copy| (copy.part, copy)).collect();
        let (mut changed, mut behind) = (BTreeMap::new(), BTreeSet::new());
        let (own, mut there) = (self.project(), 0);
        for listed in &overview.documents {
            let is_it =
                |own: &Document| (own.kind(), own.version()) == (listed.kind, listed.version);
            let known = own.document(listed.part);
            // Where something is missing the version may fit by accident, and where the history begins anew too.
            let is_known =
                known.is_some_and(is_it) && !self.behind.contains(&listed.part) && !point.starts;
            let copy = copies.remove(&listed.part);
            let copy = copy.filter(|_| !is_known);
            let copy = copy.and_then(|copy| copy.document().ok()).filter(is_it);
            if copy.is_none() && !is_known {
                behind.insert(listed.part);
            }
            there += usize::from(copy.is_some() || known.is_some());
            changed.extend(copy.map(|copy| (listed.part, copy)));
        }
        let is_changed = !changed.is_empty()
            || (own.part(), own.version(), own.fields())
                != (overview.part, overview.version, &overview.fields)
            || own.documents().count() != there;
        let is_unsure = |part: &PartId| {
            self.is_unsure(part) && !changed.contains_key(part) && !behind.contains(part)
        };
        let are_unsure = self.begun.is_some() && listed.iter().any(is_unsure);
        let lost = overview.documents.iter();
        let lost = lost.filter(|own| own.kind == DocumentKind::Draft && behind.contains(&own.part));
        self.lost_drafts = lost.map(|own| (own.part, own.version)).collect();
        let is_right = behind.is_empty() && !are_unsure;
        let mut were_behind = std::mem::replace(&mut self.behind, behind);
        were_behind.retain(|part| !self.behind.contains(part));
        self.are_right(were_behind, point.after);
        self.are_right(changed.keys().copied(), point.after);
        self.begun = self.begun.filter(|_| are_unsure);
        self.is_project_unknown = false;
        if is_changed {
            let itself = (overview.part, overview.version, overview.fields);
            self.restore(itself, changed, |part| listed.contains(&part));
        }
        if is_right {
            self.bad = None;
            self.torn.clear();
        }
        if is_changed || !self.has_steps() {
            self.begin_steps(point.after, is_right);
        } else if is_right && self.can_be_read_again()? {
            if let Now::Past(past) = &mut self.now {
                past.begin_anew();
            }
            self.begin_steps(point.after, true);
        }
        Ok(())
    }

    /// The point where these copies were made cannot be read. Each of them says all the same what its document was.
    fn take_loose_copies(&mut self, after: u64) -> Result<(), Fault> {
        let mut begins_anew = std::mem::take(&mut self.begins_anew);
        if self.copies.is_empty() && !begins_anew {
            return Ok(());
        }
        self.end_edit();
        self.pass(after + 1);
        let (mut documents, mut right) = (vec![], vec![]);
        let itself = self.project().part();
        let copies = std::mem::take(&mut self.copies).into_iter();
        for copy in copies.filter(|copy| copy.part != itself) {
            let document = match copy.document() {
                Err(Unreadable::Damaged(_)) => continue,
                document => document?,
            };
            let known = self.project().document(copy.part);
            let same_version = known.filter(|own| own.version() == copy.version);
            let is_known = same_version.is_some_and(|own| *own == document);
            let is_behind = self.behind.contains(&copy.part);
            // The edits have led to something else, and none is missing that would explain it.
            let is_explained = same_version.is_none() && self.bad.is_some();
            begins_anew |= known.is_some() && !is_known && !is_behind && !is_explained;
            right.push(copy.part);
            if !is_known || is_behind {
                documents.push(document);
            }
        }
        self.are_right(right, after);
        if begins_anew {
            // Everything had a copy there. What has none may be something else than the edits have made of it.
            self.begun = Some(after);
            self.is_project_unknown = true;
        }
        if documents.is_empty() {
            return Ok(());
        }
        self.has_anything = true;
        // Only these are touched. There can be very many others, and very many places like this one.
        for document in documents {
            self.behind.remove(&document.part());
            self.now.restore_document(document);
        }
        self.begin_steps(after, false);
        Ok(())
    }

    /// Nobody could open the other documents without a draft. So an empty one takes the place of the last one that was
    /// open. Returns its ID.
    fn put_empty_draft(&mut self) -> PartId {
        let other = self.lost_drafts.keys().next().copied();
        let part = self.last_open(false).or(other);
        let part = part.unwrap_or_else(PartId::random);
        let version = self.lost_drafts.get(&part).copied().unwrap_or(0);
        let empty = Document::new(part, vec![]);
        let paras = empty.paragraphs().iter();
        let paras = paras.map(|para| Paragraph::clone(para)).collect();
        let fields = Fields::default();
        let draft = Document::restore(part, DocumentKind::Draft, version, fields, paras);
        let own = self.project();
        let itself = (own.part(), own.version(), own.fields().clone());
        self.restore(
            itself,
            draft.map(|draft| (part, draft)).into_iter().collect(),
            |_| true,
        );
        part
    }

    /// `first` is what the project was where the steps begin, if there are any.
    fn end(mut self, first: Option<Project>) -> Option<Salvaged> {
        if !self.has_anything {
            return None;
        }
        let own = self.project().documents().map(Document::part);
        let unsure: Vec<PartId> = own.filter(|part| self.is_unsure(part)).collect();
        let behind = std::mem::take(&mut self.behind).into_iter();
        let (mut missing, mut older): (Vec<_>, Vec<_>) =
            behind.partition(|part| self.project().version_of(*part).is_none());
        let given = self.have_given().into_iter();
        let given = given.filter(|part| self.project().version_of(*part).is_some());
        older.extend(given.collect::<Vec<_>>());
        older.extend(unsure);
        let project = self.project().part();
        if self.is_project_unknown && !older.contains(&project) {
            older.push(project);
        }
        // No part is ever taken out of a project, so one that was open is there or missing.
        missing.extend(self.open.keys().filter(|part| {
            self.project().version_of(**part).is_none() && self.project().part() != **part
        }));
        let is_draft = |own: &Document| own.kind() == DocumentKind::Draft;
        if !self.project().documents().any(is_draft) {
            missing.push(self.put_empty_draft());
        }
        for parts in [&mut missing, &mut older] {
            parts.sort_unstable();
            parts.dedup();
        }
        let last_there = self.any_draft();
        let Now::Past(mut past) = self.now else {
            return None;
        };
        if let Some(draft) = last_there {
            // It is one, so this is never refused.
            let _ = past.open_draft(draft);
        }
        let first = match first {
            Some(first) => first,
            None => {
                past.begin_anew();
                (self.start, self.is_first_right) = (self.next - 1, false);
                past.project().clone()
            }
        };
        let open = self.open.into_iter().max_by_key(|(_, opened)| *opened);
        Some(Salvaged {
            past: *past,
            start: self.start,
            first,
            is_first_right: self.is_first_right,
            open: open.map(|(part, _)| part),
            bad: self.bad,
            older,
            missing,
        })
    }
}

/// A new part can be a copy of one that is gone. Everything in it is there all the same.
fn without_origin(mut record: Arc<Record>, project: &Project) -> Arc<Record> {
    let is_there = |from: &PartId| project.document(*from).is_some();
    let is_copy = |command: &Command| matches!(command, Command::AddPart { copied_from: Some(from), .. } if !is_there(from));
    if record.commands.iter().any(is_copy) {
        for command in &mut Arc::make_mut(&mut record).commands {
            if let Command::AddPart { copied_from, .. } = command {
                *copied_from = copied_from.filter(is_there);
            }
        }
    }
    record
}

/// The texts that commands put in. Blank ones are no loss to anybody.
fn texts_in(commands: &[Command]) -> impl Iterator<Item = &str> {
    let texts = commands.iter().flat_map(|command| {
        let (one, paras, fields): (_, &[Paragraph], _) = match command {
            Command::InsertText { text, .. } => (Some(text), &[], None),
            Command::SetField { change, .. } => match change {
                FieldChange::Set(text) | FieldChange::Add { text, .. } => (Some(text), &[], None),
                FieldChange::Remove => (None, &[], None),
            },
            Command::InsertParas { paras, .. } => (None, paras, None),
            Command::AddPart { paras, fields, .. } => (None, paras, Some(fields)),
            _ => (None, &[], None),
        };
        let fields = fields.into_iter().flat_map(|fields| fields.as_slice());
        let paras = paras.iter().map(|para| &para.text);
        one.into_iter()
            .chain(paras)
            .chain(fields.map(|field| &field.text))
    });
    texts
        .map(String::as_str)
        .filter(|text| !text.trim().is_empty())
}

/// Whether a command can take text out of a part.
fn takes_text(command: &Command) -> bool {
    match command {
        Command::DeleteText { .. } | Command::DeleteParas { .. } => true,
        Command::SetField { change, .. } => !matches!(change, FieldChange::Add { .. }),
        _ => false,
    }
}
