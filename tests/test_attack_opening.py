# SPDX-License-Identifier: GPL-3.0-or-later
"""Attacks on opening a script. Each of these fails as long as its fault is there, except the last,
which says when there is nothing to tell.

Écrit does not guess more than it does. But when a script gets a new history while there is another
one with changes of the writer that may belong to it, a message names the script of that one.
"""

from collections.abc import Callable
from pathlib import Path

import pytest

from ecrit.app.opening import Opened, open_script


class Computer:
    """Scripts in a folder, and what Écrit keeps about them."""

    def __init__(self, folder: Path) -> None:
        self.root = folder / "data" / "histories"
        self.folder = folder / "scripts"
        self.folder.mkdir()

    def writes(self, name: str, text: str) -> Path:
        script = self.folder / name
        script.write_text(text, encoding="utf-8")
        return script

    def opens(self, script: Path) -> Opened:
        return open_script(script, self.root, lambda: None)

    def opens_and_types(self, script: Path, letters: str) -> None:
        opened = self.opens(script)
        project = opened.project
        first, _, _ = project.snapshot(project.draft).paragraphs()[0]
        start = first, 0
        project.replace(project.draft, start, start, letters, "typing", 0, start, start)
        opened.history.close()


def words(opened: Opened) -> str:
    project = opened.project
    return "\n".join(text for _, _, text in project.snapshot(project.draft).paragraphs())


def said(opened: Opened) -> str:
    return " ".join(filter(None, (opened.why_not, opened.news)))


@pytest.fixture
def computer(tmp_path: Path) -> Computer:
    return Computer(tmp_path)


OURS = "INT. HUT\n\nRain.\n"
"""What is in the script when Écrit reads it the first time."""


def renamed_and_changed(computer: Computer, script: Path) -> Path:
    """The script is gone, and this one has other words."""
    script.rename(new := script.with_name("second draft.fountain"))
    new.write_text(OURS + "\nMore rain.\n")
    return new


def renamed_and_replaced(computer: Computer, script: Path) -> Path:
    """This one has the words that the script had when it was last read. Now that has others."""
    script.rename(old := script.with_name("first draft.fountain"))
    script.write_text("INT. CASTLE\n\nSnow.\n")
    return old


def copied(computer: Computer, script: Path) -> Path:
    """Both have the same words."""
    return computer.writes("backup.fountain", OURS)


CASES = [renamed_and_changed, renamed_and_replaced, copied]


@pytest.mark.parametrize("happens", CASES)
def test_changes_that_may_belong_to_a_script_are_told(
    computer: Computer, happens: Callable[[Computer, Path], Path]
) -> None:
    """The writer sees the script without their changes, below it that their changes are kept, and
    hears nothing of where."""
    script = computer.writes("salt.fountain", OURS)
    computer.opens_and_types(script, "MINE ")
    opened = computer.opens(happens(computer, script))
    opened.history.close()
    assert "MINE" not in words(opened)  # Nobody can know whether they belong to it.
    assert str(script) in said(opened) and "changes" in said(opened)


def test_a_script_on_a_drive_that_was_away_for_a_while(computer: Computer) -> None:
    """Its history went to a copy, because the script itself seemed to be gone."""
    script = computer.writes("salt.fountain", OURS)
    computer.opens_and_types(script, "MINE ")
    script.rename(away := script.with_name("away"))
    copy = computer.writes("backup.fountain", OURS)
    opened = computer.opens(copy)
    opened.history.close()
    assert "MINE" in words(opened) and str(script) in said(opened)
    away.rename(script)
    opened = computer.opens(script)
    opened.history.close()
    assert str(copy) in said(opened) and "changes" in said(opened)


def test_a_script_that_is_a_link_to_another_one_now(computer: Computer) -> None:
    """Had somebody written the other words into the file, it would not be opened, and the message
    would say why. The name is the same, and the writer knows nothing of links."""
    script = computer.writes("salt.fountain", OURS)
    computer.opens_and_types(script, "MINE ")
    script.unlink()
    script.symlink_to(computer.writes("castle.fountain", "INT. CASTLE\n\nSnow.\n"))
    opened = computer.opens(script)
    if opened.history is not None:
        opened.history.close()
    assert "salt.fountain" in said(opened) and "changes" in said(opened)


def test_a_script_that_is_gone_and_was_never_changed_here(computer: Computer) -> None:
    """Écrit has nothing of it, so it must not say that it still has the changes."""
    script = computer.writes("salt.fountain", OURS)
    computer.opens(script).history.close()
    script.unlink()
    why = said(computer.opens(script))
    assert why == "salt.fountain cannot be opened, because there is no such file."


@pytest.mark.parametrize("happens", CASES)
def test_nothing_is_told_without_any_kept_changes(
    computer: Computer, happens: Callable[[Computer, Path], Path]
) -> None:
    """This one passes, and has to go on doing so."""
    script = computer.writes("salt.fountain", OURS)
    computer.opens(script).history.close()
    opened = computer.opens(happens(computer, script))
    opened.history.close()
    assert said(opened) == ""
