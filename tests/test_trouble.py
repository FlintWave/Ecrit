# SPDX-License-Identifier: GPL-3.0-or-later
"""Mistakes of Écrit's own: every one is told and noted, and the log has no words of a writer."""

import ast
import importlib
import inspect
import logging
import pkgutil
import sys
import threading
from collections.abc import Callable, Iterator
from pathlib import Path

import pytest
from PySide6.QtCore import QObject, QThreadPool, QTimer, Signal
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QPushButton, QWidget

import ecrit
from ecrit._core import HistoryFault, Project
from ecrit.app import trouble as trouble_module
from ecrit.app.trouble import MOST_BYTES, TOLD, Ours, Trouble
from ecrit.ui.guard import guarded

SOURCES = sorted(Path(ecrit.__file__).parent.rglob("*.py"))
SECRET = "Zoë drowns in Act Two"
log = logging.getLogger("ecrit.tests")


class Listening:
    def __init__(self, trouble: Trouble) -> None:
        self.trouble, self.told = trouble, 0
        trouble.happened.connect(self._hear)

    def _hear(self) -> None:
        self.told += 1

    @property
    def text(self) -> str:
        return self.trouble.file.read_text("utf-8")


@pytest.fixture
def noted(tmp_path: Path, capfd: pytest.CaptureFixture[str]) -> Iterator[Listening]:
    """Standard error is that of `capfd` from the beginning."""
    before = sys.excepthook, threading.excepthook, sys.unraisablehook
    trouble = Trouble(tmp_path / "in here" / "ecrit.log")
    trouble.begin()
    yield Listening(trouble)
    trouble.end()
    assert before == (sys.excepthook, threading.excepthook, sys.unraisablehook)


def fail(*_: object) -> None:
    """In the way that Python does, with the words that it could not deal with."""
    try:
        int(SECRET)
    except ValueError as error:
        raise KeyError(SECRET) from error


# Where mistakes happen


class Speaker(QObject):
    said = Signal()


@guarded
class Drawn(QWidget):
    def paintEvent(self, _: object) -> None:
        fail()


@guarded
class Pressed(QPushButton):
    def keyPressEvent(self, _: object) -> None:
        fail()


class Unloved:
    def __del__(self) -> None:
        fail()


def click() -> None:
    button = QPushButton()
    button.clicked.connect(fail)
    button.click()


def signal() -> None:
    speaker = Speaker()
    speaker.said.connect(fail)
    speaker.said.emit()


def paint() -> None:
    Drawn().grab()


def press() -> None:
    QTest.keyClick(Pressed(), "a")


def thread() -> None:
    running = threading.Thread(target=fail)
    running.start()
    running.join()


def pool() -> None:
    pool = QThreadPool()
    pool.start(fail)
    pool.waitForDone()


def forget() -> None:
    Unloved()


@pytest.mark.parametrize(
    "happen",
    [click, signal, lambda: QTimer.singleShot(0, fail), paint, press, thread, pool, forget],
    ids=["button", "signal", "timer", "painting", "key", "thread", "pool", "end of an object"],
)
def test_a_mistake_that_nobody_catches(noted, qtbot, capfd, happen: Callable[[], None]) -> None:
    happen()
    qtbot.waitUntil(lambda: noted.told == 1)
    assert noted.trouble.has_happened and noted.trouble.is_written
    screen = capfd.readouterr().err
    for text in (noted.text, screen):
        assert "ERROR ecrit: Écrit made a mistake that nobody has caught.\n  KeyError\n" in text
        assert f"    {__name__}:" in text and " in fail\n" in text
        assert "\n  ValueError\n" in text  # What came before it.
        assert not any(word in text for word in ("Zoë", "drowns", str(noted.trouble.file.parent)))


def test_a_mistake_in_a_handler_goes_no_further(noted, qapp) -> None:
    """Without the guard it would come up in the next handler, which has done nothing wrong."""

    @guarded
    class Both(Pressed):
        def event(self, event: object) -> bool:
            return super().event(event)

    QTest.keyClick(Both(), "a")
    assert noted.told == 1
    [made] = [line for line in noted.text.splitlines() if "ERROR" in line]
    assert made.endswith("Écrit made a mistake that nobody has caught.")


def called_by_qt() -> Iterator[tuple[type, str]]:
    """Every method of ours in place of one of Qt's."""
    for found in pkgutil.walk_packages(ecrit.__path__, "ecrit."):
        if found.name == "ecrit.__main__":
            continue
        for cls in vars(importlib.import_module(found.name)).values():
            if not inspect.isclass(cls) or cls.__module__ != found.name:
                continue
            theirs = [base for base in cls.__mro__ if base.__module__.startswith("PySide6")]
            for name, method in vars(cls).items():
                if inspect.isfunction(method) and any(name in vars(base) for base in theirs):
                    yield cls, name


def test_every_method_that_qt_calls_is_guarded() -> None:
    """The ones below are only called by us, and then a mistake belongs to whoever called."""
    ours = {"undo", "redo", "copy", "cut", "move", "setDocument", "__init__"}
    found = [(cls, name) for cls, name in called_by_qt() if name not in ours]
    assert len(found) > 30
    bare = [
        f"{cls.__name__}.{name}"
        for cls, name in found
        if vars(cls)[name].__globals__["__name__"] != "ecrit.ui.guard"
    ]
    assert bare == []


def test_after_a_mistake_qt_gets_an_answer(noted, qapp) -> None:
    from ecrit.ui.guard import ANSWERS

    methods = {name: lambda self, *_: fail() for name in ANSWERS}
    broken = guarded(type("Broken", (), methods))()
    for name, answer in ANSWERS.items():
        assert type(getattr(broken, name)()) is type(answer())
    # Each of them says what it answers, so none is left out that has to.
    for cls, name in called_by_qt():
        method = vars(cls)[name]
        if hasattr(method, "__wrapped__") and name not in ANSWERS:
            assert inspect.signature(method).return_annotation == "None", (cls, name)


# What is noted


def test_only_fixed_words_and_numbers_are_written(noted) -> None:
    class Odd:
        def __str__(self) -> str:
            return SECRET

    log.info("%s and %r and %s, %d of %.1f", SECRET, Path(SECRET), Odd(), 3, 2.55)
    log.info("%(a)s", {"a": SECRET})
    log.warning("%s: %s", Ours("The list"), OSError(28, SECRET, SECRET))
    assert "INFO ecrit.tests: (left out) and '(left out)' and (left out), 3 of 2.5" in noted.text
    assert "WARNING ecrit.tests: The list: OSError ENOSPC\n" in noted.text
    assert "drowns" not in noted.text and noted.told == 0


def test_what_the_core_says_is_named_by_its_reason(noted, tmp_path: Path) -> None:
    project = Project([])
    try:
        project.undo(0)
    except ValueError as refusal:
        log.error("Refused.", exc_info=refusal)
    (tmp_path / "file").write_text(SECRET, encoding="utf-8")
    with pytest.raises(HistoryFault) as fault:
        ecrit._core.History(tmp_path / "file")
    log.warning("No history: %s", fault.value)
    assert "\n  CoreRefusal nothing\n" in noted.text
    assert f"No history: HistoryFault {fault.value.reason}\n" in noted.text
    assert str(tmp_path) not in noted.text


def test_a_failure_of_the_core_says_where_it_was(noted, core_for_tests, capfd, monkeypatch) -> None:
    """Rust quotes the text that it could not deal with, and that can be the script."""
    core = core_for_tests
    monkeypatch.setattr(trouble_module, "take_failures", core.take_failures)
    core.take_failures()
    project = core.Project([(None, "action", SECRET)])
    [(para, _, _)] = project.snapshot(project.draft).paragraphs()
    core.panic_after_for_test(1)
    here = para, 0
    try:
        project.replace(project.draft, here, here, "x", "typing", 0, here, here)
    except core.CoreRefusal:
        log.exception("The core has stopped.")
    [line] = [line for line in noted.text.splitlines() if "has failed at" in line]
    assert line.startswith("  The core has failed at crates/ecrit-core/src/test_panic.rs:")
    screen = capfd.readouterr().err
    assert "The core of Écrit has failed at crates/ecrit-core/src/test_panic.rs:" in screen
    assert "panicked" not in screen and "drowns" not in screen
    assert core.take_failures() == []


def test_log_messages_are_fixed_words() -> None:
    """The log takes them as they are, so nothing may be put into one before that."""
    found = []
    for source in SOURCES:
        for node in ast.walk(ast.parse(source.read_text("utf-8"))):
            if (
                isinstance(node, ast.Call)
                and isinstance(node.func, ast.Attribute)
                and isinstance(node.func.value, ast.Name)
                and node.func.value.id in ("log", "logging", "APP")
                and node.func.attr
                in ("debug", "info", "warning", "error", "exception", "critical", "log")
            ):
                found.append(node)
                assert isinstance(node.args[0], ast.Constant), f"{source}:{node.lineno}"
    assert len(found) > 20


def test_ours_is_never_a_writers() -> None:
    """Whoever marks text as Écrit's own is looked at here."""
    marked = {
        ast.unparse(node.args[0])
        for source in SOURCES
        for node in ast.walk(ast.parse(source.read_text("utf-8")))
        if isinstance(node, ast.Call) and getattr(node.func, "id", None) == "Ours"
    }
    assert marked == {"listening.name", "job.name", "standing.reason or standing.keeping"}


# How often


def test_what_repeats_itself_is_told_once(noted) -> None:
    for _ in range(1_000):
        try:
            fail()
        except KeyError:
            sys.excepthook(*sys.exc_info())
    assert noted.told == 1
    made = [line for line in noted.text.splitlines() if "ERROR" in line]
    assert len(made) == 4  # The first, the tenth, the hundredth and the thousandth.
    assert made[1].endswith("This is the same for the 10th time.")
    # Another one is another one, also when it is of the same kind.
    try:
        {}[SECRET]
    except KeyError:
        sys.excepthook(*sys.exc_info())
    assert noted.told == 2


def test_who_tells_in_better_words_says_so(noted) -> None:
    log.error("The word count has failed.", extra=TOLD)
    assert (noted.told, noted.trouble.has_happened) == (0, False)
    log.error("Something else has failed.")
    assert (noted.told, noted.trouble.has_happened) == (1, True)


def test_a_mistake_that_goes_very_deep(noted) -> None:
    def deeper(n: int) -> int:
        return deeper(n + 1)

    try:
        deeper(0)
    except RecursionError:
        log.exception("Too deep.")
    assert "\n  RecursionError\n" in noted.text and len(noted.text.splitlines()) < 50
    assert " more\n" in noted.text


# The file


def test_it_does_not_grow_without_end(noted) -> None:
    for n in range(30_000):
        log.info("This is a line of the log, and there are very many of them: %d", n)
    files = sorted(noted.trouble.file.parent.iterdir())
    assert [file.name for file in files] == ["ecrit.log", "ecrit.log.1"]
    assert all(0 < file.stat().st_size <= MOST_BYTES for file in files)
    assert " 29999\n" in noted.text


def test_the_next_time_goes_on_in_the_same_file(noted) -> None:
    log.info("One.")
    again = Trouble(noted.trouble.file)
    again.begin()
    log.info("Two.")
    again.end()
    assert noted.text.count("One.") == 1 and noted.text.count("Two.") == 2


@pytest.mark.skipif(sys.platform == "win32", reason="Windows has other rights")
def test_nobody_else_can_read_it(noted) -> None:
    log.info("One.")
    assert noted.trouble.file.stat().st_mode & 0o777 == 0o600
    assert noted.trouble.file.parent.stat().st_mode & 0o077 == 0


def test_a_log_that_cannot_be_written(tmp_path: Path, capfd) -> None:
    (tmp_path / "file").write_text("no folder", encoding="utf-8")
    trouble = Trouble(tmp_path / "file" / "ecrit.log")
    heard = Listening(trouble)
    trouble.begin()
    log.error("%s", SECRET)
    assert heard.told == 1 and not trouble.is_written
    trouble.end()
    screen = capfd.readouterr().err
    assert "The log cannot be written: " in screen and "Error E" in screen
    assert "Traceback" not in screen and "drowns" not in screen
    assert str(tmp_path) not in screen


def test_ending_from_the_terminal_is_no_mistake(noted, capfd) -> None:
    sys.excepthook(KeyboardInterrupt, KeyboardInterrupt(), None)
    assert noted.told == 0 and "KeyboardInterrupt" in capfd.readouterr().err
