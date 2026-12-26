# SPDX-License-Identifier: GPL-3.0-or-later
"""`python -m ecrit --typing-test`: the window of the app, with a script that nobody keeps."""

from collections.abc import Callable
from pathlib import Path

import pytest
from PySide6.QtCore import QEvent
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication

from ecrit.__main__ import main
from ecrit.app import sentences, start, typing_test
from ecrit.app.typing_test import sample_script
from ecrit.ui.kinds import KINDS

SCRIPT = b"Title: Own\r\n\r\nINT. HUT - DAY\r\n\r\nJUN\r\nHi.\r\n"


def test_the_sample_has_every_screenplay_kind_and_the_right_length() -> None:
    script = sample_script(120)
    kinds = {kind for _, kind, _ in script}

    assert len(script) == 4_200
    assert kinds == {kind for kind in KINDS if not kind.startswith("comic")}
    assert script == sample_script(120)
    everything = "".join(text for _, _, text in script)
    assert {"é", "😀"} <= set(everything)
    assert "\u2028" in everything
    assert len({text for _, _, text in script}) > 500


@pytest.fixture
def use(qapp: QApplication, tmp_path: Path, monkeypatch) -> Callable[..., int]:
    """Starts the program with these arguments, does something in its window, and closes it."""
    programs: list[start.Program] = []

    class Seen(start.Program):
        def __init__(self, *args: object) -> None:
            super().__init__(*args)
            programs.append(self)

    monkeypatch.setattr(start, "Program", Seen)

    def run(*arguments: str, act: Callable[[start.Program], object]) -> int:
        def use() -> int:
            [program] = programs
            assert QTest.qWaitForWindowActive(program.window)
            act(program)
            while (
                program.part and program.live._waiting
            ):  # Nobody hears of it once the window is gone.
                qapp.processEvents()
            assert program.window.close()  # Nobody is asked, because nothing was to be kept.
            program.window.deleteLater()
            qapp.sendPostedEvents(None, QEvent.Type.DeferredDelete)
            return 0

        monkeypatch.setattr(QApplication, "exec", staticmethod(use))
        return main(["--data-folder", str(tmp_path / "data"), "--typing-test", *arguments])

    return run


def test_the_sample_in_the_window_of_the_app(use, tmp_path: Path) -> None:
    def write(program: start.Program) -> None:
        assert len(program.page.ids) == 35
        assert program.window.line.text() == sentences.TRIAL
        assert program.scenes.isVisible() and program.window.menu_bar.isVisible()
        QTest.keyClicks(program.page, "typed ")
        assert program.page.toPlainText().startswith("typed ")

    assert use("1", act=write) == 0
    assert not (tmp_path / "data" / "histories").exists()


def test_a_file_stays_as_it_is(use, tmp_path: Path) -> None:
    path = tmp_path / "Low Water.fountain"
    path.write_bytes(SCRIPT)
    before = path.stat()

    def write(program: start.Program) -> None:
        assert program.window.line.text() == sentences.TRIAL_WITH_FILE
        QTest.keyClicks(program.page, "typed ")
        assert [(kind, text) for _, kind, text in program.part.paragraphs()] == [
            ("scene_heading", "typed INT. HUT - DAY"),
            ("character", "JUN"),
            ("dialogue", "Hi."),
        ]

    assert use(str(path), act=write) == 0
    assert path.read_bytes() == SCRIPT and path.stat().st_mtime_ns == before.st_mtime_ns
    kept = {own.name for own in (tmp_path / "data").iterdir()}
    assert kept == {"settings.json", "ecrit.log"} and "typed" not in "".join(
        own.read_text("utf-8") for own in (tmp_path / "data").iterdir()
    )


@pytest.mark.parametrize("data", [None, b"Caf\xe9.\n"])
def test_a_file_that_cannot_be_read_is_explained(use, tmp_path: Path, data: bytes | None) -> None:
    path = tmp_path / "old.fountain"
    if data is not None:
        path.write_bytes(data)

    def look(program: start.Program) -> None:
        assert program.messages.text("opening").startswith("old.fountain cannot be opened")
        assert not program.page.isVisible()

    assert use(str(path), act=look) == 0


@pytest.mark.parametrize(("given", "pages"), [([], 120), (["3"], 3)])
def test_how_many_pages(monkeypatch, given: list[str], pages: int) -> None:
    asked = []
    monkeypatch.setattr(typing_test, "run", lambda pages, data: asked.append((pages, data)) or 0)

    assert main(["--typing-test", *given]) == 0
    assert asked == [(pages, None)]


@pytest.mark.parametrize("pages", ["0", "-1", "100000"])
def test_a_senseless_number_of_pages_is_refused(pages: str, capsys) -> None:
    with pytest.raises(SystemExit):
        main(["--typing-test", pages])
    assert "pages" in capsys.readouterr().err
