# SPDX-License-Identifier: GPL-3.0-or-later
"""The message row: what needs the attention of the writer. It is not there when nothing does."""

from __future__ import annotations

from collections.abc import Callable, Sequence

from PySide6.QtCore import QEvent, QObject, Qt, QTimer, Signal
from PySide6.QtGui import (
    QAccessible,
    QAccessibleAnnouncementEvent,
    QGuiApplication,
    QPainter,
    QPaintEvent,
    QPen,
)
from PySide6.QtWidgets import (
    QApplication,
    QFrame,
    QHBoxLayout,
    QLabel,
    QPushButton,
    QVBoxLayout,
    QWidget,
)

type Button = tuple[str, Callable[[], object]]


class MessageRow(QWidget):
    """Messages below each other, the newest at the end. Each stays until it is taken back or the
    writer has dealt with it, and is read out by screen readers when it comes."""

    shown = Signal(str)
    """The message with this key has been painted, so somebody can read it now."""
    focus_left = Signal()
    """The message that had the keyboard is gone, so something else has to take it."""

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._messages: dict[str, _Message] = {}
        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(8)
        self.hide()

    def tell(self, key: str, text: str, buttons: Sequence[Button] = ()) -> None:
        """Shows a message, in place of the one with the same key. One that is there already with
        the same words stays as it is, and nobody hears it twice."""
        before = self._messages.get(key)
        if before is not None and before.text == text:
            return
        self.take_back(key)
        message = _Message(text, buttons, self)
        message.painted.connect(lambda: self.shown.emit(key))
        self._messages[key] = message
        self.layout().addWidget(message)
        self.show()
        QAccessible.updateAccessibility(QAccessibleAnnouncementEvent(self, text))

    def take_back(self, key: str) -> None:
        message = self._messages.pop(key, None)
        if message is None:
            return
        had_focus = message.isAncestorOf(QApplication.focusWidget())
        self.layout().removeWidget(message)
        message.hide()
        message.deleteLater()
        self.setVisible(bool(self._messages))
        if had_focus:
            self.focus_left.emit()

    def focus_first(self, reason: Qt.FocusReason) -> None:
        """Gives the keyboard to the first message. Tab goes on from there."""
        next(iter(self._messages.values())).words.setFocus(reason)

    def text(self, key: str) -> str | None:
        message = self._messages.get(key)
        return None if message is None else message.text


class _Message(QFrame):
    painted = Signal()
    """For the first time."""

    def __init__(self, text: str, buttons: Sequence[Button], parent: QWidget) -> None:
        super().__init__(parent)
        self.text = text
        self.setFrameShape(QFrame.Shape.Box)
        self.words = Words(text)
        self.words.installEventFilter(self)
        layout = QHBoxLayout(self)
        layout.addWidget(self.words, 1)
        for name, act in buttons:
            layout.addWidget(button(name, act))

    def eventFilter(self, watched: QObject, event: QEvent) -> bool:
        if event.type() == QEvent.Type.Paint:
            watched.removeEventFilter(self)
            # Once it is on the screen, and not in the middle of painting.
            QTimer.singleShot(0, self, self.painted.emit)
        return super().eventFilter(watched, event)


class Words(QLabel):
    """Text that can be reached from the keyboard, so that it can be read again and copied. There is
    a frame around it then."""

    def __init__(self, text: str = "") -> None:
        super().__init__(text)
        # A path can look like HTML, and then half of it would not be seen.
        self.setTextFormat(Qt.TextFormat.PlainText)
        self.setWordWrap(True)
        self.setMinimumWidth(1)
        self.setMargin(4)
        self.setTextInteractionFlags(
            Qt.TextInteractionFlag.TextSelectableByMouse
            | Qt.TextInteractionFlag.TextSelectableByKeyboard
        )
        self.setFocusPolicy(Qt.FocusPolicy.TabFocus)
        # Qt's own menu is not one of the window's. The window hears of the click instead.
        self.setContextMenuPolicy(Qt.ContextMenuPolicy.NoContextMenu)

    # What the commands of the menu Edit find here

    can_write = can_paste = False

    @property
    def has_selection(self) -> bool:
        return self.hasSelectedText()

    def copy(self) -> None:
        QGuiApplication.clipboard().setText(self.selectedText())

    def selectAll(self) -> None:
        self.setSelection(0, len(self.text()))

    def paintEvent(self, event: QPaintEvent) -> None:
        super().paintEvent(event)
        if self.hasFocus():
            painter = QPainter(self)
            painter.setPen(QPen(self.palette().windowText(), 2))
            painter.drawRect(self.rect().adjusted(1, 1, -1, -1))


def button(name: str, act: Callable[[], object]) -> QPushButton:
    """A click on it does not take the keyboard away from the page. Tab still reaches it."""
    button = QPushButton(name)
    button.clicked.connect(lambda _: act())
    button.setFocusPolicy(Qt.FocusPolicy.TabFocus)
    button.setAutoDefault(True)  # Enter presses it too.
    return button
