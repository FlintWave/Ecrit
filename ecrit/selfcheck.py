# SPDX-License-Identifier: GPL-3.0-or-later
"""Proves that a finished package contains the core that belongs to it, and the script font."""

from ecrit import __version__, fonts

CORE_MISSING = "The Écrit core is missing. Reinstall the app."


def core_version() -> str | None:
    try:
        from ecrit import _core
    except ImportError:
        return None
    return _core.core_version()


def check() -> list[str]:
    return _core_problems() + fonts.problems()


def _core_problems() -> list[str]:
    core = core_version()
    if core is None:
        return [CORE_MISSING]
    if core != __version__:
        versions = f"The app is version {__version__} but its core is version {core}."
        return [f"{versions} Reinstall the app."]
    return []
