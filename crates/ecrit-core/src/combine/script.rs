// SPDX-License-Identifier: GPL-3.0-or-later
//! Which name and heading each paragraph of a script stands under, and what it says.

use super::likeness::{Dictionary, Saying, depth_of, is_spoken};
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

/// How deep something stands in a script: a scene or a comic page, a panel, anything that stands by itself,
/// and what is said under a name.
pub(super) const SCENE: usize = 0;
pub(super) const BLOCK: usize = 2;
pub(super) const SPOKEN: usize = 3;
pub(super) const LEVELS: usize = 4;

pub(super) fn level_of(para: &Paragraph) -> usize {
    match depth_of(para) {
        Some(depth) => depth,
        None if is_spoken(para.kind) => SPOKEN,
        None => BLOCK,
    }
}

/// For something of each level that would stand right below a paragraph, the line it would be under. A
/// heading is under itself, and so is a name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Shelter([Option<usize>; LEVELS]);

impl Shelter {
    pub fn over(&self, level: usize) -> Option<usize> {
        self.0[level]
    }
}

/// `lines` names the paragraphs.
pub(super) fn shelters(paras: &[Paragraph], lines: &[usize]) -> Vec<Shelter> {
    let mut shelter = Shelter::default();
    let shelters = paras.iter().zip(lines).map(|(para, line)| {
        match para.kind {
            ParaKind::Character => shelter.0[SPOKEN] = Some(*line),
            ParaKind::Note | ParaKind::CutText => {}
            kind if is_spoken(kind) => {}
            _ => shelter.0[SPOKEN] = None,
        }
        if let Some(depth) = depth_of(para) {
            shelter.0[depth + 1..SPOKEN].fill(Some(*line));
        }
        shelter
    });
    shelters.collect()
}
