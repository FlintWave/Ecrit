# SPDX-License-Identifier: GPL-3.0-or-later
"""The program is killed at any moment: while it starts, while somebody writes and while it closes.

`driver/typist.py` writes in the script, in its title and in plan documents, and notes down after
every edit what there was and what the history called safe. The next start has to show one of these
states, and none from before the last edit that was safe.
"""

import contextlib
import json
import os
import random
import sqlite3
import subprocess
import sys
import time
from collections.abc import Callable, Iterator
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from types import ModuleType

import pytest

from ecrit.app.sentences import KEPT

ROUNDS = int(os.environ.get("ECRIT_KILLS", "32"))
"""How often it is killed. By hand with 500 or more."""
SEED = int(os.environ.get("ECRIT_SEED", time.time_ns() % 1_000_000))
AT_ONCE = 4
KILLS_EACH = max(8, ROUNDS // 20)
"""How many kills one script lives through."""
LONGEST = 2.5
"""Seconds of writing until a kill."""
LONG = 60
"""Seconds. Only a test that fails waits for so long."""


class Notes:
    """What the typists have noted down about one script, up to the last kill."""

    def __init__(self) -> None:
        self.states: dict[int, str] = {}
        """What there was after which edit."""
        self.last = 0
        self.kept = 0
        """The last edit, and the last one that the history called safe."""
        self.first: str | None = None
        """What the file says."""
        self.is_closed = False
        self.counts = dict.fromkeys(("openings", "edits", "undone", "in flight", "closed"), 0)

    def problems(self, lines: list[dict]) -> Iterator[str]:
        """Follows one life of the program, and says what is not as it should be."""
        for line in lines:
            if "opened" in line:
                yield from self._opens(line)
            elif "undone" in line:
                self.counts["undone"] += line["undone"]
                if line["first"] not in (None, self.first):
                    yield f"undoing all {line['undone']} steps does not lead to the file"
                if not line["is_back"]:
                    yield f"after undoing {line['undone']} steps not all of them came back"
                if not line["shown"]:
                    yield "after undo and redo the page does not show what there is"
            elif "edit" in line:
                self.counts["edits"] += 1
                # One that changes several parts has several numbers, and is there with the last.
                if not 0 <= line["edit"] - self.last <= 2:
                    yield f"edit {line['edit']} ({line['name']}) came after {self.last}"
                self.last = line["edit"]
                self.states[self.last] = line["state"]
            elif "closed" in line:
                self.counts["closed"] += 1
                self.is_closed = True
                if line["closed"] != self.last:
                    yield f"closed at {line['closed']} and not at {self.last}"
            self.kept = max(self.kept, line.get("kept", 0))

    def _opens(self, line: dict) -> Iterator[str]:
        self.counts["openings"] += 1
        number, state = line["opened"], line["state"]
        if self.first is None:
            self.first = self.states[0] = state
        kept = self.last if self.is_closed else self.kept
        if number < kept:
            yield f"edits up to {kept} were safe, and {number} are there"
        if (
            self.last < number <= self.last + 2
        ):  # It was killed before the typist could note this one down.
            self.counts["in flight"] += 1
        elif number > self.last:
            yield f"{number} edits are there, and only {self.last} were made"
        elif number not in self.states:
            yield f"with {number} edits there is a part of an edit"
        elif state != self.states[number]:
            was = [own for own, before in self.states.items() if before == state]
            yield f"with {number} edits there is something else than there was then, as at {was}"
        if line["found"] or line["words"] != [KEPT]:
            yield f"it told {line['words']}, because of {line['found']}"
        if not line["shown"]:
            yield "the page does not show what there is"
        self.states = {own: before for own, before in self.states.items() if own < number}
        self.states[number] = state
        self.last = self.kept = number
        self.is_closed = False


class Writer:
    """Somebody whose program is killed again and again, always with the same script."""

    def __init__(self, folder: Path, desk, seed: int) -> None:
        folder.mkdir()
        self.desk, self.folder = desk, folder
        self.random = random.Random(seed)
        self.core: ModuleType | None = None
        self.disk: str | None = None
        self.claims = "committed"
        """What the typist notes as safe: a number in `Standing`."""
        self.harm: Callable[[Path], None] = lambda _: None
        """What happens to the histories after a kill. Only a control does something there."""
        self.data = folder / "data"
        self.script = folder / "Low Water.fountain"
        self.script.write_bytes(
            b"Title: Low Water\n\nINT. HUT - DAY\n\nRain.\n\nEXT. PIER\n\nWind.\n"
        )
        self.notes = Notes()
        self.lives = 0
        self.start = 1.0
        """How many seconds the program took the last time until somebody could write."""

    def lives_once(self, *, is_last: bool = False) -> list[str]:
        """Starts the program, kills it at some moment, and says what is wrong with its notes."""
        self.lives += 1
        kind = (
            "writes"
            if is_last or self.lives == 1
            else self.random.choice(
                ("starts", "starts", "writes", "writes", "writes", "writes", "closes", "ends")
            )
        )
        notes = self.folder / f"notes-{self.lives}.txt"
        errors = self.folder / "errors.txt"
        process = self._starts(notes, errors, closes=kind in ("closes", "ends"))
        begun = time.monotonic()
        if kind == "starts":
            _ends_within(process, self.random.uniform(0, 1.2 * self.start))
        else:
            _until(process, notes, b'"opened"')
            self.start = time.monotonic() - begun
        if kind == "writes":
            _ends_within(process, LONGEST if is_last else self.random.uniform(0, LONGEST))
        elif kind == "closes":
            _until(process, notes, b'"closing"')
            _ends_within(process, self.random.uniform(0, 0.1))
        elif kind == "ends":
            _ends_within(process, LONG)
        code = process.poll() or 0
        process.kill()
        process.wait()
        process.stdin.close()
        # A kill can leave half a line behind.
        whole = notes.read_bytes().split(b"\n")[:-1] if notes.exists() else []
        problems = list(self.notes.problems([json.loads(line) for line in whole]))
        text = errors.read_text(encoding="utf-8")
        if code != 0 or "Traceback" in text or " ERROR " in text:
            problems.append(f"it ended with {code}: {text[-2000:]}")
        self.harm(self.data)
        return [f"life {self.lives} of {self.folder.name}: {own}" for own in problems]

    def _starts(self, notes: Path, errors: Path, *, closes: bool) -> subprocess.Popen:
        said = {
            "notes": str(notes),
            "seed": self.random.getrandbits(32),
            "actions": self.random.randrange(60) if closes else None,
            "claims": self.claims,
            "disk": self.disk,
        }
        orders = self.folder / "orders.json"
        orders.write_text(json.dumps(said), encoding="utf-8")
        env = self.desk.env | {"ECRIT_TYPIST": str(orders)}
        if self.core is not None:
            env["ECRIT_CORE_FOR_TESTS"] = str(self.core.__file__)
        command = [sys.executable, "-m", "ecrit", "--data-folder", str(self.data), str(self.script)]
        with errors.open("wb") as stream:
            return subprocess.Popen(
                command,
                env=env,
                stdin=subprocess.PIPE,
                stdout=subprocess.DEVNULL,
                stderr=stream,
            )

    def lives_on(self, kills: int) -> list[str]:
        """The last life is a long one, so that whatever the kills have left is seen and undone."""
        lives = [self.lives_once() for _ in range(kills)] + [self.lives_once(is_last=True)]
        return [problem for life in lives for problem in life]


def _ends_within(process: subprocess.Popen, seconds: float) -> None:
    with contextlib.suppress(subprocess.TimeoutExpired):
        process.wait(seconds)


def _until(process: subprocess.Popen, notes: Path, word: bytes) -> None:
    """Waits until the typist has noted this down, or until the program has ended."""
    end = time.monotonic() + LONG
    while process.poll() is None and not (notes.exists() and word in notes.read_bytes()):
        assert time.monotonic() < end, word
        time.sleep(0.002)


def test_nothing_that_was_safe_is_lost_when_the_program_is_killed(desk, tmp_path: Path) -> None:
    print(f"ECRIT_SEED={SEED}")
    many = range(-(-ROUNDS // KILLS_EACH))
    writers = [Writer(tmp_path / f"writer-{n}", desk, SEED + n) for n in many]
    with ThreadPoolExecutor(AT_ONCE) as threads:
        lives = list(threads.map(lambda own: own.lives_on(KILLS_EACH), writers))
    counts = [own.notes.counts for own in writers]
    total = {name: sum(own[name] for own in counts) for name in counts[0]}
    print(f"{len(writers) * KILLS_EACH} times: {total}")
    problems = [problem for own in lives for problem in own]
    assert not problems, "\n".join(problems)
    # Otherwise this has looked at nothing.
    assert total["openings"] > ROUNDS / 2 and total["edits"] > ROUNDS * 20
    assert total["undone"] > ROUNDS and total["in flight"] < ROUNDS / 5


# The same look at a program or a disk that is made worse on purpose. It has to find that.


def _is_found(writer: Writer, *signs: str) -> None:
    found = []
    for _ in range(30):
        found += writer.lives_once()
        if any(sign in problem for problem in found for sign in signs):
            return
    pytest.fail(f"Nobody has noticed. What was found is {found}.")


def test_it_would_be_found_if_edits_were_called_safe_too_early(
    desk, tmp_path: Path, core_for_tests: ModuleType
) -> None:
    writer = Writer(tmp_path / "early", desk, SEED)
    writer.core, writer.disk, writer.claims = core_for_tests, "is slow", "handed_over"
    _is_found(writer, "were safe, and")


def test_it_would_be_found_if_the_last_writes_never_reached_the_system(desk, tmp_path) -> None:
    def cuts(data: Path) -> None:
        for wal in data.rglob("history-*.db-wal"):
            os.truncate(wal, wal.stat().st_size * 2 // 3)

    writer = Writer(tmp_path / "cut", desk, SEED)
    writer.harm = cuts
    _is_found(writer, "were safe, and")


def test_it_would_be_found_if_older_edits_were_gone(desk, tmp_path: Path) -> None:
    def deletes(data: Path) -> None:
        for file in data.rglob("history-*.db"):
            with sqlite3.connect(file) as history:
                history.execute("DELETE FROM records WHERE id % 7 = 3")
            history.close()

    writer = Writer(tmp_path / "gone", desk, SEED)
    writer.harm = deletes
    _is_found(writer, "does not lead to the file", "it told")
