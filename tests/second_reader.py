# SPDX-License-Identifier: GPL-3.0-or-later
"""A second reader of Fountain, to settle arguments about the first one.

It is written from https://fountain.io/syntax/ and decisions D2, D3, D7 to D11, D13 and D14 of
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
import unicodedata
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

# D11, D14: the document cannot hold these (the list is D10 of typing-core), so they are taken out
# before anything is read. A line with only a form feed or a Ctrl+Z is therefore blank. A form feed
# does not end a paragraph.
# A vertical tab, U+0085 and U+2029 are line breaks inside a paragraph, as U+2028 is, so they never
# join two words.
BREAKS = re.compile("[\x0b\x85\u2029]")
UNSEEN = re.compile(
    "[\x00-\x08\x0c\x0e-\x1f\x7f-\x84\x86-\x9f\u200b\u202a-\u202e\ufdd0\ufdd1\ufeff]"
)
# Unseen too, but it is taken out later: between the two characters of a mark, as in "[\u2060[", it
# keeps them from being one. In a title page it holds blank space: D2 of `project-backbone`.
JOINER = "\u2060"

# D13: the whole inside of a block of Beat's settings. With anything else in it, it is ordinary.
BEAT_BLOCK = re.compile(
    r"\*?\s*(If you're seeing this, you can remove the following stuff -)?\s*"
    r"BEAT:((?!END_BEAT).)*END_BEAT\s*\*?",
    re.DOTALL,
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
    first: int = 0  # where in `raw` the first character of `seen` stands, spaces and tabs aside
    noted: bool = False  # whether there is a note or cut text in it
    several: bool = False  # whether it is nothing but two or more of them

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


def is_not_text(text: str) -> bool:
    """D14: more than one character in ten is a control character, as in UTF-16 read as UTF-8."""
    controls = sum(unicodedata.category(c) == "Cc" and c not in "\t\r\n" for c in text)
    return 10 * controls > len(text)


def to_lines(data: bytes) -> list[str]:
    # D10: anything but UTF-8 is refused. UnicodeDecodeError is a ValueError.
    text = data.decode("utf-8").removeprefix("\ufeff")
    if is_not_text(text):
        raise ValueError("this is not text, perhaps it is UTF-16")
    text = text.replace("\r\n", "\n").replace("\r", "\n")
    text = UNSEEN.sub("", BREAKS.sub(LINE_BREAK, text))
    lines = text.split("\n")
    if lines[-1] == "":
        lines.pop()  # the final newline does not make one more line
    return lines


def title_value(text: str) -> list[str]:
    """What a line of the title page has, if anything. Spaces and tabs at the edges mean nothing,
    unless they stand inside of a joiner."""
    text = text.strip(" \t")
    held = text.removeprefix(JOINER).removesuffix(JOINER)
    return [held.replace(JOINER, "")] if text else []


def title_page(lines: list[str]) -> tuple[list[tuple[str, list[str]]], int]:
    """The keys and values, and the number of lines they take up."""
    start = 0
    while start < len(lines) and lines[start].replace(JOINER, "").strip(" \t") == "":
        start += 1
    if start == len(lines):
        return [], 0
    # D14: keys start in the first column, in any case.
    key, colon, _ = lines[start].replace(JOINER, "").partition(":")
    is_said = lines[start].startswith(JOINER) and not key.startswith((" ", "\t")) and key != ""
    if not colon or (not is_said and key.lower() not in TITLE_KEYS):
        return [], 0

    entries: list[tuple[str, list[str]]] = []
    end = start
    # D14: the block ends at the first blank line.
    while end < len(lines) and lines[end].strip(" \t") != "":
        line = lines[end].replace(JOINER, "")
        indented = line.startswith(("\t", "   "))
        key, colon, _ = line.partition(":")
        if colon and not indented and not line.startswith(" "):
            entries.append((key, title_value(lines[end].partition(":")[2])))
        else:
            # D14: a line without a key continues the value above, indented or not.
            entries[-1][1].extend(title_value(lines[end]))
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
            # D14: look on from just behind the mark, so a later pair still counts.
            at = found.end()
            continue
        # D14: nothing nests.
        # CHOICE: a backslash does not escape the opening mark.
        at = close + 2
        spans.append(Span(found.start(), at, mark))
    return spans


def glue(text: str) -> list[Line]:
    """Cuts the script into lines, but never inside a note or cut text."""
    spans = find_spans(text)
    # The marks have been found, so the joiners can go. The notes move up accordingly.
    for span in spans:
        span.start -= text.count(JOINER, 0, span.start)
        span.end -= text.count(JOINER, 0, span.end)
    text = text.replace(JOINER, "")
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
        outside = (
            i
            for i, c in enumerate(raw)
            if c not in " \t" and not any(x.start <= start + i < x.end for x in inside)
        )
        line = Line(raw, seen, first=next(outside, 0), noted=bool(inside))
        if inside:
            # D14: they do not count when the kind is judged. A space behind a colon still does,
            # so "CUT TO: [[why]]" is action.
            line.seen = seen
            bare = seen.strip(" \t")
            if bare == "" and len(inside) == 1:
                # D14: the text is exactly what is inside.
                kind = "note" if inside[0].mark == "[[" else "cut_text"
                line.own = (kind, raw.strip(" \t")[2:-2])
            elif bare == "":
                line.seen, line.several = raw, True
        lines.append(line)
    return lines


def is_blank_after(lines: list[Line], i: int) -> bool:
    """Whether there is an empty line behind line i, as a transition needs.

    CHOICE: the end of the script counts, and so does a note or cut text on lines of its own,
    because the syntax page removes them in parsing, and its boneyard example only reads that way.
    """
    below = i + 1
    return below >= len(lines) or lines[below].blank or lines[below].own is not None


def is_name(seen: str) -> bool:
    name = re.sub(r"\([^()]*\)", "", seen).rstrip(" \t").removesuffix("^")
    # D9: at least one capital letter. Extensions in brackets may be in any case.
    return any(c.isupper() for c in name) and not any(c.islower() for c in name)


def has_text_below(lines: list[Line], i: int) -> bool:
    """D14: a line of capitals is a name only with text on the line below."""
    below = i + 1
    # CHOICE: a note in between is looked past, as it does not end a speech either.
    while below < len(lines) and lines[below].own:
        below += 1
    # CHOICE: two spaces alone are not text.
    return below < len(lines) and not lines[below].blank


def kind_outside_speech(lines: list[Line], i: int, blank_before: bool) -> tuple[str, str]:
    """The kind and text of a line that is not blank and not in a speech."""
    line = lines[i]
    raw = line.raw
    body = raw.lstrip(" \t")  # D14: indenting only means something in action
    seen = line.seen.lstrip(" \t")

    def without(mark: str) -> str:
        """The text without its force mark, which may stand behind a note."""
        return (raw[: line.first] + raw[line.first + len(mark) :]).lstrip(" \t")

    if line.several:
        return "action", raw  # D14
    # D14: "===" needs a blank line before. Directly under text it is text. With anything beside
    # it, a note too, it is not a page break but a synopsis, further down.
    page_break = PAGE_BREAK.fullmatch(seen) and not line.noted
    if page_break:
        return ("page_break", "") if blank_before else ("action", raw)
    # D14: the spaces after "#", "=", "@", "~" and ">" belong to the mark.
    if section := SECTION.fullmatch(seen):
        marks = section.group(1)
        return f"section_{min(len(marks), 255)}", without(marks)
    if seen.startswith("="):
        return "synopsis", without("=")
    if seen.startswith("!"):
        return "action", raw[: line.first] + raw[line.first + 1 :]
    # D14: "@" makes a name with or without lines around it.
    if seen.startswith("@"):
        return "character", without("@")
    if seen.startswith("~"):
        return "lyric", without("~")
    if seen.startswith(">"):
        rest = without(">")
        if seen.rstrip(" \t").endswith("<"):
            before, _, after = rest.rpartition("<")
            return "centered", (before + after).strip(" \t")
        return "transition", rest
    # D14: a forced heading needs a blank line before, like any heading.
    if blank_before and len(seen) > 1 and seen[0] == "." and seen[1].isalnum():
        return "scene_heading", without(".")
    if blank_before and HEADING.match(seen):
        return "scene_heading", body  # D9: no empty line needed after it
    # "CUT TO: " with a space behind the colon is action.
    if blank_before and is_blank_after(lines, i) and seen.endswith("TO:") and seen == seen.upper():
        return "transition", body
    if blank_before and is_name(seen) and has_text_below(lines, i):
        return "character", body
    return "action", raw


def paragraphs(lines: list[Line]) -> list[Paragraph]:
    found: list[Paragraph] = []
    in_speech = False
    blanks = 0
    joinable = False  # whether the next line may be one more line of the last paragraph
    blank_before = True  # D14: what counts as a blank line before. The start of the script does.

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
            # D14: a note or cut text on lines of its own is its own paragraph, and a speech goes on
            # behind it.
            add(*line.own)
            blank_before = True
        elif line.blank and not (in_speech and line.holds_speech_open):
            in_speech = False
            joinable = False
            blanks += 1
            blank_before = True
        elif in_speech:
            # D14: in a speech only parentheticals and lyrics are told apart. "#", "=", "===",
            # ">", "!" and "@" are words that someone says.
            body = line.raw.lstrip(" \t")
            seen = line.seen.strip(" \t")
            if line.blank:
                add("dialogue", "", may_join=True)
            elif seen.startswith("(") and seen.endswith(")"):
                add("parenthetical", body)  # D14: on a line of its own
            elif body.startswith("~"):
                add("lyric", body[1:].lstrip(" \t"), may_join=True)
            else:
                add("dialogue", body, may_join=True)
        else:
            kind, text = kind_outside_speech(lines, i, blank_before)
            # D14: a section, synopsis or page break counts as a blank line before what follows.
            # A scene heading does not.
            blank_before = kind in ("synopsis", "page_break") or kind.startswith("section_")
            # D14: lines of action, of a lyric or of centered text that follow each other are one
            # paragraph.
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
    return paragraph.kind == "cut_text" and BEAT_BLOCK.fullmatch(paragraph.text) is not None


def read(data: bytes) -> tuple[list[tuple[str, str]], list[tuple[str, list[str]]]]:
    """The paragraphs as kind and text, and the title page as keys and values."""
    lines = to_lines(data)
    title, taken = title_page(lines)
    found = paragraphs(glue("\n".join(lines[taken:])))
    while found and is_hidden_block(found[-1]):
        found.pop()
    return with_empty_paragraphs(found), title
