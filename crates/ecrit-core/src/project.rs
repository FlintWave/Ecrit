// SPDX-License-Identifier: GPL-3.0-or-later
//! A whole project: a list of parts that only commands can change.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::command::{Command, Record, Refusal};
use crate::document::{Document, DocumentKind};
use crate::fields::{Fields, LiveFields};
use crate::ids::PartId;
use crate::notice::{Notice, PartNotice};
use crate::paragraph::{Selection, Spot};
use crate::steps::Misfit;

/// The drafts and plan documents of a project, and the project itself.
///
/// The project itself is a part too, with an ID, a version and fields. There is exactly one, and it has no
/// paragraphs, so it is no [`Document`].
#[derive(Debug)]
pub struct Project {
    part: PartId,
    version: u64,
    fields: LiveFields,
    /// By ID, so that their order is the same whatever order they were added in.
    documents: BTreeMap<PartId, Document>,
}

/// Which steps an edit has to do with. The plan documents and the project itself are always in reach of undo, so
/// they count as one. A step changes one draft at most, because undo reaches no more than one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Touched {
    /// Something of the plan, or the project itself.
    pub shared: bool,
    pub draft: Option<PartId>,
}

/// Why an edit was not applied.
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
    /// Only the first time counts.
    fn note(&mut self, part: PartId, version: Option<u64>) {
        match self.first {
            None => self.first = Some((part, version)),
            Some((first, _)) if first == part => {}
            Some(_) => {
                self.others.entry(part).or_insert(version);
            }
        }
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
            fields: fields.into(),
            documents: BTreeMap::new(),
        }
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
            fields: fields.into(),
            documents,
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
        self.fields.as_fields()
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
        let changed = self.change(command);
        self.settle(command.part());
        let (notice, back) = changed?;
        Ok((vec![notice], back.into_iter().collect()))
    }

    /// As [`Project::apply`]. After the last command of an edit comes [`Project::settle`] for each part of it.
    fn change(&mut self, command: &Command) -> Result<(PartNotice, Option<Command>), Refusal> {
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
            self.documents.insert(part, added);
            return Ok((told, None));
        }
        let (notice, back) = if part == self.part {
            self.change_itself(command)?
        } else {
            let document = self.documents.get_mut(&part);
            document.ok_or(Refusal::UnknownPart)?.change(command)?
        };
        Ok((PartNotice::Changed { part, notice }, Some(back)))
    }

    /// Ends the changes of an edit in one part.
    fn settle(&mut self, part: PartId) {
        if part == self.part {
            self.fields.settle();
        } else if let Some(document) = self.documents.get_mut(&part) {
            document.settle();
        }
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
        let tell = |notice| notices.push(notice);
        let reverse = self.go_through(commands.iter(), &mut versions, tell)?;
        Ok((notices, reverse))
    }

    /// Applies an edit whole or not at all, and gives what takes it back, in the order to apply. The selections have
    /// to exist, the first before it and the second after it. `tell` hears of every change, also when the edit is
    /// refused after all.
    ///
    /// Whoever makes an edit and whoever reads it back come through here. An edit of any size is taken. How long that
    /// takes grows with its size and with that of the parts, and hardly with the order of its commands. So nobody can make a
    /// small edit that keeps the computer busy for very long.
    pub(crate) fn edit<'a>(
        &mut self,
        commands: impl Iterator<Item = &'a Command>,
        before: Spot,
        after: Spot,
        tell: impl FnMut(PartNotice),
    ) -> Result<Vec<Command>, Unfit> {
        self.edit_at(commands, Some(before), Some(after), tell)
    }

    /// The same with `None` for a selection that nobody asks for.
    fn edit_at<'a>(
        &mut self,
        commands: impl Iterator<Item = &'a Command>,
        before: Option<Spot>,
        after: Option<Spot>,
        tell: impl FnMut(PartNotice),
    ) -> Result<Vec<Command>, Unfit> {
        let checked = before.map_or(Ok(()), |spot| self.check(spot));
        checked.map_err(Unfit::Selection)?;
        let mut versions = Versions::default();
        let reverse = self.go_through(commands, &mut versions, tell);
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
        let taken = self.edit_at(commands, None, None, |_| {});
        taken.map_err(|unfit| unfit.refusal().into())
    }

    /// Applies the commands that take a step back or repeat it. Its selections have to exist where the step has
    /// changed something, because everything done there since was taken back before. Elsewhere they may be gone.
    pub(crate) fn replay<'a>(
        &mut self,
        commands: impl Iterator<Item = &'a Command>,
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
        self.edit_at(commands, before, after, tell)
    }

    /// Applies commands in order, or none of them, and notes which version each part had before.
    fn go_through<'a>(
        &mut self,
        commands: impl Iterator<Item = &'a Command>,
        versions: &mut Versions,
        mut tell: impl FnMut(PartNotice),
    ) -> Result<Vec<Command>, Refusal> {
        let mut reverse = Vec::with_capacity(commands.size_hint().0);
        for command in commands {
            let part = command.part();
            versions.note(part, self.version_of(part));
            match self.change(command) {
                Ok((notice, back)) => {
                    reverse.extend(back);
                    tell(notice);
                }
                Err(refusal) => {
                    self.roll_back(reverse.iter().rev(), versions);
                    return Err(refusal);
                }
            }
        }
        for (part, _) in versions.all() {
            self.settle(part);
        }
        reverse.reverse();
        Ok(reverse)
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
            self.settle(part);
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

impl Clone for Project {
    fn clone(&self) -> Self {
        Self {
            part: self.part,
            version: self.version,
            fields: self.fields().clone().into(),
            documents: self.documents.clone(),
        }
    }
}

/// Two projects are equal when all of their parts are/// Two projects are equal when all of their parts are, whatever their versions.
impl PartialEq for Project {
    fn eq(&self, other: &Self) -> bool {
        self.part == other.part
            && self.fields() == other.fields()
            && self.documents == other.documents
    }
}

impl Eq for Project {}
