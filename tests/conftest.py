# SPDX-License-Identifier: GPL-3.0-or-later
"""Settings that have to be in place before Qt or the page is loaded."""

import os
import sys
from pathlib import Path

# A test must never open a window on somebody's desktop.
os.environ["QT_QPA_PLATFORM"] = "offscreen"
# A change to the page that did not come from the core is an error here.
os.environ["ECRIT_STRICT"] = "1"
# Without a window, Qt on Windows does not ask the system for fonts. It only reads this folder, and
# the one it looks for by itself is not part of PySide. Without any font, no letter has a size.
if sys.platform == "win32":
    fonts = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Fonts"
    os.environ.setdefault("QT_QPA_FONTDIR", str(fonts))
