# SPDX-License-Identifier: GPL-3.0-or-later
"""How many words the script has, below the page."""

from __future__ import annotations

from collections.abc import Sequence
from typing import TYPE_CHECKING

from PySide6.QtCore import QTimer

from ecrit._core import count_words
from ecrit.ui.messages import Words

if TYPE_CHECKING:
    from ecrit._core import Snapshot
    from ecrit.app.jobs import Jobs
    from ecrit.app.live import Batch, LivePart

NAME = "The word count"
"""What the log and the messages call it."""
COUNTING = "Counting words…"
NOT_COUNTED = "The words could not be counted."
OLD_MS = 500
"""So long the number of a moment ago may stand while a new one is on its way. It comes so fast that
nobody sees the difference, and words that come and go with every key would only disturb."""


class WordCount(Words):
    """A listener of the live project. The counting itself is a job."""

    def __init__(self) -> None:
        super().__init__()
        self.setWordWrap(False)
        self._part: LivePart | None = None
        self._jobs: Jobs | None = None
        self._old = QTimer(self)
        self._old.setSingleShot(True)
        self._old.setInterval(OLD_MS)
        self._old.timeout.connect(lambda: self.setText(COUNTING))

    def set_part(self, part: LivePart, jobs: Jobs) -> None:
        self._part, self._jobs = part, jobs
        part.listen(NAME, self)

    # What the live project tells

    def begin(self, snapshot: Snapshot) -> None:
        self.setText(COUNTING)
        self._jobs.ask(NAME, snapshot, count_words, self)

    def follow(self, _: Sequence[Batch]) -> None:
        if not self._old.isActive():
            self._old.start()
        self._jobs.ask(NAME, self._part.snapshot(), count_words, self)

    # What comes of the job

    def arrived(self, count: int) -> None:
        self._old.stop()
        self.setText("1 word" if count == 1 else f"{count:,} words")

    def failed(self) -> None:
        self._old.stop()
        self.setText(NOT_COUNTED)
