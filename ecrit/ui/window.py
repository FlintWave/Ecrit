# SPDX-License-Identifier: GPL-3.0-or-later
"""The plain window: the menus, the message row, the page with the scenes beside it, and below them
a line on the history and the word count."""

from __future__ import annotations

from collections.abc import Callable
from typing import TYPE_CHECKING

from PySide6.QtCore import QEvent, QObject, QPoint, Qt
from PySide6.QtGui import QCloseEvent, QContextMenuEvent, QKeyEvent, QResizeEvent
from PySide6.QtWidgets import QApplication, QHBoxLayout, QMenu, QMenuBar, QVBoxLayout, QWidget
from shiboken6 import isValid

from ecrit.ui.messages import MessageRow, Words
from ecrit.ui.page import ScriptPage
from ecrit.ui.scenes import SceneList
from ecrit.ui.word_count import WordCount

if TYPE_CHECKING:
    from ecrit.ui.controls import Controls

TEXT_SIZE = 16
SPACE = 12


class Window(QWidget):
    def __init__(self, title: str, may_close: Callable[[], bool], controls: Controls) -> None:
        """`may_close` is asked whenever the window is about to close, whoever wants that. If it
        says no, the window stays."""
        super().__init__()
        self._may_close = may_close
        self._controls = controls
        self.setWindowTitle(title)
        self.menu_bar = controls.menu_bar(self)
        self.messages = MessageRow()
        self.scenes = SceneList(controls)
        self.has_scenes = self._has_page = True
        self.is_list_alone = False
        """The list stands in place of the page, because there is no room for both."""
        self.page = ScriptPage()
        # Tab is for writing there. If it led to the page, it would not lead away from it.
        self.page.setFocusPolicy(Qt.FocusPolicy.ClickFocus)
        self.page.installEventFilter(self)
        self.line = Words()
        self.count = WordCount()
        self._place: ScriptPage | Words = self.page
        QApplication.instance().focusChanged.connect(self._focus_changed)
        self.messages.focus_left.connect(self._focus_left)
        self.scenes.focus_left.connect(self.show_page)
        self.page.menu_asked.connect(self._show_menu)
        self._set_text_size(TEXT_SIZE)

        middle = QHBoxLayout()
        middle.setSpacing(SPACE)
        middle.addWidget(self.scenes)
        middle.addWidget(self.page, 1)
        layout = QVBoxLayout(self)
        layout.setSpacing(SPACE)
        layout.setMenuBar(self.menu_bar)
        layout.addWidget(self.messages)
        layout.addLayout(middle, 1)
        below = QHBoxLayout()
        below.setSpacing(SPACE)
        below.addWidget(self.line, 1)
        below.addWidget(self.count)
        layout.addLayout(below)

    def show_no_page(self) -> None:
        """There is no script to show, only what the messages say."""
        self._has_page = False
        self.take_away_scenes()
        self.page.hide()
        self.line.hide()
        self.count.hide()
        self.layout().addStretch(1)

    def _set_text_size(self, pixels: int) -> None:
        menus = self.menu_bar.findChildren(QMenu)
        for widget in (self, self.menu_bar, *menus, self.page):
            font = widget.font()
            font.setPixelSize(pixels)
            widget.setFont(font)
        self.scenes.set_font(self.font())

    # The page and the list beside it

    def take_away_scenes(self) -> None:
        self.has_scenes = False
        self._make_room()

    def go_to_scenes(self) -> None:
        """Gives the keyboard to the list. Without room for it beside the page it stands in place of
        the page, until the writer has chosen a scene or pressed Escape."""
        self.is_list_alone = self.is_list_alone or self.scenes.isHidden()
        self._make_room()
        self.scenes.take_focus(Qt.FocusReason.ShortcutFocusReason)

    def show_page(self) -> None:
        """Gives the keyboard to the page, which may have to come back for that."""
        self.is_list_alone = False
        self._make_room()
        self.page.setFocus(Qt.FocusReason.ShortcutFocusReason)

    def _make_room(self) -> None:
        """The page comes first. If its column does not have its whole width beside the list, there
        is only one of them."""
        sides = self.layout().contentsMargins()
        room = self.width() - sides.left() - sides.right() - SPACE - self.scenes.width_beside
        is_room = self.has_scenes and room >= self.page.whole_width()
        self.is_list_alone = self.is_list_alone and self.has_scenes and not is_room
        self.scenes.fill(self.is_list_alone)
        had_focus = self.scenes.isAncestorOf(QApplication.focusWidget())
        self.scenes.setVisible(is_room or self.is_list_alone)
        self.page.setVisible(self._has_page and not self.is_list_alone)
        if had_focus and self.scenes.isHidden():
            self.page.setFocus()

    def resizeEvent(self, event: QResizeEvent) -> None:
        super().resizeEvent(event)
        self._make_room()

    def eventFilter(self, watched: QObject, event: QEvent) -> bool:
        if watched is self.page and event.type() == QEvent.Type.FocusIn:
            self.scenes.come_back()
        return super().eventFilter(watched, event)

    # The words that the commands of the menu Edit are about

    @property
    def place(self) -> ScriptPage | Words:
        """What had the keyboard last and has words in it, or else the page. A menu that is open
        does not count."""
        return self._place if isValid(self._place) else self.page

    def _focus_changed(self, _: QWidget | None, now: QWidget | None) -> None:
        if self.isAncestorOf(now) and not isinstance(now, QMenuBar):
            self._place = now if isinstance(now, Words) else self.page

    def _focus_left(self) -> None:
        """Something that had the keyboard is gone."""
        if self.is_list_alone:
            self.scenes.take_focus(Qt.FocusReason.OtherFocusReason)
        else:
            self.page.setFocus()

    def contextMenuEvent(self, event: QContextMenuEvent) -> None:
        """The page asks for its menu itself. This is for the words around it."""
        words = self.childAt(event.pos())
        if event.reason() == QContextMenuEvent.Reason.Keyboard:
            words = QApplication.focusWidget()
        if isinstance(words, Words):
            words.setFocus(Qt.FocusReason.OtherFocusReason)
            self._show_menu(event.globalPos())

    def _show_menu(self, at: QPoint) -> None:
        menu = self._controls.menu("&Edit", self)
        menu.setAttribute(Qt.WidgetAttribute.WA_DeleteOnClose)
        menu.popup(at)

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
        if self._has_page and not self.page.hasFocus():
            self.show_page()
        elif self.messages.isVisible():
            self.messages.focus_first(reason)
        elif self.scenes.isVisible():
            self.scenes.take_focus(reason)
        else:
            self.line.setFocus(reason)
