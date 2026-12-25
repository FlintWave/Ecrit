// SPDX-License-Identifier: GPL-3.0-or-later
//! A whole project: a list of parts that only commands can change.

use std::collections::BTreeMap;

use crate::command::{Command, Refusal};
use crate::document::Document;
use crate::fields::Fields;
use crate::ids::PartId;
use crate::notice::{Notice, PartNotice};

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
}

impl Project {
    /// A project without a draft.
    pub fn new(part: PartId, fields: Fields) -> Self {
        Self {
            part,
            version: 0,
            fields,
            documents: BTreeMap::new(),
        }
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
        })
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

    /// Applies one command, or refuses it and changes nothing. Returns what changed, and the commands that
    /// take it back exactly. For a part that was added there are none.
    pub fn apply(&mut self, command: &Command) -> Result<(Vec<PartNotice>, Vec<Command>), Refusal> {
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
            return Ok((vec![told], vec![]));
        }
        let (notices, back) = if part == self.part {
            self.change_itself(command)?
        } else {
            let document = self.documents.get_mut(&part);
            document.ok_or(Refusal::UnknownPart)?.apply(command)?
        };
        let changed = |notice| PartNotice::Changed { part, notice };
        Ok((notices.into_iter().map(changed).collect(), back))
    }

    fn change_itself(&mut self, command: &Command) -> Result<(Vec<Notice>, Vec<Command>), Refusal> {
        let Command::SetField { name, change, .. } = command else {
            return Err(Refusal::NoParagraphs);
        };
        let (notice, back) = self.fields.set(self.part, name, change)?;
        self.version += 1;
        Ok((vec![notice], vec![back]))
    }

    /// Applies every command in order, or none of them. Each gives one notice. The commands returned take
    /// back the whole group, except the parts that were added, and are to be applied in the order given.
    pub fn apply_all(
        &mut self,
        commands: &[Command],
    ) -> Result<(Vec<PartNotice>, Vec<Command>), Refusal> {
        // The version of every part before its first change, and nothing for one that was not there.
        let mut versions = BTreeMap::new();
        let mut notices = Vec::with_capacity(commands.len());
        let mut reverse = Vec::with_capacity(commands.len());
        for command in commands {
            let part = command.part();
            let version = self.version_of(part);
            match self.apply(command) {
                Ok((told, back)) => {
                    versions.entry(part).or_insert(version);
                    notices.extend(told);
                    reverse.extend(back.into_iter().rev());
                }
                Err(refusal) => {
                    reverse.reverse();
                    self.roll_back(&reverse, versions);
                    return Err(refusal);
                }
            }
        }
        reverse.reverse();
        Ok((notices, reverse))
    }

    fn version_of(&self, part: PartId) -> Option<u64> {
        if part == self.part {
            return Some(self.version);
        }
        self.document(part).map(Document::version)
    }

    /// Takes back commands that were just applied, as if they had never been.
    fn roll_back(&mut self, reverse: &[Command], versions: BTreeMap<PartId, Option<u64>>) {
        for command in reverse {
            self.apply(command)
                .expect("the reverse of a command that was just applied always fits");
        }
        for (part, version) in versions {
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

/// Two projects are equal when all of their parts are, whatever their versions.
impl PartialEq for Project {
    fn eq(&self, other: &Self) -> bool {
        self.part == other.part && self.fields == other.fields && self.documents == other.documents
    }
}

impl Eq for Project {}
