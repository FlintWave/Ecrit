# SPDX-License-Identifier: GPL-3.0-or-later
"""The table of commands, and what is made from it. In `tests/program/test_commands.py` every one
of them does its work in the running program."""

import importlib.util
import re
import sys
from pathlib import Path
from types import ModuleType, SimpleNamespace

import pytest
from PySide6.QtCore import QEvent, Qt
from PySide6.QtGui import QColor, QContextMenuEvent, QKeyEvent, QKeySequence
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication, QMenu
from test_scenes import contrast

import ecrit
from ecrit._core import Project
from ecrit.app import commands
from ecrit.app.commands import COMMANDS, MENUS, keys_of
from ecrit.app.live import LiveProject
from ecrit.ui.controls import Controls
from ecrit.ui.kinds import KINDS, name_of
from ecrit.ui.page import ScriptPage
from ecrit.ui.window import Window

Key, Mod = Qt.Key, Qt.KeyboardModifier
SOURCES = sorted(Path(ecrit.__file__).parent.rglob("*.py"))
ON_PAGE = {"edit.undo", "edit.redo", "edit.cut", "edit.copy", "edit.paste", "edit.select_all"}
"""The page does these itself while it has the keyboard."""


def table_on(platform: str, monkeypatch: pytest.MonkeyPatch) -> ModuleType:
    """The table as it is made on another system."""
    monkeypatch.setattr(sys, "platform", platform)
    spec = importlib.util.spec_from_file_location("table", commands.__file__)
    table = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(table)
    return table


@pytest.fixture(params=["win32", "darwin", "linux"])
def table(request, qapp: QApplication, monkeypatch) -> ModuleType:
    """The keys that Écrit chose itself are those of that system. What Qt says to a usual key, such
    as the one for Copy, is that of the system the test runs on."""
    return table_on(request.param, monkeypatch)


# The table


def test_every_command_has_a_name_of_its_own_and_a_place() -> None:
    names = [own.name for own in COMMANDS]
    assert len(set(names)) == len(names) > 25
    assert {own.menu for own in COMMANDS if own.menu} == set(MENUS)
    assert {own.name.removeprefix("line.") for own in COMMANDS} >= set(KINDS)
    for menu in MENUS:
        letters = [
            own.label.partition("&")[2][:1].lower()
            for own in COMMANDS
            if own.menu == menu and isinstance(own.label, str) and "&" in own.label
        ]
        assert len(set(letters)) == len(letters), menu


def test_no_two_commands_have_the_same_key(table: ModuleType) -> None:
    owner: dict[str, str] = {}
    for own in table.COMMANDS:
        for keys in table.keys_of(own.name):
            assert keys.count() == 1 and keys.toString()
            assert owner.setdefault(keys.toString(), own.name) == own.name
    assert len(owner) > 20


def test_no_key_is_an_f_key(table: ModuleType) -> None:
    """Many keyboards and all Macs use them for brightness, sound and the like. Qt lists some for
    Undo, Copy and Close on some systems."""
    for own in table.COMMANDS:
        for keys in table.keys_of(own.name):
            assert not Key.Key_F1 <= keys[0].key() <= Key.Key_F35, own.name
    assert table._has_f_key(QKeySequence("Ctrl+F4")) and table._has_f_key(QKeySequence("F20"))
    assert not table._has_f_key(QKeySequence("Ctrl+F"))
    written = re.compile(r"""\bKey_F[0-9]+\b|["'](?:(?:Ctrl|Shift|Alt|Meta)\+)*F[0-9]{1,2}["']""")
    found = {
        match[0] for source in SOURCES for match in written.finditer(source.read_text("utf-8"))
    }
    assert found == {"Key_F1", "Key_F35"}  # Where they are left out.


def test_no_key_writes_a_letter_on_any_keyboard(table: ModuleType) -> None:
    """AltGr is Ctrl and Alt on Windows, and on a Mac Alt alone writes other letters. So neither may
    stand with a key that has a letter on it."""
    for own in table.COMMANDS:
        for keys in table.keys_of(own.name):
            has_letter = keys[0].key() < Key.Key_Escape
            held = keys[0].keyboardModifiers()
            assert (held and held != Mod.ShiftModifier) or not has_letter, own.name
            assert not (has_letter and held & Mod.AltModifier), own.name


@pytest.mark.parametrize("letter", ["@", "€", "{", "đ"])
def test_letters_that_need_altgr_are_written(qapp: QApplication, letter: str) -> None:
    page = ScriptPage()
    page.set_part(LiveProject(Project([(None, "action", "")])).part())
    window = Window("salt", lambda: True, Controls(SimpleNamespace(page=page, place=page)))
    window.page.set_part(page.part)
    window.show()
    window.page.setFocus()
    assert QTest.qWaitForWindowActive(window)
    for key in range(Key.Key_A, Key.Key_Z + 1):
        for kind in (QEvent.Type.ShortcutOverride, QEvent.Type.KeyPress):
            held = Mod.ControlModifier | Mod.AltModifier
            QApplication.sendEvent(window.page, QKeyEvent(kind, key, held, letter))
    assert window.page.toPlainText() == letter * 26
    window.close()
    window.deleteLater()
    page.deleteLater()
    qapp.sendPostedEvents(None, QEvent.Type.DeferredDelete)


def test_no_command_takes_a_key_from_the_page(qapp: QApplication) -> None:
    """Whatever moves the cursor or erases goes to the page, and it gets the keys of the commands
    that it does itself."""
    page = ScriptPage()
    page.set_part(LiveProject(Project([(None, "action", "one two")])).part())

    def is_for_the_page(keys: QKeySequence) -> bool:
        kind, key = QEvent.Type.ShortcutOverride, keys[0]
        event = QKeyEvent(kind, key.key(), key.keyboardModifiers())
        event.ignore()
        QApplication.sendEvent(page, event)
        return event.isAccepted()

    for own in COMMANDS:
        for keys in keys_of(own.name):
            assert is_for_the_page(keys) == (own.name in ON_PAGE), (own.name, keys.toString())
    usual = QKeySequence.StandardKey
    for keys in (usual.MoveToNextWord, usual.DeleteStartOfWord, usual.SelectEndOfBlock):
        assert all(is_for_the_page(own) for own in QKeySequence.keyBindings(keys))
    page.deleteLater()


def test_nothing_else_makes_menus_buttons_or_keys() -> None:
    """Only the module that reads the table does. The one button that is made elsewhere gets its
    words and its work from there."""
    makes = re.compile(
        r"\b(QAction|QShortcut|QMenu|QMenuBar|QPushButton|QToolButton)\("
        r"|\.(setShortcuts?|addAction|grabShortcut)\("
    )
    found = {
        (source.name, match[1] or match[2])
        for source in SOURCES
        for match in makes.finditer(source.read_text("utf-8"))
    }
    assert {(name, what) for name, what in found if name != "controls.py"} == {
        ("messages.py", "QPushButton")
    }
    assert ("controls.py", "QAction") in found
    calls = [
        (source.name, line.strip())
        for source in SOURCES
        for line in source.read_text("utf-8").splitlines()
        if re.search(r"(?<!def )(?<!\.)\bbutton\(", line)
    ]
    assert {name for name, _ in calls} == {"messages.py", "scenes.py", "documents.py"}
    assert all("controls" in line for name, line in calls if name != "messages.py")


# What is made from it


class Nothing(SimpleNamespace):
    """A program in which nothing is open."""

    part = None
    text_size = 125


@pytest.fixture
def window(qapp: QApplication):
    program = Nothing()
    program.window = window = Window("salt.fountain", lambda: True, Controls(program))
    program.page, program.scenes = window.page, window.scenes
    program.set_text_size = window.set_text_size
    program.change_text_size = lambda way: window.set_text_size(125 + 25 * way)
    type(program).place = property(lambda self: self.window.place)
    window.show_no_page()
    window.show()
    assert QTest.qWaitForWindowActive(window)
    yield window
    qapp.clipboard().clear()
    window.close()
    window.deleteLater()
    qapp.sendPostedEvents(None, QEvent.Type.DeferredDelete)


def test_without_a_script_the_menus_still_open(window: Window) -> None:
    reasons = {}
    for menu in [own.menu() for own in window.menu_bar.actions()]:
        menu.aboutToShow.emit()
        reasons |= {own.text().replace("&", ""): own.isEnabled() for own in menu.actions()}
        menu.aboutToHide.emit()
        assert all(own.isEnabled() for own in menu.actions())
    del reasons[""]  # The lines between the groups.
    sizes = ["Larger Text", "Smaller Text", "Usual Text Size"]
    assert [name for name, is_on in reasons.items() if is_on] == ["Close", "Select All", *sizes]
    assert reasons["Undo (no script is open)"] is False
    assert reasons["Scenes (there is no list)"] is False
    for own in COMMANDS:
        if own.menu is not None and own.name != "file.close":
            window._controls.run(own.name)  # Keys can still be pressed.


def test_the_words_around_the_page_can_be_copied(window: Window) -> None:
    window.messages.tell("a", "Rain is coming.")
    window.messages.focus_first(Qt.FocusReason.OtherFocusReason)
    words = QApplication.focusWidget()
    QTest.keyClick(window.windowHandle(), Key.Key_A, Mod.ControlModifier)
    QTest.keyClick(window.windowHandle(), Key.Key_C, Mod.ControlModifier)
    assert QApplication.clipboard().text() == "Rain is coming."
    # The menu of a right click is that of the window, also for them.
    QApplication.clipboard().clear()
    words.setSelection(0, 4)
    window.messages.focus_left.emit()
    at = words.rect().center()
    reason = QContextMenuEvent.Reason.Mouse
    QApplication.sendEvent(words, QContextMenuEvent(reason, at, words.mapToGlobal(at)))
    menu = QApplication.activePopupWidget()
    assert isinstance(menu, QMenu)
    entries = {own.text().replace("&", ""): own for own in menu.actions()}
    assert "Cut (these words cannot be changed)" in entries
    entries["Copy"].trigger()
    assert QApplication.clipboard().text() == "Rain"
    menu.close()


def test_a_click_between_the_words_opens_no_menu(window: Window) -> None:
    at = window.scenes.pos()
    reason = QContextMenuEvent.Reason.Mouse
    QApplication.sendEvent(window, QContextMenuEvent(reason, at, window.mapToGlobal(at)))
    assert QApplication.activePopupWidget() is None


def test_why_an_entry_does_nothing_can_be_read(window: Window) -> None:
    """Greyed letters may be paler than others (WCAG 1.4.3), but these say something."""
    [edit] = [own.menu() for own in window.menu_bar.actions() if own.text() == "&Edit"]
    edit.aboutToShow.emit()
    edit.adjustSize()
    [undo, *_] = edit.actions()
    picture = edit.grab(edit.actionGeometry(undo)).toImage()
    colors = [
        picture.pixelColor(x, y).rgb()
        for x in range(picture.width())
        for y in range(picture.height())
    ]
    ground = QColor(max(set(colors), key=colors.count))
    darkest = max(contrast(QColor(own), ground) for own in set(colors))
    assert not undo.isEnabled() and 4.5 <= darkest < 12
    edit.aboutToHide.emit()


def test_a_line_type_is_called_the_same_everywhere() -> None:
    labels = {own.name: own.label for own in COMMANDS}
    assert all(labels[f"line.{kind}"] == name_of(kind) for kind in KINDS)
