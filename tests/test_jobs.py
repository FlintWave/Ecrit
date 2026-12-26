# SPDX-License-Identifier: GPL-3.0-or-later
"""Work beside the window, and the word count as the first of it."""

import ast
import logging
import threading
import time
from collections.abc import Callable, Iterator
from pathlib import Path

import pytest
from PySide6.QtCore import QEvent
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication
from pytestqt.qtbot import QtBot

import ecrit
from ecrit import _core
from ecrit._core import Project, Snapshot
from ecrit.app import sentences
from ecrit.app.jobs import Jobs
from ecrit.app.live import LiveProject
from ecrit.app.start import Program
from ecrit.ui import word_count
from ecrit.ui.word_count import COUNTING, NOT_COUNTED, OLD_MS

ONE = f"{1:032x}"


class Work:
    """Work that goes on until the test lets it end, and tells which version it was about."""

    def __init__(self) -> None:
        self.begun: list[int] = []
        self.threads: set[int] = set()
        self.mistake: BaseException | None = None
        self._may_end = threading.Semaphore(0)

    def __call__(self, snapshot: Snapshot) -> int:
        self.begun.append(snapshot.version)
        self.threads.add(threading.get_ident())
        assert self._may_end.acquire(timeout=30)
        if self.mistake is not None:
            raise self.mistake
        return snapshot.version

    def end(self, times: int = 1) -> None:
        self._may_end.release(times)


class Screen:
    def __init__(self) -> None:
        self.shows: list[object] = []

    def arrived(self, result: object) -> None:
        assert threading.current_thread() is threading.main_thread()
        self.shows.append(result)

    def failed(self) -> None:
        self.shows.append("failed")


class Bench:
    def __init__(self) -> None:
        self.live = LiveProject(Project([(ONE, "action", "Rain.")]))
        self.part = self.live.part()
        self.jobs = Jobs(self.live)
        self.work, self.screen = Work(), Screen()

    def types(self) -> None:
        here = ONE, 0
        self.part.replace(here, here, "a", "typing", 0, here, here)

    def asks(self, name: str = "job", work: Callable | None = None, screen=None) -> None:
        self.jobs.ask(name, self.part.snapshot(), work or self.work, screen or self.screen)


@pytest.fixture
def bench(qapp: QApplication) -> Iterator[Bench]:
    bench = Bench()
    yield bench
    bench.jobs.close()
    bench.work.end(100)
    bench.jobs.wait()


def test_a_result_arrives_on_the_thread_of_the_window(bench: Bench, qtbot: QtBot) -> None:
    bench.asks()
    qtbot.waitUntil(lambda: bench.work.begun == [0])
    assert bench.screen.shows == []
    bench.work.end()
    qtbot.waitUntil(lambda: bench.screen.shows == [0])
    assert threading.get_ident() not in bench.work.threads


def test_only_the_newest_waits_and_nothing_old_is_shown(bench: Bench, qtbot: QtBot) -> None:
    for _ in range(5):
        bench.asks()
        bench.types()
    bench.asks()
    qtbot.waitUntil(lambda: bench.work.begun == [0])
    bench.work.end(10)
    qtbot.waitUntil(lambda: bench.screen.shows == [5])
    assert bench.work.begun == [0, 5]


def test_a_result_is_too_old_before_anybody_asks_again(bench: Bench, qtbot: QtBot) -> None:
    """Listeners hear of an edit after the page was painted, and a result can come in between."""
    bench.asks()
    bench.types()
    bench.work.end()
    qtbot.waitUntil(lambda: not bench.jobs._running)
    assert bench.screen.shows == []
    bench.asks()
    bench.work.end()
    qtbot.waitUntil(lambda: bench.screen.shows == [1])


def test_two_jobs_run_at_once(bench: Bench, qtbot: QtBot) -> None:
    for name in ("one", "two", "three"):
        bench.asks(name)
    qtbot.waitUntil(lambda: len(bench.work.begun) == 2)
    qtbot.wait(50)
    assert len(bench.work.begun) == 2
    bench.work.end(3)
    qtbot.waitUntil(lambda: bench.screen.shows == [0, 0, 0])


class Panic(BaseException):
    """What a panic in the core looks like: it is no `Exception`."""


@pytest.mark.parametrize("mistake", [ZeroDivisionError("for a test"), Panic("for a test")])
def test_a_job_that_fails_is_told(
    bench: Bench, qtbot: QtBot, caplog: pytest.LogCaptureFixture, mistake: BaseException
) -> None:
    told: list[str] = []
    bench.jobs.failed.connect(told.append)
    bench.work.mistake = mistake
    bench.asks()
    bench.work.end()
    qtbot.waitUntil(lambda: bench.screen.shows == ["failed"])
    [record] = [own for own in caplog.records if own.levelno == logging.ERROR]
    assert record.message == "job has failed." and record.exc_info[1] is mistake
    assert told == ["job"]
    # It is only logged if the script has moved on, because another one is coming.
    bench.asks()
    bench.types()
    bench.asks()
    qtbot.waitUntil(lambda: bench.work.begun == [0, 0])
    bench.work.end()
    qtbot.waitUntil(lambda: bench.work.begun == [0, 0, 1])
    bench.work.mistake = None
    bench.work.end()
    qtbot.waitUntil(lambda: bench.screen.shows == ["failed", 1])
    assert told == ["job"]


def test_nothing_reaches_a_window_that_is_gone(bench: Bench, qtbot: QtBot) -> None:
    bench.asks()
    bench.asks()
    qtbot.waitUntil(lambda: bench.work.begun == [0])
    bench.jobs.close()
    bench.asks("late")
    bench.work.end(3)
    bench.jobs.wait()
    qtbot.wait(20)
    assert (bench.work.begun, bench.screen.shows) == ([0], [])


def test_waiting_lets_the_last_job_end(bench: Bench) -> None:
    ended = []

    def slowly(_: Snapshot) -> None:
        time.sleep(0.1)
        ended.append(1)

    bench.asks(work=slowly)
    bench.jobs.close()
    bench.jobs.wait()
    assert ended == [1]


def test_all_work_is_done_by_the_core() -> None:
    """Python in another thread takes turns with the page, so typing would be slower. That a
    function of the core lets go of Python's lock is tested in `test_project_binding.py`."""
    asked = []
    for path in Path(ecrit.__file__).parent.rglob("*.py"):
        tree = ast.parse(path.read_text(encoding="utf-8"))
        from_core = {
            name.asname or name.name
            for node in ast.walk(tree)
            if isinstance(node, ast.ImportFrom) and node.module == "ecrit._core"
            for name in node.names
        }
        for node in ast.walk(tree):
            if isinstance(node, ast.Call) and ast.unparse(node.func).endswith("jobs.ask"):
                work = ast.unparse(node.args[2])
                assert work in from_core, f"{path.name}:{node.lineno} has {work} done"
                asked.append(work)
    assert set(asked) == {"count_words"}


# The word count


@pytest.fixture
def program(qapp: QApplication, tmp_path: Path) -> Iterator[Program]:
    script = tmp_path / "salt.fountain"
    script.write_text(f"{'word ' * 4_208}\n\nRain falls.\n", encoding="utf-8")
    program = Program(script, tmp_path / "data")
    program.show()
    assert QTest.qWaitForWindowActive(program.window)
    yield program
    program._close_anyway()
    program.jobs.wait()
    program.history.close()
    program.window.deleteLater()
    qapp.sendPostedEvents(None, QEvent.Type.DeferredDelete)


def types(program: Program, text: str) -> None:
    for letter in text:
        QTest.keyClick(program.window.windowHandle(), letter)


def test_the_count_stands_in_the_window(program: Program, qtbot: QtBot) -> None:
    count = program.window.count
    qtbot.waitUntil(lambda: count.text() == "4,210 words")
    assert count.isVisible() and count.fontInfo().pixelSize() >= 16
    types(program, "a b ")
    qtbot.waitUntil(lambda: count.text() == "4,212 words")
    qtbot.wait(OLD_MS + 100)
    assert count.text() == "4,212 words"  # It is not taken for an old one later.
    program.page.selectAll()
    types(program, "x")
    qtbot.waitUntil(lambda: count.text() == "1 word")
    program.page.undo()
    program.page.undo()
    qtbot.waitUntil(lambda: count.text() == "4,210 words")
    program.page.selectAll()
    types(program, "-")
    qtbot.waitUntil(lambda: count.text() == "0 words")


def test_an_old_number_does_not_stand_for_long(
    program: Program, qtbot: QtBot, monkeypatch: pytest.MonkeyPatch
) -> None:
    count, work = program.window.count, Work()
    qtbot.waitUntil(lambda: count.text() == "4,210 words")
    monkeypatch.setattr(word_count, "count_words", work)
    began = time.monotonic()
    types(program, "a")
    qtbot.wait(OLD_MS // 2)
    assert count.text() == "4,210 words" or time.monotonic() - began > OLD_MS / 1_000
    types(program, "b")
    qtbot.waitUntil(lambda: not program.live._waiting)
    # The number does not get younger by that. Qt's timers may be off by a twentieth.
    assert count._old.remainingTime() < 1.1 * OLD_MS - 1_000 * (time.monotonic() - began)
    qtbot.waitUntil(lambda: count.text() == COUNTING)
    assert time.monotonic() - began > 0.9 * OLD_MS / 1_000
    assert count._old.isActive() is False
    work.end(2)
    qtbot.waitUntil(lambda: count.text() == f"{program.part.version:,} words")
    qtbot.wait(OLD_MS + 50)
    assert count.text() == f"{program.part.version:,} words"


def test_counting_that_fails_is_told_once(
    program: Program, qtbot: QtBot, monkeypatch: pytest.MonkeyPatch
) -> None:
    count, right = program.window.count, word_count.count_words
    qtbot.waitUntil(lambda: count.text() == "4,210 words")
    monkeypatch.setattr(word_count, "count_words", lambda _: 1 / 0)
    types(program, "a")
    qtbot.waitUntil(lambda: count.text() == NOT_COUNTED)
    assert program.messages.text("count") == sentences.NO_COUNT
    program.messages.take_back("count")
    types(program, "b")
    qtbot.waitUntil(lambda: not program.jobs._running and not program.live._waiting)
    assert count.text() == NOT_COUNTED and program.messages.text("count") is None
    # The next change may be one that it can count again.
    monkeypatch.setattr(word_count, "count_words", right)
    types(program, " ")
    qtbot.waitUntil(lambda: count.text() == "4,211 words")


def test_a_count_that_cannot_listen_shows_no_number(
    program: Program, qtbot: QtBot, monkeypatch: pytest.MonkeyPatch
) -> None:
    count = program.window.count
    qtbot.waitUntil(lambda: count.text() == "4,210 words")
    monkeypatch.setattr(count, "follow", lambda _: 1 / 0)
    types(program, "a")
    qtbot.waitUntil(lambda: count.text() == NOT_COUNTED)
    assert program.messages.text("count") == sentences.NO_COUNT


def test_a_window_that_was_closed_shows_no_new_number(
    program: Program, qtbot: QtBot, monkeypatch: pytest.MonkeyPatch
) -> None:
    count, work = program.window.count, Work()
    qtbot.waitUntil(lambda: count.text() == "4,210 words")
    monkeypatch.setattr(word_count, "count_words", work)
    types(program, "a")
    qtbot.waitUntil(lambda: len(work.begun) == 1)
    assert program.window.close()
    work.end()
    program.jobs.wait()
    qtbot.wait(20)
    assert count.text() in ("4,210 words", COUNTING)


def test_counting_goes_on_if_the_window_stays_open(
    program: Program, qtbot: QtBot, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(program, "_close_history", lambda: program._stay("for a test"))
    assert not program.window.close()
    types(program, "a ")
    qtbot.waitUntil(lambda: program.window.count.text() == "4,211 words")


def test_the_function_that_counts_is_from_the_core() -> None:
    assert word_count.count_words is _core.count_words
