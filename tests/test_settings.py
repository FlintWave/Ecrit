# SPDX-License-Identifier: GPL-3.0-or-later
"""The settings and their file."""

import json
import os
import sys
from pathlib import Path

import pytest

from ecrit.app.settings import SET_ASIDE, SIZES, Settings


@pytest.fixture
def file(tmp_path: Path) -> Path:
    return tmp_path / "one" / "two" / "settings.json"


def test_they_come_back(file: Path) -> None:
    settings = Settings(file)
    assert settings.text_size == 100
    assert settings.window_size is settings.window_stood_at is None
    settings.save()
    assert not file.parent.exists()  # Nothing was changed, so there is nothing to write.
    settings.text_size, settings.window_size = 150, (800, 600)
    settings.window_stood_at = "a place"
    settings.save()
    settings = Settings(file)
    assert (settings.text_size, settings.window_size) == (150, (800, 600))
    assert settings.window_stood_at == "a place"
    assert not settings.is_unreadable and settings.set_aside is None


def test_entries_of_others_are_kept(file: Path) -> None:
    file.parent.mkdir(parents=True)
    others = {
        "theme": {"name": "Ünïcode \ud800", "n": [1, None, 2.5, True]},
        "": "x",
        "window_stood_at": 7,
    }
    file.write_text(json.dumps(others | {"text_size": "very large"}), encoding="utf-8")
    settings, other_window = Settings(file), Settings(file)
    assert (settings.text_size, settings.window_stood_at) == (100, None)
    settings.text_size = 125
    settings.save()
    assert json.loads(file.read_text("utf-8")) == others | {"text_size": 125}
    # Another window of the app writes only what was changed in it.
    other_window.window_stood_at = "elsewhere"
    other_window.save()
    assert json.loads(file.read_text("utf-8")) == others | {
        "text_size": 125,
        "window_stood_at": "elsewhere",
    }


@pytest.mark.parametrize(
    ("entry", "size"),
    [
        ("0", 100),
        ("99", 100),
        ("100", 100),
        ("137.6", 138),
        ("200", 200),
        ("201", 100),
        ("NaN", 100),
        ("1e999", 100),
        ("true", 100),
        ("null", 100),
        ("[150]", 100),
        ("9" * 50, 100),
    ],
)
def test_a_size_that_makes_no_sense(file: Path, entry: str, size: int) -> None:
    file.parent.mkdir(parents=True)
    file.write_text(f'{{"text_size": {entry}}}', encoding="utf-8")
    settings = Settings(file)
    assert settings.text_size == size and SIZES[0] <= size <= SIZES[-1]
    before = file.read_bytes()
    settings.save()
    assert file.read_bytes() == before


@pytest.mark.parametrize(
    "content",
    [
        b"",
        b"{",
        b"[1, 2]",
        b'"words"',
        b"\xff\xfe{}",
        b"[" * 200_000,
        b'{"text_size": ' + b"9" * 5000,
    ],
    ids=["empty", "cut off", "a list", "a text", "no text", "deep", "long"],
)
def test_a_file_that_makes_no_sense_is_set_aside(file: Path, content: bytes) -> None:
    file.parent.mkdir(parents=True)
    file.write_bytes(content)
    settings = Settings(file)
    assert settings.is_unreadable and settings.set_aside == file.with_name(SET_ASIDE)
    assert settings.set_aside.read_bytes() == content and not file.exists()
    assert settings.text_size == 100
    settings.text_size = 200
    settings.save()
    again = Settings(file)
    assert again.text_size == 200 and not again.is_unreadable


@pytest.mark.parametrize(
    "size",
    [
        "[]",
        "[800]",
        "[800, 600, 1]",
        "[0, 600]",
        "[-8, 600]",
        '["8", 6]',
        "[1e3, 1e3]",
        "{}",
        "7",
        f"[{10**30}, 600]",
    ],
)
def test_a_window_that_makes_no_sense(file: Path, size: str) -> None:
    file.parent.mkdir(parents=True)
    file.write_text(f'{{"window_size": {size}}}', encoding="utf-8")
    assert Settings(file).window_size is None and not Settings(file).is_unreadable


def test_a_file_that_somebody_has_edited(file: Path) -> None:
    """Some editors put a mark at the start."""
    file.parent.mkdir(parents=True)
    file.write_text('{"text_size": 175}', encoding="utf-8-sig")
    assert Settings(file).text_size == 175


def test_a_file_that_goes_bad_while_the_window_is_open(file: Path) -> None:
    settings = Settings(file)
    file.parent.mkdir(parents=True)
    file.write_text("{oh", encoding="utf-8")
    settings.text_size = 125
    settings.save()
    assert Settings(file).text_size == 125
    assert file.with_name(SET_ASIDE).read_text("utf-8") == "{oh"


def test_what_cannot_be_looked_at_is_not_replaced(file: Path) -> None:
    file.mkdir(parents=True)
    settings = Settings(file)
    assert settings.is_unreadable and settings.set_aside is None
    settings.text_size = 125
    with pytest.raises(OSError):
        settings.save()
    assert file.is_dir() and settings.text_size == 125


def test_there_are_none_where_a_folder_is_a_file(file: Path) -> None:
    """The systems call this by different names, and it is the same to the writer."""
    file.parent.parent.mkdir(parents=True, exist_ok=True)
    file.parent.write_text("This is no folder.", encoding="utf-8")
    settings = Settings(file)
    assert (settings.text_size, settings.is_unreadable) == (100, False)
    settings.text_size = 125
    with pytest.raises(OSError):
        settings.save()


@pytest.mark.skipif(sys.platform == "win32" or os.geteuid() == 0, reason="needs a locked folder")
def test_a_folder_that_cannot_be_written(file: Path) -> None:
    file.parent.mkdir(parents=True)
    file.write_text('{"text_size": 150}', encoding="utf-8")
    settings = Settings(file)
    settings.text_size = 200
    file.parent.chmod(0o500)
    try:
        with pytest.raises(OSError):
            settings.save()
    finally:
        file.parent.chmod(0o700)
    assert file.read_text("utf-8") == '{"text_size": 150}'
    settings.save()  # Nothing was forgotten.
    assert Settings(file).text_size == 200


def test_without_a_file_they_last_as_long_as_the_window() -> None:
    settings = Settings()
    settings.text_size = 150
    settings.save()
    assert settings.text_size == 150
