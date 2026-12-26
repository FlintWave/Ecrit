# SPDX-License-Identifier: GPL-3.0-or-later
"""Which history belongs to a script file, and what happens to it when the script is opened."""

import hashlib
import json
import os
import shutil
import sys
from pathlib import Path

import pytest
from PySide6.QtCore import QLockFile

from ecrit._core import History
from ecrit.app import histories, sentences
from ecrit.app.opening import Opened, open_script

A, B = (hashlib.sha256(text).hexdigest() for text in (b"a", b"b"))


class Desk:
    def __init__(self, folder: Path) -> None:
        self.root = folder / "data" / "histories"
        self.script = folder / "salt.fountain"
        self.script.write_bytes(b"INT. HUT\n\nRain.\n")

    def opens(self, script: Path | None = None) -> Opened:
        return open_script(script or self.script, self.root, lambda: None)

    def opens_and_types(self, script: Path | None = None) -> None:
        opened = self.opens(script)
        type_in(opened)
        opened.history.close()

    def notes(self) -> list[dict]:
        return [json.loads(note.read_bytes()) for note in self.root.glob("*/" + histories.NOTE)]


def type_in(opened: Opened) -> None:
    project = opened.project
    first, _, _ = project.snapshot(project.draft).paragraphs()[0]
    start = first, 0
    project.replace(project.draft, start, start, "x", "typing", 0, start, start)


def texts(opened: Opened) -> list[str]:
    project = opened.project
    return [text for _, _, text in project.snapshot(project.draft).paragraphs()]


@pytest.fixture
def desk(tmp_path: Path) -> Desk:
    return Desk(tmp_path)


def test_a_script_of_any_size_is_opened(desk: Desk) -> None:
    """There was a limit of 32 MB. This has a little more, in long paragraphs to be quick."""
    paragraph = "The lamp turns, étoile. " * 400
    count = (33 << 20) // len(paragraph.encode()) + 1
    desk.script.write_text("\n\n".join([paragraph.strip()] * count), encoding="utf-8")
    assert desk.script.stat().st_size > 32 << 20

    desk.opens_and_types()
    again = desk.opens()

    assert not again.is_from_file
    assert texts(again) == ["x" + paragraph.strip()] + [paragraph.strip()] * (count - 1)
    again.history.close()


# Finding it.


def test_a_script_is_found_by_where_it_is(tmp_path: Path) -> None:
    root, script = tmp_path / "histories", tmp_path / "a.fountain"
    assert histories.find(root, script, A) == histories.Match(None)
    assert not root.exists()  # Looking makes nothing.
    place = histories.begin(root, script, A)
    assert place.history.parent == place.folder and place.folder.parent == root
    other = histories.begin(root, tmp_path / "b.fountain", A)
    assert other.folder != place.folder
    for sha256 in (A, B, None):
        assert histories.find(root, script, sha256) == histories.Match(place)


def test_two_programs_that_begin_at_the_same_time_share_one(tmp_path: Path) -> None:
    root, script = tmp_path / "histories", tmp_path / "a.fountain"
    place = histories.begin(root, script, A)
    assert histories.begin(root, script, A) == place
    assert len(list(root.glob("*/"))) == 1

    lock = QLockFile(str(root / histories.LOCK))
    assert lock.tryLock(0)
    with pytest.MonkeyPatch.context() as patch:
        patch.setattr(histories, "LOCK_MS", 1)
        with pytest.raises(OSError, match="cannot lock"):
            histories.begin(root, tmp_path / "b.fountain", A)
    lock.unlock()
    histories.begin(root, tmp_path / "b.fountain", A)


def test_the_same_file_under_another_name_is_the_same(desk: Desk) -> None:
    desk.opens_and_types()
    if sys.platform == "win32":
        return  # Links need a right there that nobody has by default.
    link = desk.script.with_name("link.fountain")
    link.symlink_to(desk.script)
    opened = desk.opens(link)
    assert texts(opened) == ["xINT. HUT", "Rain."]
    assert opened.news is None
    opened.history.close()
    folder = desk.script.with_name("folder")
    folder.mkdir()
    os.link(desk.script, folder / "SALT.fountain")
    opened = desk.opens(folder / "SALT.fountain")
    assert (texts(opened), opened.news) == (["xINT. HUT", "Rain."], None)
    opened.history.close()
    [note] = desk.notes()
    assert note["script"] == os.path.realpath(folder / "SALT.fountain")


def test_one_of_several_scripts_that_are_gone_is_not_guessed(tmp_path: Path) -> None:
    root = tmp_path / "histories"
    first = histories.begin(root, tmp_path / "1", A)
    second = histories.begin(root, tmp_path / "2", A)
    match = histories.find(root, tmp_path / "3", A)
    assert (match.place, match.moved_from) == (None, None)
    assert sorted(match.alike) == [first.script, second.script]
    first.script.touch()  # Now only one is gone.
    assert histories.find(root, tmp_path / "3", A) == histories.Match(second, second.script)
    assert histories.find(root, tmp_path / "3", B) == histories.Match(None)


def test_an_empty_script_is_never_taken_for_one_that_was_moved(tmp_path: Path) -> None:
    root = tmp_path / "histories"
    assert hashlib.sha256(b"").hexdigest() == histories.NOTHING
    for name in ("1", "2"):
        histories.begin(root, tmp_path / name, histories.NOTHING)
        assert histories.find(root, tmp_path / "3", histories.NOTHING) == histories.Match(None)


@pytest.mark.parametrize(
    "note",
    [
        b"",
        b"[]",
        b'{"format": 2}',
        b'{"format": 1, "script": "/x"}',
        b'{"format": 1, "script": "/x", "sha256": "%s", "history": "../.."}' % A.encode(),
        b'{"format": 1, "script": "/x", "sha256": "no", "history": "history"}',
        b'{"format": 1, "script": "", "sha256": "%s", "history": "history"}' % A.encode(),
        b'{"format": 1, "script": 1, "sha256": "%s", "history": "history"}' % A.encode(),
    ],
)
def test_a_note_that_cannot_be_read_is_told_and_left_alone(desk: Desk, note: bytes) -> None:
    desk.opens_and_types()
    [file] = desk.root.glob("*/" + histories.NOTE)
    file.write_bytes(note)
    (desk.root / "ended while it was made").mkdir()  # Nothing is in there, so nothing is said.
    opened = desk.opens()
    assert texts(opened) == ["INT. HUT", "Rain."]
    assert opened.history is not None
    assert str(file.parent) in opened.news and "ended" not in opened.news
    opened.history.close()
    assert file.read_bytes() == note
    assert (file.parent / "history").is_dir()


# Opening it.


def test_opening_only_reads_the_script(desk: Desk) -> None:
    before = desk.script.read_bytes(), desk.script.stat()
    desk.opens_and_types()
    after = desk.script.read_bytes(), desk.script.stat()
    assert before[0] == after[0]
    assert (before[1].st_mtime_ns, before[1].st_ino) == (after[1].st_mtime_ns, after[1].st_ino)


def test_the_history_knows_the_file_from_the_start(desk: Desk) -> None:
    opened = desk.opens()
    known = opened.history.last_file()
    data = desk.script.read_bytes()
    assert known.sha256 == hashlib.sha256(data).digest()
    assert (known.size, known.part, known.state) == (len(data), opened.project.draft, "read")
    opened.history.close()


def test_a_file_changed_elsewhere_after_changes_here_is_not_opened(desk: Desk) -> None:
    desk.opens_and_types()
    before = {file: file.read_bytes() for file in desk.root.glob("*/" + histories.NOTE)}
    desk.script.write_bytes(b"Snow.\n")
    opened = desk.opens()
    why = sentences.changed_elsewhere(desk.script)
    assert opened == Opened(None, None, why)
    assert {file: file.read_bytes() for file in before} == before
    assert desk.opens() == opened  # Its history is free again, and the answer is the same.


def test_a_file_changed_elsewhere_without_changes_here_begins_anew(desk: Desk) -> None:
    desk.opens().history.close()
    [folder] = desk.root.glob("*/")
    desk.script.write_bytes(b"Snow.\n")
    for _ in range(2):
        opened = desk.opens()
        assert (texts(opened), opened.why_not, opened.news) == (["Snow."], None, None)
        opened.history.close()
    desk.opens_and_types()
    opened = desk.opens()
    assert texts(opened) == ["xSnow."]
    opened.history.close()
    assert len(list(folder.glob("history*"))) == 2  # The old one is still there.


def test_changes_that_were_undone_are_changes_too(desk: Desk) -> None:
    opened = desk.opens()
    type_in(opened)
    opened.project.undo(0)
    opened.history.close()
    desk.script.write_bytes(b"Snow.\n")
    assert "still has your own changes" in desk.opens().why_not


def test_a_script_that_was_moved_keeps_its_changes(desk: Desk) -> None:
    desk.opens_and_types()
    before, moved = Path(os.path.realpath(desk.script)), desk.script.with_name("moved.fountain")
    desk.script.rename(moved)
    opened = desk.opens(moved)
    assert texts(opened) == ["xINT. HUT", "Rain."]
    assert opened.news == sentences.moved(before)
    opened.history.close()
    [note] = desk.notes()
    assert note["script"] == os.path.realpath(moved)
    opened = desk.opens(moved)
    assert (texts(opened), opened.news) == (["xINT. HUT", "Rain."], None)
    opened.history.close()


def test_a_copy_has_a_history_of_its_own(desk: Desk) -> None:
    desk.opens_and_types()
    copy = desk.script.with_name("copy.fountain")
    shutil.copyfile(desk.script, copy)
    opened = desk.opens(copy)
    assert (texts(opened), opened.news) == (["INT. HUT", "Rain."], None)
    opened.history.close()
    opened = desk.opens()
    assert texts(opened) == ["xINT. HUT", "Rain."]
    opened.history.close()


def test_a_note_that_cannot_be_written_does_not_stop_a_moved_script(
    desk: Desk, monkeypatch: pytest.MonkeyPatch
) -> None:
    desk.opens_and_types()
    moved = desk.script.with_name("moved.fountain")
    desk.script.rename(moved)

    def fails(_: histories.Place) -> None:
        raise OSError(28, "No space left on device")

    monkeypatch.setattr(histories, "write_down", fails)
    opened = desk.opens(moved)
    assert texts(opened) == ["xINT. HUT", "Rain."] and opened.history is not None
    opened.history.close()


def test_an_end_right_after_the_note_was_written_loses_nothing(desk: Desk) -> None:
    """The folder is there, and the history in it is not."""
    script = Path(os.path.realpath(desk.script))
    histories.begin(desk.root, script, A)
    opened = desk.opens()
    assert (texts(opened), opened.why_not) == (["INT. HUT", "Rain."], None)
    assert sentences.found(opened.history.found(), is_from_file=opened.is_from_file) is None
    opened.history.close()
    [note] = desk.notes()
    assert note["sha256"] == hashlib.sha256(desk.script.read_bytes()).hexdigest()


@pytest.mark.parametrize("damage", ["in use", "no folder", "no history"])
def test_a_script_opens_although_its_history_does_not(desk: Desk, damage: str) -> None:
    desk.opens_and_types()
    [folder] = desk.root.glob("*/history")
    other = None
    if damage == "in use":
        other = History(folder)
    elif damage == "no folder":
        shutil.rmtree(desk.root)
        desk.root.write_text("no folder", encoding="utf-8")
    else:
        shutil.rmtree(folder)
        folder.write_text("no folder", encoding="utf-8")
    opened = desk.opens()
    assert texts(opened) == ["INT. HUT", "Rain."]
    assert opened.history is None and opened.why_not.endswith("is being kept.")
    if other is not None:
        assert "already open" in opened.why_not
        other.close()


def test_a_history_of_which_nothing_can_be_read_is_told(desk: Desk) -> None:
    desk.opens_and_types()
    [folder] = desk.root.glob("*/history")
    for file in folder.iterdir():
        file.write_bytes(b"This is no history. " * 1_000)
    opened = desk.opens()
    assert (texts(opened), opened.is_from_file) == (["INT. HUT", "Rain."], True)
    found = opened.history.found()
    assert "cannot be read" in sentences.found(found, is_from_file=opened.is_from_file)
    opened.history.close()
    assert list(folder.glob("set-aside-*"))


def test_why_a_script_cannot_be_read(desk: Desk, tmp_path: Path) -> None:
    why = desk.opens(tmp_path / "none.fountain").why_not
    assert why == "none.fountain cannot be opened, because there is no such file."
    assert "it is a folder" in desk.opens(tmp_path).why_not
    desk.script.write_bytes("Zoë".encode("latin-1"))
    assert desk.opens().why_not.startswith("salt.fountain cannot be opened. ")
    assert not desk.root.exists()
    if sys.platform != "win32" and os.geteuid() != 0:
        desk.script.chmod(0)
        assert "you are not allowed to read it" in desk.opens().why_not


def test_what_is_kept_is_for_nobody_else(desk: Desk) -> None:
    if sys.platform == "win32":
        return  # The folder of the account has its own rights there.
    desk.opens_and_types()
    assert desk.root.stat().st_mode & 0o777 == 0o700
