# SPDX-License-Identifier: GPL-3.0-or-later
"""The plain window: the page, the scenes beside it, the message row above, and below it a line on
the history and the word count."""

from __future__ import annotations

from collections.abc import Callable

from PySide6.QtCore import QEvent, QObject, Qt
from PySide6.QtGui import QCloseEvent, QKeyEvent, QResizeEvent
from PySide6.QtWidgets import QApplication, QHBoxLayout, QVBoxLayout, QWidget

from ecrit.ui.messages import MessageRow, Words
from ecrit.ui.page import ScriptPage
from ecrit.ui.scenes import SceneList
from ecrit.ui.word_count import WordCount

TEXT_SIZE = 16
SPACE = 12


class Window(QWidget):
    def __init__(self, title: str, may_close: Callable[[], bool]) -> None:
        """`may_close` is asked whenever the window is about to close, whoever wants that. If it
        says no, the window stays."""
        super().__init__()
        self._may_close = may_close
        self.setWindowTitle(title)
        self.messages = MessageRow()
        self.scenes = SceneList()
        self._has_scenes = True
        self.page = ScriptPage()
        # Tab is for writing there. If it led to the page, it would not lead away from it.
        self.page.setFocusPolicy(Qt.FocusPolicy.ClickFocus)
        self.page.installEventFilter(self)
        self.line = Words()
        self.count = WordCount()
        self.messages.focus_left.connect(self.page.setFocus)
        self.scenes.focus_left.connect(self.page.setFocus)
        for widget in (self, self.page):
            font = widget.font()
            font.setPixelSize(TEXT_SIZE)
            widget.setFont(font)
        self.scenes.set_font(self.font())

        middle = QHBoxLayout()
        middle.setSpacing(SPACE)
        middle.addWidget(self.scenes)
        middle.addWidget(self.page, 1)
        layout = QVBoxLayout(self)
        layout.setSpacing(SPACE)
        layout.addWidget(self.messages)
        layout.addLayout(middle, 1)
        below = QHBoxLayout()
        below.setSpacing(SPACE)
        below.addWidget(self.line, 1)
        below.addWidget(self.count)
        layout.addLayout(below)

    def show_no_page(self) -> None:
        """There is no script to show, only what the messages say."""
        self.take_away_scenes()
        self.page.hide()
        self.line.hide()
        self.count.hide()
        self.layout().addStretch(1)

    def take_away_scenes(self) -> None:
        self._has_scenes = False
        self._make_room()

    def _make_room(self) -> None:
        """The page comes first. If its column does not have its whole width beside the list, there
        is no list."""
        sides = self.layout().contentsMargins()
        room = self.width() - sides.left() - sides.right() - SPACE - self.scenes.width()
        is_room = self._has_scenes and room >= self.page.whole_width()
        if self.scenes.isHidden() == is_room:
            had_focus = self.scenes.isAncestorOf(QApplication.focusWidget())
            self.scenes.setVisible(is_room)
            if had_focus:
                self.page.setFocus()

    def resizeEvent(self, event: QResizeEvent) -> None:
        super().resizeEvent(event)
        self._make_room()

    def eventFilter(self, watched: QObject, event: QEvent) -> bool:
        if watched is self.page and event.type() == QEvent.Type.FocusIn:
            self.scenes.come_back()
        return super().eventFilter(watched, event)

    def closeEvent(self, event: QCloseEvent) -> None:
        if self._may_close():
            event.accept()
        else:
            event.ignore()

    def keyPressEvent(self, event: QKeyEvent) -> None:
        """Escape comes here once the page has no use for it. A menu that is open takes it first.
        Holding it down does not go to and fro."""
        is_alone = event.modifiers() == Qt.KeyboardModifier.NoModifier
        if event.key() == Qt.Key.Key_Escape and is_alone and not event.isAutoRepeat():
            self._switch()
        else:
            super().keyPressEvent(event)

    def _switch(self) -> None:
        """From the page to what stands around it and back: to the first message, or else to the
        scenes, or else to the line. Tab goes around all of these from there. On the page it is kept
        for writing, so it cannot do this."""
        reason = Qt.FocusReason.ShortcutFocusReason
        if self.page.isVisible() and not self.page.hasFocus():
            self.page.setFocus(reason)
        elif self.messages.isVisible():
            self.messages.focus_first(reason)
        elif self.scenes.isVisible():
            self.scenes.take_focus(reason)
        else:
            self.line.setFocus(reason)
