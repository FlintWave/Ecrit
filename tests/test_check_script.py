# SPDX-License-Identifier: GPL-3.0-or-later
"""`python -m ecrit --check-script`: whether scripts survive opening and saving. It only reads."""

import os
import subprocess
import sys
from pathlib import Path

import pytest

import ecrit.check_script as module
from ecrit.__main__ import main
from ecrit._core import TextLook

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = (
    b"\xef\xbb\xbfTitle: A\r\n\r\nINT. HUT - DAY\r\n\r\nShe waits by the door.\r\n\r\n"
    b"JUN\r\nHi.\r\n"
)
OLD_WINDOWS = b"INT. A\n\nCaf\xe9.\n"


def check(capsys: pytest.CaptureFixture[str], *paths: Path) -> tuple[int, list[str]]:
    code = main(["--check-script", *map(str, paths)])
    return code, capsys.readouterr().out.splitlines()


def put(folder: Path, name: str, data: bytes = SCRIPT) -> Path:
    path = folder / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    return path


def state(folder: Path) -> dict:
    """Everything about every file and folder that a change would move, the time of the last read
    included."""
    found = {}
    for path in [folder, *folder.rglob("*")]:
        stat = path.lstat()
        content = path.read_bytes() if path.is_file() else None
        stat = path.lstat()
        found[path] = stat.st_mode, stat.st_size, stat.st_mtime_ns, stat.st_ctime_ns, content
    return found


@pytest.mark.parametrize(
    "data",
    [SCRIPT, b"", b"\n\n\n", b"Title: Only\n", b"JUN\nHi.\n", b"# Act\n\n[[a note]]\n", b"a\rb"],
)
def test_a_script_that_comes_back(tmp_path: Path, capsys, data: bytes) -> None:
    path = put(tmp_path, "a.fountain", data)

    assert check(capsys, path) == (0, [f"{path}: comes back unchanged"])
    assert path.read_bytes() == data


@pytest.mark.parametrize("data", [b"JOHN\n(screaming)\nHello!", b"INT. A\n\nCUT TO:\n\n.B\n"])
def test_a_script_without_action_is_not_edited(tmp_path: Path, capsys, data: bytes) -> None:
    """A word behind a parenthetical, say, would change what it is, and Fountain says so."""
    path = put(tmp_path, "a.fountain", data)

    assert check(capsys, path) == (0, [f"{path}: comes back unchanged"])


def test_a_file_that_is_refused_gets_the_words_of_the_core(tmp_path: Path, capsys) -> None:
    path = put(tmp_path, "old.fountain", OLD_WINDOWS)
    good = put(tmp_path, "good.fountain")

    code, lines = check(capsys, path, good)

    assert code == 1
    assert lines == [
        f"{path}: This file is not UTF-8 text. The first fault is in line 3. It may have been "
        "saved in an old Windows encoding.",
        f"{good}: comes back unchanged",
    ]


@pytest.mark.parametrize(
    ("start", "most", "words"),
    [
        (b"\x00\x00\x00\x20ftypisom\x00\x00\x02\x00isomiso2mp41\xff", 1, "not UTF-8 text"),
        (b"", 16, "does not look like a text file"),
    ],
    ids=["a film", "an empty disk"],
)
def test_what_is_no_text_is_refused_at_once_however_long_it_is(
    tmp_path: Path, capsys, monkeypatch, start: bytes, most: int, words: str
) -> None:
    looked = []

    class Look:
        def __init__(self) -> None:
            self.look = TextLook()

        def take(self, piece: bytes) -> None:
            looked.append(len(piece))
            self.look.take(piece)

    monkeypatch.setattr(module, "TextLook", Look)
    path = put(tmp_path, "film.fountain", start)
    os.truncate(path, 200 << 20)  # It takes no room on the disk.

    code, lines = check(capsys, path)

    assert code == 1
    assert words in lines[0]
    assert len(looked) <= most and sum(looked) <= most << 20


def test_a_file_that_is_not_there(tmp_path: Path, capsys) -> None:
    gone = tmp_path / "gone.fountain"
    with pytest.raises(FileNotFoundError) as missing:
        gone.stat()

    code, [line] = check(capsys, gone)

    assert code == 1
    # Each system has its own words for it.
    assert line == f"{gone}: cannot be read: {missing.value.strerror}"


def test_a_folder_means_the_scripts_in_it_and_below(tmp_path: Path, capsys) -> None:
    folder = tmp_path / "scripts"
    names = ["b.fountain", "a.TXT", "deeper/er/c.Fountain"]
    for name in names:
        put(folder, name)
    put(folder, "notes.md", OLD_WINDOWS)
    put(folder, "fountain", OLD_WINDOWS)

    code, lines = check(capsys, folder)

    assert code == 0
    assert lines == [f"{folder / name}: comes back unchanged" for name in sorted(names)]


def test_a_folder_without_scripts_is_not_a_success(tmp_path: Path, capsys) -> None:
    put(tmp_path, "notes.md")

    assert check(capsys, tmp_path) == (1, [f"{tmp_path}: holds no .fountain or .txt file"])


@pytest.mark.skipif(
    sys.platform == "win32" or os.geteuid() == 0, reason="every folder can be opened there"
)
def test_a_folder_that_cannot_be_opened_is_not_passed_over(tmp_path: Path, capsys) -> None:
    good = put(tmp_path, "a.fountain")
    put(tmp_path, "locked/b.fountain")
    (tmp_path / "locked").chmod(0)

    try:
        code, lines = check(capsys, tmp_path)
    finally:
        (tmp_path / "locked").chmod(0o755)

    assert code == 1
    assert lines == [
        f"{tmp_path / 'locked'}: cannot be read: Permission denied",
        f"{good}: comes back unchanged",
    ]


@pytest.mark.skipif(sys.platform == "win32", reason="links need rights of their own on Windows")
def test_links_that_lead_out_of_the_folder_are_not_followed(tmp_path: Path, capsys) -> None:
    folder, outside = tmp_path / "scripts", tmp_path / "outside"
    put(outside, "secret.fountain", OLD_WINDOWS)
    inside = put(folder, "a.fountain")
    (folder / "file.fountain").symlink_to(outside / "secret.fountain")
    (folder / "folder").symlink_to(outside)
    (folder / "loop").symlink_to(folder)
    (folder / "nowhere.fountain").symlink_to(tmp_path / "gone")
    (folder / "near.fountain").symlink_to(inside)

    code, lines = check(capsys, folder)

    assert code == 0
    assert lines == [
        f"{folder / name}: comes back unchanged" for name in ("a.fountain", "near.fountain")
    ]


@pytest.mark.skipif(sys.platform == "win32", reason="Windows has no such files")
def test_a_pipe_is_not_waited_for(tmp_path: Path, capsys) -> None:
    os.mkfifo(tmp_path / "pipe.fountain")

    code, [line] = check(capsys, tmp_path / "pipe.fountain")
    assert code == 1
    assert "cannot be read" in line


def test_nothing_in_a_folder_changes_not_even_a_time(tmp_path: Path, capsys) -> None:
    folder = tmp_path / "scripts"
    put(folder, "a.fountain")
    put(folder, "old.fountain", OLD_WINDOWS)
    put(folder, "deeper/b.txt", b"")
    past = (1_000_000_000, 1_100_000_000)
    for path in folder.rglob("*"):
        os.utime(path, past)
    before = state(folder)

    check(capsys, folder)

    assert state(folder) == before


def test_files_are_opened_for_reading_only(tmp_path: Path, capsys, monkeypatch) -> None:
    path = put(tmp_path, "a.fountain")
    flags = []
    real = os.open

    def spy(name, how, *more):
        flags.append(how)
        return real(name, how, *more)

    monkeypatch.setattr(os, "open", spy)
    assert check(capsys, path)[0] == 0
    writing = os.O_WRONLY | os.O_RDWR | os.O_CREAT | os.O_TRUNC | os.O_APPEND
    assert flags and not any(how & writing for how in flags)


def test_no_qt_is_loaded(tmp_path: Path) -> None:
    put(tmp_path, "a.fountain")
    code = (
        "import sys; from ecrit.__main__ import main; "
        f"code = main(['--check-script', {str(tmp_path)!r}]); "
        "print(code, [name for name in sys.modules if name.startswith('PySide6')])"
    )
    run = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, check=True)

    assert run.stdout.splitlines()[-1] == "0 []"


def test_the_longest_action_is_the_one_edited(tmp_path: Path, capsys, monkeypatch) -> None:
    path = put(tmp_path, "a.fountain")
    edits = []
    real = module.Project

    class Spy:
        def __init__(self, paras, fields) -> None:
            self.project = real(paras, fields)

        def __getattr__(self, name):
            if name == "replace":
                return lambda part, start, end, text, *rest: (
                    edits.append((self.project.text(part, start[0]), start[1], text)),
                    self.project.replace(part, start, end, text, *rest),
                )[1]
            return getattr(self.project, name)

    monkeypatch.setattr(module, "Project", Spy)
    assert check(capsys, path)[0] == 0
    assert edits == [("She waits by the door.", 22, " word")]


WRITE = module.write_fountain


class Spoiled:
    """A writer that loses something, at one of the three times it is asked."""

    def __init__(self, when: int, old: bytes, new: bytes) -> None:
        self.asked, self.when, self.old, self.new = 0, when, old, new

    def __call__(self, snapshot, source):
        written = WRITE(snapshot, source)
        self.asked += 1
        if self.asked != self.when:
            return written
        assert self.old in written.file
        file = written.file.replace(self.old, self.new)
        return type("Written", (), {"file": file})


@pytest.mark.parametrize(
    ("when", "old", "new", "words"),
    [
        (1, b"door", b"floor", "saved as it is, it differs at line 5"),
        (2, b"Hi.", b"Ho.", "after an edit is undone, it differs at line 8"),
        (3, b"Hi.", b"Ho.", "after an edit, what is saved at line 8 is not what was written"),
        (3, b"JUN\r\n", b"", "after an edit, what is saved at line 7 is not what was written"),
        (
            3,
            b"door.",
            b"door.\r\n\r\nNew.",
            "after an edit, what is saved at line 5 is not what was written",
        ),
    ],
)
def test_what_differs_is_named_with_its_line(
    tmp_path: Path, capsys, monkeypatch, when: int, old: bytes, new: bytes, words: str
) -> None:
    path = put(tmp_path, "a.fountain")
    monkeypatch.setattr(module, "write_fountain", Spoiled(when, old, new))

    assert check(capsys, path) == (1, [f"{path}: {words}"])


def test_every_sample_comes_back_except_those_to_be_refused(capsys) -> None:
    samples = ROOT / "tests" / "scripts"
    refused = {
        path.stem
        for path in (samples / "expected" / "odd").glob("*.json")
        if "refused" in path.read_text(encoding="utf-8")
    }

    code, lines = check(capsys, samples)

    differ = [line.split(": ")[0] for line in lines if not line.endswith("comes back unchanged")]
    assert code == 1
    assert refused and sorted(Path(path).stem for path in differ) == sorted(refused)
    assert len(lines) > 60
