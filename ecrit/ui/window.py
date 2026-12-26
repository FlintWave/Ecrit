# SPDX-License-Identifier: GPL-3.0-or-later
"""The plain window: the menus, the message row, the page with its title above it and the lists of
scenes and documents beside it, and below them a line on the history and the word count."""

from __future__ import annotations

from collections.abc import Callable
from typing import TYPE_CHECKING

from PySide6.QtCore import QByteArray, QEvent, QObject, QPoint, QSize, Qt
from PySide6.QtGui import QCloseEvent, QContextMenuEvent, QKeyEvent, QResizeEvent
from PySide6.QtWidgets import QApplication, QHBoxLayout, QMenu, QMenuBar, QVBoxLayout, QWidget
from shiboken6 import isValid

from ecrit.ui.documents import DocumentList
from ecrit.ui.guard import guarded
from ecrit.ui.messages import MessageRow, Words
from ecrit.ui.page import ScriptPage
from ecrit.ui.scenes import SceneList
from ecrit.ui.title import TitleField, TitleRow
from ecrit.ui.word_count import WordCount

if TYPE_CHECKING:
    from ecrit.ui.controls import Controls

TEXT_SIZE = 16
"""In pixels, at 100 percent."""
SIZE = 1000, 900
"""For the first time, if the screen has room for it."""
SPACE = 12
MESSAGES = 0.4
"""They get at most so much of the height of the window."""
DOCUMENTS = 0.25
"""The same for the rows of the list of documents. The scenes get the rest."""
LETTERS_ACROSS = 16
"""The width of the lists beside the page, in heights of their letters."""
_NO_LIMIT = 16_777_215
"""What Qt takes for a width without a limit."""


@guarded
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
        self.scenes, self.documents = SceneList(controls), DocumentList(controls)
        self.has_scenes = self._has_page = True
        self.is_list_alone = False
        """The lists stand in place of the page, because there is no room for both."""
        self._lists = QWidget()
        lists = QVBoxLayout(self._lists)
        lists.setContentsMargins(0, 0, 0, 0)
        lists.setSpacing(SPACE)
        lists.addWidget(self.scenes, 1)
        lists.addWidget(self.documents)
        lists.addStretch(0)
        self.title = TitleRow()
        self.page = ScriptPage()
        # Tab is for writing there. If it led to the page, it would not lead away from it.
        self.page.setFocusPolicy(Qt.FocusPolicy.ClickFocus)
        self.page.installEventFilter(self)
        self.line = Words()
        self.count = WordCount()
        self._place: ScriptPage | TitleField | Words = self.page
        QApplication.instance().focusChanged.connect(self._focus_changed)
        self.messages.focus_left.connect(self._focus_left)
        self.messages.changed.connect(self._make_room)
        self.scenes.focus_left.connect(self.show_page)
        self.title.field.finished.connect(self.show_page)
        self.page.menu_asked.connect(self._show_menu)
        middle = QHBoxLayout()
        middle.setSpacing(SPACE)
        middle.addWidget(self._lists)
        self._sheet = QWidget()
        sheet = QVBoxLayout(self._sheet)
        sheet.setContentsMargins(0, 0, 0, 0)
        sheet.setSpacing(SPACE // 2)
        sheet.addWidget(self.title)
        sheet.addWidget(self.page, 1)
        middle.addWidget(self._sheet, 1)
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
        self.set_text_size(100)

    def show_no_page(self) -> None:
        """There is no script to show, only what the messages say."""
        self._has_page = False
        self.take_away_scenes()
        self._sheet.hide()
        self.page.hide()  # Qt gives the keyboard to a page that is only hidden with the sheet.
        self.line.hide()
        self.count.hide()
        self.layout().addStretch(1)

    # How it looks and where it stands

    def come_back(self, size: tuple[int, int] | None, stood_at: str | None) -> None:
        """Gives the window the size and place that it had. If there is no such screen any more, or
        a smaller one, Qt puts it where it can be seen. If the screen is quite another one, Qt says
        no, and then only the size counts."""
        if self.restoreGeometry(QByteArray.fromBase64((stood_at or "").encode("ascii", "replace"))):
            return
        self.resize(QSize(*(size or SIZE)).boundedTo(self.screen().availableSize()))

    @property
    def usual_size(self) -> tuple[int, int]:
        """The one that it goes back to if it fills the screen now."""
        return self.normalGeometry().size().toTuple()

    @property
    def stands_at(self) -> str:
        """Where it stands and whether it fills the screen, in the words of Qt."""
        return self.saveGeometry().toBase64().toStdString()

    def set_text_size(self, percent: int) -> None:
        """Of everything in the window, also of the script."""
        pixels = round(TEXT_SIZE * percent / 100)
        menus = self.menu_bar.findChildren(QMenu)
        for widget in (self, self.menu_bar, *menus, self.page):
            font = widget.font()
            font.setPixelSize(pixels)
            widget.setFont(font)
        for own in (self.scenes, self.documents, self.title):
            own.set_font(self.font())
        self._make_room()

    # The page and the lists beside it

    def take_away_scenes(self) -> None:
        had_focus = self.scenes.isAncestorOf(QApplication.focusWidget())
        self.has_scenes = False
        self.scenes.hide()
        self._make_room()
        if had_focus:
            self.show_page()

    def go_to_scenes(self) -> None:
        self._go_to(self.scenes)

    def go_to_documents(self) -> None:
        self._go_to(self.documents)

    def _go_to(self, own: SceneList | DocumentList) -> None:
        """Gives the keyboard to a list. Without room for the lists beside the page they stand in
        place of the page, until the writer has chosen something or pressed Escape."""
        self.is_list_alone = self.is_list_alone or self._lists.isHidden()
        self._make_room()
        own.take_focus(Qt.FocusReason.ShortcutFocusReason)

    def go_to_title(self) -> None:
        self.is_list_alone = False
        self._make_room()
        self.title.field.setFocus(Qt.FocusReason.ShortcutFocusReason)

    @property
    def _first_list(self) -> SceneList | DocumentList:
        return self.scenes if self.has_scenes else self.documents

    def show_page(self) -> None:
        """Gives the keyboard to the page, which may have to come back for that."""
        self.is_list_alone = False
        self._make_room()
        self.page.setFocus(Qt.FocusReason.ShortcutFocusReason)

    def _make_room(self) -> None:
        """The page comes first. If its column does not have its whole width beside the list, there
        is only one of them. Messages get a part of the height, and all of it without a page."""
        sides = self.layout().contentsMargins()
        width = self.width() - sides.left() - sides.right()
        self.messages.fit(width, int(self.height() * (MESSAGES if self._has_page else 1)))
        beside = LETTERS_ACROSS * self.font().pixelSize()
        is_room = self._has_page and width - SPACE - beside >= self.page.whole_width()
        self.is_list_alone = self.is_list_alone and self._has_page and not is_room
        self._lists.setMinimumWidth(0 if self.is_list_alone else beside)
        self._lists.setMaximumWidth(_NO_LIMIT if self.is_list_alone else beside)
        self.documents.fit(int(self.height() * (DOCUMENTS if self.has_scenes else 1)))
        had_focus = self._lists.isAncestorOf(QApplication.focusWidget())
        self._lists.setVisible(is_room or self.is_list_alone)
        for own in (self._sheet, self.page):
            own.setVisible(self._has_page and not self.is_list_alone)
        if had_focus and self._lists.isHidden():
            self.page.setFocus()

    def resizeEvent(self, event: QResizeEvent) -> None:
        super().resizeEvent(event)
        self._make_room()

    def eventFilter(self, watched: QObject, event: QEvent) -> bool:
        if watched is self.page and event.type() == QEvent.Type.FocusIn:
            self.scenes.come_back()
            self.documents.come_back()
        return super().eventFilter(watched, event)

    # The words that the commands of the menu Edit are about

    @property
    def place(self) -> ScriptPage | TitleField | Words:
        """What had the keyboard last and has words in it, or else the page. A menu that is open
        does not count."""
        return self._place if isValid(self._place) else self.page

    def _focus_changed(self, _: QWidget | None, now: QWidget | None) -> None:
        if self.isAncestorOf(now) and not isinstance(now, QMenuBar):
            self._place = now if isinstance(now, Words | TitleField) else self.page

    def _focus_left(self) -> None:
        """Something that had the keyboard is gone."""
        if self.is_list_alone:
            self._first_list.take_focus(Qt.FocusReason.OtherFocusReason)
        elif not self._has_page:
            if self.messages.isVisible():
                self.messages.focus_first(Qt.FocusReason.OtherFocusReason)
        else:
            self.page.setFocus()

    def contextMenuEvent(self, event: QContextMenuEvent) -> None:
        """The page asks for its menu itself. This is for the words around it."""
        words = self.childAt(event.pos())
        if event.reason() == QContextMenuEvent.Reason.Keyboard:
            words = QApplication.focusWidget()
        if self.title.field.isAncestorOf(words):
            words = self.title.field
        if isinstance(words, Words | TitleField):
            words.setFocus(Qt.FocusReason.OtherFocusReason)
            self._show_menu(event.globalPos())

    def _show_menu(self, at: QPoint) -> None:
        menu = self._controls.menu("&Edit", self)
        menu.setAttribute(Qt.WidgetAttribute.WA_DeleteOnClose)
        menu.popup(at)

    def closeEvent(self, event: QCloseEvent) -> None:
        event.ignore()  # Should there be a mistake now, the window stays.
        if self._may_close():
            event.accept()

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
        lists, or else to the line. Tab goes around all of these from there. On the page it is kept
        for writing, so it cannot do this."""
        reason = Qt.FocusReason.ShortcutFocusReason
        if self._has_page and not self.page.hasFocus():
            self.show_page()
        elif self.messages.isVisible():
            self.messages.focus_first(reason)
        elif self._lists.isVisible():
            self._first_list.take_focus(reason)
        else:
            self.line.setFocus(reason)
