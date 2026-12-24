# SPDX-License-Identifier: GPL-3.0-or-later
"""Every way a writer can change the text. `Writer` compares the page with the core after each."""

import pytest
from PySide6.QtCore import QEvent, QMimeData, QPoint, QPointF, Qt
from PySide6.QtGui import (
    QAccessible,
    QAction,
    QDragEnterEvent,
    QInputMethodEvent,
    QKeyEvent,
    QKeySequence,
    QTextBlock,
    QTextCharFormat,
    QTextCursor,
)
from PySide6.QtWidgets import QApplication

from ecrit._core import Session

Key = Qt.Key
Mod = Qt.KeyboardModifier
Drop = Qt.DropAction
Standard = QKeySequence.StandardKey
Attribute = QInputMethodEvent.Attribute
Type = QInputMethodEvent.AttributeType

pytestmark = pytest.mark.qt_log_level_fail("WARNING")

FAMILY = "👨‍👩‍👧"
FLAG = "🇨🇦"
ACCENT = "e\u0301\u0323"
WAVE = "👋🏽"


# Keys


def test_typing_and_enter(open_page) -> None:
    writer = open_page("")
    writer.type("Hi there\nYou 😀 é")

    assert writer.texts == ["Hi there", "You 😀 é"]


@pytest.mark.parametrize(
    ("held", "text", "typed"),
    [
        (Mod.NoModifier, "a", True),
        (Mod.ShiftModifier, "A", True),
        (Mod.GroupSwitchModifier, "€", True),  # AltGr on Linux
        (Mod.ControlModifier | Mod.AltModifier, "€", True),  # AltGr on Windows
        (Mod.AltModifier, "å", True),  # Option on a Mac
        (Mod.KeypadModifier, "7", True),
        (Mod.ControlModifier | Mod.ShiftModifier, "\u200f", True),  # a mark for Hebrew and Arabic
        (Mod.ControlModifier, "b", False),
        (Mod.ControlModifier | Mod.ShiftModifier, "b", False),
        (Mod.NoModifier, "\x1b", False),
        (Mod.NoModifier, "\x7f", False),
        (Mod.NoModifier, "", False),
    ],
)
def test_which_key_presses_are_text(open_page, held: Mod, text: str, typed: bool) -> None:
    writer = open_page("")

    assert writer.press(Key(0), held, text) == typed
    assert writer.texts == [text if typed else ""]


def test_a_held_key_repeats(open_page) -> None:
    writer = open_page("")
    for _ in range(3):
        event = QKeyEvent(QEvent.Type.KeyPress, Key.Key_A, Mod.NoModifier, "a", True, 1)
        QApplication.sendEvent(writer.page, event)

    assert writer.texts == ["aaa"]


@pytest.mark.parametrize("key", [Key.Key_Return, Key.Key_Enter])
def test_enter_keeps_the_kind(open_page, key: Key) -> None:
    writer = open_page(("dialogue", "onetwo"))
    writer.place(0, 3)
    writer.press(key, text="\r")

    assert writer.paras == [("dialogue", "one"), ("dialogue", "two")]
    assert writer.selection == (1, 0, 1, 0)


def test_enter_over_a_selection_is_one_step(open_page) -> None:
    writer = open_page("one", "two", "three")
    writer.place(0, 1, 2, 2)
    writer.type("\n")
    assert writer.texts == ["o", "ree"]

    writer.page.undo()
    assert writer.texts == ["one", "two", "three"]
    assert writer.selection == (0, 1, 2, 2)


def test_shift_enter_starts_a_line_in_the_same_paragraph(open_page) -> None:
    writer = open_page("onetwo")
    writer.place(0, 3)
    writer.press(Key.Key_Return, Mod.ShiftModifier, "\r")

    assert writer.texts == ["one\u2028two"]
    assert writer.selection == (0, 4, 0, 4)


@pytest.mark.parametrize("key", [Key.Key_Tab, Key.Key_Backtab])
def test_tab_changes_nothing_and_says_so(open_page, signals, key: Key) -> None:
    writer = open_page("one")
    heard = signals(writer.page, "tab_pressed")

    assert writer.press(key, text="\t")
    assert writer.texts == ["one"]
    assert writer.page.hasFocus()
    assert heard == [()]


def test_other_keys_are_left_to_the_window(open_page) -> None:
    writer = open_page("one")

    for key in (Key.Key_F6, Key.Key_Escape, Key.Key_Direction_R, Key.Key_Direction_L):
        assert not writer.press(key)
    writer.check_look()


def test_escape_gives_up_what_is_being_composed_and_does_nothing_more(
    open_page, input_method
) -> None:
    writer = open_page("one")
    writer.place(0, 3)
    input_method.compose(writer, "ni")

    assert writer.press(Key.Key_Escape)
    assert writer.composing == ""
    assert input_method.unfinished == ""
    assert writer.texts == ["one"]
    assert writer.session.labels() == (None, None)
    assert not writer.press(Key.Key_Escape)  # Now it is for the window.


def test_escape_gives_back_what_a_composition_was_to_replace(open_page, input_method) -> None:
    writer = open_page("one two")
    writer.place(0, 0, 0, 3)
    input_method.compose(writer, "ni")

    assert writer.press(Key.Key_Escape)
    assert writer.texts == ["one two"]
    assert writer.selection == (0, 0, 0, 3)
    assert writer.page.extraSelections() == []


# Erasing


def blocks_of(writer) -> list[QTextBlock]:
    document = writer.page.document()
    return [document.findBlockByNumber(row) for row in range(document.blockCount())]


def units(text: str) -> int:
    return len(text.encode("utf-16-le")) // 2


@pytest.mark.parametrize("before", ["a", "😀", FAMILY, FLAG])
@pytest.mark.parametrize("letter", [FAMILY, FLAG, ACCENT, WAVE, "😀", "é", "한", "\u2028"])
def test_what_looks_like_one_letter_is_one_letter(open_page, before: str, letter: str) -> None:
    writer = open_page(f"{before}{letter}b")
    front = units(before)
    behind = front + units(letter)

    writer.place(0, front)
    writer.press(Key.Key_Right)
    assert writer.selection == (0, behind, 0, behind)
    writer.press(Key.Key_Left)
    assert writer.selection == (0, front, 0, front)
    writer.press(Key.Key_Right, Mod.ShiftModifier)
    assert writer.selection == (0, front, 0, behind)
    writer.press(Key.Key_Left, Mod.ShiftModifier)
    assert writer.selection == (0, front, 0, front)

    writer.press(Key.Key_Delete)
    assert writer.texts == [f"{before}b"]
    writer.page.undo()
    writer.place(0, behind)
    writer.press(Key.Key_Backspace)
    assert writer.texts == [f"{before}b"]
    writer.page.undo()
    assert writer.texts == [f"{before}{letter}b"]
    assert writer.selection == (0, behind, 0, behind)


@pytest.mark.parametrize("key", [Key.Key_Backspace, Key.Key_Delete])
def test_the_cursor_does_not_stay_inside_a_flag_that_erasing_made(open_page, key: Key) -> None:
    writer = open_page("a\U0001f1e8X\U0001f1e6b")
    writer.place(0, 4 if key == Key.Key_Backspace else 3)
    writer.press(key)
    assert writer.texts == ["a🇨🇦b"]
    assert writer.selection[3] in (1, 5)
    writer.type("Z")

    assert writer.texts[0] in ("aZ🇨🇦b", "a🇨🇦Zb")


def test_only_one_of_two_flags_goes(open_page) -> None:
    writer = open_page("🇨🇦🇫🇷")
    writer.place(0, 8)
    writer.press(Key.Key_Backspace)

    assert writer.texts == ["🇨🇦"]


@pytest.mark.parametrize("held", [Mod.NoModifier, Mod.ShiftModifier])
def test_backspace_joins_paragraphs(open_page, held: Mod) -> None:
    writer = open_page(("scene_heading", "one"), ("dialogue", "two"))
    first = writer.ids[0]
    writer.place(1, 0)
    writer.press(Key.Key_Backspace, held)

    assert (writer.paras, writer.ids) == ([("scene_heading", "onetwo")], [first])
    assert writer.selection == (0, 3, 0, 3)


def test_delete_joins_paragraphs(open_page) -> None:
    writer = open_page("one", "two")
    writer.place(0, 3)
    writer.press(Key.Key_Delete)

    assert writer.texts == ["onetwo"]


def test_erasing_at_either_end_of_the_script_does_nothing(open_page) -> None:
    writer = open_page("one")
    writer.place(0, 0)
    writer.press(Key.Key_Backspace)
    writer.place(0, 3)
    writer.press(Key.Key_Delete)

    assert writer.texts == ["one"]
    assert writer.session.labels() == (None, None)


class Pressed(QKeyEvent):
    """A press of the keys for a command, on a system that has keys for it."""

    def __init__(self, command: Standard) -> None:
        super().__init__(QEvent.Type.KeyPress, Key.Key_F24, Mod.ControlModifier)
        self.command = command

    def matches(self, keys: Standard) -> bool:
        return keys == self.command


@pytest.mark.parametrize(
    ("command", "at", "left"),
    [
        (Standard.Delete, 4, "one wo three"),
        (Standard.Backspace, 4, "onetwo three"),
        (Standard.DeleteEndOfWord, 4, "one three"),
        (Standard.DeleteStartOfWord, 7, "one  three"),
        (Standard.DeleteEndOfLine, 4, "one "),
        (Standard.DeleteEndOfLine, 13, "one two threefour"),
        (Standard.DeleteCompleteLine, 4, ""),
    ],
)
def test_erasers(open_page, command: Standard, at: int, left: str) -> None:
    writer = open_page("one two three", "four")
    writer.place(0, at)
    event = Pressed(command)
    writer.page.keyPressEvent(event)
    writer.check()

    assert writer.texts[0] == left
    assert event.isAccepted()
    writer.page.undo()
    assert writer.texts == ["one two three", "four"]
    assert writer.selection == (0, at, 0, at)


@pytest.mark.parametrize("keys", [Standard.DeleteEndOfWord, Standard.DeleteStartOfWord])
def test_word_erasers_with_the_keys_of_this_system(open_page, keys: Standard) -> None:
    writer = open_page("one two", "three")
    writer.place(0, 0 if keys == Standard.DeleteEndOfWord else 7)
    writer.standard(keys)

    assert writer.texts[0] == ("two" if keys == Standard.DeleteEndOfWord else "one ")


@pytest.mark.parametrize("key", [Key.Key_Delete, Key.Key_Backspace])
def test_a_selection_is_erased_whichever_way_it_was_made(open_page, key: Key) -> None:
    for ends in ((0, 1, 1, 2), (1, 2, 0, 1)):
        writer = open_page("one", "two")
        writer.place(*ends)
        writer.press(key)
        assert writer.texts == ["oo"]
        writer.page.undo()
        assert writer.selection == ends


# Undo


def test_undo_and_redo_keys(open_page) -> None:
    writer = open_page("")
    writer.type("one")
    writer.standard(Standard.Undo)
    assert writer.texts == [""]
    writer.standard(Standard.Redo)
    assert writer.texts == ["one"]
    writer.standard(Standard.Redo)
    assert writer.texts == ["one"]


class Unlisted(QKeyEvent):
    """A press of keys that Qt lists for no command, as Ctrl+Y on GNOME."""

    def matches(self, keys: Standard) -> bool:
        return False


@pytest.mark.parametrize(
    ("key", "held"),
    [(Key.Key_Y, Mod.ControlModifier), (Key.Key_Z, Mod.ControlModifier | Mod.ShiftModifier)],
)
def test_both_usual_keys_redo_on_every_system(open_page, key: Key, held: Mod) -> None:
    writer = open_page("")
    writer.type("one")
    writer.standard(Standard.Undo)
    event = Unlisted(QEvent.Type.KeyPress, key, held)
    writer.page.keyPressEvent(event)
    writer.check()

    assert writer.texts == ["one"]
    assert event.isAccepted()


def test_the_cursor_following_the_typing_does_not_end_the_step(open_page) -> None:
    writer = open_page("one ")
    writer.place(0, 4)
    writer.type("two threx")
    writer.press(Key.Key_Backspace)
    writer.type("e")
    writer.compose("fo")
    writer.compose("", " four")
    writer.page.undo()

    assert writer.texts == ["one "]


@pytest.mark.parametrize("key", [Key.Key_Left, Key.Key_Right, Key.Key_Home, Key.Key_End])
def test_moving_away_and_back_ends_the_step(open_page, key: Key) -> None:
    writer = open_page("")
    writer.type("one")
    writer.press(Key.Key_Left)
    writer.press(key)
    writer.place(0, 3)
    writer.type("two")
    writer.page.undo()

    assert writer.texts == ["one"]


def test_selecting_and_letting_go_ends_the_step(open_page) -> None:
    writer = open_page("")
    writer.type("one")
    writer.press(Key.Key_Left, Mod.ShiftModifier)
    writer.press(Key.Key_Right, Mod.ShiftModifier)
    writer.type("two")
    writer.page.undo()

    assert writer.texts == ["one"]


def test_clicking_elsewhere_ends_the_step(open_page, mouse) -> None:
    writer = open_page("")
    writer.type("one")
    mouse(writer).click(writer.point(0, 1))
    assert writer.selection == (0, 1, 0, 1)
    mouse(writer).click(writer.point(0, 3) + QPoint(20, 0))
    writer.type("two")
    writer.page.undo()

    assert writer.texts == ["one"]


# The clipboard


def test_cut_copy_and_paste(open_page) -> None:
    writer = open_page("one", "two", "three")
    writer.place(0, 1, 1, 2)
    writer.standard(Standard.Copy)
    assert QApplication.clipboard().text() == "ne\ntw"
    writer.standard(Standard.Cut)
    assert writer.texts == ["oo", "three"]
    writer.place(1, 5)
    writer.standard(Standard.Paste)
    assert writer.texts == ["oo", "three", "ne", "tw"]
    assert writer.session.labels()[0] == "Paste"
    writer.page.undo()
    writer.page.undo()
    assert writer.texts == ["one", "two", "three"]
    assert writer.selection == (0, 1, 1, 2)


def test_cut_with_nothing_selected_leaves_the_clipboard_alone(open_page) -> None:
    writer = open_page("one")
    QApplication.clipboard().setText("kept")
    writer.standard(Standard.Cut)

    assert QApplication.clipboard().text() == "kept"
    assert writer.texts == ["one"]


def test_paste_over_a_selection(open_page) -> None:
    writer = open_page("one", "two")
    writer.place(1, 1, 0, 1)
    writer.paste("A\nB\nC")

    assert writer.texts == ["oA", "B", "Cwo"]


@pytest.mark.parametrize("text", ["\0", "\ufeff", "\ufffc", "\x07\x1b", ""])
def test_pasting_only_rubbish_erases_nothing(open_page, text: str) -> None:
    writer = open_page("one")
    writer.select_all()
    writer.paste(text)

    assert writer.texts == ["one"]
    assert writer.session.labels() == (None, None)


def test_half_a_letter_does_not_block_a_paste(open_page) -> None:
    writer = open_page("")
    mime = QMimeData()
    # PySide drops half a letter on the way in, so the page is asked directly as well.
    mime.setText("one \ud83d two")
    writer.page.insertFromMimeData(mime)
    writer.check()
    place = (writer.ids[0], 0)
    assert writer.page._insert(place, place, "a\ude00b", "paste")
    writer.check()

    assert writer.texts == ["abone  two"]


def test_a_paste_with_only_html(open_page) -> None:
    writer = open_page("")
    writer.paste(html="<h1>One</h1><p>Two <b>three</b><br>four</p>")

    assert writer.texts == ["One", "Two three", "four"]
    writer.check_look()


def middle_click(writer, row: int, at: int, mime: QMimeData | str) -> None:
    """Pastes with the middle button, in the order of Qt's calls. The offscreen system has no
    clipboard for it, so no real mouse events are sent. When the button is let go, Qt's text control
    moves its cursor to the mouse, calls `insertFromMimeData` at once, and only then says that the
    cursor moved, if it is not where it was. Here the signals are held back to do the same."""
    if isinstance(mime, str):
        text, mime = mime, QMimeData()
        mime.setText(text)
    page = writer.page
    cursor = page.textCursor()
    before = cursor.position()
    cursor.setPosition(page.document().findBlockByNumber(row).position() + at)
    page.blockSignals(True)
    page.setTextCursor(cursor)
    page.blockSignals(False)
    page.insertFromMimeData(mime)
    if page.textCursor().position() != before:
        page.cursorPositionChanged.emit()
    writer.check()


@pytest.mark.parametrize(
    "ends",
    [
        (1, 1),  # no selection
        (1, 1, 1, 3),  # a selection behind the place
        (2, 0, 2, 3),
        (0, 0, 0, 2),  # a selection in front of it
        (0, 2, 0, 0),
        (0, 0, 2, 3),  # a selection around it
    ],
)
def test_the_middle_button_pastes_where_the_mouse_is(open_page, ends: tuple[int, ...]) -> None:
    writer = open_page("one", "two", "six")
    writer.place(*ends)
    middle_click(writer, 1, 2, "X")

    assert writer.texts == ["one", "twXo", "six"]
    assert writer.selection == (1, 3, 1, 3)
    writer.page.undo()
    assert writer.texts == ["one", "two", "six"]
    assert writer.selection == (1, 2, 1, 2)


def test_the_middle_button_at_the_end_of_a_selection(open_page) -> None:
    # The cursor does not move here, so Qt says nothing at all.
    writer = open_page("one")
    writer.place(0, 0, 0, 2)
    middle_click(writer, 0, 2, "X")

    assert writer.texts == ["onXe"]


def test_a_paste_with_the_middle_button_is_its_own_undo_step(open_page) -> None:
    writer = open_page("")
    writer.type("one two")
    middle_click(writer, 0, 3, "X")
    writer.type("Y")
    assert writer.texts == ["oneXY two"]
    writer.page.undo()
    writer.page.undo()

    assert writer.texts == ["one two"]


def test_the_middle_button_pastes_several_lines(open_page) -> None:
    writer = open_page("one", "two")
    writer.place(0, 1)
    middle_click(writer, 1, 1, "X\r\nY")

    assert writer.texts == ["one", "tX", "Ywo"]
    assert writer.selection == (2, 1, 2, 1)
    writer.page.undo()
    assert writer.texts == ["one", "two"]


def test_the_middle_button_pastes_copied_paragraphs(open_page) -> None:
    writer = open_page(("character", "Mara"), ("dialogue", "No."), ("action", "end"))
    writer.place(0, 0, 1, 3)
    writer.standard(Standard.Copy)
    mime = QApplication.clipboard().mimeData()
    writer.place(0, 0, 0, 2)
    middle_click(writer, 2, 3, mime)

    assert writer.paras[2:] == [("action", "end"), ("character", "Mara"), ("dialogue", "No.")]
    assert writer.paras[:2] == [("character", "Mara"), ("dialogue", "No.")]
    writer.page.undo()
    assert writer.texts == ["Mara", "No.", "end"]


def test_the_middle_button_does_not_paste_inside_a_letter(open_page) -> None:
    writer = open_page(f"a{FLAG}b", "two")
    writer.place(1, 1)
    middle_click(writer, 0, 3, "X")

    assert writer.texts[0] in (f"aX{FLAG}b", f"a{FLAG}Xb")


def test_files_are_not_text(open_page) -> None:
    writer = open_page("one")
    mime = QMimeData()
    mime.setData("text/uri-list", b"file:///home/someone/secret.txt")

    assert writer.drop(0, 1, mime) == Drop.IgnoreAction
    assert writer.texts == ["one"]


# The menu


def entry(writer, name: str) -> QAction:
    [action] = [
        action
        for action in writer.page.createStandardContextMenu().actions()
        if action.text() == name
    ]
    return action


def test_the_menu_goes_through_the_core(open_page) -> None:
    writer = open_page("one two")
    writer.place(0, 0, 0, 4)
    entry(writer, "Cut").trigger()
    writer.check()
    assert writer.texts == ["two"]
    entry(writer, "Paste").trigger()
    writer.check()
    assert writer.texts == ["one two"]
    entry(writer, "Undo Paste").trigger()
    writer.check()
    entry(writer, "Redo Paste").trigger()
    writer.check()
    entry(writer, "Select All").trigger()
    entry(writer, "Copy").trigger()
    assert QApplication.clipboard().text() == "one two"
    entry(writer, "Delete").trigger()
    writer.check()
    assert writer.texts == [""]
    assert writer.session.labels()[0] == "Delete"


def test_the_menu_has_nothing_that_acts_on_the_text_by_itself(open_page) -> None:
    menu = open_page("one").page.createStandardContextMenu()
    names = [action.text() for action in menu.actions() if not action.isSeparator()]

    assert names == ["Undo", "Redo", "Cut", "Copy", "Paste", "Delete", "Select All"]
    assert not any(action.menu() for action in menu.actions())
    enabled = [action.text() for action in menu.actions() if action.isEnabled()]
    assert not {"Undo", "Redo", "Cut", "Copy", "Delete"} & set(enabled)


# Dragging


def test_dragging_moves_and_keeps_identity(open_page) -> None:
    writer = open_page("one", ("dialogue", "two"), "three")
    [first, second, third] = writer.ids
    writer.place(1, 0, 1, 3)
    writer.drag_to(0, 0)

    assert writer.paras == [("dialogue", "two"), ("action", "one"), ("action", "three")]
    assert writer.ids == [second, first, third]
    assert writer.session.labels()[0] == "Drop"
    writer.page.undo()
    assert writer.ids == [first, second, third]
    assert writer.selection == (1, 0, 1, 3)
    writer.check_look()


def test_dragging_with_ctrl_copies_even_line_breaks(open_page) -> None:
    writer = open_page("a\u2028b", "two")
    writer.place(0, 0, 0, 3)
    writer.drag_to(1, 1, Drop.CopyAction)

    assert writer.texts == ["a\u2028b", "ta\u2028bwo"]


def test_text_dragged_in_from_another_program(open_page) -> None:
    writer = open_page("one", "two")
    writer.place(0, 0, 0, 2)

    assert writer.drop(1, 1, "X\r\nY", Drop.MoveAction) == Drop.MoveAction
    assert writer.texts == ["one", "tX", "Ywo"]
    writer.page.undo()
    assert writer.texts == ["one", "two"]
    assert writer.selection == (0, 0, 0, 2)


def test_a_drop_that_leaves_nothing_is_not_taken(open_page) -> None:
    """Otherwise the other program would erase words that never arrived."""
    writer = open_page("one")

    assert writer.drop(0, 1, "\0", Drop.MoveAction) == Drop.IgnoreAction
    assert writer.texts == ["one"]


def test_text_dragged_out_to_another_program_goes_through_the_core(open_page) -> None:
    writer = open_page("one two", "three")
    writer.place(0, 4, 1, 2)
    given = []

    def other_program(drag):
        given.append(drag.mimeData().text())
        return Drop.MoveAction

    writer.drag(other_program)
    assert given == ["two\nth"]
    assert writer.texts == ["one ree"]
    writer.page.undo()
    assert writer.texts == ["one two", "three"]


@pytest.mark.parametrize("ends", [Drop.CopyAction, Drop.IgnoreAction])
def test_text_only_copied_out_or_not_taken_stays(open_page, ends: Drop) -> None:
    writer = open_page("one two")
    writer.place(0, 0, 0, 3)
    writer.drag(lambda drag: ends)

    assert writer.texts == ["one two"]
    assert writer.session.labels() == (None, None)


def test_text_that_changed_while_it_was_dragged_out_stays(open_page) -> None:
    writer = open_page("one two")
    writer.place(0, 0, 0, 3)

    def other_program(drag):
        writer.page.change_kind("dialogue")
        return Drop.MoveAction

    writer.drag(other_program)
    assert writer.texts == ["one two"]


def speak(writer) -> None:
    """An accessibility tool writes in the paragraph that is being dragged from."""
    QAccessible.queryAccessibleInterface(writer.page).editableTextInterface().insertText(
        0, "SPOKEN "
    )
    QApplication.processEvents()


@pytest.mark.parametrize("action", [Drop.MoveAction, Drop.CopyAction])
@pytest.mark.parametrize("change", ["words", "session"])
def test_a_drop_is_refused_if_the_script_changed_on_the_way(
    open_page, change: str, action: Drop
) -> None:
    writer = open_page("one two three", "target")
    writer.page.strict = False
    paras = [(para, kind, text.upper()) for para, kind, text in writer.session.paragraphs()]
    writer.place(0, 4, 0, 7)

    def carry(drag) -> Drop:
        if change == "words":
            speak(writer)
        else:
            writer.session = Session(paras)
            writer.page.set_session(writer.session)
        before = writer.session.paragraphs()
        assert writer.drop(1, 3, drag.mimeData(), action) == Drop.IgnoreAction
        assert writer.session.paragraphs() == before
        return action

    writer.drag(carry)
    assert writer.texts[1].lower() == "target"
    assert len(writer.texts[0]) == (20 if change == "words" else 13)


def test_another_script_shown_during_a_drag_out_loses_nothing(open_page) -> None:
    writer = open_page("one two three")
    paras = [(para, kind, text.upper()) for para, kind, text in writer.session.paragraphs()]
    writer.place(0, 4, 0, 7)

    def other_program(drag) -> Drop:
        writer.session = Session(paras)
        writer.page.set_session(writer.session)
        return Drop.MoveAction

    writer.drag(other_program)
    assert writer.texts == ["ONE TWO THREE"]


def test_a_mouse_button_let_go_unseen_does_not_start_a_drag(open_page, mouse) -> None:
    writer = open_page("one two")
    writer.place(0, 0, 0, 7)
    writer.page.carry = lambda drag: pytest.fail("a drag started")
    start = writer.grip()
    hand = mouse(writer)
    hand.press(start)
    hand.move(start + QPoint(2, 0), held=Qt.MouseButton.NoButton)
    hand.move(start + QPoint(40, 0))

    assert writer.texts == ["one two"]


def test_a_click_on_the_selection_puts_the_cursor_there(open_page, mouse) -> None:
    writer = open_page("one two")
    writer.place(0, 0, 0, 7)
    mouse(writer).click(writer.point(0, 3))

    assert writer.selection == (0, 3, 0, 3)
    assert writer.session.labels() == (None, None)


def test_double_and_triple_click_still_select(open_page, mouse) -> None:
    writer = open_page("one two", "three")
    at = writer.point(0, 5)
    mouse(writer).double_click(at)
    assert writer.page.textCursor().selectedText() == "two"
    mouse(writer).click(at)
    assert writer.page.textCursor().selectedText().rstrip("\u2029") == "one two"


# Input methods


def test_unfinished_text_is_shown_and_never_sent(open_page) -> None:
    writer = open_page("one")
    writer.place(0, 3)
    version = writer.session.version
    for letters in ("n", "ni", "ni h"):
        writer.compose(letters)
        assert writer.composing == letters
        assert writer.session.version == version
    writer.compose("", "你好")

    assert writer.composing == ""
    assert writer.texts == ["one你好"]
    assert writer.selection == (0, 5, 0, 5)


def test_finishing_one_word_and_starting_the_next_in_one_event(open_page) -> None:
    writer = open_page("")
    writer.compose("ni")
    writer.compose("hao", "你")

    assert (writer.texts, writer.composing) == (["你"], "hao")
    writer.compose("", "好")
    assert (writer.texts, writer.composing) == (["你好"], "")


def test_finished_text_with_a_line_ending(open_page) -> None:
    writer = open_page("one")
    writer.place(0, 3)
    writer.compose("tw")
    writer.compose("x", "two\n")

    assert (writer.texts, writer.composing) == (["onetwo", ""], "x")


@pytest.mark.parametrize("ends", [(0, 1, 1, 2), (1, 2, 0, 1)])
def test_unfinished_text_is_shown_behind_the_selection(open_page, ends: tuple[int, ...]) -> None:
    """In front of it, the marking would cover the unfinished text instead of the last letters."""
    writer = open_page("one", "two")
    writer.place(*ends)
    writer.compose("ni")
    [first, second] = blocks_of(writer)

    assert first.layout().preeditAreaText() == ""
    assert (second.layout().preeditAreaText(), second.layout().preeditAreaPosition()) == ("ni", 2)
    [marking] = writer.page.extraSelections()
    assert marking.cursor.selectedText() == "ne\u2029tw"


def test_composing_over_a_selection(open_page) -> None:
    writer = open_page("one", "two")
    writer.place(1, 2, 0, 1)
    writer.compose("n")
    writer.compose("ni")
    assert writer.texts == ["one", "two"]
    assert len(writer.page.extraSelections()) == 1
    writer.compose("", "你")
    assert writer.texts == ["o你o"]
    assert writer.page.extraSelections() == []
    writer.page.undo()
    assert writer.texts == ["one", "two"]
    assert writer.selection == (1, 2, 0, 1)


def test_giving_up_brings_back_the_selection(open_page) -> None:
    writer = open_page("one", "two")
    writer.place(1, 2, 0, 1)
    writer.compose("ni")
    writer.compose("")

    assert writer.texts == ["one", "two"]
    assert writer.selection == (1, 2, 0, 1)
    assert writer.page.extraSelections() == []
    assert writer.session.labels() == (None, None)


@pytest.mark.parametrize(
    ("before", "commit", "start", "length", "after", "cursor"),
    [
        ("teh", "the", -3, 3, "the", 3),
        ("a teh cat", "the", -7, 3, "a the cat", 9),
        ("a teh cat", "", -4, 4, "a teh", 5),
        ("a😀b", "X", -2, 1, "aXb", 3),  # ends in an emoji and begins inside it
        ("a😀bc", "X", -4, 1, "aXbc", 4),  # begins with an emoji and ends inside it
        ("abc", "X", -99, 99, "X", 1),
    ],
)
def test_replacing_text_near_the_cursor(
    open_page, before: str, commit: str, start: int, length: int, after: str, cursor: int
) -> None:
    writer = open_page(before)
    writer.press(Key.Key_End)
    writer.compose("", commit, start, length)

    assert writer.texts == [after]
    assert writer.selection == (0, cursor, 0, cursor)


@pytest.mark.parametrize(
    ("start", "length", "after"),
    [(0, 0, "a b X e"), (-5, 3, "a X e"), (-7, 1, "X b  e"), (1, 1, "a b  X")],
)
def test_replacing_text_near_a_selection(open_page, start: int, length: int, after: str) -> None:
    writer = open_page("a b c d e")
    writer.place(0, 4, 0, 7)
    writer.compose("", "X", start, length)

    assert writer.texts == [after]


def test_losing_the_keyboard_drops_what_was_not_finished(open_page) -> None:
    writer = open_page("one")
    writer.place(0, 3)
    writer.compose("ni")
    writer.page.clearFocus()
    writer.check()

    assert (writer.texts, writer.composing) == (["one"], "")


@pytest.mark.parametrize(
    "what", ["key", "enter", "undo", "paste", "cut", "kind", "move", "arrow", "drop"]
)
def test_anything_else_ends_the_composition_first(open_page, what: str) -> None:
    writer = open_page("one", "two")
    writer.place(1, 1, 1, 3)
    writer.compose("ni")
    match what:
        case "key":
            writer.type("X")
            assert writer.texts == ["one", "tX"]
        case "enter":
            writer.type("\n")
            assert writer.texts == ["one", "t", ""]
        case "undo":
            writer.page.undo()
        case "paste":
            writer.paste("X\nY")
            assert writer.texts == ["one", "tX", "Y"]
        case "cut":
            writer.standard(Standard.Cut)
            assert writer.texts == ["one", "t"]
            assert QApplication.clipboard().text() == "wo"
        case "kind":
            writer.page.change_kind("dialogue")
            assert writer.paras[1] == ("dialogue", "two")
        case "move":
            writer.page.move_up()
            assert writer.texts == ["two", "one"]
        case "arrow":
            writer.press(Key.Key_Left)
        case "drop":
            writer.drop(0, 0, "X")
            assert writer.texts == ["Xone", "two"]
    writer.check()
    assert writer.composing == ""
    assert writer.page.extraSelections() == []


def test_a_drag_that_enters_ends_the_composition(open_page, input_method) -> None:
    writer = open_page("one", "two")
    writer.place(1, 3)
    input_method.compose(writer, "ni")
    mime = QMimeData()
    mime.setText("X")
    held, none = Qt.MouseButton.LeftButton, Mod.NoModifier
    point = QPointF(writer.point(0, 0))
    event = QDragEnterEvent(point, Drop.CopyAction, mime, held, none)
    QApplication.sendEvent(writer.page.viewport(), event)
    writer.check()

    assert event.isAccepted()
    assert (writer.texts, writer.composing) == (["one", "twoni"], "")


def test_an_input_method_that_will_not_finish_is_told_to_stop(open_page, input_method) -> None:
    writer = open_page("one")
    input_method.finishes = False
    input_method.compose(writer, "ni")
    writer.page.undo()

    assert (input_method.unfinished, writer.composing, writer.texts) == ("", "", ["one"])


def test_an_edit_from_elsewhere_ends_the_composition(open_page, input_method) -> None:
    """The page did not ask for this edit, and it takes away the very lines to compose over."""
    writer = open_page("one", "two", "three")
    writer.place(0, 1, 1, 2)
    input_method.compose(writer, "ni")
    start, end = (writer.ids[0], 0), (writer.ids[2], 0)
    writer.page.apply(writer.session.replace(start, end, "", "co_writer", 0, start, start))
    writer.check()

    assert (writer.texts, writer.composing, input_method.unfinished) == (["three"], "", "")
    assert writer.page.extraSelections() == []


def test_a_shift_key_on_its_own_does_not_end_the_composition(open_page) -> None:
    writer = open_page("")
    writer.compose("ni")
    writer.press(Key.Key_Shift, Mod.ShiftModifier)

    assert writer.composing == "ni"


def test_clicking_elsewhere_ends_the_composition(open_page, mouse) -> None:
    writer = open_page("one", "two")
    writer.place(1, 0, 1, 3)
    writer.compose("ni")
    mouse(writer).click(writer.point(0, 1))
    writer.check()

    assert writer.composing == ""
    assert writer.selection == (0, 1, 0, 1)
    assert writer.page.extraSelections() == []
    writer.type("X")
    assert writer.texts == ["oXne", "two"]


@pytest.mark.parametrize("over", [False, True])
@pytest.mark.parametrize("jump", ["set", "all", "find"])
def test_jumping_away_from_a_composition_erases_nothing(open_page, over: bool, jump: str) -> None:
    writer = open_page("one", "two", "three")
    if over:
        writer.place(1, 0, 1, 3)
    else:
        writer.place(1, 3)
    writer.compose("ni")
    if jump == "set":
        writer.place(2, 0, 0, 1)
    elif jump == "all":
        writer.page.selectAll()
    else:
        assert writer.page.find("three")
    here = writer.selection
    writer.check()
    assert writer.composing == ""
    assert writer.page.extraSelections() == []
    writer.compose("")
    writer.page.change_kind("note")
    writer.check()
    assert writer.texts == ["one", "two", "three"]
    assert writer.selection == here


def mark(start: int, length: int) -> list[Attribute]:
    return [Attribute(Type.Selection, start, length, None)]


@pytest.mark.parametrize("goes_on", [False, True])
def test_giving_up_does_not_erase_what_the_input_method_marked(open_page, goes_on: bool) -> None:
    writer = open_page("one two three")
    writer.place(0, 3)
    writer.compose("ni", attributes=mark(4, 3))
    assert writer.composing == "ni"
    if goes_on:
        writer.compose("nih")
    writer.compose("")

    assert writer.texts == ["one two three"]
    assert writer.composing == ""
    assert writer.page.textCursor().selectedText() == "two"
    assert writer.session.labels() == (None, None)


@pytest.mark.parametrize("length", [3, -3])
def test_finished_text_replaces_what_the_input_method_marked(open_page, length: int) -> None:
    writer = open_page("one two three")
    writer.compose("ni", attributes=mark(4 if length > 0 else 7, length))
    writer.compose("", "你")
    assert writer.texts == ["one 你 three"]
    writer.page.undo()
    assert writer.texts == ["one two three"]


def test_an_input_method_that_marks_other_words_than_the_selected_ones(open_page) -> None:
    writer = open_page("one two three")
    writer.place(0, 3, 0, 0)
    writer.compose("ni")
    writer.compose("nih", attributes=mark(4, 3))
    writer.compose("niha")
    writer.compose("")
    assert writer.texts == ["one two three"]
    assert writer.page.extraSelections() == []


def test_an_input_method_that_moves_the_cursor_ends_the_step(open_page) -> None:
    writer = open_page("")
    writer.type("one")
    writer.compose(attributes=mark(0, 0))
    writer.compose(attributes=mark(3, 0))
    writer.type("two")
    writer.page.undo()

    assert writer.texts == ["one"]


def test_marking_the_place_of_the_cursor_keeps_the_selection_to_replace(open_page) -> None:
    writer = open_page("one two three")
    writer.place(0, 0, 0, 3)
    writer.compose("ni")
    writer.compose("nih", attributes=mark(3, 0))
    writer.compose("", "你")

    assert writer.texts == ["你 two three"]


@pytest.mark.parametrize(("start", "length"), [(-50, 3), (4, 900), (900, 2), (2, 1)])
def test_an_input_method_that_marks_a_place_that_is_not_there(
    open_page, start: int, length: int
) -> None:
    writer = open_page("a😀b", "two")
    writer.compose("ni", attributes=mark(start, length))
    writer.compose("")

    assert writer.texts == ["a😀b", "two"]


def test_marking_words_keeps_the_style_of_the_unfinished_text(open_page) -> None:
    writer = open_page("one two")
    style = QTextCharFormat()
    style.setFontUnderline(True)
    marks = [*mark(4, 3), Attribute(Type.TextFormat, 0, 2, style)]
    writer.compose("ni", attributes=marks)
    [block] = blocks_of(writer)
    [first, *_] = [piece for piece in block.layout().formats() if piece.format.fontUnderline()]

    assert (first.start, first.length) == (7, 2)


def test_the_input_method_may_style_and_select(open_page) -> None:
    writer = open_page("one two")
    writer.place(0, 7)
    style = QTextCharFormat()
    style.setFontUnderline(True)
    marks = [Attribute(Type.TextFormat, 0, 2, style), Attribute(Type.Cursor, 1, 1, None)]
    writer.compose("ni", attributes=marks)
    assert writer.composing == "ni"
    writer.compose("")
    writer.compose(attributes=[Attribute(Type.Selection, 4, 3, None)])
    assert writer.page.textCursor().selectedText() == "two"
    writer.type("X")
    assert writer.texts == ["one X"]
    writer.check_look()


# Other


@pytest.mark.parametrize("ends", [(1, 6), (6, 1), (2, 5), (5, 2)])
def test_a_selection_that_begins_or_ends_inside_a_letter(open_page, ends: tuple[int, int]) -> None:
    """An accessibility tool can select any range. Half an emoji cannot be copied, so cutting it
    would lose the whole."""
    writer = open_page("😀b🇨🇦z")
    reader = QAccessible.queryAccessibleInterface(writer.page).textInterface()
    reader.setSelection(0, *ends)
    assert {writer.selection[1], writer.selection[3]} <= {0, 2, 3, 7}
    before = writer.texts
    writer.standard(Standard.Cut)
    writer.standard(Standard.Paste)

    assert writer.texts == before


def test_a_cursor_inside_a_letter_does_not_lose_what_is_typed(open_page) -> None:
    writer = open_page("a😀b")
    cursor = writer.page.textCursor()
    cursor.setPosition(2)
    writer.page.setTextCursor(cursor)
    writer.type("X")

    assert writer.texts == ["a😀Xb"]


def test_moving_paragraphs(open_page) -> None:
    writer = open_page("one", "two", "three", "four")
    writer.place(1, 1, 2, 2)
    writer.page.move_up()
    writer.check()
    assert writer.texts == ["two", "three", "one", "four"]
    assert writer.selection == (0, 1, 1, 2)
    writer.page.move_up()
    writer.page.move_down()
    writer.page.move_down()
    writer.page.move_down()
    writer.check()
    assert writer.texts == ["one", "four", "two", "three"]
    assert writer.session.labels()[0] == "Move Paragraphs"


def test_a_line_selected_down_to_the_next_does_not_include_the_next(open_page) -> None:
    writer = open_page("one", "two", "three")
    writer.place(0, 0, 1, 0)
    writer.page.change_kind("dialogue")

    assert writer.paras == [("dialogue", "one"), ("action", "two"), ("action", "three")]


def is_in_view(writer) -> bool:
    page = writer.page
    return page.viewport().rect().contains(page.cursorRect().center())


@pytest.mark.parametrize("edit", ["type", "enter", "erase", "paste", "compose", "kind"])
def test_an_edit_scrolls_to_the_cursor(open_page, edit: str) -> None:
    writer = open_page(*(f"line {n}" for n in range(300)))
    writer.place(150, 2)
    writer.page.verticalScrollBar().setValue(0)
    assert not is_in_view(writer)
    match edit:
        case "type":
            writer.type("X")
        case "enter":
            writer.type("\n")
        case "erase":
            writer.press(Key.Key_Backspace)
        case "paste":
            writer.paste("X\nY")
        case "compose":
            writer.compose("", "你")
        case "kind":
            writer.page.change_kind("dialogue")

    assert is_in_view(writer)


@pytest.mark.parametrize("copies", [False, True])
def test_undo_scrolls_to_what_it_changed(open_page, copies: bool) -> None:
    writer = open_page(*(f"line {n}" for n in range(300)))
    page = writer.page
    writer.place(1, 0, 1, 4)
    end = (writer.ids[299], 0)
    start, stop = (writer.ids[1], 0), (writer.ids[1], 4)
    if copies:
        page._insert(end, end, "copied ", "drop")
        writer.place(1, 0, 1, 4)
    else:
        page._ask("move_range", start, stop, end, 0, start, stop)
    writer.check()
    page.verticalScrollBar().setValue(0)
    page.undo()
    writer.check()
    row = 299 if copies else 1

    def top(row: int) -> int:
        return page.cursorRect(QTextCursor(page.document().findBlockByNumber(row))).top()

    assert 0 <= top(row) < page.viewport().height()

    page.verticalScrollBar().setValue(0)
    page.redo()
    writer.check()
    assert 0 <= top(299 if copies else 298) < page.viewport().height()


@pytest.mark.parametrize(
    ("composed_at", "click", "left"),
    [
        ((0, 1), (1, 2), ["o한ne", "twXo"]),
        ((1, 0), (1, 2), ["one", "한twXo"]),  # in front of the mouse, in the same paragraph
        ((1, 3), (1, 1), ["one", "tXwo한"]),
        ((1, 1, 1, 2), (0, 1), ["oXne", "t한o"]),  # over a selection
        ((0, 0, 0, 2), (1, 0), ["한e", "Xtwo"]),
    ],
)
def test_the_middle_button_during_a_composition(
    open_page, input_method, composed_at: tuple, click: tuple, left: list[str]
) -> None:
    writer = open_page("one", "two")
    writer.place(*composed_at)
    input_method.compose(writer, "한")
    middle_click(writer, *click, "X")

    assert writer.texts == left
    assert writer.composing == ""
    assert writer.page.extraSelections() == []
    writer.page.undo()
    assert writer.texts == [text.replace("X", "") for text in left]


def test_the_middle_button_when_the_input_method_does_not_finish(open_page, input_method) -> None:
    input_method.finishes = False
    writer = open_page("one", "two")
    writer.place(0, 0, 0, 2)
    input_method.compose(writer, "한")
    middle_click(writer, 1, 2, "X")

    assert writer.texts == ["one", "twXo"]
    assert writer.composing == ""
    assert input_method.unfinished == ""


def test_the_middle_button_when_finishing_replaces_a_letter(open_page, input_method) -> None:
    """Some input methods replace letters before the cursor when they finish. That is counted from
    where the composition is, not from where the mouse is."""

    def commit() -> None:
        event = QInputMethodEvent("", [])
        event.setCommitString("한", -1, 1)
        QApplication.sendEvent(input_method.page, event)

    input_method.commit = commit
    writer = open_page("one", "two")
    writer.place(0, 2)
    input_method.compose(writer, "하")
    middle_click(writer, 1, 2, "X")

    assert writer.texts == ["o한e", "twXo"]


def test_composing_after_a_cursor_move_that_qt_kept_quiet(open_page) -> None:
    # The middle button with an empty clipboard, at the end of a selection.
    writer = open_page("one")
    writer.place(0, 0, 0, 2)
    cursor = writer.page.textCursor()
    cursor.setPosition(2)
    writer.page.blockSignals(True)
    writer.page.setTextCursor(cursor)
    writer.page.blockSignals(False)
    writer.compose("한")
    writer.compose("", "한")

    assert writer.texts == ["on한e"]
