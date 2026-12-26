# SPDX-License-Identifier: GPL-3.0-or-later
"""What the page puts on the clipboard, and what it takes from there.

Other programs get plain text. Écrit also gets the paragraphs with their kinds and IDs, so that a
scene that is cut and pasted stays the same scene. Any program can put anything there, so nothing in
it is trusted.
"""

from __future__ import annotations

import json
import re
from collections.abc import Sequence
from typing import NamedTuple

from PySide6.QtCore import QMimeData
from PySide6.QtGui import QTextDocumentFragment

from ecrit._core import Project
from ecrit.ui.page.look import is_kind

FORMAT = "application/x-ecrit-paragraphs"
VERSION = 1
MOST_BYTES = 32 * 1024 * 1024
"""Several times the longest script. More than this is not read."""

_JUNK = re.compile("[\ud800-\udfff\ufdd0\ufdd1\ufeff\ufffc]")
_ID = re.compile("[0-9a-f]{32}")


class Copied(NamedTuple):
    paras: Sequence[tuple[str | None, str, str]]
    """An ID, a kind and a text each. Only a paragraph that was selected whole has an ID."""
    lines: bool
    """A paragraph break was selected too. Without one, these are words of a single paragraph, and
    can also be put among other words."""

    @property
    def is_whole(self) -> bool:
        """The first paragraph was selected whole."""
        return self.paras[0][0] is not None

    @property
    def words(self) -> str:
        return self.paras[0][2]

    def has_words(self) -> bool:
        """Whether the core would find anything to keep in the texts."""
        texts = (text for _, _, text in self.paras)
        if any(letter.isprintable() for text in texts for letter in text):
            return True
        # Only the core knows which of the letters that nobody can see it drops.
        project = Project(self.paras)
        return any(text for _, _, text in project.snapshot(project.draft).paragraphs())


def pack(copied: Copied) -> bytes:
    paras = [{"id": para, "kind": kind, "text": text} for para, kind, text in copied.paras]
    data = {"version": VERSION, "lines": copied.lines, "paragraphs": paras}
    return json.dumps(data, ensure_ascii=False).encode()


def unpack(source: QMimeData) -> Copied | None:
    """The paragraphs in there, or `None` if there are none or anything about them is wrong."""
    if not source.hasFormat(FORMAT):
        return None
    data = source.data(FORMAT)
    if data.size() > MOST_BYTES:
        return None
    try:
        given = json.loads(data.data())
        if given["version"] != VERSION or not isinstance(given["lines"], bool):
            return None
        paras = [_para(para["id"], para["kind"], para["text"]) for para in given["paragraphs"]]
    except (ValueError, KeyError, TypeError, RecursionError):
        return None
    if not paras or (len(paras) > 1 and not given["lines"]):
        return None
    return Copied(paras, given["lines"])


def _para(para: object, kind: object, text: object) -> tuple[str | None, str, str]:
    if para is not None and not (isinstance(para, str) and _ID.fullmatch(para)):
        raise ValueError("not an ID")
    if not (isinstance(kind, str) and is_kind(kind) and isinstance(text, str)):
        raise ValueError("not a paragraph")
    # As in the core, any line feed here is a line break inside the paragraph.
    return para, kind, clean(text).replace("\r\n", "\r").replace("\n", "\u2028")


def clean(text: str) -> str:
    """Takes out what means nothing in plain text: halves of letters, Qt's own marks for tables,
    byte order marks, and what stands in for a picture. The core sees to line endings and
    controls."""
    return text if text.isascii() else _JUNK.sub("", text)


def plain_text(source: QMimeData) -> str:
    if source.hasFormat("text/plain"):
        return source.text()
    return QTextDocumentFragment.fromHtml(source.html()).toPlainText()
