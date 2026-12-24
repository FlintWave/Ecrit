# SPDX-License-Identifier: GPL-3.0-or-later
"""Courier Prime comes with the app, so that a line holds the same letters on every computer."""

import subprocess
import sys

import pytest
from PySide6.QtGui import QRawFont
from PySide6.QtWidgets import QApplication

from ecrit import fonts
from ecrit.app.typing_test import sample_script

STYLES = ("Regular", "Bold", "Italic", "BoldItalic")


def test_the_four_styles_and_their_license_are_there() -> None:
    assert sorted(fonts.FILES) == sorted(f"CourierPrime-{style}.ttf" for style in STYLES)
    for name in (*fonts.FILES, "OFL.txt", "README.md"):
        assert (fonts.FOLDER / name).is_file(), name
    license_ = (fonts.FOLDER / "OFL.txt").read_text(encoding="utf-8")
    assert "SIL OPEN FONT LICENSE Version 1.1" in license_
    assert fonts.problems() == []


def test_the_record_beside_the_files_names_each_of_them() -> None:
    record = (fonts.FOLDER / "README.md").read_text(encoding="utf-8")
    for name, sha256 in fonts.FILES.items():
        assert name in record
        assert sha256 in record


@pytest.mark.parametrize("style", STYLES)
def test_every_letter_is_as_wide_as_the_next(qapp: QApplication, style: str) -> None:
    font = QRawFont(str(fonts.FOLDER / f"CourierPrime-{style}.ttf"), 1000)
    letters = "".join(chr(n) for n in range(32, 0x3000) if font.supportsCharacter(n))
    widths = {
        round(step.x())
        for step in font.advancesForGlyphIndexes(font.glyphIndexesForString(letters))
    }

    assert font.familyName() == fonts.FAMILY
    assert widths - {0} == {600}  # Marks that stand on another letter take no room of their own.


@pytest.mark.parametrize("style", STYLES)
def test_only_emoji_of_the_sample_script_come_from_another_font(
    qapp: QApplication, style: str
) -> None:
    font = QRawFont(str(fonts.FOLDER / f"CourierPrime-{style}.ttf"), 16)
    used = {letter for _, _, text in sample_script(120) for letter in text} - {"\u2028"}
    lacking = {letter for letter in used if not font.supportsCharacter(ord(letter))}

    assert all(ord(letter) >= 0x1F000 for letter in lacking), lacking


def test_importing_the_page_loads_no_font() -> None:
    code = (
        "import ecrit.ui.page, ecrit.fonts; "
        "raise SystemExit(ecrit.fonts._load.cache_info().currsize)"
    )
    assert subprocess.run([sys.executable, "-c", code], check=False).returncode == 0


def test_checking_the_files_needs_no_qt() -> None:
    code = (
        "import sys; from ecrit.selfcheck import check; "
        "raise SystemExit(bool(check()) or 'PySide6' in sys.modules)"
    )
    assert subprocess.run([sys.executable, "-c", code], check=False).returncode == 0
