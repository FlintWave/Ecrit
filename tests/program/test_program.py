# SPDX-License-Identifier: GPL-3.0-or-later
"""One test through everything: the program as a writer starts it, with real keys."""

import contextlib
import os
import shutil
import sqlite3
import sys
import time
from pathlib import Path
from types import ModuleType

import pytest

from ecrit._core import edits_on_disk

KEPT = "Your changes are kept by Écrit. They are not in the file yet."
NOT_KEPT = "Your changes are not being kept right now."
NEVER_KEPT = "Nothing you type here is being kept."
AS_IN_THE_FILE = ["INT. HUT - DAY", "Rain."]


def test_closing_and_starting_again_brings_everything_back(desk) -> None:
    before = desk.script.read_bytes()
    writer = desk.starts()
    assert writer.sees["page"] == ["INT. HUT - DAY", "Rain."]
    assert writer.sees["bar"] == "Low Water (Low Water.fountain)"
    assert writer.sees["words"] == [KEPT]
    assert writer.sees["focus"] == "Script page, Escape to leave"
    writer.presses("MoveToEndOfDocument")
    writer.types(" It falls.")
    writer.presses("Return")
    writer.types("Dust.")
    writer.presses("Undo")
    assert writer.sees["page"] == ["INT. HUT - DAY", "Rain. It falls.", ""]
    writer.closes()
    assert writer.said == ""

    writer = desk.starts()
    assert writer.sees["page"] == ["INT. HUT - DAY", "Rain. It falls.", ""]
    assert writer.sees["words"] == [KEPT]
    assert writer.presses("Redo")["page"] == ["INT. HUT - DAY", "Rain. It falls.", "Dust."]
    assert writer.repeats("Undo")["page"] == ["INT. HUT - DAY", "Rain."]
    assert writer.repeats("Redo")["page"] == ["INT. HUT - DAY", "Rain. It falls.", "Dust."]
    writer.closes()
    assert writer.said == ""
    assert desk.script.read_bytes() == before


def test_a_program_that_is_killed_has_lost_nothing(desk) -> None:
    writer = desk.starts()
    writer.presses("MoveToEndOfDocument")
    writer.types(" It falls")
    writer.presses("MoveToStartOfDocument")
    typed = time.monotonic()
    writer.types("x")
    writer.until("everything is on the disk", lambda sees: sees["waiting"] == 0)
    assert time.monotonic() - typed < 1
    writer.is_killed()

    writer = desk.starts()
    assert writer.sees["page"] == ["xINT. HUT - DAY", "Rain. It falls"]
    assert writer.sees["words"] == [KEPT]
    assert writer.presses("Undo")["page"] == ["INT. HUT - DAY", "Rain. It falls"]
    assert writer.repeats("Undo")["page"] == ["INT. HUT - DAY", "Rain."]
    writer.closes()
    assert writer.said == ""


# Every part hears every change.

THREE_SCENES = b"""INT. HUT - DAY

Rain.

EXT. PIER - NIGHT

Wind.

INT. ARCHIVE - DAY

Dust.
"""


def test_the_list_follows_the_page_and_the_page_follows_the_list(desk) -> None:
    desk.script.write_bytes(THREE_SCENES)
    hut, pier, archive = "INT. HUT - DAY", "EXT. PIER - NIGHT", "INT. ARCHIVE - DAY"
    writer = desk.starts()

    def lists(rows: list[str], here: str) -> None:
        """The window shows this list, with that scene marked."""
        writer.until(
            f"the list shows {rows}",
            lambda sees: (
                (sees["scenes"]["rows"], sees["scenes"]["here"]) == (rows, rows.index(here))
            ),
        )

    lists([hut, pier, archive], hut)
    # What is typed on the page is in the list.
    writer.presses("MoveToEndOfLine")
    writer.types(", LATER")
    later = f"{hut}, LATER"
    lists([later, pier, archive], later)
    writer.presses("MoveToNextLine", "MoveToNextLine")
    lists([later, pier, archive], pier)

    # What is moved in the list is moved on the page, as a whole.
    writer.presses("Escape", "scene.move_down")
    lists([later, archive, pier], pier)
    moved = [later, "Rain.", archive, "Dust.", pier, "Wind."]
    assert writer.sees["page"] == moved
    assert writer.sees["focus"] == "Scenes"
    assert writer.presses("Undo")["page"] == [later, "Rain.", pier, "Wind.", archive, "Dust."]
    lists([later, pier, archive], pier)
    assert writer.presses("Redo")["page"] == moved
    lists([later, archive, pier], pier)
    assert writer.presses("Escape")["focus"] == "Script page, Escape to leave"
    writer.types(", LATE")
    late = f"{pier}, LATE"
    lists([later, archive, late], late)
    writer.closes()
    assert writer.said == ""

    # All of it is there again, and a scene can still be put back.
    writer = desk.starts()
    lists([later, archive, late], later)
    writer.clicks_scene(1)
    lists([later, archive, late], archive)
    assert writer.sees["focus"] == "Script page, Escape to leave"
    writer.presses("Undo", "Undo")
    lists([later, pier, archive], pier)
    writer.clicks("Move Up")
    lists([pier, later, archive], pier)
    assert writer.sees["page"] == [pier, "Wind.", later, "Rain.", archive, "Dust."]
    writer.closes()
    assert writer.said == ""


# Slow work runs beside the window.


def counts(writer, words: str) -> None:
    writer.until(f"it says {words}", lambda sees: sees["count"] == words)


def test_slow_counting_delays_no_key_and_shows_nothing_old(desk) -> None:
    writer = desk.starts()
    counts(writer, "4 words")
    writer.presses("MoveToEndOfDocument")
    writer.types(" It falls")
    counts(writer, "6 words")
    writer.presses("Undo")
    counts(writer, "4 words")

    writer.counting_takes(0.5)
    runs = writer.sees["runs"]
    typed = "and so it goes on for ever "  # At least 540 ms.
    sees = writer.times_keys(typed)
    # A key that had to wait for the job would take most of half a second.
    assert sees["slowest"] < 250
    # The number from before may stand for a moment. None of a script that is gone ever comes.
    assert set(sees["counts"]) <= {"4 words", "Counting words…"}
    counts(writer, "Counting words…")
    counts(writer, "11 words")
    # One that ran, and the newest one that waited. All others were never begun.
    assert 2 <= writer.sees["runs"] - runs <= 4 < len(typed)

    # Closing does not wait for a number that nobody will see, and nothing comes of it.
    writer.types("and on")
    writer.closes()
    assert writer.said == ""
    writer = desk.starts()
    counts(writer, "13 words")
    writer.closes()
    assert writer.said == ""


# The file and its history.


def test_a_file_that_another_program_has_changed_is_not_opened(desk) -> None:
    before = desk.script.read_bytes()
    writer = desk.starts()
    writer.types("a")
    writer.closes()

    theirs = before.replace(b"Rain", b"Snow")
    desk.script.write_bytes(theirs)
    writer = desk.starts()
    [why] = writer.sees["words"]
    assert why.startswith("Another program has changed Low Water.fountain since you last opened it")
    assert "Écrit still has your own changes" in why
    assert (writer.sees["page"], writer.sees["buttons"]) == (None, ["Copy Kept Changes"])
    assert writer.sees["focus"] == why
    # With the keyboard, as without a page there is nothing else to do.
    writer.presses("Tab", "Return")
    assert writer.sees["copied"] == "Low Water\n\naINT. HUT - DAY\nRain."
    # On some desktops it is gone with the program that it was copied in.
    assert writer.sees["words"][1].startswith("Copied. Paste it into another program before you")
    assert "before you close Écrit" in writer.sees["words"][1]
    writer.presses("Tab", "Tab", "Return")
    assert (writer.sees["words"], writer.sees["focus"]) == ([why], why)
    writer.closes()
    assert desk.script.read_bytes() == theirs

    desk.script.write_bytes(before)
    writer = desk.starts()
    assert writer.sees["page"] == ["aINT. HUT - DAY", "Rain."]
    assert writer.repeats("Undo")["page"] == AS_IN_THE_FILE
    writer.closes()


def test_a_script_that_was_moved_goes_on_and_a_copy_begins_anew(desk) -> None:
    writer = desk.starts()
    writer.types("a")
    writer.closes()
    copy = desk.script.with_name("copy.fountain")
    shutil.copyfile(desk.script, copy)
    for _ in range(2):  # It comes back until the writer has said that they know.
        writer = desk.starts(copy)
        [news, line] = writer.sees["words"]
        assert (writer.sees["page"], line) == (AS_IN_THE_FILE, KEPT)
        assert news.startswith("Écrit has kept more changes than you see here.")
        assert news.split("\n")[1:] == [os.path.realpath(desk.script)]
        writer.clicks("Copy Kept Changes")
        assert writer.sees["copied"] == "Low Water\n\naINT. HUT - DAY\nRain."
        writer.closes()
    writer = desk.starts(copy)
    assert writer.sees["buttons"] == ["Copy Kept Changes", "OK"]
    assert writer.clicks("OK")["words"] == [KEPT]
    writer.closes()
    writer = desk.starts(copy)
    assert writer.sees["words"] == [KEPT]
    writer.closes()

    moved = desk.home / "Lower Water.fountain"
    desk.script.rename(moved)
    writer = desk.starts(moved)
    assert writer.sees["page"] == ["aINT. HUT - DAY", "Rain."]
    [news, line] = writer.sees["words"]
    assert news.startswith(f"This script was at {desk.script} before. ")
    assert line == KEPT
    assert writer.clicks("OK")["words"] == [KEPT]
    writer.closes()
    writer = desk.starts(moved)
    assert (writer.sees["page"][0], writer.sees["words"]) == ("aINT. HUT - DAY", [KEPT])
    writer.closes()


@pytest.mark.parametrize("content", [None, "Café.".encode("cp1252")])
def test_a_file_that_cannot_be_read_is_explained(desk, content: bytes | None) -> None:
    desk.script.unlink()
    if content is not None:
        desk.script.write_bytes(content)
    writer = desk.starts()
    [why] = writer.sees["words"]
    assert why.startswith("Low Water.fountain cannot be opened")
    assert writer.sees["page"] is None
    writer.closes()
    assert not (desk.data / "histories").exists()


def test_a_script_that_is_gone_still_has_its_changes(desk) -> None:
    before = desk.script.read_bytes()
    writer = desk.starts()
    writer.types("a")
    writer.closes()
    desk.script.unlink()
    writer = desk.starts()
    assert "Écrit still has the changes you made to it" in writer.sees["words"][0]
    copied = writer.clicks("Copy Kept Changes")["copied"]
    assert copied == "Low Water\n\naINT. HUT - DAY\nRain."
    writer.closes()
    desk.script.write_bytes(before)
    writer = desk.starts()
    assert writer.sees["page"] == ["aINT. HUT - DAY", "Rain."]
    writer.closes()


def test_the_changes_to_several_scripts_that_are_gone_can_be_copied(desk) -> None:
    """Each has a line before it that says which one it is. One is open in another window."""

    def histories() -> list[Path]:
        return list((desk.data / "histories").glob("*/history"))

    gone = [desk.script.with_name(f"{n}.fountain") for n in range(3)]
    for n, script in enumerate(gone):
        script.write_bytes(f"INT. ROOM {n}\n".encode())
        writer = desk.starts(script)
        writer.types("a")
        if n == 1:
            writer.chooses("Plan", "New Document")
            writer.types("Plan")
            writer.presses("Return")
            writer.types("b")
        if n < 2:
            writer.closes()
        else:
            # Within half a second it is written down that there is a change.
            writer.until("others can see it", lambda _: all(map(edits_on_disk, histories())))
        script.unlink()
    other, gone = writer, [os.path.realpath(script) for script in gone]
    writer = desk.starts()
    [news, _] = writer.sees["words"]
    assert news.split("\n")[1:] == gone
    copied = writer.clicks("Copy Kept Changes")["copied"]
    assert copied == f"{gone[0]}\n\naINT. ROOM 0\n\n{gone[1]}\n\naINT. ROOM 1\n\nPlan\n\nb"
    said = writer.sees["words"][1].split("\n")
    assert said[0].startswith("Copied.") and said[1].startswith("This could not be copied")
    assert said[2:] == gone[2:]
    other.closes()
    copied = writer.clicks("Copy Kept Changes")["copied"]
    assert copied.endswith(f"\n\n{gone[2]}\n\naINT. ROOM 2")
    assert len(writer.sees["words"][1].split("\n")) == 1
    writer.closes()


def test_kept_changes_that_are_damaged_are_copied_and_named(desk) -> None:
    """One script is whole, of another only some is left, and of the third nothing."""
    gone = [desk.script.with_name(f"{n}.fountain") for n in range(3)]
    damages = [
        lambda folder: None,
        loses_what_was_typed,
        lambda folder: [file.write_bytes(b"This is no history. ") for file in folder.iterdir()],
    ]
    known = set()
    for n, script in enumerate(gone):
        script.write_bytes(f"INT. ROOM {n}\n".encode())
        writer = desk.starts(script)
        writer.types("a")
        writer.closes()
        [folder] = set((desk.data / "histories").glob("*/history")) - known
        known.add(folder)
        damages[n](folder)
    for script in gone:
        script.unlink()
    whole, less, lost = (os.path.realpath(script) for script in gone)
    writer = desk.starts()
    assert writer.sees["words"][0].split("\n")[1:] == [whole, less, lost]
    copied = writer.clicks("Copy Kept Changes")["copied"]
    assert copied == f"{whole}\n\naINT. ROOM 0\n\n{less}\n\nINT. ROOM 1"
    [done, damaged, *named] = writer.sees["words"][1].split("\n")
    assert done.startswith("Copied.") and "some of it may be missing" in damaged
    assert named[0] == less and named[1].startswith("This could not be copied")
    assert named[2:] == [lost]
    writer.closes()


@pytest.mark.skipif(sys.platform != "linux", reason="No test can say there where the data is.")
def test_where_the_changes_are_kept_without_an_option(desk) -> None:
    writer = desk.starts(options=())
    writer.types("a")
    writer.closes()
    assert [own.name for own in (desk.home / "data").iterdir()] == ["org.flintwave.Ecrit"]
    assert (desk.home / "data" / "org.flintwave.Ecrit" / "histories").stat().st_mode & 0o077 == 0
    writer = desk.starts(options=())
    assert writer.sees["page"] == ["aINT. HUT - DAY", "Rain."]
    writer.closes()


# Trouble.


def test_a_history_that_cannot_be_opened(desk) -> None:
    desk.data.write_text("This is no folder.", encoding="utf-8")
    writer = desk.starts()
    [why, line] = writer.sees["words"]  # There are no settings there, so nothing is said of them.
    assert why.endswith("Nothing you type here is being kept.")
    assert (writer.sees["page"], line) == (AS_IN_THE_FILE, NEVER_KEPT)
    writer.closes()  # Nothing was typed, so there is nothing to ask.

    writer = desk.starts()
    writer.types("a")
    writer.stays_open()
    assert "Écrit is staying open because what you typed is only in" in writer.sees["words"][1]
    assert writer.sees["buttons"] == ["Copy Everything", "Close Anyway"]
    assert writer.types("b")["page"] == ["abINT. HUT - DAY", "Rain."]
    copied = writer.clicks("Copy Everything")["copied"]
    assert copied.split() == ["Low", "Water", "abINT.", "HUT", "-", "DAY", "Rain."]
    writer.clicks("Close Anyway")
    writer.ends()
    assert desk.data.read_text("utf-8") == "This is no folder."


def test_a_full_disk_keeps_the_window_open(desk, core_for_tests: ModuleType) -> None:
    writer = desk.starts(core=core_for_tests)
    writer.types("a")
    writer.until("it is kept", lambda sees: sees["waiting"] == 0)
    writer.disk("is full")
    writer.types("b")
    writer.until("it is told", lambda sees: sees["keeping"] == "not_kept" and sees["words"][1:])
    [trouble, line] = writer.sees["words"]
    assert trouble.startswith("The disk is full, so your changes are not being kept right now.")
    assert line == NOT_KEPT
    writer.stays_open()
    [trouble, why, line] = writer.sees["words"]
    assert why.startswith("Écrit is staying open because your last changes are not safe yet. The d")
    assert writer.sees["buttons"] == ["Copy Everything", "Close Anyway"]
    assert writer.types("c")["page"] == ["abcINT. HUT - DAY", "Rain."]

    writer.disk("works")
    writer.until("it is kept again", lambda sees: sees["words"][-1] == KEPT)
    # Nobody can say the second part until the older file has been read.
    over = "They are being kept again, and nothing was lost."
    writer.until("nothing was lost", lambda sees: sees["words"][0].endswith(over))
    assert (len(writer.sees["words"]), writer.sees["buttons"]) == (2, ["OK"])
    writer.closes()
    writer = desk.starts()
    assert writer.sees["page"] == ["abcINT. HUT - DAY", "Rain."]
    assert writer.sees["words"] == [KEPT]
    writer.closes()


def test_closing_waits_for_a_disk_that_does_not_answer(desk, core_for_tests: ModuleType) -> None:
    writer = desk.starts(core=core_for_tests)
    writer.disk("hangs")
    writer.types("a")
    writer.stays_open()
    assert any("closes when that is done" in words for words in writer.sees["words"])
    assert not writer.sees["can_write"]
    writer.disk("works")
    writer.ends()
    writer = desk.starts()
    assert writer.sees["page"] == ["aINT. HUT - DAY", "Rain."]
    writer.closes()


def test_nobody_has_to_wait_for_a_disk_that_never_answers(desk, core_for_tests: ModuleType) -> None:
    writer = desk.starts(core=core_for_tests)
    writer.is_impatient()
    writer.disk("hangs")
    writer.types("a")
    writer.stays_open()
    assert any("The disk does not answer. Wait a little" in own for own in writer.sees["words"])
    assert writer.types("b")["page"] == ["abINT. HUT - DAY", "Rain."]
    writer.stays_open()
    writer.clicks("Close Anyway")
    writer.ends()


@pytest.mark.skipif(sys.platform == "win32", reason="Nobody can delete open files there.")
@pytest.mark.parametrize("closes_at_once", [True, False])
def test_a_folder_that_is_deleted_while_someone_writes(desk, closes_at_once: bool) -> None:
    writer = desk.starts()
    writer.types("a")
    writer.until("it is kept", lambda sees: sees["waiting"] == 0)
    shutil.rmtree(desk.data)
    writer.types("b")
    if closes_at_once:
        writer.closes()
    else:
        # The folder is made again so soon that what is said until then may never be seen.
        over = "They are being kept again, and nothing was lost."
        writer.until("nothing was lost", lambda sees: sees["words"][0].endswith(over))
        assert writer.sees["words"][1:] == [KEPT]
        writer.types("c")
        writer.until("that is kept too", lambda sees: sees["waiting"] == 0)
        writer.is_killed()
    writer = desk.starts()
    assert writer.sees["page"][0] == ("ab" if closes_at_once else "abc") + "INT. HUT - DAY"
    assert writer.sees["words"][-1] == KEPT
    assert writer.repeats("Undo")["page"] == AS_IN_THE_FILE
    writer.closes()


@pytest.mark.skipif(sys.platform == "win32", reason="Nobody can delete open files there.")
def test_a_folder_that_cannot_be_made_again_until_later(desk) -> None:
    writer = desk.starts()
    writer.types("a")
    writer.until("it is kept", lambda sees: sees["waiting"] == 0)
    shutil.rmtree(desk.data)
    desk.data.write_text("This is in the way.", encoding="utf-8")
    writer.types("b")
    writer.until("it is told", lambda sees: sees["keeping"] == "not_kept" and sees["words"][1:])
    writer.stays_open()
    assert writer.sees["buttons"] == ["Copy Everything", "Close Anyway"]
    assert writer.types("cd")["can_write"]
    desk.data.unlink()
    writer.closes()
    writer = desk.starts()
    assert (writer.sees["page"][0], writer.sees["words"]) == ("abcdINT. HUT - DAY", [KEPT])
    writer.closes()


def test_two_programs_on_the_same_script(desk) -> None:
    first = desk.starts()
    first.types("a")
    second = desk.starts()
    [why, line] = second.sees["words"]
    assert why.startswith("This script is already open in another window of Écrit.")
    assert (second.sees["page"], line) == (AS_IN_THE_FILE, NEVER_KEPT)
    second.types("b")
    second.stays_open()
    first.types("c")
    second.clicks("Close Anyway")
    second.ends()
    assert first.sees["words"] == [KEPT]
    first.closes()
    writer = desk.starts()
    assert writer.sees["page"] == ["acINT. HUT - DAY", "Rain."]
    writer.closes()


def is_busy(program) -> None:
    """The program does not end before its last job has. From now on that takes less time than
    opening waits, and more than a slow computer needs to get there."""
    runs = program.sees["runs"]
    program.counting_takes(7)
    program.types("b")
    program.until("it counts", lambda sees: sees["runs"] > runs)
    program.until("it is on the disk", lambda sees: sees["unflushed"] == 0)


def test_a_script_is_opened_again_while_the_program_before_is_ending(
    desk, core_for_tests: ModuleType
) -> None:
    first = desk.starts(core=core_for_tests)
    first.types("a")
    is_busy(first)
    first.disk("hangs")
    first.disappears()
    assert first.process.poll() is None
    second = desk.starts()
    assert (second.sees["page"][0], second.sees["words"]) == ("abINT. HUT - DAY", [KEPT])
    first.ends()
    second.types("c")
    second.closes()
    writer = desk.starts()
    assert writer.sees["page"][0] == "cabINT. HUT - DAY"
    writer.closes()


def test_a_script_is_opened_again_after_closing_it_anyway(desk, core_for_tests: ModuleType) -> None:
    first = desk.starts(core=core_for_tests)
    first.is_impatient()
    is_busy(first)
    first.disk("hangs")
    first.types("c")
    first.stays_open()
    first.clicks("Close Anyway")
    assert first.process.poll() is None
    second = desk.starts()
    # Everything that had reached the disk, and it is kept again.
    assert (second.sees["page"][0], second.sees["words"]) == ("bINT. HUT - DAY", [KEPT])
    first.ends()
    second.closes()


def loses_what_was_typed(folder: Path) -> None:
    """Damages a history so much that only the script from the file is left in it."""
    (folder / "second-copy.db").unlink()
    with contextlib.closing(sqlite3.connect(folder / "history-1.db")) as database:
        database.execute("UPDATE packs SET data = x'00'")
        database.commit()


def test_damage_is_told_once(desk) -> None:
    writer = desk.starts()
    writer.types("abc")
    writer.closes()
    [folder] = (desk.data / "histories").glob("*/history")
    loses_what_was_typed(folder)

    writer = desk.starts()
    [found, line] = writer.sees["words"]
    assert found.startswith("What Écrit has kept of your changes was damaged.")
    assert "Something that you wrote last may be missing." in found
    assert line == KEPT
    writer.types("d")
    writer.closes()
    writer = desk.starts()
    assert writer.sees["words"] == [KEPT]
    assert writer.sees["page"] == ["dINT. HUT - DAY", "Rain."]
    writer.closes()


def test_a_history_of_which_nothing_is_left_is_told_as_it_is(desk) -> None:
    writer = desk.starts()
    writer.types("a")
    writer.closes()
    for file in (desk.data / "histories").glob("*/history/*"):
        file.write_bytes(b"This is no history. " * 1_000)
    writer = desk.starts()
    [found, line] = writer.sees["words"]
    assert "cannot be read. You see the script as it is in the file" in found
    assert (writer.sees["page"], line) == (AS_IN_THE_FILE, KEPT)
    writer.types("b")
    writer.closes()
    writer = desk.starts()
    assert (writer.sees["page"][0], writer.sees["words"]) == ("bINT. HUT - DAY", [KEPT])
    writer.closes()


def test_a_mistake_of_our_own_is_told(desk, core_for_tests: ModuleType) -> None:
    """The history puts it right by itself. No other test here may pass when it happens."""
    writer = desk.starts(core=core_for_tests)
    writer.types("a")
    writer.until("it is kept", lambda sees: sees["waiting"] == 0)
    writer.disk("makes a mistake")
    with pytest.raises(AssertionError, match="a test asked for this"):
        writer.types("b")
        writer.until("nobody sees it", lambda _: False)
    writer.may_err = True
    told = "Écrit made a mistake while it was keeping your changes. It has put that right"
    writer.until("it is told", lambda sees: any(own.startswith(told) for own in sees["words"]))
    writer.types("c")
    writer.until("it is kept again", lambda sees: sees["words"][-1] == KEPT)
    writer.closes()
    writer = desk.starts()
    assert writer.sees["page"] == ["abcINT. HUT - DAY", "Rain."]
    writer.closes()


def test_a_core_that_stops_leaves_every_word(desk, core_for_tests: ModuleType) -> None:
    writer = desk.starts(core=core_for_tests)
    writer.types("ab")
    writer.core_breaks()
    writer.types("c")
    [stopped, _] = writer.sees["words"]
    assert stopped.startswith("Typing has stopped because a part of Écrit failed.")
    assert (writer.sees["page"][0], writer.sees["can_write"]) == ("abINT. HUT - DAY", False)
    assert "abINT. HUT - DAY" in writer.clicks("Copy Everything")["copied"]
    writer.closes()
    writer = desk.starts()
    assert writer.sees["page"] == ["abINT. HUT - DAY", "Rain."]
    writer.closes()


# The keyboard.


def test_everything_can_be_reached_from_the_keyboard(desk) -> None:
    writer = desk.starts()
    page = writer.sees["focus"]
    assert writer.presses("Escape")["focus"] == "Scenes"
    assert [writer.presses("Tab")["focus"] for _ in range(8)] == [
        "Move Up",
        "Move Down",
        "Documents",
        "New Document",
        "Script title",
        KEPT,
        "4 words",
        "Scenes",
    ]
    assert writer.presses("Escape")["focus"] == page
    [tab, _] = writer.presses("Tab")["words"]
    assert tab.startswith("The Tab key does nothing on the page yet.")
    assert writer.sees["focus"] == page
    assert writer.presses("Escape")["focus"] == tab
    assert writer.presses("Tab")["focus"] == "OK"
    writer.presses("Return")
    assert (writer.sees["words"], writer.sees["focus"]) == ([KEPT], page)
    assert writer.types("a")["page"] == ["aINT. HUT - DAY", "Rain."]
    writer.closes()


def test_nobody_waits_long_for_what_never_comes(desk) -> None:
    """A test that fails says so as soon as nothing changes any more, and what there is instead."""
    writer = desk.starts()
    started = time.monotonic()
    with pytest.raises(AssertionError, match=r"never: it snows\. .*INT\. HUT"):
        writer.until("it snows", lambda sees: "Snow." in sees["page"], still=0.5)
    assert time.monotonic() - started < 30
    writer.closes()


def test_the_typing_test_keeps_nothing(desk) -> None:
    writer = desk.starts(options=("--data-folder", str(desk.data), "--typing-test"))
    assert writer.types("a")["page"] == ["aINT. HUT - DAY", "Rain."]
    writer.closes()
    assert not (desk.data / "histories").exists()
    writer = desk.starts()
    assert writer.sees["page"] == AS_IN_THE_FILE
    writer.closes()
