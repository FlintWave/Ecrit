# SPDX-License-Identifier: GPL-3.0-or-later
"""The table of commands in the running program: every row does something there."""

from collections.abc import Callable
from types import ModuleType

import pytest

HUT, PIER = "INT. HUT - DAY", "EXT. PIER - NIGHT"
SCRIPT = f"Title: Low Water\n\n{HUT}\n\nRain.\n\n{PIER}\n\nWind.\n".encode()
BESIDE = (1000, 900)


@pytest.fixture
def film(desk):
    desk.script.write_bytes(SCRIPT)
    return desk


def test_every_command_does_something(film, core_for_tests: ModuleType) -> None:
    """With its first keys if it has any, or else from the menu, or else with its button. A new row
    in the table makes this fail until somebody has said here what it does."""
    writer = film.starts(core=core_for_tests)
    seen: dict[str, str] = {}
    told = writer.menus()
    entries = {
        own["text"].partition(" (")[0]: own for all_ in told["menus"].values() for own in all_
    }

    def does(
        name: str, entry: str, is_done: Callable[[dict], bool], keys: str | None = None
    ) -> None:
        """Presses the keys if there are any. They have to be the ones that the menu shows."""
        assert not is_done(writer.looks()), f"{name} would change nothing here"
        if keys is not None:
            shown = [own for all_ in writer.menus()["menus"].values() for own in all_]
            [row] = [own for own in shown if own["text"] == entry]
            assert row["is_on"] and keys in row["keys"], row
            writer.presses(keys)
        else:
            [menu] = [
                menu
                for menu, all_ in writer.menus()["menus"].items()
                if any(own["text"] == entry for own in all_)
            ]
            writer.chooses(menu, entry)
        writer.until(f"{name} has done what it is for", is_done)
        seen[name] = entry

    # Writing, and the order of undo.
    writer.types("a")
    does("edit.undo", "Undo Typing", lambda now: now["page"][0] == HUT, "Ctrl+Z")
    does("edit.redo", "Redo Typing", lambda now: now["page"][0] == f"a{HUT}", "Ctrl+Shift+Z")
    writer.presses("Ctrl+Z")
    does("edit.select_all", "Select All", lambda now: "Wind." in now["selected"], "Ctrl+A")
    does("edit.copy", "Copy", lambda now: now["copied"].endswith("Wind."), "Ctrl+C")
    does("edit.cut", "Cut", lambda now: now["page"] == [""], "Ctrl+X")
    does("edit.paste", "Paste", lambda now: now["page"] == [HUT, "Rain.", PIER, "Wind."], "Ctrl+V")
    writer.presses("Shift+Home")
    does("edit.delete", "Delete", lambda now: now["page"][3] == "")
    writer.presses("Ctrl+Z", "Up", "Up")

    # The kind of a line. The cursor is in the action below the first heading.
    assert writer.sees["kinds"][1] == "action"
    n = 0
    for own in told["menus"]["Line"]:
        name = own["text"]
        kind = name.lower().replace(" ", "_")
        if f"line.{kind}" not in told["commands"] or kind == "action" or kind.startswith("move"):
            continue
        n += 1
        keys = own["keys"][0] if own["keys"] else None
        does(f"line.{kind}", name, lambda now, kind=kind: now["kinds"][1] == kind, keys)
    assert n == 16
    does("line.action", "Action", lambda now: now["kinds"][1] == "action", "Ctrl+2")

    # Moving lines and scenes.
    down, up = (entries[f"Move Lines {way}"]["keys"][0] for way in ("Down", "Up"))
    moved = [HUT, PIER, "Rain.", "Wind."]
    does("line.move_down", "Move Lines Down", lambda now: now["page"] == moved, down)
    back = [HUT, "Rain.", PIER, "Wind."]
    does("line.move_up", "Move Lines Up", lambda now: now["page"] == back, up)
    down, up = (entries[f"Move Scene {way}"]["keys"][0] for way in ("Down", "Up"))
    moved = [PIER, "Wind.", HUT, "Rain."]
    does("scene.move_down", "Move Scene Down", lambda now: now["page"] == moved, down)
    does("scene.move_up", "Move Scene Up", lambda now: now["page"] == back, up)
    does("view.scenes", "Scenes", lambda now: now["focus"] == "Scenes", "Ctrl+L")
    writer.presses("Escape")

    # The title, and the plan documents.
    does("view.title", "Title", lambda now: now["focus"] == "Script title", "Ctrl+Shift+T")
    writer.presses("Escape")
    does("plan.new", "New Document", lambda now: now["documents"]["rows"][1:] != [])
    writer.types("Outline")
    keys = "Ctrl+Shift+L"
    does("view.documents", "Documents", lambda now: now["focus"] == "Documents", keys)
    does("view.script", "Script", lambda now: now["page"] == back)
    writer.clicks_document(1)
    does("plan.delete", "Delete Document", lambda now: now["documents"]["rows"] == ["Script"])
    assert writer.sees["page"] == back

    # The size of the text. The second one shows that both keys do it.
    assert writer.sees["text_size"] == 16
    does("view.larger", "Larger Text", lambda now: now["text_size"] == 20, "Ctrl+=")
    assert writer.presses("Ctrl++")["text_size"] == 24
    does("view.smaller", "Smaller Text", lambda now: now["text_size"] == 20, "Ctrl+-")
    does("view.usual_size", "Usual Text Size", lambda now: now["text_size"] == 16, "Ctrl+0")

    # What stands only on a button.
    writer.presses("Tab")
    assert writer.sees["buttons"] == ["OK"]
    assert writer.clicks("OK")["buttons"] == []
    seen["message.done"] = "OK"
    writer.is_impatient()
    writer.disk("is full")
    writer.types("b")
    writer.until("the disk is full", lambda now: now["keeping"] == "not_kept")
    assert writer.stays_open()["buttons"] == ["Copy Everything", "Close Anyway"]
    assert writer.clicks("Copy Everything")["copied"].startswith("Low Water\n\n")
    seen["message.copy_everything"] = "Copy Everything"
    writer.clicks("Close Anyway")
    writer.ends()
    seen["message.close_anyway"] = "Close Anyway"

    film.script.unlink()
    writer = film.starts()
    assert writer.clicks("Copy Kept Changes")["copied"].startswith("Low Water\n\n")
    seen["message.copy_kept"] = "Copy Kept Changes"
    writer.presses("Ctrl+W")
    writer.ends()
    seen["file.close"] = "Close"
    assert set(seen) == set(told["commands"])


def test_a_menu_says_what_can_be_done_and_why_not(film) -> None:
    writer = film.starts()

    def says(menu: str) -> list[str]:
        return [own["text"] for own in writer.menus()["menus"][menu]]

    assert says("Edit")[:4] == [
        "Undo (nothing to undo)",
        "Redo (nothing to redo)",
        "Cut (nothing is selected)",
        "Copy (nothing is selected)",
    ]
    assert says("Scene") == ["Move Scene Up (nothing is above it)", "Move Scene Down"]
    assert says("Plan") == ["New Document", "Delete Document (the script is on the page)"]
    assert "Script (it is on the page)" in says("View")
    entries = writer.sees["menus"]["Line"]
    assert [own["text"] for own in entries if own["is_marked"]] == ["Scene Heading"]
    writer.presses("Ctrl+3")
    entries = writer.menus()["menus"]["Line"]
    assert [own["text"] for own in entries if own["is_marked"]] == ["Character"]
    assert says("Edit")[0] == "Undo Change Type"
    # Keys do their work right after a menu was open that said they would do nothing.
    writer.presses("Ctrl+Z", "Shift+End", "Ctrl+C")
    assert writer.sees["copied"] == HUT
    assert writer.chooses("Scene", "Move Scene Down")["page"] == [PIER, "Wind.", HUT, "Rain."]
    assert says("Edit")[0] == "Undo Move Scene"
    assert writer.chooses("Edit", "Undo Move Scene")["page"] == [HUT, "Rain.", PIER, "Wind."]
    writer.chooses("File", "Close")
    writer.ends()


def test_the_page_has_the_keyboard_again_after_a_menu(film) -> None:
    """Whether somebody uses it with keys or with the mouse, and also if they choose nothing."""
    writer = film.starts()
    page = writer.sees["focus"]
    for with_mouse in (True, False):
        before = writer.sees["page"]
        writer.chooses("Line", "Character", with_mouse=with_mouse)
        assert (writer.sees["focus"], writer.sees["kinds"][0]) == (page, "character")
        writer.chooses("Line", "Scene Heading", with_mouse=with_mouse)
        assert writer.types("a")["page"][0] == f"a{before[0]}"
        writer.chooses("Edit", "Undo Typing", with_mouse=with_mouse)
        writer.menus()
        assert writer.types("b")["page"][0] == f"b{before[0]}"
        writer.chooses("Edit", "Select All", with_mouse=with_mouse)
        assert "Wind." in writer.sees["selected"]
        writer.chooses("Plan", "New Document", with_mouse=with_mouse)
        assert writer.types("P")["title"]["text"] == "P"
        writer.chooses("Plan", "Delete Document", with_mouse=with_mouse)
        assert (writer.sees["page"][0], writer.sees["focus"]) == (f"b{before[0]}", page)
        writer.presses("Left")  # Nothing is selected any more.
    writer.closes()


def test_the_list_of_scenes_without_room_for_it(film) -> None:
    """It stands in place of the page, and choosing a scene or Escape brings the page back."""
    writer = film.starts()
    page = writer.sees["focus"]
    assert writer.resizes(500, 700)["scenes"] is None
    writer.presses("Ctrl+L")
    assert (writer.sees["page"], writer.sees["focus"]) == (None, "Scenes")
    assert writer.sees["scenes"]["rows"] == [HUT, PIER]
    writer.presses("Down", "Return")
    assert (writer.sees["scenes"], writer.sees["focus"]) == (None, page)
    assert writer.types("The ")["page"][2] == f"The {PIER}"
    writer.chooses("View", "Scenes")
    assert writer.sees["page"] is None
    assert writer.presses("Escape")["focus"] == page and writer.sees["scenes"] is None
    # What undo changes is shown. The list shows where scenes stand, and the page all the rest.
    writer.presses("Ctrl+L", "scene.move_up")
    writer.until("moved", lambda now: now["scenes"]["rows"] == [f"The {PIER}", HUT])
    assert writer.presses("Ctrl+Z")["page"] is None
    writer.until("moved back", lambda now: now["scenes"]["rows"] == [HUT, f"The {PIER}"])
    assert writer.presses("Ctrl+Z")["page"] == [HUT, "Rain.", PIER, "Wind."]
    assert writer.sees["focus"] == page
    # With room the same command goes to the list beside the page.
    writer.presses("Ctrl+L")
    writer.resizes(*BESIDE)
    assert writer.sees["page"] is not None and writer.sees["focus"] == "Scenes"
    writer.presses("Escape", "Ctrl+L")
    assert writer.sees["page"] is not None and writer.sees["focus"] == "Scenes"
    writer.closes()
