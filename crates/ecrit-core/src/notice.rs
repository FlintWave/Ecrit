// SPDX-License-Identifier: GPL-3.0-or-later
//! What changed. Following every notice in order turns a copy of the earlier part into the later one.

use crate::fields::FieldChange;
use crate::ids::{ParaId, PartId};
use crate::paragraph::{ParaKind, Paragraph};
use crate::snapshot::Snapshot;

/// One change to a part that has happened. Every command applied gives exactly one.
///
/// Positions count code points, as everywhere in the core. A listener that counts in UTF-16 adds
/// `wide_before`, the number of letters before the position that UTF-16 counts as two.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    TextInserted {
        para: ParaId,
        at: usize,
        wide_before: usize,
        text: String,
    },
    TextDeleted {
        para: ParaId,
        start: usize,
        end: usize,
        wide_before: usize,
        /// The same count for the text that was taken out.
        wide_inside: usize,
    },
    /// The text after `at` now stands in `new`, a paragraph of this kind directly below `para`. The text itself is not in
    /// here: the listener has it, and an edit can split a paragraph as long as a novel very many times.
    Split {
        para: ParaId,
        at: usize,
        wide_before: usize,
        new: ParaId,
        kind: ParaKind,
    },
    /// The text of `second` now follows the first `at` code points of `first`. `second` is gone.
    Joined {
        first: ParaId,
        at: usize,
        wide_before: usize,
        second: ParaId,
    },
    KindChanged {
        para: ParaId,
        kind: ParaKind,
    },
    ParasInserted {
        after: Option<ParaId>,
        paras: Vec<Paragraph>,
    },
    ParasDeleted {
        ids: Vec<ParaId>,
    },
    /// `ids` now stand directly after `after`, which is never one of them.
    ParasMoved {
        ids: Vec<ParaId>,
        after: Option<ParaId>,
    },
    /// The name is as it is written in the part, also where the command had other capitals.
    FieldSet {
        name: String,
        change: FieldChange,
    },
}

/// One change in a project that has happened. Every command applied gives exactly one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartNotice {
    Changed {
        part: PartId,
        notice: Notice,
    },
    /// This part is new.
    Added {
        part: Snapshot,
        copied_from: Option<PartId>,
    },
}
