# SPDX-License-Identifier: GPL-3.0-or-later
"""Thousands of random edits, each through a real event. After every one the page has to hold the
same texts, kinds and IDs as the core.

`ECRIT_SEEDS=100-200` runs those seeds instead of the usual five.
"""

import os
import random
from collections import deque

import pytest
from PySide6.QtCore import QMimeData, QPoint, Qt
from PySide6.QtGui import QKeySequence, QTextCursor
from PySide6.QtWidgets import QApplication

from ecrit.ui.page.clipboard import FORMAT
from ecrit.ui.page.look import KINDS

Key = Qt.Key
Mod = Qt.KeyboardModifier
Drop = Qt.DropAction
Standard = QKeySequence.StandardKey

SEEDS = range(*(int(end) for end in os.environ.get("ECRIT_SEEDS", "1-6").split("-")))
EDITS = 2_000
CHECK_LOOK_EVERY = 200
LETTERS = [
    *"abc XYZ.,!?'\"",
    "é",
    "ß",
    "e\u0301",
    "😀",
    "👨‍👩‍👧",
    "🇨🇦",
    "👋🏽",
    "ا",
    "ש",
    "한",
    "字",
    "\u00a0",
]
BREAKS = [
    "\r\n",
    "\n",
    "\r",
    "\u2029",
    "\u2028",
    "\v",
    "\0",
    "\f",
    "\x85",
    "\t",
    "\ufdd0",
    "\ufeff",
]
WORDS = ["你好", "日本語", "한국어", "é", "the", "😀", "two\n", ""]
MOVES = [
    *(Key.Key_Left, Key.Key_Right, Key.Key_Up, Key.Key_Down),
    *(Key.Key_Home, Key.Key_End, Key.Key_PageUp, Key.Key_PageDown),
]


class Chance:
    """Someone who does anything at all."""

    def __init__(self, writer, seed: int) -> None:
        self.writer = writer
        self.dice = random.Random(seed)
        self.did: deque[str] = deque(maxlen=20)

    def text(self, most: int) -> str:
        dice = self.dice
        letters = dice.choices(LETTERS, k=dice.randint(1, most))
        for _ in range(dice.choice([0, 0, 1, 3])):
            letters.insert(dice.randint(0, len(letters)), dice.choice(BREAKS))
        return "".join(letters)

    def place(self) -> tuple[int, int]:
        """Any place between two letters that Qt's cursor could stand at, or between two halves."""
        document = self.writer.page.document()
        block = document.findBlock(self.dice.randrange(document.characterCount()))
        return block.blockNumber(), self.dice.randint(0, block.length() - 1)

    def place_in_view(self) -> tuple[int, int]:
        page = self.writer.page
        if self.writer.composing:  # Qt cannot tell what is at a point then.
            cursor = page.textCursor()
            return cursor.blockNumber(), cursor.positionInBlock()
        across, down = page.viewport().width(), page.viewport().height()
        point = QPoint(self.dice.randrange(across), self.dice.randrange(down))
        cursor = page.cursorForPosition(point)
        return cursor.blockNumber(), cursor.positionInBlock()

    # What can happen

    def type(self) -> None:
        text = "".join(self.dice.choices(LETTERS, k=self.dice.randint(1, 4)))
        self.note(f"type {text!r}")
        for letter in text:
            self.writer.press(Key(0), text=letter)

    def enter(self) -> None:
        self.note("enter")
        held = self.dice.choice([Mod.NoModifier] * 3 + [Mod.ShiftModifier])
        self.writer.press(Key.Key_Return, held, "\r")

    def erase(self) -> None:
        key = self.dice.choice([Key.Key_Backspace, Key.Key_Delete])
        held = self.dice.choice([Mod.NoModifier] * 3 + [Mod.ControlModifier])
        times = self.dice.randint(1, 4)
        self.note(f"{key.name} {held.name} {times} times")
        for _ in range(times):
            self.writer.press(key, held)

    def go(self) -> None:
        key = self.dice.choice(MOVES)
        held = self.dice.choice([Mod.NoModifier, Mod.ShiftModifier, Mod.ControlModifier])
        self.note(f"{key.name} {held.name}")
        self.writer.press(key, held)

    def click(self) -> None:
        place = self.place()
        self.note(f"cursor to {place}")
        self.writer.place(*place)

    def select(self) -> None:
        start = self.place()
        if self.dice.random() < 0.95:
            rows = len(self.writer.page.ids)
            row = min(rows - 1, max(0, start[0] + self.dice.randint(-2, 2)))
            length = self.writer.page.document().findBlockByNumber(row).length()
            end = (row, self.dice.randint(0, length - 1))
        else:
            end = self.place()
        self.note(f"select {start} to {end}")
        self.writer.place(*start, *end)

    def select_everything(self) -> None:
        self.note("select everything")
        self.writer.select_all()

    def paste(self) -> None:
        # Erasing takes away more than typing adds, so a short script gets longer pastes.
        is_short = len(self.writer.page.ids) < 40
        text = self.text(12) * self.dice.choice([1, 1, 5, 20] if is_short else [1, 1, 1, 8])
        self.note(f"paste {text!r}")
        self.writer.paste(text)

    def cut_and_paste(self) -> None:
        self.note("cut, move and paste")
        self.writer.standard(Standard.Cut)
        self.writer.place(*self.place())
        self.writer.standard(Standard.Paste)

    def carry_lines(self) -> None:
        """Copies or cuts whole paragraphs, and pastes them with their kinds, sometimes damaged."""
        dice, writer = self.dice, self.writer
        rows = len(writer.page.ids)
        first = dice.randrange(rows)
        last = min(rows - 1, first + dice.randint(0, 4))
        writer.place(first, 0, last, writer.page.document().findBlockByNumber(last).length() - 1)
        if dice.random() < 0.5:
            writer.press(Key.Key_Right, Mod.ShiftModifier)
        how = dice.choice([Standard.Copy, Standard.Cut])
        self.note(f"{how.name} rows {first} to {last}")
        writer.standard(how)
        data = bytearray(QApplication.clipboard().mimeData().data(FORMAT).data())
        if data and dice.random() < 0.2:
            self.note("damage the clipboard")
            mime = QMimeData()
            mime.setText(self.text(6))
            data[dice.randrange(len(data))] = dice.randrange(256)
            mime.setData(FORMAT, bytes(data))
            QApplication.clipboard().setMimeData(mime)
        for _ in range(dice.randint(1, 2)):
            if dice.random() < 0.5:
                self.click()
            else:
                self.select()
            self.note("paste")
            writer.standard(Standard.Paste)

    def compose(self) -> None:
        """An input method at work. It may finish, give up, or be interrupted."""
        dice = self.dice
        for _ in range(dice.randint(1, 3)):
            letters = dice.choice(["n", "ni", "ni hao", "´"])
            self.note(f"compose {letters!r}")
            self.writer.compose(letters)
        match dice.randrange(5):
            case 0:
                self.note("give up")
                self.writer.compose("")
            case 1:
                self.note("lose the keyboard")
                self.writer.page.clearFocus()
                self.writer.check()
                self.writer.page.setFocus()
            case 2:
                return  # Whatever comes next interrupts it.
            case _:
                self.finish(dice.choice(["", "", "n"]))

    def finish(self, preedit: str = "") -> None:
        word = self.dice.choice(WORDS)
        start = self.dice.choice([0, 0, -1, -2, -3, 1])
        length = self.dice.choice([0, 1, 2, 3]) if start else 0
        self.note(f"finish {word!r}, replacing {length} from {start}, and compose {preedit!r}")
        self.writer.compose(preedit, word, start, length)

    def drag(self) -> None:
        """Moves or copies the selection on the page, or out of it."""
        page = self.writer.page
        page.ensureCursorVisible()
        if not page.textCursor().hasSelection() or self.writer.grip() is None:
            self.select()
            page.ensureCursorVisible()
            if self.writer.grip() is None:
                return
        action = self.dice.choice([Drop.MoveAction, Drop.MoveAction, Drop.CopyAction])
        if self.dice.random() < 0.2:
            self.note(f"drag out, {action.name}")
            self.writer.drag(lambda _: action)
            return
        to = self.place_in_view()
        self.note(f"drag to {to}, {action.name}")
        self.writer.drag_to(*to, action)

    def move_far(self) -> None:
        """Drops the selection anywhere, as if the page had scrolled on the way."""
        self.select()
        start, end = self.writer.page._selected
        to = self.writer.page._places.at(
            self.dice.randrange(self.writer.page.document().characterCount())
        )
        self.note(f"move the selection to row {self.writer.page._places.row(to[0])}, {to[1]}")
        self.writer.page._finish_composing()
        self.writer.page._ask("move_range", start, end, to, self.writer.now, start, end)

    def drop(self) -> None:
        to, text = self.place_in_view(), self.text(8)
        self.note(f"drop {text!r} at {to}")
        mime = QMimeData()
        mime.setText(text)
        self.writer.drop(*to, mime, self.dice.choice([Drop.MoveAction, Drop.CopyAction]))

    def outside(self) -> None:
        """Something changes the page without the core, at any position, even inside an emoji."""
        page, dice = self.writer.page, self.dice
        cursor = QTextCursor(page.document())
        count = page.document().characterCount()
        start = dice.randrange(count)
        end = min(count - 1, start + dice.choice([0, 0, 1, 2, 5, 90]))
        text = dice.choice(["", self.text(5)])
        self.note(f"outside, {start} to {end} becomes {text!r}")
        cursor.setPosition(start)
        cursor.setPosition(end, QTextCursor.MoveMode.KeepAnchor)
        page.strict = False
        cursor.insertText(text)
        if dice.random() < 0.3:
            self.note("and a key right after it")
            self.writer.press(Key(0), text="k")
        else:
            QApplication.processEvents()
        page.strict = True

    def change_kind(self) -> None:
        kind = self.dice.choice(KINDS)
        self.note(f"change to {kind}")
        self.writer.page.change_kind(kind)

    def move(self) -> None:
        up = self.dice.random() < 0.5
        self.note("move up" if up else "move down")
        (self.writer.page.move_up if up else self.writer.page.move_down)()

    def undo(self) -> None:
        times = self.dice.choice([1, 1, 2, 5, 20])
        self.note(f"undo {times} times")
        for _ in range(times):
            self.writer.standard(Standard.Undo)
        if self.dice.random() < 0.5:
            self.redo()

    def redo(self) -> None:
        times = self.dice.choice([1, 2, 5, 20])
        self.note(f"redo {times} times")
        for _ in range(times):
            self.writer.standard(Standard.Redo)

    def note(self, what: str) -> None:
        self.did.append(what)

    def act(self) -> None:
        actions = {
            self.type: 26,
            self.enter: 7,
            self.erase: 12,
            self.go: 9,
            self.click: 7,
            self.select: 10,
            self.select_everything: 0.15,
            self.paste: 6,
            self.cut_and_paste: 2,
            self.carry_lines: 5,
            self.compose: 6,
            self.finish: 2,
            self.drag: 4,
            self.move_far: 3,
            self.drop: 3,
            self.outside: 3,
            self.change_kind: 5,
            self.move: 4,
            self.undo: 5,
            self.redo: 1,
        }
        [action] = self.dice.choices(list(actions), list(actions.values()))
        self.writer.now += self.dice.choice([10, 80, 300, 2_500])
        action()


@pytest.mark.qt_log_level_fail("WARNING")
@pytest.mark.parametrize("seed", SEEDS)
def test_the_page_and_the_core_never_disagree(open_page, seed: int) -> None:
    paras = [(kind, f"{kind} 😀 é line") for kind in KINDS] * 8
    writer = open_page(*paras)
    first = writer.session.paragraphs()
    chance = Chance(writer, seed)
    edits = turn = 0
    try:
        while edits < EDITS:
            turn += 1
            version = writer.session.version
            chance.act()
            writer.check()
            edits += writer.session.version != version
            if turn % CHECK_LOOK_EVERY == 0:
                writer.check_look()
        last = writer.session.paragraphs()
        chance.note("undo everything")
        steps = 0
        while writer.session.labels()[0]:
            writer.page.undo()
            steps += 1
        writer.check()
        writer.check_look()
        undone = writer.session.paragraphs()
        chance.note(f"redo all {steps} steps")
        for _ in range(steps):
            writer.page.redo()
        writer.check()
        writer.check_look()
    except BaseException as error:
        did = "\n  ".join(chance.did)
        error.add_note(f"Seed {seed}, turn {turn}, edit {edits}. The last actions:\n  {did}")
        raise
    assert undone == first
    assert writer.session.paragraphs() == last
