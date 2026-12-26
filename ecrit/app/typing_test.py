# SPDX-License-Identifier: GPL-3.0-or-later
"""A plain window to try out typing: `python -m ecrit --typing-test`. It is not the app."""

from __future__ import annotations

import random
import sys
from collections.abc import Callable, Iterator
from itertools import cycle, islice
from pathlib import Path

from PySide6.QtCore import Qt
from PySide6.QtGui import (
    QAccessible,
    QAccessibleAnnouncementEvent,
    QKeyEvent,
    QKeySequence,
    QWheelEvent,
)
from PySide6.QtWidgets import (
    QApplication,
    QComboBox,
    QFrame,
    QHBoxLayout,
    QLabel,
    QPushButton,
    QVBoxLayout,
    QWidget,
)

from ecrit._core import CoreRefusal, Project, read_fountain
from ecrit.app.live import LivePart, LiveProject
from ecrit.check_script import read_file
from ecrit.ui.page import ScriptPage
from ecrit.ui.page.look import KINDS, name_of

SAVED_NOWHERE = "Test window. Nothing you type is saved."
FILE_UNTOUCHED = "Test window. Nothing you type is saved, and the file is not changed."
WAY_OUT = (
    "Press Escape to leave the page, and Escape again to come back. "
    "Tab does nothing on the page yet."
)
PARAGRAPHS_PER_PAGE = 35
SIZES = (100, 125, 150, 175, 200)


class Box(QComboBox):
    """The mouse wheel changes it only when it has the keyboard, and not in passing."""

    def __init__(self) -> None:
        super().__init__()
        self.setFocusPolicy(Qt.FocusPolicy.TabFocus)

    def wheelEvent(self, event: QWheelEvent) -> None:
        if self.hasFocus():
            super().wheelEvent(event)
        else:
            event.ignore()


class TypingTest(QWidget):
    def __init__(self, part: LivePart, file_name: str | None = None) -> None:
        super().__init__()
        title = "Écrit typing test"
        self.setWindowTitle(f"{title}: {file_name}" if file_name else title)
        self._slowest = 0.0

        self.page = ScriptPage()
        self.kinds = Box()
        self.kinds.setAccessibleName("Line type")
        for kind in KINDS:
            self.kinds.addItem(name_of(kind), kind)
        self.kinds.setMaxVisibleItems(len(KINDS))
        self.up = self._button("Move Up", self.page.move_up)
        self.down = self._button("Move Down", self.page.move_down)
        self.undo = self._button("", self.page.undo)
        self.redo = self._button("", self.page.redo)
        self.sizes = Box()
        self.sizes.setAccessibleName("Text size")
        for size in SIZES:
            self.sizes.addItem(f"{size}%", size)
        self.times = QLabel()
        self.times.setMinimumWidth(1)
        self._stopped = self._message()

        lines = QHBoxLayout()
        lines.addWidget(self._label_for("&Line type", self.kinds))
        for control in (self.kinds, self.up, self.down):
            lines.addWidget(control)
        lines.addStretch()
        steps = QHBoxLayout()
        steps.addWidget(self.undo)
        steps.addWidget(self.redo)
        steps.addStretch()
        steps.addWidget(self._label_for("Text si&ze", self.sizes))
        steps.addWidget(self.sizes)
        saved = QLabel(FILE_UNTOUCHED if file_name else SAVED_NOWHERE)
        way_out = QLabel(WAY_OUT)
        for label in (saved, way_out, self.times):
            label.setWordWrap(True)

        layout = QVBoxLayout(self)
        layout.setSpacing(12)
        layout.addWidget(saved)
        layout.addLayout(lines)
        layout.addLayout(steps)
        layout.addWidget(self._stopped)
        layout.addWidget(self.page, 1)
        layout.addWidget(self.times)
        layout.addWidget(way_out)

        self.kinds.activated.connect(lambda _: self.page.change_kind(self.kinds.currentData()))
        self.sizes.currentIndexChanged.connect(lambda _: self._resize_text())
        self.page.changed.connect(self._refresh)
        self.page.cursorPositionChanged.connect(self._show_kind)
        self.page.selectionChanged.connect(self._show_kind)
        self.page.key_painted.connect(self.show_time)
        self.page.stopped.connect(self._stop)

        self._resize_text()
        self.page.set_part(part)
        self._refresh()
        self.show_time(0.0)

    def keyPressEvent(self, event: QKeyEvent) -> None:
        """Escape comes here once the page or a box has no use for it. A list or a menu that is
        open takes it first. Holding it down does not go to and fro."""
        is_alone = event.modifiers() == Qt.KeyboardModifier.NoModifier
        if event.key() == Qt.Key.Key_Escape and is_alone and not event.isAutoRepeat():
            self._switch()
        else:
            super().keyPressEvent(event)

    def show_time(self, taken: float) -> None:
        self._slowest = max(self._slowest, taken)
        last, slowest = f"Last key: {taken:.1f} ms", f"Slowest key: {self._slowest:.1f} ms"
        self.times.setText(f"From key press to screen. {last}. {slowest}")

    def _button(self, name: str, act: Callable[[], None]) -> QPushButton:
        button = QPushButton(name)
        button.clicked.connect(lambda _: act())
        # A click does not take the keyboard away from the page. Tab still reaches the button.
        button.setFocusPolicy(Qt.FocusPolicy.TabFocus)
        return button

    def _label_for(self, name: str, control: QWidget) -> QLabel:
        label = QLabel(name)
        label.setBuddy(control)
        return label

    def _message(self) -> QFrame:
        """What is shown once the core has failed."""
        box = QFrame()
        box.setFrameShape(QFrame.Shape.Box)
        everything, copy = (
            QKeySequence(keys).toString(QKeySequence.SequenceFormat.NativeText)
            for keys in (QKeySequence.StandardKey.SelectAll, QKeySequence.StandardKey.Copy)
        )
        text = QLabel(
            "Typing has stopped because a part of Écrit failed. Your words are still on the page. "
            f"To keep them, copy them into another program. {everything} selects everything on the "
            f"page and {copy} copies it."
        )
        text.setWordWrap(True)
        self.copy_all = self._button("Copy Everything", self._copy_everything)
        layout = QHBoxLayout(box)
        layout.addWidget(text, 1)
        layout.addWidget(self.copy_all)
        box.hide()
        self._stopped_text = text.text()
        return box

    def _switch(self) -> None:
        """From the page to the controls and back. Tab is kept for writing, so it cannot do this."""
        reason = Qt.FocusReason.ShortcutFocusReason
        if not self.page.hasFocus():
            self.page.setFocus(reason)
        elif self.kinds.isEnabled():
            self.kinds.setFocus(reason)
        else:
            self.copy_all.setFocus(reason)

    def _refresh(self) -> None:
        undo, redo = self.page.part.labels()
        self.undo.setText("Nothing to Undo" if undo is None else f"Undo {undo}".strip())
        self.redo.setText(f"Redo {redo}" if redo else "Nothing to Redo")
        self._show_kind()

    def _show_kind(self) -> None:
        kind = self.page.kind
        row = self.kinds.findData(kind)
        if row < 0 and kind:
            self.kinds.addItem(name_of(kind), kind)  # a section deeper than those in the list
            row = self.kinds.count() - 1
        self.kinds.setCurrentIndex(row)

    def _resize_text(self) -> None:
        pixels = 16 * self.sizes.currentData() // 100
        for widget in (self, self.page):
            font = widget.font()
            font.setPixelSize(pixels)
            widget.setFont(font)
        # The buttons are as wide as their longest name, or they would move while someone types.
        for button in (self.undo, self.redo):
            name = button.text()
            button.setMinimumWidth(0)
            button.setText("Undo Split Paragraph")
            button.setMinimumWidth(button.sizeHint().width())
            button.setText(name)

    def _stop(self) -> None:
        for control in (self.kinds, self.up, self.down, self.undo, self.redo):
            control.setEnabled(False)
        self._stopped.show()
        QAccessible.updateAccessibility(QAccessibleAnnouncementEvent(self, self._stopped_text))

    def _copy_everything(self) -> None:
        self.page.selectAll()
        self.page.copy()


def run(script: int | Path) -> int:
    """Opens the window on so many pages of the sample, or on a file, and waits until it is closed.
    The file is read once, and nothing is ever written to it."""
    if isinstance(script, Path):
        try:
            opened = read_fountain(read_file(script))
        except OSError as error:
            print(f"{script} cannot be opened: {error.strerror}.", file=sys.stderr)
            return 1
        except CoreRefusal as refusal:
            print(f"{script} cannot be opened. {refusal}", file=sys.stderr)
            return 1
        project, name = Project(opened.paragraphs, opened.fields), script.name
    else:
        project, name = Project(sample_script(script)), None
    app = QApplication.instance() or QApplication(sys.argv[:1])
    app.setApplicationDisplayName("Écrit")
    window = TypingTest(LiveProject(project).part(), name)
    window.resize(1000, 900)
    window.show()
    window.page.setFocus()
    return app.exec()


# A script to type in

_PLACES = ("LIGHTHOUSE", "FERRY DECK", "CAFÉ ZÉNITH", "MARA'S KITCHEN", "ARCHIVE", "PIER 9")
_TIMES = ("DAY", "NIGHT", "DAWN", "LATER", "CONTINUOUS")
_NAMES = ("MARA", "ZOË", "Old Tomás", "THE HARBORMASTER", "Søren", "INÉS (V.O.)")
_MANNERS = ("(quietly)", "(not looking up)", "(in French)", "(to the radio)", "(beat)")
_OPENINGS = ("The rain has not stopped since morning.", "A lamp swings.", "Nobody moves.")
_DEEDS = (
    "Mara winds the great clockwork by hand, forty turns, counting under her breath.",
    "Tomás sets two cups on the table. He looks at the second one, then puts it away.",
    "A phone lights up on the counter: “Are you coming? 😀🚢” She turns it face down.",
    "Zoë crosses the wet floor in her socks, carrying the ledger as if it might spill.",
    "Out on the water a single green light answers, long, short, long.",
    "The harbormaster reads the letter twice. The naïve hope goes out of his face.",
)
_LINES = (
    "You said the last boat was at nine.",
    "It was. It left at eight.",
    "I kept every one of them. Every letter. Do you want to know what they say?",
    "No. I want to know why you never sent them.",
    "C'est la vie, as the postcard says. 🇫🇷",
    "If the light goes out, they'll know somebody is home.",
    "That's the wrong way around, and you know it.",
    "Déjà vu. We had this fight in March, only you were on my side.",
)


def sample_script(pages: int) -> list[tuple[None, str, str]]:
    """The same script every time, with every kind of screenplay paragraph in it."""
    return list(islice(_paragraphs(), pages * PARAGRAPHS_PER_PAGE))


def _paragraphs() -> Iterator[tuple[None, str, str]]:
    dice = random.Random(9)
    pick = dice.choice
    extras = cycle(
        [
            ("lyric", "Row the light home,\u2028row it slow,\u2028nobody knows the way I know."),
            ("centered", "TWO YEARS EARLIER"),
            ("note", "Is this too soon after the storm?"),
            ("cut_text", "She laughs, and then she explains why, at length."),
            ("page_break", ""),
        ]
    )
    scene = 0
    while True:
        scene += 1
        if scene % 12 == 1:
            yield None, "section_1", f"Act {scene // 12 + 1}"
        if scene % 4 == 1:
            yield None, "section_2", f"Sequence {scene // 4 + 1}"
            yield None, "synopsis", f"Mara learns what happened to letter {scene}."
        if scene % 8 == 2:
            yield None, "section_3", "The part with the boat"
        where = pick(("INT.", "EXT."))
        yield None, "scene_heading", f"{where} {pick(_PLACES)} {scene} - {pick(_TIMES)}"
        yield None, "action", f"{pick(_OPENINGS)} {pick(_DEEDS)}"
        for _ in range(dice.randint(2, 5)):
            yield None, "character", pick(_NAMES)
            if dice.random() < 0.3:
                yield None, "parenthetical", pick(_MANNERS)
            yield None, "dialogue", " ".join(dice.sample(_LINES, dice.randint(1, 3)))
            if dice.random() < 0.4:
                yield None, "action", " ".join(dice.sample(_DEEDS, dice.randint(1, 2)))
        if scene % 2 == 0:
            yield None, *next(extras)
        if scene % 3 == 0:
            yield None, "transition", pick(("Cut to:", "DISSOLVE TO:", "Smash cut to:"))
