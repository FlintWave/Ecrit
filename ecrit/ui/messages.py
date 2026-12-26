# SPDX-License-Identifier: GPL-3.0-or-later
"""The message row: what needs the attention of the writer. It is not there when nothing does."""

from __future__ import annotations

from collections.abc import Callable, Sequence

from PySide6.QtCore import QEvent, QObject, QSize, Qt, QTimer, Signal
from PySide6.QtGui import (
    QAccessible,
    QAccessibleAnnouncementEvent,
    QGuiApplication,
    QPainter,
    QPaintEvent,
    QPen,
    QResizeEvent,
)
from PySide6.QtWidgets import (
    QApplication,
    QFrame,
    QHBoxLayout,
    QLabel,
    QPushButton,
    QScrollArea,
    QSizePolicy,
    QVBoxLayout,
    QWidget,
)

from ecrit.ui.guard import guarded

type Button = tuple[str, Callable[[], object]]


@guarded
class MessageRow(QScrollArea):
    """Messages below each other, the newest at the end. Each stays until it is taken back or the
    writer has dealt with it, and is read out by screen readers when it comes. If there is no room
    for all of them, they can be scrolled, and the newest is in view."""

    shown = Signal(str)
    """The message with this key has been painted, so somebody can read it now."""
    changed = Signal()
    """There are more or fewer of them, so they need another height."""
    focus_left = Signal()
    """The message that had the keyboard is gone, so something else has to take it."""

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._messages: dict[str, _Message] = {}
        self.setFrameShape(QFrame.Shape.NoFrame)
        self.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self.setWidgetResizable(True)
        self.setFocusPolicy(Qt.FocusPolicy.NoFocus)  # What is in it can have the keyboard.
        self.setSizePolicy(QSizePolicy.Policy.Preferred, QSizePolicy.Policy.Maximum)
        self._height = 0
        inside = QWidget()
        self._rows = QVBoxLayout(inside)
        self._rows.setContentsMargins(0, 0, 0, 0)
        self._rows.setSpacing(8)
        self.setWidget(inside)
        self.hide()

    def fit(self, width: int, most: int) -> None:
        """Takes the height that the messages need, but not more than `most`."""
        needed = max(0, self._rows.totalHeightForWidth(width))
        if needed > most:
            bar = self.verticalScrollBar().sizeHint().width()
            needed = self._rows.totalHeightForWidth(width - bar)
        self._height = min(needed, most)
        self.updateGeometry()
        self._choose_bar()

    def _choose_bar(self) -> None:
        """Whether there is a scroll bar depends only on the room. Left to itself, Qt keeps one that
        was there for a moment, if the words need more lines beside it."""
        is_all = self._rows.totalHeightForWidth(self.width()) <= self.height()
        bar = Qt.ScrollBarPolicy
        self.setVerticalScrollBarPolicy(bar.ScrollBarAlwaysOff if is_all else bar.ScrollBarAlwaysOn)

    def resizeEvent(self, event: QResizeEvent) -> None:
        super().resizeEvent(event)
        self._choose_bar()

    def sizeHint(self) -> QSize:
        return QSize(super().sizeHint().width(), self._height)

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
        self._rows.addWidget(message)
        message.show()  # Qt would do that later, and until then it needs no room.
        self.show()
        self.changed.emit()
        QTimer.singleShot(0, message, lambda: self._show_newest(message))
        QAccessible.updateAccessibility(QAccessibleAnnouncementEvent(self, text))

    def take_back(self, key: str) -> None:
        message = self._messages.pop(key, None)
        if message is None:
            return
        had_focus = message.isAncestorOf(QApplication.focusWidget())
        self._rows.removeWidget(message)
        message.hide()
        message.deleteLater()
        self.setVisible(bool(self._messages))
        self.changed.emit()
        if had_focus:
            self.focus_left.emit()

    def focus_first(self, reason: Qt.FocusReason) -> None:
        """Gives the keyboard to the first message. Tab goes on from there."""
        first = next(iter(self._messages.values()))
        first.words.setFocus(reason)
        self._scroll_to(first)

    def _show_newest(self, message: QWidget) -> None:
        """Unless somebody is reading the others with the keyboard."""
        if not self.isAncestorOf(QApplication.focusWidget()):
            self._scroll_to(message)

    def _scroll_to(self, message: QWidget) -> None:
        # Otherwise Qt measures what is inside at the next turn of the event loop.
        QApplication.sendEvent(self.widget(), QEvent(QEvent.Type.LayoutRequest))
        self.verticalScrollBar().setValue(message.y())

    def text(self, key: str) -> str | None:
        message = self._messages.get(key)
        return None if message is None else message.text


@guarded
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
            # Beside the beginning of the words, or they are out of view if there are many words.
            layout.addWidget(button(name, act), 0, Qt.AlignmentFlag.AlignTop)

    def eventFilter(self, watched: QObject, event: QEvent) -> bool:
        if event.type() == QEvent.Type.Paint:
            watched.removeEventFilter(self)
            # Once it is on the screen, and not in the middle of painting.
            QTimer.singleShot(0, self, self.painted.emit)
        return super().eventFilter(watched, event)


@guarded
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
