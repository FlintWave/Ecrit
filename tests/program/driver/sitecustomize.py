# SPDX-License-Identifier: GPL-3.0-or-later
"""Sits at the keyboard of the program while a test tells it what to do.

Python loads this by itself when it starts, because the tests put this folder on its path. The
program knows nothing of it. A command comes in as a line of JSON, is carried out on the thread of
the window with real keys and clicks, and the answer says what the window shows then.
"""

import faulthandler
import importlib.machinery
import importlib.util
import json
import os
import sys
import threading
import time

import typist

HANG = 40
"""After so many seconds without an answer the program writes down where each of its threads is. The
test waits a little longer."""


def _use(file: str) -> None:
    """Has the program use another build of the core, one with a disk that obeys a test."""
    loader = importlib.machinery.ExtensionFileLoader("ecrit._core", file)
    spec = importlib.util.spec_from_file_location("ecrit._core", file, loader=loader)
    core = importlib.util.module_from_spec(spec)
    sys.modules["ecrit._core"] = core
    loader.exec_module(core)


faulthandler.dump_traceback_later(HANG)  # Until it has told what its window shows.
if file := os.environ.get("ECRIT_CORE_FOR_TESTS"):
    _use(file)

from PySide6.QtCore import QEvent, QObject, QPoint, Qt, QTimer, Signal  # noqa: E402
from PySide6.QtGui import QAction, QGuiApplication, QKeySequence, QWindow  # noqa: E402
from PySide6.QtTest import QTest  # noqa: E402
from PySide6.QtWidgets import (  # noqa: E402
    QApplication,
    QLabel,
    QMenu,
    QMenuBar,
    QPushButton,
    QTextEdit,
    QWidget,
)

from ecrit import _core as core  # noqa: E402
from ecrit.app import commands  # noqa: E402
from ecrit.ui import word_count  # noqa: E402
from ecrit.ui.documents import DocumentList  # noqa: E402
from ecrit.ui.page.look import kind_of  # noqa: E402
from ecrit.ui.scenes import SceneList, SceneModel  # noqa: E402
from ecrit.ui.title import TitleRow  # noqa: E402
from ecrit.ui.window import Window  # noqa: E402

histories = []
"""Those that the program writes to. It goes on with the last one."""
_History = core.History


def _remember(folder, *look_again, **limit):
    """Of these the program wants to hear what is new. Others are only opened to look into them."""
    own = _History(folder, *look_again, **limit)
    if look_again:
        histories.append(own)
    return own


core.History = _remember
if os.environ.get("ECRIT_TYPIST"):
    typist.remember_the_project()
slow = {"seconds": 0, "runs": 0}
_count_words = word_count.count_words


def _count_slowly(snapshot):
    """Python's lock is free while this sleeps, as it is while the core counts."""
    slow["runs"] += 1
    time.sleep(slow["seconds"])
    return _count_words(snapshot)


word_count.count_words = _count_slowly


class Driver(QObject):
    asked = Signal(str)

    def __init__(self) -> None:
        super().__init__()
        self.asked.connect(self.obey, Qt.ConnectionType.QueuedConnection)
        self._asking = threading.Lock()
        QGuiApplication.instance().focusWindowChanged.connect(self.keep_the_keyboard)
        QGuiApplication.instance().aboutToQuit.connect(self.end)
        threading.Thread(target=self.listen, daemon=True).start()

    def keep_the_keyboard(self, window: QWindow | None) -> None:
        """A window keeps the keyboard while a menu is open, as on a real screen. Qt's platform
        without a screen gives it to the menu, and never back. Other systems hardly notice, but on
        a Mac Qt relies on it that no menu ever gets it, and then nobody has it any more."""
        if window is not None and window.type() == Qt.WindowType.Popup:
            window.transientParent().requestActivate()

    def listen(self) -> None:
        # Not through `sys.stdin`, because Python waits for that when it ends.
        rest = b""
        while piece := os.read(0, 65_536):
            *lines, rest = (rest + piece).split(b"\n")
            for line in lines:
                with self._asking:
                    faulthandler.dump_traceback_later(HANG)
                    self.asked.emit(line.decode())
        os._exit(3)  # The test is gone.

    def end(self) -> None:
        # The thread may still be on its way back from Qt, and that crashes once Python has ended.
        # From here on it asks for nothing more.
        self._asking.acquire()
        tell({"mistake": mistake()})
        faulthandler.dump_traceback_later(HANG)

    def obey(self, line: str) -> None:
        window = shown_window()
        more = self.do(json.loads(line))
        tell(more | seen(window))

    def do(self, command: dict) -> dict:
        """Gives what there is to answer besides what the window shows."""
        window = shown_window()
        handle = window.windowHandle()
        match command.pop("do"):
            case "type":
                for letter in command["text"]:
                    QTest.keyClick(handle, letter)
            case "press":
                for name in command["keys"]:
                    # Whatever this system has for a command or for Undo, or else the keys
                    # themselves.
                    standard = getattr(QKeySequence.StandardKey, name, None)
                    known = [] if standard is None else QKeySequence.keyBindings(standard)
                    if name in commands.BY_NAME:
                        known = commands.keys_of(name)
                    key = (known[0] if known else QKeySequence(name))[0]
                    QTest.keyClick(handle, key.key(), key.keyboardModifiers())
            case "click":
                [button] = [own for own in buttons(window) if own.text() == command["name"]]
                click(handle, button.mapTo(window, button.rect().center()))
            case "menus":
                return menus(window)
            case "choose":
                choose(window, command["menu"], command["entry"], command["with_mouse"])
            case "resize":
                window.resize(command["width"], command["height"])
            case "move":
                window.move(command["x"], command["y"])
            case "click_row":
                own = {"scenes": SceneList, "documents": DocumentList}[command["of"]]
                view = window.findChild(own).view
                row = view.visualRect(view.model().index(command["row"]))
                click(handle, view.viewport().mapTo(window, row.center()))
            case "close":
                handle.close()  # As the button in the title bar does.
            case "disk":
                core.disk_for_test(command["does"])
            case "attempts":
                sys.modules["ecrit.app.start"].ATTEMPTS = command["count"]
            case "break":
                core.panic_after_for_test(1)
            case "plant":
                plant(command["where"])
            case "slow_count":
                slow["seconds"] = command["seconds"]
            case "time_keys":
                return time_keys(window, command["text"])
        if window.isVisible():
            QApplication.processEvents()  # What was added to the window is shown only then.
        return {}


def plant(where: str) -> None:
    """Has a part of the program fail in the way that Python does, which quotes what it had."""

    def fails(*_: object, **__: object) -> None:
        page = shown_window().findChild(QTextEdit)
        int(f"{page.toPlainText()} {shown_window().windowTitle()} {sys.argv}")

    match where:
        case "a button":
            SceneList.move = fails
        case "an event handler":
            Window._switch = fails
        case "a timer":
            QTimer.singleShot(0, fails)
        case "a thread":
            threading.Thread(target=fails).start()
        case "a listener":
            SceneModel.follow = fails
        case "a job":
            word_count.count_words = fails


def time_keys(window: QWidget, text: str) -> dict:
    """Types with a pause of 20 ms after every key, as somebody very fast would. Gives how long each
    key took from the press until it was painted, with all else that was done in that turn, how
    long of that this thread waited for a processor, and every word count that was to be seen
    meanwhile."""
    shown = QApplication.focusWidget().viewport()
    paints = Paints(shown)
    taken, waits, counts = [], [], []
    for letter in text:
        paints.count, before, started = 0, waited(), time.perf_counter()
        QTest.keyClick(window.windowHandle(), letter)
        while not paints.count:
            QApplication.processEvents()
        taken.append((time.perf_counter() - started) * 1_000)
        waits.append(waited() - before)
        end = time.perf_counter() + 0.02
        while time.perf_counter() < end:
            counts.append(count_in(window))
            QApplication.processEvents()
            time.sleep(0.001)
    shown.removeEventFilter(paints)
    different = list(dict.fromkeys(counts))
    return {"times": taken, "waits": waits, "slowest": max(taken), "counts": different}


def waited() -> float:
    """For how many milliseconds this thread could have gone on, but other programs had all the
    processors. Only Linux says it."""
    try:
        with open("/proc/thread-self/schedstat") as file:
            return int(file.read().split()[1]) / 1_000_000
    except FileNotFoundError:
        return 0.0


class Paints(QObject):
    """Hears whenever something is painted."""

    def __init__(self, what: QWidget) -> None:
        super().__init__()
        self.count = 0
        what.installEventFilter(self)

    def eventFilter(self, _: QObject, event: QEvent) -> bool:
        self.count += event.type() == QEvent.Type.Paint
        return False


def menus(window: QWidget) -> dict:
    """Opens every menu, as a writer would to look at it, and gives what stands in each."""
    found = {}
    for action in window.findChild(QMenuBar).actions():
        menu = open_menu(window, action)
        found[bare(action.text())] = [
            {
                "text": bare(own.text()),
                "is_on": own.isEnabled(),
                "is_marked": own.isChecked(),
                "keys": [keys.toString() for keys in own.shortcuts()],
            }
            for own in menu.actions()
            if not own.isSeparator()
        ]
        QTest.keyClick(window.windowHandle(), Qt.Key.Key_Escape)
        if isinstance(QApplication.focusWidget(), QMenuBar):  # Not on a Mac.
            QTest.keyClick(window.windowHandle(), Qt.Key.Key_Escape)
        assert QApplication.activePopupWidget() is None
    return {"menus": found, "commands": [own.name for own in commands.COMMANDS]}


def open_menu(window: QWidget, action: QAction, with_mouse: bool = False) -> QMenu:
    """With Alt and the letter that is underlined, or with a click. A Mac has no such letters."""
    letter = action.text().partition("&")[2][0]
    if with_mouse or sys.platform == "darwin":
        bar = window.findChild(QMenuBar)
        click(window.windowHandle(), bar.mapTo(window, bar.actionGeometry(action).center()))
    else:
        QTest.keyClick(window.windowHandle(), letter, Qt.KeyboardModifier.AltModifier)
    menu = QApplication.activePopupWidget()
    assert menu is action.menu(), f"{letter} opens {menu}"
    return menu


def click(window: QWindow, at: QPoint) -> None:
    QTest.mouseClick(window, Qt.MouseButton.LeftButton, pos=at)


def choose(window: QWidget, name: str, entry: str, with_mouse: bool) -> None:
    """Opens a menu, goes down to an entry with the keyboard and presses Enter, or clicks both."""
    [action] = [own for own in window.findChild(QMenuBar).actions() if bare(own.text()) == name]
    menu = open_menu(window, action, with_mouse)
    [wanted] = [own for own in menu.actions() if bare(own.text()) == entry]
    assert wanted.isEnabled(), entry
    if with_mouse:
        click(menu.windowHandle(), menu.actionGeometry(wanted).center())
        return
    for _ in menu.actions():
        if menu.activeAction() is wanted:
            break
        QTest.keyClick(window.windowHandle(), Qt.Key.Key_Down)
    assert menu.activeAction() is wanted
    QTest.keyClick(window.windowHandle(), Qt.Key.Key_Return)


def bare(text: str) -> str:
    return text.replace("&", "")


def count_in(window: QWidget) -> str | None:
    count = window.findChild(word_count.WordCount)
    return count.text() if count is not None and count.isVisible() else None


def shown_window() -> QWidget:
    [window] = [own for own in QApplication.topLevelWidgets() if own.isVisible()]
    return window


def blocks(page: QTextEdit) -> list:
    return [page.document().findBlockByNumber(n) for n in range(page.document().blockCount())]


def buttons(window: QWidget) -> list[QPushButton]:
    return [own for own in window.findChildren(QPushButton) if own.isVisible()]


def list_of_scenes(scenes: SceneList | None) -> dict | None:
    if scenes is None or not scenes.isVisible():
        return None
    model = scenes.model
    return {
        "rows": [model.index(row).data() for row in range(model.rowCount())],
        "here": model.row_of(model.here),
        "chosen": scenes.view.currentIndex().row(),
        "says": scenes.nothing.text() if scenes.nothing.isVisible() else None,
        "can_move": scenes.down.isVisible() and scenes.down.isEnabled(),
    }


def list_of_documents(documents: DocumentList | None) -> dict | None:
    if documents is None or not documents.isVisible():
        return None
    model = documents.model
    return {
        "rows": [model.index(row).data() for row in range(model.rowCount())],
        "here": model.index_of(model.here).row(),
        "chosen": documents.view.currentIndex().row(),
        "can_add": documents.new.isEnabled(),
        "can_delete": documents.delete.isEnabled(),
    }


def title_above(row: TitleRow | None) -> dict | None:
    if row is None or not row.isVisible():
        return None
    return {"of": row.name.text(), "text": row.field.text, "can_write": row.field.can_write}


def seen(window: QWidget) -> dict:
    """The words and buttons are those around the page, without the lists, the title and the word
    count, which come by themselves."""
    scenes, title = window.findChild(SceneList), window.findChild(TitleRow)
    apart = [own for own in (scenes, window.findChild(DocumentList), title) if own is not None]
    pages = [own for own in window.findChildren(QTextEdit) if own.isVisible()]
    labels = [own for own in window.findChildren(QLabel) if own.isVisible()]
    labels.sort(key=lambda own: own.mapTo(window, QPoint()).y())
    others = [
        own
        for own in (*labels, *buttons(window))
        if own.parent() not in apart and not isinstance(own, word_count.WordCount)
    ]
    focus = QApplication.focusWidget()
    standing = histories[-1].standing() if histories else None
    return {
        "is_open": window.isVisible(),
        "bar": window.windowTitle(),
        "title": title_above(title),
        "page": pages[0].toPlainText().split("\n") if pages else None,
        "kinds": [kind_of(block) for block in blocks(pages[0])] if pages else None,
        "selected": pages[0].textCursor().selectedText() if pages else None,
        "cursor": pages[0].textCursor().position() if pages else None,
        "can_write": bool(pages) and not pages[0].isReadOnly(),
        "size": window.size().toTuple(),
        "at": window.pos().toTuple(),
        "is_maximized": window.isMaximized(),
        "text_size": window.font().pixelSize(),
        "words": [own.text() for own in others if isinstance(own, QLabel)],
        "buttons": [own.text() for own in others if isinstance(own, QPushButton)],
        "scenes": list_of_scenes(scenes),
        "documents": list_of_documents(window.findChild(DocumentList)),
        "count": count_in(window),
        "runs": slow["runs"],
        "focus": focus.accessibleName() or focus.text() if focus else None,
        "copied": QGuiApplication.clipboard().text(),
        "keeping": standing and standing.keeping,
        "waiting": standing and standing.handed_over - standing.committed,
        "unflushed": standing and standing.handed_over - standing.flushed,
        "mistake": mistake(),
    }


def mistake() -> str | None:
    """A mistake that the history has put right by itself, or a button that is not in the table of
    commands. No test may pass with one."""
    mistakes = [own.standing().mistake for own in histories]
    known = {own.button or bare(own.label) for own in commands.COMMANDS if type(own.label) is str}
    shown = [own.text() for window in QApplication.topLevelWidgets() for own in buttons(window)]
    mistakes += [f"There is no command for {name!r}." for name in shown if name not in known]
    return next((own for own in mistakes if own is not None), None)


def tell(answer: dict) -> None:
    faulthandler.cancel_dump_traceback_later()
    os.write(1, json.dumps(answer).encode() + b"\n")


_exec = QApplication.exec


def _exec_with_driver(*_):
    """The window is there, and nothing was pressed yet."""
    assert QGuiApplication.platformName() != "cocoa", "`processEvents` holds up the menus of a Mac"
    assert QTest.qWaitForWindowActive(shown_window().windowHandle())
    driver = Driver()
    tell(seen(shown_window()))
    if file := os.environ.get("ECRIT_TYPIST"):
        window = shown_window()
        driver.typist = typist.Typist(file, driver.do, lambda: seen(window), histories[-1])
    try:
        return _exec()
    finally:
        driver.asked.disconnect()


QApplication.exec = staticmethod(_exec_with_driver)
