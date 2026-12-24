# SPDX-License-Identifier: GPL-3.0-or-later
"""A second reader of Fountain, to settle arguments about the first one.

It is written from https://fountain.io/syntax/ and decisions D2, D3, D7, D8, D9, D10 and D13 of
`openspec/changes/fountain-file/design.md`, and from no parser. It is meant to be easy to follow,
not fast. A comment that starts with "CHOICE:" marks a place where those two sources leave
something open.

The steps, in order:

1. bytes to lines
2. the title page
3. find notes and cut text, and glue the lines that one of them covers
4. give every line its kind
5. count the blank lines between paragraphs
"""

import re
from dataclasses import dataclass

LINE_BREAK = "\u2028"  # between the lines of one paragraph, as the core hands text to Python

TITLE_KEYS = {
    "title",
    "credit",
    "author",
    "authors",
    "source",
    "draft",
    "draft date",
    "date",
    "contact",
    "copyright",
    "notes",
    "revision",
    "format",
    "fmt",
    "issue",
}

# "EXT/INT" is not on the syntax page. D9 adds it.
HEADING = re.compile(r"(INT\./EXT|INT/EXT|EXT/INT|I/E|INT|EXT|EST)[. ]", re.IGNORECASE)
PAGE_BREAK = re.compile(r"={3,}[ \t]*")
SECTION = re.compile(r"(#+)(.*)", re.DOTALL)
MARK = re.compile(r"\[\[|/\*")
CLOSING = {"[[": "]]", "/*": "*/"}

# CHOICE: the document cannot hold these (D11 of this change, D10 of typing-core), so they are taken
# out before anything is read. A line with only a form feed or a Ctrl+Z is therefore blank. A
# vertical tab is a line break inside a paragraph, and so is U+2028. A form feed, U+0085 and U+2029
# do not start a new paragraph here, as they would in pasted text.
UNSEEN = re.compile(
    "[\x00-\x08\x0c\x0e-\x1f\x7f-\x9f\u200b\u202a-\u202e\u2029\u2060\ufdd0\ufdd1\ufeff]"
)


@dataclass
class Span:
    """A note or a stretch of cut text, from its opening mark to just behind its closing one."""

    start: int
    end: int
    mark: str  # "[[" or "/*"


@dataclass
class Line:
    """One line of the script, or several that a note or cut text holds together."""

    raw: str  # as written, with "\n" between glued lines
    seen: str  # without the notes and cut text, which is what the kind is judged by
    own: tuple[str, str] | None = None  # (kind, inside) if the line is nothing but one of those

    @property
    def blank(self) -> bool:
        return self.raw.strip(" \t") == ""

    @property
    def holds_speech_open(self) -> bool:
        """A blank line with two or more spaces does not end a speech."""
        return self.blank and self.raw.count(" ") >= 2


@dataclass
class Paragraph:
    kind: str
    text: str
    blank_before: int  # blank lines in the file in front of it


def to_lines(data: bytes) -> list[str]:
    # D10: anything but UTF-8 is refused. UnicodeDecodeError is a ValueError.
    # CHOICE: UTF-16 without a byte order mark can happen to be valid UTF-8, and is then read.
    text = data.decode("utf-8").removeprefix("\ufeff")
    text = text.replace("\r\n", "\n").replace("\r", "\n")
    text = UNSEEN.sub("", text).replace("\x0b", LINE_BREAK)
    lines = text.split("\n")
    if lines[-1] == "":
        lines.pop()  # the final newline does not make one more line
    return lines


def title_page(lines: list[str]) -> tuple[list[tuple[str, list[str]]], int]:
    """The keys and values, and the number of lines they take up."""
    start = 0
    while start < len(lines) and lines[start].strip(" \t") == "":
        start += 1
    if start == len(lines):
        return [], 0
    # CHOICE: the first key has to stand at the very start of its line. Keys match in any case.
    key, colon, _ = lines[start].partition(":")
    if not colon or key.lower() not in TITLE_KEYS:
        return [], 0

    entries: list[tuple[str, list[str]]] = []
    end = start
    # CHOICE: the block ends at the first blank line, also one with spaces in it.
    while end < len(lines) and lines[end].strip(" \t") != "":
        line = lines[end]
        indented = line.startswith(("\t", "   "))
        key, colon, value = line.partition(":")
        if colon and not indented and not line.startswith(" "):
            value = value.strip(" \t")
            entries.append((key, [value] if value else []))
        else:
            # CHOICE: a line without a key is one more value of the key above, also when it is not
            # indented as far as the syntax page asks. So no line drops out of the block.
            entries[-1][1].append(line.strip(" \t"))
        end += 1
    return entries, end


def find_spans(text: str) -> list[Span]:
    """Notes and cut text. Whichever opens first swallows the marks inside it."""
    spans = []
    at = 0
    while found := MARK.search(text, at):
        mark = found.group()
        close = text.find(CLOSING[mark], found.end())
        # D9: never closed, or a note with a blank line in it, is ordinary text. A line of two or
        # more spaces does not count as blank in a note.
        inner_lines = text[found.end() : close].split("\n")[1:-1]
        broken = mark == "[[" and any(
            line.strip(" \t") == "" and line.count(" ") < 2 for line in inner_lines
        )
        if close < 0 or broken:
            # CHOICE: look on from just behind the mark, so a later pair still counts.
            at = found.end()
            continue
        # CHOICE: nothing nests, the first closing mark ends it, and a backslash does not escape
        # the opening mark.
        at = close + 2
        spans.append(Span(found.start(), at, mark))
    return spans


def glue(text: str) -> list[Line]:
    """Cuts the script into lines, but never inside a note or cut text."""
    spans = find_spans(text)
    breaks = [
        i for i, c in enumerate(text) if c == "\n" and not any(s.start < i < s.end for s in spans)
    ]
    lines = []
    for start, end in zip([0, *(b + 1 for b in breaks)], [*breaks, len(text)], strict=True):
        raw = text[start:end]
        inside = [s for s in spans if start <= s.start and s.end <= end]
        seen = raw
        for span in reversed(inside):
            seen = seen[: span.start - start] + seen[span.end - start :]
        own = None
        if inside:
            # CHOICE: with a note taken out, the spaces left at the ends do not count, so
            # "CUT TO: [[why]]" is still a transition.
            seen = seen.strip(" \t")
        if len(inside) == 1 and seen == "":
            whole = raw.strip(" \t")
            kind = "note" if inside[0].mark == "[[" else "cut_text"
            # CHOICE: the text is all that stands between the marks, spaces and line ends included.
            own = (kind, whole[2:-2])
            if kind == "note":
                # A held line in a note is an empty line in its text.
                own = (kind, re.sub(r"(?m)^[ \t]+$", "", own[1]))
        elif inside and seen == "":
            seen = raw  # CHOICE: two or more of them on a line and nothing else: an action line
        lines.append(Line(raw, seen, own))
    return lines


def is_blank_at(lines: list[Line], i: int) -> bool:
    """Whether line i counts as an empty line for its neighbors.

    The ends of the script do. CHOICE: so does a note or cut text on lines of its own, because the
    syntax page removes them in parsing, and its boneyard example only reads as meant that way.
    """
    return not 0 <= i < len(lines) or lines[i].blank or lines[i].own is not None


def is_name(seen: str) -> bool:
    name = re.sub(r"\([^()]*\)", "", seen).rstrip(" \t").removesuffix("^")
    # D9: at least one capital letter. Extensions in brackets may be in any case.
    return any(c.isupper() for c in name) and not any(c.islower() for c in name)


def starts_speech(lines: list[Line], i: int) -> bool:
    """A name has an empty line before it and none after it."""
    if not is_blank_at(lines, i - 1) or not is_name(lines[i].seen.lstrip(" \t")):
        return False
    below = i + 1
    while below < len(lines) and lines[below].own:
        below += 1
    # CHOICE: the line below needs something on it. Two spaces alone do not make a speech.
    return below < len(lines) and not lines[below].blank


def kind_outside_speech(lines: list[Line], i: int) -> tuple[str, str]:
    """The kind and text of a line that is not blank and not in a speech."""
    raw = lines[i].raw
    body = raw.lstrip(" \t")  # indenting only means something in action
    seen = lines[i].seen.lstrip(" \t")
    blank_before = is_blank_at(lines, i - 1)

    # CHOICE: "===" needs an empty line before it. Directly under text it is text.
    if PAGE_BREAK.fullmatch(seen) and blank_before:
        return "page_break", ""
    # CHOICE: the spaces between a mark ("#", "=", "@", "~", ">") and the words belong to the mark.
    if section := SECTION.fullmatch(body):
        depth = min(len(section.group(1)), 255)
        return f"section_{depth}", section.group(2).lstrip(" \t")
    if body.startswith("=") and not PAGE_BREAK.fullmatch(body):
        return "synopsis", body[1:].lstrip(" \t")
    if body.startswith("!"):
        indent = raw[: len(raw) - len(body)]
        return "action", indent + body[1:]
    # CHOICE: "@" makes a name anywhere outside a speech, with or without lines around it.
    if body.startswith("@"):
        return "character", body[1:].lstrip(" \t")
    if body.startswith("~"):
        return "lyric", body[1:].lstrip(" \t")
    if body.startswith(">"):
        if seen.rstrip(" \t").endswith("<"):
            return "centered", body.rstrip(" \t")[1:].removesuffix("<").strip(" \t")
        return "transition", body[1:].lstrip(" \t")
    # CHOICE: a forced heading needs the empty line before it, like any heading.
    if blank_before and len(body) > 1 and body[0] == "." and body[1].isalnum():
        return "scene_heading", body[1:]
    if blank_before and HEADING.match(seen):
        return "scene_heading", body  # D9: no empty line needed after it
    # "CUT TO: " with a space behind the colon is action.
    if blank_before and is_blank_at(lines, i + 1) and seen.endswith("TO:") and seen == seen.upper():
        return "transition", body
    if starts_speech(lines, i):
        return "character", body
    return "action", raw


def paragraphs(lines: list[Line]) -> list[Paragraph]:
    found: list[Paragraph] = []
    in_speech = False
    blanks = 0
    joinable = False  # whether the next line may be one more line of the last paragraph

    def add(kind: str, text: str, may_join: bool = False) -> None:
        nonlocal blanks, joinable
        if may_join and joinable and found[-1].kind == kind:
            found[-1].text += "\n" + text
        else:
            found.append(Paragraph(kind, text, blanks))
        blanks = 0
        joinable = may_join

    for i, line in enumerate(lines):
        if line.own:
            # CHOICE: a note or cut text on lines of its own is its own paragraph wherever it
            # stands. A speech goes on behind it.
            add(*line.own)
        elif line.blank and not (in_speech and line.holds_speech_open):
            in_speech = False
            joinable = False
            blanks += 1
        elif in_speech:
            # CHOICE: in a speech only parentheticals and lyrics are told apart. "#", "=", "===",
            # ">", "!" and "@" are words that someone says.
            body = line.raw.lstrip(" \t")
            seen = line.seen.strip(" \t")
            if line.blank:
                add("dialogue", "", may_join=True)
            elif seen.startswith("(") and seen.endswith(")"):
                add("parenthetical", body)  # CHOICE: it opens and closes on one line
            elif body.startswith("~"):
                add("lyric", body[1:].lstrip(" \t"), may_join=True)
            else:
                add("dialogue", body, may_join=True)
        else:
            kind, text = kind_outside_speech(lines, i)
            # CHOICE: lines of action, of lyrics and of centered text that follow each other are
            # one paragraph each.
            add(kind, text, may_join=kind in ("action", "lyric", "centered"))
            in_speech = kind == "character"
    return found


def with_empty_paragraphs(found: list[Paragraph]) -> list[tuple[str, str]]:
    """D3: one blank line is spacing, each further one is an empty action paragraph."""
    result = []
    for number, paragraph in enumerate(found):
        if number > 0:  # blank lines at the start are not shown, and at the end there are none
            spacing = 2 if paragraph.kind == "scene_heading" else 1
            result += [("action", "")] * max(0, paragraph.blank_before - spacing)
        result.append((paragraph.kind, paragraph.text.replace("\n", LINE_BREAK)))
    return result


def is_hidden_block(paragraph: Paragraph) -> bool:
    """D13: the settings that Beat keeps at the end of a file."""
    text = paragraph.text.rstrip()
    return paragraph.kind == "cut_text" and "BEAT:" in text and text.endswith("END_BEAT")


def read(data: bytes) -> tuple[list[tuple[str, str]], list[tuple[str, list[str]]]]:
    """The paragraphs as kind and text, and the title page as keys and values."""
    lines = to_lines(data)
    title, taken = title_page(lines)
    found = paragraphs(glue("\n".join(lines[taken:])))
    if found and is_hidden_block(found[-1]):
        found.pop()
    return with_empty_paragraphs(found), title
