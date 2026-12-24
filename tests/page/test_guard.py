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
from PySide6.QtTest import QTest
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


def swap_break(writer) -> None:
    """Takes a paragraph break and the words behind it, and puts a break back."""
    cursor_over(writer, 0, 3, 1, 2).insertText("\n")


CHANGES[swap_break] = ["one", "o", "three"]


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


def test_every_small_change_of_the_text_is_noticed(open_page) -> None:
    """Every range of a small script, and what can take its place. Qt says where a change was, and
    the paragraph that starts right behind it may have changed too."""
    writer = open_page("ab", "", "cd", "e")
    page = writer.page
    page.strict = False
    last = page.document().characterCount() - 1
    for start in range(last + 1):
        for end in range(start, last + 1):
            for text in ("", "\n", "x", "x\n", "\nx", "\n\n", "a", "cd\n", "b\n\nc"):
                cursor = QTextCursor(page.document())
                cursor.setPosition(start)
                cursor.setPosition(end, KEEP)
                cursor.insertText(text)
                shown = page.toPlainText().split("\n")
                assert (shown == writer.texts) or page._outside, (start, end, text)
                QApplication.processEvents()
                writer.check()
                # Over whole lines the core keeps the last break, as when someone types over them.
                assert "".join(writer.texts) == "".join(shown), (start, end, text)
                while writer.session.labels()[0]:
                    page.undo()


@pytest.mark.parametrize("rows", [(8, 0, 4), (0, 8), (4, 8, 0), (4, 0)])
def test_look_changes_far_apart_are_all_put_right(open_page, rows: tuple[int, ...]) -> None:
    writer = open_page(*(f"line {n}" for n in range(9)))
    writer.page.strict = False
    bold = QTextCharFormat()
    bold.setFontWeight(QFont.Weight.Black)
    for row in rows:
        cursor_over(writer, row, 0, row, 2).mergeCharFormat(bold)
    QApplication.processEvents()

    writer.check()
    writer.check_look()


def test_an_outside_change_is_a_step_of_its_own(open_page) -> None:
    writer = open_page("")
    writer.page.strict = False
    writer.type("ab")
    writer.page.textCursor().insertText("XY")
    QApplication.processEvents()
    writer.type("cd")
    assert writer.texts == ["abXYcd"]

    for left in ("abXY", "ab", ""):
        writer.page.undo()
        assert writer.texts == [left]


def test_the_window_hears_of_an_outside_change(script, signals) -> None:
    heard = signals(script.page, "changed")
    script.page.strict = False
    insert(script)
    QApplication.processEvents()

    assert heard == [()]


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


def replace_all(page, how: str) -> None:
    reader = QAccessible.queryAccessibleInterface(page)
    count = reader.textInterface().characterCount()
    match how:
        case "value":
            reader.setText(QAccessible.Text.Value, "all new")
        case "replace":
            reader.editableTextInterface().replaceText(0, count, "all new")
        case "delete":
            reader.editableTextInterface().deleteText(0, count)
        case "clear":
            page.document().clear()
        case "break":
            cursor = page.textCursor()
            cursor.setPosition(cursor.block().position())
            cursor.insertText("X\nY\n")
        case "table":
            page.insertHtml("<table><tr><td>A</td></tr></table>")


@pytest.mark.parametrize("over", [False, True])
@pytest.mark.parametrize("how", ["value", "replace", "delete", "clear", "break", "table"])
def test_an_outside_change_during_a_composition_far_down(open_page, how: str, over: bool) -> None:
    """Qt forgets the paragraph with the unfinished text, and using it after that crashes."""
    writer = open_page(*(f"line {n}" for n in range(4_200)))
    writer.page.strict = False
    before = writer.session.paragraphs()
    writer.place(2_000, 1, *((2_001, 3) if over else (None,)))
    writer.compose("ni")
    replace_all(writer.page, how)
    QApplication.processEvents()
    writer.check()

    assert writer.composing == ""
    assert writer.page.extraSelections() == []
    writer.type("Z")
    writer.page.undo()
    writer.page.undo()
    assert writer.session.paragraphs() == before
    writer.check()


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

    # The core never got the words, so the page is the only place that has them.
    assert script.page.isReadOnly()
    assert script.page.toPlainText() == "oX\nY\nZ\nZthree"
    script.page.selectAll()
    script.page.copy()
    assert QApplication.clipboard().text() == "oX\nY\nZ\nZthree"
    assert QApplication.clipboard().mimeData().formats() == ["text/plain"]
    for key in (Qt.Key.Key_End, Qt.Key.Key_Delete, Qt.Key.Key_Up):
        QTest.keyClick(script.page, key)
    font = script.page.font()
    font.setPixelSize(24)
    script.page.setFont(font)
    assert script.page.toPlainText() == "oX\nY\nZ\nZthree"

    script.page.set_session(script.session)
    script.check()
    script.check_look()
    assert not script.page.isReadOnly()


# When another script is shown


@pytest.fixture
def other(open_page):
    return open_page(("note", "other script"))


def test_a_composition_is_finished_in_the_script_that_is_left(script, other, input_method) -> None:
    old = script.session
    script.place(2, 1, 0, 1)
    input_method.compose(script, "ni")
    script.page.set_session(other.session)

    assert [text for _, _, text in old.paragraphs()] == ["onihree"]
    assert script.page.toPlainText() == "other script"
    assert script.page.extraSelections() == []


def test_a_composition_that_cannot_be_finished_ends_with_its_script(
    script, other, input_method
) -> None:
    old = script.session
    script.place(2, 1, 0, 1)
    input_method.finishes = False
    input_method.compose(script, "ni")
    script.page.set_session(other.session)

    # It has to be told, or the next key would go on with it in the new script.
    assert input_method.unfinished == ""
    assert [text for _, _, text in old.paragraphs()] == ["one", "two", "three"]
    assert script.page.toPlainText() == "other script"
    assert script.page.extraSelections() == []


def test_an_outside_change_is_kept_in_the_script_that_is_left(script, other) -> None:
    old = script.session
    script.page.strict = False
    insert(script)
    script.page.set_session(other.session)
    QApplication.processEvents()

    assert [text for _, _, text in old.paragraphs()] == ["one", "tXY", "Zwo", "three"]
    assert other.texts == ["other script"]
    assert script.page.ids == other.ids


@pytest.mark.parametrize("over", [False, True])
def test_what_is_pending_is_dropped_if_the_core_has_stopped(
    script, other, signals, input_method, over: bool
) -> None:
    heard = signals(script.page, "stopped")
    script.page.strict = False
    script.place(0, 1, *((1, 1) if over else (None,)))
    input_method.compose(script, "ni")
    insert(script)
    script.page._session = Broken(script.session, "stopped")
    script.page.set_session(other.session)
    QApplication.processEvents()

    assert heard == []
    assert input_method.unfinished == ""
    assert script.page.toPlainText() == "other script"
    assert script.page.extraSelections() == []
    assert not script.page.isReadOnly()
    QTest.keyClick(script.page, "X")
    assert other.texts == ["Xother script"]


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
