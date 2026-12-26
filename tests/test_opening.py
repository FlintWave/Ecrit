# SPDX-License-Identifier: GPL-3.0-or-later
"""Which history belongs to a script file, and what happens to it when the script is opened."""

import hashlib
import json
import os
import shutil
import sys
import threading
import time
from collections.abc import Callable
from pathlib import Path
from types import ModuleType

import pytest
from PySide6.QtCore import QLockFile

from ecrit._core import History, edits_on_disk
from ecrit.app import histories, opening, sentences
from ecrit.app.opening import Opened, open_script, words_in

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

    def writes(self, name: str, text: str) -> Path:
        script = self.script.parent / name
        script.write_bytes(text.encode())  # The same on every system, also the ends of the lines.
        return script

    def hears(self, script: Path) -> str:
        """All that is said when this script is opened and closed again."""
        opened = self.opens(script)
        if opened.history is not None:
            opened.history.close()
        return "\n".join(filter(None, (opened.why_not, opened.news)))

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


def test_another_window_gets_its_history_although_a_drive_hangs(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The first one holds the lock while it waits for the drive, but not as long as the other one
    waits for the lock."""
    assert histories.PATIENCE * 1_000 < histories.LOCK_MS / 2
    root = tmp_path / "histories"
    histories.begin(root, tmp_path / "drive" / "a.fountain", B)
    asked, goes_on, was_free = threading.Event(), threading.Event(), []

    def hangs(*_: object) -> bool:
        lock = QLockFile(str(root / histories.LOCK))
        was_free.append(lock.tryLock(0))
        lock.unlock()
        asked.set()
        return goes_on.wait(20)

    monkeypatch.setattr(histories, "_is_same", hangs)
    script, places = tmp_path / "a.fountain", []
    first = threading.Thread(target=lambda: places.append(histories.begin(root, script, A)))
    first.start()
    assert asked.wait(20) and was_free == [False]
    second = histories.begin(root, tmp_path / "b.fountain", A)
    first.join(20)
    goes_on.set()
    assert [own.script for own in (*places, second)] == [script, tmp_path / "b.fountain"]


@pytest.mark.skipif(sys.platform == "win32", reason="Links need a right there.")
def test_a_link_to_a_script_is_the_same_script(desk: Desk) -> None:
    desk.opens_and_types()
    link = desk.script.with_name("link.fountain")
    link.symlink_to(desk.script)
    opened = desk.opens(link)
    assert texts(opened) == ["xINT. HUT", "Rain."]
    assert opened.news is None
    opened.history.close()


def test_the_same_file_under_another_name_is_the_same(desk: Desk) -> None:
    desk.opens_and_types()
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
    assert histories.find(root, tmp_path / "3", A) == histories.Match(None)
    first.script.touch()  # Now only one is gone.
    assert histories.find(root, tmp_path / "3", A) == histories.Match(second, second.script)
    assert histories.find(root, tmp_path / "3", B) == histories.Match(None)


def test_a_script_that_does_not_exist_has_no_other_name(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """So no drive is asked for it, and nobody has to wait."""
    root, asked = tmp_path / "histories", []
    place = histories.begin(root, tmp_path / "1", A)
    monkeypatch.setattr(histories, "_is_same", lambda *both: asked.append(both))
    assert histories.find(root, tmp_path / "2", None) == histories.Match(None)
    assert histories.find(root, tmp_path / "1", None) == histories.Match(place)
    assert not asked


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
        b'{"format": 1, "script": "/x", "sha256": "%s", "history": "history", "told": [1]}'
        % A.encode(),
        b'{"format": 1, "script": "/x", "sha256": "%s", "history": "history", "names": 1}'
        % A.encode(),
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
    [place] = opened.kept
    assert opened == Opened(None, None, why, kept=(place,))
    assert words_in(place) == ("xINT. HUT\nRain.", False)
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
    assert texts(opened) == ["INT. HUT", "Rain."]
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


def test_a_mistake_with_a_history_does_not_stop_the_script(
    desk: Desk, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A panic in the core is no `Exception`."""

    class Panic(BaseException):
        pass

    def breaks(*_: object) -> None:
        raise Panic("for a test")

    monkeypatch.setattr(opening, "History", breaks)
    opened = desk.opens()
    assert (texts(opened), opened.history) == (["INT. HUT", "Rain."], None)
    assert opened.why_not.startswith("Écrit made a mistake with what it has kept")
    assert opened.why_not.endswith("Nothing you type here is being kept.")


# Changes that are kept elsewhere. Nobody guesses that they belong to a script, but the writer
# hears of them.


def renamed_and_changed(desk: Desk) -> Path:
    """The script is gone, and this one has other words."""
    desk.script.rename(desk.script.with_name("second draft.fountain"))
    return desk.writes("second draft.fountain", "INT. HUT\n\nMore rain.\n")


def renamed_and_replaced(desk: Desk) -> Path:
    """This one has the words that the script had when it was last read. Now that has others."""
    desk.script.rename(old := desk.script.with_name("first draft.fountain"))
    desk.script.write_text("INT. CASTLE\n\nSnow.\n")
    return old


def copied(desk: Desk) -> Path:
    """Both have the same words."""
    return Path(shutil.copyfile(desk.script, desk.script.with_name("backup.fountain")))


CASES = [renamed_and_changed, renamed_and_replaced, copied]


@pytest.mark.parametrize("happens", CASES)
def test_changes_that_may_belong_to_a_script_are_named(
    desk: Desk, happens: Callable[[Desk], Path]
) -> None:
    desk.opens_and_types()
    opened = desk.opens(happens(desk))
    opened.history.close()
    assert texts(opened)[0] == "INT. HUT"
    [place] = opened.kept
    assert opened.news == sentences.kept_elsewhere([place.script])
    assert opened.news.split("\n")[1:] == [os.path.realpath(desk.script)]
    assert words_in(place) == ("xINT. HUT\nRain.", False)


@pytest.mark.parametrize("happens", CASES)
def test_nothing_is_told_without_changes(desk: Desk, happens: Callable[[Desk], Path]) -> None:
    desk.opens().history.close()
    assert desk.hears(happens(desk)) == ""
    assert not any(note["is_new"] for note in desk.notes())  # So nobody has to look again.


def test_a_script_on_a_drive_that_was_away_for_a_while(desk: Desk) -> None:
    """Its history went to a copy, because the script itself seemed to be gone."""
    desk.opens_and_types()
    copy = copied(desk)
    desk.script.rename(away := desk.script.with_name("away"))
    opened = desk.opens(copy)
    opened.history.close()
    assert texts(opened)[0] == "xINT. HUT"
    assert opened.news == sentences.moved(Path(os.path.realpath(desk.script)))
    away.rename(desk.script)
    assert desk.hears(desk.script) == sentences.kept_elsewhere([Path(os.path.realpath(copy))])


@pytest.mark.skipif(sys.platform == "win32", reason="Links need a right there.")
def test_a_name_that_leads_to_another_script_now(desk: Desk) -> None:
    """The writer knows nothing of links, and opens the same name as before."""
    drafts = [desk.writes(name, "INT. HUT\n") for name in ("1.fountain", "2.fountain")]
    drafts[1].write_text("INT. CASTLE\n")
    link = desk.script.with_name("current.fountain")
    link.symlink_to(drafts[0])
    desk.opens_and_types(link)
    desk.opens(drafts[1]).history.close()  # It has a history before the link leads to it.
    link.unlink()
    link.symlink_to(drafts[1])
    told = sentences.kept_elsewhere([Path(os.path.realpath(drafts[0]))])
    assert desk.hears(link) == told
    assert desk.hears(drafts[1]) == ""  # Under its own name nothing is missing.


def test_it_is_told_until_the_writer_knows_and_then_only_what_is_new(desk: Desk) -> None:
    desk.opens_and_types()
    copy = copied(desk)
    first = Path(os.path.realpath(desk.script))
    for _ in range(2):
        opened = desk.opens(copy)
        opened.history.close()
        assert opened.news == sentences.kept_elsewhere([first])
    histories.know(opened.place, opened.kept)
    assert desk.hears(copy) == ""

    # It begins anew, as after a change in another program, and one more script is gone.
    more = desk.writes("more.fountain", "INT. PIER\n")
    desk.opens_and_types(more)
    more.unlink()
    copy.write_text("INT. HUT\n\nMore rain.\n")
    assert desk.hears(copy) == sentences.kept_elsewhere([Path(os.path.realpath(more))])


def test_every_script_that_is_gone_is_named_however_many_there_are(desk: Desk) -> None:
    names = [f"{number:03}.fountain" for number in range(100)]
    for name in names:
        script = desk.writes(name, f"INT. {name}\n")
        opened = desk.opens(script)
        if name != "007.fountain":
            type_in(opened)
        opened.history.close()
        script.unlink()
    [said, *listed] = desk.hears(desk.script).split("\n")
    assert [Path(own).name for own in listed] == [own for own in names if own != "007.fountain"]
    assert "Copy Kept Changes" in said and len(said) < 350


def test_nobody_waits_for_a_drive_that_hangs(desk: Desk, monkeypatch: pytest.MonkeyPatch) -> None:
    """Whether a script on it is gone cannot be said, but it had the same words."""
    same, other = desk.writes("a", desk.script.read_text()), desk.writes("b", "INT. PIER\n")
    for script in (same, other):
        desk.opens_and_types(script)
    goes_on, asked = threading.Event(), []

    def hangs(script: Path) -> bool:
        asked.append(script.name)
        return goes_on.wait(60)

    monkeypatch.setattr(histories, "_is_gone", hangs)
    monkeypatch.setattr(histories, "PATIENCE", 0.05)
    started = time.monotonic()
    said = desk.hears(desk.script)
    taken = time.monotonic() - started
    goes_on.set()
    assert said == sentences.kept_elsewhere([Path(os.path.realpath(same))])
    assert asked and taken < 30
    # It is asked again the next time.
    monkeypatch.undo()
    same.unlink()
    other.unlink()
    both = [Path(os.path.realpath(script)) for script in (same, other)]
    assert desk.hears(desk.script) == sentences.kept_elsewhere(both)


def test_drives_that_hang_take_no_longer_than_one_and_hide_no_other(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    goes_on = threading.Event()

    def hangs(there: Path, _: Path) -> bool:
        return there.parent.name.startswith("drive") and goes_on.wait(60)

    monkeypatch.setattr(histories, "_is_same", hangs)
    monkeypatch.setattr(histories, "PATIENCE", 0.25)
    folders = [*(f"drive {number}" for number in range(60)), "here"]
    places = [histories.Place(tmp_path / own, tmp_path / own / "a.fountain", A) for own in folders]
    started = time.monotonic()
    answers = histories.Drives(tmp_path / "a.fountain").answers(places)
    taken = time.monotonic() - started
    goes_on.set()
    assert answers == [None] * 60 + [histories.Answer(is_gone=True, is_same=False)]
    assert taken < 10  # One after the other they would take 15 seconds.


def test_all_drives_are_asked_at_the_same_time(desk: Desk, monkeypatch: pytest.MonkeyPatch) -> None:
    """Otherwise the opening would wait for one that may be the script, and then for the rest."""
    for name, text in (("1", desk.script.read_text()), ("2", "INT. PIER\n")):
        (desk.script.parent / name).mkdir()
        desk.opens_and_types(desk.writes(f"{name}/other.fountain", text))
    goes_on, asked = threading.Event(), []

    def hangs(*_: object) -> bool:
        asked.append(time.monotonic())
        return goes_on.wait(60)

    monkeypatch.setattr(histories, "_is_same", hangs)
    monkeypatch.setattr(histories, "PATIENCE", 1.5)
    desk.opens().history.close()
    goes_on.set()
    assert len(asked) == 2 and max(asked) - min(asked) < 1


@pytest.mark.parametrize("is_gone_too", [True, False])
def test_nobody_guesses_which_was_moved_while_a_drive_hangs(
    desk: Desk, monkeypatch: pytest.MonkeyPatch, is_gone_too: bool
) -> None:
    """One script with the same words is gone, and it cannot be said whether another one is."""
    (desk.script.parent / "drive").mkdir()
    text = desk.script.read_text()
    gone, there = desk.writes("a.fountain", text), desk.writes("drive/b.fountain", text)
    for script in (gone, there):
        desk.opens_and_types(script)
    gone.unlink()
    goes_on, is_gone = threading.Event(), histories._is_gone

    def hangs(script: Path) -> bool:
        return goes_on.wait(60) if script.parent.name == "drive" else is_gone(script)

    monkeypatch.setattr(histories, "_is_gone", hangs)
    monkeypatch.setattr(histories, "PATIENCE", 0.5)
    opened = desk.opens()
    opened.history.close()
    goes_on.set()
    both = sentences.kept_elsewhere([Path(os.path.realpath(own)) for own in (gone, there)])
    assert (texts(opened), opened.news) == (["INT. HUT", "Rain."], both)
    # Later the drive answers, and it was right not to guess.
    monkeypatch.undo()
    if is_gone_too:
        there.unlink()
    assert desk.hears(desk.script) == both


def test_a_script_with_the_same_name_is_on_a_drive_that_hangs(
    desk: Desk, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Nobody can say whether it is the same file. Later the drive answers, and it is."""
    there = desk.script.parent / "drive" / desk.script.name
    there.parent.mkdir()
    os.link(desk.script, there)
    desk.opens_and_types(there)
    desk.script.write_bytes(b"INT. HUT\n\nMore rain.\n")
    goes_on, was_free = threading.Event(), []

    def hangs(*_: object) -> bool:
        lock = QLockFile(str(desk.root / histories.LOCK))
        was_free.append(lock.tryLock(0))
        lock.unlock()
        return goes_on.wait(20)

    monkeypatch.setattr(histories, "_is_same", hangs)
    monkeypatch.setattr(histories, "PATIENCE", 0.05)
    started = time.monotonic()
    opened = desk.opens()
    taken = time.monotonic() - started
    opened.history.close()
    goes_on.set()
    assert (texts(opened), opened.why_not, opened.news) == (["INT. HUT", "More rain."], None, None)
    # It was asked once, and no other window had to wait for the lock meanwhile.
    assert was_free == [True] and taken < 15
    monkeypatch.undo()
    assert desk.hears(desk.script) == sentences.kept_elsewhere([Path(os.path.realpath(there))])


def test_a_drive_that_does_not_answer_is_asked_again(
    desk: Desk, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Nothing can be told the first time, and still the script does not count as known."""
    other = desk.writes("other.fountain", "INT. PIER\n")
    desk.opens_and_types(other)
    goes_on = threading.Event()
    monkeypatch.setattr(histories, "_is_gone", lambda _: goes_on.wait(60))
    monkeypatch.setattr(histories, "PATIENCE", 0.05)
    assert desk.hears(desk.script) == ""
    goes_on.set()
    monkeypatch.undo()
    other.unlink()
    assert desk.hears(desk.script) == sentences.kept_elsewhere([Path(os.path.realpath(other))])


@pytest.mark.parametrize("has_changes", [True, False])
def test_the_other_history_is_open_in_another_window(desk: Desk, has_changes: bool) -> None:
    other = desk.opens()
    if has_changes:
        type_in(other)
        other.history.flush()
    copy = copied(desk)
    said = desk.hears(copy)
    named = sentences.kept_elsewhere([Path(os.path.realpath(desk.script))])
    assert said == (named if has_changes else "")
    # The writer may change something there later.
    if not has_changes:
        type_in(other)
    other.history.close()
    assert desk.hears(copy) == named


def test_the_other_history_is_just_being_closed(
    desk: Desk, monkeypatch: pytest.MonkeyPatch, core_for_tests: ModuleType
) -> None:
    """Nobody can say yet whether something was changed there, and it is not waited for long."""
    place = desk.opens().place
    monkeypatch.setattr(histories, "History", core_for_tests.History)
    monkeypatch.setattr(histories, "HistoryFault", core_for_tests.HistoryFault)
    monkeypatch.setattr(histories, "CLOSING_MS", 50)
    place = place._replace(name="history-1")
    closing = core_for_tests.History(place.history)
    closing.flush()
    core_for_tests.disk_for_test("hangs")
    try:
        assert "close_file" in closing.close(limit_ms=50)
        assert edits_on_disk(place.history) == 0
        assert histories.has_changes(place) is None
        # Whoever wants to copy it has the window open meanwhile.
        monkeypatch.setattr(opening, "History", core_for_tests.History)
        began = time.monotonic()
        with pytest.raises(core_for_tests.HistoryFault) as caught:
            words_in(place)
        assert caught.value.reason == "still_closing"
        assert time.monotonic() - began < 5
    finally:
        core_for_tests.disk_for_test("works")
    closing.close()  # It waits until the files are let go of.
    assert histories.has_changes(place) is False


def test_what_cannot_be_read_may_have_had_changes(
    desk: Desk, monkeypatch: pytest.MonkeyPatch
) -> None:
    opened = desk.opens()
    opened.history.close()
    assert edits_on_disk(opened.place.history) == 0
    assert not histories.has_changes(opened.place)
    mark = opened.place.history / "flushed"
    mark.unlink()  # It says how many there are.
    assert edits_on_disk(opened.place.history) is None
    assert histories.has_changes(opened.place)

    mark.write_bytes(b"This is no mark.")
    other = History(opened.place.history)
    # It puts that right as soon as it is open, and only once.
    until = time.monotonic() + 20
    while edits_on_disk(opened.place.history) is None and time.monotonic() < until:
        time.sleep(0.001)
    assert edits_on_disk(opened.place.history) == 0
    assert histories.has_changes(opened.place) is None
    mark.write_bytes(b"This is no mark.")
    is_told = histories.has_changes(opened.place) is True
    other.close()
    assert is_told

    opened = desk.opens(desk.writes("other.fountain", "INT. PIER\n"))
    opened.history.close()
    assert not histories.has_changes(opened.place)

    class Panic(BaseException):
        pass

    broke = []

    def breaks(*_: object, **__: object) -> None:
        broke.append(True)
        raise Panic("for a test")

    monkeypatch.setattr(histories, "History", breaks)
    assert histories.has_changes(opened.place)
    assert broke


def test_a_script_that_is_gone_and_was_never_changed_here(desk: Desk) -> None:
    """Écrit has nothing of it, so it must not say that it still has the changes."""
    desk.opens().history.close()
    desk.script.unlink()
    why = desk.hears(desk.script)
    assert why == "salt.fountain cannot be opened, because there is no such file."


def test_the_changes_to_a_script_that_is_gone_can_be_copied(desk: Desk) -> None:
    desk.opens_and_types()
    desk.script.unlink()
    opened = desk.opens()
    assert "Écrit still has the changes you made to it" in opened.why_not
    [place] = opened.kept
    assert words_in(place) == ("xINT. HUT\nRain.", False)


def test_a_script_that_was_moved_is_not_told_without_changes(desk: Desk) -> None:
    desk.opens().history.close()
    moved = desk.script.rename(desk.script.with_name("moved.fountain"))
    assert desk.hears(moved) == ""
    [note] = desk.notes()
    assert note["script"] == os.path.realpath(moved)


@pytest.mark.skipif(
    sys.platform == "win32", reason="The folder of the account has own rights there."
)
def test_what_is_kept_is_for_nobody_else(desk: Desk) -> None:
    desk.opens_and_types()
    assert desk.root.stat().st_mode & 0o777 == 0o700
