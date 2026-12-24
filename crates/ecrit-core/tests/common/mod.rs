// SPDX-License-Identifier: GPL-3.0-or-later
//! Helpers shared by the tests. Each test program uses only some of them.
#![allow(dead_code)]

use std::sync::Arc;

use ecrit_core::{DraftId, Notice, ParaId, ParaKind, Paragraph, Place, Selection};

pub const DRAFT: DraftId = DraftId::from_u128(0xd);

/// A paragraph ID that is easy to recognize in a failure message.
pub fn id(number: u128) -> ParaId {
    ParaId::from_u128(number)
}

pub fn para(number: u128, kind: ParaKind, text: &str) -> Paragraph {
    Paragraph {
        id: id(number),
        kind,
        text: text.to_owned(),
    }
}

pub fn place(number: u128, at: usize) -> Place {
    Place {
        para: id(number),
        at,
    }
}

pub fn cursor(number: u128, at: usize) -> Selection {
    Selection::cursor(place(number, at))
}

/// Four short paragraphs. The third holds an emoji, an accent built from two code points and a flag.
pub fn small_script() -> Vec<Paragraph> {
    vec![
        para(1, ParaKind::SceneHeading, "INT. LIGHTHOUSE - NIGHT"),
        para(2, ParaKind::Character, "MARA"),
        para(3, ParaKind::Dialogue, "a😀e\u{301}🇨🇦z"),
        para(4, ParaKind::Action, "Rain."),
    ]
}

/// A script of `count` paragraphs with the mix and lengths of a screenplay.
pub fn long_script(count: usize) -> Vec<Paragraph> {
    (0..count)
        .map(|n| {
            let (kind, text) = match n % 5 {
                0 => (ParaKind::SceneHeading, "INT. LIGHTHOUSE - NIGHT"),
                1 => (
                    ParaKind::Action,
                    "The lamp turns. Mara counts the seconds between flashes, lips moving, one hand flat against the cold glass.",
                ),
                2 => (ParaKind::Character, "MARA"),
                3 => (ParaKind::Dialogue, "Nine. It was always nine. Who’s been up here?"),
                _ => (ParaKind::Action, "Nobody answers."),
            };
            para(n as u128 + 1, kind, text)
        })
        .collect()
}

pub fn plain(paras: &[Arc<Paragraph>]) -> Vec<Paragraph> {
    paras.iter().map(|p| p.as_ref().clone()).collect()
}

/// A copy of the script that learns of changes only from notices. It is written without any of the
/// core's own code, as the page will be.
#[derive(Clone, Debug, PartialEq)]
pub struct Mirror(pub Vec<Paragraph>);

impl Mirror {
    pub fn follow(&mut self, notices: &[Notice]) {
        for notice in notices {
            self.follow_one(notice);
        }
    }

    fn row(&self, id: ParaId) -> usize {
        let rows: Vec<usize> = (0..self.0.len()).filter(|&n| self.0[n].id == id).collect();
        assert_eq!(rows.len(), 1, "{id} must be in the copy exactly once");
        rows[0]
    }

    fn row_after(&self, after: Option<ParaId>) -> usize {
        after.map_or(0, |id| self.row(id) + 1)
    }

    fn take(&mut self, ids: &[ParaId]) -> Vec<Paragraph> {
        ids.iter()
            .map(|&id| {
                let row = self.row(id);
                self.0.remove(row)
            })
            .collect()
    }

    fn follow_one(&mut self, notice: &Notice) {
        match notice {
            Notice::TextInserted { para, at, text } => {
                let row = self.row(*para);
                let mut letters: Vec<char> = self.0[row].text.chars().collect();
                letters.splice(at..at, text.chars());
                self.0[row].text = letters.into_iter().collect();
            }
            Notice::TextDeleted { para, start, end } => {
                let row = self.row(*para);
                let mut letters: Vec<char> = self.0[row].text.chars().collect();
                letters.drain(start..end);
                self.0[row].text = letters.into_iter().collect();
            }
            Notice::Split { para, at, new } => {
                let row = self.row(*para);
                let letters: Vec<char> = self.0[row].text.chars().collect();
                let tail: String = letters[*at..].iter().collect();
                assert_eq!(new.text, tail, "the notice must carry the text that moved");
                self.0[row].text = letters[..*at].iter().collect();
                self.0.insert(row + 1, new.clone());
            }
            Notice::Joined { first, at, second } => {
                let row = self.row(*first);
                assert_eq!(self.0[row].text.chars().count(), *at);
                assert_eq!(self.0[row + 1].id, *second);
                let second = self.0.remove(row + 1);
                self.0[row].text.push_str(&second.text);
            }
            Notice::KindChanged { para, kind } => {
                let row = self.row(*para);
                self.0[row].kind = *kind;
            }
            Notice::ParasInserted { after, paras } => {
                let row = self.row_after(*after);
                self.0.splice(row..row, paras.iter().cloned());
            }
            Notice::ParasDeleted { ids } => {
                self.take(ids);
            }
            Notice::ParasMoved { ids, after } => {
                let moved = self.take(ids);
                let row = self.row_after(*after);
                self.0.splice(row..row, moved);
            }
        }
    }
}

/// SplitMix64: small, repeatable random numbers.
pub struct Random(pub u64);

impl Random {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number from 0 up to but not including `limit`.
    pub fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    pub fn one_in(&mut self, times: usize) -> bool {
        self.below(times) == 0
    }

    pub fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }
}
