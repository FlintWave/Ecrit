# SPDX-License-Identifier: GPL-3.0-or-later
"""The program between its window and its history, in cases that a real disk brings about too
rarely for a test. Everything else about it is in `tests/program/`."""

import sys
from collections.abc import Callable, Iterator
from pathlib import Path
from types import SimpleNamespace

import pytest
from PySide6.QtCore import QEvent, QPoint
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication, QMessageBox, QPushButton

from ecrit._core import HistoryFault
from ecrit.app import histories, sentences, start
from ecrit.app.start import Program
from ecrit.ui.messages import Words


class Ledger:
    """The real history of a program, with one thing about it that is otherwise."""

    def __init__(self, program: Program, **otherwise: object) -> None:
        self.real, self.otherwise = program.history, otherwise
        program.history = self

    def __getattr__(self, name: str) -> object:
        return self.otherwise[name] if name in self.otherwise else getattr(self.real, name)


def failing(reason: str, calls: list[str]) -> Callable[..., object]:
    def fails(**_: object) -> None:
        calls.append(reason)
        fault = HistoryFault("for a test")
        fault.reason = reason
        raise fault

    return fails


@pytest.fixture
def program(qapp: QApplication, tmp_path: Path) -> Iterator[Program]:
    script = tmp_path / "salt.fountain"
    script.write_bytes(b"Rain.\n")
    program = Program(script, tmp_path / "data")
    program.show()
    assert QTest.qWaitForWindowActive(program.window)
    qapp.processEvents()
    yield program
    if isinstance(program.history, Ledger):
        program.history = program.history.real
    qapp.clipboard().clear()
    program.close_anyway()
    program.jobs.wait()
    program.history.close()
    program.window.deleteLater()
    qapp.sendPostedEvents(None, QEvent.Type.DeferredDelete)


def types(program: Program, text: str) -> None:
    for letter in text:
        QTest.keyClick(program.window.windowHandle(), letter)


def names(program: Program) -> list[str]:
    """The buttons of the messages."""
    found = program.messages.findChildren(QPushButton)
    return [own.text() for own in found if own.isVisible()]


def test_a_history_that_takes_nothing_more_stops_the_page(program: Program) -> None:
    """Its files went away in the middle of closing. It drops what comes then, and says nothing."""
    types(program, "a")
    stuck = SimpleNamespace(
        **{
            name: getattr(program.history.standing(), name)
            for name in ("keeping", "reason", "handed_over", "troubles", "mistake")
        }
    )
    Ledger(program, close=failing("gone", []), standing=lambda: stuck)
    assert not program.window.close()
    assert "was deleted or moved" in program.messages.text("closing")
    types(program, "b")
    QApplication.processEvents()
    assert program.messages.text("closing") == sentences.CUT_OFF
    types(program, "c")
    assert program.page.toPlainText() == "abRain."
    assert not program.window.close() and program.page.isReadOnly()
    program.copy_everything()
    assert "abRain." in QApplication.clipboard().text()
    assert names(program) == ["Copy Everything", "Close Anyway"]


def test_a_history_that_goes_on_after_closing_failed(program: Program) -> None:
    Ledger(program, close=failing("full", []))
    assert not program.window.close()
    types(program, "ab")
    QApplication.processEvents()
    assert not program.page.isReadOnly()
    assert program.messages.text("closing").startswith("Écrit is staying open")


def test_a_slow_disk_is_asked_ten_times(program: Program, qtbot) -> None:
    calls: list[str] = []
    Ledger(program, close=failing("no_answer", calls))
    assert not program.window.close()
    assert program.messages.text("closing") == sentences.STILL_KEEPING
    assert not program.window.close() and len(calls) == 1  # One is under way already.
    qtbot.waitUntil(lambda: len(calls) == start.ATTEMPTS)
    assert "Wait a little" in program.messages.text("closing")
    types(program, "a")
    assert program.page.toPlainText() == "aRain."
    assert not program.window.close()  # And from the start.
    qtbot.waitUntil(lambda: len(calls) == 2 * start.ATTEMPTS)


def test_the_window_stays_if_nobody_would_find_the_history(
    program: Program, monkeypatch: pytest.MonkeyPatch
) -> None:
    def fails(_: histories.Place) -> None:
        raise OSError(28, "No space left on device")

    monkeypatch.setattr(histories, "look_after", fails)
    assert not program.window.close()
    assert program.messages.text("closing") == sentences.CUT_OFF
    assert program.page.isReadOnly()


def test_what_comes_to_light_later_is_told_too(program: Program, qtbot) -> None:
    """Also if it reads the same as what was told before."""
    empty = program.history.found()
    parts = {name: getattr(empty, name) for name in dir(empty) if not name.startswith("_")}
    waiting = [SimpleNamespace(**parts | {"lost": number}) for number in (1, 2)]
    acknowledged = []

    def acknowledge(found: object) -> None:
        assert found is waiting[0]
        acknowledged.append(waiting.pop(0))

    Ledger(program, found=lambda: waiting[0] if waiting else empty, acknowledge=acknowledge)
    program._look()
    assert acknowledged == []
    qtbot.waitUntil(lambda: len(acknowledged) == 2)
    assert names(program) == ["OK", "OK"]
    program._look()
    QApplication.processEvents()
    assert names(program) == ["OK", "OK"]


def test_a_document_of_which_something_may_be_missing_is_named(program: Program) -> None:
    program.new_document()
    types(program, "Outline")
    empty = program.history.found()
    parts = {name: getattr(empty, name) for name in dir(empty) if not name.startswith("_")}
    found = SimpleNamespace(**parts | {"lost": 1, "older": (program.part.id,)})
    Ledger(program, found=lambda: found, acknowledge=lambda _: None)
    program._look()
    said = [own.text() for own in program.messages.findChildren(Words)]
    assert any("may be missing in the document “Outline”." in words for words in said)


def test_a_mistake_while_closing_keeps_the_window_open(program: Program, caplog) -> None:
    def fails(**_: object) -> None:
        raise ZeroDivisionError

    Ledger(program, close=fails)
    types(program, "a")
    assert not program.window.close()
    assert program.messages.text("closing") == sentences.NOT_CLOSED
    assert names(program) == ["Copy Everything", "Close Anyway"]
    assert [own.message for own in caplog.records] == ["Closing has failed."]
    # Typing goes on, and it is tried again.
    types(program, "b")
    assert program.page.toPlainText() == "abRain."
    program.history = program.history.real
    assert program.window.close()


def test_the_order_in_which_things_end(program: Program, monkeypatch: pytest.MonkeyPatch) -> None:
    """What is being composed is finished, and nothing can be typed any more. Then the history is
    closed, then the jobs, then the settings are written, and then the window is gone."""
    ended = []

    def note(what: str, act: Callable[..., object]) -> Callable[..., object]:
        def noted(*given: object, **named: object) -> object:
            is_held = program.page.isReadOnly()
            ended.append((what, is_held, program.window.isVisible()))
            return act(*given, **named)

        return noted

    Ledger(program, close=note("history", program.history.close))
    monkeypatch.setattr(program.jobs, "close", note("jobs", program.jobs.close))
    monkeypatch.setattr(program.settings, "save", note("settings", program.settings.save))
    assert program.window.close()
    assert ended == [("history", True, True), ("jobs", True, True), ("settings", True, True)]
    assert not program.window.isVisible()


@pytest.mark.parametrize("mistake", [OSError(28, "No space"), ZeroDivisionError()])
def test_settings_never_keep_the_window_open(
    program: Program, monkeypatch: pytest.MonkeyPatch, mistake: Exception
) -> None:
    def fails() -> None:
        raise mistake

    monkeypatch.setattr(program.settings, "save", fails)
    types(program, "a")
    assert program.window.close()


def test_a_program_that_cannot_start_says_so(
    qapp: QApplication, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    script = tmp_path / "salt.fountain"
    script.write_bytes(b"Rain.\n")
    said = []

    def fails(*_: object) -> None:
        raise ValueError("Rain.")

    monkeypatch.setattr(start, "Window", fails)
    monkeypatch.setattr(QMessageBox, "critical", lambda _, title, text: said.append((title, text)))
    before = sys.excepthook
    assert start.run(script, tmp_path / "data") == 1
    log = tmp_path / "data" / "ecrit.log"
    assert said == [("Écrit", f"{sentences.NOT_STARTED} {sentences.noted(log)}")]
    text = log.read_text("utf-8")
    assert "Écrit could not start.\n  ValueError\n" in text and "Rain" not in text
    assert script.read_bytes() == b"Rain.\n" and sys.excepthook is before


def test_a_mistake_before_the_window_is_told_in_it(
    qapp: QApplication, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    def fails() -> None:
        sys.excepthook(ValueError, ValueError(), None)

    def look() -> int:
        [window] = [own for own in qapp.topLevelWidgets() if own.isVisible()]
        told.append(window.messages.text("trouble"))
        assert window.close()
        window.deleteLater()
        qapp.sendPostedEvents(None, QEvent.Type.DeferredDelete)
        return 0

    told = []
    script = tmp_path / "salt.fountain"
    script.write_bytes(b"Rain.\n")
    monkeypatch.setattr(start.fonts, "script_font", fails)
    monkeypatch.setattr(QApplication, "exec", staticmethod(look))
    assert start.run(script, tmp_path / "data") == 0
    assert told[0].startswith(sentences.WENT_WRONG)


@pytest.mark.parametrize("at_top", [False, True])
def test_the_line_stays_where_it_is_when_the_text_grows(
    qapp: QApplication, tmp_path: Path, at_top: bool
) -> None:
    script = tmp_path / "salt.fountain"
    script.write_bytes(b"".join(b"Rain %d falls on the pier.\n\n" % n for n in range(400)))
    program = Program(script, tmp_path / "data")
    program.show()
    page = program.page
    page.go_to(page.ids[200])
    if at_top:  # The line with the cursor is out of view, so the first line that shows counts.
        page.verticalScrollBar().setValue(0)
    qapp.processEvents()

    def line() -> tuple[str, int]:
        cursor = page.cursorForPosition(QPoint(0, 0)) if at_top else page.textCursor()
        return cursor.block().text(), page.cursorRect(cursor).top()

    text, top = line()
    for percent in (125, 200, 100):
        program.set_text_size(percent)
        qapp.processEvents()
        now, y = line()
        assert now == text and abs(y - top) <= 2, percent
    program.close_anyway()
    program.jobs.wait()
    program.history.close()
    program.window.deleteLater()
    qapp.sendPostedEvents(None, QEvent.Type.DeferredDelete)
