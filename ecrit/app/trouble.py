# SPDX-License-Identifier: GPL-3.0-or-later
"""Mistakes of Écrit's own. Every one of them reaches the log and the writer.

Two things bring a mistake here: something in `ecrit` logs an error, or a mistake was caught by
nobody, in a slot, a timer, a thread or, by way of `ecrit/ui/guard.py`, an event handler.

The log holds nothing of what a writer has written or named. So it takes the fixed words of a log
message and numbers, and of a mistake only its type and the lines of code. It leaves out all other
text, also that of the mistake itself, because Python, Qt and the core quote what they could not
deal with.
"""

from __future__ import annotations

import errno
import logging
import os
import sys
import threading
import traceback
from collections import Counter
from logging.handlers import RotatingFileHandler
from pathlib import Path
from types import TracebackType

from PySide6.QtCore import QObject, Signal

from ecrit._core import CoreRefusal, HistoryFault, take_failures

APP = logging.getLogger("ecrit")
MOST_BYTES = 500_000
"""The log is that long at most. Then it is put aside, in place of the one put aside before."""
MOST_LINES = 20
"""Of one mistake, at its beginning and at its end each."""
TOLD = {"is_told": True}
"""For `extra` of a log message, if the writer hears of this mistake in better words."""


class Ours(str):
    """Text that Écrit has made and no writer, so the log may hold it."""


class Trouble(QObject):
    """Writes the log, and says when there is something to tell."""

    happened = Signal()
    """A mistake that has not happened before. It can come from any thread."""

    def __init__(self, file: Path) -> None:
        super().__init__()
        self.file = file
        self.has_happened = False
        self._book = _Book(self)

    @property
    def is_written(self) -> bool:
        """Whether the log can be written."""
        return not self._book.file.is_failing

    def begin(self) -> None:
        self._before = sys.excepthook, threading.excepthook, sys.unraisablehook, APP.level
        APP.addHandler(self._book)
        APP.setLevel(logging.INFO)
        sys.excepthook = _caught_by_nobody
        threading.excepthook = lambda what: _caught_by_nobody(*what[:3])
        sys.unraisablehook = lambda what: _caught_by_nobody(*what[:3])

    def end(self) -> None:
        sys.excepthook, threading.excepthook, sys.unraisablehook, level = self._before
        APP.setLevel(level)
        APP.removeHandler(self._book)
        self._book.close()

    def tell(self) -> None:
        self.has_happened = True
        self.happened.emit()


def _caught_by_nobody(
    kind: type[BaseException], mistake: BaseException | None, trace: TracebackType | None
) -> None:
    if issubclass(kind, KeyboardInterrupt | SystemExit):
        sys.__excepthook__(kind, mistake, trace)
        return
    APP.error("Écrit made a mistake that nobody has caught.", exc_info=(kind, mistake, trace))


class _Book(logging.Handler):
    """Hears everything that `ecrit` logs. What repeats itself is written the first time, the tenth,
    the hundredth and so on, and told the first time."""

    def __init__(self, trouble: Trouble) -> None:
        super().__init__()
        self.file = _File(trouble.file)
        self._trouble = trouble
        self._outs: tuple[logging.Handler, ...] = (self.file, _Screen())
        for out in self._outs:
            out.setFormatter(Careful())
        self._times: Counter[object] = Counter()

    def emit(self, record: logging.LogRecord) -> None:
        mistake = record.exc_info[1] if record.exc_info else None
        record.lines = _described(mistake) if mistake is not None else []
        record.times = 1
        if record.levelno >= logging.WARNING:
            what = record.msg, *record.lines
            self._times[what] += 1
            record.times = self._times[what]
        record.lines += [f"  The core has failed at {place}" for place in take_failures()]
        if str(record.times).strip("0") == "1":
            for out in self._outs:
                if record.levelno >= out.level:
                    out.handle(record)
        is_new = record.levelno >= logging.ERROR and record.times == 1
        if is_new and not getattr(record, "is_told", False):
            self._trouble.tell()

    def close(self) -> None:
        for out in self._outs:
            out.close()
        super().close()


class _File(RotatingFileHandler):
    """The file of the log. If it cannot be written, Python would print the whole record, with the
    words that are left out here."""

    is_failing = False

    def __init__(self, file: Path) -> None:
        super().__init__(
            file,
            maxBytes=MOST_BYTES,
            backupCount=1,
            encoding="utf-8",
            errors="backslashreplace",
            delay=True,
        )

    def emit(self, record: logging.LogRecord) -> None:
        self.is_failing = False
        super().emit(record)

    def _open(self):
        Path(self.baseFilename).parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        return open(
            self.baseFilename,
            self.mode,
            encoding=self.encoding,
            errors=self.errors,
            opener=lambda path, flags: os.open(path, flags, 0o600),
        )

    def handleError(self, record: logging.LogRecord) -> None:
        self.is_failing = True
        if sys.stderr is not None:
            print(f"The log cannot be written: {_kind(sys.exception())}", file=sys.stderr)


class _Screen(logging.StreamHandler):
    """Standard error, which hears only of trouble. Many systems keep that somewhere too, so it gets
    the same words. Windows gives none to a program with a window."""

    def __init__(self) -> None:
        logging.Handler.__init__(self, logging.WARNING)

    @property
    def stream(self):
        return sys.stderr

    def handleError(self, record: logging.LogRecord) -> None:
        """There is nobody on the other side, and the file has it. So this is not tried again."""
        self.setLevel(logging.CRITICAL + 1)


class Careful(logging.Formatter):
    """Writes nothing that could be the words of a writer."""

    def format(self, record: logging.LogRecord) -> str:
        when = self.formatTime(record)
        given = record.args if isinstance(record.args, tuple) else (record.args,)
        said = str(record.msg) % tuple(map(_careful, given)) if record.args else str(record.msg)
        if record.times > 1:
            said += f" This is the same for the {record.times}th time."
        return "\n".join([f"{when} {record.levelname} {record.name}: {said}", *record.lines])


def _careful(given: object) -> object:
    if given is None or isinstance(given, int | float | Ours):
        return given
    if isinstance(given, BaseException):
        return _kind(given)
    return "(left out)"


def _kind(mistake: BaseException) -> str:
    """What kind of mistake it is, in the words of the code."""
    kind = type(mistake).__qualname__
    if isinstance(mistake, CoreRefusal | HistoryFault):
        return f"{kind} {mistake.reason}"
    if isinstance(mistake, OSError) and mistake.errno in errno.errorcode:
        return f"{kind} {errno.errorcode[mistake.errno]}"
    return kind


def _described(mistake: BaseException) -> list[str]:
    """The mistake and those that led to it, each with the lines of code that it went through."""
    lines, seen = [], set()
    while mistake is not None and id(mistake) not in seen:
        seen.add(id(mistake))
        lines.append(f"  {_kind(mistake)}")
        way = [
            f"    {frame.f_globals.get('__name__')}:{line} in {frame.f_code.co_qualname}"
            for frame, line in traceback.walk_tb(mistake.__traceback__)
        ]
        if len(way) > 2 * MOST_LINES:
            way[MOST_LINES:-MOST_LINES] = [f"    {len(way) - 2 * MOST_LINES} more"]
        lines += way
        before = None if mistake.__suppress_context__ else mistake.__context__
        mistake = mistake.__cause__ or before
    return lines
