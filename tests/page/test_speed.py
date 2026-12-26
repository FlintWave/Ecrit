# SPDX-License-Identifier: GPL-3.0-or-later
"""No key may take longer than 16 ms from the press until it is painted, in a script of 120 pages.

Shared machines stall now and then, so on CI only the usual time is checked.
"""

import os
import sys
import time
from collections.abc import Callable, Iterator
from pathlib import Path
from statistics import median, quantiles

import pytest
from PySide6.QtCore import QEvent, QObject, Qt
from PySide6.QtGui import QInputMethodEvent, QKeyEvent, QKeySequence, QTextCursor
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication, QWidget

from ecrit._core import (
    FountainSource,
    Project,
    Snapshot,
    count_words,
    is_debug_build,
    write_fountain,
)
from ecrit.app.commands import keys_of
from ecrit.app.live import SLOW_MS, LiveProject
from ecrit.app.settings import Settings
from ecrit.app.start import Program
from ecrit.app.typing_test import sample_script
from ecrit.ui import word_count
from ecrit.ui.page import script_page

Key = Qt.Key
Mod = Qt.KeyboardModifier
Standard = QKeySequence.StandardKey

ON_CI = bool(os.environ.get("CI"))
PAGES = 120
WORST_MS = 16
USUAL_MS = 4
LISTENER_MS = 2
# The Windows machines of the CI are slow, and some take twice as long as others.
USUAL_ON_CI_MS = 25 if sys.platform == "win32" else 12
# On Windows every emoji in a paragraph makes each key in the same paragraph slower, by 0.3 ms on
# such a machine (2026-12-26). The time goes into Qt. This is more than anybody puts into one.
EMOJI = 20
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


def keys_for(command: str) -> tuple[Key, Mod]:
    """The keys that this system has for a command."""
    keys = keys_of(command)[0][0]
    return keys.key(), keys.keyboardModifiers()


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
    writer = open_page(part=LiveProject(project).part())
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
    undo, redo = keys_for("edit.undo"), keys_for("edit.redo")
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
        alternate(w, keys_for("edit.undo"), keys_for("edit.redo")),
    )[1],
}


@pytest.mark.parametrize("name", KEYS)
def test_no_key_takes_too_long(long_script, name: str) -> None:
    times = EMOJI if name == "emoji" else 60
    judge(name, time_keys(long_script, times, KEYS[name](long_script)))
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
    undo, redo = keys_for("edit.undo"), keys_for("edit.redo")

    judge("a move across the script", time_keys(writer, 40, alternate(writer, undo, redo)))
    writer.check()
    writer.check_look()


def test_opening_leaves_no_work_for_the_first_key(open_page) -> None:
    writer = open_page(*((kind, text) for _, kind, text in sample_script(PAGES)))
    cursor = writer.page.textCursor()
    cursor.movePosition(QTextCursor.MoveOperation.End)
    writer.page.setTextCursor(cursor)

    judge("the first keys", time_keys(writer, 10, lambda n: send(writer, Key(0), text="a")))


# The whole window: a script with a title and a plan, a history, both lists, the word count.

PLAN = ("The keeper", "Themes", "What happened before")


class Whole:
    """The real program with a long script. It measures how long the list needs for each batch, and
    how long of that it was at work."""

    def __init__(self, program: Program) -> None:
        self.program = program
        self.page, self.part, self.live = program.page, program.part, program.live
        self.scenes = program.scenes
        self.listened: list[tuple[float, float]] = []
        follow = self.scenes.follow

        def timed(batches: object) -> None:
            started, at_work = time.perf_counter(), time.thread_time()
            follow(batches)
            at_work = time.thread_time() - at_work
            taken = time.perf_counter() - started
            self.listened.append((taken * 1_000, at_work * 1_000))

        self.scenes.follow = timed

    def place(self, row: int, at: int) -> None:
        cursor = self.page.textCursor()
        cursor.setPosition(self.page.document().findBlockByNumber(row).position() + at)
        self.page.setTextCursor(cursor)
        QApplication.processEvents()

    def check(self) -> None:
        """The list has heard of everything, and is what a new one would be."""
        while self.live._waiting:
            QApplication.processEvents()
        rows = [(scene.id, scene.text) for scene in self.scenes.model.scenes]
        self.scenes.model.begin(self.live.snapshot(self.part.id))
        assert rows == [(scene.id, scene.text) for scene in self.scenes.model.scenes]
        assert len(rows) > 300


@pytest.fixture
def whole(qapp: QApplication, tmp_path: Path) -> Iterator[Whole]:
    project = Project(sample_script(PAGES))
    script = tmp_path / "long.fountain"
    text = write_fountain(project.snapshot(project.draft), FountainSource()).file
    script.write_bytes(b"Title: Low Water\n\n" + text)
    program = Program(script, tmp_path / "data", settings=Settings(tmp_path / "settings.json"))
    program.window.resize(1_000, 900)
    program.show()
    for title in PLAN:
        program.new_document()
        field = program.window.title.field
        for letter in title:
            QApplication.sendEvent(field, QKeyEvent(QEvent.Type.KeyPress, 0, Mod(0), letter))
        for n in range(20):
            send(program, Key(0), text=f"What there is to know, part {n}.")
            send(program, Key.Key_Return, text="\r")
    program.show_script()
    for _ in range(5):
        qapp.processEvents()
    assert len(program.page.ids) == 4_200
    assert [title for _, title in program.live.plan()] == list(PLAN)
    window = program.window
    parts = (window.scenes, window.documents, window.count, window.title, window.page)
    assert all(part.isVisible() for part in parts)
    assert window.title.field.text == "Low Water"
    yield Whole(program)
    assert program.history.standing().last_trouble is None
    program.close_anyway()
    program.jobs.wait()
    program.history.close()
    program.window.deleteLater()
    qapp.sendPostedEvents(None, QEvent.Type.DeferredDelete)


def judge_listener(name: str, listened: list[tuple[float, float]]) -> None:
    """Now and then the list does nothing for some milliseconds, because the system has given the
    processor to somebody else. Its own work has the tight limit, and all of it the one in D6."""
    usual, worst = median(taken for taken, _ in listened), max(taken for taken, _ in listened)
    work = max(at_work for _, at_work in listened)
    print(f"  the list, {name}: median {usual:.2f} ms, worst {worst:.2f} ms, at work {work:.2f} ms")
    assert usual < LISTENER_MS * (3 if ON_CI else 1)
    if not ON_CI:
        assert worst < SLOW_MS
        # The clock for this is too coarse on Windows.
        assert work < 2 * LISTENER_MS or time.get_clock_info("thread_time").resolution > 0.001


WHOLE_KEYS = KEYS | {
    "letters": lambda w: lambda n: send(w, Key(0), text="The rain has not stopped. "[n % 26]),
    "letters in a heading": lambda w: (
        w.page.go_to(w.scenes.model.scenes[150].id),
        lambda n: send(w, Key(0), text="LATER "[n % 6]),
    )[1],
}


@pytest.mark.parametrize("name", WHOLE_KEYS)
def test_the_list_holds_up_no_key(whole: Whole, name: str) -> None:
    whole.place(2_100, 5)
    times = 300 if name.startswith("letters") else EMOJI if name == "emoji" else 60
    taken = time_keys(whole, times, WHOLE_KEYS[name](whole))
    judge(f"{name}, in the whole window", taken, USUAL_MS)
    if whole.listened:
        judge_listener(name, whole.listened)
    assert whole.listened or name in ("arrows", "page down", "far ends")
    whole.check()


class Paints(QObject):
    """Hears whenever something is painted."""

    def __init__(self, what: QWidget) -> None:
        super().__init__(what)
        self.count = 0
        what.installEventFilter(self)

    def eventFilter(self, _: QObject, event: QEvent) -> bool:
        self.count += event.type() == QEvent.Type.Paint
        return False


@pytest.mark.parametrize("name", ["the script", "a plan document"])
def test_typing_in_a_title(whole: Whole, name: str) -> None:
    """From the press until the title is painted, and all else that is done in the same turn."""
    program, field = whole.program, whole.program.window.title.field
    if name != "the script":
        program.show_part(whole.live.plan()[1][0])
    program.window.go_to_title()
    QApplication.processEvents()
    paints, before, taken = Paints(field.viewport()), field.text, []
    for n in range(280):
        press = (
            (Key(0), Mod(0), "The keeper of the light "[n % 24])
            if n % 80 < 40
            else (Key.Key_Backspace, Mod(0))
        )
        paints.count, started = 0, time.perf_counter()
        QApplication.sendEvent(field, QKeyEvent(QEvent.Type.KeyPress, *press))
        while not paints.count:
            assert time.perf_counter() - started < 5, "nothing was painted"
            QApplication.processEvents()
        taken.append((time.perf_counter() - started) * 1_000)
        QApplication.processEvents()
    judge(f"the title of {name}", taken, USUAL_MS)
    assert field.text.startswith(before) and len(field.text) == len(before) + 40
    assert whole.live.title(program.part.id) == field.text


@pytest.mark.parametrize("name", ["letters", "Enter", "undo and redo"])
def test_typing_in_a_plan_document(whole: Whole, name: str) -> None:
    whole.program.show_part(whole.live.plan()[1][0])
    whole.place(10, 5)
    times = 300 if name == "letters" else 60
    judge(f"{name}, in a plan document", time_keys(whole, times, WHOLE_KEYS[name](whole)), USUAL_MS)
    assert whole.program.part.id == whole.live.plan()[1][0]


def test_going_back_to_the_script(whole: Whole) -> None:
    """The page draws all of what it goes to. So going back to a long script takes longer than a key
    may, and has one tenth of a second: at a click in the list, and at an undo or redo that reaches
    the script while a plan document is on the page."""
    program, page = whole.program, whole.page
    script, document = program.script.id, whole.live.plan()[1][0]
    rows = program.window.documents.view
    whole.place(2_100, 5)
    send(whole, Key(0), text="x")
    taken: dict[str, list[float]] = {name: [] for name in ("there", "click", "undo", "redo")}

    def goes(name: str, part: str, go: Callable[[], None]) -> None:
        assert program.part.id != part
        started = time.perf_counter()
        go()
        page.viewport().repaint()
        taken[name].append((time.perf_counter() - started) * 1_000)
        assert program.part.id == part
        QApplication.processEvents()

    def click(part: str) -> None:
        where = rows.visualRect(rows.model().index_of(part)).center()
        QTest.mouseClick(rows.viewport(), Qt.MouseButton.LeftButton, pos=where)

    for _ in range(5):
        for name, back in (
            ("click", lambda: click(script)),
            ("undo", lambda: send(whole, *keys_for("edit.undo"))),
            ("redo", lambda: send(whole, *keys_for("edit.redo"))),
        ):
            goes("there", document, lambda: click(document))
            goes(name, script, back)
            assert len(page.ids) == 4_200
    for name, times in taken.items():
        print(f"\n{name}: median {median(times):.0f} ms, worst {max(times):.0f} ms")
    assert median(taken.pop("there")) < WORST_MS * (3 if ON_CI else 1)
    assert max(map(max, taken.values())) < (500 if ON_CI else 100)
    whole.check()


def test_a_job_that_takes_half_a_second_holds_up_no_key(
    whole: Whole, monkeypatch: pytest.MonkeyPatch
) -> None:
    done = []

    def slowly(snapshot: Snapshot) -> int:
        time.sleep(0.5)
        done.append(snapshot.version)
        return count_words(snapshot)

    monkeypatch.setattr(word_count, "count_words", slowly)
    whole.place(2_100, 5)

    def press(n: int) -> None:
        send(whole, Key(0), text="and on "[n % 7])

    taken = []
    while len(done) < 3:
        taken += time_keys(whole, 20, press)
    judge("letters while a job takes half a second", taken, USUAL_MS)


def test_moving_a_scene_in_a_long_script(whole: Whole) -> None:
    """From the keys in the list until the page and the list show it."""
    view = whole.scenes.view
    whole.page.go_to(whole.scenes.model.scenes[150].id)
    QApplication.processEvents()
    whole.scenes.take_focus(Qt.FocusReason.OtherFocusReason)
    followed: list[float] = []
    whole.scenes.followed.connect(lambda: followed.append(time.perf_counter()))
    taken = []
    for n in range(60):
        followed.clear()
        started = time.perf_counter()
        way = "scene.move_up" if n % 5 == 0 else "scene.move_down"
        QTest.keyClick(view, *keys_for(way))
        while not followed:
            QApplication.processEvents()
        view.viewport().repaint()
        taken.append((time.perf_counter() - started) * 1_000)
        QApplication.processEvents()
    judge("a scene moved in the list", taken)
    judge_listener("a scene moved", whole.listened)
    assert whole.scenes.model.row_of(view.model().at(view.currentIndex())) == 150 + 48 - 12
    whole.check()


@pytest.mark.parametrize("every", [1, 3])
def test_a_word_replaced_everywhere(whole: Whole, every: int) -> None:
    """More than 4,000 paragraphs changed in one step, and one of three, so that the page and the
    list have to look for each of them. It is done, undone and redone in one tenth of a second."""
    paras = [para for para, _, text in whole.part.paragraphs() if text][::every]
    assert len(paras) > 4_100 / every
    commands = []
    for para in paras:
        commands += [("insert_text", whole.part.id, para, 1, "zz")]
        commands += [("delete_text", whole.part.id, para, 0, 1)]
    before = whole.part.id, *whole.page.selected
    taken = []
    for change in (
        lambda: whole.live.edit("run", commands, "menu", whole.page.clock(), before, before),
        *(whole.page.undo, whole.page.redo) * 3,
    ):
        started = time.perf_counter()
        change()
        whole.page.viewport().repaint()
        taken.append((time.perf_counter() - started) * 1_000)
        whole.check()
    print(f"  {len(paras)} paragraphs changed at once: worst {max(taken):.0f} ms")
    assert max(taken) < (500 if ON_CI else 100)
    assert whole.page.toPlainText().count("zz") >= len(paras)
