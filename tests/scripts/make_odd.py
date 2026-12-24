# SPDX-License-Identifier: GPL-3.0-or-later
"""Writes the files in odd/.

Their bytes are the point of them: line endings, marks, control characters, other encodings. An
editor can change any of those without showing it, so change a file here and run this script:

    python tests/scripts/make_odd.py
"""

from pathlib import Path

ODD = Path(__file__).resolve().parent / "odd"
BOM = b"\xef\xbb\xbf"


def utf8(*lines: str, end: str = "\n", bom: bool = False, final: bool = True) -> bytes:
    text = end.join(lines) + (end if final else "")
    return (BOM if bom else b"") + text.encode("utf-8")


OLD_WINDOWS = utf8("INT. CAFÉ - DAY", "", "RENÉ", "“Déjà vu,” he says.")
UTF16 = "INT. LIGHTHOUSE - NIGHT\n\nThe lamp turns.\n"

FILES: dict[str, bytes] = {
    # Line endings, marks and the ends of the file.
    "cr-only": utf8(
        "Title: Old Mac",
        "Author: A",
        "",
        "INT. ATTIC - DAY",
        "",
        "Dust.",
        "",
        "NELL",
        "Still here.",
        end="\r",
    ),
    "crlf": utf8(
        "Title: Windows", "", "INT. OFFICE - DAY", "", "A fan.", "", "NELL", "Hot.", end="\r\n"
    ),
    "mixed-line-endings": b"INT. HALL - DAY\r\n\r\nOne.\nTwo.\r\n\rNELL\nThree.\r\n",
    "bom-title-page": utf8("Title: Marked", "", "FADE IN:", "", "Rain.", bom=True),
    "bom-heading-first": utf8("INT. CELLAR - NIGHT", "", "A drip.", bom=True),
    "no-final-newline": utf8("EXT. ROOF - DAY", "", "Wind.", final=False),
    "empty-file": b"",
    # Marks that are opened and not closed where one would think.
    "crlf-note-closed-three-paragraphs-later": utf8(
        "One [[ stray.", "", "Two.", "", "Three.", "", "Four ]] done.", end="\r\n"
    ),
    "crlf-note-never-closed": utf8("A [[ stray.", "", "B.", "", "C.", end="\r\n"),
    "unclosed-cut-text": utf8(
        "INT. A - DAY", "", "/* Cut from here.", "", "NELL", "I am still here."
    ),
    # Not UTF-8. These are refused.
    "windows-1252": OLD_WINDOWS.decode("utf-8").encode("cp1252"),
    "utf16-little-endian": b"\xff\xfe" + UTF16.encode("utf-16-le"),
    "utf16-big-endian": b"\xfe\xff" + UTF16.encode("utf-16-be"),
    "utf16-without-byte-order-mark": UTF16.encode("utf-16-le"),
    "utf16-without-byte-order-mark-cyrillic": "Снег идёт.\n\nМИША\nДа.\n".encode("utf-16-le"),
    # Characters that are hard to see.
    "nul-characters": utf8("Before\x00After.", "", "NELL", "A\x00B"),
    "form-feed": utf8("One.", "\x0c", "Two.", "", "Three\x0cFour."),
    "ctrl-z-at-the-end": utf8("The end.", "\x1a", final=False),
    "non-breaking-spaces": utf8("A\xa0space that holds.", "", "\xa0", "", "After."),
    "line-separator-u2028": utf8(
        "One\u2028two in one line.",
        "",
        "NELL",
        "Three\u2028four.",
        "",
        "Five\u2029six\x85seven\x0beight.",
    ),
    "word-joiner-inside-marks": utf8(
        "A [\u2060[ not a note ]] here.", "", "[\u2060[Nor this.]]", "", "/\u2060* Kept. */"
    ),
    "tabs": utf8(
        "\tIndented with a tab.",
        "\tAnd again.",
        "",
        "\t\tNELL",
        "\t(softly)",
        "\tWords\tapart.",
    ),
    "trailing-spaces": utf8("INT. ROOM - DAY  ", "", "She waits.   ", "", "NELL ", "Yes. "),
    "decomposed-accents": utf8("Cafe\u0301 Zoe\u0308.", "", "E\u0301LISE", "Oui."),
    "emoji": utf8(
        "A \U0001f3ac and a family \U0001f469\u200d\U0001f469\u200d\U0001f467.",
        "",
        "NELL \U0001f3ad",
        "Bravo \U0001f44f\U0001f3fd",
    ),
    "right-to-left": utf8(".פנים - לילה", "", "\u200fשלום.\u200f", "", "@دانا", "مرحبا\u200f"),
    # Lines that are easy to take for something else.
    "japanese-action-over-two-lines": utf8("朝。", "", "雨が降る。", "誰もいない。"),
    "hebrew-action-over-two-lines": utf8("בוקר.", "", "גשם יורד.", "אין איש."),
    "cut-to-with-a-space": utf8(
        "One.",
        "",
        "CUT TO: ",
        "",
        "Two.",
        "",
        "CUT TO:",
        "",
        "Three.",
        "",
        "CUT TO: [[x]]",
        "",
        "Four.",
    ),
    "ext-int-headings": utf8(
        "EXT/INT. CAR - DAY",
        "",
        "A.",
        "",
        "EXT./INT. VAN - DAY",
        "",
        "B.",
        "",
        "INT./EXT. BUS - DAY",
        "",
        "C.",
        "",
        "I/E TRAM - DAY",
        "",
        "D.",
    ),
    "heading-with-no-blank-line-after": utf8(
        "INT. HOUSE - DAY", "The kettle is on.", "", "INT. SHED - DAY", "SPIDERS", "Everywhere."
    ),
    "fade-in-first": utf8("FADE IN:", "", "EXT. FIELD - DAY"),
    "panel-line-first": utf8("PANEL 1: Wide on the harbour.", "", "Waves."),
    "looks-like-something-else": utf8(
        "INTERVAL begins.",
        "",
        "...and then nothing.",
        "",
        "He hands it to:",
        "",
        "!INT. NOTHING",
        "",
        "!CUT TO:",
        "",
        "23",
        "Shoes.",
    ),
    "heading-directly-under-a-section": utf8(
        "# Act One",
        "INT. HOUSE - DAY",
        "",
        "A.",
        "",
        "= What happens.",
        "EXT. YARD - DAY",
        "",
        "===",
        "INT. BARN - DAY",
        "",
        "[[Now?]]",
        "NELL",
        "Hi.",
    ),
    "forced-name-with-nothing-below": utf8("@nell", "", "She waits.", "", "@McCOY"),
    "page-breaks": utf8(
        "===", "", "A.", "", "====", "", "===", "", "Bell.", "===", "", "=== [[later]]", "", "=== x"
    ),
    "kinds-side-by-side": utf8(
        "# One",
        "= First.",
        "[[Why?]]",
        "INT. A - DAY",
        "",
        "~La la.",
        "> MIDDLE <",
        "> Fade.",
        "@NELL",
        "",
        "===",
        "",
        "/* Gone. */",
        "## Two",
        "",
        "@nell",
        "(low)",
        "~Hum.",
        "Words.",
    ),
    # Blank lines.
    "blank-lines-holding-spaces": utf8(
        "A.",
        "",
        "B.",
        " ",
        "C.",
        "  ",
        "D.",
        "   ",
        "E.",
        "",
        "NELL",
        "F.",
        " ",
        "G.",
        "",
        "NELL",
        "H.",
        "   ",
        "I.",
    ),
    "held-blank-line-in-a-speech": utf8(
        "DEALER", "Seven.", "  ", "Hit or stand?", "(pause)", "Stand.", "", "After."
    ),
    "two-to-five-blank-lines": utf8(
        "",
        "",
        "",
        "A.",
        "",
        "",
        "B.",
        "",
        "",
        "",
        "",
        "",
        "C.",
        "",
        "",
        "INT. D - DAY",
        "",
        "",
        "",
        "INT. E - DAY",
        "",
        "",
        "",
        "",
        "",
        "INT. F - DAY",
        "",
        "",
        "",
        "",
    ),
    # Losses that writers report in other programs.
    "hand-typed-scene-numbers": utf8(
        "INT. A - DAY #1#",
        "",
        "One.",
        "",
        "INT. B - DAY",
        "",
        "Two.",
        "",
        "INT. C - DAY #110A#",
        "",
        "Three.",
    ),
    "title-page-indented-with-tabs": utf8(
        "Title:",
        "\t_**Salt**_",
        "Credit:",
        "\tWritten by",
        "Author:",
        "\tInes Varga",
        "\tJo Pell",
        "Notes:",
        "\tFINAL DRAFT",
        "\tincludes notes",
        "Copyright: none claimed",
        "Working Key: kept",
        "",
        "A.",
    ),
    "blank-lines-before-the-title-page": utf8("", "", "Draft date: 24/12/2026", "", "A."),
    "cut-text-stays-hidden": utf8("A.", "", "/*", "Cut scene.", "*/", "", "B /* aside */ C."),
    "note-over-several-lines": utf8(
        "[[", "The text comes later.", "]]", "", "She waits.[[one", "  ", "two]] Then leaves."
    ),
    "percent-comments": utf8(
        "%%draft%%", "", "NELL", "Hello %%x%%.", "", "CUT TO:", "", "EXT. X - DAY"
    ),
    "beat-settings-more-than-once": utf8(
        "A.",
        "",
        "/* My own words. BEAT: {} END_BEAT */",
        "",
        "/* If you're seeing this, you can remove the following stuff - ",
        "BEAT: {} END_BEAT */",
        "",
        "/**BEAT:END_BEAT*/",
    ),
    "beat-settings-and-alternatives": utf8(
        "INT. A - DAY",
        "",
        "NELL",
        'Hi. /** ALTERNATIVES: ["Yo."] */',
        "",
        "She goes.",
        "",
        "/* If you're seeing this, you can remove the following stuff - ",
        'BEAT: {"Revision":"x"} END_BEAT */',
    ),
}


def main() -> None:
    ODD.mkdir(exist_ok=True)
    for name, data in FILES.items():
        (ODD / f"{name}.fountain").write_bytes(data)
    print(f"{len(FILES)} files in {ODD}")


if __name__ == "__main__":
    main()
