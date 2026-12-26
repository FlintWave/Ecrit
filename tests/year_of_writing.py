# SPDX-License-Identifier: GPL-3.0-or-later
"""Writes for a year with the real core and the real history, and measures what became of it.

Somebody opens the same script again and again, and types letter by letter in it, in its title and
in a dozen plan documents. They correct, split, paste, cut and undo. The script begins with about
120 pages and stays that long. Then a process of its own opens it, undoes everything back to the
file, and brings it all back. At last the real program opens it, next to one of the same length that
nobody has written in yet. This takes some minutes, and is started by hand:

    python tests/year_of_writing.py FOLDER [EDITS]
"""

import contextlib
import json
import math
import os
import random
import sqlite3
import subprocess
import sys
import time
from collections.abc import Iterator
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))

from ecrit._core import CoreRefusal, Project, is_debug_build, read_fountain  # noqa: E402
from ecrit.app.opening import Opened, open_script  # noqa: E402

SESSION = 5_000
"""Edits from opening the script until it is closed. A year has about 300 of these."""
LONGEST = 4_200
"""Paragraphs, which is about 120 pages."""
PLAN = 12
COMMON = """
the a and of to in she he it was is that her his on at with for as by not but from had
they you were this have all one there when up out into over then no light lamp door
night morning harbor sea stairs window glass hand voice face water rain wind letter
kitchen street car coat phone table chair bed looks turns walks stops waits opens
closes holds takes puts sits stands runs hears sees says knows thinks wants leaves
comes goes slowly again never always almost still here nothing something nobody
everyone old new cold warm dark bright small long quiet loud alone together behind
between under above across Mara Jonas Inès Officer Brandt Doctor yes what why how who
where don’t can’t isn’t I’m you’re we’ll they’ve didn’t
"""
WORDS = COMMON.split()
KINDS = ("scene_heading", "action", "action", "character", "dialogue", "dialogue", "parenthetical")
SCENE = (
    "INT. HUT {n} - NIGHT\n\nThe lamp turns. Mara counts the seconds between flashes, lips moving, "
    "one hand flat against the cold glass.\n\nMARA\nNine. It was always nine. Who’s been up here?"
    "\n\nNobody answers.\n\n"
)
START = ("Title: Low Water\n\n" + "".join(SCENE.format(n=n) for n in range(800))).encode()


class Typist:
    """What somebody does at the keyboard. Letters come one at a time, and all else as one edit."""

    def __init__(self, seed: int) -> None:
        self.random = random.Random(seed)
        self.now = 0
        self.made = 0

    def takes(self, opened: Opened) -> None:
        self.project = opened.project
        self.goes_to(self.project.draft)

    def goes_to(self, part: str) -> None:
        self.part = part
        self.goes_somewhere()

    def goes_somewhere(self) -> None:
        paras = self.project.snapshot(self.part).paragraphs()
        self.is_long = len(paras) > LONGEST
        # Whoever writes is mostly near the end, and whoever corrects is anywhere.
        row = len(paras) - 1 if self.random.random() < 0.3 else self.random.randrange(len(paras))
        self.para, _, text = paras[row]
        self.at = self.length = len(text)
        if self.random.random() < 0.4:
            self.at = self.random.randrange(len(text) + 1)
        self.project.end_step()

    @property
    def here(self) -> tuple[str, int]:
        return self.para, self.at

    def sentence(self, words: int) -> str:
        # Some words are far more common than others.
        weights = [1 / n for n in range(1, len(WORDS) + 1)]
        said = " ".join(self.random.choices(WORDS, weights, k=words))
        return f"{said}. " if self.random.random() < 0.3 else f"{said} "

    def replaces(self, start: tuple[str, int], text: str, origin: str) -> None:
        here = self.here
        self.project.replace(self.part, start, here, text, origin, self.now, here, here)
        self.made += 1
        self.at = start[1] + len(text)
        self.length += len(text) - (here[1] - start[1])

    def acts(self) -> None:
        self.now += 10_000
        try:
            self.does_something(self.random.random())
        except CoreRefusal:  # Such as undo when there is nothing to undo.
            self.goes_somewhere()

    def does_something(self, what: float) -> None:
        project, here = self.project, self.here
        if self.is_long:
            self.cuts(self.random.randrange(20, 200))
        elif what < 0.70:
            for letter in self.sentence(self.random.randrange(1, 14)):
                self.now += self.random.randrange(40, 240)
                self.replaces(self.here, letter, "typing")
        elif what < 0.80:
            for _ in range(min(self.at, self.random.randrange(1, 9))):
                self.now += self.random.randrange(40, 240)
                self.replaces((self.para, self.at - 1), "", "typing")
        elif what < 0.88:
            kind = self.random.choice(KINDS)
            outcome = project.split(self.part, here, kind, self.now, here, here)
            self.made += 1
            _, _, (self.para, _) = outcome.selection
            self.at = 0
            self.length = len(project.text(self.part, self.para))
        elif what < 0.93:
            self.goes_somewhere()
        elif what < 0.94:
            self.replaces(here, self.sentence(self.random.randrange(5, 60)), "paste")
        elif what < 0.95:
            kind = self.random.choice(KINDS)
            project.change_kind(self.part, [self.para], kind, self.now, here, here)
            self.made += 1
        elif what < 0.96:
            self.cuts(self.random.randrange(1, 4))
        elif what < 0.975:
            for _ in range(self.random.randrange(1, 8)):
                self.undoes(project.undo)
            if self.random.random() < 0.5:
                self.undoes(project.redo)
        elif what < 0.98:
            title = " ".join(self.random.choices(WORDS, k=3))
            for n in range(1, len(title) + 1):
                self.now += self.random.randrange(40, 240)
                spot = self.part, here, here
                project.set_title(self.part, title[:n], "typing", self.now, spot)
                self.made += 1
        elif what < 0.985 and len(project.plan()) < PLAN:
            outcome = project.add_plan_document(self.now, (self.part, here, here))
            self.made += 1
            self.goes_to(outcome.changes[0][0])
        else:
            plan = [part for part, _ in project.plan()]
            is_script = not plan or self.random.random() < 0.7
            self.goes_to(project.draft if is_script else self.random.choice(plan))

    def undoes(self, step) -> None:
        spot = step(self.now).selection
        self.made += 1
        self.part = spot[0] if spot is not None else self.part
        self.goes_somewhere()

    def cuts(self, count: int) -> None:
        """Takes so many paragraphs out, as somebody does who throws a scene away."""
        paras = self.project.snapshot(self.part).paragraphs()
        first = self.random.randrange(max(1, len(paras) - count))
        last = min(first + count, len(paras) - 1)
        (start, *_), (end, *_) = paras[first], paras[last]
        here = self.here
        self.project.replace(self.part, (start, 0), (end, 0), "", "menu", self.now, here, here)
        self.made += 1
        self.goes_somewhere()


def opens(folder: Path) -> Opened:
    opened = open_script(folder / "Low Water.fountain", folder / "data" / "histories", lambda: None)
    assert opened.history is not None, opened.why_not
    return opened


def writes(folder: Path, edits: int) -> None:
    typist, begun, longest = Typist(1), time.perf_counter(), 0.0
    sessions = 0
    while typist.made < edits:
        opened = opens(folder)
        typist.takes(opened)
        goal = min(edits, typist.made + SESSION)
        while typist.made < goal:
            typist.acts()
            # Nobody types faster than the disk writes, except in here.
            while (now := opened.history.standing()).handed_over - now.committed > 1_000:
                time.sleep(0.001)
        start = time.perf_counter()
        opened.history.close(limit_ms=60_000)
        longest = max(longest, time.perf_counter() - start)
        sessions += 1
        if sessions % 30 == 0:
            print(f"{typist.made:>9} edits, {size(folder) / 1e6:6.1f} MB", flush=True)
    taken = time.perf_counter() - begun
    print(f"{typist.made} edits in {sessions} sessions, written in {taken:.0f} s")
    print(f"closing took {longest * 1e3:.0f} ms at most, memory at most {peak():.0f} MB")


def size(folder: Path) -> int:
    return sum(file.stat().st_size for file in folder.rglob("*") if file.is_file())


def peak(process: int | str = "self") -> float:
    """The most memory in MB that it had so far. `getrusage` would count that of its parent too."""
    status = Path(f"/proc/{process}/status").read_text("utf-8")
    return (
        int(next(line for line in status.splitlines() if line.startswith("VmHWM")).split()[1])
        / 1024
    )


def fills(folder: Path) -> Iterator[str]:
    """What takes the room in the history."""
    [file] = (folder / "data").rglob("history-*.db")
    with contextlib.closing(sqlite3.connect(file)) as database:
        for table in ("packs", "copies", "points"):
            asked = f"SELECT count(*), sum(length(data)) FROM {table}"
            count, length = database.execute(asked).fetchone()
            yield f"{length / 1e6:8.2f} MB  {count} {table}"


def forgets(folder: Path) -> None:
    """The files have to come from the disk again, and not from the memory of the system."""
    for file in folder.rglob("*"):
        if file.is_file():
            with file.open("rb") as stream:
                os.fsync(stream.fileno())
                os.posix_fadvise(stream.fileno(), 0, 0, os.POSIX_FADV_DONTNEED)


def refused(step) -> str | None:
    """Makes one step, or gives the reason why there is none now."""
    try:
        step(1)
    except CoreRefusal as refusal:
        return refusal.reason
    return None


def looks(folder: Path, is_all: bool) -> None:
    """In a process of its own: how long opening takes, and the first undo. With `is_all` also all
    the others, and how much memory that is."""
    before = peak()

    def timed(what) -> tuple[float, object]:
        start = time.perf_counter()
        result = what()
        return (time.perf_counter() - start) * 1e3, result

    taken, opened = timed(lambda: opens(folder))
    project, history = opened.project, opened.history
    memory = peak() - before
    edits = history.standing().handed_over
    said = {"edits": edits, "open_ms": round(taken, 1), "open_mb": round(memory, 1)}
    first, why = timed(lambda: refused(project.undo))
    assert why is None, why
    assert refused(project.redo) is None
    said["first_undo_ms"] = round(first, 2)
    if is_all:
        said |= goes_back(project, before)
    found = history.found()
    said["is_whole"] = not (found.lost or found.older or found.missing or found.damaged)
    print(json.dumps(said))
    history.close(limit_ms=60_000)


def goes_back(project: Project, before: float) -> dict[str, object]:
    """Undoes the whole year, and does it again."""
    paras, documents = project.snapshot(project.draft).paragraphs(), len(project.plan())

    def steps(step, most: float) -> list[float]:
        """Goes as far as it goes. Where the older steps are still being read, it waits for them."""
        taken = []
        while len(taken) < most:
            start = time.perf_counter()
            while (why := refused(step)) == "not_yet":
                time.sleep(0.0002)
            if why == "nothing":
                return taken
            assert why is None, why
            taken.append((time.perf_counter() - start) * 1e3)
        return taken

    file = [text for _, _, text in read_fountain(START).paragraphs]
    undone = steps(project.undo, math.inf)
    first = [text for _, _, text in project.snapshot(project.draft).paragraphs()]
    # No further, because the program had undone something before.
    redone = steps(project.redo, len(undone))
    return {
        "paragraphs": len(paras),
        "documents": documents,
        "steps": len(undone),
        "slowest_undo_ms": round(max(undone), 1),
        "all_undone_s": round(sum(undone) / 1e3, 1),
        "slowest_redo_ms": round(max(redone), 1),
        "is_undone_to_the_file": first == file,
        "is_back": project.snapshot(project.draft).paragraphs() == paras
        and len(project.plan()) == documents,
        "all_undone_mb": round(peak() - before, 1),
    }


def shows(folder: Path) -> None:
    """The real program with this script, and with the same one as it was in the beginning."""
    screen = os.path.relpath(Path(__file__).with_name("screen.json"))
    os.environ["QT_QPA_PLATFORM"] = f"offscreen:configfile={screen}"
    sys.path.insert(0, str(Path(__file__).with_name("program")))
    from conftest import Desk

    for name in ("new", "new", "a year old"):  # The first one only gets the program into memory.
        place = folder / f"desk {time.time_ns()}"
        place.mkdir()
        desk = Desk(place, folder / "cache")
        if name == "new":
            desk.script.write_bytes(START)
        else:
            desk.script, desk.data = folder / "Low Water.fountain", folder / "data"
        start = time.perf_counter()
        writer = desk.starts()
        started = (time.perf_counter() - start) * 1e3
        slowest = writer.times_keys("She waits for the light. ")["slowest"]
        before, start = writer.sees["page"], time.perf_counter()
        writer.presses("Undo")
        undone = (time.perf_counter() - start) * 1e3
        assert writer.sees["page"] != before
        most = peak(writer.process.pid)
        print(
            f"the program, {name}: {started:.0f} ms until somebody can write, {slowest:.1f} ms for "
            f"the slowest key, {undone:.0f} ms for undo and an answer, {most:.0f} MB at most"
        )
        writer.closes()


def main() -> None:
    match sys.argv[1:]:
        case ["--look" | "--look-at-all" as how, folder]:
            looks(Path(folder), how == "--look-at-all")
            return
        case [folder, *rest]:
            folder = Path(folder)
        case _:
            sys.exit(__doc__)
    if is_debug_build():
        sys.exit("The core has to be a release build.")
    folder.mkdir()
    (folder / "Low Water.fountain").write_bytes(START)
    writes(folder, int(rest[0]) if rest else 1_500_000)
    for file in sorted((folder / "data").rglob("*")):
        if file.is_file():
            print(f"{file.stat().st_size / 1e6:8.2f} MB  {file.relative_to(folder)}")
    print(*fills(folder), sep="\n")
    forgets(folder)
    for state in ("from the disk", "from memory"):
        print(state, flush=True)
        subprocess.run([sys.executable, __file__, "--look", str(folder)], check=True)
    shows(folder)
    # Last, because that is as many edits as in some weeks.
    subprocess.run([sys.executable, __file__, "--look-at-all", str(folder)], check=True)


if __name__ == "__main__":
    main()
