# SPDX-License-Identifier: GPL-3.0-or-later
from collections.abc import Callable, Iterator, Sequence
from types import SimpleNamespace

import pytest
from PySide6.QtCore import QEvent, QMimeData, QObject, QPoint, QPointF, Qt
from PySide6.QtGui import (
    QAction,
    QDrag,
    QDragEnterEvent,
    QDragMoveEvent,
    QDropEvent,
    QInputMethodEvent,
    QKeyEvent,
    QKeySequence,
    QTextBlock,
    QTextCursor,
)
from PySide6.QtWidgets import QApplication

from ecrit._core import Project
from ecrit.app.live import LivePart, LiveProject
from ecrit.ui.controls import Controls
from ecrit.ui.page import ScriptPage, script_page
from ecrit.ui.page.look import KIND

Key = Qt.Key
Mod = Qt.KeyboardModifier
Action = Qt.DropAction


def formats(block: QTextBlock) -> tuple:
    """Everything about how a paragraph looks."""
    pieces = []
    piece = block.begin()
    while not piece.atEnd():
        look = piece.fragment().charFormat()
        if not pieces or pieces[-1] != look:
            pieces.append(look)
        piece += 1
    return block.blockFormat(), block.charFormat(), pieces


def blocks(page: ScriptPage) -> Iterator[QTextBlock]:
    block = page.document().begin()
    while block.isValid():
        yield block
        block = block.next()


class Writer:
    """Someone at the keyboard. Every way of changing the script goes through real events, and the
    page is compared with the core after each."""

    def __init__(self, page: ScriptPage, part: LivePart) -> None:
        self.page = page
        self.part = part
        self.now = 0
        page.clock = lambda: self.now

    def menu(self) -> list[QAction]:
        """What a right click offers. It is the menu Edit of the window."""
        window = SimpleNamespace(page=self.page, place=self.page, part=self.part)
        self.controls = Controls(window)
        self.open_menu = self.controls.menu("&Edit", self.page)
        self.open_menu.aboutToShow.emit()
        return [own for own in self.open_menu.actions() if not own.isSeparator()]

    # What is there

    @property
    def paras(self) -> list[tuple[str, str]]:
        return [(kind, text) for _, kind, text in self.part.paragraphs()]

    @property
    def texts(self) -> list[str]:
        return [text for _, _, text in self.part.paragraphs()]

    @property
    def ids(self) -> list[str]:
        return [para for para, _, _ in self.part.paragraphs()]

    @property
    def selection(self) -> tuple[int, int, int, int]:
        """The row and place of the anchor, then of the cursor."""
        cursor = self.page.textCursor()
        document = self.page.document()
        ends = []
        for position in (cursor.anchor(), cursor.position()):
            block = document.findBlock(position)
            ends += [block.blockNumber(), position - block.position()]
        return tuple(ends)

    def shown(self) -> list[tuple[str, str, str]]:
        rows = list(blocks(self.page))
        assert len(self.page.ids) == len(rows)
        for block in rows:  # Python does not see half a letter, but Qt counts it.
            assert block.length() - 1 == len(block.text().encode("utf-16-le")) // 2
        return [
            (para, block.blockFormat().property(KIND), block.text())
            for para, block in zip(self.page.ids, rows, strict=True)
        ]

    def check(self) -> None:
        """The page and the core hold the same script, and the next edit goes to the cursor."""
        assert self.shown() == self.part.paragraphs()
        cursor, page = self.page.textCursor(), self.page
        told = [page._places.position(place) for place in page._selected]
        assert told == [cursor.anchor(), cursor.position()]

    def check_look(self) -> None:
        """The page looks as if it had just been opened."""
        fresh = ScriptPage()
        fresh.setFont(self.page.font())
        fresh.resize(self.page.size())  # The width decides which of the two looks it has.
        fresh.set_part(self.part)
        for row, (old, new) in enumerate(zip(blocks(self.page), blocks(fresh), strict=True)):
            assert formats(old) == formats(new), f"row {row} looks different"
        self.part.live.leave(fresh)
        fresh.deleteLater()

    # What a writer does

    def place(self, row: int, at: int, to_row: int | None = None, to: int = 0) -> None:
        """Puts the cursor somewhere, or selects from there to a second place."""
        document = self.page.document()
        cursor = self.page.textCursor()
        cursor.setPosition(document.findBlockByNumber(row).position() + at)
        if to_row is not None:
            there = document.findBlockByNumber(to_row).position() + to
            cursor.setPosition(there, QTextCursor.MoveMode.KeepAnchor)
        self.page.setTextCursor(cursor)

    def select_all(self) -> None:
        self.press(Key.Key_A, Mod.ControlModifier)

    def press(self, key: Key, modifiers: Mod = Mod.NoModifier, text: str = "") -> bool:
        """Presses a key and says whether the page took it."""
        event = QKeyEvent(QEvent.Type.KeyPress, key, modifiers, text)
        QApplication.sendEvent(self.page, event)
        self.check()
        return event.isAccepted()

    def standard(self, key: QKeySequence.StandardKey) -> None:
        """Presses whatever this system uses for a standard command."""
        [first, *_] = QKeySequence.keyBindings(key)
        pressed = first[0]
        self.press(pressed.key(), pressed.keyboardModifiers())

    def type(self, text: str) -> None:
        for letter in text:
            if letter == "\n":
                self.press(Key.Key_Return, text="\r")
            else:
                self.press(Key(0), text=letter)

    def compose(
        self,
        preedit: str = "",
        commit: str = "",
        start: int = 0,
        length: int = 0,
        attributes: Sequence[QInputMethodEvent.Attribute] = (),
    ) -> None:
        """What an input method sends."""
        event = QInputMethodEvent(preedit, list(attributes))
        event.setCommitString(commit, start, length)
        QApplication.sendEvent(self.page, event)
        self.check()

    @property
    def composing(self) -> str:
        return "".join(block.layout().preeditAreaText() for block in blocks(self.page))

    def paste(self, text: str | None = None, *, html: str | None = None) -> None:
        mime = QMimeData()
        if text is not None:
            mime.setText(text)
        if html is not None:
            mime.setHtml(html)
        QApplication.clipboard().setMimeData(mime)
        self.standard(QKeySequence.StandardKey.Paste)

    def point(self, row: int, at: int) -> QPoint:
        """Where on the screen a place is. It has to be in view."""
        cursor = QTextCursor(self.page.document())
        cursor.setPosition(self.page.document().findBlockByNumber(row).position() + at)
        return self.page.cursorRect(cursor).center()

    def drop(
        self,
        row: int,
        at: int,
        mime: QMimeData | str,
        action: Action = Action.CopyAction,
    ) -> Action:
        """Drags something over the page and drops it. Gives what the page says it did with it."""
        if isinstance(mime, str):
            text, mime = mime, QMimeData()
            mime.setText(text)
        cursor = self.page.textCursor()
        self.page.setTextCursor(cursor)
        point = self.point(row, at)
        both = Action.CopyAction | Action.MoveAction
        held = Mod.ControlModifier if action == Action.CopyAction else Mod.NoModifier
        button = Qt.MouseButton.LeftButton
        viewport = self.page.viewport()
        for kind in (QDragEnterEvent, QDragMoveEvent):
            event = kind(QPointF(point), both, mime, button, held)
            event.setDropAction(action)
            QApplication.sendEvent(viewport, event)
        if not event.isAccepted():
            return Action.IgnoreAction
        event = QDropEvent(QPointF(point), both, mime, button, held)
        event.setDropAction(action)
        QApplication.sendEvent(viewport, event)
        self.check()
        return event.dropAction() if event.isAccepted() else Action.IgnoreAction

    def drag(self, finish: Callable[[QDrag], Action]) -> None:
        """Drags the selection with the mouse. `finish` stands in for the desktop: it gets what is
        dragged and gives what became of it."""
        self.page.carry = finish
        start = self.grip()
        assert start is not None, "no letter of the selection is in view"
        mouse = _Mouse(self.page)
        mouse.press(start)
        mouse.move(start + QPoint(40, 0))
        self.check()

    def grip(self) -> QPoint | None:
        """A point on a selected letter that is in view."""
        cursor = self.page.textCursor()
        probe = QTextCursor(cursor)
        for position in range(cursor.selectionStart(), min(cursor.selectionEnd(), 5_000)):
            probe.setPosition(position)
            point = self.page.cursorRect(probe).center() + QPoint(4, 0)
            is_letter = not probe.atBlockEnd() and probe.block().text()[0] != "\u2028"
            if is_letter and self.page.viewport().rect().contains(point):
                exact = Qt.HitTestAccuracy.ExactHit
                down = self.page.verticalScrollBar().value()
                layout = self.page.document().documentLayout()
                if layout.hitTest(QPointF(point + QPoint(0, down)), exact) in (
                    position,
                    position + 1,
                ):
                    return point
        return None

    def drag_to(self, row: int, at: int, action: Action = Action.MoveAction) -> None:
        """Drags the selection to another place on the page. Both have to be in view."""
        self.drag(lambda drag: self.drop(row, at, drag.mimeData(), action))


class _Mouse:
    def __init__(self, page: ScriptPage) -> None:
        self.page = page

    def _send(self, kind: QEvent.Type, at: QPoint, button: Qt.MouseButton, held: object) -> None:
        from PySide6.QtGui import QMouseEvent

        viewport = self.page.viewport()
        where = QPointF(at)
        everywhere = QPointF(viewport.mapToGlobal(at))
        event = QMouseEvent(kind, where, everywhere, button, held, Mod.NoModifier)
        QApplication.sendEvent(viewport, event)

    def press(self, at: QPoint, button: Qt.MouseButton = Qt.MouseButton.LeftButton) -> None:
        self._send(QEvent.Type.MouseButtonPress, at, button, button)

    def move(self, at: QPoint, held: Qt.MouseButton = Qt.MouseButton.LeftButton) -> None:
        self._send(QEvent.Type.MouseMove, at, Qt.MouseButton.NoButton, held)

    def release(self, at: QPoint, button: Qt.MouseButton = Qt.MouseButton.LeftButton) -> None:
        self._send(QEvent.Type.MouseButtonRelease, at, button, Qt.MouseButton.NoButton)

    def double_click(self, at: QPoint) -> None:
        left = Qt.MouseButton.LeftButton
        self.press(at)
        self.release(at)
        self._send(QEvent.Type.MouseButtonDblClick, at, left, left)

    def click(self, at: QPoint, button: Qt.MouseButton = Qt.MouseButton.LeftButton) -> None:
        self.press(at, button)
        self.release(at, button)


@pytest.fixture
def mouse() -> Callable[[Writer], _Mouse]:
    return lambda writer: _Mouse(writer.page)


@pytest.fixture
def live_part() -> Callable[..., LivePart]:
    """The draft of a new project with these paragraphs."""

    def start(paras: Sequence[tuple[str | None, str, str]]) -> LivePart:
        return LiveProject(Project(paras)).part()

    return start


@pytest.fixture
def open_page(
    qapp: QApplication, live_part: Callable[..., LivePart]
) -> Iterator[Callable[..., Writer]]:
    """Opens a page. Give it texts, which become action, or pairs of a kind and a text. Or give it a
    part of a project that is there already."""
    pages: list[ScriptPage] = []

    def start(
        *paras: str | tuple[str, str], show: bool = True, part: LivePart | None = None
    ) -> Writer:
        pairs = [("action", para) if isinstance(para, str) else para for para in paras]
        part = part or live_part([(None, kind, text) for kind, text in pairs])
        page = ScriptPage()
        page.resize(900, 700)
        page.set_part(part)
        if show:
            page.show()
            page.setFocus()
            qapp.processEvents()
        pages.append(page)
        writer = Writer(page, part)
        writer.check()
        return writer

    yield start
    # Something made in Python must not be left in the clipboard when Python shuts down.
    qapp.clipboard().clear()
    for page in pages:
        page.close()
        page.deleteLater()
    qapp.sendPostedEvents(None, QEvent.Type.DeferredDelete)


class InputMethod:
    """Finishes at once when the page asks it to, as real ones do. The offscreen system has none."""

    def __init__(self) -> None:
        self.page: ScriptPage | None = None
        self.unfinished = ""
        self.finishes = True

    def compose(self, writer: Writer, letters: str) -> None:
        self.page, self.unfinished = writer.page, letters
        writer.compose(letters)

    def commit(self) -> None:
        letters, self.unfinished = self.unfinished, ""
        if self.finishes and letters:
            event = QInputMethodEvent("", [])
            event.setCommitString(letters)
            QApplication.sendEvent(self.page, event)
        else:
            self.unfinished = letters

    def reset(self) -> None:
        self.unfinished = ""


@pytest.fixture
def input_method(monkeypatch: pytest.MonkeyPatch) -> InputMethod:
    method = InputMethod()

    class Application:
        clipboard = staticmethod(QApplication.clipboard)
        inputMethod = staticmethod(lambda: method)

    monkeypatch.setattr(script_page, "QGuiApplication", Application)
    return method


@pytest.fixture
def signals() -> Callable[[QObject, str], list]:
    """Collects what a signal sends."""

    def listen(sender: QObject, name: str) -> list:
        heard: list = []
        getattr(sender, name).connect(lambda *values: heard.append(values))
        return heard

    return listen
