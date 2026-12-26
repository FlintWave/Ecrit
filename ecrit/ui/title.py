# SPDX-License-Identifier: GPL-3.0-or-later
"""The title of what is on the page, above it. It can be edited there.

Every letter goes to the core at once, as on the page. So the title is as safe as the words of the
script, and undo is that of the whole project.
"""

from __future__ import annotations

from typing import TYPE_CHECKING

from PySide6.QtCore import QEvent, QMimeData, QRect, Qt, QTimer, Signal
from PySide6.QtGui import (
    QFocusEvent,
    QFont,
    QGuiApplication,
    QInputMethodEvent,
    QKeyEvent,
    QPainter,
    QPaintEvent,
    QPalette,
    QPen,
    QResizeEvent,
    QTextCursor,
)
from PySide6.QtWidgets import QFrame, QHBoxLayout, QLabel, QPlainTextEdit, QTextEdit, QWidget

from ecrit._core import CoreRefusal
from ecrit.app.commands import BY_NAME, is_pressed
from ecrit.ui.guard import guarded
from ecrit.ui.page.places import units
from ecrit.ui.rows import mixed

if TYPE_CHECKING:
    from ecrit._core import Origin
    from ecrit.app.live import Change, LivePart
    from ecrit.ui.page import ScriptPage

NOTHING = "No title yet. Write it here."
MOST_LINES = 3
"""A title with more lines can be scrolled."""
_LINE, _BREAK = "\u2028", "\u2029"
"""How Qt writes the end of a line and of a paragraph."""
_Flag = Qt.TextInteractionFlag
_READING = _Flag.TextSelectableByMouse | _Flag.TextSelectableByKeyboard


@guarded
class TitleField(QPlainTextEdit):
    """One of the pages of the live project, which shows only the title of a part."""

    finished = Signal()
    """Enter was pressed, so the writer goes on to the page."""

    def __init__(self) -> None:
        # Qt sends events while it is being set up, so these have to be there first.
        self._part: LivePart | None = None
        self._page: ScriptPage | None = None
        super().__init__()
        self._known = ""
        """The title that the core has."""
        self._asking = self._is_composing = False
        self._composing_over: QTextCursor | None = None
        """What was selected when the writer began to compose, and is replaced by what comes."""
        self._origin: Origin = "typing"
        self._stood = 0
        self.setFrameShape(QFrame.Shape.NoFrame)
        self.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self.setUndoRedoEnabled(False)
        self.setTabChangesFocus(True)
        self.setPlaceholderText(NOTHING)
        self.setAccessibleDescription("Enter and Escape go to the page.")
        # Qt's own menu is not one of the window's. The window hears of the click instead.
        self.setContextMenuPolicy(Qt.ContextMenuPolicy.NoContextMenu)
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
        self.document().setDocumentMargin(4)
        palette = self.palette()
        grey = mixed(palette.color(QPalette.ColorRole.Text), palette.base().color(), 0.65)
        palette.setColor(QPalette.ColorRole.PlaceholderText, grey)
        self.setPalette(palette)
        self.textChanged.connect(self._written)
        self.cursorPositionChanged.connect(self._look_where)
        self.document().documentLayout().documentSizeChanged.connect(lambda _: self._fit_height())

    def set_part(self, part: LivePart, page: ScriptPage) -> None:
        """Shows the title of this part. The page tells the time, and where the cursor is, which
        undo gives back."""
        self.settle()
        self._part, self._page = part, page
        part.show_on(self)
        self._draw(part.title())
        self.moveCursor(QTextCursor.MoveOperation.End)

    def let_write(self, may: bool) -> None:
        self.setTextInteractionFlags(_Flag.TextEditorInteraction if may else _READING)

    @property
    def text(self) -> str:
        """With a line feed between its lines. Qt's own `toPlainText` would lose hard spaces."""
        return self.document().toRawText().replace(_BREAK, "\n").replace(_LINE, "\n")

    @property
    def is_behind(self) -> bool:
        """There are words here that a core which has failed did not take."""
        return self.text != self._known

    # What the live project tells

    def settle(self) -> None:
        """Finishes what is being composed."""
        if self._asking or not self._is_composing:
            return
        QGuiApplication.inputMethod().commit()
        if self._is_composing:
            QGuiApplication.inputMethod().reset()
        if self._is_composing:  # It has not answered, so what it was composing is dropped.
            self.inputMethodEvent(QInputMethodEvent())

    def follow(self, change: Change) -> None:
        if not self._asking and any(name.startswith("field_") for name, *_ in change.notices):
            self._draw(self._part.title())

    def _draw(self, title: str) -> None:
        """Shows another title. Only what differs is touched, and the cursor ends up behind it."""
        self._known, shown = title, self.text
        if title == shown:
            return
        same = _same(shown, title)
        rest = _same(shown[same:][::-1], title[same:][::-1])
        cursor = self.textCursor()
        cursor.setPosition(units(shown[:same]))
        cursor.setPosition(units(shown[: len(shown) - rest]), QTextCursor.MoveMode.KeepAnchor)
        cursor.insertText(title[same : len(title) - rest])
        self.setTextCursor(cursor)
        self._stood = self.textCursor().position()

    # What the writer does

    def _written(self) -> None:
        """Something was typed, pasted or erased."""
        origin, self._origin = self._origin, "typing"
        text = self.text
        if self._part is None or text == self._known:
            return
        self._stood = self.textCursor().position()
        self._asking = True
        try:
            self._page.finish()
            self._part.set_title(text, origin, self._page.clock(), *self._page.selected)
        except CoreRefusal as refusal:
            self._page.refused(refusal)
            if refusal.reason == "stopped":
                return  # No core has these words, but they can be copied from here.
        finally:
            self._asking = False
        self._known = self._part.title()
        if self._known != text:  # Not now, because Qt is still at work on it.
            QTimer.singleShot(0, self, lambda: self._draw(self._known))

    def _look_where(self) -> None:
        """If the writer has moved the cursor, what they type next is a new undo step."""
        position = self.textCursor().position()
        is_moved = position != self._stood or self.textCursor().hasSelection()
        if is_moved and self._part is not None and self.text == self._known:
            self._stood = position
            self._part.end_step()

    def inputMethodEvent(self, event: QInputMethodEvent) -> None:
        """What is selected stays until something is finished, so that giving up changes nothing. Qt
        would erase it with the first letter, while that is still being composed."""
        self._is_composing = bool(event.preeditString())
        is_finished = bool(event.commitString() or event.replacementLength())
        if self._composing_over is not None and (is_finished or not self._is_composing):
            super().inputMethodEvent(QInputMethodEvent())  # Takes away what was not finished.
            over, self._composing_over = self._composing_over, None
            self.setExtraSelections([])
            self.setTextCursor(over)
        elif self._is_composing and self.textCursor().hasSelection() and not is_finished:
            self._composing_over = self.textCursor()
            self._mark(self._composing_over)
            behind = self.textCursor()
            behind.setPosition(behind.selectionEnd())
            self.setTextCursor(behind)
        super().inputMethodEvent(event)

    def _mark(self, over: QTextCursor) -> None:
        """It looks selected, although the cursor is behind it."""
        marked = QTextEdit.ExtraSelection()
        marked.cursor = over
        marked.format.setBackground(self.palette().highlight())
        marked.format.setForeground(self.palette().highlightedText())
        self.setExtraSelections([marked])

    def focusOutEvent(self, event: QFocusEvent) -> None:
        self.settle()
        if self._part is not None:
            self._part.end_step()
        super().focusOutEvent(event)
        self.parentWidget().update()

    def focusInEvent(self, event: QFocusEvent) -> None:
        super().focusInEvent(event)
        self.parentWidget().update()

    def event(self, event: QEvent) -> bool:
        if event.type() == QEvent.Type.ShortcutOverride and any(
            is_pressed(name, event) for name in BY_NAME
        ):
            event.ignore()  # Undo and the others are commands of the window here.
            return False
        return super().event(event)

    def keyPressEvent(self, event: QKeyEvent) -> None:
        """Enter goes on to the page. With Shift it begins another line, as on the page."""
        is_enter = event.key() in (Qt.Key.Key_Return, Qt.Key.Key_Enter)
        if is_enter and not event.modifiers() & Qt.KeyboardModifier.ShiftModifier:
            self.finished.emit()
            event.accept()
        elif event.key() == Qt.Key.Key_Escape:
            event.ignore()
        else:
            super().keyPressEvent(event)

    # What the commands of the menu Edit find here

    @property
    def can_write(self) -> bool:
        return self._part is not None and not self.isReadOnly()

    @property
    def has_selection(self) -> bool:
        return self.textCursor().hasSelection()

    @property
    def can_paste(self) -> bool:
        return self.canPaste()

    def copy(self) -> None:
        words = self.textCursor().selectedText()
        QGuiApplication.clipboard().setText(words.replace(_BREAK, "\n").replace(_LINE, "\n"))

    def cut(self) -> None:
        self.copy()
        self.erase()

    def erase(self) -> None:
        self._origin = "menu"
        self.textCursor().removeSelectedText()
        self._origin = "typing"

    def insertFromMimeData(self, source: QMimeData) -> None:
        """Paste, the middle mouse button and dropping come through here."""
        self._origin = "paste"
        super().insertFromMimeData(source)
        self._origin = "typing"

    # How it looks

    def resizeEvent(self, event: QResizeEvent) -> None:
        super().resizeEvent(event)
        self._fit_height()

    def _fit_height(self) -> None:
        """As high as its lines. Qt counts the height of this kind of document in lines."""
        lines = max(1, round(self.document().size().height()))
        if self.document().isEmpty():
            lines = max(lines, self._lines_of_placeholder())
        bar = Qt.ScrollBarPolicy
        is_all = lines <= MOST_LINES
        self.setVerticalScrollBarPolicy(bar.ScrollBarAlwaysOff if is_all else bar.ScrollBarAlwaysOn)
        high = min(lines, MOST_LINES) * self.fontMetrics().lineSpacing()
        height = high + 2 * round(self.document().documentMargin())
        if height != self.height():
            self.setFixedHeight(height)

    def _lines_of_placeholder(self) -> int:
        width = self.viewport().width() - 2 * round(self.document().documentMargin())
        wrap = Qt.TextFlag.TextWordWrap
        box = self.fontMetrics().boundingRect(QRect(0, 0, max(1, width), 0), wrap, NOTHING)
        return round(box.height() / self.fontMetrics().lineSpacing())


@guarded
class TitleRow(QWidget):
    """The field with a word in front of it that says whose title this is."""

    def __init__(self) -> None:
        super().__init__()
        self.name = QLabel()
        self.name.setMargin(4)
        self.field = TitleField()
        layout = QHBoxLayout(self)
        layout.setContentsMargins(2, 2, 2, 2)  # For the frame.
        layout.addWidget(self.name, 0, Qt.AlignmentFlag.AlignTop)
        layout.addWidget(self.field, 1)

    def set_part(self, part: LivePart, page: ScriptPage, name: str) -> None:
        self.name.setText(name)
        self.field.setAccessibleName(name)
        self.field.set_part(part, page)

    def set_font(self, font: QFont) -> None:
        self.setFont(font)
        self.name.setFont(font)
        bold = QFont(font)
        bold.setBold(True)
        self.field.setFont(bold)
        self.field.document().setDefaultFont(bold)
        self.field._fit_height()

    def paintEvent(self, event: QPaintEvent) -> None:
        """A line around the field, and a thicker one while it has the keyboard."""
        super().paintEvent(event)
        painter, palette = QPainter(self), self.palette()
        around = self.field.geometry()
        if self.field.hasFocus():
            painter.setPen(QPen(palette.windowText(), 2))
            painter.drawRect(around.adjusted(-1, -1, 1, 1))
        else:
            grey = mixed(palette.windowText().color(), palette.window().color(), 0.6)
            painter.setPen(QPen(grey, 1))
            painter.drawRect(around.adjusted(-1, -1, 0, 0))


def _same(one: str, other: str) -> int:
    """How many letters are the same from the start."""
    pairs = zip(one, other, strict=False)
    return next((n for n, (a, b) in enumerate(pairs) if a != b), min(len(one), len(other)))
