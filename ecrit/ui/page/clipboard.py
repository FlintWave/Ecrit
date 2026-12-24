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
    """A paragraph break was selected too. Without one, these are the words of one paragraph, and
    can also be put among other words."""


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
    return Copied(paras, given["lines"]) if paras else None


def _para(para: object, kind: object, text: object) -> tuple[str | None, str, str]:
    if para is not None and not (isinstance(para, str) and _ID.fullmatch(para)):
        raise ValueError("not an ID")
    if not (isinstance(kind, str) and is_kind(kind) and isinstance(text, str)):
        raise ValueError("not a paragraph")
    return para, kind, clean(text)


def clean(text: str) -> str:
    """Takes out what means nothing in plain text: halves of letters, Qt's own marks for tables,
    byte order marks, and what stands in for a picture. The core sees to line endings and
    controls."""
    return text if text.isascii() else _JUNK.sub("", text)


def plain_text(source: QMimeData) -> str:
    if source.hasFormat("text/plain"):
        return source.text()
    return QTextDocumentFragment.fromHtml(source.html()).toPlainText()
