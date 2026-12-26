# SPDX-License-Identifier: GPL-3.0-or-later
"""No key takes longer than 16 ms in the running program, with a script of 120 pages, its history, a
title, a plan, both lists and the word count. `tests/page/test_speed.py` measures single keys more
closely, inside of the tests.

Shared machines stall now and then, so on CI only the usual time is checked.
"""

import os
import sys
from statistics import median

import pytest

from ecrit._core import FountainSource, Project, is_debug_build, write_fountain
from ecrit.app.typing_test import sample_script

ON_CI = bool(os.environ.get("CI"))
WORST_MS = 16
USUAL_MS = 8
USUAL_ON_CI_MS = 25 if sys.platform == "win32" else 12
WORDS = "The rain has not stopped since morning, and nobody says why. "
PLAN = ("The keeper", "Themes", "What happened before")


def types_everywhere(writer) -> dict[str, dict[str, list[float]]]:
    """Gives how long each key took, by where it was typed."""
    keys = {}

    def types(where: str, words: str) -> None:
        keys[where] = writer.times_keys(words)

    for title in PLAN:
        writer.clicks("New")
        types(f"the title of {title}", title)
        writer.presses("Return")
        types(title, WORDS)
    writer.clicks_document(0)
    types("the first page", WORDS)
    writer.clicks_scene(2)
    types("a heading", "LATER, ")
    writer.presses(*["MoveToNextPage"] * 160)
    types("the middle", WORDS * 5)
    middle, words = writer.sees["cursor"], "\n".join(writer.sees["page"])
    assert len(words) / 4 < middle < len(words) * 3 / 4 and "LATER, " in words
    writer.presses("Ctrl+Shift+T", "MoveToEndOfLine")
    types("the title", " and High")
    writer.clicks_document(2)
    types("a document again", WORDS)

    sees = writer.sees
    assert sees["title"]["text"] == "Themes" and sees["page"] == [WORDS * 2]
    assert sees["documents"]["rows"] == ["Script", *PLAN]
    assert sees["bar"].startswith("Low Water and High")
    assert len(sees["scenes"]["rows"]) > 300 and sees["count"] is not None
    writer.until("everything is on the disk", lambda now: now["waiting"] == 0)
    return keys


def test_no_key_takes_too_long_with_everything_connected(desk) -> None:
    """While much else runs on the computer, a key waits now and then until there is a processor for
    it. That says nothing about the program, so it does not count. Waiting for a lock or for the
    disk does."""
    if is_debug_build() and not ON_CI:
        pytest.fail("The core is a debug build, many times slower than the real one.", False)
    project = Project(sample_script(120))
    text = write_fountain(project.snapshot(project.draft), FountainSource()).file
    desk.script.write_bytes(b"Title: Low Water\n\n" + text)
    writer = desk.starts()
    keys = types_everywhere(writer)
    writer.closes()
    for where, key in keys.items():
        own = [taken - waited for taken, waited in zip(key["times"], key["waits"], strict=True)]
        usual, worst, slowest = median(own), max(own), max(key["times"])
        told = (
            f"{where}: median {usual:.1f} ms, worst {worst:.1f} ms, {slowest:.1f} ms with waiting"
        )
        print(f"\n{told}")
        assert usual < (USUAL_ON_CI_MS if ON_CI else USUAL_MS), told
        assert ON_CI or worst < WORST_MS, told
