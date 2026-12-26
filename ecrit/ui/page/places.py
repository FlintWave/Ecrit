# SPDX-License-Identifier: GPL-3.0-or-later
"""Which paragraph of the script stands in which block of the page.

The core names a place by the ID of a paragraph and a position in it. Qt counts from the start of
the whole page. Both count in UTF-16 units.
"""

from __future__ import annotations

import re
from typing import TYPE_CHECKING

from PySide6.QtGui import QTextBlock, QTextDocument

if TYPE_CHECKING:
    from ecrit._core import Notice, Place

# A flag is two of these in a row.
_FLAG_HALVES = re.compile("[\U0001f1e6-\U0001f1ff]*$")


def units(text: str) -> int:
    """How long a text is, counted as Qt does."""
    return len(text.encode("utf-16-le")) // 2


def text_of(block: QTextBlock) -> str | None:
    """The text of a block. `None` if half an emoji is left in it, which Qt counts and Python does
    not see."""
    text = block.text()
    return text if block.length() - 1 == units(text) else None


def row_of(ids: list[str], para: str, near: int) -> int:
    """The row of a paragraph. Edits come in clusters, so it looks around the last row found first,
    and then further and further away. Otherwise an edit in every third paragraph of a long script
    would go over the whole script for each of them."""
    reach = 2
    while reach < len(ids):
        try:
            return ids.index(para, max(0, near - reach), near + reach)
        except ValueError:
            reach *= 16
    return ids.index(para)


class Places:
    """The ID of every block, in order. The list is kept in step by whoever draws on the page.

    It stands beside the document because Python objects kept inside one, as `QTextBlockUserData`,
    are freed by Qt while Python still uses them.
    """

    def __init__(self, document: QTextDocument) -> None:
        self.document = document
        self.ids: list[str] = []
        self._near = 0

    def row(self, para: str) -> int:
        self._near = row_of(self.ids, para, self._near)
        return self._near

    def block(self, row: int) -> QTextBlock:
        return self.document.findBlockByNumber(row)

    def position(self, place: Place) -> int:
        """Where a place is, counted from the start of the page."""
        para, at = place
        return self.block(self.row(para)).position() + at

    def at(self, position: int, *, after: bool = False) -> Place:
        """The place at a position, or beside the letter that the position is inside of."""
        position = self.beside(position, after=after)
        block = self.document.findBlock(position)
        return self.ids[block.blockNumber()], position - block.position()

    def carried(self, place: Place, notice: Notice, *, after: bool) -> Place:
        """Where a place is once this has happened. It has to be asked before that is drawn. A place
        stays with the words around it, wherever they go. `after` says that it goes behind words
        that are put in right there, and otherwise it stays in front of them."""
        para, at = place
        match notice:
            case "text_inserted", changed, start, text if changed == para:
                if start < at or (after and start == at):
                    return para, at + units(text)
            case "text_deleted", changed, start, end if changed == para and start < at:
                return para, max(start, at - (end - start))
            case "split", changed, start, (new, *_) if changed == para:
                if start < at or (after and start == at):
                    return new, at - start
            case "joined", first, length, second if second == para:
                return first, length + at
            case "paras_deleted", gone if para in gone:
                below = self.row(gone[-1]) + 1
                if below < len(self.ids):
                    return self.ids[below], 0
                above = self.row(gone[0]) - 1
                return self.ids[above], self.block(above).length() - 1
        return place

    def beside(self, position: int, *, after: bool) -> int:
        """The position itself, unless it is inside an emoji or a flag. Then it is the one in front
        of that, or after it. Qt gets only one case wrong: a flag that follows another emoji."""
        document = self.document
        position = max(0, min(position, document.characterCount() - 1))
        if "\udc00" <= document.characterAt(position) <= "\udfff":
            position += 1 if after else -1
        if document.characterAt(position) == "\ud83c" and self._is_inside_flag(position):
            position += 2 if after else -2
        return position

    def _is_inside_flag(self, position: int) -> bool:
        block = self.document.findBlock(position)
        units = block.text().encode("utf-16-le")
        at = 2 * (position - block.position())
        before, here = units[:at].decode("utf-16-le"), units[at : at + 4].decode("utf-16-le")
        halves = _FLAG_HALVES.search(before)
        return len(halves[0]) % 2 == 1 and _FLAG_HALVES.fullmatch(here) is not None
