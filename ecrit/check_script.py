# SPDX-License-Identifier: GPL-3.0-or-later
"""`python -m ecrit --check-script`: whether a script comes back as it was after being opened and
saved. Nothing is written to any file, and Qt is not needed."""

from __future__ import annotations

import os
import re
import stat
from collections.abc import Callable, Iterator, Sequence
from pathlib import Path
from typing import TYPE_CHECKING

from ecrit._core import CoreRefusal, Project, TextLook, read_fountain, write_fountain

if TYPE_CHECKING:
    from ecrit._core import Snapshot

SUFFIXES = (".fountain", ".txt")
_LINE_END = re.compile(rb"\r\n|\r|\n")
_PIECE = 1 << 20


def run(paths: Sequence[str]) -> int:
    """Prints a line for each file. 0 if every one comes back, and 1 otherwise."""
    all_back = True
    for given in map(Path, paths):
        locked: list[OSError] = []
        files = list(_scripts(given, locked.append)) if given.is_dir() else [given]
        for error in locked:  # What is in there was not looked at.
            _say(Path(error.filename), f"cannot be read: {error.strerror}")
            all_back = False
        if not files and not locked:
            _say(given, "holds no .fountain or .txt file")
            all_back = False
        for path in files:
            found = _check(path)
            _say(path, found or "comes back unchanged")
            all_back = all_back and not found
    return 0 if all_back else 1


def read_file(path: Path) -> bytes:
    """What is in a file, opened for reading only. Where the system allows it, not even the time of
    the last read changes. Anything but a file is refused, as a pipe would be waited for.

    A script can have any size. What is no text is refused with `CoreRefusal` as soon as that can be
    seen, so a film that was picked by mistake is not read to its end."""
    if not stat.S_ISREG(path.stat().st_mode):
        raise OSError(0, "Not a file")
    flags = os.O_RDONLY | getattr(os, "O_BINARY", 0)
    try:
        handle = os.open(path, flags | getattr(os, "O_NOATIME", 0))
    except PermissionError:  # Only the owner of a file may leave that time alone.
        handle = os.open(path, flags)
    look, pieces = TextLook(), []
    with open(handle, "rb") as file:
        while piece := file.read(_PIECE):
            look.take(piece)
            pieces.append(piece)
    return b"".join(pieces)


def _say(path: Path, words: str) -> None:
    # A name that is no text on this system must not stop the report.
    name = str(path).encode("utf-8", "backslashreplace").decode()
    print(f"{name}: {words}")


def _scripts(folder: Path, failed: Callable[[OSError], None]) -> Iterator[Path]:
    """Every script in a folder and below it, by name. Links that lead out of it are left alone."""
    root = folder.resolve()
    found = []
    for here, _, names in os.walk(folder, onerror=failed):  # Linked folders are not entered.
        for name in names:
            path = Path(here, name)
            is_script = path.suffix.lower() in SUFFIXES and path.is_file()
            if is_script and (not path.is_symlink() or path.resolve().is_relative_to(root)):
                found.append(path)
    yield from sorted(found)


def _check(path: Path) -> str | None:
    """What does not come back, in words, or `None`."""
    try:
        data = read_file(path)
        script = read_fountain(data)
    except OSError as error:
        return f"cannot be read: {error.strerror}"
    except CoreRefusal as refusal:
        return str(refusal)

    project = Project(script.paragraphs, script.fields)
    draft = project.draft
    file = write_fountain(project.snapshot(draft), script.source).file
    if file != data:
        return f"saved as it is, it differs at line {_first_difference(data, file)}"

    # One word at the end of the longest action. A word at the end of another kind can change what
    # it is, a parenthetical for one, and that is no fault of the file.
    paras = project.snapshot(draft).paragraphs()
    actions = [(para, text) for para, kind, text in paras if kind == "action"]
    if not actions:
        return None
    para, text = max(actions, key=lambda action: len(action[1]))
    end = para, len(text.encode("utf-16-le")) // 2
    project.replace(draft, end, end, " word" if text else "word", "typing", 0, end, end)
    project.undo(0)
    file = write_fountain(project.snapshot(draft), script.source).file
    if file != data:
        return f"after an edit is undone, it differs at line {_first_difference(data, file)}"

    project.redo(0)
    saved = project.snapshot(draft)
    file = write_fountain(saved, script.source).file
    return _misread(saved, file)


def _misread(saved: Snapshot, file: bytes) -> str | None:
    """Whether what was saved reads as another script than the one that was saved."""
    ours = [(kind, text) for _, kind, text in saved.paragraphs()]
    theirs = [(kind, text) for _, kind, text in read_fountain(file).paragraphs]
    if ours == theirs:
        return None
    same = 0
    while same < min(len(ours), len(theirs)) and ours[same] == theirs[same]:
        same += 1
    line = _line_of(file, theirs, same)
    return f"after an edit, what is saved at line {line} is not what was written"


def _line_of(file: bytes, paras: Sequence[tuple[str, str]], row: int) -> int:
    """The line where a paragraph that was read from a file starts, or where the file ends."""
    at = after = 0
    for _, text in paras[: row + 1]:
        words = text.split("\u2028")[0].encode()
        found = file.find(words, after)
        if words and found >= 0:
            at, after = found, found + len(words)
    if row >= len(paras):
        at = len(file.rstrip())
    return len(_LINE_END.findall(file[:at])) + 1


def _first_difference(data: bytes, file: bytes) -> int:
    """The first line in which two files differ."""
    shorter = min(len(data), len(file))
    same = next((at for at in range(shorter) if data[at] != file[at]), shorter)
    return len(_LINE_END.findall(data[:same])) + 1
