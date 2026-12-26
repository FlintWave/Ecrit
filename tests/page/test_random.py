# SPDX-License-Identifier: GPL-3.0-or-later
"""Thousands of random edits, each through a real event. After every one the page has to hold the
same texts, kinds and IDs as the core.

`ECRIT_SEEDS=100-200` runs those seeds instead of the usual five.
"""

import os
import random
from collections import deque
from types import SimpleNamespace

import pytest
from PySide6.QtCore import QMimeData, QPoint, Qt
from PySide6.QtGui import QDrag, QInputMethodEvent, QKeySequence, QTextCursor
from PySide6.QtWidgets import QApplication

from ecrit._core import CoreRefusal, Project, starts_scene
from ecrit.app.live import LiveProject
from ecrit.ui.controls import Controls
from ecrit.ui.kinds import KINDS
from ecrit.ui.page.clipboard import FORMAT
from ecrit.ui.scenes import SceneList

Key = Qt.Key
Mod = Qt.KeyboardModifier
Drop = Qt.DropAction
Standard = QKeySequence.StandardKey
Attribute = QInputMethodEvent.Attribute
AttributeType = QInputMethodEvent.AttributeType

SEEDS = range(*(int(end) for end in os.environ.get("ECRIT_SEEDS", "1-6").split("-")))
EDITS = 2_000
EDITS_OF_TWO = 10_000
"""Of both pages and the list, with every undo and redo."""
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
SCRIPT_LINES = [
    *("", "", "INT. HUT - DAY", "JUN", "(low)", "Hi 😀 there.", "CUT TO:", "> FADE OUT:"),
    *("Title: é", "MILK", "# Act", "= so", "[[why]]", "/* cut */", "===", "~ la", ".PIER", "  "),
]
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
        self.more: dict = {}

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

    def paste_a_script(self) -> None:
        """Pastes or drops what can arrive as a script, which one undo takes back whole."""
        writer = self.writer
        lines = self.dice.choices(SCRIPT_LINES, k=self.dice.randint(2, 9))
        text = self.dice.choice(["\n", "\n", "\r\n", "\u2029"]).join(lines)
        writer.page._finish_composing()
        if self.dice.random() < 0.8:
            self.select() if self.dice.random() < 0.3 else self.click()
        before, version = writer.part.paragraphs(), writer.part.version
        if self.dice.random() < 0.8:
            self.note(f"paste {text!r}")
            writer.paste(text)
        else:
            to = self.place_in_view()
            self.note(f"drop {text!r} at {to}")
            writer.drop(*to, text)
        if writer.part.version != version:
            after = writer.part.paragraphs()
            writer.standard(Standard.Undo)
            assert writer.part.paragraphs() == before
            writer.standard(Standard.Redo)
            assert writer.part.paragraphs() == after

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
        held = QApplication.clipboard().mimeData()  # None until something has been copied.
        data = bytearray(held.data(FORMAT).data() if held else b"")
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
            marks = []
            if dice.random() < 0.2:
                start, length = dice.randint(0, 12), dice.choice([0, 1, 3, -2, 40])
                marks = [Attribute(AttributeType.Selection, start, length, None)]
            self.note(f"compose {letters!r}{f' and mark {length} from {start}' if marks else ''}")
            before = self.writer.part.version
            self.writer.compose(letters, attributes=marks)
            assert self.writer.part.version == before
            assert self.writer.composing == letters
        if dice.random() < 0.2:
            self.resize()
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
        if self.dice.random() < 0.15:
            self.note("something changes on the way")
            before = page.textCursor().selectedText()

            def carry(drag: QDrag) -> Drop:
                page.strict = False
                QTextCursor(page.document()).insertText("Q")
                QApplication.processEvents()
                page.strict = True
                now = self.writer.part.paragraphs()
                done = self.writer.drop(*to, drag.mimeData(), action)
                assert (done, self.writer.part.paragraphs()) == (Drop.IgnoreAction, now)
                assert page.textCursor().selectedText() == before
                return done

            self.writer.drag(carry)
            return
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
        text = dice.choice(["", self.text(5), "\n", self.text(3) + "\n"])
        if dice.random() < 0.3:
            # The end of one paragraph and the start of the next become something that ends in a
            # break. Only the paragraph behind the change shows that words are gone.
            row = dice.randrange(page.document().blockCount())
            block = page.document().findBlockByNumber(row)
            start = block.position() + block.length() - 1 - dice.choice([0, 0, 1])
            start = max(block.position(), start)
            end = min(count - 1, block.position() + block.length() + dice.choice([0, 1, 2, 4]))
            text = dice.choice(["\n", "\n", "x\n", "\n\n"])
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

    def show_again(self) -> None:
        """Another script is shown and then this one again, with things still pending."""
        page = self.writer.page
        page.strict = False
        if self.dice.random() < 0.5:
            self.note("outside, at the start")
            QTextCursor(page.document()).insertText(self.text(3))
        self.note("show another script, and this one again")
        project = Project([(None, "note", "another")])
        page.set_part(LiveProject(project).part())
        assert page.toPlainText() == "another"
        page.set_part(self.writer.part)
        page.strict = True

    def cut_and_put_back(self) -> None:
        """Words from inside one paragraph come back exactly, with their line breaks."""
        writer, page = self.writer, self.writer.page
        block = page.document().findBlockByNumber(self.dice.randrange(len(page.ids)))
        most = block.length() - 1
        ends = sorted(self.dice.randint(0, most) for _ in range(2))
        row = block.blockNumber()
        page._finish_composing()
        writer.place(row, ends[0], row, ends[1])
        if not page.textCursor().hasSelection() or page.textCursor().selectedText().strip() == "":
            return
        self.note(f"cut {ends} of row {row} and put it back")
        before = writer.part.paragraphs()
        writer.standard(Standard.Cut)
        writer.standard(Standard.Paste)
        assert writer.part.paragraphs()[:row] == before[:row]
        assert [text for _, _, text in writer.part.paragraphs()] == [t for _, _, t in before]

    def change_kind(self) -> None:
        kind = self.dice.choice(KINDS)
        self.note(f"change to {kind}")
        self.writer.page.change_kind(kind)

    def move(self) -> None:
        up = self.dice.random() < 0.5
        self.note("move up" if up else "move down")
        (self.writer.page.move_up if up else self.writer.page.move_down)()

    def resize(self) -> None:
        """The window gets wider or narrower, often past the point where the look changes. What is
        being composed stays."""
        page, composing = self.writer.page, self.writer.composing
        width = self.dice.choice([450, 520, 900, 900, 1300])
        height = self.dice.choice([400, 700])
        self.note(f"resize to {width} by {height}")
        version = self.writer.part.version
        page.resize(width, height)
        QApplication.processEvents()
        assert (self.writer.composing, self.writer.part.version) == (composing, version)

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
            self.paste_a_script: 4,
            self.cut_and_paste: 2,
            self.carry_lines: 5,
            self.compose: 6,
            self.finish: 2,
            self.drag: 4,
            self.move_far: 3,
            self.drop: 3,
            self.outside: 4,
            self.show_again: 1,
            self.cut_and_put_back: 2,
            self.change_kind: 5,
            self.move: 4,
            self.undo: 5,
            self.redo: 1,
            self.resize: 3,
        }
        actions |= self.more
        [action] = self.dice.choices(list(actions), list(actions.values()))
        self.writer.now += self.dice.choice([10, 80, 300, 2_500])
        action()


@pytest.mark.qt_log_level_fail("WARNING")
@pytest.mark.parametrize("seed", SEEDS)
def test_the_page_and_the_core_never_disagree(open_page, seed: int) -> None:
    paras = [(kind, f"{kind} 😀 é line") for kind in KINDS] * 8
    writer = open_page(*paras)
    first = writer.part.paragraphs()
    chance = Chance(writer, seed)
    edits = turn = 0
    try:
        while edits < EDITS:
            turn += 1
            version = writer.part.version
            chance.act()
            writer.check()
            edits += writer.part.version != version
            if turn % CHECK_LOOK_EVERY == 0:
                writer.check_look()
        last = writer.part.paragraphs()
        chance.note("undo everything")
        steps = 0
        while writer.part.labels()[0]:
            writer.page.undo()
            steps += 1
        writer.check()
        writer.check_look()
        undone = writer.part.paragraphs()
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
    assert writer.part.paragraphs() == last


class Two(Chance):
    """Two pages on the same script and the list of scenes, and someone who uses all three."""

    def __init__(self, one, other, scenes: SceneList, seed: int) -> None:
        super().__init__(one, seed)
        self.writers = [one, other]
        self.scenes = scenes
        self.more = {self.move_a_scene: 6}
        self.moved = self.went_on = 0

    def act(self) -> None:
        self.writer = self.dice.choice(self.writers)
        self.note(f"page {self.writers.index(self.writer) + 1}:")
        other = self.writers[self.writer is self.writers[0]]
        composing, version = other.composing, other.part.version
        super().act()
        assert other.composing in (composing, "")
        self.went_on += bool(other.composing) and other.part.version != version
        for writer in self.writers:
            writer.check()

    def move_a_scene(self) -> None:
        """As the program does it when the list asks for it."""
        rows = self.scenes.model.scenes
        if not rows:
            return
        scene, beside = (self.dice.choice(rows).id for _ in range(2))
        to = self.dice.choice(["up", "down", ("above", beside), ("below", beside)])
        self.note(f"scene {scene} goes {to}")
        page, part = self.writer.page, self.writer.part
        part.settle()
        before = part.paragraphs()
        try:
            part.move_scene(scene, to, page.clock(), *page.selected)
        except CoreRefusal as refusal:
            # The list may not have heard yet that the heading is gone or is no heading any more.
            assert refusal.reason in ("nothing", "no_scene", "unknown_paragraph")
            assert part.paragraphs() == before
        else:
            assert sorted(part.paragraphs()) == sorted(before)
            self.moved += 1

    def check_the_list(self) -> None:
        live = self.writer.part.live
        while live._waiting:
            QApplication.processEvents()
        model = self.scenes.model
        rows = [(scene.id, scene.kind, scene.text) for scene in model.scenes]
        assert rows == [para for para in self.writer.part.paragraphs() if starts_scene(para[1])]


@pytest.mark.qt_log_level_fail("WARNING")
@pytest.mark.parametrize("seed", [SEEDS[0]] if "ECRIT_SEEDS" not in os.environ else SEEDS)
def test_two_pages_and_the_list_never_disagree(open_page, input_method, seed: int) -> None:
    paras = [(kind, f"{kind} 😀 é line") for kind in KINDS] * 8
    one = open_page(*paras)
    other = open_page(part=one.part.live.part())
    scenes = SceneList(Controls(SimpleNamespace()))
    scenes.set_part(one.part)
    failed: list[str] = []
    one.part.live.removed.connect(failed.append)
    first = one.part.paragraphs()
    chance = Two(one, other, scenes, seed)
    turn = 0
    try:
        while one.part.version < EDITS_OF_TWO:
            turn += 1
            chance.act()
            if chance.dice.random() < 0.3:
                chance.check_the_list()
            if turn % CHECK_LOOK_EVERY == 0:
                one.check_look()
                other.check_look()
        last = one.part.paragraphs()
        chance.note("undo everything, and redo it")
        steps = 0
        while one.part.labels()[0]:
            chance.dice.choice([one, other]).page.undo()
            steps += 1
        undone = one.part.paragraphs()
        for writer in (one, other):
            writer.check()
            writer.check_look()
        chance.check_the_list()
        for _ in range(steps):
            chance.dice.choice([one, other]).page.redo()
        for writer in (one, other):
            writer.check()
            writer.check_look()
        chance.check_the_list()
        assert not failed
    except BaseException as error:
        did = "\n  ".join(chance.did)
        error.add_note(f"Seed {seed}, turn {turn}. The last actions:\n  {did}")
        raise
    finally:
        scenes.deleteLater()
    print(f"{chance.moved} scenes moved, and {chance.went_on} compositions went on")
    assert undone == first
    assert one.part.paragraphs() == last
    assert chance.moved > 30 and chance.went_on > 20  # Or this shows nothing about them.
