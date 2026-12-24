# SPDX-License-Identifier: GPL-3.0-or-later
"""What happens when something changes the page behind the core's back, and when the core fails."""

import logging

import pytest
from PySide6.QtCore import Qt
from PySide6.QtGui import (
    QAccessible,
    QFont,
    QTextBlockFormat,
    QTextCharFormat,
    QTextCursor,
    QTextDocument,
)
from PySide6.QtWidgets import QApplication

from ecrit._core import CoreRefusal, Session
from ecrit.ui.page import PageDrift
from ecrit.ui.page import script_page as module

KEEP = QTextCursor.MoveMode.KeepAnchor


def cursor_over(writer, row: int, at: int, to_row: int, to: int) -> QTextCursor:
    document = writer.page.document()
    cursor = QTextCursor(document)
    cursor.setPosition(document.findBlockByNumber(row).position() + at)
    cursor.setPosition(document.findBlockByNumber(to_row).position() + to, KEEP)
    return cursor


def insert(writer) -> None:
    cursor_over(writer, 1, 1, 1, 1).insertText("XY\nZ")


def remove(writer) -> None:
    cursor_over(writer, 0, 1, 2, 2).removeSelectedText()


def replace(writer) -> None:
    cursor_over(writer, 0, 1, 2, 2).insertText("X 😀\nY\nZ")


def accessible_insert(writer) -> None:
    editor(writer).insertText(1, "spoken ")


def accessible_delete(writer) -> None:
    editor(writer).deleteText(1, 5)


def accessible_replace(writer) -> None:
    editor(writer).replaceText(1, 5, "spoken\nwords")


def accessible_value(writer) -> None:
    QAccessible.queryAccessibleInterface(writer.page).setText(QAccessible.Text.Value, "all new")


def editor(writer):
    return QAccessible.queryAccessibleInterface(writer.page).editableTextInterface()


CHANGES = {
    insert: ["one", "tXY", "Zwo", "three"],
    remove: ["oree"],
    replace: ["oX 😀", "Y", "Zree"],
    accessible_insert: ["ospoken ne", "two", "three"],
    accessible_delete: ["owo", "three"],
    accessible_replace: ["ospoken", "wordswo", "three"],
    accessible_value: ["all new"],
    lambda w: w.page.setPlainText("a\nb"): ["a", "b"],
    lambda w: w.page.setText("a\nb"): ["a", "b"],
    lambda w: w.page.clear(): [""],
    lambda w: w.page.append("four"): ["one", "two", "three", "four"],
    lambda w: w.page.insertPlainText("X\u2028Y"): ["X\u2028Yone", "two", "three"],
    lambda w: w.page.insertHtml("<b>X</b><br>Y"): ["X\u2028Yone", "two", "three"],
    lambda w: w.page.setHtml("<h1>X</h1><ul><li>Y</ul>"): ["X", "Y"],
    lambda w: w.page.setMarkdown("# X\n\nY"): ["X", "Y"],
    lambda w: w.page.document().setPlainText("X"): ["X"],
    lambda w: w.page.document().clear(): [""],
    lambda w: w.page.textCursor().deleteChar(): ["ne", "two", "three"],
    lambda w: w.page.textCursor().insertBlock(): ["", "one", "two", "three"],
}


@pytest.fixture
def script(open_page):
    writer = open_page(("scene_heading", "one"), ("character", "two"), ("dialogue", "three"))
    writer.page.strict = True
    return writer


@pytest.mark.parametrize("change", CHANGES)
def test_an_outside_change_is_an_error_in_tests(script, qtbot, change) -> None:
    with qtbot.captureExceptions() as caught:
        change(script)

    assert caught
    assert all(error is PageDrift for error, _, _ in caught)
    with pytest.raises(PageDrift):
        script.page.undo()


@pytest.mark.parametrize(("change", "after"), CHANGES.items())
def test_an_outside_change_is_kept_otherwise(script, caplog, change, after: list[str]) -> None:
    script.page.strict = False
    before = script.session.paragraphs()
    with caplog.at_level(logging.WARNING):
        change(script)
        QApplication.processEvents()

    assert script.texts == after
    script.check()
    script.check_look()
    assert len(caplog.records) == 1
    assert "one" not in caplog.text.replace("without", "")

    script.page.undo()
    assert script.session.paragraphs() == before
    assert script.session.labels()[0] is None
    script.check()
    script.check_look()


def test_a_table_loses_its_frame_and_keeps_its_words(script) -> None:
    script.page.strict = False
    script.page.insertHtml("<table border=1><tr><td>A</td><td>B</td></tr></table><img src='x'>")
    QApplication.processEvents()

    words = [text for text in script.texts if text]
    assert words[:2] == ["A", "B"]
    assert "\ufffc" not in "".join(script.texts)
    assert not script.page.document().rootFrame().childFrames()
    script.check()
    script.check_look()
    script.page.undo()
    assert script.texts == ["one", "two", "three"]


def test_typing_goes_on_right_after_an_outside_change(script) -> None:
    """The next key can arrive before the change has been dealt with."""
    script.page.strict = False
    script.place(1, 3)
    cursor_over(script, 0, 0, 0, 0).insertText("spoken ")
    script.type("X")

    assert script.texts == ["spoken one", "twoX", "three"]
    script.page.undo()
    script.page.undo()
    assert script.texts == ["one", "two", "three"]


def test_an_outside_change_behind_emoji(open_page) -> None:
    writer = open_page("😀👨‍👩‍👧 one", "🇨🇦two")
    writer.page.strict = False
    cursor_over(writer, 0, 12, 1, 5).insertText("X\nY")
    QApplication.processEvents()

    assert writer.texts == ["😀👨‍👩‍👧 oX", "Ywo"]
    writer.check()


def test_an_outside_change_that_leaves_half_a_letter(open_page) -> None:
    writer = open_page("a😀b", "two")
    writer.page.strict = False
    cursor_over(writer, 0, 1, 0, 2).removeSelectedText()
    QApplication.processEvents()

    assert writer.texts == ["ab", "two"]
    writer.check()
    writer.type("X")
    writer.page.undo()
    writer.page.undo()
    assert writer.texts == ["a😀b", "two"]


def test_half_a_letter_that_nobody_can_see_is_taken_out(open_page) -> None:
    """Such a half does not change the text as Python sees it, only every position behind it."""
    writer = open_page("a😀b")
    writer.page.strict = False
    cursor = cursor_over(writer, 0, 2, 0, 3)
    cursor.insertText("")
    cursor.removeSelectedText()
    cursor_over(writer, 0, 1, 0, 1).insertText("😀")
    QApplication.processEvents()

    assert writer.texts == ["a😀b"]
    writer.check()


def test_an_outside_change_takes_away_what_was_being_composed_over(script) -> None:
    script.page.strict = False
    script.place(0, 1, 1, 2)
    script.compose("ni")
    cursor_over(script, 0, 0, 2, 0).removeSelectedText()
    QApplication.processEvents()
    script.check()
    assert (script.texts, script.composing) == (["three"], "")
    assert script.page.extraSelections() == []
    script.compose("", "你")
    script.page.undo()
    script.page.undo()

    assert script.texts == ["one", "two", "three"]


def test_several_outside_changes_in_a_row_are_one_step(script) -> None:
    script.page.strict = False
    cursor_over(script, 2, 5, 2, 5).insertText("Z")
    cursor_over(script, 0, 0, 0, 0).insertText("A\n")
    cursor_over(script, 1, 1, 1, 2).removeSelectedText()
    QApplication.processEvents()

    assert script.texts == ["A", "oe", "two", "threeZ"]
    script.check()
    script.check_look()
    script.page.undo()
    assert script.texts == ["one", "two", "three"]


def test_an_outside_change_of_nothing_but_rubbish_is_taken_back(script) -> None:
    script.page.strict = False
    cursor_over(script, 0, 1, 0, 1).insertText("\x07")
    QApplication.processEvents()

    assert script.texts == ["one", "two", "three"]
    script.check()


def restyle(writer) -> None:
    look = QTextCharFormat()
    look.setFontWeight(QFont.Weight.Black)
    cursor_over(writer, 0, 1, 0, 2).mergeCharFormat(look)


def realign(writer) -> None:
    writer.page.setAlignment(Qt.AlignmentFlag.AlignRight)


def restructure(writer) -> None:
    cursor_over(writer, 0, 0, 2, 0).setBlockFormat(QTextBlockFormat())


def disguise(writer) -> None:
    """One paragraph gets everything another kind looks like."""
    other = writer.page.document().findBlockByNumber(2)
    cursor = cursor_over(writer, 0, 0, 0, 3)
    cursor.setBlockFormat(other.blockFormat())
    cursor.setBlockCharFormat(other.charFormat())
    cursor.setCharFormat(other.begin().fragment().charFormat())


@pytest.mark.parametrize("change", [restyle, realign, restructure, disguise])
def test_an_outside_change_of_the_look(script, qtbot, change) -> None:
    with qtbot.captureExceptions() as caught:
        change(script)
    assert [error for error, _, _ in caught][:1] == [PageDrift]

    script.page.strict = False
    script.page.move_down()
    script.page.undo()
    script.check()
    script.check_look()


def test_another_document_is_refused(script) -> None:
    with pytest.raises(TypeError):
        script.page.setDocument(QTextDocument())


def test_an_undo_of_qt_itself_does_nothing(script) -> None:
    script.type("X")
    script.page.document().undo()
    script.page.document().redo()
    script.check()

    assert not script.page.document().isUndoAvailable()


# When the core cannot be trusted


class Broken:
    """A session whose edits fail in a way of our choosing."""

    def __init__(self, session: Session, reason: str) -> None:
        self._session = session
        self.reason = reason

    def __getattr__(self, name: str):
        return getattr(self._session, name)

    def _refuse(self, *_: object) -> None:
        refusal = CoreRefusal("The script core stopped.")
        refusal.reason = self.reason
        raise refusal

    replace = split = undo = redo = move = change_kind = move_range = _refuse


def test_a_core_that_stops_leaves_the_words_readable(script, signals) -> None:
    heard = signals(script.page, "stopped")
    script.page._session = Broken(script.session, "stopped")
    script.compose("ni")
    script.type("X")

    assert heard == [()]
    assert script.page.isReadOnly()
    assert "stopped" in script.page.accessibleDescription()
    assert script.composing == ""
    script.type("more")
    script.paste("more")
    script.compose("", "more")
    script.page.undo()
    script.page.move_down()
    script.page.change_kind("note")
    assert script.texts == ["one", "two", "three"]
    script.select_all()
    script.page.copy()
    assert QApplication.clipboard().text() == "one\ntwo\nthree"
    script.press(Qt.Key.Key_Home, Qt.KeyboardModifier.ControlModifier)
    script.press(Qt.Key.Key_Right, Qt.KeyboardModifier.ShiftModifier)
    assert script.page.textCursor().selectedText() == "o"


def test_a_core_that_stops_at_an_outside_change(script) -> None:
    script.page.strict = False
    script.page._session = Broken(script.session, "stopped")
    cursor_over(script, 0, 1, 2, 0).insertText("X\nY\nZ\nZ")
    QApplication.processEvents()

    assert script.page.isReadOnly()
    script.check()
    script.check_look()


def test_a_core_that_had_stopped_before(script, signals) -> None:
    heard = signals(script.page, "stopped")
    script.page.set_session(Broken(script.session, "stopped"))

    assert heard == [()]
    assert script.page.isReadOnly()
    assert script.page.toPlainText() == "one\ntwo\nthree"
    assert "stopped" in script.page.accessibleDescription()

    script.page.set_session(script.session)
    assert not script.page.isReadOnly()
    assert "stopped" not in script.page.accessibleDescription()


def test_a_refusal_that_should_never_happen(script, caplog) -> None:
    session = script.session
    script.page._session = Broken(session, "out_of_range")
    with pytest.raises(PageDrift):
        script.page.undo()

    script.page.strict = False
    script.place(1, 2)
    script.page.undo()
    assert caplog.records
    script.check()
    script.check_look()
    assert script.selection == (1, 2, 1, 2)
    script.page._session = session
    script.type("X")
    assert script.texts == ["one", "twXo", "three"]


def test_an_answer_that_cannot_be_drawn(script, monkeypatch) -> None:
    def fail(*_: object) -> None:
        raise RuntimeError("a test asked for this")

    script.page.strict = False
    with monkeypatch.context() as patch:
        patch.setattr(module.Drawing, "follow", fail)
        script.type("X")
        script.page.undo()
        script.page.redo()
    script.type("Y")

    assert script.texts == ["XYone", "two", "three"]
    script.check_look()
