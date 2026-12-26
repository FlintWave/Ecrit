# SPDX-License-Identifier: GPL-3.0-or-later
"""The plain window: the page, the message row above it, and a line below it."""

from __future__ import annotations

from collections.abc import Callable

from PySide6.QtCore import Qt
from PySide6.QtGui import QCloseEvent, QKeyEvent
from PySide6.QtWidgets import QVBoxLayout, QWidget

from ecrit.ui.messages import MessageRow, Words
from ecrit.ui.page import ScriptPage

TEXT_SIZE = 16


class Window(QWidget):
    def __init__(self, title: str, may_close: Callable[[], bool]) -> None:
        """`may_close` is asked whenever the window is about to close, whoever wants that. If it
        says no, the window stays."""
        super().__init__()
        self._may_close = may_close
        self.setWindowTitle(title)
        self.messages = MessageRow()
        self.page = ScriptPage()
        self.line = Words()
        self.messages.focus_left.connect(self.page.setFocus)
        for widget in (self, self.page):
            font = widget.font()
            font.setPixelSize(TEXT_SIZE)
            widget.setFont(font)

        layout = QVBoxLayout(self)
        layout.setSpacing(12)
        layout.addWidget(self.messages)
        layout.addWidget(self.page, 1)
        layout.addWidget(self.line)

    def show_no_page(self) -> None:
        """There is no script to show, only what the messages say."""
        self.page.hide()
        self.line.hide()
        self.layout().addStretch(1)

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
        """From the page to what stands around it and back. Tab is kept for writing, so it cannot do
        this."""
        reason = Qt.FocusReason.ShortcutFocusReason
        if self.page.isVisible() and not self.page.hasFocus():
            self.page.setFocus(reason)
        elif self.messages.isVisible():
            self.messages.focus_first(reason)
        else:
            self.line.setFocus(reason)
