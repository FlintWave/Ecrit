# SPDX-License-Identifier: GPL-3.0-or-later
"""What Écrit says to the writer about files and about keeping their words, in plain language.

All of it is here, so that it can be read in one go and sounds like one voice. Technical words go
to the log.
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from pathlib import Path
from types import MappingProxyType
from typing import TYPE_CHECKING

from ecrit._core import HistoryFault

if TYPE_CHECKING:
    from ecrit._core import CoreRefusal, Found, Standing

# The line below the page. It is always there, so it says how things are and nothing else.
KEPT = "Your changes are kept by Écrit. They are not in the file yet."
BEHIND = "Your latest changes are not kept yet."
NOT_KEPT = "Your changes are not being kept right now."
NEVER_KEPT = "Nothing you type here is being kept."
TRIAL = "This is only for trying out. Nothing you type is kept."
TRIAL_WITH_FILE = (
    "This is only for trying out. Nothing you type is kept, and the file is not changed."
)

STOPPED = (
    "Typing has stopped because a part of Écrit failed. Your words are still on the page. To be "
    "safe, copy everything into another program. Then close Écrit and open the script again."
)
MISTAKE = (
    "Écrit made a mistake while it was keeping your changes. It has put that right and goes on "
    "keeping them. If you see this often, please tell us."
)
WENT_WRONG = (
    "Écrit made a mistake, so what you did last may not have worked. Please look at the page, and "
    "do it again if you need to. If this keeps happening, please tell us."
)
NOT_CLOSED = (
    "Écrit made a mistake while closing, and cannot say whether your last changes are safe. To be "
    "sure, copy everything into another program first. If you close anyway, what is not kept is "
    "lost."
)
NOT_STARTED = "Écrit made a mistake and cannot start. Your script file was not changed."
TAB = (
    "The Tab key does nothing on the page yet. To leave the page, press Escape. To come back, "
    "press Escape again."
)
UNFINISHED = (
    "Écrit could not bring over everything that it had kept before. It tries again the next time "
    "you open this script."
)
STILL_KEEPING = "Écrit is still putting away your last changes, and closes when that is done."
ONLY_HERE = (
    "Écrit is staying open because what you typed is only in this window. Copy everything into "
    "another program first. If you close anyway, it is gone."
)
COPIED = "Copied. Paste it into another program before you close Écrit or copy anything else."
CUT_OFF = (
    "Écrit cannot keep anything you type from here on. Copy everything into another program, then "
    "close Écrit and open the script again."
)

_COMES_BACK = "Keep Écrit open. It tries again by itself."
_WHY_NOT_KEPT = {
    "full": "The disk is full, so your changes are not being kept right now. Please free some "
    f"space. {_COMES_BACK}",
    "no_answer": "The disk does not answer, so your changes are not being kept right now. "
    f"{_COMES_BACK}",
    "disk": "The disk refuses to store your changes, so they are not being kept right now. "
    f"{_COMES_BACK}",
    "gone": "The folder where Écrit keeps your changes was deleted or moved, so they are not "
    f"being kept right now. {_COMES_BACK}",
    "damaged": "The place where Écrit keeps your changes is damaged, so they are not being kept "
    f"right now. {_COMES_BACK}",
}
_MISTAKEN = f"Écrit made a mistake, so your changes are not being kept right now. {_COMES_BACK}"

_WHY_NOT_AT_ALL = {
    "in_use": "This script is already open in another window of Écrit.",
    "still_closing": "Écrit is still busy closing this script. Close this window, wait a little "
    "and open the script again.",
    "newer": "A newer version of Écrit was used for this script, and this version cannot read what "
    "it has kept.",
    "damaged": "What Écrit has kept of your changes to this script is damaged and cannot be read.",
    "mistake": "Écrit made a mistake with what it has kept of your changes to this script.",
    "full": "The disk is full.",
    "no_answer": "The disk does not answer.",
}
_NO_PLACE = "Écrit cannot use the folder where it keeps your changes."
_COPY_KEPT = (
    "Copy Kept Changes copies the script as you left it here, to paste it into another program."
)

_WHY_STILL_OPEN = {
    "full": "The disk is full. Free some space, then close the window again.",
    "no_answer": "The disk does not answer. Wait a little, then close the window again.",
    "disk": "The disk refuses to store them. Wait a little, then close the window again.",
    "gone": "The folder where Écrit keeps them was deleted or moved, and cannot be made again.",
}


MOST_SHOWN = 300
"""A heading can be as long as a novel. A list or a message shows so many letters of it."""


def shortened(text: str) -> str:
    """In one line, and not too long."""
    words = " ".join(text[: MOST_SHOWN + 1].split())
    return words if len(text) <= MOST_SHOWN else f"{words[:MOST_SHOWN]}…"


def name_of(path: Path) -> str:
    """A path as text that can be shown, also when its name is none."""
    return str(path).encode("utf-8", "backslashreplace").decode()


def noted(log: Path) -> str:
    """Behind a message about a mistake, if the log could be written."""
    return f"What went wrong is noted in {name_of(log)}, and none of your words are in there."


def no_settings(set_aside: Path | None) -> str:
    said = "Écrit could not read its settings, so it starts with the usual ones."
    if set_aside is None:
        return said
    return f"{said} The old ones are in {name_of(set_aside)}."


def unreadable(script: Path, why: OSError | CoreRefusal, *, is_kept: bool = False) -> str:
    """Why a script file is not opened. With `is_kept` there are changes that were made to it."""
    name = name_of(Path(script.name))
    match why:
        case FileNotFoundError() if is_kept:
            return (
                f"{name} is not there any more. Écrit still has the changes you made to it, and "
                f"shows them again once the file is back at {name_of(script)}. {_COPY_KEPT}"
            )
        case FileNotFoundError():
            return f"{name} cannot be opened, because there is no such file."
        case PermissionError():
            return f"{name} cannot be opened, because you are not allowed to read it."
        case OSError() if script.is_dir():
            return f"{name} cannot be opened, because it is a folder and not a script."
        case OSError():
            return f"{name} cannot be opened. The computer says: {why.strerror}."
    return f"{name} cannot be opened. {why}"


def breaks_on(script: Path) -> str:
    """The words in a script lead the core into a mistake."""
    return (
        f"{name_of(Path(script.name))} cannot be opened, because Écrit makes a mistake with what "
        "is in it. The file was not changed."
    )


def changed_elsewhere(script: Path) -> str:
    """The file is not the one that the changes in the history belong to."""
    said = (
        f"Another program has changed {name_of(Path(script.name))} since you last opened it here."
    )
    return (
        f"{said} Écrit still has your own changes, but this version cannot combine the two yet. So "
        "nothing was opened, and nothing was changed. Your changes are back as soon as the file is "
        f"as it was before. {_COPY_KEPT}"
    )


def moved(before: Path) -> str:
    return (
        f"This script was at {name_of(before)} before. Écrit goes on with the changes you made to "
        "it there."
    )


def kept_elsewhere(scripts: Sequence[Path], lost: Sequence[Path] = ()) -> str:
    """There are changes that may belong to this script, and nobody can tell. `scripts` is where the
    scripts were to which they were made. In the folders `lost` there are some to a script of which
    nobody knows any more where it was."""
    places = [name_of(script) for script in scripts]
    places += [f"a script whose name is lost, kept in {name_of(folder)}" for folder in lost]
    is_one = len(places) == 1
    a_script, them = ("a script", "it") if is_one else ("scripts", "them")
    return "\n".join(
        [
            "Écrit has kept more changes than you see here. They were made to "
            f"{a_script} that may be the same as this one, or an earlier version of it. Copy Kept "
            f"Changes copies {them} as you left {them}, to paste {them} into another program. "
            f"You last opened {them} as:",
            *places,
        ]
    )


def copied(whole: Sequence[Path], less: Sequence[Path], failed: Sequence[Path]) -> str:
    """What came of copying these scripts. Of those in `less` something may be missing."""
    said = [COPIED] if whole or less else []
    if less:
        said.append("What Écrit has kept of this is damaged, so some of it may be missing:")
        said += map(name_of, less)
    if failed:
        said.append(
            "This could not be copied, because it is open in another window of Écrit or cannot be "
            "read:"
        )
        said += map(name_of, failed)
    return "\n".join(said)


def not_kept_at_all(fault: BaseException) -> str:
    """The script is open without a history."""
    reason = "" if isinstance(fault, OSError) else "mistake"
    if isinstance(fault, HistoryFault):
        reason = fault.reason
    return (
        f"{_WHY_NOT_AT_ALL.get(reason, _NO_PLACE)} You see the script as it is in the file, "
        "without changes you made in Écrit. Nothing you type here is being kept."
    )


def trouble(standing: Standing) -> str | None:
    """Why changes are not kept now, if so."""
    if standing.keeping == "behind":
        return f"The disk is slow, so your latest changes are not kept yet. {_COMES_BACK}"
    if standing.keeping == "not_kept":
        return _WHY_NOT_KEPT.get(standing.reason or "", _MISTAKEN)
    return None


def trouble_is_over(*, is_all_there: bool) -> str:
    """`is_all_there` only if somebody has looked through everything that was kept before."""
    over = "For a while your changes could not be kept. They are being kept again"
    return f"{over}, and nothing was lost." if is_all_there else f"{over}."


def found(
    found: Found,
    *,
    is_older: bool = False,
    is_from_file: bool = False,
    is_all_there: bool = False,
    titles: Mapping[str, str | None] = MappingProxyType({}),
) -> str | None:
    """What came to light about the history. `is_older` is that of the project, and with
    `is_from_file` nothing was left of it. `is_all_there` only if somebody has looked through
    everything, and nothing else has told of a loss. `titles` has the title of every plan document
    by its ID, and for the script `None`."""
    said = []
    was_damaged = found.damaged is not None or bool(found.lost_files or found.lost_copies)
    is_less = found.lost or found.older or found.missing or found.is_end_unknown
    if is_from_file and (was_damaged or is_less):
        return (
            "What Écrit has kept of your changes to this script was damaged and cannot be read. "
            "You see the script as it is in the file, without the changes you made in Écrit. What "
            "you type from now on is kept again."
        )
    if was_damaged:
        said.append("What Écrit has kept of your changes was damaged. It has been repaired.")
    if found.missing:
        what = "One document" if len(found.missing) == 1 else f"{len(found.missing)} documents"
        said.append(f"{what} could not be brought back. The script file itself was not touched.")
    if is_older or found.older:
        said.append(_may_be_missing([titles[own] for own in found.older if own in titles], titles))
    elif found.lost and not found.missing:
        said.append("Your words are all there, but Undo does not reach back all the way.")
    if found.is_end_unknown:
        said.append("Écrit cannot tell whether the last thing you wrote is there.")
    if was_damaged and len(said) == 1 and is_all_there:
        said.append("Nothing is missing.")
    if found.erasing == "finished":
        said.append("Erasing old changes had been interrupted. It is finished now.")
    elif found.erasing == "not_done":
        said.append("Erasing old changes was interrupted, and nothing was erased.")
    if found.left:
        files = ", ".join(found.left)
        said.append(f"These files with erased words could not be removed yet: {files}.")
    return " ".join(said) or None


def _may_be_missing(older: Sequence[str | None], titles: Mapping[str, str | None]) -> str:
    """Says where, as far as anybody knows."""
    if not older:
        where = "your script and your plan documents" if len(titles) > 1 else "your script"
        return f"Something that you wrote last may be missing. Please look through {where}."
    places = ["your script" if title is None else _document(title) for title in older]
    where = " and ".join(filter(None, (", ".join(places[:-1]), places[-1])))
    them = "it" if len(places) == 1 else "them"
    return f"Something that you wrote last may be missing in {where}. Please look through {them}."


def _document(title: str) -> str:
    return f"the document “{shortened(title)}”" if title.strip() else "a document without a title"


def window_title(title: str, script: str) -> str:
    """What the bar of the window says: the title of the script, and which file that is."""
    lines = (line.strip().strip("*_").strip() for line in title.split("\n"))
    shown = shortened(" ".join(lines))
    # Qt would take `[*]` for a place of its own, unless it comes twice.
    return (f"{shown} ({script})" if shown else script).replace("[*]", "[*][*]")


OTHER_DRAFT = (
    "The step that comes next also changed another draft. It can only be undone or redone while "
    "that draft is open."
)
NO_SCENES = (
    "Écrit made a mistake in the list of scenes and has closed it. Your script is not affected, "
    "and you can go on writing. The list is back when you open the script again."
)
NO_COUNT = (
    "Écrit made a mistake while counting the words. Your script is not affected, and you can go on "
    "writing."
)


def line(standing: Standing) -> str:
    """How the history stands, for the line below the page."""
    return {"kept": KEPT, "behind": BEHIND, "not_kept": NOT_KEPT}[standing.keeping]


def still_open(fault: HistoryFault) -> str:
    """Why the window does not close."""
    why = _WHY_STILL_OPEN.get(fault.reason, "Écrit made a mistake while it was keeping them.")
    return (
        f"Écrit is staying open because your last changes are not safe yet. {why} To be sure, copy "
        "everything into another program first. If you close anyway, what is not kept is lost."
    )
