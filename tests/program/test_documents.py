# SPDX-License-Identifier: GPL-3.0-or-later
"""The script, its title and the plan documents in the running program, with one undo for all."""

from collections.abc import Iterator
from contextlib import closing, contextmanager

import pytest

from ecrit._core import History, Project

# The color of a scene is a note in its heading.
HUT, PIER = "INT. HUT - DAY [[COLOR BLUE]]", "EXT. PIER - NIGHT"
SCRIPT = [HUT, "Rain.", PIER, "Wind."]
FILE = f"Title: Low Water\nAuthor: M. Quay\n\n{HUT}\n\nRain.\n\n{PIER}\n\nWind.\n".encode()
PAGE = "Script page, Escape to leave"


@pytest.fixture
def film(desk):
    desk.script.write_bytes(FILE)
    return desk


def is_saved(writer) -> None:
    writer.until("everything is on the disk", lambda sees: sees["waiting"] == 0)


def state(sees: dict) -> tuple:
    """What a writer has in front of them: the page, the title above it and the documents."""
    documents = sees["documents"]
    title = sees["title"]
    return (title["of"], title["text"]), sees["page"], documents["rows"], documents["here"]


@contextmanager
def project_of(desk) -> Iterator[Project]:
    """The project as its history has it, while the program is not running."""
    [folder] = (desk.data / "histories").glob("*/history")
    with closing(History(folder)) as history:
        project = Project.resume(history)
        assert project is not None
        yield project


def add_draft(desk) -> str:
    """A second draft, which the program cannot make yet: a copy with words of its own, and with
    something of its own to undo and to redo."""
    with project_of(desk) as project:
        first = project.snapshot(project.draft)
        paras = first.paragraphs()
        end = paras[-1][0], len(paras[-1][2])
        here = first.part, end, end
        done = project.add_part("draft", paras, first.fields(), first.part, 0, here)
        [(second, _, _, _)] = done.changes
        project.open_draft(second)
        for now, words in (0, " Fog."), (10_000, " Snow."):
            project.replace(second, end, end, words, "typing", now, end, end)
        project.undo(20_000)
        assert project.labels() == ("Typing", "Typing")
        # The first one is the last that is open, or the program would show the other.
        project.open_draft(first.part)
        project.add_field(second, ":name", "With fog", None, 30_000, here)
        return second


def in_history(desk, part: str) -> tuple:
    """All of a part. The version tells of every change, also of one that was taken back."""
    with project_of(desk) as project:
        own = project.snapshot(part)
        return own.version, own.paragraphs(), own.fields()


@pytest.mark.parametrize("end", ["is closed", "is killed"])
def test_undo_goes_across_script_plan_and_title_also_after_a_restart(film, end: str) -> None:
    """The project also has a second draft. Nothing of it is shown, undone or lost."""
    film.starts().closes()
    second = add_draft(film)
    other = in_history(film, second)
    assert [text for _, _, text in other[1]] == [*SCRIPT[:-1], "Wind. Fog."]
    assert other[2] == (("Title", "Low Water"), ("Author", "M. Quay"), (":name", "With fog"))
    writer = film.starts()
    states, steps = [state(writer.sees)], []

    def offers() -> list[str]:
        return [own["text"] for own in writer.menus()["menus"]["Edit"][:2]]

    def ends() -> None:
        is_saved(writer)
        writer.closes() if end == "is closed" else writer.is_killed()
        assert in_history(film, second) == other

    def did(step: str) -> None:
        """What was done just now is one step of undo with this name."""
        writer.until("the list has heard of it", lambda now: now["scenes"] is not None)
        states.append(state(writer.sees))
        steps.append(step)
        assert offers()[0] == f"Undo {step}"

    assert states == [(("Script title", "Low Water"), SCRIPT, ["Script"], 0)]
    assert offers() == ["Undo (nothing to undo)", "Redo (nothing to redo)"]
    writer.types("a")
    did("Typing")
    writer.presses("Ctrl+Shift+T", "End")
    writer.types(" and Iron")
    assert writer.sees["bar"] == "Low Water and Iron (Low Water.fountain)"
    did("Change Title")
    writer.presses("Return")
    writer.types("b")
    did("Typing")
    writer.chooses("Plan", "New Document")
    assert writer.sees["focus"] == "Document title"
    did("New Document")
    writer.types("Outline")
    assert writer.sees["documents"]["rows"] == ["Script", "Outline"]
    did("Rename Document")
    writer.presses("Return")
    assert writer.sees["focus"] == PAGE
    writer.types("She leaves.")
    did("Typing")
    writer.presses("Return")
    did("Split Paragraph")
    writer.clicks_document(0)
    # The cursor is where the writer has left it.
    writer.types("c")
    assert writer.sees["page"] == [f"abc{HUT}", *SCRIPT[1:]]
    did("Typing")
    writer.presses("scene.move_down")
    moved = [PIER, "Wind.", f"abc{HUT}", "Rain."]
    assert writer.sees["page"] == moved
    did("Move Scene")
    writer.clicks_document(1)
    writer.chooses("Plan", "Delete Document")
    assert state(writer.sees)[1:] == (moved, ["Script"], 0)
    did("Delete Document")
    ends()

    writer = film.starts()
    assert state(writer.sees) == states[-1]
    # Everything goes back in turn, and each time the page shows what it was.
    shown = []
    for step, before in zip(reversed(steps), reversed(states[:-1]), strict=True):
        assert offers()[0] == f"Undo {step}"
        writer.presses("Ctrl+Z")
        _, page, documents, here = state(writer.sees)
        shown.append(here)
        assert documents == before[2]
        if here == before[3]:
            assert state(writer.sees) == before
        else:
            assert here < len(before[2]) and page != before[1]
    # Delete, two steps in the script, two in the document, its name, making it, the script.
    assert shown == [1, 0, 0, 1, 1, 1, 0, 0, 0, 0]
    assert offers()[0] == "Undo (nothing to undo)"
    writer.presses("Ctrl+Z")
    assert state(writer.sees) == states[0]
    assert writer.sees["bar"] == "Low Water (Low Water.fountain)"
    ends()

    writer = film.starts()
    assert state(writer.sees) == states[0]
    shown = []
    for step, after in zip(steps, states[1:], strict=True):
        assert offers()[1] == f"Redo {step}"
        writer.presses("Ctrl+Shift+Z")
        assert state(writer.sees)[2] == after[2]
        shown.append(state(writer.sees)[3])
    assert shown == [0, 0, 0, 1, 1, 1, 1, 0, 0, 0]
    assert offers()[1] == "Redo (nothing to redo)"
    writer.presses("Ctrl+Shift+Z")
    assert state(writer.sees) == states[-1]
    ends()
    assert film.script.read_bytes() == FILE


def test_a_document_is_found_again_as_it_was(film) -> None:
    writer = film.starts()
    writer.clicks("New")
    writer.types("Outline")
    writer.presses("Return")
    writer.types("One. Two.")
    writer.presses("Home")
    # The list is gone through with the keyboard too, and the script is the first in it.
    writer.presses("Ctrl+Shift+L", "Up", "Return")
    assert (writer.sees["page"], writer.sees["focus"]) == (SCRIPT, PAGE)
    assert writer.sees["count"] is not None
    writer.until("the script is counted", lambda now: now["count"] == "8 words")
    writer.presses("Ctrl+Shift+L", "Down", "Return")
    writer.until("the document is counted", lambda now: now["count"] == "2 words")
    assert writer.types("Zero. ")["page"] == ["Zero. One. Two."]
    # A scene that is chosen brings the script back.
    writer.clicks_scene(1)
    assert (writer.sees["page"], writer.sees["documents"]["here"]) == (SCRIPT, 0)
    assert writer.types("x")["page"][2] == f"x{PIER}"
    is_saved(writer)
    writer.is_killed()

    writer = film.starts()
    assert writer.sees["documents"]["rows"] == ["Script", "Outline"]
    assert writer.clicks_document(1)["page"] == ["Zero. One. Two."]
    writer.closes()


def test_a_scene_moves_while_a_document_is_on_the_page(film) -> None:
    writer = film.starts()
    writer.clicks("New")
    writer.presses("Return")
    writer.presses("Ctrl+L", "Down")
    writer.clicks("Move Up")
    writer.until("it has moved", lambda now: now["scenes"]["rows"] == [PIER, HUT])
    assert (writer.sees["page"], writer.sees["scenes"]["here"]) == ([""], -1)
    assert writer.sees["documents"]["rows"] == ["Script", "Document without a title"]
    # Undo shows where that was, and the next one goes back to the time before the document.
    writer.presses("Escape", "Ctrl+Z")
    assert (writer.sees["page"], writer.sees["documents"]["here"]) == (SCRIPT, 0)
    assert writer.sees["documents"]["rows"] == ["Script", "Document without a title"]
    assert writer.presses("Ctrl+Z")["documents"]["rows"] == ["Script"]
    writer.closes()


def test_a_script_without_a_title(film) -> None:
    film.script.write_bytes(b"INT. HUT - DAY\n\nRain.\n")
    writer = film.starts()
    assert writer.sees["bar"] == "Low Water.fountain"
    assert writer.sees["title"] == {"of": "Script title", "text": "", "can_write": True}
    writer.presses("Ctrl+Shift+T")
    writer.types("Salt")
    assert writer.sees["bar"] == "Salt (Low Water.fountain)"
    # The keyboard stays where it is, and undo does the same there as on the page.
    writer.presses("Ctrl+Z")
    assert (writer.sees["bar"], writer.sees["focus"]) == ("Low Water.fountain", "Script title")
    writer.presses("Ctrl+Shift+Z")
    assert writer.sees["title"]["text"] == "Salt"
    is_saved(writer)
    writer.is_killed()
    writer = film.starts()
    assert writer.sees["title"]["text"] == "Salt"
    writer.closes()


def test_without_a_history_no_title_and_no_document_is_lost_silently(film) -> None:
    """The window stays open for them as it does for the script, and all of it can be copied."""
    first = film.starts()
    writer = film.starts()
    assert writer.sees["words"][-1] == "Nothing you type here is being kept."
    writer.clicks("New")
    writer.types("Outline")
    writer.presses("Return")
    writer.types("She leaves.")
    writer.presses("Ctrl+L", "Return")
    assert "only in this window" in " ".join(writer.stays_open()["words"])
    copied = writer.clicks("Copy Everything")["copied"]
    assert copied == "Low Water\n\n" + "\n".join(SCRIPT) + "\n\nOutline\n\nShe leaves."
    writer.clicks("Close Anyway")
    writer.ends()

    writer = film.starts()
    writer.presses("Ctrl+Shift+T", "End")
    writer.types("!")
    assert "only in this window" in " ".join(writer.stays_open()["words"])
    assert writer.clicks("Copy Everything")["copied"].startswith("Low Water!\n\nINT.")
    writer.clicks("Close Anyway")
    writer.ends()
    first.closes()


def test_plan_documents_without_room_for_the_lists(film) -> None:
    """At 200 percent, with nothing but the keyboard."""
    writer = film.starts()
    for _ in range(4):
        writer.presses("Ctrl+=")
    assert writer.sees["text_size"] == 32 and writer.sees["documents"] is None
    writer.chooses("Plan", "New Document")
    writer.types("Outline")
    writer.presses("Escape")
    writer.types("Two.")
    writer.presses("Ctrl+Shift+L")
    assert (writer.sees["page"], writer.sees["focus"]) == (None, "Documents")
    writer.presses("Up", "Return")
    assert (writer.sees["page"], writer.sees["documents"]) == (SCRIPT, None)
    # What undo changes is shown, also if the lists are in the way.
    writer.presses("Ctrl+Shift+L", "Ctrl+Z")
    assert (writer.sees["page"], writer.sees["title"]["text"]) == ([""], "Outline")
    writer.closes()
