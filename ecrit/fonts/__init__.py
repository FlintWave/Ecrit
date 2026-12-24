# SPDX-License-Identifier: GPL-3.0-or-later
"""Courier Prime, the script font that comes with the app. See README.md beside this file.

Every letter of it is as wide as the next, so a line holds the same letters on every computer.
Nothing here needs Qt until a font is asked for, so that the self-check can run without it.
"""

from __future__ import annotations

import hashlib
import logging
from functools import cache
from pathlib import Path
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from PySide6.QtGui import QFont

log = logging.getLogger(__name__)

FOLDER = Path(__file__).resolve().parent
FAMILY = "Courier Prime"
FILES = {
    "CourierPrime-Regular.ttf": (
        "72f793376f8e2841656bf21d77a5de010f2929bd6956a22ee848ad0c7eb978af"
    ),
    "CourierPrime-Bold.ttf": ("ff1f38786c849d1c41fa8e447960abdb2bd75fdfb0cfcdeb524fad65a5af3638"),
    "CourierPrime-Italic.ttf": ("f1b9a5829789f7e56432a9f3bc7665ef4531dbba1c112639e48bef39621a006b"),
    "CourierPrime-BoldItalic.ttf": (
        "3355273f3ea6d6362658f9564f4e83d59e156cf1a182e3c1592b5c5943627dcc"
    ),
}
"""Each file with its SHA-256. Only the file that was shipped is known to be a usable one."""


def problems() -> list[str]:
    """What is wrong with the font files, in words for the person at the computer."""
    found = []
    for name, sha256 in FILES.items():
        try:
            content = (FOLDER / name).read_bytes()
        except OSError:
            found.append(f"The script font file {name} is missing. Reinstall the app.")
            continue
        if hashlib.sha256(content).hexdigest() != sha256:
            found.append(f"The script font file {name} is damaged. Reinstall the app.")
    return found


@cache
def _load() -> bool:
    """Gives Qt the files, once, for this run of the app only. Nothing is installed."""
    from PySide6.QtGui import QFontDatabase

    added = [QFontDatabase.addApplicationFont(str(FOLDER / name)) for name in FILES]
    return -1 not in added


def script_font() -> QFont:
    """The font that scripts are written in. It needs the application to be there already.

    Should the files be unusable, the system's fixed font stands in, so that the words can still be
    read. Letters that Courier Prime lacks come from the system's fonts in any case.
    """
    from PySide6.QtGui import QFont, QFontDatabase

    if _load():
        font = QFont(FAMILY)
    else:
        log.error("The script font could not be loaded. The system's fixed font stands in.")
        font = QFontDatabase.systemFont(QFontDatabase.SystemFont.FixedFont)
    font.setStyleHint(QFont.StyleHint.Monospace)
    # Hinting would round each letter to whole pixels, differently from one system to the next.
    font.setHintingPreference(QFont.HintingPreference.PreferNoHinting)
    return font
