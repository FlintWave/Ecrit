# SPDX-License-Identifier: GPL-3.0-or-later
"""What the running program remembers, and what it says about its own mistakes."""

import json
import sys
from types import ModuleType

import pytest

from ecrit.app import sentences

KEPT = "Your changes are kept by Écrit. They are not in the file yet."
BIG, SMALL = (0, 0, 2560, 1440), (0, 0, 1024, 768)
BESIDE_IT = (2560, 0, 1920, 1080)


# Settings


def test_the_window_comes_back_as_it_was(desk) -> None:
    writer = desk.starts(screens=[BIG])
    assert (writer.sees["text_size"], writer.sees["size"]) == (16, [1000, 900])
    writer.presses("Ctrl+=", "Ctrl+=")
    writer.resizes(1300, 950)
    assert writer.sees["text_size"] == 24
    writer.closes()

    writer = desk.starts(screens=[BIG])
    assert (writer.sees["text_size"], writer.sees["size"]) == (24, [1300, 950])
    assert writer.sees["words"] == [KEPT]
    writer.presses("Ctrl+-")
    writer.is_killed()
    # Settings are written when the window closes. These are the ones from before.
    writer = desk.starts(screens=[BIG])
    assert writer.sees["text_size"] == 24
    writer.presses("Ctrl+0")
    writer.closes()
    assert desk.starts(screens=[BIG]).sees["text_size"] == 16


def test_the_window_comes_back_where_a_screen_is(desk) -> None:
    writer = desk.starts(screens=[BIG, BESIDE_IT])
    writer.resizes(1500, 1000)
    writer.moves(2800, 40)
    assert writer.sees["at"] == [2800, 40]
    writer.closes()
    writer = desk.starts(screens=[BIG, BESIDE_IT])
    assert (writer.sees["at"], writer.sees["size"]) == ([2800, 40], [1500, 1000])
    writer.closes()
    # The other screen is gone.
    writer = desk.starts(screens=[BIG])
    (x, y), (width, height) = writer.sees["at"], writer.sees["size"]
    assert (width, height) == (1500, 1000)
    assert 0 <= x <= BIG[2] - width and 0 <= y <= BIG[3] - height
    writer.closes()
    # So is the large one.
    writer = desk.starts(screens=[SMALL])
    (x, y), (width, height) = writer.sees["at"], writer.sees["size"]
    assert 0 <= x <= SMALL[2] - width and 0 <= y <= SMALL[3] - height
    writer.closes()


def test_the_first_window_fits_on_a_small_screen(desk) -> None:
    writer = desk.starts(screens=[SMALL])
    assert writer.sees["size"] == [1000, 768]
    writer.closes()


def test_settings_that_cannot_be_read_are_set_aside(desk) -> None:
    desk.data.mkdir()
    (desk.data / "settings.json").write_text('{"text_size": 150, "wind', encoding="utf-8")
    writer = desk.starts()
    [told, line] = writer.sees["words"]
    assert told.startswith("Écrit could not read its settings, so it starts with the usual ones.")
    assert (line, writer.sees["text_size"], writer.sees["buttons"]) == (KEPT, 16, ["OK"])
    aside = desk.data / "settings-unreadable.json"
    assert told.endswith(f"{aside}.") and aside.read_text("utf-8") == '{"text_size": 150, "wind'
    writer.presses("Ctrl+=")
    writer.closes()
    assert json.loads((desk.data / "settings.json").read_text("utf-8"))["text_size"] == 125
    assert desk.starts().sees["words"] == [KEPT]


@pytest.mark.skipif(sys.platform == "win32", reason="A folder there can always be written.")
def test_the_window_closes_if_the_settings_cannot_be_written(desk) -> None:
    desk.starts().closes()
    writer = desk.starts()
    writer.types("a")
    writer.presses("Ctrl+=")
    desk.data.chmod(0o500)
    writer.closes()
    desk.data.chmod(0o700)
    assert "The settings could not be written." in (desk.data / "ecrit.log").read_text("utf-8")
    writer = desk.starts()
    assert (writer.sees["page"][0], writer.sees["text_size"]) == ("aINT. HUT - DAY", 16)
    writer.closes()


def test_a_trial_touches_nothing_of_this_account(desk) -> None:
    writer = desk.starts()
    writer.presses("Ctrl+=")
    writer.closes()
    kept = {own.name for own in desk.data.iterdir()}
    assert kept == {"histories", "settings.json", "ecrit.log"}
    assert list(desk.home.rglob("org.flintwave.Ecrit*")) == []


@pytest.mark.skipif(sys.platform != "linux", reason="These places are those of Linux.")
def test_each_thing_has_its_usual_place(desk) -> None:
    writer = desk.starts(options=())
    writer.presses("Ctrl+=")
    writer.closes()
    kept = sorted(str(own.relative_to(desk.home)) for own in desk.home.rglob("*/org*/*"))
    assert kept == [
        "config/org.flintwave.Ecrit/settings.json",
        "data/org.flintwave.Ecrit/histories",
        "state/org.flintwave.Ecrit/ecrit.log",
    ]


# Mistakes


def noted_in(desk) -> str:
    return (desk.data / "ecrit.log").read_text("utf-8")


def says_nothing_of_the_writers(desk, text: str) -> bool:
    """Neither words of the script nor its title, its file or the folders around it."""
    theirs = ("Rain", "HUT", "Low Water", "fountain", str(desk.home.parent))
    return not any(word in text for word in theirs)


@pytest.mark.parametrize(
    ("where", "keys"),
    [
        ("a button", None),
        ("an event handler", "Escape"),
        ("a timer", None),
        ("a thread", None),
    ],
)
def test_a_mistake_is_told_and_noted(desk, where: str, keys: str | None) -> None:
    desk.script.write_bytes(b"Title: Low Water\n\nINT. HUT - DAY\n\nRain.\n\nEXT. PIER\n")
    writer = desk.starts()
    writer.mistake_in(where)

    def do() -> None:
        if where == "a button":
            writer.clicks("Move Down")
        elif keys:
            writer.presses(keys)

    do()
    writer.until("it is told", lambda sees: len(sees["words"]) == 2)
    [told, line] = writer.sees["words"]
    log = desk.data / "ecrit.log"
    assert told == f"{sentences.WENT_WRONG} {sentences.noted(log)}"
    assert (line, writer.sees["buttons"][-1]) == (KEPT, "OK")
    text = noted_in(desk)
    assert "ERROR ecrit: Écrit made a mistake that nobody has caught.\n  ValueError\n" in text
    assert " in plant.<locals>.fails\n" in text
    assert says_nothing_of_the_writers(desk, text)
    assert "ValueError" in writer.said and says_nothing_of_the_writers(desk, writer.said)
    # The program goes on, and does not say the same again.
    writer.clicks("OK")
    for _ in range(5):
        do()
    assert writer.types("a")["page"][0] == "aINT. HUT - DAY"
    assert (writer.sees["words"], noted_in(desk).count("ERROR")) == ([KEPT], 1)
    writer.closes()


@pytest.mark.parametrize(
    ("where", "sentence", "name"),
    [
        ("a listener", sentences.NO_SCENES, "The list of scenes"),
        ("a job", sentences.NO_COUNT, "The word count"),
    ],
)
def test_who_fails_is_told_in_its_own_words(desk, where: str, sentence: str, name: str) -> None:
    writer = desk.starts()
    writer.until("the words are counted", lambda sees: sees["count"] is not None)
    writer.mistake_in(where)
    writer.types("a")
    writer.until("it is told", lambda sees: len(sees["words"]) == 2)
    assert writer.sees["words"] == [sentence, KEPT]
    text = noted_in(desk)
    assert f": {name} has failed" in text and "\n  ValueError\n" in text
    assert says_nothing_of_the_writers(desk, text + writer.said)
    assert writer.types("b")["page"][0] == "abINT. HUT - DAY"
    writer.closes()


def test_a_core_that_stops_says_where(desk, core_for_tests: ModuleType) -> None:
    writer = desk.starts(core=core_for_tests)
    writer.core_breaks()
    writer.types("a")
    assert writer.sees["words"][0] == sentences.STOPPED
    text = noted_in(desk)
    assert "The core has stopped.\n  CoreRefusal stopped\n" in text
    assert "  The core has failed at crates/ecrit-core/src/test_panic.rs:" in text
    assert says_nothing_of_the_writers(desk, text + writer.said)
    writer.closes()


def test_an_ordinary_day_leaves_two_lines(desk) -> None:
    writer = desk.starts()
    writer.types("a")
    writer.presses("Undo", "Redo", "Ctrl+=")
    writer.closes()
    assert writer.said == ""
    [starts, ends] = noted_in(desk).splitlines()
    assert "INFO ecrit.app.start: Écrit " in starts and ends.endswith("Écrit ends.")
