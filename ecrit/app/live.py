# SPDX-License-Identifier: GPL-3.0-or-later
"""The project that is open. Everyone who shows a part of it asks here for changes, and hears here
of the changes that others made.

A page shows a change at once, whoever made it. All others are listeners. They get what has happened
in batches, after the page has been painted, so that nobody who types waits for them.
"""

from __future__ import annotations

import logging
import threading
import time
import weakref
from collections.abc import Callable, Mapping, Sequence
from types import MappingProxyType
from typing import TYPE_CHECKING, NamedTuple, Protocol

from PySide6.QtCore import QObject, QTimer, Signal
from shiboken6 import isValid

from ecrit.app.trouble import TOLD, Ours

if TYPE_CHECKING:
    from ecrit._core import (
        Kind,
        Notice,
        Origin,
        Outcome,
        Para,
        PartKind,
        Place,
        Project,
        SceneGoal,
        Snapshot,
    )

log = logging.getLogger(__name__)

UNPAINTED_MS = 50
"""So long the listeners wait for the page to be painted. It is not when it is hidden, or when
nothing in view has changed."""
SLOW_MS = 8
"""Half of the time from one picture on the screen to the next. A listener that takes longer is
named in the log. Whatever needs so long is a job."""


class WrongThread(RuntimeError):
    """Another thread than the window's called the live project. This is always a bug."""


class Change(NamedTuple):
    """What an edit did to one part."""

    notices: tuple[Notice, ...]
    selection: tuple[Place, Place] | None
    """The anchor and the cursor. `None` when they stay where they are, because what the edit left
    selected is in another document."""
    label: str | None
    """The name of the step that was undone or redone."""


class Batch(NamedTuple):
    """One edit, as far as it changed the part that somebody listens to."""

    before: int
    after: int
    notices: tuple[Notice, ...]


class Page(Protocol):
    """Whoever shows a part and lets the writer work on it."""

    settle: Callable[[], None]
    """Gives the core what is on the page and nowhere else, because an edit is about to come."""
    follow: Callable[[Change], None]
    """Shows an edit that the core has just made, unless it is the answer to this page's own."""


class Listener(Protocol):
    """Whoever shows something that is made from a part, such as a list."""

    begin: Callable[[Snapshot], None]
    """This is the part now. Everything from before counts no more."""
    follow: Callable[[Sequence[Batch]], None]
    """What has happened since, in order. The part is now as the last of them left it. This has
    2 ms in a script of 120 pages."""


class _Listening:
    def __init__(self, name: str, part: str, listener: Listener) -> None:
        self.name, self.part, self.listener = name, part, listener
        self.version = 0


class LiveProject(QObject):
    """The only one that holds the core's project. It belongs to the thread of the window."""

    edited = Signal()
    """The core has made an edit. Listeners hear of it later."""
    stepped = Signal(object)
    """A step was undone or redone. This is the `Outcome`, with all that it changed."""
    named = Signal()
    """A title has changed, or there are more or fewer plan documents. This is told at once."""
    removed = Signal(str)
    """The listener with this name has failed, and hears nothing any more."""

    def __init__(self, project: Project) -> None:
        super().__init__()
        self._project = project
        self._thread = threading.get_ident()
        self._pages: list[tuple[str, weakref.ref[Page]]] = []
        self._listeners: list[_Listening] = []
        self._waiting: dict[str, list[Batch]] = {}
        self._later = QTimer(self)
        self._later.setSingleShot(True)
        self._later.timeout.connect(self._deliver)

    @property
    def _core(self) -> Project:
        """Only for this module, because nobody would hear of an edit that goes past `edit`."""
        if threading.get_ident() != self._thread:
            raise WrongThread("The live project was called from another thread than the window's.")
        return self._project

    def part(self, part: str | None = None) -> LivePart:
        """A draft or plan document, or else the draft that is open."""
        return LivePart(self, part or self._core.draft)

    def parts(self) -> tuple[tuple[str, PartKind, int], ...]:
        """Every part with its version, so this is another one after any edit."""
        return self._core.parts()

    def plan(self) -> tuple[tuple[str, str], ...]:
        """The ID and the title of every plan document, in their order."""
        return self._core.plan()

    def title(self, part: str) -> str:
        return self._core.title(part)

    def everything(self, shown: Mapping[str, tuple[str, str]] = MappingProxyType({})) -> str:
        """The script and every plan document, each with its title, for another program. `shown` has
        the title and words of parts of which a page knows better than the core."""
        pieces = []
        for part in (self._core.draft, *(own for own, _ in self.plan())):
            pieces += shown.get(part) or (self.title(part), self.part(part).words())
        return "\n\n".join(piece for piece in pieces if piece)

    def snapshot(self, part: str) -> Snapshot:
        return self._core.snapshot(part)

    def edit(self, edit: str, *details: object) -> Outcome:
        """Has the core make an edit. The pages show it before this returns."""
        outcome = getattr(self._core, edit)(*details)
        heard = {listening.part for listening in self._listeners}
        for part, before, after, notices in outcome.changes:
            for page in self._shown(part):
                page.follow(Change(notices, None, None))
            if part in heard:
                self._waiting.setdefault(part, []).append(Batch(before, after, notices))
        if self._waiting and not self._later.isActive():
            self._later.start(UNPAINTED_MS)
        if any(_is_about_fields(notice) for *_, notices in outcome.changes for notice in notices):
            self.named.emit()
        self.edited.emit()
        if outcome.label is not None:
            self.stepped.emit(outcome)
        return outcome

    # The pages

    def show_on(self, page: Page, part: str) -> None:
        """This page shows this part from now on, and no other."""
        self.leave(page)
        self._pages.append((part, weakref.ref(page)))

    def leave(self, page: Page) -> None:
        self._pages = [(part, own) for part, own in self._pages if own() not in (None, page)]

    def _shown(self, part: str) -> list[Page]:
        pages = [own() for shown, own in self._pages if shown == part]
        # Qt may have thrown a page away that Python still knows.
        return [page for page in pages if page is not None and isValid(page)]

    def settle(self) -> None:
        """Whoever is about to change something calls this first, before looking where to do it."""
        for part, _ in self._pages:
            for page in self._shown(part):
                page.settle()

    def painted(self) -> None:
        """A page has been painted. Now there is time for everybody else."""
        if self._waiting and self._later.interval() > 0:
            self._later.start(0)

    # The listeners

    def listen(self, name: str, part: str, listener: Listener) -> None:
        """Tells a listener what a part is, and from now on what happens to it."""
        self.stop_listening(listener)
        listening = _Listening(name, part, listener)
        self._listeners.append(listening)
        snapshot = self.snapshot(part)
        listening.version = snapshot.version
        self._tell(listening, listener.begin, snapshot)

    def stop_listening(self, listener: Listener) -> None:
        self._listeners = [own for own in self._listeners if own.listener is not listener]

    def _deliver(self) -> None:
        waiting, self._waiting = self._waiting, {}
        for listening in tuple(self._listeners):
            batches = waiting.get(listening.part, ())
            # Who has only just begun to listen knows some of them from the snapshot.
            new = [batch for batch in batches if batch.after > listening.version]
            if new:
                listening.version = new[-1].after
                self._tell(listening, listening.listener.follow, new)

    def _tell(self, listening: _Listening, hear: Callable[[object], None], what: object) -> None:
        started = time.perf_counter()
        try:
            hear(what)
        except BaseException:  # A panic in the core is no `Exception`.
            name = Ours(listening.name)
            log.exception("%s has failed and hears of no more changes.", name, extra=TOLD)
            self.stop_listening(listening.listener)
            self.removed.emit(listening.name)
            return
        taken = (time.perf_counter() - started) * 1_000
        if taken > SLOW_MS:
            log.warning("%s took %.0f ms for a change.", Ours(listening.name), taken)


def _is_about_fields(notice: Notice) -> bool:
    return notice[0] in ("part_added", "field_set", "field_added", "field_removed")


class LivePart:
    """One draft or plan document of the live project."""

    def __init__(self, live: LiveProject, part: str) -> None:
        self.live = live
        self.id = part

    @property
    def version(self) -> int:
        return self.live._core.version(self.id)

    def snapshot(self) -> Snapshot:
        return self.live.snapshot(self.id)

    def paragraphs(self) -> list[Para]:
        return self.snapshot().paragraphs()

    def text(self, para: str) -> str:
        return self.live._core.text(self.id, para)

    def title(self) -> str:
        return self.live.title(self.id)

    def words(self) -> str:
        """As they are on the page, for another program."""
        return "\n".join(text for _, _, text in self.paragraphs()).replace("\u2028", "\n")

    def scene_of(self, para: str) -> str | None:
        return self.live._core.scene_of(self.id, para)

    def can_move_scene(self, scene: str, to: SceneGoal) -> bool:
        return self.live._core.can_move_scene(self.id, scene, to)

    def labels(self) -> tuple[str | None, str | None]:
        return self.live._core.labels()

    def end_step(self) -> None:
        self.live._core.end_step()

    def show_on(self, page: Page) -> None:
        self.live.show_on(page, self.id)

    def settle(self) -> None:
        self.live.settle()

    def painted(self) -> None:
        self.live.painted()

    def listen(self, name: str, listener: Listener) -> None:
        self.live.listen(name, self.id, listener)

    def replace(
        self,
        start: Place,
        end: Place,
        text: str,
        origin: Origin,
        now_ms: int,
        anchor: Place,
        cursor: Place,
    ) -> Change:
        return self._edit("replace", self.id, start, end, text, origin, now_ms, anchor, cursor)

    def paste(
        self,
        start: Place,
        end: Place,
        text: str,
        origin: Origin,
        now_ms: int,
        anchor: Place,
        cursor: Place,
    ) -> Change:
        return self._edit("paste", self.id, start, end, text, origin, now_ms, anchor, cursor)

    def move_range(
        self, start: Place, end: Place, to: Place, now_ms: int, anchor: Place, cursor: Place
    ) -> Change:
        return self._edit("move_range", self.id, start, end, to, now_ms, anchor, cursor)

    def insert_paras(
        self,
        start: Place,
        end: Place,
        paras: Sequence[tuple[str | None, Kind, str]],
        origin: Origin,
        now_ms: int,
        anchor: Place,
        cursor: Place,
    ) -> Change:
        return self._edit(
            "insert_paras", self.id, start, end, paras, origin, now_ms, anchor, cursor
        )

    def split(self, place: Place, kind: Kind, now_ms: int, anchor: Place, cursor: Place) -> Change:
        return self._edit("split", self.id, place, kind, now_ms, anchor, cursor)

    def change_kind(
        self, ids: Sequence[str], kind: Kind, now_ms: int, anchor: Place, cursor: Place
    ) -> Change:
        return self._edit("change_kind", self.id, ids, kind, now_ms, anchor, cursor)

    def move(
        self, ids: Sequence[str], after: str | None, now_ms: int, anchor: Place, cursor: Place
    ) -> Change:
        return self._edit("move", self.id, ids, after, now_ms, anchor, cursor)

    def move_scene(
        self, scene: str, to: SceneGoal, now_ms: int, anchor: Place, cursor: Place
    ) -> Change:
        return self._edit("move_scene", self.id, scene, to, now_ms, anchor, cursor)

    def set_title(
        self, text: str, origin: Origin, now_ms: int, anchor: Place, cursor: Place
    ) -> Change:
        """The places are those on the page, for undo."""
        spot = self.id, anchor, cursor
        return self._edit("set_title", self.id, text, origin, now_ms, spot)

    def add_plan_document(self, now_ms: int, anchor: Place, cursor: Place) -> str:
        """Makes one and gives its ID. The places are those in this part, for undo."""
        outcome = self.live.edit("add_plan_document", now_ms, (self.id, anchor, cursor))
        [(new, *_)] = outcome.changes
        return new

    def delete(self, now_ms: int, anchor: Place, cursor: Place) -> Change:
        """Deletes this plan document."""
        spot = self.id, anchor, cursor
        return self._edit("delete_plan_document", self.id, now_ms, spot)

    def undo(self, now_ms: int) -> Change:
        return self._edit("undo", now_ms)

    def redo(self, now_ms: int) -> Change:
        return self._edit("redo", now_ms)

    def _edit(self, edit: str, *details: object) -> Change:
        """Has the core make an edit, and gives what of it happened in this part."""
        outcome = self.live.edit(edit, *details)
        notices, selection = (), None
        for part, _, _, told in outcome.changes:
            if part == self.id:
                notices = told
        spot = outcome.selection
        if spot is not None and spot[0] == self.id:
            selection = spot[1], spot[2]
        return Change(notices, selection, outcome.label)
