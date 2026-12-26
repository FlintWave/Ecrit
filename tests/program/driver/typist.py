# SPDX-License-Identifier: GPL-3.0-or-later
"""Writes in the program without anybody telling it what, until the program is killed.

After every edit it notes down what there is now, and what the history says is safe. A note is given
to the system before anything else happens, so it is still there when the program is not.
"""

import hashlib
import json
import os
import random
from collections.abc import Callable
from pathlib import Path

from PySide6.QtCore import QObject, QTimer

LETTERS = "etaoinshrdluéß"
FOUND = ("lost", "lost_files", "lost_copies", "older", "missing", "is_end_unknown", "damaged")
FOUND += ("erasing", "unfinished", "left")
MANY = 400
"""Steps. Undoing more than that takes longer than the program lives here."""
lives = []


def remember_the_project() -> None:
    from ecrit.app.live import LiveProject

    begin, edit = LiveProject.__init__, LiveProject.edit

    def begins(self, project) -> None:
        begin(self, project)
        self.has_edited = lambda _: None
        lives.append(self)

    def edits(self, *details):
        outcome = edit(self, *details)
        self.has_edited(details[0])
        return outcome

    LiveProject.__init__, LiveProject.edit = begins, edits


class Typist(QObject):
    """`do` carries out a command with real keys, and `seen` gives what the window shows."""

    def __init__(
        self, file: str, do: Callable[[dict], dict], seen: Callable[[], dict], history
    ) -> None:
        super().__init__()
        orders = json.loads(Path(file).read_bytes())
        self.notes = os.open(orders["notes"], os.O_WRONLY | os.O_APPEND | os.O_CREAT)
        self.random = random.Random(orders["seed"])
        self.left: int | None = orders["actions"]
        """After so many it closes the window. `None` if it never does."""
        self.claims: str = orders["claims"]
        self.do, self.seen, self.history = do, seen, history
        if orders["disk"] is not None:
            self.do({"do": "disk", "does": orders["disk"]})
        [self.live] = lives
        self.known: dict[str, tuple[int, str]] = {}
        self.kept = -1
        # Pressing keys lets the program go on in between, so this is not done from inside of that.
        QTimer.singleShot(0, self, self.begins)

    # What it notes down

    def note(self, **what: object) -> None:
        os.write(self.notes, json.dumps(what).encode() + b"\n")

    def state(self) -> str:
        """Everything that was written, as one short word. It has the title, the line types and the
        text of the script and of every plan document in their order. There are no IDs in it,
        because a file that is read again gets new ones."""
        parts = self.live.parts()
        for part, _, version in parts:
            if self.known.get(part, (-1, ""))[0] != version:
                snapshot = self.live.snapshot(part)
                all_ = [own[1:] for own in snapshot.paragraphs()], snapshot.fields()
                self.known[part] = version, hashlib.sha256(repr(all_).encode()).hexdigest()
        # A document that is not in the plan was deleted, or making it was undone.
        shown = [self.live.part().id, *(part for part, _ in self.live.plan())]
        words = "".join(self.known[part][1] for part in shown)
        return hashlib.sha256(words.encode()).hexdigest()[:16]

    def has_edited(self, name: str) -> None:
        standing = self.history.standing()
        self.note(
            edit=standing.handed_over, name=name, state=self.state(), kept=self.safe(standing)
        )

    def looks(self) -> None:
        """Whether more is safe than when it was noted last."""
        safe = self.safe(self.history.standing())
        if safe != self.kept:
            self.kept = safe
            self.note(kept=safe)

    def safe(self, standing) -> int:
        return getattr(standing, self.claims)

    # What it does

    def begins(self) -> None:
        found, sees = self.history.found(), self.seen()
        self.note(
            opened=self.history.standing().handed_over,
            state=self.state(),
            found={name: getattr(found, name) for name in FOUND if getattr(found, name)},
            words=sees["words"],
            shown=self.is_shown(sees),
        )
        self.live.has_edited = self.has_edited
        if self.random.random() < 0.5:
            self.goes_back()
        self.goes_on()

    def is_shown(self, sees: dict) -> bool:
        """Whether the page, the title above it and the list are what the core has."""
        from ecrit.app.sentences import shortened

        plan = self.live.plan()
        here = sees["documents"]["here"]
        part = plan[here - 1][0] if here else self.live.part().id
        titles = [shortened(title) or "Document without a title" for _, title in plan]
        return (
            sees["page"] == [text for _, _, text in self.live.snapshot(part).paragraphs()]
            and sees["title"]["text"] == self.live.title(part)
            and sees["documents"]["rows"] == ["Script", *titles]
        )

    def goes_back(self) -> None:
        """Undoes everything that there is, and then brings all of it back."""
        before, steps = self.state(), 0
        while steps < MANY and self.live._core.labels()[0] is not None:
            self.do({"do": "press", "keys": ["Undo"]})
            self.looks()
            steps += 1
        is_all = self.live._core.labels()[0] is None
        first = self.state()
        for _ in range(steps):
            self.do({"do": "press", "keys": ["Redo"]})
        sees = self.seen()
        self.note(
            undone=steps,
            first=first if is_all else None,
            is_back=self.state() == before,
            shown=self.is_shown(sees),
        )

    def goes_on(self) -> None:
        self.looks()
        if self.left == 0:
            self.closes()
            return
        self.left = None if self.left is None else self.left - 1
        self.does_something()
        self.looks()
        pause = self.random.choice((0, 0, 0, 0, 1, 5, 20))
        QTimer.singleShot(pause, self, self.goes_on)

    def closes(self) -> None:
        self.note(closing=True)
        self.live.has_edited = lambda _: None
        self.do({"do": "close"})
        if self.seen()["is_open"]:  # It tries again by itself, and nobody types meanwhile.
            QTimer.singleShot(5, self, self.closes)
        else:
            self.note(closed=self.history.standing().handed_over)

    def does_something(self) -> None:
        below = self.random.randrange
        documents = len(self.live.plan())
        match below(100):
            case n if n < 45:
                self.types(1 + below(9))
            case n if n < 52:
                self.presses(["Return"])
            case n if n < 60:
                self.presses(["Backspace"] * (1 + below(4)))
            case n if n < 70:
                keys = ("Up", "Down", "Left", "Right", "Home", "End", "Ctrl+Home", "Ctrl+End")
                self.presses([self.random.choice(keys)] * (1 + below(3)))
            case n if n < 74:
                self.presses([self.random.choice(("Shift+Left", "Shift+Up"))] * (1 + below(5)))
                self.presses([self.random.choice(("Cut", "Copy", "Delete", "x"))])
            case n if n < 76:
                self.presses(["Paste"])
            case n if n < 80:
                self.presses([f"Ctrl+{1 + below(6)}"])
            case n if n < 84:
                self.presses(["Undo"] * (1 + below(4)))
            case n if n < 87:
                self.presses(["Redo"] * (1 + below(3)))
            case n if n < 91:
                self.presses(["Ctrl+Shift+T", "End"])
                self.types(1 + below(5))
                self.presses(["Return"])
            case n if n < 93 and documents < 6:
                self.do({"do": "click", "name": "New"})
                self.types(1 + below(9))
                self.presses(["Return"])
            case n if n < 97:
                self.do({"do": "click_row", "of": "documents", "row": below(documents + 1)})
            case 97 if self.seen()["documents"]["can_delete"]:
                self.do({"do": "click", "name": "Delete"})
            case _:
                from ecrit.app.commands import keys_of

                self.presses([keys_of("line.move_up")[0].toString()])

    def types(self, count: int) -> None:
        word = "".join(self.random.choice(LETTERS) for _ in range(count))
        self.do({"do": "type", "text": f"{word} "})

    def presses(self, keys: list[str]) -> None:
        self.do({"do": "press", "keys": keys})
