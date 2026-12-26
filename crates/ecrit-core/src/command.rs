// SPDX-License-Identifier: GPL-3.0-or-later
//! The named changes a project can go through, why one is refused, and how each is recorded.

use std::fmt;

use crate::document::DocumentKind;
use crate::fields::{FieldChange, Fields, is_own};
use crate::ids::{ParaId, PartId, SessionId};
use crate::paragraph::{ParaKind, Paragraph, Place, Spot};

/// One change to one part of a project. Nothing else can change it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    InsertText {
        part: PartId,
        at: Place,
        text: String,
    },
    /// Removes the code points from `start` up to but not including `end`.
    DeleteText {
        part: PartId,
        para: ParaId,
        start: usize,
        end: usize,
    },
    /// Moves the text after `at` into a new paragraph below.
    Split {
        part: PartId,
        at: Place,
        new_id: ParaId,
        new_kind: ParaKind,
    },
    /// Adds the second paragraph's text to the first, which keeps its ID and kind.
    Join {
        part: PartId,
        first: ParaId,
        second: ParaId,
    },
    ChangeKind {
        part: PartId,
        para: ParaId,
        kind: ParaKind,
    },
    /// Puts paragraphs after `after`, or first in the script when it is `None`.
    InsertParas {
        part: PartId,
        after: Option<ParaId>,
        paras: Vec<Paragraph>,
    },
    /// Removes neighboring paragraphs, named in the order they stand in.
    DeleteParas { part: PartId, ids: Vec<ParaId> },
    /// Moves neighboring paragraphs, named in the order they stand in, to just after `after`, or to
    /// the start of the script when it is `None`.
    MoveParas {
        part: PartId,
        ids: Vec<ParaId>,
        after: Option<ParaId>,
    },
    /// Sets, adds or removes a field. Capitals do not matter in the name of one that is there.
    SetField {
        part: PartId,
        name: String,
        change: FieldChange,
    },
    /// Adds a draft or a plan document. This is no step of undo, and there is no command that takes it back.
    AddPart {
        part: PartId,
        kind: DocumentKind,
        fields: Fields,
        paras: Vec<Paragraph>,
        /// The part it was made from. The paragraphs of both have the same IDs, by which they are compared.
        copied_from: Option<PartId>,
    },
}

impl Command {
    /// The part that it changes or adds.
    pub fn part(&self) -> PartId {
        match self {
            Self::InsertText { part, .. }
            | Self::DeleteText { part, .. }
            | Self::Split { part, .. }
            | Self::Join { part, .. }
            | Self::ChangeKind { part, .. }
            | Self::InsertParas { part, .. }
            | Self::DeleteParas { part, .. }
            | Self::MoveParas { part, .. }
            | Self::SetField { part, .. }
            | Self::AddPart { part, .. } => *part,
        }
    }

    /// Whether it adds a part or changes one of Écrit's own fields. Undo leaves those alone, because the writer
    /// takes them back from the menu of the drafts.
    pub(crate) fn is_no_step(&self) -> bool {
        match self {
            Self::AddPart { .. } => true,
            Self::SetField { name, .. } => is_own(name),
            _ => false,
        }
    }
}

/// Why a command was not applied. A refused command, or group of commands, changes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    UnknownPart,
    UnknownParagraph,
    UnknownField,
    /// A place past the end of a paragraph, or a range that ends before it starts.
    OutOfRange,
    /// A new paragraph would have the ID of another one.
    DuplicateId,
    /// A new part would have the ID of another one.
    DuplicatePart,
    /// A new field would have the name of another one.
    DuplicateField,
    /// The paragraphs to join are not one directly above the other.
    NotNeighbors,
    /// The paragraphs named are not one unbroken run in the order of the script.
    NotTogether,
    /// The script would be left without a paragraph.
    WouldEmpty,
    /// There is nothing to change, undo or redo.
    Nothing,
    /// There are older steps, and they have not been read back yet.
    NotYet,
    /// The text holds characters that would show as something else, such as the end of a paragraph.
    BadText,
    /// No field can have this name. See [`Field`](crate::Field).
    BadName,
    /// The part is the project itself, which has fields and no paragraphs.
    NoParagraphs,
    /// One of Écrit's own fields was to stand after one of the title page, or the other way round.
    WrongNeighbor,
    /// The part is no draft, so it cannot be the open one.
    NoDraft,
    /// The paragraph starts no scene, page or panel, so none can be moved by it.
    NoScene,
    /// The step to undo or redo also changes this draft, which is not open.
    OtherDraft(PartId),
    /// The edit changes two drafts. Whichever were open, the other would keep it from being undone.
    TwoDrafts,
    /// The edit has changes that undo leaves alone together with others.
    NotAlone,
    /// The edit is more work than any that is read back from a history.
    TooMuch,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnknownPart => "That part is not in the project.",
            Self::UnknownParagraph => "That paragraph is no longer in the script.",
            Self::UnknownField => "That field is no longer there.",
            Self::OutOfRange => "That place is outside the text.",
            Self::DuplicateId => "A paragraph with that ID is already in the script.",
            Self::DuplicatePart => "A part with that ID is already in the project.",
            Self::DuplicateField => "There is already a field with that name.",
            Self::NotNeighbors => "Only a paragraph and the one right after it can be joined.",
            Self::NotTogether => "Those paragraphs are not next to each other.",
            Self::WouldEmpty => "A script must keep at least one paragraph.",
            Self::Nothing => "There is nothing to change.",
            Self::NotYet => "The older steps are still being read.",
            Self::BadText => "That text contains characters that a script cannot hold.",
            Self::BadName => "A field cannot have that name.",
            Self::NoParagraphs => "The project itself has no paragraphs.",
            Self::WrongNeighbor => "Fields of the title page and others are kept apart.",
            Self::NoDraft => "That part is not a draft.",
            Self::NoScene => "No scene starts with that paragraph.",
            Self::OtherDraft(_) => "That step also changed another draft. Open that one first.",
            Self::TwoDrafts => "One edit cannot change two drafts.",
            Self::NotAlone => "Undo leaves some of that alone, so it takes more than one edit.",
            Self::TooMuch => "That is too much for one edit.",
        })
    }
}

impl std::error::Error for Refusal {}

/// What a change came from. Only undo and redo themselves use the last two.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Origin {
    Typing,
    Paste,
    Drop,
    InputMethod,
    Menu,
    StoryMap,
    OutsideFile,
    Restore,
    Dictation,
    CoWriter,
    Undo,
    Redo,
}

/// The version of the record format written today.
pub const RECORD_FORMAT: u16 = 1;

/// Names an undo step for good. A later session can undo a step of an earlier one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StepId {
    pub session: SessionId,
    /// Counted from 0 in each session.
    pub number: u64,
}

/// One edit as it was applied to one part. Applying the commands of all records in order to the project the
/// session started with gives the project as it is now, and the records alone are enough to rebuild
/// every undo step.
///
/// An edit of several parts has a record for each, one after another. They differ in `seq`, `base`, `rest` and
/// `commands` only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub format: u16,
    /// The session that made this record.
    pub session: SessionId,
    /// The place of this record in its session, from 0.
    pub seq: u64,
    /// So many records of the same edit come after this one. It counts only with all of them.
    pub rest: u32,
    /// The version of the part the edit was made to. Every command makes one new version. For a part that is
    /// added it is 0.
    pub base: u64,
    pub origin: Origin,
    pub now_ms: u64,
    /// The undo step this belongs to. A record made by undo or redo names the step it takes back or
    /// repeats, and only its origin tells it from the step itself. Adding a part, a change to one of Écrit's own
    /// fields, and an edit from outside that is not the writer's own belong to none.
    pub step: Option<StepId>,
    /// The draft that was open. It decides what undo and redo reach.
    pub open: PartId,
    /// What was selected before. For undo and redo it is where the step itself left the selection,
    /// because nobody asks where the cursor has gone since. That may be in a draft that is not open.
    pub before: Spot,
    pub after: Spot,
    /// At least one, and all for the same part.
    pub commands: Vec<Command>,
}

impl Record {
    /// The part that it changes.
    pub fn part(&self) -> Option<PartId> {
        self.commands.first().map(Command::part)
    }

    /// For how many edits it counts where someone asks how much there is: one, and one more for about every
    /// 800 bytes that it holds. A thousand edits can be a few lines or a thousand novels.
    pub fn weight(&self) -> usize {
        let bytes = self.commands.iter().map(|command| match command {
            Command::InsertText { text, .. } => 100 + text.len(),
            Command::InsertParas { paras, .. } => {
                paras.iter().map(|para| 100 + para.text.len()).sum()
            }
            Command::DeleteParas { ids, .. } | Command::MoveParas { ids, .. } => 40 * ids.len(),
            Command::SetField { change, .. } => match change {
                FieldChange::Set(text) | FieldChange::Add { text, .. } => 100 + text.len(),
                FieldChange::Remove => 100,
            },
            Command::AddPart { fields, paras, .. } => {
                let paras = paras.iter().map(|para| 100 + para.text.len());
                100 + fields.size() + paras.sum::<usize>()
            }
            _ => 100,
        });
        1 + bytes.sum::<usize>() / 800
    }
}
