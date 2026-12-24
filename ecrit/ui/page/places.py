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
    from ecrit._core import Place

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
        """The row of a paragraph. Edits come in clusters, so the last one found is tried first."""
        ids = self.ids
        for row in (self._near, self._near + 1, self._near - 1):
            if 0 <= row < len(ids) and ids[row] == para:
                break
        else:
            row = ids.index(para)
        self._near = row
        return row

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
