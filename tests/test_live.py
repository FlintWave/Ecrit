# SPDX-License-Identifier: GPL-3.0-or-later
"""Who hears of an edit, in which order, and when."""

import gc
import logging
import threading
import time
from collections.abc import Callable, Iterator, Sequence

import pytest
from PySide6.QtCore import QEvent
from PySide6.QtWidgets import QApplication
from pytestqt.qtbot import QtBot

from ecrit._core import CoreRefusal, Project, Snapshot
from ecrit.app import live as live_module
from ecrit.app.live import Batch, Change, LiveProject, WrongThread
from ecrit.ui.page import ScriptPage

ONE, TWO, THREE, CARD = (f"{n:032x}" for n in (1, 2, 3, 9))


class Film:
    """A live project with a draft that is open, a second draft and a plan document."""

    def __init__(self) -> None:
        self.live = LiveProject(Project([(ONE, "action", "Rain."), (TWO, "note", "x")]))
        self.first = self.live.part().id
        self.here = self.first, (ONE, 0), (ONE, 0)
        self.second = self._adds("draft", THREE)
        self.plan = self._adds("plan", CARD)

    def _adds(self, kind: str, para: str) -> str:
        paras = [(para, "action", "Words.")]
        [(part, *_)] = self.live.edit("add_part", kind, paras, [], None, 0, self.here).changes
        return part

    def types(self, part: str, para: str, text: str, now: int = 0) -> Change:
        place = para, 0
        return self.live.part(part).replace(place, place, text, "typing", now, place, place)

    def runs_in_both(self, now: int) -> None:
        """One edit of the draft and the plan."""
        commands = [
            ("insert_text", self.plan, CARD, 0, "p"),
            ("insert_text", self.first, ONE, 0, "d"),
        ]
        self.live.edit("run", commands, "menu", now, self.here, self.here)


class Ear:
    """Writes down what it hears, and can be told to misbehave."""

    def __init__(self, heard: list | None = None, name: str = "") -> None:
        self.heard = [] if heard is None else heard
        self.name = name
        self.does: Callable[[], None] = lambda: None

    def begin(self, snapshot: Snapshot) -> None:
        self.heard.append((self.name, snapshot.version, snapshot.paragraphs()))
        self.does()

    def follow(self, batches: Sequence[Batch]) -> None:
        self.heard += [(self.name, *batch) for batch in batches]
        self.does()


class Sheet:
    """A page that only writes down what it is told."""

    def __init__(self) -> None:
        self.shows: list[Change] = []
        self.settled = 0

    def settle(self) -> None:
        self.settled += 1

    def follow(self, change: Change) -> None:
        self.shows.append(change)


@pytest.fixture
def film(qapp: QApplication) -> Film:
    return Film()


def inserted(para: str, text: str) -> tuple:
    return (("text_inserted", para, 0, text),)


# Who hears what


def test_whoever_asks_gets_what_happened_in_that_part(film: Film) -> None:
    """Undo takes back what was done last, wherever that was."""
    draft, plan = film.live.part(), film.live.part(film.plan)
    film.types(film.first, ONE, "a")
    film.types(film.plan, CARD, "b", now=60_000)
    change = draft.undo(120_000)
    assert (change.notices, change.selection, change.label) == ((), None, "Typing")
    assert (draft.text(ONE), plan.text(CARD)) == ("aRain.", "Words.")
    change = plan.undo(180_000)
    assert (change.notices, change.selection) == ((), None)
    change = draft.redo(240_000)
    assert change.notices == inserted(ONE, "a")
    assert change.selection is not None
    film.runs_in_both(300_000)
    assert draft.undo(360_000).notices == (("text_deleted", ONE, 0, 1),)
    assert plan.redo(420_000).notices == inserted(CARD, "p")


def test_every_page_and_listener_hears_of_its_own_part(film: Film, qtbot: QtBot) -> None:
    """Also of what undo and redo do in a part that is not the one they were asked for in."""
    heard: list = []
    pages = {part: Sheet() for part in (film.first, film.second, film.plan)}
    for part, name in [(film.first, "draft"), (film.second, "other"), (film.plan, "plan")]:
        film.live.show_on(pages[part], part)
        film.live.listen(name, part, Ear(heard, name))
    heard.clear()
    film.types(film.first, ONE, "a")
    film.types(film.plan, CARD, "b", now=60_000)
    film.runs_in_both(120_000)
    film.live.part().undo(180_000)
    film.live.part().undo(180_001)
    film.live.part().redo(180_002)
    undone = {"draft": (("text_deleted", ONE, 0, 1),), "plan": (("text_deleted", CARD, 0, 1),)}
    draft = [inserted(ONE, "a"), inserted(ONE, "d"), undone["draft"]]
    plan = [inserted(CARD, "b"), inserted(CARD, "p"), *2 * [undone["plan"]], inserted(CARD, "b")]
    # The pages show it already.
    for part, told in [(film.first, draft), (film.second, []), (film.plan, plan)]:
        assert pages[part].shows == [Change(notices, None, None) for notices in told]
    assert heard == []
    qtbot.waitUntil(lambda: len(heard) == 8)
    for name, told in [("draft", draft), ("other", []), ("plan", plan)]:
        batches = [(before, after, notices) for own, before, after, notices in heard if own == name]
        first = 1 if name == "plan" else 0
        versions = range(first, first + len(told) + 1)
        assert batches == list(zip(versions, versions[1:], told, strict=False))


def test_all_pages_put_themselves_in_order_before_an_edit(film: Film) -> None:
    one, other = Sheet(), Sheet()
    film.live.show_on(one, film.first)
    film.live.show_on(other, film.plan)
    film.live.part().settle()
    assert (one.settled, other.settled) == (1, 1)
    film.live.show_on(other, film.first)  # It shows one part, and not two.
    film.types(film.plan, CARD, "a")
    film.types(film.first, ONE, "a")
    assert (len(one.shows), len(other.shows)) == (1, 1)
    film.live.leave(one)
    film.types(film.first, ONE, "a")
    assert (len(one.shows), len(other.shows)) == (1, 2)


def test_a_page_that_is_gone_is_not_asked(film: Film, qapp: QApplication) -> None:
    page = ScriptPage()
    page.set_part(film.live.part())
    page.deleteLater()
    qapp.sendPostedEvents(None, QEvent.Type.DeferredDelete)
    film.types(film.first, ONE, "a")
    film.live.show_on(Sheet(), film.first)  # Nobody holds this one.
    gc.collect()
    film.types(film.first, ONE, "a")
    assert film.live.part().text(ONE) == "aaRain."


# When


def test_listeners_wait_until_the_page_is_painted(film: Film, qapp: QApplication) -> None:
    page = ScriptPage()
    page.set_part(film.live.part())
    page.show()
    qapp.processEvents()
    order: list[str] = []
    ear = Ear(order)
    ear.does = lambda: order.append("heard")
    film.live.listen("ear", film.first, ear)
    order.clear()
    page.key_painted.connect(lambda _: order.append("painted"))
    page._pressed_at = time.perf_counter_ns()
    started = time.perf_counter()
    film.types(film.first, ONE, "a")
    while "heard" not in order:
        qapp.processEvents()
    taken = (time.perf_counter() - started) * 1_000
    assert (order[0], order[-1], len(order)) == ("painted", "heard", 3)
    assert taken < live_module.UNPAINTED_MS
    page.deleteLater()


def test_listeners_do_not_wait_for_ever_if_nothing_is_painted(film: Film, qtbot: QtBot) -> None:
    """But they give the page some time, because not every system paints at once."""
    ear = Ear()
    film.live.listen("ear", film.first, ear)
    started = time.monotonic()
    film.types(film.first, ONE, "a")
    qtbot.waitUntil(lambda: len(ear.heard) == 2)
    assert time.monotonic() - started > 0.9 * live_module.UNPAINTED_MS / 1_000


def test_who_begins_to_listen_hears_nothing_older(film: Film, qtbot: QtBot) -> None:
    early, late = Ear(), Ear()
    film.live.listen("early", film.first, early)
    film.types(film.first, ONE, "a")
    film.live.listen("late", film.first, late)
    film.types(film.first, ONE, "b")
    now = [(ONE, "action", "aRain."), (TWO, "note", "x")]
    qtbot.waitUntil(lambda: len(early.heard) == 3)
    assert late.heard == [("", 1, now), ("", 1, 2, inserted(ONE, "b"))]
    assert [batch[1:3] for batch in early.heard[1:]] == [(0, 1), (1, 2)]
    # Whoever listens to another part has no more to do with the first.
    film.live.listen("late", film.plan, late)
    film.types(film.first, ONE, "c")
    film.types(film.plan, CARD, "c")
    qtbot.waitUntil(lambda: len(early.heard) == 4)
    assert [batch[1:] for batch in late.heard[3:]] == [(1, 2, inserted(CARD, "c"))]


# Those who misbehave


def test_a_listener_that_fails_is_taken_out_and_the_others_go_on(
    film: Film, qtbot: QtBot, caplog: pytest.LogCaptureFixture
) -> None:
    removed: list[str] = []
    film.live.removed.connect(removed.append)
    before, bad, after = Ear(), Ear(), Ear()
    for name, ear in [("before", before), ("bad", bad), ("after", after)]:
        film.live.listen(name, film.first, ear)

    def fails() -> None:
        raise ZeroDivisionError("for a test")

    bad.does = fails
    film.types(film.first, ONE, "a")
    qtbot.waitUntil(lambda: len(after.heard) == 2)
    assert removed == ["bad"]
    [record] = [own for own in caplog.records if own.levelno == logging.ERROR]
    assert record.message.startswith("bad ") and record.exc_info[0] is ZeroDivisionError
    film.types(film.first, ONE, "b")
    qtbot.waitUntil(lambda: len(after.heard) == 3)
    assert (len(before.heard), len(bad.heard)) == (3, 2)
    # One that fails with the first thing it hears is out too.
    film.live.listen("worse", film.first, bad)
    assert removed == ["bad", "worse"]


def test_a_slow_listener_is_named_in_the_log(
    film: Film, qtbot: QtBot, caplog: pytest.LogCaptureFixture
) -> None:
    quick, slow = Ear(), Ear()
    film.live.listen("quick", film.first, quick)
    film.live.listen("slow", film.first, slow)
    assert caplog.records == []
    slow.does = lambda: time.sleep((live_module.SLOW_MS + 4) / 1_000)
    film.types(film.first, ONE, "a")
    qtbot.waitUntil(lambda: len(slow.heard) == 2)
    [record] = caplog.records
    assert record.levelno == logging.WARNING and record.message.startswith("slow took ")


@pytest.fixture
def elsewhere() -> Iterator[Callable[[Callable[[], object]], BaseException | None]]:
    """Calls something in another thread and gives the mistake it ended with."""

    def call(what: Callable[[], object]) -> BaseException | None:
        ended: list[BaseException | None] = [None]

        def run() -> None:
            try:
                what()
            except BaseException as error:
                ended[0] = error

        thread = threading.Thread(target=run)
        thread.start()
        thread.join()
        return ended[0]

    yield call


def test_only_the_thread_of_the_window_may_call(film: Film, elsewhere) -> None:
    live, part = film.live, film.live.part()
    version = part.version
    for call in (
        lambda: film.types(film.first, ONE, "a"),
        lambda: live.edit("undo", 0),
        lambda: live.snapshot(film.first),
        lambda: live.listen("ear", film.first, Ear()),
        lambda: part.undo(0),
        lambda: part.text(ONE),
        lambda: part.paragraphs(),
        lambda: part.end_step(),
        lambda: part.version,
    ):
        assert isinstance(elsewhere(call), WrongThread)
    assert part.version == version
    snapshot = live.snapshot(film.first)
    assert elsewhere(snapshot.paragraphs) is None  # That is what a snapshot is for.


def test_a_refused_edit_reaches_nobody(film: Film, qtbot: QtBot) -> None:
    ear, page, edited = Ear(), Sheet(), []
    film.live.listen("ear", film.first, ear)
    film.live.show_on(page, film.first)
    film.live.edited.connect(lambda: edited.append(1))
    with pytest.raises(CoreRefusal):
        film.live.part().undo(0)
    qtbot.wait(2 * live_module.UNPAINTED_MS)
    assert (len(ear.heard), page.shows, edited) == (1, [], [])
    film.types(film.first, ONE, "a")
    assert edited == [1]
