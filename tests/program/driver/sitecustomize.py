# SPDX-License-Identifier: GPL-3.0-or-later
"""Sits at the keyboard of the program while a test tells it what to do.

Python loads this by itself when it starts, because the tests put this folder on its path. The
program knows nothing of it. A command comes in as a line of JSON, is carried out on the thread of
the window with real keys and clicks, and the answer says what the window shows then.
"""

import importlib.machinery
import importlib.util
import json
import os
import sys
import threading
import time


def _use(file: str) -> None:
    """Has the program use another build of the core, one with a disk that obeys a test."""
    loader = importlib.machinery.ExtensionFileLoader("ecrit._core", file)
    spec = importlib.util.spec_from_file_location("ecrit._core", file, loader=loader)
    core = importlib.util.module_from_spec(spec)
    sys.modules["ecrit._core"] = core
    loader.exec_module(core)


if file := os.environ.get("ECRIT_CORE_FOR_TESTS"):
    _use(file)

from PySide6.QtCore import QObject, QPoint, Qt, Signal  # noqa: E402
from PySide6.QtGui import QGuiApplication, QKeySequence  # noqa: E402
from PySide6.QtTest import QTest  # noqa: E402
from PySide6.QtWidgets import QApplication, QLabel, QPushButton, QTextEdit, QWidget  # noqa: E402

from ecrit import _core as core  # noqa: E402
from ecrit.ui import word_count  # noqa: E402
from ecrit.ui.scenes import SceneList  # noqa: E402

histories = []
_History = core.History


def _remember(*args):
    histories.append(_History(*args))
    return histories[-1]


core.History = _remember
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
        QGuiApplication.instance().aboutToQuit.connect(lambda: tell({"mistake": mistake()}))
        threading.Thread(target=self.listen, daemon=True).start()

    def listen(self) -> None:
        # Not through `sys.stdin`, because Python waits for that when it ends.
        rest = b""
        while piece := os.read(0, 65_536):
            *lines, rest = (rest + piece).split(b"\n")
            for line in lines:
                self.asked.emit(line.decode())
        os._exit(3)  # The test is gone.

    def obey(self, line: str) -> None:
        command = json.loads(line)
        window = shown_window()
        handle = window.windowHandle()
        match command.pop("do"):
            case "type":
                for letter in command["text"]:
                    QTest.keyClick(handle, letter)
            case "press":
                for name in command["keys"]:
                    # Whatever this system uses for Undo, or else the keys themselves.
                    standard = getattr(QKeySequence.StandardKey, name, None)
                    [keys, *_] = (
                        [QKeySequence(name)]
                        if standard is None
                        else QKeySequence.keyBindings(standard)
                    )
                    key = keys[0]
                    QTest.keyClick(handle, key.key(), key.keyboardModifiers())
            case "click":
                [button] = [own for own in buttons(window) if own.text() == command["name"]]
                at = button.mapTo(window, button.rect().center())
                QTest.mouseClick(handle, Qt.MouseButton.LeftButton, pos=QPoint(at))
            case "click_scene":
                view = window.findChild(SceneList).view
                row = view.visualRect(view.model().index(command["row"]))
                at = view.viewport().mapTo(window, row.center())
                QTest.mouseClick(handle, Qt.MouseButton.LeftButton, pos=QPoint(at))
            case "close":
                handle.close()  # As the button in the title bar does.
            case "disk":
                core.disk_for_test(command["does"])
            case "attempts":
                sys.modules["ecrit.app.start"].ATTEMPTS = command["count"]
            case "break":
                core.panic_after_for_test(1)
            case "slow_count":
                slow["seconds"] = command["seconds"]
            case "time_keys":
                tell(time_keys(window, command["text"]) | seen(window))
                return
        if window.isVisible():
            QApplication.processEvents()  # What was added to the window is shown only then.
        tell(seen(window))


def time_keys(window: QWidget, text: str) -> dict:
    """Types with a pause of 20 ms after every key, as somebody very fast would. Gives how long the
    slowest key took until it was painted, and every word count that was to be seen meanwhile."""
    page = window.findChild(QTextEdit)
    painted, counts = [], []
    page.key_painted.connect(painted.append)
    for n, letter in enumerate(text, 1):
        QTest.keyClick(window.windowHandle(), letter)
        end = time.perf_counter() + 0.02
        while len(painted) < n or time.perf_counter() < end:
            QApplication.processEvents()
            time.sleep(0.001)
            counts.append(count_in(window))
    page.key_painted.disconnect(painted.append)
    return {"slowest": max(painted), "counts": list(dict.fromkeys(counts))}


def count_in(window: QWidget) -> str | None:
    count = window.findChild(word_count.WordCount)
    return count.text() if count is not None and count.isVisible() else None


def shown_window() -> QWidget:
    [window] = [own for own in QApplication.topLevelWidgets() if own.isVisible()]
    return window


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


def seen(window: QWidget) -> dict:
    """The words and buttons are those around the page, without the list of scenes and the word
    count, which come by themselves."""
    scenes = window.findChild(SceneList)
    pages = [own for own in window.findChildren(QTextEdit) if own.isVisible()]
    labels = [own for own in window.findChildren(QLabel) if own.isVisible()]
    labels.sort(key=lambda own: own.mapTo(window, QPoint()).y())
    others = [
        own
        for own in (*labels, *buttons(window))
        if own.parent() is not scenes and not isinstance(own, word_count.WordCount)
    ]
    focus = QApplication.focusWidget()
    standing = histories[-1].standing() if histories else None
    return {
        "is_open": window.isVisible(),
        "title": window.windowTitle(),
        "page": pages[0].toPlainText().split("\n") if pages else None,
        "cursor": pages[0].textCursor().position() if pages else None,
        "can_write": bool(pages) and not pages[0].isReadOnly(),
        "words": [own.text() for own in others if isinstance(own, QLabel)],
        "buttons": [own.text() for own in others if isinstance(own, QPushButton)],
        "scenes": list_of_scenes(scenes),
        "count": count_in(window),
        "runs": slow["runs"],
        "focus": focus.accessibleName() or focus.text() if focus else None,
        "copied": QGuiApplication.clipboard().text(),
        "keeping": standing and standing.keeping,
        "waiting": standing and standing.handed_over - standing.committed,
        "mistake": mistake(),
    }


def mistake() -> str | None:
    """A mistake that the history has put right by itself. No test may pass with one."""
    mistakes = [own.standing().mistake for own in histories]
    return next((own for own in mistakes if own is not None), None)


def tell(answer: dict) -> None:
    os.write(1, json.dumps(answer).encode() + b"\n")


_exec = QApplication.exec


def _exec_with_driver(*_):
    """The window is there, and nothing was pressed yet."""
    assert QTest.qWaitForWindowActive(shown_window().windowHandle())
    driver = Driver()
    tell(seen(shown_window()))
    try:
        return _exec()
    finally:
        driver.asked.disconnect()


QApplication.exec = staticmethod(_exec_with_driver)
