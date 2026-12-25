// SPDX-License-Identifier: GPL-3.0-or-later
//! A script as it is compared: what each paragraph says, and which name and heading it stands under.

use super::likeness::{Dictionary, Saying};
use crate::paragraph::{ParaKind, Paragraph};

/// How many headings a paragraph can be under at once: a comic page and one of its panels.
pub(super) const DEPTHS: usize = 2;

#[derive(Debug, Default)]
pub(super) struct Script {
    pub says: Vec<Saying>,
    /// The name above each line of a speech.
    pub name_over: Vec<Option<usize>>,
    /// For each depth, the heading that a paragraph is under. A heading is under itself.
    pub under: [Vec<Option<usize>>; DEPTHS],
}

impl Script {
    pub fn read<'a>(
        paras: impl IntoIterator<Item = &'a Paragraph>,
        dictionary: &mut Dictionary,
    ) -> Self {
        let mut script = Self::default();
        let mut name = None;
        let mut headings = [None; DEPTHS];
        for (n, para) in paras.into_iter().enumerate() {
            let saying = dictionary.read(para);
            if let Some(depth) = saying.depth {
                headings[depth] = Some(n);
                headings[depth + 1..].fill(None);
            }
            // A note or cut text does not end a speech.
            match para.kind {
                ParaKind::Character => name = Some(n),
                ParaKind::Note | ParaKind::CutText => {}
                _ if saying.is_spoken() => {}
                _ => name = None,
            }
            script.name_over.push(name.filter(|_| saying.is_spoken()));
            for (depth, heading) in headings.into_iter().enumerate() {
                script.under[depth].push(heading);
            }
            script.says.push(saying);
        }
        script
    }

    pub fn len(&self) -> usize {
        self.says.len()
    }

    /// Everything that stands under this heading, and itself.
    pub fn part(&self, heading: usize) -> std::ops::Range<usize> {
        let depth = self.says[heading].depth.unwrap_or(0);
        let under = &self.under[depth][heading..];
        let count = under.iter().take_while(|over| **over == Some(heading));
        heading..heading + count.count()
    }
}
