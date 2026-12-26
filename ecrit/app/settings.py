# SPDX-License-Identifier: GPL-3.0-or-later
"""What the app remembers from one time to the next: one JSON file, replaced as a whole.

Entries that this version does not know stay in the file, because a newer version may have put them
there. An entry that makes no sense counts as if it were missing, and stays too, until the writer
changes that very setting.
"""

from __future__ import annotations

import json
import logging
import os
from pathlib import Path

from PySide6.QtCore import QIODevice, QSaveFile

log = logging.getLogger(__name__)

FILE = "settings.json"
SET_ASIDE = "settings-unreadable.json"
SIZES = (100, 125, 150, 175, 200)
"""The sizes of the text in percent, from the usual one to the largest."""
LARGE = 100_000
"""No window is that large, and Qt takes no such numbers."""


class Settings:
    """Without a file they last as long as the window."""

    def __init__(self, file: Path | None = None) -> None:
        self._file = file
        self._changed: dict[str, object] = {}
        self.set_aside: Path | None = None
        """Where the settings are now, if they could not be read."""
        self.is_unreadable = False
        """The settings could not be read, or could not even be looked at."""
        try:
            self._entries = self._read()
        except OSError as error:
            log.warning("The settings cannot be read: %s", error)
            self._entries, self.is_unreadable = {}, True

    @property
    def text_size(self) -> int:
        size = self._entries.get("text_size")
        if type(size) not in (int, float) or not SIZES[0] <= size <= SIZES[-1]:
            return SIZES[0]
        return round(size)

    @text_size.setter
    def text_size(self, percent: int) -> None:
        self._change("text_size", percent)

    @property
    def window_size(self) -> tuple[int, int] | None:
        match self._entries.get("window_size"):
            case [int(width), int(height)] if 0 < width < LARGE and 0 < height < LARGE:
                return width, height
        return None

    @window_size.setter
    def window_size(self, size: tuple[int, int]) -> None:
        self._change("window_size", list(size))

    @property
    def window_stood_at(self) -> str | None:
        """In the words of Qt."""
        place = self._entries.get("window_stood_at")
        return place if isinstance(place, str) else None

    @window_stood_at.setter
    def window_stood_at(self, place: str) -> None:
        self._change("window_stood_at", place)

    def save(self) -> None:
        """Writes what was changed. Another window may have written something else meanwhile, so the
        file is read again first. Whatever goes wrong is an `OSError`, and the file is as it was."""
        if self._file is None or not self._changed:
            return
        entries = self._read() | self._changed
        text = json.dumps(entries, indent=1).encode()
        # What is in there is nobody else's business on this computer.
        self._file.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        file = QSaveFile(str(self._file))
        is_open = file.open(QIODevice.OpenModeFlag.WriteOnly)
        if not (is_open and file.write(text) == len(text) and file.commit()):
            raise OSError(0, file.errorString())
        self._changed = {}

    def _change(self, name: str, value: object) -> None:
        if self._entries.get(name) != value:
            self._entries[name] = self._changed[name] = value

    def _read(self) -> dict[str, object]:
        """What is in the file. One that makes no sense is set aside, so that nothing in it is lost,
        and a new one can be written."""
        if self._file is None:
            return {}
        try:
            text = self._file.read_bytes()
        except (FileNotFoundError, NotADirectoryError):
            return {}  # Windows says the first also if a folder on the way is a file.
        try:
            entries = json.loads(text.decode("utf-8-sig"))
            if not isinstance(entries, dict):
                raise ValueError("no entries")
            return entries
        except (ValueError, RecursionError) as error:
            log.warning("The settings make no sense: %s", error)
        aside = self._file.with_name(SET_ASIDE)
        os.replace(self._file, aside)
        self.set_aside, self.is_unreadable = aside, True
        return {}
