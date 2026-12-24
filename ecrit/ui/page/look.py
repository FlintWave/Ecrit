# SPDX-License-Identifier: GPL-3.0-or-later
"""How each kind of paragraph looks, and what it is called. Plain on purpose for now."""

import re
from functools import cache

from PySide6.QtCore import Qt
from PySide6.QtGui import QFont, QFontMetricsF, QTextBlock, QTextBlockFormat, QTextCharFormat

KINDS = (
    *("scene_heading", "action", "character", "dialogue", "parenthetical", "transition"),
    *("lyric", "centered", "section_1", "section_2", "section_3", "synopsis", "note"),
    *("page_break", "cut_text", "comic_page", "comic_panel"),
)
"""The kinds to choose from. Sections can be deeper, but nobody needs that in a list."""

KIND = 0x100001
"""The property of a block's format that holds its kind. Numbers from 0x100000 are free to use."""

# How far a kind stands in from the left and the right, in letters.
_INDENTS = {
    "character": (22, 0),
    "dialogue": (11, 13),
    "parenthetical": (16, 18),
    "lyric": (11, 13),
}
_ALIGNMENTS = {
    "transition": Qt.AlignmentFlag.AlignRight,
    "centered": Qt.AlignmentFlag.AlignHCenter,
    "page_break": Qt.AlignmentFlag.AlignHCenter,
}
_SECTION = re.compile("section_(0|[1-9][0-9]{0,2})")
_CAPITALS = {"scene_heading", "character", "transition", "comic_page"}
_BOLD = {"scene_heading", "section", "comic_page", "comic_panel"}
_ITALIC = {"lyric", "synopsis", "note"}
_NO_SPACE_ABOVE = {"dialogue", "parenthetical", "lyric"}


def is_kind(kind: str) -> bool:
    """Whether there is such a kind. A section can be up to 255 deep."""
    section = _SECTION.fullmatch(kind)
    return int(section[1]) <= 255 if section else kind in KINDS


def name_of(kind: str) -> str:
    """What a kind is called, on screen and by a screen reader."""
    return kind.replace("_", " ").title()


class Look:
    """The formats of every kind for one font. Every distance grows with the font."""

    def __init__(self, font: QFont) -> None:
        metrics = QFontMetricsF(font)
        self._letter = metrics.horizontalAdvance("0")
        self._line = metrics.lineSpacing()
        self.block = cache(self._block)
        self.letters = cache(self._letters)

    def _block(self, kind: str) -> QTextBlockFormat:
        left, right = _INDENTS.get(kind, (0, 0))
        look = QTextBlockFormat()
        look.setProperty(KIND, kind)
        look.setLeftMargin(left * self._letter)
        look.setRightMargin(right * self._letter)
        look.setTopMargin(0 if kind in _NO_SPACE_ABOVE else self._line)
        look.setAlignment(_ALIGNMENTS.get(kind, Qt.AlignmentFlag.AlignLeft))
        return look

    def _letters(self, kind: str) -> QTextCharFormat:
        family = "section" if kind.startswith("section_") else kind
        look = QTextCharFormat()
        if family in _CAPITALS:
            look.setFontCapitalization(QFont.Capitalization.AllUppercase)
        if family in _BOLD:
            look.setFontWeight(QFont.Weight.Bold)
        if family in _ITALIC:
            look.setFontItalic(True)
        if family == "cut_text":
            look.setFontStrikeOut(True)
        return look

    def fits(self, block: QTextBlock, kind: str) -> bool:
        """Whether a paragraph on the page looks exactly as its kind should."""
        letters = self.letters(kind)
        if block.blockFormat() != self.block(kind) or block.charFormat() != letters:
            return False
        piece = block.begin()
        while not piece.atEnd():
            if piece.fragment().charFormat() != letters:
                return False
            piece += 1
        return True


def kind_of(block: QTextBlock) -> str:
    """The kind a paragraph on the page is drawn as. Empty if something else put it there."""
    return block.blockFormat().property(KIND) or ""
