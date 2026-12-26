# SPDX-License-Identifier: GPL-3.0-or-later
"""Which history belongs to a script file.

Every script that was opened has a folder of its own among the data of the app. The folder has a
random name. In it are the history and a small note, which says where the script is and what was in
it when it was last read.
"""

from __future__ import annotations

import json
import logging
import os
import re
import secrets
import unicodedata
from pathlib import Path
from typing import NamedTuple

from PySide6.QtCore import QIODevice, QLockFile, QSaveFile

log = logging.getLogger(__name__)

HISTORY = "history"
NOTE = "place.json"
LOCK = "lock"
LOCK_MS = 5_000
"""Another program has the lock for a few milliseconds. If that one hangs, the script opens without
a history."""
FORMAT = 1
_SHA256 = re.compile("[0-9a-f]{64}")
_HISTORY = re.compile("history(-[0-9a-f]+)?")
NOTHING = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
"""The hash of an empty file. Two of them have nothing in common."""


class Place(NamedTuple):
    folder: Path
    script: Path
    sha256: str
    """What was in the script when it was last read, as 64 hexadecimal characters."""
    name: str = HISTORY

    @property
    def history(self) -> Path:
        """The folder that `History` gets."""
        return self.folder / self.name


class Match(NamedTuple):
    """What there is for a script."""

    place: Place | None
    moved_from: Path | None = None
    """Where the script was before, if it has been moved since it was last read."""
    alike: tuple[Path, ...] = ()
    """Where scripts with the same words were that are gone. This may be one of them, or not, so
    their changes are left alone."""
    unknown: tuple[Path, ...] = ()
    """Folders with a history of which nobody can say any more to which script it belongs."""


def find(root: Path, script: Path, sha256: str | None) -> Match:
    """Looks for the history of a script by where it is, and then by what is in it.

    A script that is somewhere else now has been moved if nothing is left at the old place. If
    there is, or nobody can say, this is a copy, and a copy has a history of its own. `sha256` is
    `None` if the script cannot be read.
    """
    places, unreadable = _all(root)
    if (place := _of(script, sha256, places)) is not None:
        return Match(place)
    gone = [place for place in places if place.sha256 == sha256 and _is_gone(place.script)]
    if sha256 == NOTHING:
        gone = []
    if len(gone) == 1:
        return Match(gone[0], moved_from=gone[0].script)
    return Match(None, alike=tuple(place.script for place in gone), unknown=tuple(unreadable))


def begin(root: Path, script: Path, sha256: str) -> Place:
    """Makes the folder for a script that has none. If another program has done that in the
    meantime, it is that one, because of two only one would ever be found again."""
    # What is in there is nobody else's business on this computer.
    root.mkdir(mode=0o700, parents=True, exist_ok=True)
    lock = QLockFile(str(root / LOCK))
    if not lock.tryLock(LOCK_MS):
        raise OSError(0, f"cannot lock the folder with the histories: {lock.error().name}")
    try:
        if (place := _of(script, sha256, _all(root)[0])) is not None:
            return place
        place = Place(root / secrets.token_hex(16), script, sha256)
        place.folder.mkdir()
        return write_down(place)
    finally:
        lock.unlock()


def begin_again(place: Place, sha256: str) -> Place:
    """The script gets a new history, beside the one that it had."""
    return write_down(place._replace(sha256=sha256, name=f"{HISTORY}-{secrets.token_hex(4)}"))


def write_down(place: Place) -> Place:
    """Replaces the note as a whole, so that there is always either the old one or the new one."""
    note = {
        "format": FORMAT,
        "script": str(place.script),
        "sha256": place.sha256,
        "history": place.name,
    }
    text = json.dumps(note, indent=1).encode()
    file = QSaveFile(str(place.folder / NOTE))
    is_open = file.open(QIODevice.OpenModeFlag.WriteOnly)
    if not (is_open and file.write(text) == len(text) and file.commit()):
        raise OSError(0, file.errorString())
    return place


def _of(script: Path, sha256: str | None, places: list[Place]) -> Place | None:
    """The one that belongs to this very file, also if it has several names."""
    for place in places:
        if place.script == script:
            return place
    for place in places:
        # Only these are looked at on the disk. One of the others may be on a drive that hangs.
        looks_alike = place.sha256 == sha256 or _plain(place.script) == _plain(script)
        if looks_alike and _is_same(place.script, script):
            return place
    return None


def look_after(place: Place) -> None:
    """Writes the note again if it is gone. If somebody deletes the folder while the script is open,
    the history makes a new one by itself, but without the note nobody would find it."""
    if not (place.folder / NOTE).exists():
        log.warning("The note in %s was gone.", place.folder)
        write_down(place)


def _all(root: Path) -> tuple[list[Place], list[Path]]:
    """Every place, always in the same order, and the folders with a history that has no note."""
    places, unreadable = [], []
    try:
        folders = sorted(Path(entry.path) for entry in os.scandir(root))
    except FileNotFoundError:
        return [], []
    for folder in folders:
        try:
            places.append(_read(folder))
        except (OSError, ValueError) as error:
            if any(folder.glob(f"{HISTORY}*")):
                log.warning("The note in %s cannot be read: %s", folder, error)
                unreadable.append(folder)
            # Otherwise the app ended while it made the folder, and nothing is in it.
    return places, unreadable


def _read(folder: Path) -> Place:
    note = json.loads((folder / NOTE).read_bytes())
    if not isinstance(note, dict) or note.get("format") != FORMAT:
        raise ValueError("another format")
    script, sha256, name = (note.get(key) for key in ("script", "sha256", "history"))
    if not (isinstance(script, str) and isinstance(sha256, str) and isinstance(name, str)):
        raise ValueError("something is missing")
    if not (script and _SHA256.fullmatch(sha256) and _HISTORY.fullmatch(name)):
        raise ValueError("something is not what it should be")
    return Place(folder, Path(script), sha256, name)


def _plain(script: Path) -> str:
    """The name without what some file systems make no difference between."""
    return unicodedata.normalize("NFC", script.name).casefold()


def _is_same(one: Path, other: Path) -> bool:
    try:
        return os.path.samefile(one, other)
    except OSError:
        return False


def _is_gone(script: Path) -> bool:
    """Whether there is certainly nothing any more. A drive that refuses to say is no such case."""
    try:
        script.lstat()
    except (FileNotFoundError, NotADirectoryError):
        return True
    except OSError:
        return False
    return False
