# SPDX-License-Identifier: GPL-3.0-or-later
"""Reads scripts with both Fountain readers and stops at the first difference.

    python tests/compare_readers.py FILE_OR_FOLDER...
    python tests/compare_readers.py --random 100000 --seed 1

It needs the built core. It exits with 0 if the readers agree, 1 if they differ and 2 if it could
not compare. CI runs a small part of it, with fixed seeds: `test_compare_readers.py`. After a change
to a reader, run it on some hundred thousand texts with other seeds.

One difference is known and in none of the texts: a period in front of a combining mark that Unicode
calls alphabetic, such as a vowel sign. Rust makes it a heading, as was settled. Python cannot look
that up. Characters that are newer than Python's tables can differ, too.
"""

import argparse
import random
import sys
from collections.abc import Callable
from itertools import zip_longest
from pathlib import Path

import second_reader

type Read = tuple[list[tuple[str, str]], list[tuple[str, str]]]

REFUSED = "refused"


def read_rust(data: bytes) -> Read:
    """The Rust reader. The only place that knows what `read_fountain` gives back."""
    from ecrit._core import read_fountain

    opened = read_fountain(data)
    paragraphs = [(kind, text) for _, kind, text in opened.paragraphs]
    return paragraphs, list(opened.fields)


def read_second(data: bytes) -> Read:
    """The second reader, which gives every key as it comes. In the core a key that comes twice is
    one field with the lines of both."""
    paragraphs, entries = second_reader.read(data)
    fields: dict[str, tuple[str, list[str]]] = {}
    for key, values in entries:
        # Only capitals from A to Z make no difference: D1 of `project-backbone`.
        same = "".join(c.lower() if c.isascii() else c for c in key)
        fields.setdefault(same, (key, []))[1].extend(values)
    lines = [(name, "\n".join(values)) for name, values in fields.values()]
    return paragraphs, [(name, text.replace("\u2028", "\n")) for name, text in lines]


def outcome(reader: Callable[[bytes], Read], data: bytes) -> Read | str:
    try:
        return reader(data)
    except ValueError:
        return REFUSED
    except (KeyboardInterrupt, SystemExit, ImportError):
        raise
    except BaseException as error:  # a panic in Rust is not an Exception
        return f"failed: {type(error).__name__}: {error}"


def source_around(data: bytes, text: str) -> list[str]:
    """The lines of the file around the first one that holds the start of a paragraph."""
    lines = data.decode("utf-8", errors="replace").splitlines(keepends=True)
    start = text.split("\u2028")[0].strip()
    at = next((i for i, line in enumerate(lines) if start and start in line), None)
    if at is None:
        shown = range(min(len(lines), 12))
    else:
        shown = range(max(0, at - 4), min(len(lines), at + 5))
    return [f"  {i + 1:5} {lines[i]!r}" for i in shown]


def difference(data: bytes) -> str | None:
    """What the two readers disagree on first, or None."""
    second = outcome(read_second, data)
    rust = outcome(read_rust, data)
    if second == rust:
        return None
    if isinstance(second, str) or isinstance(rust, str):
        names = [x if isinstance(x, str) else "read" for x in (second, rust)]
        return "\n".join([f"second: {names[0]}", f"rust:   {names[1]}", *source_around(data, "")])

    report = []
    for part, ours, theirs in zip(("paragraph", "title page entry"), second, rust, strict=True):
        pairs = enumerate(zip_longest(ours, theirs))
        at = next((i for i, (a, b) in pairs if a != b), None)
        if at is None:
            continue
        report.append(f"first difference: {part} {at + 1}")
        for name, items in (("second", ours), ("rust", theirs)):
            report.append(f"{name}:")
            for i in range(max(0, at - 2), min(len(items), at + 3)):
                report.append(f"  {'>' if i == at else ' '} {i + 1:4} {items[i]!r}")
        text = next((items[at][1] for items in (ours, theirs) if at < len(items)), "")
        report.append("the file:")
        report += source_around(data, text if part == "paragraph" else "")
        break
    return "\n".join(report)


# Random scripts. Each list is one sort of line, and the weights make most of them look nearly like
# a real script, where the hard cases are.
NAMES = [
    "NELL",
    "JUN (V.O.)",
    "STEEL ^",
    "@McCOY",
    "R2D2",
    "23",
    "ŁUCJA",
    "ΗΛΙΑΣ",
    "@סבתא",
    "健太",
    "B.",
    "É",
    "McCOY",
    "MOM (on the radio)",
    "@",
    "NELL ",
    "NELL (V.O.",
    "NELL (60s, tall",
    "NELL (30s) waits.",
    "(MUSIC",
]
HEADINGS = [
    "INT. HOUSE - DAY",
    "EXT. YARD #2#",
    "EXT/INT. CAR",
    "I/E TRAM",
    "est. town",
    "INT./EXT. VAN",
    ".THE PIER",
    ".PAGE 1",
    "...then",
    "INTERVAL.",
    ". NOT",
    "INT.",
    "INT ",
    ".室内",
]
WORDS = [
    "She waits.",
    "Hello.",
    "and then",
    "DING DING",
    "He hands it to:",
    "%%x%%",
    "*it* _u_",
    "Café",
    "Привет",
    "مرحبا\u200f",
    "雨が降る。",
    "a\tb",
    "A\xa0b",
    "🎭",
    "x\u2028y",
]
SPEECH = ["(beat)", "(a) b", "~La la", "Yes. ", "(to Nell)", "  (low)"]
MARKED = [
    "!CUT TO:",
    "!NELL",
    "CUT TO:",
    "CUT TO: ",
    "> FADE.",
    "> MIDDLE <",
    ">x",
    "~ Hum",
    "# Act",
    "## Two",
    "= so",
    "=",
    "==",
    "===",
    "====",
    "FADE IN:",
]
HIDDEN = [
    "[[note]]",
    "[[ a",
    "b ]]",
    "[[",
    "]]",
    "/* cut */",
    "/*",
    "*/",
    "[[a]] [[b]]",
    "INT. A [[x]]",
    "CUT TO: [[x]]",
    "NELL [[x]]",
    "[[x]] # Head",
    "=== [[x]]",
    "> x < [[n]]",
    "[[n]] > <",
    "[[x]]~ La",
    "/* BEAT: {} END_BEAT */",
    "/* BEAT: {} END_BEAT Hi */",
    "/** ALTERNATIVES: */",
]
EMPTY = ["", "", "", "", " ", "  ", "   ", "\t"]
TITLE = [
    "Title: T",
    "Author:",
    "\tSomebody",
    "   Nobody",
    "Notes: n",
    "Draft date: 1",
    "loose line",
    "Key: v",
    "Key : w",
    "Draft : x",
    ": y",
    "title: low",
    " Credit: x",
    "PANEL 1: Wide.",
    "\u2060",
    "    \u2060  held \u2060",
    "\u2060Place: Sea",
    "Title:\u2060 ",
]
ODD = ["\x00", "\x0c", "\x0b", "\x1a", "\ufeff", "\u200b", "\x85", "\u2028", "\u2029", "\u2060"]
# What a mark is made of, and letters that are neither large nor small, or not only one of these.
PIECES = [
    *(
        "\n\n",
        "\n  \n",
        " ",
        "  ",
        "\t",
        "[[",
        "]]",
        "/*",
        "*/",
        "[",
        "]",
        "/",
        "*",
        "TO:",
        "INT",
        "Date",
    ),
    *("BEAT:", "END_BEAT", *"!@#=~><()^.:\\Aa1éÉǅßªⒶⓐ漢٣²\xa0\u3000\u0301", *ODD),
]

SORTS = [
    (EMPTY, 30),
    (NAMES, 14),
    (HEADINGS, 10),
    (WORDS, 18),
    (SPEECH, 8),
    (MARKED, 12),
    (HIDDEN, 8),
]
ENDINGS = ["\n", "\r\n", "\r"]


def damaged(choose: random.Random, text: str) -> str:
    """The same text after somebody hit a few wrong keys."""
    for _ in range(choose.randint(1, 4)):
        start = choose.randint(0, len(text))
        end = min(len(text), start + choose.randint(1, 6))
        what = choose.random()
        if what < 0.6:
            text = text[:start] + choose.choice(PIECES) + text[start:]
        elif what < 0.8:
            text = text[:start] + text[end:]
        else:
            to = choose.randint(0, len(text))
            text = text[:to] + text[start:end] + text[to:]
    return text


def random_text(seed: int, number: int) -> bytes:
    """Mostly scripts, many of them damaged. The rest has no shape at all. Each text has its own
    seed, so it is the same in a longer run."""
    choose = random.Random(f"{seed}:{number}")
    kind = choose.random()
    if kind < 0.2:
        pool = [*PIECES, *["\n"] * 14, *"  AAaa"]
        return "".join(choose.choices(pool, k=choose.randint(1, 40))).encode("utf-8")
    script = random_script(choose)
    return script if kind < 0.6 else damaged(choose, script.decode("utf-8")).encode("utf-8")


def random_script(choose: random.Random) -> bytes:
    lines = []
    if choose.random() < 0.15:
        lines += choose.choices(TITLE, k=choose.randint(1, 5))
    for _ in range(choose.randint(1, 30)):
        pool = choose.choices([p for p, _ in SORTS], weights=[w for _, w in SORTS])[0]
        line = choose.choice(pool)
        if choose.random() < 0.05:
            line = choose.choice(["  ", "\t"]) + line
        if choose.random() < 0.03:
            line += choose.choice([" ", " [[n]]", choose.choice(ODD)])
        if choose.random() < 0.01:
            line = choose.choice(ODD) + line
        lines.append(line)
    usual = choose.choices(ENDINGS, weights=[6, 3, 1])[0]
    text = "".join(
        line + (choose.choice(ENDINGS) if choose.random() < 0.03 else usual) for line in lines
    )
    if choose.random() < 0.2:
        text = text.rstrip("\r\n")
    if choose.random() < 0.05:
        text = "\ufeff" + text
    return text.encode("utf-8")


def files(paths: list[Path]) -> list[Path]:
    found = []
    for path in paths:
        found += sorted(path.rglob("*.fountain")) if path.is_dir() else [path]
    return found


SAMPLES = files([Path(__file__).resolve().parent / "scripts"])


def main() -> int:
    parser = argparse.ArgumentParser(description="Compare the two Fountain readers.")
    parser.add_argument("paths", nargs="*", type=Path, metavar="FILE_OR_FOLDER")
    parser.add_argument("--random", type=int, default=0, metavar="N", help="read N random texts")
    parser.add_argument("--seed", type=int, default=0, metavar="S")
    args = parser.parse_args()
    scripts = files(args.paths)
    if not scripts and args.random <= 0:
        parser.error("nothing to read")

    def cases():
        for path in scripts:
            yield str(path), path.read_bytes()
        for number in range(args.random):
            yield f"random text {number} of seed {args.seed}", random_text(args.seed, number)

    count = 0
    try:
        for name, data in cases():
            if report := difference(data):
                print(f"{name}\n{report}")
                if name.startswith("random"):
                    print(f"bytes: {data!r}")
                return 1
            count += 1
    except (ImportError, OSError) as error:
        print(f"cannot compare: {error}", file=sys.stderr)
        return 2
    print(f"the readers agree on all {count}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
