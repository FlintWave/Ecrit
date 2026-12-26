# SPDX-License-Identifier: GPL-3.0-or-later
"""From a script file to the project that is written in, with the history that belongs to it."""

from __future__ import annotations

import hashlib
import logging
import os
from collections.abc import Callable
from pathlib import Path
from typing import TYPE_CHECKING, NamedTuple

from ecrit._core import CoreRefusal, History, HistoryFault, Project, read_fountain
from ecrit.app import histories, sentences
from ecrit.app.live import LiveProject
from ecrit.app.trouble import TOLD
from ecrit.check_script import read_file

if TYPE_CHECKING:
    from ecrit._core import OpenedScript

log = logging.getLogger(__name__)


class Opened(NamedTuple):
    """What there is to show, and what to say about it."""

    project: Project | None
    """`None` if the script is not opened. The message says why."""
    history: History | None
    """`None` if nothing is kept. The message says why."""
    why_not: str | None = None
    """Why one of them is missing."""
    news: str | None = None
    """Something else that the writer has to know."""
    place: histories.Place | None = None
    """Where the history is."""
    is_from_file: bool = False
    """The history had no project to go on with, so this is the script as it is in the file."""
    kept: tuple[histories.Place, ...] = ()
    """Histories with changes of the writer that are not in the project. The words say so."""


def open_script(script: Path, root: Path, look_again: Callable[[], object]) -> Opened:
    """Opens a script file and goes on with everything that was done to it before.

    The file is only read. `root` is the folder with the histories of all scripts, and `look_again`
    is for the `History`. Whatever is wrong with a history, the script still opens, except in one
    case: another program has changed the file after the writer has changed the script here. This
    version cannot combine the two, and one of them would have to give way without anybody asking.
    """
    name, script = Path(os.path.abspath(script)), Path(os.path.realpath(script))
    try:
        data = read_file(script)
        read = read_fountain(data)
    except OSError as error:
        kept = _kept_of(root, script) if isinstance(error, FileNotFoundError) else ()
        why = sentences.unreadable(script, error, is_kept=bool(kept))
        return Opened(None, None, why, kept=kept)
    except CoreRefusal as refusal:
        return Opened(None, None, sentences.unreadable(script, refusal))
    try:
        return _with_history(name, script, data, read, root, look_again)
    except (OSError, HistoryFault) as fault:
        log.warning("The history of the script cannot be used: %s", fault)
        why = sentences.not_kept_at_all(fault)
    except (KeyboardInterrupt, SystemExit):
        raise
    except BaseException as mistake:  # A panic in the core is no `Exception`.
        log.exception("Écrit made a mistake with the history of the script.", extra=TOLD)
        why = sentences.not_kept_at_all(mistake)
    return Opened(Project(read.paragraphs, read.fields), None, why)


def _kept_of(root: Path, script: Path) -> tuple[histories.Place, ...]:
    """The history of a script that is gone, if there are changes in it."""
    try:
        place = histories.find(root, script, None).place
    except OSError:
        return ()
    return (place,) if place is not None and histories.has_changes(place) else ()


def words_in(place: histories.Place) -> tuple[str, bool] | None:
    """A script as the writer has left it, with its title and its plan documents, and whether some
    of it may be missing. `None` if nothing of it is left."""
    history = History(place.history, limit_ms=histories.CLOSING_MS)
    try:
        project = Project.resume(history)
        if project is None:
            return None
        return LiveProject(project).everything(), _is_less(history, project)
    finally:
        _close(history)


def _close(history: History) -> None:
    try:
        history.close()
    except HistoryFault as fault:  # Nothing was written, so nothing is lost.
        log.warning("The history could not be closed: %s", fault)


def _with_history(
    name: Path,
    script: Path,
    data: bytes,
    read: OpenedScript,
    root: Path,
    look_again: Callable[[], object],
) -> Opened:
    sha256 = hashlib.sha256(data)
    drives = histories.Drives(script)
    match = histories.find(root, script, sha256.hexdigest(), drives)
    place = match.place or histories.begin(root, script, sha256.hexdigest(), drives)

    history = History(place.history, look_again)
    known = history.last_file()
    project = Project.resume(history)
    # The note was written for the same reading, so it knows as much if the history has lost that.
    last = known.sha256.hex() if known else place.sha256
    has_changes = project is not None and _has_changes(history, project)
    if project is not None and last != sha256.hexdigest():
        _close(history)
        if has_changes:
            return Opened(None, None, sentences.changed_elsewhere(script), kept=(place,))
        place = histories.begin_again(place, sha256.hexdigest())
        history, project = History(place.history, look_again), None
    is_from_file = project is None
    if project is None:
        project = Project(read.paragraphs, read.fields)
        # In this order, so that the history of a project always knows the file.
        history.add_read_file(project.draft, sha256.digest(), len(data), read.source)
        project.keep(history)
    names = dict.fromkeys((*place.names, str(place.script), str(name)))
    names.pop(str(script), None)
    before, place = (
        place,
        place._replace(script=script, sha256=sha256.hexdigest(), names=tuple(names)),
    )
    try:
        kept, is_all = histories.others(root, place, name, drives)
    except OSError as error:
        log.warning("Nobody can say what other histories there are: %s", error)
        kept, is_all = (), False
    place = place._replace(is_new=place.is_new and (bool(kept) or not is_all))
    said = (
        sentences.moved(match.moved_from) if match.moved_from and has_changes else None,
        _kept_elsewhere(kept) if kept else None,
    )
    if place != before:
        try:
            histories.write_down(place)
        except OSError as error:  # Then it is found the next time as it was found now.
            log.warning("Where the script is could not be written down: %s", error)
    news = "\n".join(filter(None, said)) or None
    return Opened(project, history, None, news, place, is_from_file, kept)


def _kept_elsewhere(kept: tuple[histories.Place, ...]) -> str:
    lost = [own.folder for own in kept if own.script == own.folder]
    scripts = [own.script for own in kept if own.script != own.folder]
    return sentences.kept_elsewhere(scripts, list(dict.fromkeys(lost)))


def _has_changes(history: History, project: Project) -> bool:
    """Whether the writer has ever changed anything here, as far as anybody can know."""
    return _is_less(history, project) or history.standing().handed_over > 0


def _is_less(history: History, project: Project) -> bool:
    """Whether something that was kept once may be missing now."""
    found = history.found()
    return bool(project.is_older or found.lost or found.missing or found.is_end_unknown)
