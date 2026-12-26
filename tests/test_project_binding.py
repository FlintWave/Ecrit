# SPDX-License-Identifier: GPL-3.0-or-later
"""A project with several parts, as Python sees it. What edits do to one draft is in
`test_core_binding.py`."""

import sys
import threading
from collections.abc import Callable, Iterator
from functools import partial
from pathlib import Path
from types import ModuleType

import pytest

from ecrit._core import (
    CoreRefusal,
    FountainSource,
    History,
    Outcome,
    Project,
    Snapshot,
    count_words,
    starts_scene,
    write_fountain,
)
from ecrit.ui.kinds import KINDS

ONE, TWO, THREE, CARD = (f"{n:032x}" for n in (1, 2, 3, 9))


class Film:
    """A project with a draft that is open, a second draft and a plan document."""

    def __init__(self) -> None:
        paras = [(ONE, "action", "Rain 😀 falls."), (TWO, "note", "x")]
        self.project = Project(paras, [("Title", "Salt")])
        self.first = self.project.draft
        self.here = self.first, (ONE, 0), (ONE, 0)
        self.second = self.adds("draft", [(THREE, "action", "Other.")])
        self.plan = self.adds("plan", [(CARD, "action", "A card.")])

    def adds(self, kind, paras, copied_from: str | None = None, fields=()) -> str:
        done = self.project.add_part(kind, paras, fields, copied_from, 0, self.here)
        [(part, before, version, [(name, snapshot, source)])] = done.changes
        assert (before, version, name, source) == (0, 1, "part_added", copied_from)
        assert (snapshot.part, snapshot.kind, snapshot.version) == (part, kind, 1)
        assert (done.selection, done.label) == (self.here, None)
        return part

    def words(self, part: str) -> list[str]:
        return [text for _, _, text in self.project.snapshot(part).paragraphs()]

    def types(self, part: str, para: str, text: str, now: int = 0) -> Outcome:
        place = para, 0
        return self.project.replace(part, place, place, text, "typing", now, place, place)


@pytest.fixture
def film() -> Film:
    return Film()


def refusal(call: Callable[[], object]) -> CoreRefusal:
    with pytest.raises(CoreRefusal) as caught:
        call()
    assert str(caught.value)
    return caught.value


def test_a_project_has_its_parts(film: Film) -> None:
    project = film.project
    kinds = {part: (kind, version) for part, kind, version in project.parts()}
    assert kinds == {
        film.first: ("draft", 0),
        film.second: ("draft", 1),
        film.plan: ("plan", 1),
        project.id: ("project", 0),
    }
    assert project.parts()[-1][0] == project.id
    assert project.draft == film.first
    for part, kind, version in project.parts():
        snapshot = project.snapshot(part)
        assert (snapshot.part, snapshot.kind, snapshot.version) == (part, kind, version)
        assert project.version(part) == version
    assert project.snapshot(project.id).paragraphs() == []
    assert project.snapshot(film.first).fields() == (("Title", "Salt"),)


def test_every_edit_names_the_part_it_changes(film: Film) -> None:
    project = film.project
    for part, para in (film.first, ONE), (film.plan, CARD), (film.second, THREE):
        before = {own: version for own, _, version in project.parts()}
        done = film.types(part, para, "New ")
        [(changed, was, now, notices)] = done.changes
        assert (changed, was, now) == (part, before[part], before[part] + 1)
        assert notices == (("text_inserted", para, 0, "New "),)
        assert done.selection == (part, (para, 4), (para, 4))
        before[part] += 1
        assert {own: version for own, _, version in project.parts()} == before
        assert film.words(part)[0].startswith("New ")


def test_a_snapshot_stays_as_it_was(film: Film) -> None:
    before = film.project.snapshot(film.first)
    paras, fields = before.paragraphs(), before.fields()
    film.types(film.first, ONE, "New ")
    film.project.remove_field(film.first, "Title", 0, film.here)
    assert (before.version, before.paragraphs(), before.fields()) == (0, paras, fields)
    now = film.project.snapshot(film.first)
    assert (now.version, now.fields()) == (2, ())
    assert now.paragraphs()[0][2] == "New Rain 😀 falls."


def test_undo_reaches_the_open_draft_and_the_plan(film: Film) -> None:
    project = film.project
    film.types(film.first, ONE, "a", 0)
    film.types(film.plan, CARD, "b", 10_000)
    project.open_draft(film.second)
    assert project.draft == film.second
    film.types(film.second, THREE, "c", 20_000)

    # In this draft: its own step, and that in the plan document. The one in the first draft waits.
    assert [project.undo(30_000).changes[0][0] for _ in range(2)] == [film.second, film.plan]
    assert refusal(lambda: project.undo(30_000)).reason == "nothing"
    project.open_draft(film.first)
    done = project.undo(30_000)
    assert done.changes[0][0] == film.first and done.label == "Typing"
    assert film.words(film.first)[0] == "Rain 😀 falls."
    assert [project.redo(40_000).changes[0][0] for _ in range(2)] == [film.first, film.plan]
    for part in (film.plan, project.id, "0" * 32, "x"):
        assert refusal(lambda part=part: project.open_draft(part)).reason in (
            "unknown_part",
            "no_draft",
        )


def test_a_step_that_reaches_into_another_draft_names_it(film: Film) -> None:
    project = film.project
    card = ("insert_text", film.plan, CARD, 0, "Both ")
    line = ("insert_text", film.first, ONE, 0, "both ")
    project.run([card, line], "menu", 0, film.here, film.here)
    project.open_draft(film.second)
    error = refusal(lambda: project.undo(1))
    assert (error.reason, error.draft) == ("other_draft", film.first)
    assert film.words(film.plan) == ["Both A card."]
    project.open_draft(error.draft)
    project.undo(1)
    assert film.words(film.plan) == ["A card."]
    project.open_draft(film.second)
    error = refusal(lambda: project.redo(1))
    assert (error.reason, error.draft) == ("other_draft", film.first)
    # A project without that trouble says that there is none.
    assert refusal(lambda: Project().undo(0)).draft is None


def test_several_commands_are_one_step(film: Film) -> None:
    project = film.project
    new = f"{77:032x}"
    before = [film.words(part) for part in (film.first, film.plan)]
    done = project.run(
        [
            # Each place counts from what the commands before have left, in UTF-16.
            ("insert_text", film.first, ONE, 7, "😀"),
            ("split", film.first, ONE, 9, new, "lyric"),
            ("delete_text", film.first, new, 0, 1),
            ("change_kind", film.first, TWO, "cut_text"),
            ("insert_paras", film.plan, CARD, [(None, "note", "b\u2028c"), (None, "note", "d")]),
            ("move_paras", film.first, [TWO], None),
            ("set_field", film.first, "Title", "Low\nWater"),
            ("add_field", film.first, "Title", "Author", "Ines"),
        ],
        "story_map",
        0,
        film.here,
        (film.first, (new, 5), (new, 5)),
    )
    assert project.snapshot(film.first).paragraphs() == [
        (TWO, "cut_text", "x"),
        (ONE, "action", "Rain 😀😀"),
        (new, "lyric", "falls."),
    ]
    assert film.words(film.plan) == ["A card.", "b\u2028c", "d"]
    fields = (("Title", "Low\nWater"), ("Author", "Ines"))
    assert project.snapshot(film.first).fields() == fields
    assert {change[0]: len(change[3]) for change in done.changes} == {film.first: 7, film.plan: 1}
    assert done.selection == (film.first, (new, 5), (new, 5))

    project.run(
        [
            ("join", film.first, ONE, new),
            ("delete_paras", film.first, [TWO]),
            ("remove_field", film.first, "Author"),
        ],
        "menu",
        10_000,
        film.here,
        film.here,
    )
    assert film.words(film.first) == ["Rain 😀😀falls."]
    assert project.snapshot(film.first).fields() == (("Title", "Low\nWater"),)
    project.undo(20_000)
    done = project.undo(20_000)
    assert [film.words(part) for part in (film.first, film.plan)] == before
    assert done.selection == film.here
    assert refusal(lambda: project.undo(20_000)).reason == "nothing"


def test_an_edit_of_several_commands_is_made_whole_or_not_at_all(film: Film) -> None:
    project = film.project
    good = ("insert_text", film.first, ONE, 0, "a")
    before = project.parts()
    for commands, reason in [
        ([], "nothing"),
        ([good, ("insert_text", film.second, THREE, 0, "a")], "two_drafts"),
        ([good, ("insert_text", film.first, ONE, 7, "a")], "out_of_range"),  # Half of the emoji.
        ([good, ("insert_text", film.first, THREE, 0, "a")], "unknown_paragraph"),
        ([good, ("insert_text", "f" * 32, ONE, 0, "a")], "unknown_part"),
        ([good, ("insert_text", project.id, ONE, 0, "a")], "no_paragraphs"),
        ([good, ("insert_text", film.first, ONE, 0, "a\ud83d")], "bad_text"),
        ([good, ("join", film.first, TWO, ONE)], "not_neighbors"),
        ([good, ("delete_paras", film.first, [ONE, TWO])], "would_empty"),
        ([good, ("insert_paras", film.first, None, [(TWO, "note", "")])], "duplicate_id"),
        ([good, ("add_field", film.first, None, "title", "")], "duplicate_field"),
        ([good, ("add_field", film.first, None, ":beat", "x")], "not_alone"),
        ([good, ("jump", film.first)], "unknown_command"),
        ([good, ("change_kind", film.first, ONE, "verse")], "unknown_kind"),
    ]:
        edit = lambda commands=commands: project.run(commands, "menu", 0, film.here, film.here)  # noqa: E731
        assert refusal(edit).reason == reason, commands[-1:]
        assert project.parts() == before, reason
    for wrong in ("insert_text", film.first, ONE), ("insert_text",), 5, "split", None:
        with pytest.raises((TypeError, ValueError, IndexError)):
            project.run([good, wrong], "menu", 0, film.here, film.here)
    assert project.parts() == before
    assert project.labels() == (None, None)


def test_a_draft_made_from_another_has_the_same_paragraphs(film: Film) -> None:
    project = film.project
    paras = project.snapshot(film.first).paragraphs()
    copy = film.adds("draft", paras, film.first, [("Title", "Salt")])
    snapshot = project.snapshot(copy)
    assert (snapshot.paragraphs(), snapshot.fields()) == (paras, (("Title", "Salt"),))
    assert project.draft == film.first
    assert project.labels() == (None, None)
    for source in ("f" * 32, project.id):
        add = lambda source=source: film.adds("draft", paras, source)  # noqa: E731
        assert refusal(add).reason in ("unknown_part", "no_paragraphs")
    assert refusal(lambda: film.adds("project", [])).reason == "unknown_kind"


def test_a_selection_in_another_draft_is_not_given_to_this_one(film: Film) -> None:
    """The plan was edited while the first draft was open, and the step is undone in the second."""
    project = film.project
    line = ("insert_text", film.plan, CARD, 0, "New ")
    project.run([line], "menu", 0, film.here, film.here)
    project.open_draft(film.second)
    done = project.undo(1)
    assert done.changes[0][0] == film.plan
    assert done.selection is None


def test_everything_comes_back_with_every_part(tmp_path: Path) -> None:
    film = Film()
    project = film.project
    history = History(tmp_path)
    project.keep(history)
    film.types(film.first, ONE, "a")
    film.types(film.plan, CARD, "b", 10_000)
    project.open_draft(film.second)
    film.types(film.second, THREE, "c", 20_000)
    added = film.adds("plan", [(None, "note", "Late")])
    parts = project.parts()
    before = [(own.paragraphs(), own.fields()) for own in map(project.snapshot, dict_of(parts))]
    history.close()

    history = History(tmp_path)
    project = Project.resume(history)
    assert project is not None
    assert (project.draft, project.parts()) == (film.second, parts)
    assert added in dict_of(parts)
    after = [(own.paragraphs(), own.fields()) for own in map(project.snapshot, dict_of(parts))]
    assert after == before
    assert project.labels() == ("Typing", None)
    history.close()

    history = History(tmp_path)
    project = Project.resume(history, film.first)
    assert project is not None and project.draft == film.first
    assert [project.undo(0).changes[0][0] for _ in range(2)] == [film.plan, film.first]
    history.close()


def dict_of(parts) -> dict[str, int]:
    return {part: version for part, _, version in parts}


# Threads.


@pytest.fixture
def no_switching() -> Iterator[None]:
    """Python lets another thread run only when the running one lets go by itself."""
    before = sys.getswitchinterval()
    sys.setswitchinterval(1_000)
    yield
    sys.setswitchinterval(before)


def test_a_scene_moves_as_a_whole() -> None:
    """The rules are in `crates/ecrit-core/tests/scenes.rs`. This is what Python hears."""
    a, one, b, two = (f"{n:032x}" for n in range(1, 5))
    kinds = ["scene_heading", "action"] * 2
    project = Project(list(zip([a, one, b, two], kinds, ["A", "1", "B", "2"], strict=True)))
    draft, here = project.draft, (two, 1)
    assert [project.scene_of(draft, para) for para in (a, one, b, two)] == [a, a, b, b]

    done = project.move_scene(draft, b, "up", 0, here, here)
    assert done.changes == ((draft, 0, 1, (("paras_moved", (b, two), None),)),)
    assert done.selection == (draft, here, here)
    assert project.labels() == ("Move Scene", None)
    assert [para for para, _, _ in project.snapshot(draft).paragraphs()] == [b, two, a, one]
    for goal, order in [
        ("down", [a, one, b, two]),
        (("above", a), [b, two, a, one]),
        (("below", a), [a, one, b, two]),
    ]:
        project.move_scene(draft, b, goal, 0, here, here)
        assert [para for para, _, _ in project.snapshot(draft).paragraphs()] == order
    assert project.undo(0).changes[0][3] == (("paras_moved", (b, two), None),)

    refused = [
        ("nothing", b, "up"),
        ("nothing", b, ("above", a)),
        ("no_scene", one, "up"),
        ("no_scene", b, ("below", one)),
        ("unknown_paragraph", "0" * 32, "up"),
        ("unknown_command", b, "sideways"),
        ("unknown_command", b, ("beside", a)),
    ]
    version = project.version(draft)
    for reason, scene, goal in refused:
        move = partial(project.move_scene, draft, scene, goal, 0, here, here)
        assert refusal(move).reason == reason
        can = partial(project.can_move_scene, draft, scene, goal)
        assert not can() if reason == "nothing" else refusal(can).reason == reason
    assert project.can_move_scene(draft, b, "down") and project.can_move_scene(draft, a, "up")
    assert refusal(lambda: project.scene_of(draft, "0" * 32)).reason == "unknown_paragraph"
    assert project.version(draft) == version


def test_which_paragraphs_start_a_scene(film: Film) -> None:
    assert [kind for kind in KINDS if starts_scene(kind)] == [
        "scene_heading",
        "comic_page",
        "comic_panel",
    ]
    assert film.project.scene_of(film.first, ONE) is None


def test_words_are_counted() -> None:
    project = Project([(None, "action", "One two — 3."), (None, "note", "not this")])
    draft = project.snapshot(project.draft)
    assert count_words(draft) == 3
    place = draft.paragraphs()[0][0], 0
    here = draft.part, place, place
    paras = draft.paragraphs()
    [(plan, _, _, _)] = project.add_part("plan", paras, [], None, 0, here).changes
    assert count_words(project.snapshot(plan)) == 5
    itself = project.snapshot(project.id)
    assert refusal(lambda: count_words(itself)).reason == "no_paragraphs"


@pytest.mark.usefixtures("no_switching")
def test_other_threads_run_while_words_are_counted() -> None:
    project = Project([(None, "action", "The lamp turns. " * 40)] * 5_000)
    snapshot = project.snapshot(project.draft)
    start, ran = threading.Event(), threading.Event()
    other = threading.Thread(target=lambda: (start.wait(), ran.set()))
    other.start()
    start.set()
    assert count_words(snapshot) == 3 * 40 * 5_000
    did_run = ran.is_set()
    other.join()
    assert did_run


def test_any_thread_can_use_a_snapshot(film: Film) -> None:
    taken: list[Snapshot] = []
    for n in range(50):
        film.types(film.first, ONE, "a", n * 10_000)
        taken.append(film.project.snapshot(film.first))
    seen: list[tuple[int, int]] = []

    def read() -> None:
        for snapshot in taken:
            letters = snapshot.paragraphs()[0][2].count("a") - 2  # "Rain" and "falls" have two.
            assert write_fountain(snapshot, source).file.count(b"Rain") == 1
            seen.append((letters, snapshot.version))

    source = FountainSource()
    threads = [threading.Thread(target=read) for _ in range(4)]
    for thread in threads:
        thread.start()
    film.types(film.first, ONE, "b")
    for thread in threads:
        thread.join()
    assert sorted(seen) == sorted([(n, n) for n in range(1, 51)] * 4)


# A core that stops.


def test_a_line_break_in_a_command_is_one_in_the_file(film: Film) -> None:
    """Qt has a letter of its own for it, and the core and the file have the usual one."""
    commands = [
        ("insert_text", film.first, ONE, 0, "up\u2028"),
        ("insert_paras", film.first, ONE, [(THREE, "action", "a\u2028b")]),
    ]
    film.project.run(commands, "menu", 0, film.here, film.here)
    assert film.words(film.first)[:2] == ["up\u2028Rain 😀 falls.", "a\u2028b"]
    written = write_fountain(film.project.snapshot(film.first), FountainSource()).file.decode()
    assert "up\nRain 😀 falls.\n\na\nb\n" in written
    assert "\u2028" not in written


def test_a_project_that_stopped_still_has_every_part(
    core_for_tests: ModuleType, monkeypatch: pytest.MonkeyPatch
) -> None:
    core = core_for_tests
    monkeypatch.setitem(globals(), "Project", core.Project)
    film = Film()
    project = film.project
    film.types(film.plan, CARD, "New ")
    project.add_field(project.id, "note", "Ours", None, 0, film.here)
    project.open_draft(film.second)

    def all_of_it() -> list:
        whole = [project.snapshot(part) for part, _, _ in project.parts()]
        return [(own.part, own.version, own.paragraphs(), own.fields()) for own in whole]

    before, parts = all_of_it(), project.parts()
    assert before[-1] == (project.id, 1, [], (("note", "Ours"),))
    core.panic_after_for_test(1)
    commands = [
        ("delete_text", film.plan, CARD, 0, 4),
        ("delete_text", film.first, ONE, 0, 4),
    ]
    with pytest.raises(core.CoreRefusal) as caught:
        project.run(commands, "menu", 0, film.here, film.here)
    assert caught.value.reason == "stopped"
    assert (project.parts(), project.draft) == (parts, film.second)
    assert all_of_it() == before
    assert core.count_words(project.snapshot(film.first)) == 2
    for refused in (
        lambda: project.open_draft(film.first),
        lambda: film.adds("plan", []),
        lambda: project.run(commands, "menu", 0, film.here, film.here),
    ):
        with pytest.raises(core.CoreRefusal) as caught:
            refused()
        assert caught.value.reason == "stopped"


def test_titles_and_plan_documents(film: Film) -> None:
    project, first, here = film.project, film.first, film.here
    assert (project.title(first), project.title(film.plan)) == ("Salt", "")
    assert project.plan() == ((film.plan, ""),)

    added = project.add_plan_document(0, here)
    [(new, before, version, (made, shown))] = added.changes
    assert (before, version, project.version(new)) == (0, 2, 2)
    assert made[0] == "part_added" and made[1].part == new and made[2] is None
    assert shown == ("field_removed", "Deleted")
    [(para, kind, text)] = project.snapshot(new).paragraphs()
    assert (kind, text) == ("action", "")
    assert added.selection == (new, (para, 0), (para, 0))
    assert project.labels() == ("New Document", None)

    # Several letters are one step, also those that Python counts otherwise than the core.
    for now, title in enumerate(["Où", "Où 😀", "Où 😀\r\nest"]):
        written = project.set_title(new, title, "typing", now, here)
    assert written.selection == here and written.label is None
    assert project.title(new) == "Où 😀\nest"
    # The one that says nothing of its place stands below.
    assert project.plan() == ((new, "Où 😀\nest"), (film.plan, ""))

    project.delete_plan_document(film.plan, 0, here)
    assert project.plan() == ((new, "Où 😀\nest"),)
    assert film.words(film.plan) == ["A card."]
    labels = []
    while project.labels()[0] is not None:
        labels.append(project.undo(0).label)
    assert labels == ["Delete Document", "Rename Document", "New Document"]
    assert project.plan() == ((film.plan, ""),)


def test_what_is_refused_about_titles_and_plan_documents(film: Film) -> None:
    project, here = film.project, film.here
    nowhere = f"{77:032x}"
    refused = [
        (partial(project.delete_plan_document, film.first, 0, here), "no_plan"),
        (partial(project.delete_plan_document, project.id, 0, here), "no_paragraphs"),
        (partial(project.delete_plan_document, nowhere, 0, here), "unknown_part"),
        (partial(project.title, nowhere), "unknown_part"),
        (partial(project.title, project.id), "no_paragraphs"),
        (partial(project.set_title, nowhere, "x", "typing", 0, here), "unknown_part"),
        (partial(project.set_title, project.id, "x", "typing", 0, here), "no_paragraphs"),
        (partial(project.set_title, film.plan, "", "typing", 0, here), "nothing"),
        (partial(project.set_title, film.first, "Salt", "typing", 0, here), "nothing"),
    ]
    for ask, reason in refused:
        with pytest.raises(CoreRefusal) as refusal:
            ask()
        assert refusal.value.reason == reason
    assert project.labels() == (None, None)
