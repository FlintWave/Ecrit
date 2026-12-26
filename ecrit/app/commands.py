# SPDX-License-Identifier: GPL-3.0-or-later
"""Everything that a writer can have the window do. The menus, the buttons and the keys are made
from this table by `ecrit/ui/controls.py`, and nothing else makes any.

A command has its row here once it works, and not before. The page asks the table which keys undo,
redo, cut, copy and paste, and does these itself while it has the keyboard.
"""

from __future__ import annotations

import sys
from collections.abc import Callable
from functools import cache
from typing import TYPE_CHECKING, NamedTuple

from PySide6.QtCore import Qt
from PySide6.QtGui import QKeyEvent, QKeySequence

from ecrit.app.settings import SIZES
from ecrit.ui.kinds import KINDS, name_of

if TYPE_CHECKING:
    from ecrit.app.start import Program

_Key = QKeySequence.StandardKey
IS_MAC = sys.platform == "darwin"

MENUS = ("&File", "&Edit", "&Line", "&Scene", "&Plan", "&View")
"""From left to right. An `&` stands before the letter that opens it together with Alt."""


class Command(NamedTuple):
    name: str
    """For good, and never shown to anybody."""
    label: str | Callable[[Program], str]
    """What the menu says. The letter behind an `&` chooses it while the menu is open."""
    act: Callable[..., object]
    """It gets the program, and from the button of a message also the key of that message."""
    menu: str | None = None
    """Without one there is only a button, next to what it is about."""
    keys: tuple[_Key | str, ...] = ()
    """What every system uses for this, or keys of our own. The menu shows the first."""
    why_not: Callable[[Program], str | None] = lambda _: None
    """Why it does nothing right now, in a few words for the menu. `None` if it does something."""
    is_on: Callable[[Program], bool] | None = None
    """Whether the menu puts a mark in front of it, for commands that choose one of several."""
    button: str | None = None
    """What a button says if the place where it stands says the rest."""
    begins_group: bool = False
    """There is a line above it in the menu."""


# When a command does something


def _no_writing(program: Program) -> str | None:
    if program.part is None:
        return "no script is open"
    return None if program.page.can_write else "typing is off"


def _no_undo(program: Program) -> str | None:
    if why := _no_writing(program):
        return why
    # A step whose name is not known yet is still being read, and can be undone all the same.
    return "nothing to undo" if program.part.labels()[0] is None else None


def _no_redo(program: Program) -> str | None:
    return _no_writing(program) or (None if program.part.labels()[1] else "nothing to redo")


def _no_copy(program: Program) -> str | None:
    return None if program.place.has_selection else "nothing is selected"


def _no_cut(program: Program) -> str | None:
    return _no_change(program) or _no_copy(program)


def _no_paste(program: Program) -> str | None:
    return _no_change(program) or (None if program.place.can_paste else "nothing to paste")


def _no_change(program: Program) -> str | None:
    return None if program.place.can_write else "these words cannot be changed"


def _no_move_up(program: Program) -> str | None:
    return _no_writing(program) or (None if program.page.rows[0] > 0 else "nothing is above")


def _no_move_down(program: Program) -> str | None:
    is_last = program.part is not None and program.page.rows[1] + 1 >= len(program.page.ids)
    return _no_writing(program) or ("nothing is below" if is_last else None)


def _no_scene_up(program: Program) -> str | None:
    return _no_writing(program) or program.scenes.why_not_move("up")


def _no_scene_down(program: Program) -> str | None:
    return _no_writing(program) or program.scenes.why_not_move("down")


def _no_document(program: Program) -> str | None:
    if why := _no_writing(program):
        return why
    return "the script is on the page" if program.part.id == program.script.id else None


def _no_way_back(program: Program) -> str | None:
    if program.part is None:
        return "no script is open"
    return "it is on the page" if program.part.id == program.script.id else None


def _no_script(program: Program) -> str | None:
    return None if program.part is not None else "no script is open"


def _no_larger(program: Program) -> str | None:
    return None if program.text_size < SIZES[-1] else "this is the largest"


def _no_smaller(program: Program) -> str | None:
    return None if program.text_size > SIZES[0] else "this is the smallest"


def _no_list(program: Program) -> str | None:
    return None if program.window.has_scenes else "there is no list"


# The table


def _step(verb: str, which: int) -> Callable[[Program], str]:
    """Undo and Redo say which step that is."""

    def label(program: Program) -> str:
        step = program.part.labels()[which] if program.part is not None else None
        return f"&{verb} {step or ''}".strip()

    return label


def _line_type(kind: str, key: str | None, begins_group: bool) -> Command:
    return Command(
        name=f"line.{kind}",
        label=name_of(kind),
        act=lambda program: program.page.change_kind(kind),
        menu="&Line",
        keys=(key,) if key else (),
        why_not=_no_writing,
        is_on=lambda program: program.part is not None and program.page.kind == kind,
        begins_group=begins_group,
    )


_WITH_KEYS = ("scene_heading", "action", "character", "parenthetical", "dialogue", "transition")
"""In the order that Final Draft gave these keys, which many writers have in their fingers."""

COMMANDS = (
    Command(
        "file.close",
        "&Close",
        lambda program: program.window.close(),
        menu="&File",
        # On a Mac, Quit is in the menu of the app, and Qt puts it there.
        keys=(_Key.Close,) if IS_MAC else (_Key.Close, "Ctrl+Q"),
    ),
    Command(
        "edit.undo",
        _step("Undo", 0),
        lambda program: program.page.undo(),
        menu="&Edit",
        keys=(_Key.Undo,),
        why_not=_no_undo,
    ),
    Command(
        "edit.redo",
        _step("Redo", 1),
        lambda program: program.page.redo(),
        menu="&Edit",
        # Both redo on every system. Qt lists only one of them on some, such as GNOME.
        keys=(_Key.Redo, "Ctrl+Shift+Z", "Ctrl+Y"),
        why_not=_no_redo,
    ),
    Command(
        "edit.cut",
        "Cu&t",
        lambda program: program.place.cut(),
        menu="&Edit",
        keys=(_Key.Cut,),
        why_not=_no_cut,
        begins_group=True,
    ),
    Command(
        "edit.copy",
        "&Copy",
        lambda program: program.place.copy(),
        menu="&Edit",
        keys=(_Key.Copy,),
        why_not=_no_copy,
    ),
    Command(
        "edit.paste",
        "&Paste",
        lambda program: program.place.paste(),
        menu="&Edit",
        keys=(_Key.Paste,),
        why_not=_no_paste,
    ),
    Command(
        "edit.delete",
        "&Delete",
        lambda program: program.place.erase(),
        menu="&Edit",
        why_not=_no_cut,
    ),
    Command(
        "edit.select_all",
        "Select &All",
        lambda program: program.place.selectAll(),
        menu="&Edit",
        keys=(_Key.SelectAll,),
        begins_group=True,
    ),
    *(_line_type(kind, f"Ctrl+{n}", False) for n, kind in enumerate(_WITH_KEYS, 1)),
    *(
        _line_type(kind, None, kind in ("lyric", "comic_page"))
        for kind in KINDS
        if kind not in _WITH_KEYS
    ),
    Command(
        "line.move_up",
        "Move Lines &Up",
        lambda program: program.page.move_up(),
        menu="&Line",
        # As in Word. On a Mac these select on the page, and Notes uses the others.
        keys=("Meta+Ctrl+Up",) if IS_MAC else ("Alt+Shift+Up",),
        why_not=_no_move_up,
        begins_group=True,
    ),
    Command(
        "line.move_down",
        "Move Lines Dow&n",
        lambda program: program.page.move_down(),
        menu="&Line",
        keys=("Meta+Ctrl+Down",) if IS_MAC else ("Alt+Shift+Down",),
        why_not=_no_move_down,
    ),
    Command(
        "scene.move_up",
        "Move Scene &Up",
        lambda program: program.scenes.move("up"),
        menu="&Scene",
        # On a Mac, Alt with an arrow moves the cursor on the page.
        keys=("Ctrl+Alt+Up",) if IS_MAC else ("Alt+Up",),
        why_not=_no_scene_up,
        button="Move Up",
    ),
    Command(
        "scene.move_down",
        "Move Scene &Down",
        lambda program: program.scenes.move("down"),
        menu="&Scene",
        keys=("Ctrl+Alt+Down",) if IS_MAC else ("Alt+Down",),
        why_not=_no_scene_down,
        button="Move Down",
    ),
    Command(
        "plan.new",
        "&New Document",
        lambda program: program.new_document(),
        menu="&Plan",
        why_not=_no_writing,
        button="New",
    ),
    Command(
        "plan.delete",
        "&Delete Document",
        lambda program: program.delete_document(),
        menu="&Plan",
        why_not=_no_document,
        button="Delete",
    ),
    Command(
        "view.scenes",
        "&Scenes",
        lambda program: program.window.go_to_scenes(),
        menu="&View",
        keys=("Ctrl+L",),
        why_not=_no_list,
    ),
    Command(
        "view.documents",
        "&Documents",
        lambda program: program.window.go_to_documents(),
        menu="&View",
        keys=("Ctrl+Shift+L",),
        why_not=_no_script,
    ),
    Command(
        "view.script",
        "S&cript",
        lambda program: program.show_script(),
        menu="&View",
        why_not=_no_way_back,
    ),
    Command(
        "view.title",
        "&Title",
        lambda program: program.window.go_to_title(),
        menu="&View",
        keys=("Ctrl+Shift+T",),
        why_not=_no_script,
    ),
    Command(
        "view.larger",
        "&Larger Text",
        lambda program: program.change_text_size(+1),
        menu="&View",
        # On many keyboards the plus needs Shift, and nobody holds it down for this.
        keys=(_Key.ZoomIn, "Ctrl+="),
        why_not=_no_larger,
        begins_group=True,
    ),
    Command(
        "view.smaller",
        "S&maller Text",
        lambda program: program.change_text_size(-1),
        menu="&View",
        keys=(_Key.ZoomOut,),
        why_not=_no_smaller,
    ),
    Command(
        "view.usual_size",
        "&Usual Text Size",
        lambda program: program.set_text_size(SIZES[0]),
        menu="&View",
        keys=("Ctrl+0",),
        why_not=lambda program: None if program.text_size != SIZES[0] else "it is that already",
    ),
    Command("message.done", "OK", lambda program, key: program.has_read(key)),
    Command(
        "message.copy_everything", "Copy Everything", lambda program: program.copy_everything()
    ),
    Command("message.copy_kept", "Copy Kept Changes", lambda program: program.copy_kept()),
    Command("message.close_anyway", "Close Anyway", lambda program: program.close_anyway()),
)
BY_NAME = {command.name: command for command in COMMANDS}


# The keys


@cache
def keys_of(name: str) -> tuple[QKeySequence, ...]:
    """The keys of a command on this system. There has to be a `QApplication` already.

    Some systems also list F keys for Undo, Copy and Close. Those are for brightness and sound on
    many keyboards, so Écrit leaves them out."""
    found: list[QKeySequence] = []
    for keys in BY_NAME[name].keys:
        found += [QKeySequence(keys)] if isinstance(keys, str) else QKeySequence.keyBindings(keys)
    return tuple(dict.fromkeys(keys for keys in found if not _has_f_key(keys)))


@cache
def _combined(name: str) -> frozenset[int]:
    return frozenset(keys[0].toCombined() for keys in keys_of(name))


def _has_f_key(keys: QKeySequence) -> bool:
    return any(Qt.Key.Key_F1 <= keys[n].key() <= Qt.Key.Key_F35 for n in range(keys.count()))


def is_pressed(name: str, event: QKeyEvent) -> bool:
    """Whether these are keys of this command."""
    held = event.modifiers() & ~Qt.KeyboardModifier.KeypadModifier
    return event.key() | held.value in _combined(name)


def keys_as_text(name: str) -> str:
    """The first keys, the way this system writes them."""
    return keys_of(name)[0].toString(QKeySequence.SequenceFormat.NativeText)
