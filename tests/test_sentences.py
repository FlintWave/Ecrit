# SPDX-License-Identifier: GPL-3.0-or-later
"""What the writer is told fits what has happened."""

import re
from pathlib import Path
from types import SimpleNamespace

import pytest

import ecrit
from ecrit._core import HistoryFault
from ecrit.app import sentences

NOTHING = SimpleNamespace(
    damaged=None,
    lost=0,
    lost_files=0,
    lost_copies=0,
    older=(),
    missing=(),
    is_end_unknown=False,
    erasing=None,
    left=(),
)
OF_OUR_OWN = {"misuse", "mistake"}


def reasons() -> list[str]:
    stub = (Path(ecrit.__file__).parent / "_core.pyi").read_text(encoding="utf-8")
    [listed] = re.findall(r"type FaultReason = Literal\[(.*?)\]", stub, re.DOTALL)
    return re.findall(r'"(\w+)"', listed)


def found(*, is_older: bool = False, is_from_file: bool = False, **what: object) -> str | None:
    """As if everything had been looked through."""
    found = SimpleNamespace(**vars(NOTHING) | what)
    return sentences.found(
        found, is_older=is_older, is_from_file=is_from_file, is_all_there=not is_older
    )


def fault(reason: str) -> HistoryFault:
    fault = HistoryFault("in technical words")
    fault.reason = reason
    return fault


def test_every_trouble_has_words_of_its_own() -> None:
    assert len(reasons()) == 10 and set(reasons()) > OF_OUR_OWN
    told = {}
    for reason in reasons():
        standing = SimpleNamespace(keeping="not_kept", reason=reason)
        told[reason] = sentences.trouble(standing)
        assert "not being kept" in told[reason]
        assert "Keep Écrit open" in told[reason]
        assert "technical" not in sentences.still_open(fault(reason))
        assert sentences.not_kept_at_all(fault(reason)).endswith("is being kept.")
    # Another program or a newer Écrit cannot come in between while the history is open.
    never = {"in_use", "still_closing", "newer"}
    mistaken = {reason for reason, words in told.items() if "made a mistake" in words}
    assert mistaken == OF_OUR_OWN | never
    assert len({told[reason] for reason in told.keys() - mistaken}) == 5


def test_the_line_never_says_that_the_file_was_saved() -> None:
    lines = [
        sentences.line(SimpleNamespace(keeping=keeping))
        for keeping in ("kept", "behind", "not_kept")
    ]
    assert len(set(lines)) == 3
    assert "not in the file yet" in lines[0]
    assert all("saved" not in line for line in [*lines, sentences.NEVER_KEPT])


def test_nothing_is_said_when_nothing_was_found() -> None:
    assert found() is None
    assert found(is_from_file=True) is None  # The first time with this script.


@pytest.mark.parametrize(
    ("what", "has", "has_not"),
    [
        ({"damaged": "x"}, "Nothing is missing.", "may be missing"),
        ({"lost_copies": 1}, "Nothing is missing.", "may be missing"),
        ({"lost_files": 1}, "Nothing is missing.", "may be missing"),
        ({"damaged": "x", "lost": 2}, "Undo does not reach back all the way", "Nothing is"),
        ({"lost": 2}, "Your words are all there", "damaged"),
        ({"lost": 2, "older": ("1",)}, "you wrote last may be missing", "all there"),
        ({"lost": 2, "is_older": True}, "you wrote last may be missing", "all there"),
        ({"lost": 2, "missing": ("1",)}, "One document could not", "all there"),
        ({"missing": ("1", "2")}, "2 documents could not", "Nothing is"),
        ({"damaged": "x", "is_end_unknown": True}, "cannot tell whether the last", "Nothing is"),
        ({"erasing": "finished"}, "It is finished now.", "damaged"),
        ({"erasing": "not_done"}, "nothing was erased", "damaged"),
        ({"left": ("a.db", "b.db")}, "a.db, b.db", "damaged"),
        ({"damaged": "x", "is_from_file": True}, "without the changes you made", "repaired"),
        ({"is_end_unknown": True, "is_from_file": True}, "cannot be read", "the last thing"),
    ],
)
def test_what_was_found_is_told_as_it_is(what: dict, has: str, has_not: str) -> None:
    said = found(**what)
    assert has in said
    assert has_not not in said


@pytest.mark.parametrize(
    ("older", "where"),
    [
        ((), "missing. Please look through your script and your plan documents."),
        (("gone",), "missing. Please look through your script and your plan documents."),
        (("s",), "missing in your script. Please look through it."),
        (("a",), "missing in the document “Outline”. Please look through it."),
        (("s", "a"), "missing in your script and the document “Outline”. Please look through them"),
        (("a", "s", "b"), "missing in the document “Outline”, your script and a document without"),
    ],
)
def test_a_message_names_the_document_that_is_meant(older: tuple, where: str) -> None:
    what = SimpleNamespace(**vars(NOTHING) | {"lost": 2, "older": older})
    titles = {"s": None, "a": "Outline", "b": " "}
    said = sentences.found(what, is_older=True, titles=titles)
    assert f"Something that you wrote last may be {where}" in said


def test_whether_something_was_lost_is_not_glossed_over() -> None:
    damaged = SimpleNamespace(**vars(NOTHING) | {"damaged": "x"})
    assert sentences.found(damaged).endswith("It has been repaired.")
    assert "nothing was lost" in sentences.trouble_is_over(is_all_there=True)
    assert "nothing was lost" not in sentences.trouble_is_over(is_all_there=False)


def test_there_are_no_technical_words() -> None:
    texts = [text for name, text in vars(sentences).items() if name.isupper()]
    texts += [
        text
        for table in vars(sentences).values()
        if isinstance(table, dict) and all(isinstance(text, str) for text in table.values())
        for text in table.values()
    ]
    texts = [text for text in texts if isinstance(text, str)]
    assert len(texts) > 25
    for text in texts:
        assert not re.search(r"\b(database|history|SQLite|error|commit|flush|thread)\b", text, re.I)
        assert text.isprintable()
