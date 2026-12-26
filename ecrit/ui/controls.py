# SPDX-License-Identifier: GPL-3.0-or-later
"""The menus, the buttons and the keys of the window, all made from the table of commands."""

from __future__ import annotations

from collections.abc import Callable
from typing import TYPE_CHECKING

from PySide6.QtCore import QObject
from PySide6.QtGui import QAction, QActionGroup, QColor, QPalette
from PySide6.QtWidgets import QMenu, QMenuBar, QWidget

from ecrit.app.commands import BY_NAME, COMMANDS, MENUS, Command, keys_of

if TYPE_CHECKING:
    from ecrit.app.start import Program


class Controls(QObject):
    def __init__(self, program: Program) -> None:
        super().__init__()
        self._program = program
        self._one_of_several = QActionGroup(self)
        self._one_of_several.setExclusionPolicy(QActionGroup.ExclusionPolicy.ExclusiveOptional)
        self._actions = {own.name: self._action(own) for own in COMMANDS if own.menu is not None}

    def run(self, name: str, *about: object) -> None:
        """Does what the command is for, if it does anything right now."""
        command = BY_NAME[name]
        if command.why_not(self._program) is None:
            command.act(self._program, *about)

    def button(self, name: str, *about: object) -> tuple[str, Callable[[], object]]:
        """What a button says, and what a click on it does."""
        command = BY_NAME[name]
        return command.button or _bare(command.label), lambda: self.run(name, *about)

    def menu_bar(self, parent: QWidget) -> QMenuBar:
        bar = QMenuBar(parent)
        for name in MENUS:
            bar.addMenu(self.menu(name, bar))
        return bar

    def menu(self, name: str, parent: QWidget) -> QMenu:
        menu = QMenu(name, parent)
        own = [command for command in COMMANDS if command.menu == name]
        for command in own:
            if command.begins_group:
                menu.addSeparator()
            menu.addAction(self._actions[command.name])
        menu.aboutToShow.connect(lambda: self._bring_up_to_date(own))
        menu.aboutToHide.connect(lambda: self._let_keys_work(own))
        menu.setFont(parent.font())  # Qt would take that of the desktop.
        menu.setPalette(_readable(menu.palette()))
        return menu

    def _action(self, command: Command) -> QAction:
        action = QAction(command.label if isinstance(command.label, str) else "", self)
        # A Mac would move entries to other menus by what they are called.
        action.setMenuRole(QAction.MenuRole.NoRole)
        action.setShortcuts(keys_of(command.name))
        if command.is_on is not None:
            action.setCheckable(True)
            self._one_of_several.addAction(action)
        action.triggered.connect(lambda _: self.run(command.name))
        return action

    def _bring_up_to_date(self, commands: list[Command]) -> None:
        """A menu that opens shows how things are now. What does nothing right now says why. Nobody
        looks at it otherwise, so this costs nothing while somebody types."""
        for command in commands:
            action, why = self._actions[command.name], command.why_not(self._program)
            label = command.label
            text = label if isinstance(label, str) else label(self._program)
            action.setText(text if why is None else f"{text} ({why})")
            action.setEnabled(why is None)
            if command.is_on is not None:
                action.setChecked(command.is_on(self._program))

    def _let_keys_work(self, commands: list[Command]) -> None:
        """What did nothing while the menu was open can do something a moment later, and Qt passes
        on no keys for an entry that is off. `run` looks again each time."""
        for command in commands:
            self._actions[command.name].setEnabled(True)


def _readable(palette: QPalette) -> QPalette:
    """What does nothing right now is grey, but not so pale that nobody can read why."""
    ground = palette.color(QPalette.ColorRole.Window).getRgb()
    for role in (QPalette.ColorRole.Text, QPalette.ColorRole.WindowText):
        letters = palette.color(QPalette.ColorGroup.Active, role).getRgb()
        pairs = zip(letters, ground, strict=True)
        grey = QColor(*(round(0.6 * one + 0.4 * other) for one, other in pairs))
        palette.setColor(QPalette.ColorGroup.Disabled, role, grey)
    return palette


def _bare(label: str) -> str:
    """Without the sign for the letter that chooses it in a menu."""
    return label.replace("&", "")
