// SPDX-License-Identifier: GPL-3.0-or-later
//! The named changes a script can go through, why one is refused, and how each is recorded.

use std::fmt;

use crate::ids::{DraftId, ParaId, SessionId};
use crate::paragraph::{ParaKind, Paragraph, Place, Selection};

/// One change to the script. Nothing else can change it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    InsertText {
        draft: DraftId,
        at: Place,
        text: String,
    },
    /// Removes the code points from `start` up to but not including `end`.
    DeleteText {
        draft: DraftId,
        para: ParaId,
        start: usize,
        end: usize,
    },
    /// Moves the text after `at` into a new paragraph below.
    Split {
        draft: DraftId,
        at: Place,
        new_id: ParaId,
        new_kind: ParaKind,
    },
    /// Adds the second paragraph's text to the first, which keeps its ID and kind.
    Join {
        draft: DraftId,
        first: ParaId,
        second: ParaId,
    },
    ChangeKind {
        draft: DraftId,
        para: ParaId,
        kind: ParaKind,
    },
    /// Puts paragraphs after `after`, or first in the script when it is `None`.
    InsertParas {
        draft: DraftId,
        after: Option<ParaId>,
        paras: Vec<Paragraph>,
    },
    /// Removes neighboring paragraphs, named in the order they stand in.
    DeleteParas { draft: DraftId, ids: Vec<ParaId> },
    /// Moves neighboring paragraphs, named in the order they stand in, to just after `after`, or to
    /// the start of the script when it is `None`.
    MoveParas {
        draft: DraftId,
        ids: Vec<ParaId>,
        after: Option<ParaId>,
    },
}

impl Command {
    pub fn draft(&self) -> DraftId {
        match self {
            Self::InsertText { draft, .. }
            | Self::DeleteText { draft, .. }
            | Self::Split { draft, .. }
            | Self::Join { draft, .. }
            | Self::ChangeKind { draft, .. }
            | Self::InsertParas { draft, .. }
            | Self::DeleteParas { draft, .. }
            | Self::MoveParas { draft, .. } => *draft,
        }
    }
}

/// Why a command was not applied. A refused command, or group of commands, changes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    UnknownDraft,
    UnknownParagraph,
    /// A place past the end of a paragraph, or a range that ends before it starts.
    OutOfRange,
    /// A new paragraph would have the ID of another one.
    DuplicateId,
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
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnknownDraft => "That draft is not open.",
            Self::UnknownParagraph => "That paragraph is no longer in the script.",
            Self::OutOfRange => "That place is outside the text.",
            Self::DuplicateId => "A paragraph with that ID is already in the script.",
            Self::NotNeighbors => "Only a paragraph and the one right after it can be joined.",
            Self::NotTogether => "Those paragraphs are not next to each other.",
            Self::WouldEmpty => "A script must keep at least one paragraph.",
            Self::Nothing => "There is nothing to change.",
            Self::NotYet => "The older steps are still being read.",
            Self::BadText => "That text contains characters that a script cannot hold.",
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

/// One edit as it was applied, whole. Applying the commands of all records in order to the script the
/// session started with gives the script as it is now, and the records alone are enough to rebuild
/// every undo step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub format: u16,
    /// The session that made this record.
    pub session: SessionId,
    /// The place of this record in its session, from 0.
    pub seq: u64,
    /// The version of the script the edit was made to. Every command makes one new version.
    pub base: u64,
    pub origin: Origin,
    pub now_ms: u64,
    /// The undo step this belongs to. A record made by undo or redo names the step it takes back or
    /// repeats, and only its origin tells it from the step itself. An edit from outside that is not the
    /// writer's own belongs to none.
    pub step: Option<StepId>,
    /// What was selected before. For undo and redo it is where the step itself left the selection,
    /// because nobody asks where the cursor has gone since.
    pub before: Selection,
    pub after: Selection,
    pub commands: Vec<Command>,
}

impl Record {
    /// For how many edits it counts where someone asks how much there is: one, and one more for about every
    /// 800 bytes that it holds. A thousand edits can be a few lines or a thousand novels.
    pub fn weight(&self) -> usize {
        let bytes = self.commands.iter().map(|command| match command {
            Command::InsertText { text, .. } => 100 + text.len(),
            Command::InsertParas { paras, .. } => {
                paras.iter().map(|para| 100 + para.text.len()).sum()
            }
            Command::DeleteParas { ids, .. } | Command::MoveParas { ids, .. } => 40 * ids.len(),
            _ => 100,
        });
        1 + bytes.sum::<usize>() / 800
    }
}
