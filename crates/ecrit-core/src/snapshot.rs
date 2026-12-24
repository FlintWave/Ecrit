// SPDX-License-Identifier: GPL-3.0-or-later
//! A frozen view of the script, for work that must not hold up typing.

use std::sync::Arc;

use crate::ids::DraftId;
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
