# SPDX-License-Identifier: GPL-3.0-or-later
"""Whole paragraphs keep their kinds on the clipboard, and their IDs when they are only moved."""

import json

import pytest
from PySide6.QtCore import QMimeData, Qt
from PySide6.QtGui import QKeySequence
from PySide6.QtWidgets import QApplication

from ecrit.ui.page import clipboard
from ecrit.ui.page.clipboard import FORMAT, VERSION

Drop = Qt.DropAction
Standard = QKeySequence.StandardKey

SCRIPT = [
    ("scene_heading", "INT. ARCHIVE"),
    ("action", "A lamp swings."),
    ("character", "Mara"),
    ("dialogue", "It was.\u2028It left."),
    ("scene_heading", "EXT. PIER"),
    ("action", ""),
]


@pytest.fixture
def script(open_page):
    return open_page(*SCRIPT)


def copied() -> dict:
    return json.loads(QApplication.clipboard().mimeData().data(FORMAT).data())


def holds_only_words() -> bool:
    return QApplication.clipboard().mimeData().formats() == ["text/plain"]


def copy(writer, *ends: int) -> None:
    writer.place(*ends)
    writer.standard(Standard.Copy)


def cut(writer, *ends: int) -> None:
    writer.place(*ends)
    writer.standard(Standard.Cut)


def paste(writer, *place: int) -> None:
    writer.place(*place)
    writer.standard(Standard.Paste)
    writer.check_look()


# What goes on the clipboard


def test_whole_paragraphs_are_copied_twice(script) -> None:
    copy(script, 2, 0, 4, 0)

    assert QApplication.clipboard().text() == "Mara\nIt was.\nIt left.\n"
    assert copied() == {
        "version": VERSION,
        "lines": True,
        "paragraphs": [
            {"id": script.ids[2], "kind": "character", "text": "Mara"},
            {"id": script.ids[3], "kind": "dialogue", "text": "It was.\u2028It left."},
        ],
    }


@pytest.mark.parametrize("ends", [(1, 2, 1, 6), (1, 0, 1, 6), (1, 6, 1, 14), (0, 5, 0, 1)])
def test_part_of_one_paragraph_is_only_words(script, ends: tuple[int, ...]) -> None:
    copy(script, *ends)

    assert holds_only_words()


def test_paragraphs_selected_in_part_have_no_id(script) -> None:
    copy(script, 3, 3, 0, 5)

    assert [para["id"] for para in copied()["paragraphs"]] == [None, *script.ids[1:3], None]
    assert [para["text"] for para in copied()["paragraphs"]] == [
        "ARCHIVE",
        "A lamp swings.",
        "Mara",
        "It ",
    ]


def test_a_break_selected_by_accident_adds_no_empty_line(script) -> None:
    copy(script, 0, 12, 2, 0)

    assert [para["text"] for para in copied()["paragraphs"]] == ["A lamp swings."]


def test_selecting_alone_is_quick_and_gives_only_words(script) -> None:
    script.place(0, 0, 4, 0)

    assert script.page.createMimeDataFromSelection().formats() == ["text/plain"]


# Cut and copy


def test_a_scene_that_is_cut_and_pasted_is_the_same_scene(script) -> None:
    before = script.session.paragraphs()
    cut(script, 0, 0, 4, 0)
    assert script.paras == SCRIPT[4:]
    script.page.undo()
    assert script.session.paragraphs() == before
    script.page.redo()

    paste(script, 1, 0)
    assert script.session.paragraphs() == [before[4], *before[:4]]
    script.page.undo()
    assert script.session.paragraphs() == before[4:]


def test_a_scene_that_is_copied_is_a_new_scene(script) -> None:
    before = script.session.paragraphs()
    copy(script, 0, 0, 2, 0)
    paste(script, 5, 0)

    assert script.paras == [*SCRIPT[:5], *SCRIPT[:2]]
    assert script.ids[:5] == [para for para, _, _ in before[:5]]
    assert len(set(script.ids)) == 7


def test_pasting_paragraphs_over_a_selection_is_one_step(script) -> None:
    before = script.session.paragraphs()
    copy(script, 2, 0, 4, 0)
    paste(script, 0, 0, 2, 0)
    assert script.paras == [*SCRIPT[2:4], *SCRIPT[2:]]
    script.page.undo()

    assert script.session.paragraphs() == before
    assert script.selection == (0, 0, 2, 0)


def undo_once(writer) -> str | None:
    """Takes back one step, gives its name, and makes sure that it was the only one."""
    name = writer.session.labels()[0]
    writer.standard(Standard.Undo)
    writer.check_look()
    assert writer.session.labels()[0] is None
    return name


def test_pasting_a_scene_over_itself_keeps_it_the_same_scene(script) -> None:
    before = script.session.paragraphs()
    copy(script, 0, 0, 2, 0)
    paste(script, 0, 0, 2, 0)

    assert script.session.paragraphs() == before
    assert undo_once(script) == "Paste"
    assert script.session.paragraphs() == before


def test_pasting_the_whole_script_over_itself(script) -> None:
    before = script.session.paragraphs()
    script.select_all()
    script.standard(Standard.Copy)
    script.standard(Standard.Paste)
    script.check_look()

    # The empty last line is only touched by the selection, so it is not copied.
    assert script.session.paragraphs() == before[:5]
    assert undo_once(script) == "Paste"
    assert script.session.paragraphs() == before


def test_pasting_other_paragraphs_over_the_whole_script(script, open_page) -> None:
    before = script.session.paragraphs()
    other = open_page(("character", "Tomás"), ("dialogue", "Yes."), "end")
    copy(other, 0, 0, 2, 0)
    script.select_all()
    script.standard(Standard.Paste)
    script.check_look()

    assert script.session.paragraphs() == other.session.paragraphs()[:2]
    assert script.selection == (1, 4, 1, 4)
    assert undo_once(script) == "Paste"
    assert script.session.paragraphs() == before


def test_pasting_paragraphs_into_an_empty_script(script, open_page) -> None:
    copy(script, 2, 0, 4, 0)
    empty = open_page()
    first = empty.session.paragraphs()
    paste(empty, 0, 0)

    assert empty.session.paragraphs() == script.session.paragraphs()[2:4]
    assert undo_once(empty) == "Paste"
    assert empty.session.paragraphs() == first
    empty.standard(Standard.Redo)
    empty.check_look()
    assert empty.ids == script.ids[2:4]


def test_the_words_of_one_paragraph_can_be_pasted_among_words(script) -> None:
    """A double click selects the whole of a name, and nobody wants that to break a sentence."""
    copy(script, 2, 0, 2, 4)
    paste(script, 1, 2)
    paste(script, 1, 18)

    assert script.texts[1] == "A Maralamp swings.Mara"
    assert len(script.texts) == len(SCRIPT)


def test_the_words_of_one_paragraph_keep_their_kind_on_a_line_of_their_own(script) -> None:
    copy(script, 2, 0, 2, 4)
    paste(script, 5, 0)
    assert script.paras[5] == ("character", "Mara")
    paste(script, 1, 0, 1, 14)

    assert script.paras[1] == ("character", "Mara")


# Dragging


def test_dragging_whole_paragraphs_with_ctrl_makes_new_ones(script) -> None:
    script.place(0, 0, 2, 0)
    script.drag_to(5, 0, Drop.CopyAction)

    assert script.paras == [*SCRIPT[:5], *SCRIPT[:2]]
    assert len(set(script.ids)) == 7
    assert script.session.labels()[0] == "Drop"
    script.page.undo()
    assert script.paras == SCRIPT


def test_dragging_words_with_ctrl_among_words(script) -> None:
    script.place(2, 0, 2, 4)
    script.drag_to(1, 2, Drop.CopyAction)

    assert script.texts[1] == "A Maralamp swings."


def test_paragraphs_dragged_in_from_another_window_keep_their_kinds(script, open_page) -> None:
    other = open_page(("character", "Tomás"), ("dialogue", "Yes."), "end")
    copy(other, 0, 0, 2, 0)
    mime = QApplication.clipboard().mimeData()
    assert script.drop(5, 0, mime, Drop.MoveAction) == Drop.MoveAction

    assert script.paras[5:] == [("character", "Tomás"), ("dialogue", "Yes.")]
    assert script.ids[5:] == other.ids[:2]


# Data nobody can trust


def good() -> dict:
    return {
        "version": VERSION,
        "lines": True,
        "paragraphs": [{"id": None, "kind": "note", "text": "inside"}],
    }


def changed(**changes: object) -> bytes:
    return json.dumps(good() | changes).encode()


def with_para(**changes: object) -> bytes:
    return changed(paragraphs=[good()["paragraphs"][0] | changes])


DAMAGED = {
    "nothing": b"",
    "not JSON": b"\xff\x00{",
    "cut off": changed()[:-5],
    "a list": b"[]",
    "a number": b"7",
    "null": b"null",
    "nested without end": b"[" * 100_000,
    "a huge number": b"9" * 10_000,
    "a later version": changed(version=VERSION + 1),
    "no version": b'{"paragraphs": []}',
    "no paragraphs": changed(paragraphs=[]),
    "paragraphs of the wrong type": changed(paragraphs="abc"),
    "lines of the wrong type": changed(lines="yes"),
    "a paragraph of the wrong type": changed(paragraphs=[["a", "b", "c"]]),
    "an unknown kind": with_para(kind="opera"),
    "a section too deep": with_para(kind="section_256"),
    "a kind of the wrong type": with_para(kind=["note"]),
    "a short ID": with_para(id="abc"),
    "an ID that is no number": with_para(id="z" * 32),
    "an ID of the wrong type": with_para(id=5),
    "text of the wrong type": with_para(text=None),
}


def paste_data(writer, data: bytes) -> None:
    mime = QMimeData()
    mime.setText("plain")
    mime.setData(FORMAT, data)
    QApplication.clipboard().setMimeData(mime)
    writer.select_all()
    writer.standard(Standard.Paste)


@pytest.mark.parametrize("name", DAMAGED)
def test_damaged_data_falls_back_to_the_words(open_page, name: str) -> None:
    writer = open_page("one")
    paste_data(writer, DAMAGED[name])

    assert writer.paras == [("action", "plain")]


def test_too_much_data_falls_back_to_the_words(open_page, monkeypatch) -> None:
    writer = open_page("one")
    monkeypatch.setattr(clipboard, "MOST_BYTES", len(changed()) - 1)
    paste_data(writer, changed())
    assert writer.paras == [("action", "plain")]

    monkeypatch.setattr(clipboard, "MOST_BYTES", len(changed()))
    paste_data(writer, changed())
    assert writer.paras == [("note", "inside")]


def test_strange_characters_and_repeated_ids_in_the_data(open_page) -> None:
    writer = open_page("one")
    same = {"id": "0" * 31 + "7", "kind": "section_9"}
    texts = ["a\0b\ud83dc", "x\u2029y", "l\nm\ufeff"]
    paste_data(writer, changed(paragraphs=[same | {"text": text} for text in texts]))

    assert [kind for kind, _ in writer.paras] == ["section_9"] * 4
    assert writer.texts == ["abc", "x", "y", "l\u2028m"]
    assert writer.ids[0] == same["id"]
    assert len(set(writer.ids)) == 4
