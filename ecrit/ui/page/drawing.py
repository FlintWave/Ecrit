# SPDX-License-Identifier: GPL-3.0-or-later
"""Draws the core's notices on the page. This is the only code that changes the text of the page."""

from __future__ import annotations

from collections.abc import Iterable, Sequence
from itertools import groupby
from typing import TYPE_CHECKING

from PySide6.QtGui import QTextBlock, QTextCursor

from ecrit.ui.page.look import Look, kind_of
from ecrit.ui.page.places import Places

if TYPE_CHECKING:
    from ecrit._core import Notice, Para, Place

_KEEP = QTextCursor.MoveMode.KeepAnchor
_BREAK = "\u2029"

FAR = 50
"""Qt lays out everything between the first and the last change of one edit block again. Changes
more than this many paragraphs apart get a block each, or moving one line across a long script would
take far longer than a key press may."""


class Drawing:
    """One round of changes. Use it with `with`, so that Qt lays the page out once at the end."""

    def __init__(self, places: Places, look: Look) -> None:
        self._places = places
        self._look = look
        self._pen = QTextCursor(places.document)
        self.row: int | None = None
        """Where the last change was. `None` while nothing on the page has changed."""
        self.carried: list[tuple[Place, bool]] = []
        """Places that go along with the words they stand at, and which of them go behind words
        that are put in right there."""

    def __enter__(self) -> Drawing:
        self._pen.beginEditBlock()
        return self

    def __exit__(self, *_: object) -> None:
        self._pen.endEditBlock()

    def follow(self, notices: Iterable[Notice]) -> None:
        """Positions in a notice are those at that moment, so the order matters."""
        ids = self._places.ids
        for notice in notices:
            if self.carried:
                self.carried = [
                    (self._places.carried(place, notice, after=after), after)
                    for place, after in self.carried
                ]
            match notice:
                case "text_inserted", para, at, text:
                    block = self._go(self._places.row(para))
                    self._pen.setPosition(block.position() + at)
                    self._pen.insertText(text, self._look.letters(kind_of(block)))
                case "text_deleted", para, start, end:
                    block = self._go(self._places.row(para))
                    self._erase(block.position() + start, block.position() + end)
                case "split", para, at, (new, kind, _):
                    row = self._places.row(para)
                    self._split(row, at, kind)
                    ids.insert(row + 1, new)
                case "joined", para, _, _:
                    row = self._places.row(para)
                    self._join(row)
                    del ids[row + 1]
                case "kind_changed", para, kind:
                    self.dress(self._go(self._places.row(para)), kind)
                case "paras_inserted", after, paras:
                    row = 0 if after is None else self._places.row(after) + 1
                    self.put(row, paras)
                case "paras_deleted", paras:
                    self.drop(self._places.row(paras[0]), len(paras))
                case "paras_moved", paras, after:
                    row = self._places.row(paras[0])
                    blocks = [self._places.block(row + n) for n in range(len(paras))]
                    moved = [
                        (para, kind_of(block), block.text())
                        for para, block in zip(paras, blocks, strict=True)
                    ]
                    self.drop(row, len(paras))
                    self.put(0 if after is None else self._places.row(after) + 1, moved)
                case (("field_set" | "field_added" | "field_removed"), *_):
                    pass  # The page shows the script. The title page is not on it.
                case _:
                    raise ValueError(f"The page does not know the notice {notice[0]!r}.")

    def put(self, row: int, paras: Sequence[Para]) -> None:
        """Puts new paragraphs in front of a row, or at the end."""
        self._places.ids[row:row] = [para for para, _, _ in paras]
        if row > 0:
            block = self._go(row - 1)
            self._pen.setPosition(block.position() + block.length() - 1)
        else:
            # The break goes in front of the first paragraph, and the empty one that this leaves
            # above it takes the first of the new ones.
            first = self._go(0)
            kind = kind_of(first)
            self._pen.setPosition(0)
            self._pen.insertBlock(self._look.block(kind), self._look.letters(kind))
            (_, kind, text), *paras = paras
            self.dress(self._places.block(0), kind)
            self._pen.setPosition(0)
            self._pen.insertText(text, self._look.letters(kind))
        for kind, run in groupby(paras, key=lambda para: para[1]):
            letters = self._look.letters(kind)
            self._pen.insertBlock(self._look.block(kind), letters)
            self._pen.insertText(_BREAK.join(text for _, _, text in run), letters)

    def drop(self, row: int, count: int) -> None:
        """Takes paragraphs out. At least one other has to be left."""
        del self._places.ids[row : row + count]
        first = self._go(row)
        below = self._places.block(row + count)
        if below.isValid():
            kind = kind_of(below)
            self._erase(first.position(), below.position())
        else:
            row -= 1
            above = first.previous()
            kind = kind_of(above)
            self._erase(above.position() + above.length() - 1, self._end())
        # Qt gives the paragraph that is left a mixture of both looks.
        self.dress(self._places.block(row), kind, letters=False)

    def dress(self, block: QTextBlock, kind: str, *, letters: bool = True) -> None:
        """Makes a paragraph look like its kind, with or without the letters in it."""
        look = self._look.letters(kind)
        self._pen.setPosition(block.position())
        self._pen.setBlockFormat(self._look.block(kind))
        self._pen.setBlockCharFormat(look)
        if letters and block.length() > 1:
            self._pen.setPosition(block.position() + block.length() - 1, _KEEP)
            self._pen.setCharFormat(look)

    def _split(self, row: int, at: int, kind: str) -> None:
        block = self._go(row)
        is_other = kind != kind_of(block)
        self._pen.setPosition(block.position() + at)
        self._pen.insertBlock(self._look.block(kind), self._look.letters(kind))
        if is_other:
            self.dress(self._places.block(row + 1), kind)

    def _join(self, row: int) -> None:
        block = self._go(row)
        kind = kind_of(block)
        is_other = kind != kind_of(block.next())
        end = block.position() + block.length()
        self._erase(end - 1, end)
        self.dress(self._places.block(row), kind, letters=is_other)

    def _erase(self, start: int, end: int) -> None:
        self._pen.setPosition(start)
        self._pen.setPosition(end, _KEEP)
        self._pen.removeSelectedText()

    def _end(self) -> int:
        return self._places.document.characterCount() - 1

    def _go(self, row: int) -> QTextBlock:
        """The block in a row, about to be changed."""
        if self.row is not None and abs(row - self.row) > FAR:
            self._pen.endEditBlock()
            self._pen.beginEditBlock()
        self.row = row
        return self._places.block(row)
