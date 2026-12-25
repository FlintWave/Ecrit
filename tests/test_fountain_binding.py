# SPDX-License-Identifier: GPL-3.0-or-later
"""Fountain files as Python sees them. What the reader and the writer do is tested in the core."""

import sys
import threading
from collections.abc import Iterator
from pathlib import Path

import pytest

from ecrit._core import (
    CoreRefusal,
    FountainSource,
    OpenedScript,
    Session,
    read_fountain,
    write_fountain,
)

SAMPLES = Path(__file__).parent / "scripts"
SCRIPT = (
    b"\xef\xbb\xbfTitle: Low Water\r\nAuthor:\r\n\tInes\r\n\tJo\r\n\r\n"
    b"INT. HUT - DAY\r\n\r\n\t\tJUN\r\n\tHi.\r\n  \r\n\tHo \xf0\x9f\x98\x80.\r\n"
)


def opened(data: bytes) -> tuple[Session, OpenedScript]:
    script = read_fountain(data)
    return Session(script.paragraphs, fields=script.fields), script


def test_a_file_is_read_and_comes_back() -> None:
    session, script = opened(SCRIPT)
    assert [(kind, text) for _, kind, text in script.paragraphs] == [
        ("scene_heading", "INT. HUT - DAY"),
        ("character", "JUN"),
        ("dialogue", "Hi.\u2028\u2028Ho 😀."),
    ]
    assert script.fields == (("Title", "Low Water"), ("Author", "Ines\nJo"))
    assert session.paragraphs() == list(script.paragraphs)
    assert session.fields() == script.fields

    written = write_fountain(session, script.source)
    assert written.file == SCRIPT
    assert written.stored_differently == ()
    assert write_fountain(session, written.source).file == SCRIPT


def test_an_edit_changes_its_own_bytes_and_undo_takes_them_back() -> None:
    session, script = opened(SCRIPT)
    name = script.paragraphs[1][0]
    here = (name, 3)
    session.replace(here, here, "E", "typing", 0, here, here)
    written = write_fountain(session, script.source)
    assert written.file == SCRIPT.replace(b"\t\tJUN", b"JUNE")
    session.undo(0)
    assert write_fountain(session, written.source).file == SCRIPT


def test_an_edited_title_page_is_written_and_undone() -> None:
    session, script = opened(SCRIPT)
    here = (script.paragraphs[0][0], 0)
    session.set_field("author", "Ines", 0, here, here)
    session.add_field("Contact", "a\u2028b", "Title", 0, here, here)
    written = write_fountain(session, script.source).file
    assert written == SCRIPT.replace(
        b"Author:\r\n\tInes\r\n\tJo\r\n", b"Contact:\r\n    a\r\n    b\r\nAuthor: Ines\r\n"
    )
    assert read_fountain(written).fields == session.fields()
    session.undo(0)
    session.undo(0)
    assert write_fountain(session, script.source).file == SCRIPT


def test_what_fountain_cannot_say_is_named() -> None:
    session = Session(
        [(None, "action", "One."), (None, "dialogue", "a\u2028b"), (None, "section_0", "Act")]
    )
    _, (speech, _, _), (section, _, _) = session.paragraphs()
    written = write_fountain(session, FountainSource())
    assert written.file == b"One.\n\na\nb\n\n# Act\n"
    assert written.stored_differently == (
        (speech, "dialogue", "action"),
        (section, "section_0", "section_1"),
    )


def test_what_is_hidden_stays_hidden() -> None:
    session = Session([(None, "note", "a ]] b"), (None, "cut_text", "a */ b")])
    written = write_fountain(session, FountainSource())
    assert written.stored_differently == ()
    again = read_fountain(written.file).paragraphs
    assert [para[1:] for para in again] == [para[1:] for para in session.paragraphs()]


@pytest.mark.parametrize(
    ("data", "reason", "words"),
    [
        (b"INT. A\n\nCaf\xe9.\n", "not_utf8", "line 3.*old Windows"),
        ("\ufeffINT. A".encode("utf-16-le"), "not_utf8", "line 1.*UTF-16"),
        ("INT. A".encode("utf-16-le"), "not_text", "UTF-16"),
        (b"\n" * (32 * 1024 * 1024 + 1), "too_large", "too large"),
    ],
)
def test_a_file_that_cannot_be_read_is_refused_in_plain_words(
    data: bytes, reason: str, words: str
) -> None:
    with pytest.raises(CoreRefusal, match=words) as caught:
        read_fountain(data)
    assert caught.value.reason == reason


def test_only_bytes_are_read() -> None:
    for wrong in ("INT. A", None, 5):
        with pytest.raises(TypeError):
            read_fountain(wrong)  # type: ignore[arg-type]


def test_every_sample_comes_back() -> None:
    files = sorted(SAMPLES.rglob("*.fountain"))
    assert len(files) > 50
    refused = []
    for file in files:
        data = file.read_bytes()
        try:
            session, script = opened(data)
        except CoreRefusal:
            refused.append(file.stem)
            continue
        assert write_fountain(session, script.source).file == data, file
    assert all("utf16" in name or "1252" in name for name in refused)


@pytest.fixture
def no_switching() -> Iterator[None]:
    """Python lets another thread run only when the running one lets go by itself."""
    before = sys.getswitchinterval()
    sys.setswitchinterval(1_000)
    yield
    sys.setswitchinterval(before)


@pytest.mark.usefixtures("no_switching")
@pytest.mark.parametrize("name", ["read", "write"])
def test_other_threads_run_meanwhile(name: str) -> None:
    data = b"INT. HUT\n\nThe lamp turns.\n\n" * 5_000
    session, script = opened(data)
    start = threading.Event()
    ran = threading.Event()
    other = threading.Thread(target=lambda: (start.wait(), ran.set()))
    other.start()
    start.set()
    if name == "read":
        read_fountain(data)
    else:
        write_fountain(session, script.source)
    did_run = ran.is_set()
    other.join()
    assert did_run


def test_sources_can_be_shared_by_threads() -> None:
    session, script = opened(SCRIPT * 50)
    files: list[bytes] = []

    def write() -> None:
        source = script.source
        for _ in range(20):
            written = write_fountain(session, source)
            source = written.source
            files.append(written.file)

    threads = [threading.Thread(target=write) for _ in range(4)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    assert len(files) == 80
    assert set(files) == {SCRIPT * 50}
