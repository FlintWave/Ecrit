# SPDX-License-Identifier: GPL-3.0-or-later
"""What the program did right, and no test would have noticed if it had stopped doing so. Each of
these was seen to fail with the fault that it is about."""

from pathlib import Path
from types import SimpleNamespace

import pytest
from PySide6.QtCore import Qt
from PySide6.QtWidgets import QApplication
from test_documents import compose, field, makes, titled
from test_scenes import HUT, PIER, Desk, opens
from test_start import Ledger, program

from ecrit._core import CoreRefusal, History, Project
from ecrit.app import histories, opening
from ecrit.app.opening import open_script
from ecrit.app.start import Program
from ecrit.ui import title as title_module

__all__ = ["opens", "program", "titled"]
Key, Mod = Qt.Key, Qt.KeyboardModifier


def like(real: object, **otherwise: object) -> SimpleNamespace:
    """The same as something from the core, with one thing that is otherwise."""
    known = {name: getattr(real, name) for name in dir(real) if not name.startswith("_")}
    return SimpleNamespace(**known | otherwise)


# What is said


@pytest.mark.parametrize("less", [{"lost": 3}, {"is_end_unknown": True}, {"missing": ("x",)}])
def test_after_a_loss_nobody_says_that_nothing_was_lost(program: Program, less: dict) -> None:
    good, found = program.history.standing(), program.history.found()
    ledger = Ledger(
        program,
        standing=lambda: like(good, keeping="not_kept", reason="gone", troubles=1),
        found=lambda: like(found, **less),
        acknowledge=lambda _: ledger.otherwise.update(found=lambda: found),
    )
    program._look()
    ledger.otherwise["standing"] = lambda: like(good, troubles=1)
    program._look()
    over = program.messages.text("keeping")
    assert "being kept again" in over and "nothing was lost" not in over


def test_a_slow_disk_is_told_until_it_has_caught_up(program: Program) -> None:
    good = program.history.standing()
    ledger = Ledger(program, standing=lambda: like(good, keeping="behind"))
    program._look()
    assert "disk is slow" in program.messages.text("keeping")
    ledger.otherwise["standing"] = lambda: good
    program._look()
    assert "disk is slow" not in program.messages.text("keeping")


# What the writer has typed last


def test_closing_finishes_what_is_composed_in_the_title(
    titled: Desk, monkeypatch: pytest.MonkeyPatch
) -> None:
    own, program = field(titled), titled.program
    method = SimpleNamespace(commit=lambda: compose(own, "", "語"), reset=lambda: compose(own, ""))
    monkeypatch.setattr(
        title_module, "QGuiApplication", SimpleNamespace(inputMethod=lambda: method)
    )
    compose(own, "ご")
    assert program.script.title() == "Low Water"
    assert program.may_close()
    # The history is closed by now, so what comes later would be lost.
    assert program.script.title() == "Low Water語"


def test_everything_that_is_copied_has_the_last_words_of_the_page(
    titled: Desk, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Also when no core has them any more, and there are plan documents."""
    program = titled.program
    makes(titled, "Outline", "One.")
    program.show_script()
    titled.window.show_page()

    def fails(*_: object) -> None:
        refusal = CoreRefusal("The script core stopped.")
        refusal.reason = "stopped"
        raise refusal

    monkeypatch.setattr(program.part, "replace", fails)
    program.page.strict = False
    program.page.textCursor().insertText("X")  # As Qt does by itself now and then.
    QApplication.processEvents()
    assert program.page.is_behind
    assert (program.page.words[:2], program.script.words()[:2]) == ("XI", "IN")
    program.copy_everything()
    copied = QApplication.clipboard().text()
    assert copied == f"Low Water\n\nX{HUT}\nRain.\n{PIER}\nWind.\n\nOutline\n\nOne."


def test_what_is_typed_after_a_look_at_the_page_is_a_step_of_its_own(titled: Desk) -> None:
    """The cursor in the title stands where it stood, and hardly any time has gone by."""
    titled.page.clock = lambda: 1_000
    titled.type("a")
    titled.window.show_page()
    titled.window.go_to_title()
    titled.type("b")
    assert field(titled).text == "Low Waterab"
    titled.press(Key.Key_Z, Mod.ControlModifier)
    assert field(titled).text == "Low Watera"


# Which history belongs to which file


def test_a_damaged_history_may_have_had_changes(tmp_path: Path) -> None:
    """None is left in it, and nobody can know whether there were any. So the file that another
    program has changed is not opened as if there had been none."""
    script, root = tmp_path / "salt.fountain", tmp_path / "histories"
    script.write_text("INT. HUT\n\nRain.\n")
    open_script(script, root, lambda: None).history.close()
    [mark] = root.glob("*/history/flushed")
    mark.write_bytes(b"This is no mark.")
    script.write_text("Snow.\n")
    opened = open_script(script, root, lambda: None)
    if opened.history is not None:
        opened.history.close()
    assert opened.project is None and "still has your own changes" in opened.why_not


def test_a_history_knows_its_file_before_it_has_a_project(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The program can end between the two. A project whose file nobody knows could be taken for
    that of a file with other words."""
    known = []

    class Watched:
        resume = staticmethod(Project.resume)

        def __init__(self, *read: object) -> None:
            self.real = Project(*read)

        def __getattr__(self, name: str) -> object:
            return getattr(self.real, name)

        def keep(self, history: History) -> None:
            known.append(history.last_file())
            self.real.keep(history)

    monkeypatch.setattr(opening, "Project", Watched)
    script, root = tmp_path / "salt.fountain", tmp_path / "histories"
    script.write_text("INT. HUT\n\nRain.\n")
    open_script(script, root, lambda: None).history.close()
    [file] = known
    [place] = histories._all(root)[0]
    assert file is not None and file.sha256.hex() == place.sha256
