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
from ecrit.app import histories, opening, sentences, start
from ecrit.app.opening import open_script
from ecrit.app.start import Program
from ecrit.ui.messages import Words


class Ledger:
    """The real history of a program, with one thing about it that is otherwise."""

    def __init__(self, program: Program, **otherwise: object) -> None:
        self.real, self.otherwise = program.history, otherwise
        program.history = self

    def __getattr__(self, name: str) -> object:
        return self.otherwise[name] if name in self.otherwise else getattr(self.real, name)


def like(real: object, **otherwise: object) -> SimpleNamespace:
    """The same as something from the core, with one thing that is otherwise."""
    known = {name: getattr(real, name) for name in dir(real) if not name.startswith("_")}
    return SimpleNamespace(**known | otherwise)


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
    stuck = like(program.history.standing())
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
    waiting = [like(empty, lost=number) for number in (1, 2)]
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
    found = like(program.history.found(), lost=1, older=(program.part.id,))
    Ledger(program, found=lambda: found, acknowledge=lambda _: None)
    program._look()
    said = [own.text() for own in program.messages.findChildren(Words)]
    assert any("may be missing in the document “Outline”." in words for words in said)


LOST, MISSING = "nothing was lost", "Nothing is missing"
"""What nobody may say as long as an older file is being read, or beside a loss."""


@pytest.mark.parametrize("is_lost", [False, True])
def test_that_nothing_was_lost_is_only_said_once_it_is_known(
    program: Program, is_lost: bool
) -> None:
    """After trouble Écrit begins a new file at once. It reads the older one later."""
    good, found = program.history.standing(), program.history.found()
    ledger = Ledger(program, acknowledge=lambda _: None)

    def now(what: dict, **stands: object) -> list[str]:
        ledger.otherwise["found"] = lambda: like(found, **what)
        ledger.otherwise["standing"] = lambda: like(good, troubles=1, **stands)
        program._look()
        return [program.messages.text(key) for key in ("found 1", "keeping")]

    now({}, keeping="not_kept", reason="damaged")
    [damaged, over] = now({"damaged": "x"}, is_reading_older=True)
    assert damaged == "What Écrit has kept of your changes was damaged. It has been repaired."
    assert over == "For a while your changes could not be kept. They are being kept again."
    if is_lost:
        assert now({"damaged": "x", "lost": 3}, is_reading_older=False) == [damaged, over]
        assert "Undo does not reach back" in program.messages.text("found 2")
        assert names(program) == ["OK", "OK", "OK"]
    else:
        [damaged, over] = now({"damaged": "x"}, is_reading_older=False)
        assert damaged.endswith(f"repaired. {MISSING}.") and over.endswith(f"again, and {LOST}.")
        assert names(program) == ["OK", "OK"]


def test_a_loss_that_comes_to_light_later_takes_back_what_was_said(program: Program) -> None:
    """The messages would stand there at once, and say the opposite of each other."""
    good, found = program.history.standing(), program.history.found()
    standing = like(good, keeping="not_kept", reason="gone", troubles=1)
    ledger = Ledger(program, standing=lambda: standing, acknowledge=lambda _: None)
    program._look()
    ledger.otherwise["standing"] = lambda: like(good, troubles=1)
    ledger.otherwise["found"] = lambda: like(found, damaged="x")
    program._look()
    assert LOST in program.messages.text("keeping")
    assert MISSING in program.messages.text("found 1")
    ledger.otherwise["found"] = lambda: like(found, damaged="x", lost=3)
    program._look()
    assert "Undo does not reach back" in program.messages.text("found 2")
    assert program.messages.text("found 1").endswith("It has been repaired.")
    assert program.messages.text("keeping").endswith("They are being kept again.")


def test_a_message_that_the_writer_took_away_does_not_come_back(program: Program) -> None:
    good, found = program.history.standing(), program.history.found()
    ledger = Ledger(program, standing=lambda: like(good, keeping="behind", troubles=1))
    program._look()
    ledger.otherwise |= {
        "standing": lambda: like(good, troubles=1, is_reading_older=True),
        "found": lambda: like(found, damaged="x"),
        "acknowledge": lambda _: ledger.otherwise.update(found=lambda: found),
    }
    program._look()
    for key in ("keeping", "found 1"):
        program.has_read(key)
    ledger.otherwise["found"] = lambda: found
    ledger.otherwise["standing"] = lambda: like(good, troubles=1)
    program._look()
    assert names(program) == [] and not program.messages.isVisible()


def test_what_is_only_known_from_the_opening_is_told_once(program: Program, qtbot) -> None:
    """The history has something new to say before anybody can have read the first message. Without
    what is known from the opening it would read otherwise, and stand there beside the first."""
    found = program.history.found()
    ledger = Ledger(program, found=lambda: like(found, lost=1))
    ledger.otherwise["acknowledge"] = lambda _: ledger.otherwise.update(found=lambda: found)
    program._at_opening = {"is_older": True, "is_from_file": False}
    program._look()
    program._look()
    qtbot.waitUntil(lambda: ledger.otherwise["found"]() is found)
    program._look()
    assert "wrote last may be missing" in program.messages.text("found 1")
    assert names(program) == ["OK"]


STEPS = 3_000


def test_nothing_was_lost_is_not_said_while_a_real_file_is_read(
    qapp: QApplication, tmp_path: Path, qtbot
) -> None:
    """Somebody deletes the files of the history while the window is open, and a part of them was
    damaged. Écrit begins a new file at once, and only then reads the older one to its end."""
    if sys.platform == "win32":
        return  # Nobody can delete files there that are open.
    script, data = tmp_path / "salt.fountain", tmp_path / "data"
    script.write_text("INT. HUT\n\nRain.\n")
    opened = open_script(script, data / "histories", lambda: None)
    project = opened.project
    first, _, words = project.snapshot(project.draft).paragraphs()[0]
    end = first, len(words)
    for number in range(STEPS):
        project.replace(project.draft, end, end, f"w{number} ", "typing", 0, end, end)
        project.end_step()
    opened.history.close()

    program = Program(script, data)
    said: list[str] = []
    try:
        program.show()
        qapp.processEvents()
        [folder] = data.glob("histories/*/history")
        for file in folder.glob("*.db"):
            third = file.stat().st_size // 3 // 4096 * 4096
            with file.open("r+b") as history:
                history.seek(third)
                history.write(b"\xff" * third)
        for file in folder.iterdir():
            file.unlink()
        program.page.setFocus()
        types(program, "a")

        def is_told() -> bool:
            said.extend(filter(None, map(program.messages.text, ("keeping", "found 1"))))
            return any("not reach back" in text for text in said)

        qtbot.waitUntil(is_told, timeout=60_000)
        assert any("being kept again" in text for text in said)
        assert not any(LOST in text or MISSING in text for text in said)
    finally:
        program.close_anyway()
        program.jobs.wait()
        program.history.close()
        program.window.deleteLater()
        qapp.sendPostedEvents(None, QEvent.Type.DeferredDelete)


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


def test_a_script_that_breaks_the_core_is_told(
    qapp: QApplication, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The words can be read, but no project can be made of them, with a history or without."""

    class Panic(BaseException):
        """As that of the core, which is no `Exception`."""

    class Project:
        resume = staticmethod(lambda _: None)

        def __init__(self, *_: object) -> None:
            raise Panic("Rain.")

    said = []
    monkeypatch.setattr(opening, "Project", Project)
    monkeypatch.setattr(QMessageBox, "critical", lambda _, title, text: said.append(text))
    script = tmp_path / "salt.fountain"
    script.write_bytes(b"Rain.\n")
    before = sys.excepthook
    assert start.run(script, tmp_path / "data") == 1
    log = tmp_path / "data" / "ecrit.log"
    assert said == [f"{sentences.breaks_on(script)} {sentences.noted(log)}"]
    assert said[0].startswith("salt.fountain cannot be opened, because Écrit makes a mistake")
    assert "Rain" not in log.read_text("utf-8")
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
