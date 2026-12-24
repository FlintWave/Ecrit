// SPDX-License-Identifier: GPL-3.0-or-later
//! What changed. Following every notice in order turns a copy of the earlier script into the later one.

use crate::ids::ParaId;
use crate::paragraph::{ParaKind, Paragraph};

/// One change that has happened. Every command applied gives exactly one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    TextInserted {
        para: ParaId,
        at: usize,
        text: String,
    },
    TextDeleted {
        para: ParaId,
        start: usize,
        end: usize,
    },
    /// The text after `at` now stands in `new`, directly below `para`.
    Split {
        para: ParaId,
        at: usize,
        new: Paragraph,
    },
    /// The text of `second` now follows the first `at` code points of `first`. `second` is gone.
    Joined {
        first: ParaId,
        at: usize,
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
}
