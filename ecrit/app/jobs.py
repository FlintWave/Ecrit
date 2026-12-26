# SPDX-License-Identifier: GPL-3.0-or-later
"""Work that takes longer than a moment. It is done beside the window, on a view of a part that does
not change any more, so nobody who types waits for it.

A job makes something for the screen. If the script has moved on when it is done, nobody sees what
came of it.
"""

from __future__ import annotations

import logging
from collections.abc import Callable
from typing import TYPE_CHECKING, NamedTuple, Protocol

from PySide6.QtCore import QObject, Qt, QThreadPool, Signal

from ecrit.app.trouble import TOLD, Ours

if TYPE_CHECKING:
    from ecrit._core import Snapshot
    from ecrit.app.live import LiveProject

log = logging.getLogger(__name__)

THREADS = 2


class Receiver(Protocol):
    """Whoever shows what a job makes. It is called on the thread of the window."""

    arrived: Callable[[object], None]
    """This belongs to the script as it is now."""
    failed: Callable[[], None]
    """There will be nothing for the script as it is now."""


class _Job(NamedTuple):
    name: str
    snapshot: Snapshot
    work: Callable[[Snapshot], object]
    receiver: Receiver


class Jobs(QObject):
    """Belongs to the thread of the window."""

    failed = Signal(str)
    """The job with this name made a mistake."""
    _done = Signal(object, object, object)
    """A job, what it made, and the mistake it ended with. This comes from another thread."""

    def __init__(self, live: LiveProject) -> None:
        super().__init__()
        self._live = live
        self._pool = QThreadPool(self)
        self._pool.setMaxThreadCount(THREADS)
        self._running: set[str] = set()
        self._waiting: dict[str, _Job] = {}
        self._is_closed = False
        self._done.connect(self._finish, Qt.ConnectionType.QueuedConnection)

    def ask(
        self,
        name: str,
        snapshot: Snapshot,
        work: Callable[[Snapshot], object],
        receiver: Receiver,
    ) -> None:
        """Has this work done on the snapshot, as soon as there is a thread for it. While a job of
        the same name runs, only the newest one waits. The work has to be a function of the core
        that lets go of Python's lock, because Python in another thread slows down typing."""
        job = _Job(name, snapshot, work, receiver)
        if self._is_closed:
            return
        if name in self._running:
            self._waiting[name] = job
        else:
            self._start(job)

    def close(self) -> None:
        """Nothing starts any more, and nobody hears of what is still running."""
        self._is_closed = True

    def wait(self) -> None:
        """Until the last job is done. Python must not end while one uses it."""
        self._pool.waitForDone()

    def _start(self, job: _Job) -> None:
        self._running.add(job.name)
        self._pool.start(lambda: self._work(job))

    def _work(self, job: _Job) -> None:
        """This runs in a thread of the pool."""
        result = mistake = None
        try:
            result = job.work(job.snapshot)
        except BaseException as error:  # A panic in the core is no `Exception`.
            mistake = error
        self._done.emit(job, result, mistake)

    def _finish(self, job: _Job, result: object, mistake: BaseException | None) -> None:
        if self._is_closed:
            return
        self._running.discard(job.name)
        newer = self._waiting.pop(job.name, None)
        if newer is not None:
            self._start(newer)
        part = self._live.part(job.snapshot.part)
        is_old = newer is not None or part.version != job.snapshot.version
        if mistake is not None:
            log.error("%s has failed.", Ours(job.name), exc_info=mistake, extra=TOLD)
        if is_old:
            return
        if mistake is None:
            job.receiver.arrived(result)
        else:
            job.receiver.failed()
            self.failed.emit(job.name)
