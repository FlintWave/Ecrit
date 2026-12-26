// SPDX-License-Identifier: GPL-3.0-or-later
//! IDs for paragraphs that come from a file, which has none. Two computers that take in the same file
//! have to give the same ones, whatever system and version of the app they run.
//!
//! So this rule must never change. The hash is FNV-1a with 128 bits, as its authors define it at
//! <http://www.isthe.com/chongo/tech/comp/fnv/>, over these bytes:
//!
//! - for every paragraph of the file in order, the number of its kind from [`number_of`], its text in UTF-8
//!   and the byte 255, which no text has,
//! - then the row of the paragraph, counted from 0, as eight bytes with the lowest first.
//!
//! It is no protection against somebody who wants two paragraphs to have one ID. [`Taken`] sees to it that
//! the script stays sound even then.

use std::collections::HashSet;

use crate::ids::ParaId;
use crate::paragraph::{ParaKind, Paragraph};

const START: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

#[derive(Clone, Copy, Debug)]
struct Hash(u128);

impl Hash {
    fn of(bytes: &[u8]) -> Self {
        Self(START).and(bytes)
    }

    fn and(self, bytes: &[u8]) -> Self {
        let add = |hash: u128, byte: &u8| (hash ^ u128::from(*byte)).wrapping_mul(PRIME);
        Self(bytes.iter().fold(self.0, add))
    }

    fn id(self) -> ParaId {
        ParaId::from_u128(self.0)
    }
}

pub(super) fn number_of(kind: ParaKind) -> [u8; 2] {
    match kind {
        ParaKind::SceneHeading => [1, 0],
        ParaKind::Action => [2, 0],
        ParaKind::Character => [3, 0],
        ParaKind::Dialogue => [4, 0],
        ParaKind::Parenthetical => [5, 0],
        ParaKind::Transition => [6, 0],
        ParaKind::Lyric => [7, 0],
        ParaKind::Centered => [8, 0],
        ParaKind::Section(depth) => [9, depth],
        ParaKind::Synopsis => [10, 0],
        ParaKind::Note => [11, 0],
        ParaKind::PageBreak => [12, 0],
        ParaKind::CutText => [13, 0],
        ParaKind::ComicPage => [14, 0],
        ParaKind::ComicPanel => [15, 0],
    }
}

/// Gives every paragraph the ID that follows from the whole file and its row.
pub(super) fn from_contents(paras: &[Paragraph]) -> Vec<Paragraph> {
    let add = |hash: Hash, para: &Paragraph| {
        let hash = hash.and(&number_of(para.kind));
        hash.and(para.text.as_bytes()).and(&[255])
    };
    let file = paras.iter().fold(Hash::of(&[]), add);
    let paras = paras.iter().zip(0_u64..).map(|(para, row)| Paragraph {
        id: file.and(&row.to_le_bytes()).id(),
        ..para.clone()
    });
    paras.collect()
}

/// The ID of a paragraph that is made up from another one, such as a note below it.
pub(crate) fn made_for(para: ParaId, what: &str) -> ParaId {
    let hash = Hash::of(&para.as_u128().to_le_bytes());
    hash.and(what.as_bytes()).id()
}

/// The IDs that are given already.
#[derive(Debug, Default)]
pub(super) struct Taken(HashSet<ParaId>);

impl Taken {
    /// Gives this ID, or when it is taken another one that follows from it.
    pub fn give(&mut self, mut id: ParaId) -> ParaId {
        while !self.0.insert(id) {
            id = made_for(id, "again");
        }
        id
    }
}

impl FromIterator<ParaId> for Taken {
    fn from_iter<T: IntoIterator<Item = ParaId>>(ids: T) -> Self {
        Self(ids.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_is_the_one_its_authors_define() {
        let known = [
            ("", 0x6c62272e07bb014262b821756295c58d),
            ("a", 0xd228cb696f1a8caf78912b704e4a8964),
            ("ab", 0x08809544bbab1be95aa0733055b69a62),
            ("abc", 0xa68d622cec8b5822836dbc7977af7f3b),
        ];
        for (text, hash) in known {
            assert_eq!(Hash::of(text.as_bytes()).0, hash, "{text}");
        }
    }

    #[test]
    fn the_ids_of_a_file_never_change() {
        let para = |kind, text: &str| Paragraph {
            id: ParaId::random(),
            kind,
            text: text.to_owned(),
        };
        let file = [
            para(ParaKind::SceneHeading, "INT. CAFÉ - NIGHT"),
            para(ParaKind::Section(2), "窓"),
            para(ParaKind::Action, ""),
        ];
        let ids: Vec<String> = from_contents(&file)
            .iter()
            .map(|para| para.id.to_string())
            .collect();
        // Worked out by a few lines of Python from the rule above.
        let worked_out = [
            "1671984c1c494f14d18f33d863dff652",
            "59eac6b8b4494f1a12d087592763ea33",
            "8f7f3b72ec494f0a4f0c8cd6dcd80e90",
        ];
        assert_eq!(ids, worked_out);
        assert_eq!(
            made_for(ParaId::from_u128(7), "again").to_string(),
            "05281d3704da59188b8d53bc2db126ea"
        );
    }

    #[test]
    fn an_id_is_never_given_twice() {
        let id = ParaId::from_u128(7);
        let mut taken: Taken = [id].into_iter().collect();
        let (second, third) = (taken.give(id), taken.give(id));
        assert_eq!(second, made_for(id, "again"));
        assert_eq!(third, made_for(second, "again"));
        assert_eq!(taken.give(ParaId::from_u128(8)), ParaId::from_u128(8));
    }
}
