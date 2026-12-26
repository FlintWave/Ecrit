// SPDX-License-Identifier: GPL-3.0-or-later
//! Which paragraphs make a scene, and moving one whole.
//!
//! A scene is its heading with everything up to the next heading, and the ID of the heading names it. In a comic
//! the same goes for a page and for a panel, and a page has its panels with it. A section heading, such as that
//! of an act, ends a scene too. It is none itself, and stays where it is when scenes are moved past it.

use crate::command::{Command, Refusal};
use crate::document::Document;
use crate::ids::ParaId;
use crate::paragraph::ParaKind;

/// Where a scene goes. Its neighbors, and what it is dropped beside, are scenes of its own rank or a higher one:
/// a page never goes in between the panels of another page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    /// Above the one before it.
    Up,
    /// Below the one after it. A panel that is the last of its page becomes the first of the next page.
    Down,
    /// Directly above this one.
    Above(ParaId),
    /// Directly below this one. For a panel that is dropped below a page, this is above the first panel there.
    Below(ParaId),
}

/// A heading reaches down to the next one of its own rank or a higher one. The highest comes first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    Section,
    /// A scene, and a page of a comic.
    Scene,
    Panel,
}

fn rank(kind: ParaKind) -> Option<Rank> {
    match kind {
        ParaKind::Section(_) => Some(Rank::Section),
        ParaKind::SceneHeading | ParaKind::ComicPage => Some(Rank::Scene),
        ParaKind::ComicPanel => Some(Rank::Panel),
        ParaKind::Action
        | ParaKind::Character
        | ParaKind::Dialogue
        | ParaKind::Parenthetical
        | ParaKind::Transition
        | ParaKind::Lyric
        | ParaKind::Centered
        | ParaKind::Synopsis
        | ParaKind::Note
        | ParaKind::PageBreak
        | ParaKind::CutText => None,
    }
}

impl ParaKind {
    /// Whether a paragraph of this kind is the heading of a scene, a page or a panel.
    pub fn starts_scene(self) -> bool {
        rank(self).is_some_and(|rank| rank > Rank::Section)
    }
}

/// The scene, page or panel that a paragraph belongs to, or is the heading of. A paragraph of a panel belongs to the
/// panel. What stands before the first scene, or between the heading of an act and its first scene, belongs to none.
pub fn scene_of(document: &Document, para: ParaId) -> Result<Option<ParaId>, Refusal> {
    let row = document.row(para)?;
    let mut above = document.paragraphs()[..=row].iter().rev();
    let heading = above.find(|para| rank(para.kind).is_some());
    Ok(heading
        .filter(|para| para.kind.starts_scene())
        .map(|para| para.id))
}

/// The command that moves a scene. It is refused with [`Refusal::Nothing`] if the scenes would stand in the same order
/// as before, and if a panel would end up on no page although it is on one. So a scene that is dropped where it was does
/// not slip past the heading of an act, which a list of scenes does not show.
pub fn move_scene(document: &Document, scene: ParaId, to: To) -> Result<Command, Refusal> {
    let script = Script(document);
    let (start, own) = script.scene(scene)?;
    let end = script.end(start, own);
    let row = match to {
        To::Up => script.before(start, own).ok_or(Refusal::Nothing)?,
        To::Down => script.end(script.next(end, own).ok_or(Refusal::Nothing)?, own),
        To::Above(other) => match script.scene(other)? {
            (row, rank) if rank <= own => row,
            (row, _) => script.end(row, own),
        },
        To::Below(other) => script.end(script.scene(other)?.0, own),
    };
    let is_on_page = |row| script.before(row, Rank::Scene).is_some();
    if own == Rank::Panel && is_on_page(start) && !is_on_page(row) {
        return Err(Refusal::Nothing);
    }
    let passed = if row < start { row..start } else { end..row };
    let paras = document.paragraphs();
    if !paras
        .get(passed)
        .is_some_and(|passed| passed.iter().any(|para| para.kind.starts_scene()))
    {
        return Err(Refusal::Nothing);
    }
    Ok(Command::MoveParas {
        part: document.part(),
        ids: paras[start..end].iter().map(|para| para.id).collect(),
        after: row.checked_sub(1).map(|above| paras[above].id),
    })
}

struct Script<'a>(&'a Document);

impl Script<'_> {
    fn rank(&self, row: usize) -> Option<Rank> {
        rank(self.0.paragraphs()[row].kind)
    }

    /// The row and the rank of the heading of a scene.
    fn scene(&self, heading: ParaId) -> Result<(usize, Rank), Refusal> {
        let row = self.0.row(heading)?;
        let rank = self.rank(row).filter(|rank| *rank > Rank::Section);
        Ok((row, rank.ok_or(Refusal::NoScene)?))
    }

    /// The row after the last one that belongs to a heading, for a scene of this rank: the next heading that is
    /// not below that rank.
    fn end(&self, heading: usize, own: Rank) -> usize {
        let mut rows = heading + 1..self.0.paragraphs().len();
        let next = rows.find(|row| self.rank(*row).is_some_and(|rank| rank <= own));
        next.unwrap_or(self.0.paragraphs().len())
    }

    /// The first scene of this rank or a higher one from a row on.
    fn next(&self, from: usize, own: Rank) -> Option<usize> {
        let mut rows = from..self.0.paragraphs().len();
        rows.find(|row| self.is_beside(*row, own))
    }

    /// The last scene of this rank or a higher one above a row.
    fn before(&self, row: usize, own: Rank) -> Option<usize> {
        (0..row).rev().find(|row| self.is_beside(*row, own))
    }

    fn is_beside(&self, row: usize, own: Rank) -> bool {
        let rank = self.rank(row);
        rank.is_some_and(|rank| Rank::Section < rank && rank <= own)
    }
}
