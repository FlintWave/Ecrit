# SPDX-License-Identifier: GPL-3.0-or-later
"""Lists beside the page, and how their rows look. One row is where the writer is."""

from __future__ import annotations

from math import ceil
from typing import TYPE_CHECKING

from PySide6.QtCore import QModelIndex, QPersistentModelIndex, QPointF, QSize, Qt, Signal
from PySide6.QtGui import (
    QColor,
    QFont,
    QFontMetrics,
    QKeyEvent,
    QPainter,
    QPen,
    QResizeEvent,
    QTextLayout,
    QTextOption,
)
from PySide6.QtWidgets import QListView, QStyledItemDelegate, QStyleOptionViewItem

from ecrit.app.sentences import shortened
from ecrit.ui.guard import guarded

if TYPE_CHECKING:
    from PySide6.QtCore import QAbstractItemModel

_Index = QModelIndex | QPersistentModelIndex

TINT = 0.2
"""So light that the words on it can still be read."""
_PAD = 6
_MARK = ">"
_LINES = QTextOption()
_LINES.setWrapMode(QTextOption.WrapMode.WrapAtWordBoundaryOrAnywhere)


class Row:
    """What stands in one row, by the ID of what it is about."""

    __slots__ = ("height", "id", "lines", "measured", "text")
    is_in_capitals = False
    steps_in = 1

    def __init__(self, own: str, text: str = "") -> None:
        self.id, self.text = own, text
        self.height, self.measured = 0, None
        self.lines: list[tuple[float, str]] = []
        """How it is drawn: each line, and how far below the upper edge its letters stand."""

    @property
    def shown(self) -> str:
        return shortened(self.text)


@guarded
class RowsView(QListView):
    chosen = Signal(str)
    """The writer wants to go there."""

    def __init__(self, model: QAbstractItemModel) -> None:
        """The model also has `here`, the ID of the row where the writer is, and gives with
        `row_at` the `Row` of an index and with `at` its ID, if there is one."""
        super().__init__()
        self.setModel(model)
        self._painter = _Painter(self)
        self.setItemDelegate(self._painter)
        self.setEditTriggers(self.EditTrigger.NoEditTriggers)
        self.setSelectionMode(self.SelectionMode.SingleSelection)
        self.setVerticalScrollMode(self.ScrollMode.ScrollPerPixel)
        self.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self.setVerticalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOn)
        self.setResizeMode(self.ResizeMode.Adjust)
        self.setFocusPolicy(Qt.FocusPolicy.TabFocus)
        self.clicked.connect(lambda index: self.chosen.emit(model.at(index)))

    def set_font(self, font: QFont) -> None:
        self._painter.set_font(font)
        self.scheduleDelayedItemsLayout()

    def resizeEvent(self, event: QResizeEvent) -> None:
        """Qt waits a tenth of a second before it lays the rows out for another width. Until then
        they would stand there with the height that they had."""
        super().resizeEvent(event)
        if event.size().width() != event.oldSize().width():
            self.scheduleDelayedItemsLayout()

    def keyPressEvent(self, event: QKeyEvent) -> None:
        held = event.modifiers() & ~Qt.KeyboardModifier.KeypadModifier
        if not held and event.key() in (Qt.Key.Key_Return, Qt.Key.Key_Enter):
            if (own := self.model().at(self.currentIndex())) is not None:
                self.chosen.emit(own)
            event.accept()
        else:
            super().keyPressEvent(event)


@guarded
class _Painter(QStyledItemDelegate):
    """Draws the rows. The one where the writer is stands out: it is tinted, has a line all around
    it, is bold and has a mark in front, so nobody has to see a color. The row that has the keyboard
    has a frame."""

    def __init__(self, view: RowsView) -> None:
        super().__init__(view)
        self._view = view
        self.set_font(view.font())

    def set_font(self, font: QFont) -> None:
        self._fonts: dict[tuple[bool, bool], QFont] = {}
        for is_bold in (False, True):
            for is_in_capitals in (False, True):
                own = QFont(font)
                own.setBold(is_bold)
                if is_in_capitals:
                    own.setCapitalization(QFont.Capitalization.AllUppercase)
                self._fonts[is_bold, is_in_capitals] = own
        self._mark = QFontMetrics(self._fonts[True, False]).horizontalAdvance(f"{_MARK} ")
        self._font_name = font.toString()

    def _left(self, row: Row) -> int:
        """Where the words begin."""
        return _PAD + row.steps_in * self._mark

    def sizeHint(self, _: QStyleOptionViewItem, index: _Index) -> QSize:
        own = self._view.model().row_at(index)
        width = self._view.viewport().width()
        measured = width, self._font_name, own.steps_in, own.is_in_capitals, own.text
        if own.measured != measured:
            # Bold letters are wider. The lines end where they have to for these, also while the
            # letters are not bold, so a row looks the same when the cursor comes and goes.
            font = self._fonts[True, own.is_in_capitals]
            own.lines, height = _broken(own.shown, font, width - self._left(own) - _PAD)
            own.height = height + 2 * _PAD
            own.measured = measured
        return QSize(width, own.height)

    def paint(self, painter: QPainter, option: QStyleOptionViewItem, index: _Index) -> None:
        model = self._view.model()
        own = model.row_at(index)
        is_here = own.id == model.here
        palette, row = self._view.palette(), option.rect
        painter.save()
        if is_here:
            painter.setPen(QPen(palette.highlight(), 1))
            painter.setBrush(mixed(palette.highlight().color(), palette.base().color(), TINT))
            painter.drawRect(row.adjusted(0, 0, -1, -1))
        painter.setBrush(Qt.BrushStyle.NoBrush)
        painter.setPen(QPen(palette.text(), 1))
        painter.setFont(self._fonts[is_here, own.is_in_capitals])
        self.sizeHint(option, index)
        for down, words in own.lines:
            painter.drawText(QPointF(row.left() + self._left(own), row.top() + _PAD + down), words)
        if is_here:
            painter.drawText(QPointF(row.left() + _PAD, row.top() + _PAD + own.lines[0][0]), _MARK)
        if index == self._view.currentIndex():
            if self._view.hasFocus():
                painter.setPen(QPen(palette.text(), 2))
                painter.drawRect(row.adjusted(1, 1, -1, -1))
            elif not is_here:  # What the buttons would move.
                painter.drawRect(row.adjusted(0, 0, -1, -1))
        painter.restore()


def _broken(words: str, font: QFont, width: int) -> tuple[list[tuple[float, str]], int]:
    """The words in lines of this width, each with the place its letters stand on, and the height of
    all of them. Only a word that is wider than that is broken itself."""
    layout = QTextLayout(words, font)
    layout.setTextOption(_LINES)
    lines, height = [], 0.0
    layout.beginLayout()
    while (line := layout.createLine()).isValid():
        line.setLineWidth(max(1, width))
        start = line.textStart()
        end = start + line.textLength()
        lines.append((height + line.ascent(), _units(words, start, end)))
        height += line.height()
    layout.endLayout()
    return lines, ceil(height)


def _units(words: str, start: int, end: int) -> str:
    """Qt counts an emoji as two."""
    return words.encode("utf-16-le")[2 * start : 2 * end].decode("utf-16-le")


def mixed(color: QColor, ground: QColor, share: float) -> QColor:
    """So much of a color on this ground."""
    pairs = zip(color.getRgb(), ground.getRgb(), strict=True)
    return QColor(*(round(share * one + (1 - share) * other) for one, other in pairs))
