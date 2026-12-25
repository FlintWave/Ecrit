# SPDX-License-Identifier: GPL-3.0-or-later
"""The project that is open, for whoever shows a part of it."""

from __future__ import annotations

from collections.abc import Sequence
from typing import TYPE_CHECKING, NamedTuple

if TYPE_CHECKING:
    from ecrit._core import Kind, Notice, Origin, Outcome, Para, Place, Project


class Change(NamedTuple):
    """What an edit did to one part."""

    notices: tuple[Notice, ...]
    selection: tuple[Place, Place] | None
    """The anchor and the cursor. `None` when they stay where they are, because what the edit left
    selected is in another document."""
    label: str | None
    """The name of the step that was undone or redone."""


class LivePart:
    """One draft or plan document of the project. The page asks it for every edit, and hears nothing
    of the other parts."""

    def __init__(self, project: Project, part: str) -> None:
        self.project = project
        self.id = part

    @property
    def version(self) -> int:
        return self.project.version(self.id)

    def paragraphs(self) -> list[Para]:
        return self.project.snapshot(self.id).paragraphs()

    def text(self, para: str) -> str:
        return self.project.text(self.id, para)

    def labels(self) -> tuple[str | None, str | None]:
        return self.project.labels()

    def end_step(self) -> None:
        self.project.end_step()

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
        project = self.project
        return self._own(project.replace(self.id, start, end, text, origin, now_ms, anchor, cursor))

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
        project = self.project
        return self._own(project.paste(self.id, start, end, text, origin, now_ms, anchor, cursor))

    def move_range(
        self, start: Place, end: Place, to: Place, now_ms: int, anchor: Place, cursor: Place
    ) -> Change:
        project = self.project
        return self._own(project.move_range(self.id, start, end, to, now_ms, anchor, cursor))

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
        project = self.project
        return self._own(
            project.insert_paras(self.id, start, end, paras, origin, now_ms, anchor, cursor)
        )

    def split(self, place: Place, kind: Kind, now_ms: int, anchor: Place, cursor: Place) -> Change:
        return self._own(self.project.split(self.id, place, kind, now_ms, anchor, cursor))

    def change_kind(
        self, ids: Sequence[str], kind: Kind, now_ms: int, anchor: Place, cursor: Place
    ) -> Change:
        return self._own(self.project.change_kind(self.id, ids, kind, now_ms, anchor, cursor))

    def move(
        self, ids: Sequence[str], after: str | None, now_ms: int, anchor: Place, cursor: Place
    ) -> Change:
        return self._own(self.project.move(self.id, ids, after, now_ms, anchor, cursor))

    def undo(self, now_ms: int) -> Change:
        return self._own(self.project.undo(now_ms))

    def redo(self, now_ms: int) -> Change:
        return self._own(self.project.redo(now_ms))

    def _own(self, outcome: Outcome) -> Change:
        """What of it happened in this part."""
        notices, selection = (), None
        for part, _, _, told in outcome.changes:
            if part == self.id:
                notices = told
        spot = outcome.selection
        if spot is not None and spot[0] == self.id:
            selection = spot[1], spot[2]
        return Change(notices, selection, outcome.label)
