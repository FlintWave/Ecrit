# SPDX-License-Identifier: GPL-3.0-or-later
"""The Rust reader and the second reader make the same of every script. `compare_readers.py` does
this with as many random texts as you like."""

import pytest
from compare_readers import SAMPLES, difference, outcome, random_text, read_rust, read_second

L = "\u2028"  # between the lines of one paragraph

# A small text of each kind that the readers once differed on, and what it is. The rules are under
# "Settled between the two readers" in
# `openspec/changes/archive/2026-12-26-project-backbone/design.md`.
SETTLED = [
    # Characters that nobody sees, and other line breaks.
    ("Rain.\n\x85\nMore rain.", [("action", "Rain."), ("action", "More rain.")]),
    ("\x0b> FADE OUT.", [("transition", "FADE OUT.")]),
    ("BOB\n(low)\u2029", [("character", "BOB"), ("parenthetical", f"(low){L}")]),
    ("BOB\nHi.\n \u2028 \nHo.", [("character", "BOB"), ("dialogue", f"Hi.{L}{L}Ho.")]),
    ("One\x0btwo three", [("action", f"One{L}two three")]),
    ("\ufeff12345678\0", [("action", "12345678")]),
    ("[\u200b[x]] INT. A", [("action", "[[x]] INT. A")]),
    # Marks in two lines that would find each other in one paragraph.
    ("a [\u2060[ b\nc ]] d", [("action", "a [[ b"), ("action", "c ]] d")]),
    ("[[ /*\n\n*/ b\nc ]]", [("action", f"[[ /*{L}{L}*/ b"), ("action", "c ]]")]),
    # A tab holds nothing.
    ("BOB\nHi.\n  \t\nHo.", [("character", "BOB"), ("dialogue", "Hi."), ("action", "Ho.")]),
    ("[[a\n  \t\nb]]", [("action", "[[a"), ("action", "b]]")]),
    # Marks behind a note, and the blank space beside them.
    ("[[x]] #  Head", [("section_1", "[[x]] Head")]),
    ("#[[x]]# Head", [("section_2", "[[x]]Head")]),
    ("BOB\n[[x]]~ La", [("character", "BOB"), ("lyric", "[[x]]La")]),
    ("> x < [[n]]", [("centered", "x [[n]]")]),
    ("> <  [[n]]", [("centered", "[[n]]")]),
    ("[[n]]  > <", [("centered", "[[n]]")]),
    ("> x < [[a < b]]", [("centered", "x [[a < b]]")]),
    # Headings, names and capitals.
    ("INT ", [("scene_heading", "INT ")]),
    (".Ⓐ", [("scene_heading", "Ⓐ")]),
    ("ǅ CUT TO:", [("transition", "ǅ CUT TO:")]),
    ("MARTHA (60s\nand tall)", [("action", f"MARTHA (60s{L}and tall)")]),
    ("BOB (V.O.\nHi.", [("character", "BOB (V.O."), ("dialogue", "Hi.")]),
    ("BOB (a (b) c)\nHi.", [("character", "BOB (a (b) c)"), ("dialogue", "Hi.")]),
    ("(MUSIC\nfades)", [("action", f"(MUSIC{L}fades)")]),
    ("BOB (30s) WALKS\nin.", [("action", f"BOB (30s) WALKS{L}in.")]),
    ("#" * 256, [("section_255", "#")]),
    # The hidden settings of Beat.
    ("BOB\nHi.\n/* BEAT: {} END_BEAT */\n  ", [("character", "BOB"), ("dialogue", "Hi.")]),
    ("A.\n\n/** BEAT: END_BEAT END_BEAT **/", [("action", "A.")]),
    ("A.\n\n/*BEAT:END_BEAT Hi*/", [("action", "A."), ("cut_text", "BEAT:END_BEAT Hi")]),
]
# The same for title pages, with nothing below them.
SETTLED_TITLES = [
    ("Title : x", [("Title", "x")]),
    ("T\u200bitle: x", [("Title", "x")]),
    ("Title: x\n: y", [("Title", "x\n: y")]),
    ("Title: x\nÉ: 1\né: 2\ne: 3\nE: 4", [("Title", "x"), ("É", "1"), ("é", "2"), ("e", "3\n4")]),
]


@pytest.mark.parametrize(("text", "paragraphs"), SETTLED, ids=lambda value: repr(value)[:40])
def test_what_was_settled(text: str, paragraphs: list[tuple[str, str]]) -> None:
    for reader in (read_rust, read_second):
        assert outcome(reader, text.encode()) == (paragraphs, []), reader.__name__


@pytest.mark.parametrize(("text", "fields"), SETTLED_TITLES, ids=lambda value: repr(value)[:40])
def test_what_was_settled_about_title_pages(text: str, fields: list[tuple[str, str]]) -> None:
    for reader in (read_rust, read_second):
        assert outcome(reader, text.encode()) == ([], fields), reader.__name__


def test_the_readers_agree_on_every_sample() -> None:
    assert len(SAMPLES) > 70
    for script in SAMPLES:
        assert (report := difference(script.read_bytes())) is None, f"{script}\n{report}"


@pytest.mark.parametrize("seed", [1, 2, 3])
def test_the_readers_agree_on_random_texts(seed: int) -> None:
    for number in range(4_000):
        report = difference(text := random_text(seed, number))
        assert report is None, f"text {number}\n{report}\nbytes: {text!r}"


def test_a_difference_is_found(monkeypatch: pytest.MonkeyPatch) -> None:
    """Otherwise the tests above would say nothing."""
    monkeypatch.setattr("second_reader.in_capitals", lambda text: False)
    assert any(difference(random_text(1, number)) for number in range(50))
    report = difference(b"A.\n\nBOB\nHi.")
    assert report is not None and "first difference: paragraph 2" in report
