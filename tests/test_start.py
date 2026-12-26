# SPDX-License-Identifier: GPL-3.0-or-later
"""The program between its window and its history, in cases that a real disk brings about too
rarely for a test. Everything else about it is in `tests/program/`."""

from collections.abc import Callable, Iterator
from pathlib import Path
from types import SimpleNamespace

import pytest
from PySide6.QtCore import QEvent
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication, QPushButton

from ecrit._core import HistoryFault
from ecrit.app import histories, sentences, start
from ecrit.app.start import Program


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
    program._close_anyway()
    program.jobs.wait()
    program.history.close()
    program.window.deleteLater()
    qapp.sendPostedEvents(None, QEvent.Type.DeferredDelete)


def types(program: Program, text: str) -> None:
    for letter in text:
        QTest.keyClick(program.window.windowHandle(), letter)


def names(program: Program) -> list[str]:
    return [own.text() for own in program.window.findChildren(QPushButton) if own.isVisible()]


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
    program._copy_everything()
    assert "abRain." in QApplication.clipboard().text()
    assert names(program) == [sentences.COPY_ALL, sentences.CLOSE_ANYWAY]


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
    assert names(program) == [sentences.FINE] * 2
    program._look()
    QApplication.processEvents()
    assert names(program) == [sentences.FINE] * 2
