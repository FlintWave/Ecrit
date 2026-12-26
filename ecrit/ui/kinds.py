# SPDX-License-Identifier: GPL-3.0-or-later
"""The kinds of paragraphs, and what a writer calls them."""

import re

KINDS = (
    *("scene_heading", "action", "character", "dialogue", "parenthetical", "transition"),
    *("lyric", "centered", "section_1", "section_2", "section_3", "synopsis", "note"),
    *("page_break", "cut_text", "comic_page", "comic_panel"),
)
"""The kinds to choose from. Sections can be deeper, but nobody needs that in a list."""

CAPITALS = {"scene_heading", "character", "transition", "comic_page"}
"""These are shown in capitals, however they were typed."""

_SECTION = re.compile("section_(0|[1-9][0-9]{0,2})")


def is_kind(kind: str) -> bool:
    """Whether there is such a kind. A section can be up to 255 deep."""
    section = _SECTION.fullmatch(kind)
    return int(section[1]) <= 255 if section else kind in KINDS


def name_of(kind: str) -> str:
    """What a kind is called, on screen and by a screen reader."""
    return kind.replace("_", " ").title()
