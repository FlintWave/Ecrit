// SPDX-License-Identifier: GPL-3.0-or-later
//! A whole project: a list of parts that only commands can change.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::command::{Command, Record, Refusal};
use crate::document::{Document, DocumentKind, ROW};
use crate::fields::Fields;
use crate::ids::PartId;
use crate::notice::{Notice, PartNotice};
use crate::paragraph::{Selection, Spot};
use crate::steps::Misfit;

/// The drafts and plan documents of a project, and the project itself.
///
/// The project itself is a part too, with an ID, a version and fields. There is exactly one, and it has no
/// paragraphs, so it is no [`Document`].
#[derive(Clone, Debug)]
pub struct Project {
    part: PartId,
    version: u64,
    fields: Fields,
    /// By ID, so that their order is the same whatever order they were added in.
    documents: BTreeMap<PartId, Document>,
    most: Limit,
}

/// Which steps an edit has to do with. The plan documents and the project itself are always in reach of undo, so
/// they count as one. A step changes one draft at most, because undo reaches no more than one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Touched {
    /// Something of the plan, or the project itself.
    pub shared: bool,
    pub draft: Option<PartId>,
}

/// How much work one edit can be, counted as [`Document::work`] does. What goes beyond that is refused both where
/// an edit is made and where it is read back, so that nothing gets into a history that cannot be read.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limit {
    /// So often an edit goes over the parts that it changes.
    passes: u64,
    /// So much is never too much, however short the script is.
    work: u64,
}

impl Limit {
    /// The most that a writer does at once is to take back a step of typing: 200 changes, and each moves what
    /// comes after it. The window would have stood still for some seconds when an edit of this much work was
    /// made. An edit from somebody else could keep the computer busy for days.
    const MOST: Self = Self {
        passes: 2_000,
        work: 64_000_000_000,
    };

    /// Taking an edit back can be more work than the edit was. It gets twice as much, so that whatever could be
    /// done can be undone.
    fn twice(self) -> Self {
        Self {
            passes: 2 * self.passes,
            work: 2 * self.work,
        }
    }
}

/// Why an edit was not applied.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Unfit {
    /// What it says was selected, or will be, is not there.
    Selection(Refusal),
    Refused(Refusal),
}

impl Unfit {
    pub(crate) fn refusal(self) -> Refusal {
        match self {
            Self::Selection(refusal) | Self::Refused(refusal) => refusal,
        }
    }
}

/// The version of every part before its first change, and nothing for one that was not there. Most edits
/// change one part, and that takes no memory.
#[derive(Default)]
struct Versions {
    first: Option<(PartId, Option<u64>)>,
    others: BTreeMap<PartId, Option<u64>>,
}

impl Versions {
    /// Says whether the part is a new one here.
    fn note(&mut self, part: PartId, version: Option<u64>) -> bool {
        match self.first {
            None => self.first = Some((part, version)),
            Some((first, _)) if first == part => return false,
            Some(_) if self.others.contains_key(&part) => return false,
            Some(_) => drop(self.others.insert(part, version)),
        }
        true
    }

    fn all(&self) -> impl Iterator<Item = (PartId, Option<u64>)> {
        let others = self.others.iter().map(|(part, version)| (*part, *version));
        self.first.into_iter().chain(others)
    }
}

impl Project {
    /// A project without a draft.
    pub fn new(part: PartId, fields: Fields) -> Self {
        Self {
            part,
            version: 0,
            fields,
            documents: BTreeMap::new(),
            most: Limit::MOST,
        }
    }

    /// Allows less work than usual, because an edit that goes beyond the usual takes a test too long.
    #[cfg(test)]
    pub(crate) fn set_most(&mut self, passes: u64, work: u64) {
        self.most = Limit { passes, work };
    }

    /// A project of one script and nothing else. Its own ID follows from that of the script, so that it is the same
    /// one each time.
    pub fn of(document: Document) -> Self {
        let part = PartId::from_u128(!document.part().as_u128());
        let mut project = Self::new(part, Fields::default());
        project.documents.insert(document.part(), document);
        project
    }

    /// A project exactly as it was stored. `None` if two of its parts have the same ID, or if nobody can have
    /// reached the version.
    pub fn restore(
        part: PartId,
        version: u64,
        fields: Fields,
        documents: Vec<Document>,
    ) -> Option<Self> {
        let count = documents.len();
        let by_id = documents.into_iter().map(|own| (own.part(), own));
        let documents: BTreeMap<PartId, Document> = by_id.collect();
        let is_sound =
            documents.len() == count && !documents.contains_key(&part) && version < 1 << 60;
        is_sound.then_some(Self {
            part,
            version,
            fields,
            documents,
            most: Limit::MOST,
        })
    }

    /// Puts a document exactly as it was stored in the place of the one that has its ID, or adds it. That is quick however
    /// many others there are. It is refused if it has the ID of the project itself.
    pub fn restore_document(&mut self, document: Document) -> Result<(), Refusal> {
        if document.part() == self.part {
            return Err(Refusal::DuplicatePart);
        }
        self.documents.insert(document.part(), document);
        Ok(())
    }

    /// The ID of the project itself.
    pub fn part(&self) -> PartId {
        self.part
    }

    /// The version of the project itself. It does not go up when a document changes.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// What is known about the project as a whole.
    pub fn fields(&self) -> &Fields {
        &self.fields
    }

    pub fn document(&self, part: PartId) -> Option<&Document> {
        self.documents.get(&part)
    }

    /// Every draft and plan document, by ID.
    pub fn documents(&self) -> impl Iterator<Item = &Document> {
        self.documents.values()
    }

    /// The documents alone, to put another project together from them.
    pub fn into_documents(self) -> impl Iterator<Item = Document> {
        self.documents.into_values()
    }

    /// A document to write in, or the reason why there is none.
    pub(crate) fn to_write(&self, part: PartId) -> Result<&Document, Refusal> {
        self.document(part).ok_or(if part == self.part {
            Refusal::NoParagraphs
        } else {
            Refusal::UnknownPart
        })
    }

    /// Checks that both ends of a selection exist.
    pub fn check(&self, spot: Spot) -> Result<(), Refusal> {
        let document = self.to_write(spot.part)?;
        let Selection { anchor, cursor } = spot.selection;
        document.check(anchor)?;
        // Nothing is selected for nearly every letter that is typed.
        if cursor != anchor {
            document.check(cursor)?;
        }
        Ok(())
    }

    pub(crate) fn is_draft(&self, part: PartId) -> bool {
        let document = self.document(part);
        document.is_some_and(|own| own.kind() == DocumentKind::Draft)
    }

    /// Checks that a part can be the open draft.
    pub(crate) fn check_draft(&self, part: PartId) -> Result<(), Refusal> {
        let is_there = part == self.part || self.documents.contains_key(&part);
        match (self.is_draft(part), is_there) {
            (true, _) => Ok(()),
            (false, true) => Err(Refusal::NoDraft),
            (false, false) => Err(Refusal::UnknownPart),
        }
    }

    /// Whether undo can change a part while a draft is open.
    pub(crate) fn is_in_reach(&self, part: PartId, open: PartId) -> bool {
        part == open || !self.is_draft(part)
    }

    /// What a step with these commands has to do with. Refuses one that changes two drafts.
    pub(crate) fn touched<'a>(
        &self,
        commands: impl Iterator<Item = &'a Command>,
    ) -> Result<Touched, Refusal> {
        let mut touched = Touched::default();
        let mut last = None;
        for part in commands.map(Command::part) {
            if last.replace(part) == Some(part) {
                continue;
            }
            if !self.is_draft(part) {
                touched.shared = true;
            } else if touched.draft.replace(part).is_some_and(|own| own != part) {
                return Err(Refusal::TwoDrafts);
            }
        }
        Ok(touched)
    }

    /// The version of every part, with that of the project itself.
    pub fn versions(&self) -> BTreeMap<PartId, u64> {
        let documents = self.documents.values();
        let documents = documents.map(|own| (own.part(), own.version()));
        documents.chain([(self.part, self.version)]).collect()
    }

    /// Applies one command, or refuses it and changes nothing. Returns what changed, and the commands that
    /// take it back exactly. For a part that was added there are none.
    pub fn apply(&mut self, command: &Command) -> Result<(Vec<PartNotice>, Vec<Command>), Refusal> {
        let (notice, back, _) = self.change(command)?;
        Ok((vec![notice], back.into_iter().collect()))
    }

    /// As [`Project::apply`], and says how much work it was.
    fn change(&mut self, command: &Command) -> Result<(PartNotice, Option<Command>, u64), Refusal> {
        let part = command.part();
        if let Command::AddPart {
            kind,
            fields,
            paras,
            copied_from,
            ..
        } = command
        {
            if part == self.part || self.documents.contains_key(&part) {
                return Err(Refusal::DuplicatePart);
            }
            if copied_from.is_some_and(|from| !self.documents.contains_key(&from)) {
                return Err(Refusal::UnknownPart);
            }
            // Adding it is its first change, so that each command makes one version of its part.
            let added = Document::exactly(part, *kind, 1, fields.clone(), paras.clone())?;
            let told = PartNotice::Added {
                part: added.snapshot(),
                copied_from: *copied_from,
            };
            let work = added.size();
            self.documents.insert(part, added);
            return Ok((told, None, work));
        }
        let ((notice, back), work) = if part == self.part {
            let before = self.fields.size();
            let changed = self.change_itself(command)?;
            (changed, (ROW + before.max(self.fields.size())) as u64)
        } else {
            let document = self.documents.get_mut(&part);
            let document = document.ok_or(Refusal::UnknownPart)?;
            let begun = document.work();
            (document.change(command)?, document.work() - begun)
        };
        Ok((PartNotice::Changed { part, notice }, Some(back), work))
    }

    fn change_itself(&mut self, command: &Command) -> Result<(Notice, Command), Refusal> {
        let Command::SetField { name, change, .. } = command else {
            return Err(Refusal::NoParagraphs);
        };
        let changed = self.fields.set(self.part, name, change)?;
        self.version += 1;
        Ok(changed)
    }

    /// Applies every command in order, or none of them. Each gives one notice. The commands returned take
    /// back the whole group, except the parts that were added, and are to be applied in the order given.
    pub fn apply_all(
        &mut self,
        commands: &[Command],
    ) -> Result<(Vec<PartNotice>, Vec<Command>), Refusal> {
        let mut notices = Vec::with_capacity(commands.len());
        let mut versions = Versions::default();
        let reverse = self.go_through(commands.iter(), &mut versions, |_, step| {
            if let Watched::Took(notice, _) = step {
                notices.push(notice);
            }
            Ok(())
        })?;
        Ok((notices, reverse))
    }

    /// Applies an edit whole or not at all, and gives what takes it back, in the order to apply. The selections have
    /// to exist, the first before it and the second after it. `tell` hears of every change, also when the edit is
    /// refused after all.
    ///
    /// Whoever makes an edit and whoever reads it back come through here, and count the same work.
    pub(crate) fn edit<'a>(
        &mut self,
        commands: impl Iterator<Item = &'a Command> + Clone,
        before: Spot,
        after: Spot,
        tell: impl FnMut(PartNotice),
    ) -> Result<Vec<Command>, Unfit> {
        self.edit_within(self.most, commands, Some(before), Some(after), tell)
    }

    /// The same with a limit, and with `None` for a selection that nobody asks for.
    fn edit_within<'a>(
        &mut self,
        limit: Limit,
        commands: impl Iterator<Item = &'a Command> + Clone,
        before: Option<Spot>,
        after: Option<Spot>,
        mut tell: impl FnMut(PartNotice),
    ) -> Result<Vec<Command>, Unfit> {
        // This is also where the search for the first place begins. In all other parts it begins at the top,
        // because nobody who reads the edit back knows what was looked at last.
        let looked_at = before.map(|spot| spot.part);
        let checked = before.map_or(Ok(()), |spot| self.check(spot));
        checked.map_err(Unfit::Selection)?;
        let (mut spent, mut most) = (0, limit.work);
        // All that the edit names count from the start, because the way back goes through them in the other order.
        let named = commands.clone().map(Command::part);
        let mut parts = None;
        let mut versions = Versions::default();
        let watch = |project: &mut Self, step: Watched| match step {
            Watched::Begins(part) => {
                if looked_at != Some(part)
                    && let Some(document) = project.documents.get_mut(&part)
                {
                    document.forget_places();
                }
                Ok(())
            }
            Watched::Took(notice, work) => {
                tell(notice);
                spent += work;
                if spent > most {
                    let parts = parts.get_or_insert_with(|| named.clone().collect::<BTreeSet<_>>());
                    let sizes = parts.iter().map(|part| project.size_of(*part));
                    most = limit.work.max(limit.passes * sizes.sum::<u64>());
                }
                (spent <= most).then_some(()).ok_or(Refusal::TooMuch)
            }
        };
        let reverse = self.go_through(commands, &mut versions, watch);
        let reverse = reverse.map_err(Unfit::Refused)?;
        let checked = after.map_or(Ok(()), |spot| self.check(spot));
        if let Err(refusal) = checked {
            self.roll_back(reverse.iter(), &versions);
            return Err(Unfit::Selection(refusal));
        }
        Ok(reverse)
    }

    /// Applies the records of one edit that was made before, all of them or none, and gives what takes them back. This is
    /// for whoever does not ask what was selected and which step it was, as when others are missing that it goes back to.
    /// It may be as much work as an undo.
    pub fn take_in(&mut self, edit: &[Arc<Record>]) -> Result<Vec<Command>, Misfit> {
        let mut parts = BTreeSet::new();
        for record in edit {
            let part = record.part().ok_or(Misfit::Empty)?;
            let is_of_it = |command: &Command| command.part() == part;
            if !record.commands.iter().all(is_of_it) || !parts.insert(part) {
                return Err(Misfit::Torn);
            }
            if record.base != self.version_of(part).unwrap_or_default() {
                return Err(Misfit::Version);
            }
        }
        let commands = edit.iter().flat_map(|record| &record.commands);
        let taken = self.edit_within(self.most.twice(), commands, None, None, |_| {});
        taken.map_err(|unfit| unfit.refusal().into())
    }

    /// Applies the commands that take a step back or repeat it. Its selections have to exist where the step has
    /// changed something, because everything done there since was taken back before. Elsewhere they may be gone.
    pub(crate) fn replay<'a>(
        &mut self,
        commands: impl Iterator<Item = &'a Command> + Clone,
        touched: Touched,
        before: Spot,
        after: Spot,
        tell: impl FnMut(PartNotice),
    ) -> Result<Vec<Command>, Unfit> {
        let has_changed = |spot: &Spot| {
            if self.is_draft(spot.part) {
                touched.draft == Some(spot.part)
            } else {
                touched.shared
            }
        };
        let (before, after) = (
            Some(before).filter(has_changed),
            Some(after).filter(has_changed),
        );
        self.edit_within(self.most.twice(), commands, before, after, tell)
    }

    /// Applies commands in order, or none of them. `watch` is told when a part comes up for the first time and how
    /// much work each command was, and can refuse to go on.
    fn go_through<'a>(
        &mut self,
        commands: impl Iterator<Item = &'a Command>,
        versions: &mut Versions,
        mut watch: impl FnMut(&mut Self, Watched) -> Result<(), Refusal>,
    ) -> Result<Vec<Command>, Refusal> {
        let mut reverse = Vec::with_capacity(commands.size_hint().0);
        for command in commands {
            let part = command.part();
            let begins = if versions.note(part, self.version_of(part)) {
                watch(self, Watched::Begins(part))
            } else {
                Ok(())
            };
            let changed = begins.and_then(|()| self.change(command));
            let watched = changed.and_then(|(notice, back, work)| {
                reverse.extend(back);
                watch(self, Watched::Took(notice, work))
            });
            if let Err(refusal) = watched {
                self.roll_back(reverse.iter().rev(), versions);
                return Err(refusal);
            }
        }
        reverse.reverse();
        Ok(reverse)
    }

    /// How much work it is to go through a part once. Nothing for one that is not there yet.
    fn size_of(&self, part: PartId) -> u64 {
        if part == self.part {
            return (ROW + self.fields.size()) as u64;
        }
        self.document(part).map_or(0, Document::size)
    }

    /// The version of a part. `None` if there is no such part.
    pub fn version_of(&self, part: PartId) -> Option<u64> {
        if part == self.part {
            return Some(self.version);
        }
        self.document(part).map(Document::version)
    }

    /// Takes back commands that were just applied, as if they had never been.
    fn roll_back<'a>(&mut self, reverse: impl Iterator<Item = &'a Command>, versions: &Versions) {
        for command in reverse {
            self.change(command)
                .expect("the reverse of a command that was just applied always fits");
        }
        for (part, version) in versions.all() {
            match (version, self.documents.get_mut(&part)) {
                (Some(version), Some(document)) => document.set_version(version),
                (Some(version), None) => self.version = version,
                (None, _) => {
                    self.documents.remove(&part);
                }
            }
        }
    }
}

/// What is told while the commands of an edit are applied.
enum Watched {
    /// This part comes up for the first time.
    Begins(PartId),
    /// A command has changed this and was so much work.
    Took(PartNotice, u64),
}

/// Two projects are equal when all of their parts are, whatever their versions.
impl PartialEq for Project {
    fn eq(&self, other: &Self) -> bool {
        self.part == other.part && self.fields == other.fields && self.documents == other.documents
    }
}

impl Eq for Project {}
