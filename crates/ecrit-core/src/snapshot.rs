// SPDX-License-Identifier: GPL-3.0-or-later
//! A frozen view of the script, for work that must not hold up typing.

use std::sync::Arc;

use crate::document::Document;
use crate::ids::DraftId;
use crate::notice::Notice;
use crate::paragraph::Paragraph;

/// The script as it was at one version. It never changes, copies cheaply and can be read from any
/// thread. Paragraphs are shared with the live document, which copies one before changing it.
#[derive(Clone, Debug)]
pub struct Snapshot {
    draft: DraftId,
    version: u64,
    paras: Arc<[Arc<Paragraph>]>,
}

impl Snapshot {
    pub(crate) fn new(draft: DraftId, version: u64, paras: &[Arc<Paragraph>]) -> Self {
        Self {
            draft,
            version,
            paras: paras.into(),
        }
    }

    /// Brings a snapshot from just before an edit up to date, from the notices of that edit. While
    /// someone types this costs next to nothing, where a new snapshot goes through the whole script.
    pub fn follow(&mut self, document: &Document, notices: &[Notice]) {
        let changed_rows = notices.iter().map(|notice| match notice {
            Notice::TextInserted { para, .. }
            | Notice::TextDeleted { para, .. }
            | Notice::KindChanged { para, .. } => document.row(*para).ok(),
            _ => None,
        });
        let changed_rows: Option<Vec<usize>> = changed_rows.collect();
        // Paragraphs that came, went or moved, or somebody who still reads this one, need a new one.
        let (Some(rows), Some(paras)) = (changed_rows, Arc::get_mut(&mut self.paras)) else {
            *self = document.snapshot();
            return;
        };
        for row in rows {
            paras[row] = Arc::clone(&document.paragraphs()[row]);
        }
        self.version = document.version();
    }

    pub fn draft(&self) -> DraftId {
        self.draft
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn paragraphs(&self) -> &[Arc<Paragraph>] {
        &self.paras
    }
}
