# SPDX-License-Identifier: GPL-3.0-or-later
"""Starts the real program in a process of its own, with folders of its own."""

import json
import os
import queue
import re
import subprocess
import sys
import threading
import time
from collections.abc import Callable, Iterator, Sequence
from pathlib import Path
from types import ModuleType

import pytest

DRIVER = Path(__file__).resolve().parent / "driver"
LONG = 60  # Seconds. Only a test that fails waits for so long, and only if nobody answers.
STILL = 20
"""If the window shows the same for so many seconds, nothing more will come. The window itself tries
ten times for a second to close, and that is the longest that it stands still."""
MISTAKES = re.compile(r"^ +((?:Type|Name|Attribute|UnboundLocal)Error)\b", re.MULTILINE)
"""Nobody who writes makes these. In the log each stands on a line of its own."""
# Qt says this on the platform without a screen: the first for every window, the second on a Mac,
# where the font that this platform takes for the usual one does not exist. Any other font that is
# missing counts.
CHATTER = re.compile(
    r"This plugin does not support propagateSizeHints\(\)"
    r"|qt\.qpa\.fonts: Populating font family aliases took \d+ ms\. "
    r'Replace uses of missing font family "Sans Serif" with one that exists to avoid this cost\. ?'
)
# What leads to the data, the settings or the desktop of whoever runs the tests.
PRIVATE = ("DISPLAY", "WAYLAND_DISPLAY", "DBUS_SESSION_BUS_ADDRESS", "XDG_RUNTIME_DIR")


class Program:
    """The program while it runs. `sees` is what its window showed last."""

    def __init__(self, command: list[str], env: dict[str, str], errors: Path, at: Path) -> None:
        """`at` is the folder that it is started in."""
        self._errors = errors
        self.may_err = False
        """Whether Écrit itself may make a mistake. Only a test that asked for one says so."""
        with errors.open("wb") as stream:
            self.process = subprocess.Popen(
                command,
                env=env,
                cwd=at,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=stream,
            )
        self._answers: queue.Queue[bytes] = queue.Queue()
        threading.Thread(target=self._listen, daemon=True).start()
        self.sees = self._answer()

    def _listen(self) -> None:
        for line in self.process.stdout:
            self._answers.put(line)
        self._answers.put(b"")

    def _answer(self) -> dict:
        try:
            line = self._answers.get(timeout=LONG)
        except queue.Empty:
            pytest.fail(f"The program does not answer. {self.said}")
        assert line, f"The program has ended. {self.said}"
        answer = json.loads(line)
        assert self.may_err or answer["mistake"] is None, answer["mistake"]
        return answer

    @property
    def said(self) -> str:
        """What it has written for whoever started it from a terminal."""
        lines = self._errors.read_text(encoding="utf-8").splitlines()
        return "\n".join(line for line in lines if not CHATTER.fullmatch(line))

    def _ask(self, do: str, **more: object) -> dict:
        self.process.stdin.write(json.dumps({"do": do, **more}).encode() + b"\n")
        self.process.stdin.flush()
        self.sees = self._answer()
        return self.sees

    def looks(self) -> dict:
        return self._ask("look")

    def types(self, text: str) -> dict:
        return self._ask("type", text=text)

    def presses(self, *keys: str) -> dict:
        return self._ask("press", keys=keys)

    def repeats(self, keys: str) -> dict:
        """Presses the same until the page does not change any more."""
        before = None
        while before != self.sees["page"]:
            before = self.sees["page"]
            self.presses(keys)
        return self.sees

    def clicks(self, name: str) -> dict:
        return self._ask("click", name=name)

    def menus(self) -> dict:
        """What stands in every menu, by its name."""
        return self._ask("menus")

    def chooses(self, menu: str, entry: str, *, with_mouse: bool = False) -> dict:
        return self._ask("choose", menu=menu, entry=entry, with_mouse=with_mouse)

    def resizes(self, width: int, height: int) -> dict:
        return self._ask("resize", width=width, height=height)

    def moves(self, x: int, y: int) -> dict:
        return self._ask("move", x=x, y=y)

    def clicks_scene(self, row: int) -> dict:
        return self._ask("click_row", of="scenes", row=row)

    def clicks_document(self, row: int) -> dict:
        """The script is the first."""
        return self._ask("click_row", of="documents", row=row)

    def disk(self, does: str) -> dict:
        return self._ask("disk", does=does)

    def is_impatient(self) -> dict:
        """The window makes one attempt to close, and not ten of a second each."""
        return self._ask("attempts", count=1)

    def core_breaks(self) -> dict:
        """At the next edit."""
        return self._ask("break")

    def mistake_in(self, where: str) -> dict:
        """From now on that part of the program fails, with words of the script in the mistake."""
        self.may_err = True
        return self._ask("plant", where=where)

    def counting_takes(self, seconds: float) -> dict:
        return self._ask("slow_count", seconds=seconds)

    def times_keys(self, text: str) -> dict:
        """Types quickly. The answer also says how long the slowest key took."""
        return self._ask("time_keys", text=text)

    def until(self, what: str, is_so: Callable[[dict], bool], still: float = STILL) -> dict:
        """Looks until it is so, or until nothing has changed for `still` seconds."""
        before, since = None, time.monotonic()
        while not is_so(self.looks()):
            now = time.monotonic()
            if self.sees != before:
                before, since = self.sees, now
            assert now - since < still, f"never: {what}. {self.sees}"
        return self.sees

    def closes(self) -> None:
        """Closes the window, and the program ends with that."""
        self.disappears()
        self.ends()

    def disappears(self) -> None:
        """Closes the window. The program behind it may still be busy."""
        assert not self._ask("close")["is_open"], self.sees

    def stays_open(self) -> dict:
        assert self._ask("close")["is_open"]
        return self.sees

    def ends(self) -> None:
        self._answer()  # The last word, with a mistake if there was one.
        assert self.process.wait(LONG) == 0
        assert "Traceback" not in self.said

    def is_killed(self) -> None:
        self.process.kill()
        self.process.wait(LONG)
        assert "Traceback" not in self.said


class Desk:
    """A computer with the program on it, and one script."""

    def __init__(self, folder: Path, cache: Path) -> None:
        self.home = folder / "home"
        self.home.mkdir()
        self.data = folder / "data"
        self.script = folder / "Low Water.fountain"
        self.script.write_bytes(b"Title: Low Water\r\n\r\nINT. HUT - DAY\r\n\r\nRain.\r\n")
        self.programs: list[Program] = []
        self.env = {name: value for name, value in os.environ.items() if name not in PRIVATE}
        self.env |= {
            "HOME": str(self.home),
            "USERPROFILE": str(self.home),
            "XDG_DATA_HOME": str(self.home / "data"),
            "XDG_CONFIG_HOME": str(self.home / "config"),
            "XDG_STATE_HOME": str(self.home / "state"),
            "XDG_CACHE_HOME": str(cache),
            "PYTHONPATH": str(DRIVER),
            "PYTHONIOENCODING": "utf-8",
            "QT_QPA_PLATFORM": os.environ["QT_QPA_PLATFORM"],
            "ECRIT_STRICT": "1",
        }

    def starts(
        self,
        script: Path | None = None,
        *,
        options: Sequence[str] | None = None,
        core: ModuleType | None = None,
        screens: Sequence[tuple[int, int, int, int]] = (),
    ) -> Program:
        """The screens are given as x, y, width and height. The script has to be named with its
        whole path."""
        env = self.env | ({"ECRIT_CORE_FOR_TESTS": str(core.__file__)} if core else {})
        at = Path.cwd()
        if screens:
            # A colon would end the name for Qt, so it cannot be that of a file on another drive.
            at = self.home
            env["QT_QPA_PLATFORM"] = f"offscreen:configfile={self._written_down(screens)}"
        if options is None:
            options = ("--data-folder", str(self.data))
        command = [sys.executable, "-m", "ecrit", *options, str(script or self.script)]
        errors = self.home / f"errors-{len(self.programs)}.txt"
        program = Program(command, env, errors, at)
        self.programs.append(program)
        return program

    def _written_down(self, screens: Sequence[tuple[int, int, int, int]]) -> str:
        names = ("x", "y", "width", "height")
        as_usual = {"logicalDpi": 96, "logicalBaseDpi": 96, "dpr": 1}
        file = "screens.json"
        all_ = [
            {"name": f"screen {n}"} | dict(zip(names, own, strict=True)) | as_usual
            for n, own in enumerate(screens)
        ]
        (self.home / file).write_text(json.dumps({"screens": all_}), encoding="utf-8")
        return file


@pytest.fixture(scope="session")
def cache(tmp_path_factory: pytest.TempPathFactory) -> Path:
    """The system looks through all fonts once, and not again for every start."""
    return tmp_path_factory.mktemp("cache")


@pytest.fixture
def desk(tmp_path: Path, cache: Path) -> Iterator[Desk]:
    desk = Desk(tmp_path, cache)
    yield desk
    for program in desk.programs:
        if program.process.poll() is None:
            program.process.kill()
            program.process.wait(LONG)
    log = desk.data / "ecrit.log"
    if log.exists():
        # The program goes on after a mistake, and may do the right thing by chance.
        assert not MISTAKES.findall(log.read_text("utf-8"))
