# SPDX-License-Identifier: GPL-3.0-or-later
"""Sessions that are kept, as the app uses them, on a disk that works and on one that does not."""

import contextlib
import gc
import itertools
import os
import sqlite3
import subprocess
import sys
import threading
import time
from collections.abc import Callable, Iterator
from pathlib import Path
from types import ModuleType

import pytest

from ecrit import _core
from ecrit._core import CoreRefusal, History, HistoryFault, Session

LONG = 60  # Seconds. Only a test that fails waits for so long.


class Typist:
    """Someone who types at the end of a script. Every word is a step of its own."""

    def __init__(self, session: Session) -> None:
        self.session = session
        self.now = 0

    @property
    def text(self) -> str:
        return "\n".join(text for _, _, text in self.session.paragraphs())

    def types(self, *words: str) -> None:
        for word in words:
            self.now += 10_000
            para, _, text = self.session.paragraphs()[-1]
            end = para, len(text)
            self.session.replace(end, end, word, "typing", self.now, end, end)

    def undo(self) -> str | None:
        return self.session.undo(self.now).label


def until(what: str, is_so: Callable[[], bool]) -> None:
    start = time.monotonic()
    while not is_so():
        assert time.monotonic() - start < LONG, f"never: {what}"
        time.sleep(0.002)


def fault(work: Callable[[], object]) -> HistoryFault:
    with pytest.raises(HistoryFault) as caught:
        work()
    assert str(caught.value)
    return caught.value


@pytest.fixture
def disk(core_for_tests: ModuleType) -> Iterator[ModuleType]:
    """The core with a disk that can hang. It works again afterwards, or its threads would stay."""
    yield core_for_tests
    core_for_tests.disk_for_test("works")


def test_a_draft_goes_on_after_closing(tmp_path: Path) -> None:
    folder = tmp_path / "projects" / "salt"
    history = History(folder)
    assert history.found().is_new and not history.found().has_crashed
    writer = Typist(Session([(None, "action", "One")], history))
    writer.types(" two", " three")
    assert history.flush() == 2
    standing = history.standing()
    assert (standing.keeping, standing.reason, standing.message) == ("kept", None, None)
    assert (standing.handed_over, standing.committed, standing.flushed) == (2, 2, 2)
    assert (standing.troubles, standing.last_trouble) == (0, None)
    draft, paras = writer.session.draft, writer.session.paragraphs()
    assert history.close() == ()

    history = History(folder)
    found = history.found()
    assert not found.is_new and not found.has_crashed and found.damaged is None
    assert (found.missing, found.missing_files, found.left) == (0, 0, ())
    assert not found.is_end_unknown
    assert history.drafts() == [draft]
    assert Session.resume(history, "0" * 32) is None
    session = Session.resume(history, draft)
    assert session is not None
    assert (session.draft, session.paragraphs()) == (draft, paras)
    writer = Typist(session)
    assert session.labels() == ("Typing", None)
    writer.types(" four")
    for text in ("One two three", "One two", "One"):
        writer.undo()
        assert writer.text == text
    with pytest.raises(CoreRefusal) as refused:
        writer.undo()
    assert refused.value.reason == "nothing" and session.undo_ends is None
    # A session has the whole project, so there is only one at a time, whichever draft is asked for.
    for other in (draft, "0" * 32):
        assert fault(lambda other=other: Session.resume(history, other)).reason == "misuse"
    with pytest.raises(CoreRefusal) as refused:
        Session.resume(history, "salt")
    assert refused.value.reason == "unknown_draft"
    history.close()


def test_the_title_page_goes_on_after_closing(tmp_path: Path) -> None:
    history = History(tmp_path / "salt")
    session = Session([(None, "action", "One")], history, [("Title", "Salt")])
    here = (session.paragraphs()[0][0], 0)
    session.set_field("Title", "Salt\nand Water", 1, here, here)
    session.add_field("Author", "Mara", "Title", 2, here, here)
    assert history.flush() == 2
    draft = session.draft
    history.close()

    history = History(tmp_path / "salt")
    resumed = Session.resume(history, draft)
    assert resumed is not None
    assert resumed.fields() == (("Title", "Salt\nand Water"), ("Author", "Mara"))
    assert resumed.labels() == ("Change Title Page", None)
    resumed.undo(3)
    resumed.undo(4)
    assert resumed.fields() == (("Title", "Salt"),)
    history.close()


def test_a_session_without_a_history_is_as_before() -> None:
    writer = Typist(Session())
    writer.types("a")
    assert len(writer.session.draft) == 32
    assert writer.session.undo_ends is None


def test_what_cannot_be_is_refused_in_plain_words(tmp_path: Path) -> None:
    history = History(tmp_path / "a")
    writer = Typist(Session([], history))
    in_use = fault(lambda: History(tmp_path / "a"))
    assert (in_use.reason, str(in_use)) == (
        "in_use",
        "Another program has this history open.",
    )
    twice = fault(lambda: Session.resume(history, writer.session.draft))
    assert twice.reason == "misuse"
    history.close()
    writer.types("late")
    assert writer.text == "late"
    standing = history.standing()
    assert (standing.keeping, standing.reason) == ("not_kept", "misuse")
    for work in (history.flush, history.drafts, lambda: Session([], history)):
        assert fault(work).reason == "misuse"
    assert history.close() == ()
    (tmp_path / "file").write_text("x")
    refused = fault(lambda: History(tmp_path / "file" / "a"))
    assert refused.reason == "disk" and refused.__cause__ is not None


def test_a_deleted_history_is_told_and_written_again(tmp_path: Path) -> None:
    if sys.platform == "win32":
        return  # There nobody can delete a file that is open.
    rang = threading.Event()
    history = History(tmp_path, rang.set)
    writer = Typist(Session([], history))
    writer.types("a", "b")
    history.flush()
    for file in tmp_path.iterdir():
        file.unlink()
    assert rang.wait(LONG)
    writer.types("c")
    assert history.flush() == 3
    standing = history.standing()
    assert standing.troubles == 1
    assert standing.last_trouble == "The file of the history was deleted or moved."
    history.close()
    again = History(tmp_path)
    session = Session.resume(again, writer.session.draft)
    assert session is not None and Typist(session).text == "abc"
    again.close()


def test_the_writer_goes_on_while_the_disk_hangs(tmp_path: Path, disk: ModuleType) -> None:
    calls: list[int] = []
    rang = threading.Event()

    def look_again() -> None:
        calls.append(threading.get_ident())
        rang.set()

    history = disk.History(tmp_path, look_again)
    writer = Typist(disk.Session([], history))
    writer.types("a")
    history.flush()
    disk.disk_for_test("hangs")
    writer.types(*("b" * 300))
    assert history.standing().handed_over == 301
    assert rang.wait(LONG)
    until("it is told", lambda: history.standing().keeping == "not_kept")
    standing = history.standing()
    assert (standing.reason, standing.message) == ("no_answer", "The disk does not answer.")
    assert standing.flushed < 301
    assert threading.get_ident() not in calls
    for work in (history.flush, history.close):
        with pytest.raises(disk.HistoryFault) as caught:
            work(limit_ms=20)
        assert caught.value.reason == "no_answer"
    disk.disk_for_test("works")
    assert history.flush() == 301
    until("it is kept again", lambda: history.standing().keeping == "kept")
    assert len(calls) <= 4  # Not for every key.
    history.close()


def test_waiting_for_the_disk_does_not_stop_python(tmp_path: Path, disk: ModuleType) -> None:
    history = disk.History(tmp_path)
    writer = Typist(disk.Session([], history))
    disk.disk_for_test("hangs")
    writer.types("a")
    results: list[int] = []
    waits = [
        threading.Thread(target=lambda: results.append(history.flush(LONG * 1_000)))
        for _ in range(3)
    ]
    for thread in waits:
        thread.start()
    writer.types("b", "c")  # This would never be reached if they held Python's lock.
    assert not results
    disk.disk_for_test("works")
    for thread in waits:
        thread.join(LONG)
    assert len(results) == 3
    history.close()


def test_a_full_disk_is_told_and_nothing_is_lost(tmp_path: Path, disk: ModuleType) -> None:
    history = disk.History(tmp_path)
    writer = Typist(disk.Session([], history))
    disk.disk_for_test("is full")
    writer.types("a", "b")
    with pytest.raises(disk.HistoryFault) as caught:
        history.flush()
    assert (caught.value.reason, str(caught.value)) == ("full", "The disk is full.")
    assert history.standing().keeping == "not_kept"
    writer.types("c")
    disk.disk_for_test("works")
    assert history.flush() == 3
    history.close()
    again = disk.History(tmp_path)
    assert Typist(disk.Session.resume(again, writer.session.draft)).text == "abc"
    again.close()


EDITS = 23_000


def long_ago(core: ModuleType, folder: Path) -> tuple[str, str]:
    """A history so long that not all of it is read at once. Every edit is a step of its own. Gives
    the IDs of the draft and of its only paragraph."""
    history = core.History(folder)
    session = core.Session([(None, "action", "One")], history)
    place = session.paragraphs()[0][0], 0
    for n in range(EDITS):
        kind = "action" if n % 2 else "dialogue"
        session.change_kind([place[0]], kind, 0, place, place)
    history.close()
    return session.draft, place[0]


def test_undo_waits_for_steps_that_are_still_being_read(tmp_path: Path, disk: ModuleType) -> None:
    draft, para = long_ago(disk, tmp_path)
    rang = threading.Event()
    history = disk.History(tmp_path, rang.set)
    session = disk.Session.resume(history, draft)
    writer = Typist(session)
    disk.disk_for_test("hangs")
    writer.types("x")
    left = EDITS + 1
    with pytest.raises(disk.CoreRefusal) as caught:
        while True:
            writer.undo()
            left -= 1
    assert caught.value.reason == "not_yet"
    assert 0 < left < EDITS - 10_000  # So many can always be undone at once.
    assert session.labels() == ("", "Change Type")
    disk.disk_for_test("works")
    waited = 0
    while left:
        try:
            writer.undo()
            left -= 1
        except disk.CoreRefusal as refusal:
            assert refusal.reason == "not_yet"
            waited += 1
            assert rang.wait(LONG)
            rang.clear()
    assert session.paragraphs() == [(para, "action", "One")]
    assert session.undo_ends is None
    assert waited < 100
    history.close()


def test_undo_ends_where_the_history_is_damaged(tmp_path: Path, disk: ModuleType) -> None:
    draft, _ = long_ago(disk, tmp_path)
    (tmp_path / "second-copy.db").unlink()
    with contextlib.closing(sqlite3.connect(tmp_path / "history-1.db")) as database:
        database.execute("UPDATE packs SET data = x'00' WHERE last_id BETWEEN 9000 AND 10000")
        database.commit()
    rang = threading.Event()
    history = disk.History(tmp_path, rang.set)
    writer = Typist(disk.Session.resume(history, draft))
    undone = 0
    while True:
        try:
            writer.undo()
            undone += 1
        except disk.CoreRefusal as refusal:
            if refusal.reason == "nothing":
                break
            assert rang.wait(LONG)
            rang.clear()
    assert EDITS - 10_200 < undone < EDITS
    assert writer.session.undo_ends is not None
    assert history.found().missing > 0
    assert history.standing().keeping == "kept"
    history.close()


def test_what_was_found_is_told_until_it_was_shown(tmp_path: Path) -> None:
    history = History(tmp_path)
    Typist(Session([], history)).types("a", "b", "c")
    history.close()
    (tmp_path / "second-copy.db").unlink()
    with contextlib.closing(sqlite3.connect(tmp_path / "history-1.db")) as database:
        database.execute("UPDATE packs SET data = x'00'")
        database.execute("UPDATE copies SET at_ms = 1 WHERE after_id = 0")
        database.commit()
    for _ in range(2):
        history = History(tmp_path)
        found = history.found()
        assert found.damaged is not None
        assert (found.missing, found.missing_files, found.missing_copies) == (3, 0, 1)
        assert not found.is_end_unknown
        history.close()
    with pytest.raises(HistoryFault) as refused:
        history.acknowledge(found)
    assert refused.value.reason == "misuse"
    history = History(tmp_path)
    history.acknowledge(history.found())
    found = history.found()
    assert (found.damaged, found.missing, found.missing_copies) == (None, 0, 0)
    history.close()
    history = History(tmp_path)
    found = history.found()
    assert (found.damaged, found.missing, found.missing_copies) == (None, 0, 0)
    history.close()


def test_a_core_that_stopped_leaves_the_history_whole(tmp_path: Path, disk: ModuleType) -> None:
    history = disk.History(tmp_path)
    writer = Typist(disk.Session([], history))
    writer.types("a", "b")
    disk.panic_after_for_test(1)
    with pytest.raises(disk.CoreRefusal) as caught:
        writer.types("c")
    assert caught.value.reason == "stopped"
    assert (writer.text, history.flush()) == ("ab", 2)
    assert history.close() == ()
    again = disk.History(tmp_path)
    assert Typist(disk.Session.resume(again, writer.session.draft)).text == "ab"
    again.close()


@pytest.mark.parametrize("order", list(itertools.permutations(range(3))))
def test_things_can_be_dropped_in_any_order(tmp_path: Path, order: tuple[int, ...]) -> None:
    class Page:
        def look_again(self) -> None: ...

    page = Page()
    history = History(tmp_path, page.look_again)
    session = Session([], history)
    draft = session.draft
    Typist(session).types("a", "b")
    things = [page, history, session]
    del page, history, session
    for n in order:
        things[n] = None
        gc.collect()

    def opens() -> bool:
        try:
            again.append(History(tmp_path))
        except HistoryFault as refused:
            assert refused.reason == "in_use"
        return bool(again)

    again: list[History] = []
    until("the threads have ended", opens)
    session = Session.resume(again[0], draft)
    assert session is not None and Typist(session).text == "ab"
    assert not again[0].found().has_crashed
    again[0].close()


@pytest.mark.filterwarnings("ignore::pytest.PytestUnraisableExceptionWarning")
def test_a_mistake_in_look_again_is_not_the_business_of_the_history(
    tmp_path: Path, disk: ModuleType, monkeypatch: pytest.MonkeyPatch
) -> None:
    told: list[object] = []
    monkeypatch.setattr(sys, "unraisablehook", lambda said: told.append(said.exc_value))

    def look_again() -> None:
        raise ValueError("a test asked for this")

    history = disk.History(tmp_path, look_again)
    writer = Typist(disk.Session([], history))
    disk.disk_for_test("is full")
    writer.types("a")
    until("it is told", lambda: bool(told))
    disk.disk_for_test("works")
    writer.types("b")
    assert history.flush() == 2
    history.close()
    assert all(isinstance(error, ValueError) for error in told)


# What only a process of its own can show.

SCRIPT = """
import importlib.machinery, importlib.util, os, sys, threading, time
def load(file):
    loader = importlib.machinery.ExtensionFileLoader("_core", file)
    spec = importlib.util.spec_from_file_location("_core", file, loader=loader)
    module = importlib.util.module_from_spec(spec)
    loader.exec_module(module)
    return module
core, folder = load(sys.argv[1]), sys.argv[2]
def types(session, text):
    para, _, there = session.paragraphs()[-1]
    end = para, len(there)
    session.replace(end, end, text, "typing", 0, end, end)
"""


def run(core: ModuleType, folder: Path, script: str) -> subprocess.CompletedProcess[str]:
    command = [sys.executable, "-c", SCRIPT + script, str(core.__file__), str(folder)]
    return subprocess.run(command, capture_output=True, text=True, timeout=LONG, check=False)


@pytest.mark.parametrize("how", ["", "sys.exit(0)", "del history, session"])
def test_the_app_ends_while_the_history_calls(tmp_path: Path, disk: ModuleType, how: str) -> None:
    """The call comes just before the end, during it, or when Python is gone. In the last run it is
    still going on when the app ends."""
    script = """
is_called = threading.Event()
def look_again():
    is_called.set()
    time.sleep({lasts})
history = core.History(folder, look_again)
session = core.Session([], history)
types(session, "a")
history.flush()
core.disk_for_test("is full")
types(session, "a")
is_called.wait({wait})
{how}
"""
    for n in range(12):
        lasts, wait = (0.3, 60) if n == 11 else (0, n / 1_000)
        ended = run(disk, tmp_path / str(n), script.format(lasts=lasts, wait=wait, how=how))
        assert (ended.returncode, ended.stderr) == (0, "")


@pytest.mark.parametrize("does", ["hangs", "works"])
def test_the_app_ends_without_closing_anything(tmp_path: Path, disk: ModuleType, does: str) -> None:
    script = f"""
history = core.History(folder, lambda: None)
session = core.Session([], history)
types(session, "a")
history.flush()
core.disk_for_test({does!r})
types(session, "b")
print(session.draft)
"""
    ended = run(disk, tmp_path, script)
    assert (ended.returncode, ended.stderr) == (0, "")
    again = History(tmp_path)
    session = Session.resume(again, ended.stdout.strip())
    assert session is not None
    assert Typist(session).text in ("a", "ab")
    again.close()


@pytest.mark.skipif(not hasattr(os, "fork"), reason="There is no such thing as a fork here.")
def test_a_forked_process_leaves_the_history_alone(tmp_path: Path, disk: ModuleType) -> None:
    """The new process has only the thread that forked. Nothing there may wait for the others."""
    script = """
import warnings
warnings.simplefilter("ignore")
history = core.History(folder)
session = core.Session([], history)
types(session, "a")
for n in range(20):
    types(session, "b")
    child = os.fork()
    if child == 0:
        types(session, "from the child")
        assert history.standing().keeping == "not_kept"
        for work in (history.flush, history.close, history.drafts):
            try:
                work()
            except core.HistoryFault as fault:
                assert fault.reason == "misuse"
            else:
                raise AssertionError
        del session, history
        sys.exit(7)
    types(session, "c")
    assert os.waitstatus_to_exitcode(os.waitpid(child, 0)[1]) == 7
print(session.draft)
assert history.close() == ()
"""
    ended = run(disk, tmp_path, script)
    assert (ended.returncode, ended.stderr) == (0, "")
    again = History(tmp_path)
    session = Session.resume(again, ended.stdout.strip())
    assert session is not None and Typist(session).text == "a" + "bc" * 20
    assert not again.found().has_crashed
    again.close()


def test_the_normal_build_has_a_disk_like_any_other() -> None:
    assert not hasattr(_core, "disk_for_test")
