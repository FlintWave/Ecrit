# SPDX-License-Identifier: GPL-3.0-or-later
"""Settings that have to be in place before Qt or the page is loaded."""

import os

# A test must never open a window on somebody's desktop.
os.environ["QT_QPA_PLATFORM"] = "offscreen"
# A change to the page that did not come from the core is an error here.
os.environ["ECRIT_STRICT"] = "1"
