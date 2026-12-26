# SPDX-License-Identifier: GPL-3.0-or-later
"""Which history belongs to a script file.

Every script that was opened has a folder of its own among the data of the app. The folder has a
random name. In it are the history and a small note, which says where the script is, what was in it
when it was last read, and what else is needed to tell the writer of changes that they may miss.
"""

from __future__ import annotations

import json
import logging
import os
import re
import secrets
import time
import unicodedata
from collections.abc import Iterable
from pathlib import Path
from threading import Thread
from typing import NamedTuple

from PySide6.QtCore import QIODevice, QLockFile, QSaveFile

from ecrit._core import History, HistoryFault, edits_on_disk

log = logging.getLogger(__name__)

HISTORY = "history"
NOTE = "place.json"
LOCK = "lock"
LOCK_MS = 5_000
"""Another program has the lock for a few milliseconds. If that one hangs, the script opens without
a history."""
PATIENCE = 1.0
"""So many seconds the opening of a script waits at most for drives with other scripts. It is less
than `LOCK_MS`, or another window could end up without a history because of such a drive."""
CLOSING_MS = 1_000
"""So long it waits for another window that is just closing one of the other histories."""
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
    names: tuple[str, ...] = ()
    """Where the script was before, and the other names under which it was opened."""
    is_new: bool = False
    """This is a new history, and changes that are kept elsewhere may belong to the script. That is
    looked for at every opening until nothing is left that the writer does not know."""
    told: tuple[str, ...] = ()
    """The folders of the histories of which the writer knows."""

    @property
    def history(self) -> Path:
        """The folder that `History` gets."""
        return self.folder / self.name


class Match(NamedTuple):
    """What there is for a script."""

    place: Place | None
    moved_from: Path | None = None
    """Where the script was before, if it has been moved since it was last read."""


class Others(NamedTuple):
    """Other histories with changes that may belong to a script."""

    places: tuple[Place, ...] = ()
    is_all: bool = True
    """If not, a drive has not answered, or another window has only just begun to write."""


class Answer(NamedTuple):
    """What is at the place of another script now."""

    is_gone: bool
    is_same: bool
    """It is the script that is being opened, under another name."""


class Drives:
    """Asks what is at the places of other scripts, while one script is opened.

    One of them may be on a drive that does not answer any more, and nobody can take back such a
    question. So threads of their own ask, one for each folder, and nobody waits for them longer
    than `PATIENCE`. A place is asked about only once, so nobody waits again for the same drive.
    """

    def __init__(self, script: Path) -> None:
        self._script = script
        self._answers: dict[Path, Answer] = {}
        self._asking: dict[Path, Thread] = {}
        self._until = 0.0

    def ask(self, places: Iterable[Place]) -> None:
        """Nobody waits here."""
        beside: dict[Path, list[Place]] = {}
        for place in places:
            if place.folder not in self._asking:
                beside.setdefault(place.script.parent, []).append(place)
        for own in beside.values():
            thread = Thread(target=self._look, args=(own,), daemon=True)
            self._asking |= dict.fromkeys((place.folder for place in own), thread)
            thread.start()
        if beside:
            self._until = time.monotonic() + PATIENCE

    def answers(self, places: Iterable[Place]) -> list[Answer | None]:
        """For each of them, or `None` if there is no answer in time."""
        places = list(places)
        self.ask(places)
        for thread in {self._asking[place.folder] for place in places}:
            thread.join(max(0, self._until - time.monotonic()))
        return [self._answers.get(place.folder) for place in places]

    def _look(self, places: list[Place]) -> None:
        for place in places:
            is_same = _is_same(place.script, self._script)
            self._answers[place.folder] = Answer(_is_gone(place.script), is_same)


def find(root: Path, script: Path, sha256: str | None, drives: Drives | None = None) -> Match:
    """Looks for the history of a script by where it is, and then by what is in it.

    A script that is somewhere else now has been moved if nothing is left at the old place. If
    there is, or nobody can say, this is a copy, and a copy has a history of its own. That is so
    too if several may be the one that was moved. `sha256` is `None` if there is no such script.
    """
    places, _ = _all(root)
    drives = drives or Drives(script)
    if (place := _of(script, sha256, places, drives)) is not None:
        return Match(place)
    if sha256 not in (None, NOTHING):
        alike = [place for place in places if place.sha256 == sha256]
        answers = drives.answers(alike)
        both = zip(alike, answers, strict=True)
        gone = [place for place, answer in both if answer and answer.is_gone]
        if len(gone) == 1 and None not in answers:
            return Match(gone[0], moved_from=gone[0].script)
    return Match(None)


def others(root: Path, place: Place, opened: Path, drives: Drives | None = None) -> Others:
    """The other histories with changes of the writer that may belong to this script, those first
    that are more likely to. Nobody can know, so none of them is used. Each is given until the
    writer has said that they know. `opened` is the name under which the script was opened."""
    places, unreadable = _all(root)
    known_as, known = {str(opened), str(place.script)}, {place.folder.name, *place.told}
    rest = [own for own in places if own.folder.name not in known]
    rest.sort(key=lambda own: str(own.script))
    found = [own for own in rest if known_as & {str(own.script), *own.names}]
    is_all = True
    if place.is_new:
        if place.sha256 != NOTHING:
            found += [own for own in rest if own.sha256 == place.sha256]
        answers = (drives or Drives(place.script)).answers(rest)
        is_all = None not in answers
        found += [own for own, answer in zip(rest, answers, strict=True) if answer and any(answer)]
        for folder in unreadable:
            if folder.name not in known:
                found += [Place(folder, folder, "", name) for name in _histories_in(folder)]
    looked = [(own, has_changes(own)) for own in {own.history: own for own in found}.values()]
    is_all = is_all and all(has_any is not None for _, has_any in looked)
    return Others(tuple(own for own, has_any in looked if has_any), is_all)


def has_changes(place: Place) -> bool | None:
    """Whether the writer has ever changed anything there. What cannot be read may have had
    changes. `None` if another window has it open or is closing it, and has not written down any
    change so far, which it does twice a second."""
    if not place.history.is_dir():
        return False  # The app ended right after it had written the note.
    known = edits_on_disk(place.history)
    if known:
        return True
    try:
        history = History(place.history, limit_ms=CLOSING_MS)
    except HistoryFault as fault:
        is_taken = fault.reason in ("in_use", "still_closing")
        return None if is_taken and known is not None else True
    except (KeyboardInterrupt, SystemExit):
        raise
    except BaseException:  # A panic in the core is no `Exception`.
        log.warning("Another history could not be looked at.", exc_info=True)
        return True
    found = history.found()
    is_less = found.lost or found.missing or found.is_end_unknown
    has_any = bool(is_less) or history.standing().handed_over > 0
    try:
        history.close()
    except HistoryFault as fault:  # Nothing was written, so nothing is lost.
        log.warning("Another history could not be closed: %s", fault)
    return has_any


def know(place: Place, of: Iterable[Place]) -> Place:
    """The writer has said that they know of these other histories."""
    told = dict.fromkeys((*place.told, *(own.folder.name for own in of)))
    return write_down(place._replace(told=tuple(told)))


def begin(root: Path, script: Path, sha256: str, drives: Drives | None = None) -> Place:
    """Makes the folder for a script that has none. If another program has done that in the
    meantime, it is that one, because of two only one would ever be found again."""
    drives = drives or Drives(script)
    # What is in there is nobody else's business on this computer.
    root.mkdir(mode=0o700, parents=True, exist_ok=True)
    lock = QLockFile(str(root / LOCK))
    if not lock.tryLock(LOCK_MS):
        raise OSError(0, f"cannot lock the folder with the histories: {lock.error().name}")
    try:
        # With the same `drives` as before, only what was made since then is asked about here.
        if (place := _of(script, sha256, _all(root)[0], drives)) is not None:
            return place
        place = Place(root / secrets.token_hex(16), script, sha256, is_new=True)
        place.folder.mkdir()
        return write_down(place)
    finally:
        lock.unlock()


def begin_again(place: Place, sha256: str) -> Place:
    """The script gets a new history, beside the one that it had."""
    name = f"{HISTORY}-{secrets.token_hex(4)}"
    return write_down(place._replace(sha256=sha256, name=name, is_new=True))


def write_down(place: Place) -> Place:
    """Replaces the note as a whole, so that there is always either the old one or the new one."""
    note = {
        "format": FORMAT,
        "script": str(place.script),
        "sha256": place.sha256,
        "history": place.name,
        "names": place.names,
        "is_new": place.is_new,
        "told": place.told,
    }
    text = json.dumps(note, indent=1).encode()
    file = QSaveFile(str(place.folder / NOTE))
    is_open = file.open(QIODevice.OpenModeFlag.WriteOnly)
    if not (is_open and file.write(text) == len(text) and file.commit()):
        raise OSError(0, file.errorString())
    return place


def _of(script: Path, sha256: str | None, places: list[Place], drives: Drives) -> Place | None:
    """The one that belongs to this very file, also if it has several names."""
    for place in places:
        if place.script == script:
            return place
    if sha256 is None:
        return None  # There is no such script, so it has no other name.
    drives.ask(places)  # All at once, because most of them are asked about later on.
    name = _plain(script)
    alike = [own for own in places if own.sha256 == sha256 or _plain(own.script) == name]
    for place, answer in zip(alike, drives.answers(alike), strict=True):
        if answer and answer.is_same:
            return place
    return None


def look_after(place: Place) -> None:
    """Writes the note again if it is gone. If somebody deletes the folder while the script is open,
    the history makes a new one by itself, but without the note nobody would find it."""
    if not (place.folder / NOTE).exists():
        log.warning("The note of a history was gone.")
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
            if _histories_in(folder):
                log.warning("The note of a history cannot be read: %s", error)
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
    names, told = (note.get(key, []) for key in ("names", "told"))
    for own in (names, told):
        if not (isinstance(own, list) and all(isinstance(name, str) for name in own)):
            raise ValueError("something is no list of names")
    is_new = bool(note.get("is_new"))
    return Place(folder, Path(script), sha256, name, tuple(names), is_new, tuple(told))


def _histories_in(folder: Path) -> list[str]:
    return sorted(own.name for own in folder.glob(f"{HISTORY}*") if _HISTORY.fullmatch(own.name))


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
