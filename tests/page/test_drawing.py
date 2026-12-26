# SPDX-License-Identifier: GPL-3.0-or-later
"""The page draws what the core answers, and nothing else."""

import time
from difflib import SequenceMatcher
from itertools import combinations

import pytest
from PySide6.QtCore import Qt
from PySide6.QtGui import QFont
from PySide6.QtWidgets import QApplication

from ecrit.ui.kinds import KINDS, name_of
from ecrit.ui.page import ScriptPage
from ecrit.ui.page.places import row_of

ALL = [(kind, f"Words of {kind}") for kind in KINDS]


def test_shows_the_script_it_is_given(open_page) -> None:
    writer = open_page(*ALL)

    assert writer.shown() == writer.part.paragraphs()
    writer.check_look()


def test_an_empty_script_is_one_empty_action(open_page) -> None:
    writer = open_page()

    assert writer.paras == [("action", "")]


def test_showing_another_script_replaces_the_first(open_page) -> None:
    writer = open_page("one", "two")
    other = open_page(("dialogue", "three"))

    writer.page.set_part(other.part)

    assert writer.page.ids == other.ids
    assert writer.page.toPlainText() == "three"
    assert not writer.page.document().isUndoRedoEnabled()


@pytest.mark.parametrize("kind", ["scene_heading", "character", "transition"])
def test_capitals_are_only_drawn(open_page, kind: str) -> None:
    writer = open_page((kind, "Int. Café"))
    letters = writer.page.document().firstBlock().begin().fragment().charFormat()

    assert letters.fontCapitalization() == QFont.Capitalization.AllUppercase
    assert writer.texts == ["Int. Café"]
    writer.select_all()
    writer.page.copy()
    assert writer.page.createMimeDataFromSelection().text() == "Int. Café"


def test_every_kind_has_a_name_a_person_can_read() -> None:
    names = [name_of(kind) for kind in KINDS]

    assert len(set(names)) == len(names)
    assert name_of("scene_heading") == "Scene Heading"
    assert name_of("section_12") == "Section 12"
    assert all(name.replace(" ", "").isalnum() for name in names)


def test_the_page_introduces_itself(open_page) -> None:
    page = open_page(("dialogue", "Hello")).page

    assert page.accessibleName() == "Script page, Escape to leave"
    assert page.accessibleDescription() == "Dialogue"


def test_the_description_follows_the_cursor(open_page) -> None:
    writer = open_page("one", ("character", "Mara"))
    writer.place(1, 2)

    assert writer.page.accessibleDescription() == "Character"
    writer.page.change_kind("transition")
    assert writer.page.accessibleDescription() == "Transition"


def alike(old: str, new: str) -> float:
    """How Orca measures two texts (`_strings_are_redundant`, Orca 51)."""
    return round(SequenceMatcher(None, old.lower(), new.lower()).ratio(), 2)


def test_orca_says_a_new_line_type(open_page) -> None:
    """Orca says nothing about a description that is 0.85 alike the last one it said, or when the
    page gets the focus, 0.7 alike the name. Only the kinds with almost the same name are."""
    name = open_page("").page.accessibleName()
    names = [name_of(kind) for kind in KINDS]
    dropped = {frozenset(pair) for pair in combinations(names, 2) if alike(*pair) >= 0.85}
    sections = ["Section 1", "Section 2", "Section 3"]

    assert dropped == {
        frozenset(("Comic Page", "Comic Panel")),
        *(frozenset(pair) for pair in combinations(sections, 2)),
    }
    assert all(alike(name, other) < 0.7 for other in names)


@pytest.mark.parametrize("old", KINDS)
def test_changing_the_kind_changes_everything_about_the_look(open_page, old: str) -> None:
    writer = open_page((old, "one 😀 two"), (old, ""))
    for new in KINDS:
        writer.select_all()
        writer.page.change_kind(new)
        writer.check()
        writer.check_look()


@pytest.mark.parametrize("first", ["", "one"])
@pytest.mark.parametrize("second", ["", "two"])
def test_joining_and_splitting_leave_no_trace_of_the_other_kind(
    open_page, first: str, second: str
) -> None:
    writer = open_page(("scene_heading", first), ("dialogue", second), ("character", "Mara"))
    writer.place(1, 0)
    writer.press(Qt.Key.Key_Backspace)
    writer.check_look()
    writer.page.undo()
    writer.check()
    writer.check_look()
    writer.place(0, len(first))
    writer.type("\n")
    writer.check_look()


def test_erasing_whole_paragraphs_leaves_the_next_one_as_it_was(open_page) -> None:
    writer = open_page(("scene_heading", "one"), ("character", "two"), ("dialogue", "three"))
    kept = writer.ids[2]
    writer.place(0, 0, 2, 0)
    writer.press(Qt.Key.Key_Delete)

    assert writer.paras == [("dialogue", "three")]
    assert writer.ids == [kept]
    writer.check_look()


def test_a_new_text_size_reaches_every_kind(open_page) -> None:
    writer = open_page(*ALL)
    writer.page.resize(1600, 700)  # Room for the column at both sizes.
    QApplication.processEvents()
    font = writer.page.font()
    margin = writer.page.document().findBlockByNumber(2).blockFormat().leftMargin()
    font.setPixelSize(32)
    writer.page.setFont(font)

    assert writer.page.document().findBlockByNumber(2).blockFormat().leftMargin() > 1.8 * margin
    writer.check()
    writer.check_look()


def test_a_new_width_leaves_no_layout_for_later(open_page) -> None:
    """Qt would go on laying out a long script in steps, and a key press would have to wait."""
    writer = open_page(*("one two three four five six seven " * 5 for _ in range(2_000)))
    start = time.perf_counter()
    writer.page.resize(500, 700)
    resized = time.perf_counter()
    writer.page.document().documentLayout().documentSize()  # Finishes whatever is left.
    finished = time.perf_counter()

    assert finished - resized < resized - start


def test_undoing_a_change_of_the_title_page_leaves_the_page_where_it_is(open_page) -> None:
    writer = open_page(*(f"Line {n}" for n in range(300)))
    writer.place(200, 3)
    bar = writer.page.verticalScrollBar()
    before = bar.value()
    assert before > 0
    here = (writer.ids[200], 3)
    live, draft = writer.part.live, writer.part.id
    live.edit("add_field", draft, "Title", "Salt", None, 0, (draft, here, here))
    for do, fields in [(writer.page.undo, ()), (writer.page.redo, (("Title", "Salt"),))]:
        do()
        assert live.snapshot(draft).fields() == fields
        assert bar.value() == before
        writer.check()


def test_a_page_without_a_script_ignores_the_keyboard(qtbot) -> None:
    page = ScriptPage()
    qtbot.addWidget(page)
    qtbot.keyClicks(page, "abc")
    page.undo()
    page.move_up()

    assert page.toPlainText() == ""


def test_a_row_is_found_from_anywhere() -> None:
    ids = [f"p{n}" for n in range(700)]
    for near in (0, 1, 350, 698, 699, 5_000):
        assert [row_of(ids, f"p{n}", near) for n in range(700)] == list(range(700))
        with pytest.raises(ValueError):
            row_of(ids, "gone", near)
    assert row_of(["p0"], "p0", 0) == 0
