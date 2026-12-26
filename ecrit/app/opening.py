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


def open_script(script: Path, root: Path, look_again: Callable[[], object]) -> Opened:
    """Opens a script file and goes on with everything that was done to it before.

    The file is only read. `root` is the folder with the histories of all scripts, and `look_again`
    is for the `History`. Whatever is wrong with a history, the script still opens, except in one
    case: another program has changed the file after the writer has changed the script here. This
    version cannot combine the two, and one of them would have to give way without anybody asking.
    """
    script = Path(os.path.realpath(script))
    try:
        data = read_file(script)
        read = read_fountain(data)
    except OSError as error:
        is_known = isinstance(error, FileNotFoundError) and _is_known(root, script)
        return Opened(None, None, sentences.unreadable(script, error, is_known=is_known))
    except CoreRefusal as refusal:
        return Opened(None, None, sentences.unreadable(script, refusal))
    try:
        return _with_history(script, data, read, root, look_again)
    except (OSError, HistoryFault) as fault:
        log.warning("The history of the script cannot be used: %s", fault)
        project = Project(read.paragraphs, read.fields)
        return Opened(project, None, sentences.not_kept_at_all(fault))


def _is_known(root: Path, script: Path) -> bool:
    try:
        return histories.find(root, script, None).place is not None
    except OSError:
        return False


def _with_history(
    script: Path,
    data: bytes,
    read: OpenedScript,
    root: Path,
    look_again: Callable[[], object],
) -> Opened:
    sha256 = hashlib.sha256(data)
    match = histories.find(root, script, sha256.hexdigest())
    place = match.place or histories.begin(root, script, sha256.hexdigest())
    news = sentences.in_doubt(match.alike, match.unknown)

    history = History(place.history, look_again)
    known = history.last_file()
    project = Project.resume(history)
    # The note was written for the same reading, so it knows as much if the history has lost that.
    last = known.sha256.hex() if known else place.sha256
    if project is not None and last != sha256.hexdigest():
        has_changes = _has_changes(history, project)
        try:
            history.close()
        except HistoryFault as fault:  # Nothing was written, so nothing is lost.
            log.warning("The history could not be closed: %s", fault)
        if has_changes:
            return Opened(None, None, sentences.changed_elsewhere(script))
        place = histories.begin_again(place, sha256.hexdigest())
        history, project = History(place.history, look_again), None
    is_from_file = project is None
    if project is None:
        project = Project(read.paragraphs, read.fields)
        # In this order, so that the history of a project always knows the file.
        history.add_read_file(project.draft, sha256.digest(), len(data), read.source)
        project.keep(history)
    if match.moved_from is not None:
        news = sentences.moved(match.moved_from)
    before, place = place, place._replace(script=script, sha256=sha256.hexdigest())
    if place != before:
        try:
            histories.write_down(place)
        except OSError as error:  # Then it is found the next time as it was found now.
            log.warning("Where the script is could not be written down: %s", error)
    return Opened(project, history, news=news, place=place, is_from_file=is_from_file)


def _has_changes(history: History, project: Project) -> bool:
    """Whether the writer has ever changed anything here, as far as anybody can know."""
    found = history.found()
    is_less = project.is_older or found.lost or found.missing or found.is_end_unknown
    return bool(is_less) or history.standing().handed_over > 0
