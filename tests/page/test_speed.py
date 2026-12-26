# SPDX-License-Identifier: GPL-3.0-or-later
"""No key may take longer than 16 ms from the press until it is painted, in a script of 120 pages.

Shared machines stall now and then, so on CI only the usual time is checked.
"""

import os
import sys
import time
from collections.abc import Callable
from statistics import median, quantiles

import pytest
from PySide6.QtCore import Qt
from PySide6.QtGui import QInputMethodEvent, QKeyEvent, QKeySequence, QTextCursor
from PySide6.QtWidgets import QApplication

from ecrit._core import is_debug_build
from ecrit.app.live import LivePart
from ecrit.app.typing_test import sample_script
from ecrit.ui.page import script_page

Key = Qt.Key
Mod = Qt.KeyboardModifier
Standard = QKeySequence.StandardKey

ON_CI = bool(os.environ.get("CI"))
PAGES = 120
WORST_MS = 16
USUAL_MS = 4
# On 2026-12-24 an emoji took 12.6 ms on the Windows machine of the CI, with a debug core. All other
# keys took less than 12. The roadmap says to measure it on a real PC.
USUAL_ON_CI_MS = 25 if sys.platform == "win32" else 12
SLOW_CORE = """
The core in this checkout is a debug build, many times slower than the real one, so its times say
nothing. Build the fast one and run this again:

    SETUPTOOLS_RUST_CARGO_PROFILE=release pip install -e ".[dev]"
"""


@pytest.fixture(autouse=True)
def fast_core() -> None:
    if not ON_CI and is_debug_build():
        pytest.fail(SLOW_CORE, pytrace=False)


@pytest.fixture
def long_script(open_page):
    writer = open_page(*((kind, text) for _, kind, text in sample_script(PAGES)))
    assert len(writer.page.ids) == 4_200
    writer.place(2_100, 5)
    QApplication.processEvents()
    return writer


def time_keys(writer, times: int, press: Callable[[int], None]) -> list[float]:
    """Milliseconds from just before each press until the page has been painted."""
    painted: list[float] = []
    writer.page.key_painted.connect(lambda _: painted.append(time.perf_counter()))
    taken = []
    for n in range(times):
        painted.clear()
        started = time.perf_counter()
        press(n)
        while not painted:
            assert time.perf_counter() - started < 5, "nothing was painted"
            QApplication.processEvents()
        taken.append((painted[0] - started) * 1_000)
        QApplication.processEvents()
    return taken


def judge(name: str, taken: list[float], usual_ms: float = WORST_MS) -> None:
    usual, worst = median(taken), max(taken)
    rare = quantiles(taken, n=100, method="inclusive")[98]
    print(f"\n{name}: median {usual:.2f} ms, 99th percentile {rare:.2f} ms, worst {worst:.2f} ms")
    if ON_CI:
        assert usual < USUAL_ON_CI_MS
    else:
        load = f"{os.getloadavg()[0]:.0f}" if hasattr(os, "getloadavg") else "not known"
        busy = f"The load of this machine is {load}, on {os.cpu_count()} processors."
        assert usual < usual_ms, busy
        assert worst < WORST_MS, busy


def send(writer, key: Key, held: Mod = Mod.NoModifier, text: str = "") -> None:
    QApplication.sendEvent(writer.page, QKeyEvent(QKeyEvent.Type.KeyPress, key, held, text))


def test_typing_in_the_middle_of_a_long_script(long_script) -> None:
    writer = long_script
    words = "The rain has not stopped since morning, and nobody says why. "
    taken = time_keys(writer, 500, lambda n: send(writer, Key(0), text=words[n % 61]))
    judge("500 letters", taken, USUAL_MS)
    writer.check()


@pytest.fixture(params=["works", "is slow", "hangs"])
def kept_script(open_page, core_for_tests, tmp_path, monkeypatch, request):
    """The same script with a history, on a disk that takes 50 ms for everything, or for good."""
    core = core_for_tests
    # The page has to know the refusals of the module that the part is from.
    monkeypatch.setattr(script_page, "CoreRefusal", core.CoreRefusal)
    history = core.History(tmp_path)
    project = core.Project(sample_script(PAGES))
    project.keep(history)
    writer = open_page(part=LivePart(project, project.draft))
    assert len(writer.page.ids) == 4_200
    writer.place(2_100, 5)
    writer.history = history
    history.flush()
    core.disk_for_test(request.param)
    QApplication.processEvents()
    yield writer
    core.disk_for_test("works")
    history.close()


def test_typing_while_the_history_is_kept(kept_script, request) -> None:
    writer = kept_script
    words = "The rain has not stopped since morning, and nobody says why. "
    taken = time_keys(writer, 500, lambda n: send(writer, Key(0), text=words[n % 61]))
    disk = request.node.callspec.id
    judge(f"500 letters with a history, on a disk that {disk}", taken, USUAL_MS)
    undo, redo = (Key.Key_Z, Mod.ControlModifier), (Key.Key_Y, Mod.ControlModifier)
    taken = time_keys(writer, 60, alternate(writer, undo, redo))
    judge(f"undo and redo with a history, on a disk that {disk}", taken)
    standing = writer.history.standing()
    assert standing.handed_over == 560
    assert standing.flushed == 0 or disk != "hangs"
    writer.check()


def alternate(writer, first: tuple, second: tuple) -> Callable[[int], None]:
    return lambda n: send(writer, *(second if n % 2 else first))


KEYS = {
    "Enter": lambda w: lambda n: send(w, Key.Key_Return, text="\r"),
    "Shift+Enter": lambda w: lambda n: send(w, Key.Key_Return, Mod.ShiftModifier, "\r"),
    "Backspace": lambda w: lambda n: send(w, Key.Key_Backspace),
    "Delete": lambda w: lambda n: send(w, Key.Key_Delete),
    "erase a word": lambda w: lambda n: send(w, Key.Key_Backspace, Mod.ControlModifier),
    "arrows": lambda w: alternate(w, (Key.Key_Down,), (Key.Key_Right,)),
    "page down": lambda w: lambda n: send(w, Key.Key_PageDown),
    "emoji": lambda w: lambda n: send(w, Key(0), text="😀"),
    "far ends": lambda w: alternate(
        w, (Key.Key_Home, Mod.ControlModifier), (Key.Key_End, Mod.ControlModifier)
    ),
    "undo and redo": lambda w: (
        [send(w, Key(0), text=letter) for letter in "typed "],
        alternate(w, (Key.Key_Z, Mod.ControlModifier), (Key.Key_Y, Mod.ControlModifier)),
    )[1],
}


@pytest.mark.parametrize("name", KEYS)
def test_no_key_takes_too_long(long_script, name: str) -> None:
    judge(name, time_keys(long_script, 60, KEYS[name](long_script)))
    long_script.check()


def test_input_methods(long_script) -> None:
    writer = long_script

    def compose(n: int) -> None:
        event = QInputMethodEvent(("n", "ni", "")[n % 3], [])
        if n % 3 == 2:
            event.setCommitString("你")
        QApplication.sendEvent(writer.page, event)

    judge("an input method", time_keys(writer, 180, compose))
    writer.check()


def time_resizes(writer, widths: list[int]) -> list[float]:
    """Milliseconds from just before each change of width until all of it is laid out."""
    taken = []
    for width in widths:
        started = time.perf_counter()
        writer.page.resize(width, 700)
        QApplication.processEvents()
        writer.page.document().documentLayout().documentSize()
        taken.append((time.perf_counter() - started) * 1_000)
    return taken


def test_resizing_a_wide_window(long_script) -> None:
    long_script.page.resize(1_000, 700)
    QApplication.processEvents()
    widths = [1_000 + 7 * step for step in range(1, 61)]

    judge("a resize of a wide window", time_resizes(long_script, widths))


def test_resizing_a_narrow_window_and_changing_the_look(long_script) -> None:
    """Both break every line of the script anew, so they take longer than a key may. They happen
    only while a window is dragged, and the figures are here to be read."""
    page = long_script.page
    page.resize(500, 700)
    QApplication.processEvents()
    steps = time_resizes(long_script, [500 - 3 * step for step in range(1, 11)])
    across = time_resizes(long_script, [1_000, 500] * 5)
    for name, taken in (("a step of a narrow window", steps), ("a change of the look", across)):
        print(f"\n{name}: median {median(taken):.0f} ms, worst {max(taken):.0f} ms")

    assert median(steps) < 250 and median(across) < 500  # Nothing near a stall of seconds.
    long_script.check()
    long_script.check_look()


def test_what_qt_asks_for_whenever_the_selection_changes(long_script) -> None:
    """On Linux the selected words go to the middle mouse button. The offscreen system leaves that
    out, so it is measured by itself."""
    long_script.select_all()
    taken = []
    for _ in range(30):
        started = time.perf_counter()
        long_script.page.createMimeDataFromSelection()
        taken.append((time.perf_counter() - started) * 1_000)

    judge("the words of the whole script", taken)


def test_undoing_and_redoing_a_move_across_the_whole_script(long_script) -> None:
    """Everything between two changes would be laid out again if they were drawn as one."""
    writer = long_script
    page = writer.page
    start, end = (writer.ids[3], 0), (writer.ids[3], len(writer.texts[3]))
    assert page._ask("move_range", start, end, (writer.ids[4_190], 0), 0, start, end)
    undo, redo = (Key.Key_Z, Mod.ControlModifier), (Key.Key_Y, Mod.ControlModifier)

    judge("a move across the script", time_keys(writer, 40, alternate(writer, undo, redo)))
    writer.check()
    writer.check_look()


def test_opening_leaves_no_work_for_the_first_key(open_page) -> None:
    writer = open_page(*((kind, text) for _, kind, text in sample_script(PAGES)))
    cursor = writer.page.textCursor()
    cursor.movePosition(QTextCursor.MoveOperation.End)
    writer.page.setTextCursor(cursor)

    judge("the first keys", time_keys(writer, 10, lambda n: send(writer, Key(0), text="a")))
