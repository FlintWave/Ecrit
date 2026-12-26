// SPDX-License-Identifier: GPL-3.0-or-later
//! A frozen view of a script or a plan document, for work that must not hold up typing.

use std::sync::Arc;

use crate::document::{Document, DocumentKind};
use crate::fields::Fields;
use crate::ids::PartId;
use crate::notice::Notice;
use crate::paragraph::Paragraph;

/// After an edit with more notices than this, a new snapshot takes no longer than looking for each of the paragraphs.
const MOST_NOTICES: usize = 100;

/// A document as it was at one version. It never changes, copies cheaply and can be read from any
/// thread. Paragraphs are shared with the live document, which copies one before changing it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    part: PartId,
    kind: DocumentKind,
    version: u64,
    fields: Fields,
    paras: Arc<[Arc<Paragraph>]>,
}

impl Snapshot {
    pub(crate) fn of(document: &Document) -> Self {
        Self {
            part: document.part(),
            kind: document.kind(),
            version: document.version(),
            fields: document.fields().clone(),
            paras: document.paragraphs().into(),
        }
    }

    /// Brings a snapshot from just before an edit up to date, from the notices of that edit. While
    /// someone types this costs next to nothing, where a new snapshot goes through the whole script.
    pub fn follow(&mut self, document: &Document, notices: &[Notice]) {
        if notices.len() > MOST_NOTICES {
            *self = document.snapshot();
            return;
        }
        let about_paras = |notice: &&Notice| !matches!(notice, Notice::FieldSet { .. });
        let changed_rows = notices
            .iter()
            .filter(about_paras)
            .map(|notice| match notice {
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
        self.fields = document.fields().clone();
    }

    pub fn part(&self) -> PartId {
        self.part
    }

    pub fn kind(&self) -> DocumentKind {
        self.kind
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn fields(&self) -> &Fields {
        &self.fields
    }

    pub fn paragraphs(&self) -> &[Arc<Paragraph>] {
        &self.paras
    }
}
