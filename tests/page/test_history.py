# SPDX-License-Identifier: GPL-3.0-or-later
"""A page whose project is kept. The writer sees nothing of the history, whatever that has to do."""

import time
from pathlib import Path

import pytest
from PySide6.QtCore import QPoint, Qt
from PySide6.QtWidgets import QApplication

from ecrit._core import CoreRefusal, History, Project
from ecrit.app.live import LivePart
from ecrit.ui.page import ScriptPage

UNDO = Qt.Key.Key_Z, Qt.KeyboardModifier.ControlModifier


class Reading:
    """A part whose next steps to undo are still being read from the history."""

    def __init__(self, part: LivePart) -> None:
        self._part = part
        self.is_there = False

    def __getattr__(self, name: str):
        return getattr(self._part, name)

    def labels(self) -> tuple[str | None, str | None]:
        undo, redo = self._part.labels()
        return undo if self.is_there else "", redo

    def undo(self, now_ms: int) -> object:
        if self.is_there:
            return self._part.undo(now_ms)
        refusal = CoreRefusal("The older steps are still being read.")
        refusal.reason = "not_yet"
        raise refusal


@pytest.fixture
def script(open_page):
    writer = open_page("one", "two", "three")
    writer.place(2, 5)
    return writer


@pytest.fixture
def reading(script) -> Reading:
    """Three steps have been made, and are still to be read."""
    for letter in "abc":
        script.type(letter)
        script.page.part.end_step()
    part = Reading(script.part)
    script.page._part = part
    return part


def arrives(script, reading: Reading) -> None:
    reading.is_there = True
    script.page.look_again.emit()


def test_undo_goes_on_by_itself_when_older_steps_have_arrived(script, reading, signals) -> None:
    heard = signals(script.page, "stopped"), signals(script.page, "changed")
    before = script.texts
    script.press(*UNDO)
    script.press(*UNDO)
    assert (script.texts, heard) == (before, ([], []))
    script.page.look_again.emit()  # Something else is new.
    assert script.texts == before
    arrives(script, reading)
    assert script.texts == ["one", "two", "threea"]
    script.check()
    script.page.look_again.emit()
    assert script.texts == ["one", "two", "threea"]
    script.press(*UNDO)
    assert script.texts == ["one", "two", "three"]


@pytest.mark.parametrize(
    "does", ["types", "moves", "jumps", "composes", "gives up composing", "undoes all"]
)
def test_undo_does_not_come_back_after_something_else(script, reading, does: str) -> None:
    script.press(*UNDO)
    if does == "types":
        script.type("X")
    elif does == "moves":
        script.press(Qt.Key.Key_Left)
    elif does == "jumps":
        script.place(0, 1)  # As a search does.
    elif does == "composes":
        script.compose("ni")
    elif does == "gives up composing":
        script.compose("ni")
        script.compose("")
    else:
        reading.is_there = True
        for _ in range(5):
            script.press(*UNDO)
    before = script.texts
    arrives(script, reading)
    assert script.texts == before
    if does == "undoes all":
        assert script.texts == ["one", "two", "three"]
        script.type("X")
        script.page.look_again.emit()
        assert script.texts == ["one", "two", "threeX"]


def test_the_menu_offers_undo_while_older_steps_are_read(script, reading) -> None:
    undo = script.page.createStandardContextMenu(QPoint()).actions()[0]
    assert undo.isEnabled() and undo.text().startswith("Undo")


def test_a_page_with_a_history(open_page, tmp_path: Path) -> None:
    """The history calls from a thread of its own, and the page hears of it on its own."""
    page = ScriptPage()
    history = History(tmp_path, page.look_again.emit)
    project = Project([(None, "action", "one")])
    project.keep(history)
    part = LivePart(project, project.draft)
    page.set_part(part)
    page.show()
    calls: list[bool] = []
    page.look_again.connect(
        lambda: calls.append(QApplication.instance().thread().isCurrentThread())
    )
    place = part.paragraphs()[0][0], 3
    page.apply(part.replace(place, place, "!", "typing", 0, place, place))
    page.undo()
    assert history.flush() == 2
    for file in tmp_path.iterdir():
        try:
            file.unlink()
        except PermissionError:  # Windows does not let anyone do that.
            history.close()
            page.deleteLater()
            return
    start = time.monotonic()
    while not calls:
        assert time.monotonic() - start < 60
        QApplication.processEvents()
        time.sleep(0.001)
    assert all(calls)
    assert history.close() == ()
    again = Project.resume(History(tmp_path))
    assert again.snapshot(project.draft).paragraphs()[0][2] == "one"
    page.deleteLater()
