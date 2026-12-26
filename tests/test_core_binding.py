# SPDX-License-Identifier: GPL-3.0-or-later
import ast
import inspect
import random
import sys
import threading
from collections.abc import Callable, Iterator
from pathlib import Path
from types import ModuleType
from typing import Any, NamedTuple

import pytest

from ecrit import _core
from ecrit._core import CoreRefusal, Project

ROOT = Path(__file__).resolve().parent.parent
MIXED = "a😀é\u0301🇨🇦z"
KINDS = [
    *("scene_heading", "action", "character", "dialogue", "parenthetical", "transition"),
    *("lyric", "centered", "synopsis", "note", "page_break", "cut_text", "comic_page"),
    *("comic_panel", "section_0", "section_1", "section_255"),
]
ORIGINS = [
    *("typing", "paste", "drop", "input_method", "menu", "story_map", "outside_file"),
    *("restore", "dictation", "co_writer"),
]


SCRIPTS = [
    "INT. HUT 😀\n\nRain.",
    "JUN\n(low)\nHi.",
    "One.\n\n\n\nTwo.",
    "Title: A\n\nCUT TO:\n\nx",
    "MILK\nEGGS",
]


def units(text: str) -> bytes:
    """Text as Qt counts it: two bytes for each position."""
    return text.encode("utf-16-le")


def length(text: str) -> int:
    return len(units(text)) // 2


def cut(text: str, start: int, end: int | None = None) -> str:
    return units(text)[start * 2 : None if end is None else end * 2].decode("utf-16-le")


class Done(NamedTuple):
    """What an edit did to the draft."""

    notices: tuple[tuple, ...]
    anchor: tuple[str, int]
    cursor: tuple[str, int]
    label: str | None


class Page:
    """A project, the selection in its draft, and a copy of that which learns of changes only from
    notices."""

    def __init__(self, *texts: str, kind: str = "action") -> None:
        self.project = Project([(f"{n:032x}", kind, text) for n, text in enumerate(texts, 1)])
        self.draft = self.project.draft
        self.copy = self.paragraphs()
        self.fields = list(self.known_fields())
        self.now = 0
        self.anchor = self.cursor = (self.copy[-1][0], length(self.copy[-1][2]))

    def paragraphs(self) -> list[tuple[str, str, str]]:
        return self.project.snapshot(self.draft).paragraphs()

    def known_fields(self) -> tuple[tuple[str, str], ...]:
        return self.project.snapshot(self.draft).fields()

    @property
    def version(self) -> int:
        return self.project.version(self.draft)

    @property
    def texts(self) -> list[str]:
        return [text for _, _, text in self.paragraphs()]

    def do(self, name: str, *args: Any) -> Done:
        """Calls a method with the clock and the selection, and follows what it answers."""
        before, call = self.version, getattr(self.project, name)
        if name in ("undo", "redo"):
            outcome = call(self.now)
        elif name.endswith("_field"):
            outcome = call(self.draft, *args, self.now, (self.draft, self.anchor, self.cursor))
        else:
            outcome = call(self.draft, *args, self.now, self.anchor, self.cursor)
        [(part, was, now, notices)] = outcome.changes
        assert (part, was, now) == (self.draft, before, before + len(notices))
        for notice in notices:
            self.follow(*notice)
        assert self.copy == self.paragraphs()
        assert tuple(self.fields) == self.known_fields()
        assert now == self.version
        document, anchor, cursor = outcome.selection
        assert document == self.draft
        for para, at in (anchor, cursor):
            text = self.project.text(self.draft, para)
            assert cut(text, 0, at) + cut(text, at) == text
        self.anchor, self.cursor = anchor, cursor
        return Done(notices, anchor, cursor, outcome.label)

    def put(self, text: str, origin: str = "typing") -> Done:
        return self.do("replace", self.anchor, self.cursor, text, origin)

    def paste(self, paras: list[tuple[str | None, str, str]]) -> Done:
        return self.do("insert_paras", self.anchor, self.cursor, paras, "paste")

    def row(self, para: str) -> int:
        [row] = [row for row, (known, _, _) in enumerate(self.copy) if known == para]
        return row

    def after(self, para: str | None) -> int:
        return 0 if para is None else self.row(para) + 1

    def field(self, name: str) -> int:
        return [own for own, _ in self.fields].index(name)

    def follow(self, name: str, *args: Any) -> None:
        match name, *args:
            case "text_inserted", para, at, new:
                para, kind, text = self.copy[row := self.row(para)]
                self.copy[row] = (para, kind, cut(text, 0, at) + new + cut(text, at))
            case "text_deleted", para, start, end:
                para, kind, text = self.copy[row := self.row(para)]
                self.copy[row] = (para, kind, cut(text, 0, start) + cut(text, end))
            case "split", para, at, (new, new_kind):
                para, kind, text = self.copy[row := self.row(para)]
                below = (new, new_kind, cut(text, at))
                self.copy[row : row + 1] = [(para, kind, cut(text, 0, at)), below]
            case "joined", first, at, second:
                para, kind, text = self.copy[row := self.row(first)]
                assert (length(text), self.copy[row + 1][0]) == (at, second)
                self.copy[row : row + 2] = [(para, kind, text + self.copy[row + 1][2])]
            case "kind_changed", para, kind:
                self.copy[row] = (para, kind, self.copy[row := self.row(para)][2])
            case "paras_inserted", after, paras:
                row = self.after(after)
                self.copy[row:row] = paras
            case "paras_deleted", ids:
                row = self.row(ids[0])
                assert tuple(para for para, _, _ in self.copy[row : row + len(ids)]) == ids
                del self.copy[row : row + len(ids)]
            case "paras_moved", ids, after:
                row = self.row(ids[0])
                moved = self.copy[row : row + len(ids)]
                assert tuple(para for para, _, _ in moved) == ids
                del self.copy[row : row + len(ids)]
                row = self.after(after)
                self.copy[row:row] = moved
            case "field_set", name, text:
                self.fields[self.field(name)] = (name, text)
            case "field_added", after, name, text:
                self.fields.insert(0 if after is None else self.field(after) + 1, (name, text))
            case "field_removed", name:
                del self.fields[self.field(name)]
            case _:
                raise AssertionError(f"unknown notice {name}")


def refusal(call: Callable[[], object]) -> CoreRefusal:
    with pytest.raises(CoreRefusal) as caught:
        call()
    return caught.value


# Positions.


@pytest.mark.parametrize("at", range(length(MIXED) + 3))
def test_every_position_in_mixed_text(at: int) -> None:
    page = Page(MIXED)
    page.anchor = page.cursor = (page.copy[0][0], at)
    halves = {2, 6, 8}
    if at in halves or at > length(MIXED):
        for name, *args in (
            ("replace", page.cursor, page.cursor, "x", "typing"),
            ("split", page.cursor, "note"),
            ("move_range", (page.cursor[0], 0), (page.cursor[0], 1), page.cursor),
        ):
            assert refusal(lambda n=name, a=args: page.do(n, *a)).reason == "out_of_range"
        assert page.texts == [MIXED]
        assert page.version == 0
        return

    outcome = page.put("x")
    assert page.texts == [cut(MIXED, 0, at) + "x" + cut(MIXED, at)]
    assert outcome.notices == (("text_inserted", page.cursor[0], at, "x"),)
    assert outcome.anchor == outcome.cursor == (page.cursor[0], at + 1)
    assert page.do("undo").cursor == (page.cursor[0], at)

    page.put("😀")
    assert page.cursor == (page.cursor[0], at + 2)


def test_every_range_in_mixed_text() -> None:
    places = [0, 1, 3, 4, 5, 7, 9, 10]
    for start in places:
        for end in places:
            page = Page("above", MIXED)
            para = page.cursor[0]
            page.anchor, page.cursor = (para, start), (para, end)
            low, high = min(start, end), max(start, end)
            if low == high:
                assert refusal(lambda page=page: page.put("")).reason == "nothing"
                continue
            assert page.put("").notices == (("text_deleted", para, low, high),)
            assert page.texts == ["above", cut(MIXED, 0, low) + cut(MIXED, high)]
            outcome = page.do("undo")
            assert (outcome.anchor, outcome.cursor) == ((para, start), (para, end))


def test_positions_are_those_of_the_moment() -> None:
    page = Page("😀😀one", "two😀", "😀three")
    page.anchor, page.cursor = (page.copy[0][0], 2), (page.copy[2][0], 2)
    page.put("😀")
    assert page.texts == ["😀😀three"]
    page.do("undo")
    assert page.texts == ["😀😀one", "two😀", "😀three"]
    page.do("redo")
    assert page.cursor == (page.copy[0][0], 4)


def test_half_a_letter_in_the_text_is_refused() -> None:
    page = Page("one")
    error = refusal(lambda: page.put("a\ud83d"))
    assert error.reason == "bad_text"
    assert refusal(lambda: Project([(None, "action", "\ude00")])).reason == "bad_text"
    assert page.texts == ["one"]


def test_line_breaks_inside_a_paragraph_are_those_of_qt() -> None:
    page = Page("a\u2028b\nc")
    assert page.texts == ["a\u2028b\u2028c"]
    assert page.project.text(page.draft, page.cursor[0]) == "a\u2028b\u2028c"
    outcome = page.put("d\u2028e\vf")
    assert outcome.notices[0][3] == "d\u2028e\u2028f"
    page.anchor = page.cursor = (page.cursor[0], 1)
    page.put("\n")
    assert page.texts == ["a", "\u2028b\u2028cd\u2028e\u2028f"]


# Edits.


def paras_of(project: Any) -> list[tuple[str, str, str]]:
    return project.snapshot(project.draft).paragraphs()


def test_a_new_project() -> None:
    project = Project()
    [(para, kind, text)] = paras_of(project)
    assert (len(para), kind, text) == (32, "action", "")
    assert project.parts() == ((project.draft, "draft", 0), (project.id, "project", 0))
    assert not project.is_older

    same = "0" * 31 + "7"
    paras = [(same, "note", "a"), (None, "lyric", "b"), (same, "action", "c")]
    paras = paras_of(Project(paras))
    assert paras[0] == (same, "note", "a")
    assert [(kind, text) for _, kind, text in paras[1:]] == [("lyric", "b"), ("action", "c")]
    assert len({para for para, _, _ in paras}) == 3


def test_replace_over_several_paragraphs() -> None:
    page = Page("one", "two", "three")
    page.anchor, page.cursor = (page.copy[0][0], 1), (page.copy[2][0], 2)
    before = page.copy.copy()
    page.put("x\r\ny\x0cz", "paste")
    assert page.texts == ["ox", "y", "zree"]
    outcome = page.do("undo")
    assert outcome.label == "Paste"
    assert page.copy == before
    assert (page.anchor, page.cursor) == ((before[0][0], 1), (before[2][0], 2))


def test_split_change_kind_and_move() -> None:
    page = Page("INT. BARN", "Dust.", kind="scene_heading")
    first, second = page.copy[0][0], page.copy[1][0]
    outcome = page.do("split", (first, 9), "action")
    [(name, para, at, new)] = outcome.notices
    assert (name, para, at, new[1:]) == ("split", first, 9, ("action",))
    assert outcome.cursor == (new[0], 0)

    outcome = page.do("change_kind", [second, new[0]], "section_3")
    assert len(outcome.notices) == 2
    assert outcome.cursor == (new[0], 0)
    assert page.do("move", [new[0], second], None).notices == (
        ("paras_moved", (new[0], second), None),
    )
    assert page.texts == ["", "Dust.", "INT. BARN"]
    assert page.do("move", (new[0],), first).notices == (("paras_moved", (new[0],), first),)
    assert [page.do("undo").label for _ in range(4)] == [
        *("Move Paragraphs", "Move Paragraphs", "Change Type", "Split Paragraph")
    ]
    assert page.copy == [(first, "scene_heading", "INT. BARN"), (second, "scene_heading", "Dust.")]


def test_move_range() -> None:
    page = Page("😀 one", "two", "three")
    first, second, third = (para for para, _, _ in page.copy)
    page.anchor, page.cursor = (first, 0), (first, 3)
    page.do("move_range", page.anchor, page.cursor, (third, 5))
    assert page.texts == ["one", "two", "three😀 "]
    assert page.cursor == (third, 8)

    page.do("move_range", (first, 0), (second, 3), (third, 8))
    assert [para for para, _, _ in page.copy] == [third, first, second]
    assert refusal(lambda: page.do("move_range", (first, 0), (second, 0), (first, 2))).reason == (
        "nothing"
    )
    assert [page.do("undo").label for _ in range(2)] == ["Drop", "Drop"]


def test_insert_paras() -> None:
    page = Page("😀one", "", "three")
    first, second, third = (para for para, _, _ in page.copy)
    page.anchor = page.cursor = (first, 0)
    page.anchor = (first, 5)
    [cut_out] = page.copy[:1]
    page.put("", "menu")
    page.anchor, page.cursor = (first, 0), (second, 0)
    page.do("undo")

    # Cut and pasted it is the same paragraph, and a second time it is a copy.
    page.anchor, page.cursor = (first, 0), (second, 0)
    page.put("", "menu")
    page.anchor = page.cursor = (third, 5)
    outcome = page.paste([cut_out])
    assert page.copy[-1] == cut_out
    assert outcome.cursor == (first, 5)
    page.paste([cut_out])
    assert page.copy[-1][0] != first
    assert page.copy[-1][1:] == cut_out[1:]

    # An empty paragraph makes room, and words are parted.
    page.do("insert_paras", (second, 0), (second, 0), [(None, "note", "a\u2028b")], "drop")
    assert page.texts == ["a\u2028b", "three", "😀one", "😀one"]
    page.anchor = page.cursor = (first, 2)
    page.paste([(None, "lyric", "x"), (None, "note", "y")])
    assert page.texts == ["a\u2028b", "three", "😀", "x", "y", "one", "😀one"]
    labels = [page.do("undo").label for _ in range(5)]
    assert labels == ["Paste", "Drop", "Paste", "Paste", "Delete"]
    assert page.texts == ["😀one", "", "three"]

    before = page.version
    for place, paras, reason in (
        ((first, 1), [(None, "note", "x")], "out_of_range"),
        ((first, 0), [], "nothing"),
        ((first, 0), [(None, "verse", "x")], "unknown_kind"),
        ((first, 0), [("X", "note", "x")], "unknown_paragraph"),
        ((first, 0), [(None, "note", "\ud83d")], "bad_text"),
    ):
        error = refusal(lambda p=place, q=paras: page.do("insert_paras", p, p, q, "paste"))
        assert error.reason == reason
    assert page.version == before


def test_insert_paras_over_a_range() -> None:
    page = Page("😀one", "two", "three😀")
    first, _, third = (para for para, _, _ in page.copy)
    before = page.copy.copy()
    new = [("a" * 32, "scene_heading", "INT. LOFT"), ("b" * 32, "action", "Hay. 😀")]

    # Words at both ends stay in their own paragraphs, whichever way the range was selected.
    for anchor, cursor in (((first, 3), (third, 5)), ((third, 5), (first, 3))):
        page.anchor, page.cursor = anchor, cursor
        outcome = page.paste(new)
        assert page.copy == [(first, "action", "😀o"), *new, (third, "action", "😀")]
        assert outcome.cursor == ("b" * 32, 7)
        outcome = page.do("undo")
        assert (outcome.anchor, outcome.cursor) == (anchor, cursor)
        assert page.copy == before

    # Over whole paragraphs, over everything, and over itself with the same IDs.
    page.anchor, page.cursor = (first, 0), (third, 0)
    page.paste(new)
    assert page.copy == [*new, before[2]]
    page.do("undo")
    page.paste(before[:2])
    assert page.copy == before
    assert page.do("undo").label == "Paste"
    page.anchor, page.cursor = (first, 0), (third, 7)
    page.paste(new)
    assert page.copy == new
    page.do("undo")
    assert page.copy == before

    # Nothing to paste takes nothing away.
    assert refusal(lambda: page.paste([])).reason == "nothing"
    page.anchor = (first, 1)
    assert refusal(lambda: page.paste(new)).reason == "out_of_range"
    assert page.copy == before


def test_pasted_text_with_the_shape_of_a_script_arrives_as_one() -> None:
    page = Page("😀one")
    [(first, _, _)] = page.copy
    page.anchor = page.cursor = (first, 3)
    outcome = page.do(
        "paste", page.anchor, page.cursor, "INT. HUT 😀\r\n\r\nJUN\r\nHi 😀.", "paste"
    )
    assert [(kind, text) for _, kind, text in page.copy] == [
        ("action", "😀o"),
        ("scene_heading", "INT. HUT 😀"),
        ("character", "JUN"),
        ("dialogue", "Hi 😀."),
        ("action", "ne"),
    ]
    assert outcome.cursor == (page.copy[3][0], 6)
    assert page.do("undo").label == "Paste"
    assert page.texts == ["😀one"]


def test_pasted_text_without_a_shape_is_words() -> None:
    page = Page("", kind="character")
    page.do("paste", page.anchor, page.cursor, "Jun\nHi.", "drop")
    assert [(kind, text) for _, kind, text in page.copy] == [
        ("character", "Jun"),
        ("dialogue", "Hi."),
    ]
    assert page.do("undo").label == "Drop"
    assert refusal(lambda: page.do("paste", page.anchor, page.cursor, "\0", "paste")).reason == (
        "nothing"
    )


def test_enter_gives_back_what_backspace_joined() -> None:
    page = Page("Hello.", "EXT. FIELD")
    first, second = (para for para, _, _ in page.copy)
    page.do("change_kind", [second], "scene_heading")
    before = page.copy.copy()
    for enter in (lambda: page.put("\n"), lambda: page.do("split", (first, 6), "note")):
        page.anchor, page.cursor = (first, 6), (second, 0)
        page.put("")
        page.anchor = page.cursor = (first, 6)
        assert enter().cursor == (second, 0)
        assert page.copy == before


def test_steps_and_labels() -> None:
    page = Page("")
    assert page.project.labels() == (None, None)
    for letter in "ab":
        page.put(letter)
    page.project.end_step()
    page.put("c")
    page.now += 2_000
    page.put("d")
    assert page.project.labels() == ("Typing", None)
    left = []
    while page.project.labels()[0]:
        page.do("undo")
        left.append(page.texts[0])
    assert left == ["abc", "ab", ""]
    assert page.project.labels() == (None, "Typing")
    assert refusal(lambda: page.do("undo")).reason == "nothing"
    page.do("redo")
    assert page.texts == ["ab"]


@pytest.mark.parametrize("seed", range(4))
def test_a_copy_follows_random_edits(seed: int) -> None:
    pick = random.Random(seed)
    page = Page(MIXED, "", "Rain. 😀", MIXED)
    pieces = ["a", " ", "😀", "e\u0301", "\n", "\u2028", "x\r\n😀y", ". ", "", "\0", "👩\u200d🚀"]

    def place(near: int | None = None) -> tuple[str, int]:
        row = pick.randrange(len(page.copy)) if near is None else near + pick.randrange(3)
        para, _, text = page.copy[min(row, len(page.copy) - 1)]
        return para, length(text[: pick.randrange(len(text) + 1)])

    done = 0
    for _ in range(1_500):
        page.now += pick.randrange(400)
        if pick.random() < 0.2:
            page.cursor = place()
            page.anchor = place(page.row(page.cursor[0])) if pick.random() < 0.5 else page.cursor
            page.project.end_step()
        first = pick.randrange(len(page.copy))
        ids = [para for para, _, _ in page.copy[first : first + pick.randint(1, 3)]]
        after = pick.choice([None, *(para for para, _, _ in page.copy)])
        pasted = [
            (pick.choice([None, *ids]), pick.choice(KINDS), pick.choice(pieces))
            for _ in range(pick.randint(1, 3))
        ]
        edits: list[Callable[[], object]] = [
            lambda: page.put(pick.choice(pieces), pick.choice(ORIGINS)),
            lambda: page.put(pick.choice(pieces)),
            lambda: page.put(pick.choice(pieces)),
            lambda: page.do("move_range", page.anchor, page.cursor, place()),
            lambda: page.do(
                "paste", page.anchor, page.cursor, pick.choice(SCRIPTS), pick.choice(ORIGINS)
            ),
            lambda: page.do("split", page.cursor, pick.choice(KINDS)),
            lambda ids=ids: page.do("change_kind", ids, pick.choice(KINDS)),
            lambda ids=ids, after=after: page.do("move", ids, after),
            lambda pasted=pasted: page.do(
                "insert_paras", page.anchor, page.cursor, pasted, pick.choice(ORIGINS)
            ),
            lambda: page.do("undo"),
            lambda: page.do("redo"),
        ]
        try:
            pick.choice(edits)()
            done += 1
        except CoreRefusal as error:
            assert error.reason == "nothing"
    assert done > 700
    while page.project.labels()[0]:
        page.do("undo")
    assert page.texts == [MIXED, "", "Rain. 😀", MIXED]


# Names and refusals.


@pytest.mark.parametrize("kind", KINDS)
def test_every_kind_comes_back_as_it_went_in(kind: str) -> None:
    assert paras_of(Project([(None, kind, "x")]))[0][1] == kind


@pytest.mark.parametrize("kind", ["", "Action", "section", "section_", "section_256", "section_01"])
def test_unknown_kinds_are_refused(kind: str) -> None:
    assert refusal(lambda: Project([(None, kind, "")])).reason == "unknown_kind"


@pytest.mark.parametrize("origin", ORIGINS)
def test_every_origin_is_known(origin: str) -> None:
    Page("").put("x", origin)


@pytest.mark.parametrize("origin", ["undo", "redo", "", "Typing"])
def test_unknown_origins_are_refused(origin: str) -> None:
    page = Page("")
    assert refusal(lambda: page.put("x", origin)).reason == "unknown_origin"
    assert page.version == 0


def test_a_refusal_is_a_value_error_in_plain_words() -> None:
    page = Page("one")
    here, gone = page.cursor, ("f" * 32, 0)
    cases = [
        (("undo",), "nothing", "There is nothing to change."),
        (("replace", here, gone, "x", "typing"), "unknown_paragraph", "no longer in the script"),
        (("replace", here, ("ABC", 0), "x", "typing"), "unknown_paragraph", "not the ID"),
        (("replace", here, (here[0], 4), "x", "typing"), "out_of_range", "outside the text"),
        (("move", [here[0], here[0]], None), "not_together", "not next to each other"),
        (("change_kind", [], "note"), "nothing", "nothing"),
    ]
    for (name, *args), reason, words in cases:
        error = refusal(lambda name=name, args=args: page.do(name, *args))
        assert isinstance(error, ValueError)
        assert (error.reason, error.draft) == (reason, None)
        assert words in str(error)
        assert error.__cause__ is None
    page.anchor = gone
    assert refusal(lambda: page.put("x")).reason == "unknown_paragraph"
    assert refusal(lambda: page.project.text(page.draft, gone[0])).reason == "unknown_paragraph"
    assert (page.texts, page.version) == (["one"], 0)


def test_fields_are_changed_and_undone() -> None:
    page = Page("one")
    assert page.fields == []
    outcome = page.do("add_field", "Title", "Salt 😀\r\nand\u2028Water\u200b", None)
    assert outcome.notices == (("field_added", None, "Title", "Salt 😀\nand\nWater"),)
    page.do("add_field", "Author", "", "TITLE")
    page.do("add_field", "Date", "3 May", None)
    assert [name for name, _ in page.fields] == ["Date", "Title", "Author"]
    assert page.do("set_field", "author", "Mara").notices == (("field_set", "Author", "Mara"),)
    assert page.do("remove_field", "title").notices == (("field_removed", "Title"),)
    assert page.known_fields() == (("Date", "3 May"), ("Author", "Mara"))
    assert page.project.labels() == ("Change Title Page", None)

    assert page.do("undo").label == "Change Title Page"
    assert page.fields[1] == ("Title", "Salt 😀\nand\nWater")
    for _ in range(4):
        page.do("undo")
    assert page.known_fields() == ()
    for _ in range(5):
        page.do("redo")
    assert page.known_fields() == (("Date", "3 May"), ("Author", "Mara"))


def test_a_field_that_cannot_be_is_refused_in_plain_words() -> None:
    page = Page("one")
    page.do("add_field", "Title", "Salt", None)
    for (name, *args), reason, words in [
        (("add_field", "TITLE", "x", None), "duplicate_field", "already a field"),
        (("add_field", "a:b", "x", None), "bad_name", "cannot have that name"),
        (("add_field", "", "x", None), "bad_name", "cannot have that name"),
        (("add_field", "Date", "x", "Author"), "unknown_field", "no longer there"),
        (("add_field", ":name", "x", "Title"), "wrong_neighbor", "title page"),
        (("set_field", "Author", "x"), "unknown_field", "no longer there"),
        (("set_field", "Title", "Salt"), "nothing", "nothing"),
        (("set_field", "Title", "\ud83d"), "bad_text", ""),
        (("remove_field", "Author"), "unknown_field", "no longer there"),
    ]:
        error = refusal(lambda name=name, args=args: page.do(name, *args))
        assert (error.reason, words in str(error)) == (reason, True), name
    assert page.known_fields() == (("Title", "Salt"),)
    for fields, reason in [
        ([("a", ""), ("A", "")], "duplicate_field"),
        ([("a:b", "")], "bad_name"),
        ([("a", "\r")], "bad_text"),
    ]:
        assert refusal(lambda fields=fields: Project(fields=fields)).reason == reason


def test_the_stub_and_the_module_have_the_same_names() -> None:
    stub = ast.parse((ROOT / "ecrit" / "_core.pyi").read_text(encoding="utf-8"))
    described = {
        node.name: node for node in stub.body if isinstance(node, ast.ClassDef | ast.FunctionDef)
    }
    assert set(described) == {name for name in dir(_core) if not name.startswith("__")}

    def parameters(function: ast.FunctionDef) -> list[tuple[str, bool]]:
        names = [arg.arg for arg in function.args.args if arg.arg not in ("self", "cls")]
        plain = len(names) - len(function.args.defaults)
        return [(name, n >= plain) for n, name in enumerate(names)]

    def signature(function: Any) -> list[tuple[str, bool]]:
        found = inspect.signature(function).parameters.values()
        empty = inspect.Parameter.empty
        return [(p.name, p.default is not empty) for p in found if p.name != "self"]

    for name in (
        *("Found", "FountainSource", "History", "KnownFile", "OpenedScript", "Outcome"),
        *("Project", "Snapshot", "Standing", "WrittenScript"),
    ):
        real = getattr(_core, name)
        methods = {node.name: node for node in described[name].body if hasattr(node, "args")}
        assert {method for method in methods if method != "__new__"} == {
            method for method in dir(real) if not method.startswith("__")
        }
        for method, node in methods.items():
            is_property = any(getattr(d, "id", "") == "property" for d in node.decorator_list)
            found = real if method == "__new__" else getattr(real, method)
            assert is_property == inspect.isdatadescriptor(found), method
            if not is_property:
                assert parameters(node) == signature(found), method
    for name in ("core_version", "count_words", "read_fountain", "write_fountain"):
        assert parameters(described[name]) == signature(getattr(_core, name))


def holds_only_tuples(value: object) -> bool:
    if isinstance(value, tuple):
        return all(holds_only_tuples(item) for item in value)
    return isinstance(value, str | int | None)


def test_nothing_in_an_outcome_can_be_changed() -> None:
    page = Page("one", "two", "three")
    first, second, _ = (para for para, _, _ in page.copy)
    page.anchor, page.cursor = (first, 1), (second, 0)
    outcomes = [
        page.put("x\ny\nz"),
        page.do("move", [second], None),
        page.do("undo"),
        page.do("undo"),
    ]
    for outcome in outcomes:
        assert outcome.notices
        assert holds_only_tuples(outcome)


# Threads.


@pytest.fixture
def no_switching() -> Iterator[None]:
    """Python lets another thread run only when the running one lets go by itself."""
    before = sys.getswitchinterval()
    sys.setswitchinterval(1_000)
    yield
    sys.setswitchinterval(before)


@pytest.mark.usefixtures("no_switching")
@pytest.mark.parametrize(
    ("text", "others_run"),
    [("x", False), ("The lamp turns.\n" * 200_000, True), ("\n" * 64_000, True)],
)
def test_other_threads_run_during_a_large_edit_only(text: str, others_run: bool) -> None:
    page = Page("one")
    start = threading.Event()
    ran = threading.Event()
    other = threading.Thread(target=lambda: (start.wait(), ran.set()))
    other.start()
    here = page.cursor
    start.set()
    page.project.replace(page.draft, here, here, text, "paste", 0, here, here)
    did_run = ran.is_set()
    other.join()
    assert did_run == others_run


def test_threads_can_share_a_project() -> None:
    page = Page("")
    here = (page.cursor[0], 0)
    large = "line\n" * 200

    def write(text: str) -> None:
        for _ in range(100):
            page.project.replace(page.draft, here, here, text, "typing", 0, here, here)
            page.paragraphs()

    threads = [threading.Thread(target=write, args=(text,)) for text in ("a", "b", large)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    text = "\n".join(page.texts)
    assert (text.count("a"), text.count("b"), text.count("line")) == (100, 100, 20_000)


# A panic in the core.


@pytest.fixture
def core_that_panics(core_for_tests: ModuleType) -> ModuleType:
    return core_for_tests


def test_the_normal_build_cannot_be_made_to_panic() -> None:
    assert not hasattr(_core, "panic_after_for_test")
    assert not hasattr(_core, "disk_for_test")


@pytest.mark.parametrize("after", [1, 2, 3])
@pytest.mark.parametrize("large", [False, True])
def test_a_panic_halfway_stops_the_project_and_keeps_every_word(
    core_that_panics: ModuleType, after: int, large: bool
) -> None:
    core = core_that_panics
    paras = [(None, "action", "one two"), (None, "dialogue", "three"), (None, "note", "four")]
    project = core.Project(paras)
    draft = project.draft
    first, second, third = (para for para, _, _ in paras_of(project))
    here = (second, 5)
    project.replace(draft, here, here, " x", "typing", 0, here, here)
    project.replace(draft, (second, 7), (second, 7), "y", "typing", 0, here, here)
    script = paras_of(project)
    assert [text for _, _, text in script] == ["one two", "three xy", "four"]

    # Both edits take words out before they put any in, and are longer than three commands.
    core.panic_after_for_test(after)
    with pytest.raises(core.CoreRefusal, match="The script core stopped") as caught:
        if large:
            project.move_range(draft, (first, 3), (second, 2), (third, 1), 0, here, here)
        else:
            project.replace(draft, (first, 0), (first, 7), "a\nb\nc", "typing", 0, here, here)
    assert caught.value.reason == "stopped"
    assert isinstance(caught.value.__cause__, RuntimeError)
    assert str(caught.value.__cause__) == "a test asked for this"

    assert paras_of(project) == script
    assert project.version(draft) == 2
    assert project.parts() == ((draft, "draft", 2), (project.id, "project", 0))
    assert [project.text(draft, para) for para, _, _ in script] == [text for _, _, text in script]
    assert project.labels() == (None, None)

    edits: list[Callable[[], object]] = [
        lambda: project.replace(draft, here, here, "x", "typing", 0, here, here),
        lambda: project.move_range(draft, (first, 0), (first, 1), here, 0, here, here),
        lambda: project.insert_paras(
            draft, here, here, [(None, "note", "x")], "paste", 0, here, here
        ),
        lambda: project.paste(draft, here, here, "INT. A\nx", "paste", 0, here, here),
        lambda: project.split(draft, here, "note", 0, here, here),
        lambda: project.change_kind(draft, [first], "note", 0, here, here),
        lambda: project.move(draft, [first], None, 0, here, here),
        lambda: project.undo(0),
        lambda: project.redo(0),
    ]
    for edit in edits:
        with pytest.raises(core.CoreRefusal, match="The script core stopped") as caught:
            edit()
        assert caught.value.reason == "stopped"
        assert caught.value.__cause__ is None
    project.end_step()
    assert paras_of(project) == script
    written = core.write_fountain(project.snapshot(draft), core.FountainSource())
    assert written.file == b"one two\n\nthree xy\n\n[[four]]\n"

    # Only that project has stopped.
    other = core.Project()
    here = (paras_of(other)[0][0], 0)
    other.replace(other.draft, here, here, "x", "typing", 0, here, here)
    assert other.version(other.draft) == 1


@pytest.mark.parametrize("after", [1, 2])
def test_a_script_whose_core_stopped_is_saved_whole(
    core_that_panics: ModuleType, after: int
) -> None:
    core = core_that_panics
    data = (ROOT / "tests" / "scripts" / "odd" / "kinds-side-by-side.fountain").read_bytes()
    script = core.read_fountain(b"Title: Low Water\r\n\r\n\t" + data)
    project = core.Project(script.paragraphs, script.fields)
    draft = project.draft
    first, last = paras_of(project)[0][0], paras_of(project)[-1][0]
    here = (first, 0)
    project.replace(draft, here, here, "New words ", "typing", 0, here, here)
    whole = core.write_fountain(project.snapshot(draft), script.source).file
    assert whole.count(b"New words") == 1

    # A paste over everything takes all the words out before it puts new ones in.
    core.panic_after_for_test(after)
    with pytest.raises(core.CoreRefusal, match="The script core stopped"):
        project.replace(draft, here, (last, 0), "gone\nx", "paste", 0, here, here)
    assert core.write_fountain(project.snapshot(draft), script.source).file == whole


def test_a_panic_during_undo_keeps_the_words(core_that_panics: ModuleType) -> None:
    core = core_that_panics
    project = core.Project([(None, "action", "one"), (None, "action", "two")])
    (first, _, _), (second, _, _) = paras_of(project)
    start, end = (first, 1), (second, 2)
    project.replace(project.draft, start, end, "x", "typing", 0, start, end)
    script = paras_of(project)
    core.panic_after_for_test(1)
    with pytest.raises(core.CoreRefusal, match="The script core stopped"):
        project.undo(0)
    assert paras_of(project) == script == [(first, "action", "oxo")]
