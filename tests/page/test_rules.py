# SPDX-License-Identifier: GPL-3.0-or-later
"""The review focus of `typing-core`, line by line, and the scenarios of its `page-editing` spec
that have no file of their own. Random editing is in `test_random.py`, speed in `test_speed.py`."""

import os
import time

import pytest
from PySide6.QtCore import Qt
from PySide6.QtWidgets import QApplication

Key = Qt.Key
Mod = Qt.KeyboardModifier


# The review focus


def test_what_a_person_sees_as_one_letter_is_one_letter(open_page) -> None:
    """Emoji, flags and letters built from several code points, forward, back and erased."""
    letters = ["👨‍👩‍👧", "🇨🇦", "e\u0301", "👋🏽", "a", "각"]
    writer = open_page("".join(letters))
    writer.place(0, 0)
    stops = [0]
    for _ in letters:
        writer.press(Key.Key_Right)
        stops.append(writer.selection[3])
    assert stops[-1] == len("".join(letters).encode("utf-16-le")) // 2
    for stop in reversed(stops[:-1]):
        writer.press(Key.Key_Left)
        assert writer.selection[3] == stop
    for n in range(1, len(letters) + 1):
        writer.press(Key.Key_Delete)
        assert writer.texts == ["".join(letters[n:])]
    writer.page.undo()
    writer.press(Key.Key_End, Mod.ControlModifier)
    for n in range(1, len(letters) + 1):
        writer.press(Key.Key_Backspace)
        assert writer.texts == ["".join(letters[:-n])]


def test_five_megabytes_pasted_by_accident(open_page) -> None:
    writer = open_page("before", "after")
    writer.place(0, 6)
    line = "The rain has not stopped since morning, and nobody has said why.\r\n"
    before = writer.session.paragraphs()

    start = time.perf_counter()
    writer.paste(line * (5_000_000 // len(line)))
    QApplication.processEvents()
    pasted = time.perf_counter() - start
    assert len(writer.texts) > 70_000
    writer.type("X")

    start = time.perf_counter()
    writer.page.undo()  # the letter
    writer.page.undo()
    QApplication.processEvents()
    undone = time.perf_counter() - start

    print(f"\n5 MB pasted in {pasted:.2f} s and undone in {undone:.2f} s")
    assert writer.session.paragraphs() == before
    writer.check()
    writer.check_look()
    # Shared machines are slower, and the core that CI builds for the tests is a debug build.
    assert max(pasted, undone) < (8 if os.environ.get("CI") else 2)


@pytest.mark.parametrize(
    ("text", "after"),
    [
        ("a\0b", ["ab"]),
        ("a\u2028b", ["a\u2028b"]),
        ("a\vb", ["a\u2028b"]),
        ("a\u2029b", ["a", "b"]),
        ("a\nb", ["a", "b"]),
        ("a\rb", ["a", "b"]),
        ("a\r\nb", ["a", "b"]),
        # The blank line between them is their spacing: two paragraphs of prose are read as such.
        ("a\n\rb", ["a", "b"]),
        ("a\fb\x85c", ["a", "b", "c"]),
        ("\n", ["", ""]),
        ("a\ufdd0b\ufdd1c", ["abc"]),
        ("a\ufeff\ufffc\x1bb", ["ab"]),
        ("a\tb\u00a0c", ["a\tb\u00a0c"]),
    ],
)
def test_strange_characters_in_a_paste(open_page, text: str, after: list[str]) -> None:
    writer = open_page("")
    writer.paste(text)

    assert writer.texts == after
    writer.check_look()


def test_erasing_everything_and_typing_on(open_page) -> None:
    writer = open_page(("scene_heading", "one"), ("character", "two"), ("dialogue", "three"))
    writer.select_all()
    writer.press(Key.Key_Delete)
    assert writer.paras == [("action", "")]
    writer.check_look()
    writer.type("new")

    assert writer.paras == [("action", "new")]


@pytest.mark.parametrize("to", [(0, 1), (1, 0), (1, 2), (2, 1)])
def test_dropping_a_selection_into_itself(open_page, to: tuple[int, int]) -> None:
    writer = open_page("one", "two", "three")
    writer.place(0, 1, 2, 1)
    before = writer.session.paragraphs()
    writer.drag_to(*to)

    assert writer.session.paragraphs() == before
    assert writer.selection == (0, 1, 2, 1)
    assert writer.session.labels() == (None, None)


# What a screenwriter expects, D14 in the design


@pytest.mark.parametrize("end", [(2, 14), (3, 0)])
def test_erasing_a_whole_scene_leaves_no_empty_heading(open_page, end: tuple[int, int]) -> None:
    writer = open_page(("scene_heading", "INT. PIER"), "one", "A lamp swings.", ("dialogue", ""))
    gone = writer.ids[0]
    writer.place(0, 0, *end)
    writer.press(Key.Key_Backspace)

    assert writer.paras[0] in [("action", ""), ("dialogue", "")]
    assert gone not in writer.ids
    writer.check_look()


def test_erasing_the_only_scene_leaves_an_empty_action(open_page) -> None:
    writer = open_page(("scene_heading", "INT. PIER"), ("character", "Mara"), ("dialogue", "Yes."))
    gone = writer.ids
    writer.place(0, 0, 2, 4)
    writer.press(Key.Key_Backspace)

    assert writer.paras == [("action", "")]
    assert writer.ids[0] not in gone[:1]
    writer.check_look()


def test_backspace_and_then_enter_brings_the_paragraph_back(open_page) -> None:
    writer = open_page(("character", "Mara"), ("dialogue", "Yes."))
    before = writer.session.paragraphs()
    writer.place(1, 0)
    writer.press(Key.Key_Backspace)
    assert writer.texts == ["MaraYes."]
    writer.type("\n")

    assert writer.session.paragraphs() == before
    assert writer.selection == (1, 0, 1, 0)
    writer.check_look()


@pytest.mark.parametrize(
    ("kind", "then"),
    [("scene_heading", "action"), ("character", "dialogue"), ("dialogue", "dialogue")],
)
def test_lines_pasted_after_a_line_take_the_kind_that_follows(
    open_page, kind: str, then: str
) -> None:
    writer = open_page((kind, "INT. PIER"))
    writer.place(0, 9)
    writer.paste(" 9\r\nA lamp swings.\r\nNobody moves.")

    assert writer.paras == [
        (kind, "INT. PIER 9"),
        (then, "A lamp swings."),
        (then, "Nobody moves."),
    ]
    writer.check_look()


# The scenarios


def test_scenario_a_change_the_core_did_not_make(open_page) -> None:
    writer = open_page("one")
    writer.page.strict = False
    writer.page.textCursor().insertText("words from elsewhere, ")
    QApplication.processEvents()
    writer.check()

    assert writer.texts == ["words from elsewhere, one"]


def test_scenario_cancelled_composition(open_page) -> None:
    writer = open_page("one")
    version = writer.session.version
    writer.compose("n")
    writer.compose("ni")
    writer.press(Key.Key_Escape)
    writer.compose("")

    assert writer.session.version == version
    assert writer.session.labels() == (None, None)
    assert (writer.texts, writer.composing) == (["one"], "")


def test_scenario_paste_from_a_web_page(open_page) -> None:
    writer = open_page(("dialogue", ""))
    writer.paste("One\r\nTwo\r\n", html="<p style='color:red'>One</p><p><b>Two</b></p>")

    assert writer.paras == [("dialogue", "One"), ("dialogue", "Two"), ("dialogue", "")]
    writer.check_look()


def test_scenario_undo_a_move(open_page) -> None:
    writer = open_page("one", "two", "three")
    writer.place(2, 3)
    writer.page.move_up()
    assert writer.session.labels()[0] == "Move Paragraphs"
    writer.page.undo()

    assert writer.texts == ["one", "two", "three"]
    assert writer.selection == (2, 3, 2, 3)
