# SPDX-License-Identifier: GPL-3.0-or-later
"""Methods that Qt calls, such as `keyPressEvent`, must not end with a mistake.

Qt is written in C++ and knows nothing of Python's mistakes. PySide keeps one until Python is asked
for something again, and raises it there, in the middle of something that has nothing to do with it.
That can go on through several handlers, and has ended in a crash of the whole program. So a mistake
is caught where it happened, and handed to `sys.excepthook` like any other that nobody has caught.
"""

from __future__ import annotations

import functools
import sys
from collections.abc import Callable
from types import FunctionType

from PySide6.QtCore import QMimeData, QSize, Qt

ANSWERS: dict[str, Callable[[], object]] = {
    "canInsertFromMimeData": bool,
    "createMimeDataFromSelection": QMimeData,
    "data": lambda: None,
    "event": bool,
    "eventFilter": bool,
    "flags": lambda: Qt.ItemFlag.NoItemFlags,
    "mimeTypes": list,
    "minimumSizeHint": QSize,
    "rowCount": int,
    "sizeHint": QSize,
    "supportedDropActions": lambda: Qt.DropAction.IgnoreAction,
}
"""What Qt gets after a mistake, from the methods that have to answer something."""
SILENT = {"insertFromMimeData", "paint", "startDrag"}
"""Those that Qt calls and that answer nothing, besides all with a name such as `keyPressEvent`."""


def guarded[T: type](cls: T) -> T:
    """For every class with methods that Qt calls."""
    for name, method in tuple(vars(cls).items()):
        is_called = name in ANSWERS or name in SILENT or name.endswith("Event")
        if isinstance(method, FunctionType) and is_called:
            setattr(cls, name, _guarded(method, ANSWERS.get(name, lambda: None)))
    return cls


def _guarded(method: FunctionType, answer: Callable[[], object]) -> Callable[..., object]:
    @functools.wraps(method)
    def call(*given: object) -> object:
        try:
            return method(*given)
        except (KeyboardInterrupt, SystemExit):
            raise
        except BaseException:  # A panic of the core is no `Exception`.
            sys.excepthook(*sys.exc_info())
            return answer()

    return call
