# SPDX-License-Identifier: GPL-3.0-or-later
"""Which paragraph of the script stands in which block of the page.

The core names a place by the ID of a paragraph and a position in it. Qt counts from the start of
the whole page. Both count in UTF-16 units.
"""

from __future__ import annotations

from typing import TYPE_CHECKING

from PySide6.QtGui import QTextBlock, QTextDocument

if TYPE_CHECKING:
    from ecrit._core import Place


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
        """The place at a position. One in the middle of a letter that takes two units moves to the
        front of the letter, or to its end."""
        position = max(0, min(position, self.document.characterCount() - 1))
        if "\udc00" <= self.document.characterAt(position) <= "\udfff":
            position += 1 if after else -1
        block = self.document.findBlock(position)
        return self.ids[block.blockNumber()], position - block.position()
