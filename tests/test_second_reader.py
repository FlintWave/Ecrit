# SPDX-License-Identifier: GPL-3.0-or-later
"""The second reader against what was written down by hand for every sample script of ours."""

import json
import runpy
from collections import Counter
from pathlib import Path

import pytest
from second_reader import read

SCRIPTS = Path(__file__).resolve().parent / "scripts"
EXPECTED = SCRIPTS / "expected"
OURS = sorted([*SCRIPTS.glob("*.fountain"), *(SCRIPTS / "odd").glob("*.fountain")])
LICENSED = sorted((SCRIPTS / "licensed").glob("*/*.fountain"))


def name_of(script: Path) -> str:
    return script.relative_to(SCRIPTS).with_suffix("").as_posix()


def test_every_sample_has_expectations_and_no_more() -> None:
    expected = {path.relative_to(EXPECTED).with_suffix("") for path in EXPECTED.rglob("*.json")}
    assert expected == {script.relative_to(SCRIPTS).with_suffix("") for script in OURS}


@pytest.mark.parametrize("script", OURS, ids=name_of)
def test_reads_as_written_down_by_hand(script: Path) -> None:
    expected = json.loads((EXPECTED / f"{name_of(script)}.json").read_text(encoding="utf-8"))
    if expected.get("refused"):
        with pytest.raises(ValueError):
            read(script.read_bytes())
        return

    paragraphs, title_page = read(script.read_bytes())
    got = [list(paragraph) for paragraph in paragraphs]
    assert [[key, values] for key, values in title_page] == expected["title_page"]
    if "paragraphs" in expected:
        assert got == expected["paragraphs"]
    else:  # a long script: its start, its end and how many there are of each kind
        assert got[: len(expected["first"])] == expected["first"]
        assert got[-len(expected["last"]) :] == expected["last"]
        assert Counter(kind for kind, _ in paragraphs) == expected["counts"]


# Nothing is written down for these. They are other people's, and only have to be read.
@pytest.mark.parametrize("script", LICENSED, ids=name_of)
def test_reads_the_licensed_samples(script: Path) -> None:
    paragraphs, _ = read(script.read_bytes())
    assert paragraphs


def test_the_odd_files_are_what_their_script_writes() -> None:
    files = runpy.run_path(str(SCRIPTS / "make_odd.py"))["FILES"]
    assert {path.stem: path.read_bytes() for path in (SCRIPTS / "odd").iterdir()} == files
