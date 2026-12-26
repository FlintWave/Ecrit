# SPDX-License-Identifier: GPL-3.0-or-later
"""Attacks on the window. Each of these fails as long as its fault is there."""

import sys
from pathlib import Path

import pytest
from PySide6.QtCore import Qt
from PySide6.QtWidgets import QApplication, QMessageBox
from test_documents import compose, field, titled
from test_scenes import Desk, opens

from ecrit.app import opening, sentences, start
from ecrit.app.trouble import APP

__all__ = ["opens", "titled"]


def test_giving_up_a_composition_leaves_the_title_as_it_was(titled: Desk) -> None:
    """On the page what is selected stays until the input method has finished, so that giving up
    changes nothing. In the title it is gone with the first letter."""
    script = titled.program.script
    titled.press(Qt.Key.Key_A, Qt.KeyboardModifier.ControlModifier)
    compose(field(titled), "に")
    compose(field(titled), "")  # The writer has pressed Escape.
    assert (field(titled).text, script.title()) == ("Low Water", "Low Water")


def test_a_core_that_breaks_while_a_script_is_opened_is_told(
    qapp: QApplication, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A panic of the core is no `Exception`, so the program ends and nobody hears why."""

    class Panic(BaseException):
        """As `pyo3_runtime.PanicException`."""

    def breaks(*_: object) -> None:
        raise Panic("for a test")

    told: list[str] = []
    # The program puts these back itself when it ends as it should.
    monkeypatch.setattr(sys, "excepthook", sys.excepthook)
    monkeypatch.setattr(APP, "handlers", list(APP.handlers))
    monkeypatch.setattr(opening, "History", breaks)
    monkeypatch.setattr(QMessageBox, "critical", lambda *said: told.append(said[2]))
    script = tmp_path / "salt.fountain"
    script.write_text("INT. HUT\n")
    try:
        code = start.run(script, tmp_path / "data")
    except Panic:
        code = None
    assert code == 1 and told[0].startswith(sentences.NOT_STARTED)
