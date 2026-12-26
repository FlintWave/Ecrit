# SPDX-License-Identifier: GPL-3.0-or-later
"""The page while the window closes. Nothing new comes in, and nothing typed is left out."""

from PySide6.QtCore import Qt

Key, Mod = Qt.Key, Qt.KeyboardModifier


def test_nothing_is_taken_while_the_page_is_held(open_page) -> None:
    writer = open_page("One", "two")
    writer.place(1, 3)
    writer.type("x")
    writer.page.hold()
    version = writer.part.version
    writer.type("y")
    writer.press(Key.Key_Backspace)
    writer.press(Key.Key_Return)
    writer.press(Key.Key_Z, Mod.ControlModifier)
    writer.paste("pasted")
    writer.page.undo()
    writer.page.change_kind("dialogue")
    writer.page.move_up()
    writer.check()
    assert (writer.part.version, writer.texts) == (version, ["One", "twox"])
    assert writer.page.accessibleDescription() == "Typing is off for a moment."
    writer.select_all()
    writer.page.copy()
    assert writer.page.textCursor().hasSelection()


def test_the_writer_goes_on_after_it(open_page) -> None:
    writer = open_page("One")
    before = writer.page.accessibleDescription()
    writer.place(0, 3)
    writer.page.hold()
    writer.page.hold()
    writer.page.let_go()
    assert not writer.page.isReadOnly()
    assert writer.page.accessibleDescription() == before
    writer.type("!")
    writer.compose("é")
    assert writer.composing
    writer.type("e")
    assert writer.texts[0].startswith("One!")
    writer.page.let_go()  # Nothing is held, so nothing happens.
    writer.check()


def test_what_is_being_composed_is_finished_first(open_page, input_method) -> None:
    writer = open_page("One ")
    writer.place(0, 4)
    input_method.compose(writer, "kana")
    assert writer.texts == ["One "]
    writer.page.hold()
    assert writer.texts == ["One kana"]
    writer.check()


def test_another_part_is_not_held(open_page, live_part) -> None:
    writer = open_page("One")
    before = writer.page.accessibleDescription()
    writer.page.hold()
    assert writer.page.accessibleDescription() != before
    writer.page.set_part(live_part([(None, "action", "Two")]))
    assert not writer.page.isReadOnly()
    assert writer.page.accessibleDescription() == before
