# SPDX-License-Identifier: GPL-3.0-or-later
"""Attacks on the window. Each of these fails as long as its fault is there."""

import sys
from pathlib import Path

import pytest
from PySide6.QtCore import QEvent, Qt
from PySide6.QtWidgets import QApplication, QMessageBox
from test_documents import compose, field, titled
from test_scenes import Desk, opens
from test_start import Ledger, program, types
from test_unnoticed import like

from ecrit.app import opening, start
from ecrit.app.start import Program
from ecrit.app.trouble import APP

__all__ = ["opens", "program", "titled"]
STEPS = 3_000


def test_giving_up_a_composition_leaves_the_title_as_it_was(titled: Desk) -> None:
    """On the page what is selected stays until the input method has finished, so that giving up
    changes nothing. In the title it is gone with the first letter."""
    script = titled.program.script
    titled.press(Qt.Key.Key_A, Qt.KeyboardModifier.ControlModifier)
    compose(field(titled), "に")
    compose(field(titled), "")  # The writer has pressed Escape.
    assert (field(titled).text, script.title()) == ("Low Water", "Low Water")


class Panic(BaseException):
    """As `pyo3_runtime.PanicException`, which is no `Exception`."""


def breaks(*_: object) -> None:
    raise Panic("for a test")


def test_a_script_opens_although_its_history_breaks_the_core(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """As with every other fault of a history. Now the program ends, and nobody hears why."""
    monkeypatch.setattr(opening, "History", breaks)
    script = tmp_path / "salt.fountain"
    script.write_text("INT. HUT\n")
    try:
        opened = opening.open_script(script, tmp_path / "histories", lambda: None)
    except Panic:
        opened = None
    assert opened is not None, "the panic goes all the way up"
    assert (opened.project is not None, opened.history) == (True, None)
    assert opened.why_not.endswith("Nothing you type here is being kept.")


def test_a_script_that_breaks_the_core_is_told(
    qapp: QApplication, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The words can be read, but no project can be made of them, with a history or without."""

    class Project:
        resume = staticmethod(lambda _: None)
        __init__ = breaks

    told: list[str] = []
    # The program puts these back itself when it ends as it should.
    monkeypatch.setattr(sys, "excepthook", sys.excepthook)
    monkeypatch.setattr(APP, "handlers", list(APP.handlers))
    monkeypatch.setattr(opening, "Project", Project)
    monkeypatch.setattr(QMessageBox, "critical", lambda *said: told.append(said[2]))
    script = tmp_path / "salt.fountain"
    script.write_text("INT. HUT\n")
    try:
        code = start.run(script, tmp_path / "data")
    except Panic:
        code = None
    assert (code, len(told)) == (1, 1), "the program ends without a word"
    assert "could not be opened" in told[0] or "cannot be opened" in told[0]


CLAIM = "nothing was lost"


def test_nothing_was_lost_is_not_said_before_anybody_knows(
    qapp: QApplication, tmp_path: Path, qtbot
) -> None:
    """Somebody deletes the files of the history while the window is open, and a part of them was
    damaged. Écrit begins a new file at once, and only then reads the older one to its end."""
    script, data = tmp_path / "salt.fountain", tmp_path / "data"
    script.write_text("INT. HUT\n\nRain.\n")
    opened = opening.open_script(script, data / "histories", lambda: None)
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
            size = file.stat().st_size
            with file.open("r+b") as history:
                history.seek(size // 3 // 4096 * 4096)
                history.write(b"\xff" * (size // 3 // 4096 * 4096))
        for file in folder.iterdir():
            file.unlink()

        program.page.setFocus()
        types(program, "a")

        def is_told() -> bool:
            said.append(program.messages.text("keeping") or "")
            return any(program.messages.text(f"found {n}") for n in range(1, 9))

        qtbot.waitUntil(is_told, timeout=20_000)
        assert program.history.found().lost or "not reach back" in program.messages.text("found 1")
        assert not any(CLAIM in text for text in said), "said although nobody knew it yet"
    finally:
        program.close_anyway()
        program.jobs.wait()
        program.history.close()
        program.window.deleteLater()
        qapp.sendPostedEvents(None, QEvent.Type.DeferredDelete)


def test_a_loss_that_comes_to_light_later_takes_the_claim_back(program: Program) -> None:
    """Both messages would stand there at once, and say the opposite of each other."""
    good, found = program.history.standing(), program.history.found()
    standing = like(good, keeping="not_kept", reason="gone", troubles=1)
    ledger = Ledger(program, standing=lambda: standing, acknowledge=lambda _: None)
    program._look()
    ledger.otherwise["standing"] = lambda: like(good, troubles=1)
    program._look()
    ledger.otherwise["found"] = lambda: like(found, lost=3)
    program._look()
    assert "Undo does not reach back" in program.messages.text("found 1")
    assert CLAIM not in (program.messages.text("keeping") or "")
