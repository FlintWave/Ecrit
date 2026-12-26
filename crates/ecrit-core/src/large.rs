// SPDX-License-Identifier: GPL-3.0-or-later
//! Lists and texts in which finding a place, putting in and taking out costs little, however long they are and in
//! whatever order it is done.
//!
//! Between two edits a document is a plain list of paragraphs, because nothing is quicker to read, to copy and to type
//! in. But one edit can have a million changes, and if each of them passes over the whole script, that takes hours. So
//! an edit that has gone over all of it a few dozen times goes on with one of these, and they are plain again when it
//! is done. To make one takes about as long as those few dozen times did. So no edit takes much longer than its size
//! and that of the script say, whoever made it, and no limit on its size is needed.

use std::collections::HashMap;
use std::fmt::Debug;
use std::hash::Hash;
use std::sync::Arc;

use crate::ids::ParaId;
use crate::paragraph::Paragraph;
use crate::text::Before;

/// Something that a [`List`] finds by its name. No two in one list have the same.
pub(crate) trait Named {
    type Name: Eq + Hash + Debug;

    fn name(&self) -> Self::Name;

    fn is_called(&self, name: &Self::Name) -> bool;
}

impl Named for Arc<Paragraph> {
    type Name = ParaId;

    fn name(&self) -> ParaId {
        self.id
    }

    fn is_called(&self, name: &ParaId) -> bool {
        self.id == *name
    }
}

/// So many stand in a new block. One with more than twice as many is cut. It is small in the tests of this crate, so that
/// they come to every edge.
pub(crate) const BLOCK: usize = if cfg!(test) { 3 } else { 256 };

/// The places of a list in the order from one of them outward.
pub(crate) fn outward(from: usize, count: usize) -> impl Iterator<Item = usize> {
    let near = move |away| [from.wrapping_add(away), from.wrapping_sub(away)];
    (0..=count).flat_map(near).filter(move |at| *at < count)
}

/// A list in blocks, and for every name the block it is in. Finding a name or a row passes over the blocks and then over
/// one of them. Whatever is put in or taken out moves only what is in the same block.
#[derive(Debug)]
pub(crate) struct List<T: Named> {
    /// By number. One that is empty has nothing to do any more.
    blocks: Vec<Vec<T>>,
    /// The numbers of the blocks as they follow each other, each with how many are in it. None of them is empty, except
    /// when the whole list is.
    order: Vec<(usize, usize)>,
    block_of: HashMap<T::Name, usize>,
    /// Where the last search ended: a place in `order`, and how many stand before that block. The next one is mostly
    /// close to it.
    here: (usize, usize),
    length: usize,
}

impl<T: Named> List<T> {
    pub fn new(items: Vec<T>) -> Self {
        let mut list = Self {
            blocks: vec![vec![]],
            order: vec![(0, 0)],
            block_of: HashMap::with_capacity(items.len()),
            here: (0, 0),
            length: 0,
        };
        list.insert(0, items);
        list
    }

    pub fn into_items(mut self) -> Vec<T> {
        let mut items = Vec::with_capacity(self.length);
        for (number, _) in self.order {
            items.append(&mut self.blocks[number]);
        }
        items
    }

    pub fn len(&self) -> usize {
        self.length
    }

    pub fn holds(&self, name: &T::Name) -> bool {
        self.block_of.contains_key(name)
    }

    /// The row where a name stands.
    pub fn row_of(&mut self, name: &T::Name) -> Option<usize> {
        let number = *self.block_of.get(name)?;
        let mut places = outward(self.here.0, self.order.len());
        let place = places.find(|place| self.order[*place].0 == number)?;
        let (from, before) = self.here;
        let between = &self.order[place.min(from)..place.max(from)];
        let between: usize = between.iter().map(|(_, count)| count).sum();
        self.here = (
            place,
            if place < from {
                before - between
            } else {
                before + between
            },
        );
        let inner = self.blocks[number]
            .iter()
            .position(|item| item.is_called(name));
        Some(self.here.1 + inner?)
    }

    /// The place in `order` of the block that holds a row, and how many stand before it. The row behind the last one is
    /// in the last block.
    fn block_with(&self, row: usize) -> (usize, usize) {
        let (mut place, mut before) = self.here;
        while row < before {
            place -= 1;
            before -= self.order[place].1;
        }
        while row >= before + self.order[place].1 && place + 1 < self.order.len() {
            before += self.order[place].1;
            place += 1;
        }
        (place, before)
    }

    pub fn get(&self, row: usize) -> &T {
        let (place, before) = self.block_with(row);
        &self.blocks[self.order[place].0][row - before]
    }

    pub fn get_mut(&mut self, row: usize) -> &mut T {
        self.here = self.block_with(row);
        &mut self.blocks[self.order[self.here.0].0][row - self.here.1]
    }

    /// Everything from a row on.
    pub fn starting_at(&self, row: usize) -> impl Iterator<Item = &T> {
        let (place, before) = self.block_with(row);
        let blocks = self.order[place..]
            .iter()
            .flat_map(|(number, _)| &self.blocks[*number]);
        blocks.skip(row - before)
    }

    /// Puts these in, so that the first of them stands in this row.
    pub fn insert(&mut self, row: usize, items: Vec<T>) {
        self.here = self.block_with(row);
        let (place, before) = self.here;
        let (number, inner, count) = (self.order[place].0, row - before, items.len());
        self.length += count;
        let block = &mut self.blocks[number];
        block.splice(inner..inner, items);
        let mut pieces = vec![];
        while block.len() > 2 * BLOCK {
            pieces.push(block.split_off(block.len() - BLOCK));
        }
        if !pieces.is_empty() {
            block.shrink_to_fit();
        }
        let stay = block.len();
        for item in &block[inner.min(stay)..(inner + count).min(stay)] {
            self.block_of.insert(item.name(), number);
        }
        self.order[place].1 = stay;
        let mut new = Vec::with_capacity(pieces.len());
        for piece in pieces.into_iter().rev() {
            let number = self.blocks.len();
            for item in &piece {
                self.block_of.insert(item.name(), number);
            }
            new.push((number, piece.len()));
            self.blocks.push(piece);
        }
        self.order.splice(place + 1..place + 1, new);
    }

    /// Takes out so many from a row on. They have to be there.
    pub fn remove(&mut self, row: usize, count: usize) -> Vec<T> {
        let mut gone = Vec::with_capacity(count);
        let (place, before) = self.block_with(row);
        let (mut end, mut inner) = (place, row - before);
        while gone.len() < count {
            let (number, left) = &mut self.order[end];
            let block = &mut self.blocks[*number];
            let until = block.len().min(inner + count - gone.len());
            gone.extend(block.drain(inner..until));
            *left = block.len();
            if block.is_empty() {
                *block = vec![];
            }
            (end, inner) = (end + 1, 0);
        }
        for item in &gone {
            self.block_of.remove(&item.name());
        }
        self.length -= count;
        let left: Vec<_> = self.order[place..end].to_vec();
        let left = left.into_iter().filter(|(_, count)| *count > 0);
        self.order.splice(place..end, left);
        if self.order.is_empty() {
            self.order.push((self.blocks.len(), 0));
            self.blocks.push(vec![]);
        }
        // The blocks before this one are the same as they were.
        self.here = match place.checked_sub(1) {
            Some(above) if place == self.order.len() => (above, before - self.order[above].1),
            _ => (place, before),
        };
        gone
    }
}

/// A new piece of a text has so many bytes, or up to three less. One with more than twice as many is cut.
pub(crate) const PIECE: usize = if cfg!(test) { 9 } else { 8 << 10 };

/// The text of a very long paragraph in pieces, each with how much is in it.
#[derive(Debug)]
pub(crate) struct LongText {
    /// There is always one, and only that one may be empty.
    pieces: Vec<(String, Before)>,
    /// The place that was found last. The next one is mostly close to it.
    here: Spot,
    all: Before,
}

/// A place in a text that is in pieces.
#[derive(Clone, Copy, Debug, Default)]
struct Spot {
    piece: usize,
    /// What comes before that piece.
    before: Before,
    /// What comes before the place in the piece.
    inner: Before,
}

impl LongText {
    pub fn new(text: String) -> Self {
        let pieces = in_pieces(text);
        let all = pieces.iter().map(|(_, size)| *size);
        Self {
            all: all.fold(Before::default(), Before::and),
            pieces,
            here: Spot::default(),
        }
    }

    pub fn into_text(self) -> String {
        let mut text = String::with_capacity(self.all.bytes);
        for (piece, _) in self.pieces {
            text.push_str(&piece);
        }
        text
    }

    /// How much is in it.
    pub fn all(&self) -> Before {
        self.all
    }

    /// Goes to a place, or gives `None` when the text is shorter than that.
    fn go_to(&mut self, at: usize) -> Option<Spot> {
        if at > self.all.letters {
            return None;
        }
        let Spot {
            mut piece,
            mut before,
            mut inner,
        } = self.here;
        while at < before.letters {
            piece -= 1;
            before = before.without(self.pieces[piece].1);
            inner = Before::default();
        }
        while at > before.letters + self.pieces[piece].1.letters {
            before = before.and(self.pieces[piece].1);
            piece += 1;
            inner = Before::default();
        }
        let inner = inner.go_to(&self.pieces[piece].0, at - before.letters)?;
        self.here = Spot {
            piece,
            before,
            inner,
        };
        Some(self.here)
    }

    /// What comes before a place, or `None` when the text is shorter than that.
    pub fn find(&mut self, at: usize) -> Option<Before> {
        let Spot { before, inner, .. } = self.go_to(at)?;
        Some(before.and(inner))
    }

    /// Goes to a place that whoever changes the text has found before.
    fn is_at(&mut self, at: usize) -> Spot {
        self.go_to(at).expect("the place is there")
    }

    pub fn insert(&mut self, at: usize, text: &str) {
        let Spot {
            piece: n, inner, ..
        } = self.is_at(at);
        let new = Before::all_of(text);
        self.all = self.all.and(new);
        let (piece, size) = &mut self.pieces[n];
        piece.insert_str(inner.bytes, text);
        *size = size.and(new);
        if piece.len() > 2 * PIECE {
            let pieces = in_pieces(std::mem::take(piece));
            self.pieces.splice(n..=n, pieces);
            self.here.inner = Before::default();
        }
    }

    pub fn remove(&mut self, start: usize, end: usize) -> String {
        let last = self.is_at(end);
        let Spot {
            piece: first,
            inner: from,
            ..
        } = self.is_at(start);
        let gone = if first == last.piece {
            let (piece, size) = &mut self.pieces[first];
            *size = size.without(last.inner.without(from));
            piece.drain(from.bytes..last.inner.bytes).collect()
        } else {
            let (piece, size) = &mut self.pieces[first];
            let mut gone = piece.split_off(from.bytes);
            *size = from;
            for (piece, _) in self.pieces.drain(first + 1..last.piece) {
                gone.push_str(&piece);
            }
            let (piece, size) = &mut self.pieces[first + 1];
            gone.extend(piece.drain(..last.inner.bytes));
            *size = size.without(last.inner);
            gone
        };
        self.all = self.all.without(Before::all_of(&gone));
        self.mend(first);
        self.mend_above(first);
        gone
    }

    /// Everything from a place on becomes a text of its own. What is moved is the shorter side.
    pub fn split_off(&mut self, at: usize) -> Self {
        let Spot {
            piece: n,
            before,
            inner,
        } = self.is_at(at);
        let below = if n < self.pieces.len() / 2 {
            let mut below = std::mem::take(&mut self.pieces);
            self.pieces.extend(below.drain(..n));
            let (piece, size) = &mut below[0];
            *size = size.without(inner);
            let above = piece.drain(..inner.bytes).collect();
            self.pieces.push((above, inner));
            below
        } else {
            let (piece, size) = &mut self.pieces[n];
            let rest = (piece.split_off(inner.bytes), size.without(inner));
            *size = inner;
            let more = self.pieces.drain(n + 1..);
            [rest].into_iter().chain(more).collect()
        };
        let above = before.and(inner);
        let below = Self {
            pieces: below,
            here: Spot::default(),
            all: self.all.without(above),
        };
        self.all = above;
        below
    }

    pub fn append(&mut self, mut other: Self) {
        let seam = self.pieces.len() - 1;
        if self.pieces.len() < other.pieces.len() {
            other.pieces.splice(0..0, self.pieces.drain(..));
            self.pieces = other.pieces;
        } else {
            self.pieces.append(&mut other.pieces);
        }
        self.all = self.all.and(other.all);
        self.mend(seam);
        self.mend_above(seam);
    }

    /// Makes one of a piece and the next if they are small. So there are never many more than the text needs.
    fn mend(&mut self, n: usize) {
        let Some((next, _)) = self.pieces.get(n + 1) else {
            return;
        };
        if self.pieces[n].0.len() + next.len() > 2 * PIECE {
            return;
        }
        let (mut next, more) = self.pieces.remove(n + 1);
        let (piece, size) = &mut self.pieces[n];
        let here = &mut self.here;
        if here.piece == n + 1 {
            here.before = here.before.without(*size);
            here.inner = size.and(here.inner);
        }
        if here.piece > n {
            here.piece -= 1;
        }
        if piece.len() < next.len() {
            next.insert_str(0, piece);
            *piece = next;
        } else {
            piece.push_str(&next);
        }
        *size = size.and(more);
    }

    /// The same for a piece and the one before it.
    fn mend_above(&mut self, n: usize) {
        if let Some(above) = n.checked_sub(1) {
            self.mend(above);
        }
    }
}

fn in_pieces(text: String) -> Vec<(String, Before)> {
    let mut pieces = Vec::with_capacity(text.len() / PIECE + 1);
    let mut rest = text.as_str();
    while rest.len() > 2 * PIECE {
        let mut end = PIECE;
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        let (piece, more) = rest.split_at(end);
        pieces.push((piece.to_owned(), Before::all_of(piece)));
        rest = more;
    }
    pieces.push((rest.to_owned(), Before::all_of(rest)));
    pieces
}
