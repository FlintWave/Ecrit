# SPDX-License-Identifier: GPL-3.0-or-later
"""A second reader of Fountain, to settle arguments about the first one.

It is written from https://fountain.io/syntax/, decisions D2, D3, D7 to D11 and D13 to D15 of
`openspec/changes/fountain-file/design.md`, and "Settled between the two readers" under D2 of
`openspec/changes/archive/2026-12-26-project-backbone/design.md`, and from no parser. It is meant to be easy to follow,
not fast. A comment that starts with "CHOICE:" marks a place where those sources leave something
open, and "SETTLED:" one where the two readers differed.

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

# D11, D14: the document cannot hold these (the list is D10 of typing-core). A line is judged as if
# they were not there, so one with only a form feed or a Ctrl+Z is blank, and they are taken out of
# the text. A form feed does not end a paragraph.
# SETTLED: they are there while notes and cut text are looked for. A mark is two characters side by
# side, and with one of these in between it is none.
# A word joiner is one of them. In a title page it holds blank space: D2 of `project-backbone`.
JOINER = "\u2060"
# SETTLED: a vertical tab, U+0085, U+2028 and U+2029 are judged like the others. In the text they
# are line breaks, so they never join two words.
BREAKS = "\x0b\x85\u2028\u2029"
UNSEEN = f"\x00-\x08\x0c\x0e-\x1f\x7f-\x84\x86-\x9f\u200b{JOINER}\u202a-\u202e\ufdd0\ufdd1\ufeff"

# D13: the whole inside of a block of Beat's settings. With anything else in it, it is ordinary.
# SETTLED: stars and blank space at its ends are nothing else, but a character nobody sees is. The
# settings end with the last END_BEAT.
BEAT_BLOCK = re.compile(
    r"[* \t\n]*(If you['’]re seeing this, you can remove the following stuff -[* \t\n]*)?"
    r"BEAT:.*END_BEAT[* \t\n]*",
    re.DOTALL,
)


def judged(text: str) -> str:
    """What counts when it is decided what something is."""
    return re.sub(f"[{UNSEEN}{BREAKS}]", "", text)


def cleaned(text: str) -> str:
    """What of a text goes into the document."""
    return re.sub(f"[{UNSEEN}]", "", re.sub(f"[{BREAKS}]", "\n", text))


def without_indent(text: str) -> str:
    """D14: spaces and tabs in front only mean something in action. What nobody sees goes with
    them."""
    return re.sub(f"^[ \t{UNSEEN}{BREAKS}]+", "", text)


def without_ends(text: str) -> str:
    """The same at both ends."""
    return without_indent(without_indent(text)[::-1])[::-1]


def is_blank(text: str) -> bool:
    return judged(text).strip(" \t") == ""


def holds_a_blank_line(text: str) -> bool:
    """D3: two or more spaces, and nothing else. A line with a tab in it holds nothing."""
    return re.fullmatch("  +", judged(text)) is not None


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
    seen: list[int]  # where in `raw` the characters stand by which the kind is judged
    own: tuple[str, str] | None = None  # (kind, inside) if it is nothing but a note or cut text
    noted: bool = False  # whether there is a note or cut text in it
    several: bool = False  # whether it is nothing but two or more of them

    @property
    def judged(self) -> str:
        """The line without notes, cut text, what nobody sees, and the indent."""
        return "".join(self.raw[at] for at in self.seen).lstrip(" \t")

    @property
    def blank(self) -> bool:
        return is_blank(self.raw)

    def around(self, first: int, last: int = 0) -> list[str]:
        """The pieces that are left without so many characters at the start of what is judged, and
        at its end. These are the marks."""
        seen = [at for at in self.seen if self.raw[at] not in " \t"]
        marks = seen[:first] + seen[len(seen) - last :]
        starts, ends = [0, *(at + 1 for at in marks)], [*marks, len(self.raw)]
        return [self.raw[start:end] for start, end in zip(starts, ends, strict=True)]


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
    text = data.decode("utf-8")
    if is_not_text(text):
        raise ValueError("this is not text, perhaps it is UTF-16")
    text = text.removeprefix("\ufeff").replace("\r\n", "\n").replace("\r", "\n")
    lines = text.split("\n")
    if lines[-1] == "":
        lines.pop()  # the final newline does not make one more line
    return lines


def title_value(text: str) -> list[str]:
    """What a line of the title page has, if anything. Spaces, tabs and what nobody sees mean
    nothing at the edges, unless they stand inside of a joiner."""
    edge = f"[ \t{UNSEEN}{BREAKS}]".replace(JOINER, "")
    text = re.sub(f"^{edge}+|{edge}+$", "", text)
    held = text.removeprefix(JOINER).removesuffix(JOINER)
    return [cleaned(held)] if text else []


def title_key(line: str) -> str:
    """The key that a line of the title page starts with, or nothing.

    D14: keys start in the first column. SETTLED: blank space in front of the colon is not part of
    the key (D1 of `project-backbone`), and a colon with nothing in front of it is no key.
    """
    key, colon, _ = line.partition(":")
    if not colon or judged(key).startswith((" ", "\t")):
        return ""
    return cleaned(without_ends(key)).replace("\n", " ")


def title_page(lines: list[str]) -> tuple[list[tuple[str, list[str]]], int]:
    """The keys and values, and the number of lines they take up."""
    start = 0
    while start < len(lines) and is_blank(lines[start]):
        start += 1
    if start == len(lines):
        return [], 0
    # D8: the first key is a known one, in any case (D14), or a joiner in front of it says that it
    # is a key.
    key = title_key(lines[start])
    in_front = lines[start][: len(lines[start]) - len(without_indent(lines[start]))]
    if not key or (JOINER not in in_front and key.lower() not in TITLE_KEYS):
        return [], 0

    entries: list[tuple[str, list[str]]] = []
    end = start
    # D14: the block ends at the first blank line. A joiner alone in a line holds it.
    while end < len(lines) and (value := title_value(lines[end])):
        if key := title_key(lines[end]):
            entries.append((key, title_value(lines[end].partition(":")[2])))
        else:
            # D14: a line without a key continues the value above, indented or not.
            entries[-1][1].extend(value)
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
            is_blank(line) and not holds_a_blank_line(line) for line in inner_lines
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
    breaks = [
        i for i, c in enumerate(text) if c == "\n" and not any(s.start < i < s.end for s in spans)
    ]
    lines = []
    for start, end in zip([0, *(b + 1 for b in breaks)], [*breaks, len(text)], strict=True):
        raw = text[start:end]
        inside = [s for s in spans if start <= s.start and s.end <= end]
        # D14: they do not count when the kind is judged. A space behind a colon still does, so
        # "CUT TO: [[why]]" is action.
        seen = [
            i
            for i, c in enumerate(raw)
            if judged(c) and not any(x.start <= start + i < x.end for x in inside)
        ]
        line = Line(raw, seen, noted=bool(inside))
        if inside and line.judged == "":
            if len(inside) == 1:
                # D14: the text is exactly what is inside.
                kind = "note" if inside[0].mark == "[[" else "cut_text"
                line.own = (kind, text[inside[0].start + 2 : inside[0].end - 2])
            else:
                line.several = True
        lines.append(line)
    return lines


def is_blank_after(lines: list[Line], i: int) -> bool:
    """Whether there is an empty line behind line i, as a transition needs.

    CHOICE: the end of the script counts, and so does a note or cut text on lines of its own,
    because the syntax page removes them in parsing, and its boneyard example only reads that way.
    """
    below = i + 1
    return below >= len(lines) or lines[below].blank or lines[below].own is not None


def in_capitals(text: str) -> bool:
    """SETTLED: whether no letter is a small one. Letters that are neither do not matter."""
    return not any(c.islower() for c in text)


def is_name(seen: str) -> bool:
    name, bracket, rest = seen.partition("(")
    # D9: at least one capital letter. SETTLED: it stands in front of the brackets.
    if not any(c.isupper() for c in name) or not in_capitals(name):
        return False
    # Extensions in brackets may be in any case. D14: behind them only more brackets and "^" follow.
    behind = bracket + rest
    depth = opened = 0
    for at, c in enumerate(behind):
        if c == "(":
            opened = at if depth == 0 else opened
            depth += 1
        elif c == ")" and depth > 0:
            depth -= 1
        elif depth == 0 and c not in "^ \t":
            return False
    # SETTLED: a bracket that is never closed opens no extension. It belongs to the name, so what is
    # behind it has to be in capitals, too.
    return depth == 0 or in_capitals(behind[opened:])


def has_text_below(lines: list[Line], i: int) -> bool:
    """D14: a line of capitals is a name only with text on the line below."""
    below = i + 1
    # CHOICE: a note in between is looked past, as it does not end a speech either.
    while below < len(lines) and lines[below].own:
        below += 1
    # CHOICE: two spaces alone are not text.
    return below < len(lines) and not lines[below].blank


def without_marks(line: Line, marks: int = 1) -> str:
    """The text without so many force marks, which may stand behind a note. D14: the spaces behind a
    mark belong to it."""
    *before, after = line.around(marks)
    return without_indent("".join(before) + without_indent(after))


def is_letter_or_number(c: str) -> bool:
    """SETTLED: letters are those that Unicode calls alphabetic, so one in a circle is, too. Python
    does not know this of the combining marks that are, such as vowel signs, so here they are none.
    No word starts with one."""
    return c.isalnum() or c.isupper() or c.islower()


def has_open_mark(text: str, mark: str) -> bool:
    """Whether a note or cut text is opened in a text and not closed."""
    for span in reversed(find_spans(text)):
        text = text[: span.start] + "\n" + text[span.end :]
    return mark in text


def would_hide_words(above: str, below: str) -> bool:
    """D15: whether a mark in one line would find an end in the next that it does not have in the
    file, if both were one paragraph. What can be seen would then be hidden."""
    return any(end in below and has_open_mark(above, mark) for mark, end in CLOSING.items())


def kind_outside_speech(lines: list[Line], i: int, blank_before: bool) -> tuple[str, str]:
    """The kind and text of a line that is not blank and not in a speech."""
    line = lines[i]
    raw = line.raw
    body = without_indent(raw)
    seen = line.judged

    if line.several:
        return "action", raw  # D14
    # D14: "===" needs a blank line before. Directly under text it is text. With anything beside
    # it, a note too, it is not a page break but a synopsis, further down.
    page_break = PAGE_BREAK.fullmatch(seen) and not line.noted
    if page_break:
        return ("page_break", "") if blank_before else ("action", raw)
    # D14: the spaces after "#", "=", "@", "~" and ">" belong to the mark.
    if section := SECTION.fullmatch(seen):
        depth = min(len(section.group(1)), 255)  # SETTLED: those beyond that are words
        return f"section_{depth}", without_marks(line, depth)
    if seen.startswith("="):
        return "synopsis", without_marks(line)
    if seen.startswith("!"):
        return "action", "".join(line.around(1))
    # D14: "@" makes a name with or without lines around it.
    if seen.startswith("@"):
        return "character", without_marks(line)
    if seen.startswith("~"):
        return "lyric", without_marks(line)
    if seen.startswith(">"):
        if seen.rstrip(" \t").endswith("<"):
            # SETTLED: spaces between the text and the marks belong to the marks, and there are none
            # at the ends of the text.
            before, inside, after = line.around(1, 1)
            text = before + without_ends(inside) + after
            return "centered", without_ends(text)
        return "transition", without_marks(line)
    # D14: a forced heading needs a blank line before, like any heading.
    if blank_before and len(seen) > 1 and seen[0] == "." and is_letter_or_number(seen[1]):
        return "scene_heading", without_marks(line)
    if blank_before and HEADING.match(seen):
        return "scene_heading", body  # D9: no empty line needed after it
    # "CUT TO: " with a space behind the colon is action.
    if blank_before and is_blank_after(lines, i) and seen.endswith("TO:") and in_capitals(seen):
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
        text = cleaned(text)
        goes_on = may_join and joinable and found[-1].kind == kind
        if goes_on and not would_hide_words(found[-1].text, text):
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
        elif line.blank and not (in_speech and holds_a_blank_line(line.raw)):
            in_speech = False
            joinable = False
            blanks += 1
            blank_before = True
        elif in_speech:
            # D14: in a speech only parentheticals and lyrics are told apart. "#", "=", "===",
            # ">", "!" and "@" are words that someone says.
            body = without_indent(line.raw)
            seen = line.judged.rstrip(" \t")
            if line.blank:
                add("dialogue", "", may_join=True)
            elif seen.startswith("(") and seen.endswith(")"):
                add("parenthetical", body)  # D14: on a line of its own
            elif seen.startswith("~"):
                add("lyric", without_marks(line), may_join=True)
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


def without_hidden_blocks(lines: list[Line]) -> list[Line]:
    """D13: Beat keeps its settings at the end of a file. SETTLED: what is blank behind them belongs
    to the end, too, also where it would hold a speech."""
    shown = len(lines)
    for i in reversed(range(len(lines))):
        kind, inside = lines[i].own or ("", "")
        if kind == "cut_text" and BEAT_BLOCK.fullmatch(inside):
            shown = i
        elif not lines[i].blank:
            break
    return lines[:shown]


def read(data: bytes) -> tuple[list[tuple[str, str]], list[tuple[str, list[str]]]]:
    """The paragraphs as kind and text, and the title page as keys and values."""
    lines = to_lines(data)
    title, taken = title_page(lines)
    found = paragraphs(without_hidden_blocks(glue("\n".join(lines[taken:]))))
    return with_empty_paragraphs(found), title
