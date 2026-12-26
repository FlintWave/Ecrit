# SPDX-License-Identifier: GPL-3.0-or-later
"""A page follows what others do to its script: a second page, or the list of scenes."""

import logging

import pytest
from PySide6.QtCore import Qt
from PySide6.QtWidgets import QApplication

from ecrit._core import CoreRefusal
from ecrit.app.live import LivePart

Key = Qt.Key
Mod = Qt.KeyboardModifier


@pytest.fixture
def two(open_page):
    """Two pages that show the same script."""

    def start(*paras: str | tuple[str, str]):
        one = open_page(*paras)
        other = open_page(part=one.part.live.part())
        return one, other

    return start


def moves(part: LivePart, scene: str, to: object) -> None:
    """As the list does it, with the cursor at the start of the script."""
    here = part.paragraphs()[0][0], 0
    part.move_scene(scene, to, 0, here, here)


def test_two_pages_show_the_same_whoever_types(two) -> None:
    one, other = two("one", "two", "three")
    heard = []
    other.page.changed.connect(lambda: heard.append(other.page.toPlainText()))
    one.place(1, 3)
    one.type("!\nnew")
    assert heard[-1] == "one\ntwo!\nnew\nthree"
    other.place(3, 5)
    other.type("?")
    one.page.change_kind("note")
    one.page.move_up()
    for writer in (one, other):
        writer.check()
        writer.check_look()
    assert one.texts == ["one", "new", "two!", "three?"]
    assert [kind for kind, _ in one.paras] == ["action", "note", "action", "action"]
    while one.part.labels()[0]:
        other.page.undo()
        one.check()
    assert one.page.toPlainText() == "one\ntwo\nthree"
    while one.part.labels()[1]:
        one.page.redo()
        other.check()
    assert other.page.toPlainText() == "one\nnew\ntwo!\nthree?"
    other.check_look()


# The cursor and the selection stay at their words


@pytest.mark.parametrize(
    ("place", "typed_at", "stands"),
    [
        ((1, 2), (1, 1), (1, 4)),  # Words in front of it push it on.
        ((1, 2), (1, 3), (1, 2)),
        ((1, 2), (1, 2), (1, 2)),  # Words right at it go behind it.
        ((1, 2), (0, 1), (1, 2)),
        ((1, 0, 1, 3), (1, 0), (1, 2, 1, 5)),  # And stay out of a selection at both ends.
        ((1, 0, 1, 3), (1, 3), (1, 0, 1, 3)),
        ((1, 0, 1, 3), (1, 1), (1, 0, 1, 5)),
        ((1, 3, 1, 0), (1, 0), (1, 5, 1, 2)),
        ((1, 3, 1, 0), (1, 3), (1, 3, 1, 0)),
    ],
)
def test_words_that_come_in(two, place, typed_at, stands) -> None:
    one, other = two("one", "two", "three")
    one.place(*place)
    other.place(*typed_at)
    other.type("😀")
    assert one.selection == (stands if len(stands) == 4 else stands * 2)
    one.check()


@pytest.mark.parametrize(
    ("place", "erased", "stands"),
    [
        ((1, 3), ((1, 0), (1, 2)), (1, 1)),
        ((1, 1), ((1, 0), (1, 2)), (1, 0)),
        ((1, 1), ((1, 1), (1, 2)), (1, 1)),
        ((2, 4), ((1, 2), (2, 2)), (1, 4)),  # Two paragraphs became one.
        ((2, 1), ((1, 2), (2, 2)), (1, 2)),
        ((1, 2), ((1, 0), (2, 0)), (1, 0)),  # Its paragraph is gone, so it goes to the next one.
        ((2, 2), ((1, 3), (2, 5)), (1, 3)),
        ((1, 0, 2, 5), ((1, 0), (2, 0)), (1, 0, 1, 5)),
    ],
)
def test_words_that_go_away(two, place, erased, stands) -> None:
    one, other = two("one", "two", "three")
    one.place(*place)
    other.place(*erased[0], *erased[1])
    other.press(Key.Key_Delete)
    assert one.selection == (stands if len(stands) == 4 else stands * 2)
    one.check()


def test_the_last_paragraph_goes_away(open_page) -> None:
    writer = open_page("one", "two")
    writer.place(1, 1)
    first, last = writer.ids
    here = first, 0
    commands = [("delete_paras", writer.part.id, [last])]
    writer.part.live.edit("run", commands, "menu", 0, *2 * [(writer.part.id, here, here)])
    assert (writer.texts, writer.selection) == (["one"], (0, 3, 0, 3))
    writer.check()


@pytest.mark.parametrize(("at", "stands"), [(1, (1, 1)), (2, (1, 2)), (3, (2, 1))])
def test_a_paragraph_is_split(two, at: int, stands: tuple) -> None:
    one, other = two("one", "word", "three")
    one.place(1, at)
    other.place(1, 2)
    other.type("\n")
    assert one.selection == stands * 2


SCENES = (
    ("scene_heading", "A"),
    ("action", "one"),
    ("scene_heading", "B"),
    ("action", "two"),
    ("action", "three"),
    ("scene_heading", "C"),
)


def test_the_cursor_goes_with_the_scene_it_is_in(open_page) -> None:
    writer = open_page(*SCENES)
    writer.place(3, 1, 4, 2)
    moves(writer.part, writer.ids[2], "up")
    assert writer.page.toPlainText() == "B\ntwo\nthree\nA\none\nC"
    assert writer.selection == (1, 1, 2, 2)
    writer.check()
    writer.type("x")  # It takes the place of what is still selected.
    assert writer.page.toPlainText() == "B\ntxree\nA\none\nC"


def test_a_selection_that_was_torn_apart_is_given_up(open_page) -> None:
    """Other words lie between its ends now. The next letter would take their place."""
    writer = open_page(*SCENES)
    writer.place(1, 1, 3, 2)
    moves(writer.part, writer.ids[2], "up")
    assert writer.selection == (1, 2, 1, 2)
    writer.type("x")
    assert writer.page.toPlainText() == "B\ntwxo\nthree\nA\none\nC"


def test_a_selection_beside_what_moves_stays(open_page) -> None:
    writer = open_page(*SCENES)
    writer.place(0, 0, 1, 3)
    moves(writer.part, writer.ids[2], "down")
    assert writer.page.toPlainText() == "A\none\nC\nB\ntwo\nthree"
    assert writer.selection == (0, 0, 1, 3)


# What is on the screen stays there


@pytest.fixture
def long_script(open_page):
    writer = open_page(
        *(
            ("scene_heading", f"INT. ROOM {n // 5}") if n % 5 == 0 else f"Line {n} of the script."
            for n in range(400)
        )
    )
    writer.place(200, 3)
    QApplication.processEvents()
    return writer


def top_of(writer, row: int) -> int:
    block = writer.page.document().findBlockByNumber(row)
    layout = writer.page.document().documentLayout()
    return round(layout.blockBoundingRect(block).top()) - writer.page.verticalScrollBar().value()


@pytest.mark.parametrize("is_in_view", [True, False])
def test_edits_elsewhere_do_not_move_what_is_in_view(long_script, is_in_view: bool) -> None:
    writer = long_script
    bar = writer.page.verticalScrollBar()
    if not is_in_view:
        bar.setValue(bar.value() + 3_000)
    row = next(row for row in range(400) if top_of(writer, row) > 200)
    para, before, scrolled = writer.ids[row], top_of(writer, row), bar.value()
    here = writer.ids[0], 0
    writer.part.replace(here, here, "\n".join("new" * 9), "co_writer", 0, here, here)
    moves(writer.part, writer.ids[-5], "up")
    assert abs(top_of(writer, writer.ids.index(para)) - before) <= 1
    assert bar.value() > scrolled + 300
    assert writer.page.selected[1] == (writer.ids[200 + 26], 3)


def test_an_edit_between_the_cursor_and_what_is_in_view(long_script) -> None:
    writer = long_script
    bar = writer.page.verticalScrollBar()
    bar.setValue(bar.value() + 3_000)
    row = next(row for row in range(400) if top_of(writer, row) > 200)
    para, before = writer.ids[row], top_of(writer, row)
    here = writer.ids[210], 0
    assert top_of(writer, 210) < 0
    writer.part.replace(here, here, "\n".join("new" * 9), "co_writer", 0, here, here)
    assert abs(top_of(writer, writer.ids.index(para)) - before) <= 1


def test_the_page_goes_along_with_the_scene_that_is_written_in(long_script) -> None:
    writer = long_script
    para, before = writer.ids[200], top_of(writer, 200)
    for way in ("up", "up", "down"):
        moves(writer.part, writer.ids[writer.ids.index(para)], way)
        assert abs(top_of(writer, writer.ids.index(para)) - before) <= 1
    assert writer.ids.index(para) == 195
    writer.check()


# What is being composed goes on


def test_a_composition_goes_on_when_something_else_changes(two, input_method) -> None:
    one, other = two("one", "two", "three")
    one.place(1, 1)
    input_method.compose(one, "ni")
    start = one.ids[1], 0
    # In front of it in the same paragraph, in another one, and its paragraph moves.
    one.part.replace(start, start, "ab", "co_writer", 0, start, start)
    one.part.split((one.ids[0], 1), "note", 0, start, start)
    one.part.move([start[0]], None, 0, start, start)
    one.check()
    assert (one.composing, input_method.unfinished) == ("ni", "ni")
    [shown] = [
        block
        for row in range(4)
        if (block := one.page.document().findBlockByNumber(row)).layout().preeditAreaText()
    ]
    assert (shown.text(), shown.layout().preeditAreaPosition()) == ("abtwo", 3)
    one.page._finish_composing()
    assert one.texts == ["abtniwo", "o", "ne", "three"]
    assert one.composing == ""
    other.check()


def test_a_composition_ends_with_its_paragraph(two, input_method) -> None:
    one, other = two("one", "two", "three")
    one.place(1, 1)
    input_method.compose(one, "ni")
    other.place(1, 0, 2, 0)
    other.press(Key.Key_Delete)
    assert (one.composing, input_method.unfinished) == ("", "")
    one.type("x")
    assert one.texts == ["one", "xthree"]


@pytest.mark.parametrize("row", [0, 1, 2])
def test_composing_over_a_selection(two, input_method, row: int) -> None:
    """It goes on unless what is selected was changed, because it would take the new words too."""
    one, other = two("one", "two", "three", "four")
    one.place(1, 1, 2, 2)
    input_method.compose(one, "ni")
    one.check()
    other.place(row, 1)
    other.type("X")
    one.check()
    if row == 0:
        [marked] = one.page.extraSelections()
        assert (one.composing, marked.cursor.selectedText()) == ("ni", "wo\u2029th")
        one.page._finish_composing()
        assert one.texts == ["oXne", "tniree", "four"]
    else:
        assert (one.composing, input_method.unfinished) == ("", "")
        assert one.page.extraSelections() == []
        assert len(one.texts) == 4


# Trouble


def test_undo_that_waits_does_not_take_back_what_others_did(two, monkeypatch) -> None:
    one, other = two("one", "two")
    one.type("a")

    def reading(_: object) -> None:
        refusal = CoreRefusal("The older steps are still being read.")
        refusal.reason = "not_yet"
        raise refusal

    monkeypatch.setattr(one.part, "undo", reading)
    one.page.undo()
    monkeypatch.undo()
    other.place(1, 3)
    other.type("b")
    one.page.look_again.emit()
    assert one.texts == ["aone", "twob"]


def test_words_that_only_a_page_has_go_to_the_core_before_an_edit_elsewhere(two) -> None:
    one, other = two("one", "two")
    one.page.strict = other.page.strict = False
    one.page.textCursor().insertText("lost? ")
    other.place(0, 3)
    other.type("!")
    assert one.texts == ["lost? one!", "two"]
    one.check()
    other.check()


def test_a_change_that_cannot_be_drawn(two, caplog) -> None:
    one, other = two("one", "two")
    one.page.strict = False
    del one.page.ids[0]  # As after a mistake of our own.
    other.type("a")
    assert [record.levelno for record in caplog.records] == [logging.ERROR]
    one.check()
    one.check_look()


def test_a_step_of_another_draft_is_told_and_nothing_is_done(open_page, signals) -> None:
    """The page used to take this for a mistake of its own, and was drawn anew."""
    one = open_page("one", "two")
    live, draft = one.part.live, one.part.id
    here = draft, (one.ids[0], 0), (one.ids[0], 0)
    outcome = live.edit("add_part", "plan", [(None, "note", "card")], [], None, 0, here)
    plan = outcome.changes[0][0]
    [(card, _, _)] = live.snapshot(plan).paragraphs()
    commands = [
        ("insert_text", plan, card, 0, "a"),
        ("insert_text", draft, one.ids[0], 0, "a"),
    ]
    live.edit("run", commands, "menu", 0, here, here)
    outcome = live.edit("add_part", "draft", [(None, "note", "new")], [], None, 0, here)
    live._project.open_draft(outcome.changes[0][0])
    told = signals(one.page, "other_draft")
    drawn = signals(one.page, "changed")
    one.page.undo()
    assert (told, drawn, one.texts) == ([()], [], ["aone", "two"])
    live._project.open_draft(draft)
    one.page.undo()
    assert one.texts == ["one", "two"]
    live._project.open_draft(outcome.changes[0][0])
    one.page.redo()
    assert (len(told), one.texts) == (2, ["one", "two"])


def test_going_to_a_paragraph(long_script, signals) -> None:
    writer = long_script
    heard = signals(writer.page, "moved_to")
    writer.type("a")
    writer.page.go_to(writer.ids[100])
    assert writer.selection == (100, 0, 100, 0)
    assert 0 <= top_of(writer, 100) < 30
    writer.type("b")
    writer.page.undo()  # Going somewhere ends a step.
    assert writer.texts[200].startswith("INTa")
    writer.page.go_to("0" * 32)
    assert writer.selection == (100, 0, 100, 0)
    assert heard == [(writer.ids[100],)]
    writer.page.hold()
    writer.page.go_to(writer.ids[300])  # Reading goes on.
    assert writer.selection == (300, 0, 300, 0)
