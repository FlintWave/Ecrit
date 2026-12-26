# SPDX-License-Identifier: GPL-3.0-or-later
"""The window to try out typing: `python -m ecrit --typing-test`. It is the window of the app with a
long sample script in it, or with a file of one's own, and nothing is kept."""

from __future__ import annotations

import random
from collections.abc import Iterator
from itertools import cycle, islice
from pathlib import Path

from ecrit._core import CoreRefusal, Project, read_fountain
from ecrit.app import sentences, start
from ecrit.app.opening import Opened
from ecrit.check_script import read_file

PARAGRAPHS_PER_PAGE = 35


def run(script: int | Path, data: Path | None = None) -> int:
    """Opens the window on so many pages of the sample, or on a file, and waits until it is closed.
    The file is read once, and nothing is ever written to it."""
    if isinstance(script, Path):
        return start.run(script, data, start.Trial(_open(script), sentences.TRIAL_WITH_FILE))
    opened = Opened(Project(sample_script(script)), None)
    return start.run(Path("Sample Script"), data, start.Trial(opened, sentences.TRIAL))


def _open(script: Path) -> Opened:
    try:
        read = read_fountain(read_file(script))
    except (OSError, CoreRefusal) as why:
        return Opened(None, None, sentences.unreadable(script, why))
    return Opened(Project(read.paragraphs, read.fields), None)


# A script to type in

_PLACES = ("LIGHTHOUSE", "FERRY DECK", "CAFÉ ZÉNITH", "MARA'S KITCHEN", "ARCHIVE", "PIER 9")
_TIMES = ("DAY", "NIGHT", "DAWN", "LATER", "CONTINUOUS")
_NAMES = ("MARA", "ZOË", "Old Tomás", "THE HARBORMASTER", "Søren", "INÉS (V.O.)")
_MANNERS = ("(quietly)", "(not looking up)", "(in French)", "(to the radio)", "(beat)")
_OPENINGS = ("The rain has not stopped since morning.", "A lamp swings.", "Nobody moves.")
_DEEDS = (
    "Mara winds the great clockwork by hand, forty turns, counting under her breath.",
    "Tomás sets two cups on the table. He looks at the second one, then puts it away.",
    "A phone lights up on the counter: “Are you coming? 😀🚢” She turns it face down.",
    "Zoë crosses the wet floor in her socks, carrying the ledger as if it might spill.",
    "Out on the water a single green light answers, long, short, long.",
    "The harbormaster reads the letter twice. The naïve hope goes out of his face.",
)
_LINES = (
    "You said the last boat was at nine.",
    "It was. It left at eight.",
    "I kept every one of them. Every letter. Do you want to know what they say?",
    "No. I want to know why you never sent them.",
    "C'est la vie, as the postcard says. 🇫🇷",
    "If the light goes out, they'll know somebody is home.",
    "That's the wrong way around, and you know it.",
    "Déjà vu. We had this fight in March, only you were on my side.",
)


def sample_script(pages: int) -> list[tuple[None, str, str]]:
    """The same script every time, with every kind of screenplay paragraph in it."""
    return list(islice(_paragraphs(), pages * PARAGRAPHS_PER_PAGE))


def _paragraphs() -> Iterator[tuple[None, str, str]]:
    dice = random.Random(9)
    pick = dice.choice
    extras = cycle(
        [
            ("lyric", "Row the light home,\u2028row it slow,\u2028nobody knows the way I know."),
            ("centered", "TWO YEARS EARLIER"),
            ("note", "Is this too soon after the storm?"),
            ("cut_text", "She laughs, and then she explains why, at length."),
            ("page_break", ""),
        ]
    )
    scene = 0
    while True:
        scene += 1
        if scene % 12 == 1:
            yield None, "section_1", f"Act {scene // 12 + 1}"
        if scene % 4 == 1:
            yield None, "section_2", f"Sequence {scene // 4 + 1}"
            yield None, "synopsis", f"Mara learns what happened to letter {scene}."
        if scene % 8 == 2:
            yield None, "section_3", "The part with the boat"
        where = pick(("INT.", "EXT."))
        yield None, "scene_heading", f"{where} {pick(_PLACES)} {scene} - {pick(_TIMES)}"
        yield None, "action", f"{pick(_OPENINGS)} {pick(_DEEDS)}"
        for _ in range(dice.randint(2, 5)):
            yield None, "character", pick(_NAMES)
            if dice.random() < 0.3:
                yield None, "parenthetical", pick(_MANNERS)
            yield None, "dialogue", " ".join(dice.sample(_LINES, dice.randint(1, 3)))
            if dice.random() < 0.4:
                yield None, "action", " ".join(dice.sample(_DEEDS, dice.randint(1, 2)))
        if scene % 2 == 0:
            yield None, *next(extras)
        if scene % 3 == 0:
            yield None, "transition", pick(("Cut to:", "DISSOLVE TO:", "Smash cut to:"))
