# SPDX-License-Identifier: GPL-3.0-or-later
"""The plain window of `python -m ecrit --typing-test`."""

import re
from collections.abc import Callable, Iterator
from pathlib import Path

import pytest
from PySide6.QtCore import QEvent, QPoint, QPointF, Qt
from PySide6.QtGui import (
    QContextMenuEvent,
    QFontInfo,
    QKeyEvent,
    QTextCursor,
    QWheelEvent,
)
from PySide6.QtWidgets import QApplication, QComboBox, QLabel, QMenu, QPushButton, QWidget

import ecrit
import ecrit.app.typing_test as module
from ecrit.__main__ import main
from ecrit._core import CoreRefusal
from ecrit.app.live import LivePart
from ecrit.app.typing_test import SAVED_NOWHERE, TypingTest, sample_script
from ecrit.ui.page.look import KINDS

Key = Qt.Key


@pytest.fixture
def open_window(qapp: QApplication, live_part) -> Iterator[Callable[..., TypingTest]]:
    windows = []

    def start(part: object = None) -> TypingTest:
        window = TypingTest(part or live_part(sample_script(2)))
        window.show()
        window.page.setFocus()
        qapp.processEvents()
        windows.append(window)
        return window

    yield start
    qapp.clipboard().clear()
    for window in windows:
        window.close()
        window.deleteLater()
    qapp.sendPostedEvents(None, QEvent.Type.DeferredDelete)


def words(window: QWidget) -> list[str]:
    return [label.text() for label in window.findChildren(QLabel) if label.isVisible()]


# The sample script


def test_the_sample_has_every_screenplay_kind_and_the_right_length() -> None:
    script = sample_script(120)
    kinds = {kind for _, kind, _ in script}

    assert len(script) == 4_200
    assert kinds == {kind for kind in KINDS if not kind.startswith("comic")}
    assert script == sample_script(120)
    everything = "".join(text for _, _, text in script)
    assert {"é", "😀"} <= set(everything)
    assert "\u2028" in everything
    assert len({text for _, _, text in script}) > 500


# The window


def test_everything_asked_for_is_there(open_window) -> None:
    window = open_window()

    assert SAVED_NOWHERE == "Test window. Nothing you type is saved."
    assert SAVED_NOWHERE in words(window)
    assert any("Press Escape to leave the page" in line for line in words(window))
    assert any("Tab does nothing on the page yet" in line for line in words(window))
    names = {button.text() for button in window.findChildren(QPushButton) if button.isVisible()}
    assert names == {"Move Up", "Move Down", "Nothing to Undo", "Nothing to Redo"}
    assert window.kinds.count() == len(KINDS)


def test_every_control_has_a_name_and_readable_letters(open_window) -> None:
    window = open_window()
    for control in window.findChildren(QWidget):
        if isinstance(control, QPushButton | QLabel | QComboBox) and control.isVisible():
            assert QFontInfo(control.font()).pixelSize() >= 16, control
        if isinstance(control, QComboBox):
            assert control.accessibleName()


def test_the_line_type_box_follows_the_cursor_and_changes_the_line(
    open_window, live_part, qtbot
) -> None:
    window = open_window(live_part([(None, "action", "one"), (None, "section_7", "two")]))
    assert window.kinds.currentText() == "Action"
    qtbot.keyClick(window.page, Key.Key_Down)
    assert window.kinds.currentText() == "Section 7"
    qtbot.keyClick(window.page, Key.Key_Up)

    window.kinds.setFocus()
    qtbot.keyClick(window.kinds, Key.Key_Down)
    assert window.page.kind == window.kinds.currentData() == "character"
    assert window.undo.text() == "Undo Change Type"
    assert window.kinds.hasFocus()


def test_the_line_type_is_that_of_the_first_selected_line(open_window, live_part, qtbot) -> None:
    """A triple click also takes the break, and so leaves the cursor in the line below."""
    script = [(None, "action", "mara"), (None, "dialogue", "It was."), (None, "note", "end")]
    window = open_window(live_part(script))
    page = window.page
    qtbot.keyClick(page, Key.Key_Down, Qt.KeyboardModifier.ShiftModifier)
    assert page.textCursor().selectedText() == "mara\u2029"
    assert (window.kinds.currentText(), page.kind) == ("Action", "action")
    assert "Action" in page.accessibleDescription()

    window.kinds.setCurrentIndex(window.kinds.findData("character"))
    window.kinds.activated.emit(window.kinds.currentIndex())
    assert [kind for _, kind, _ in page.part.paragraphs()] == ["character", "dialogue", "note"]
    assert window.kinds.currentText() == "Character"
    assert "Character" in page.accessibleDescription()

    # Only the other end of the selection moves here, and the cursor stays.
    cursor = page.textCursor()
    end = cursor.position()
    cursor.setPosition(end + 10)
    cursor.setPosition(end, QTextCursor.MoveMode.KeepAnchor)
    page.setTextCursor(cursor)
    assert window.kinds.currentText() == "Dialogue"


def roll(box: QWidget) -> bool:
    """Turns the mouse wheel over a box and says whether the box took it."""
    at = QPoint(5, 5)
    event = QWheelEvent(
        QPointF(at),
        QPointF(box.mapToGlobal(at)),
        QPoint(0, -120),
        QPoint(0, -120),
        Qt.MouseButton.NoButton,
        Qt.KeyboardModifier.NoModifier,
        Qt.ScrollPhase.NoScrollPhase,
        False,
    )
    QApplication.sendEvent(box, event)
    return event.isAccepted()


@pytest.mark.parametrize("name", ["kinds", "sizes"])
def test_the_mouse_wheel_changes_a_box_only_when_it_has_the_keyboard(open_window, name) -> None:
    window = open_window()
    box = getattr(window, name)
    first = box.currentIndex()
    assert not roll(box)
    assert box.currentIndex() == first
    assert window.page.part.labels() == (None, None)

    box.setFocus()
    roll(box)
    assert box.currentIndex() == first + 1


def test_undo_and_redo_name_the_step(open_window, qtbot) -> None:
    window = open_window()
    first = window.page.toPlainText()
    qtbot.keyClicks(window.page, "abc")
    assert window.undo.text() == "Undo Typing"
    window.undo.click()
    assert window.page.toPlainText() == first
    assert (window.undo.text(), window.redo.text()) == ("Nothing to Undo", "Redo Typing")
    # A button that switched itself off would send the next press of Space to the page.
    assert window.undo.isEnabled()
    window.undo.click()
    window.redo.click()
    assert window.redo.text() == "Nothing to Redo"


def test_moving_lines(open_window, live_part) -> None:
    window = open_window(live_part([(None, "action", text) for text in ("one", "two", "three")]))
    window.down.click()
    window.down.click()
    assert window.page.toPlainText() == "two\nthree\none"
    window.up.click()
    assert window.page.toPlainText() == "two\none\nthree"
    assert window.undo.text() == "Undo Move Paragraphs"


def test_the_whole_window_works_with_the_keyboard(open_window, qtbot) -> None:
    window = open_window()
    assert window.page.hasFocus()
    qtbot.keyClick(window.page, Key.Key_Tab)
    assert window.page.hasFocus()
    qtbot.keyClick(window.page, Key.Key_Escape)
    assert not window.page.hasFocus()

    reached = []
    for _ in range(20):
        control = QApplication.focusWidget()
        if control in reached or control is window.page:
            break
        reached.append(control)
        qtbot.keyClick(control, Key.Key_Tab)
    assert set(reached) >= {
        window.kinds,
        window.up,
        window.down,
        window.undo,
        window.redo,
        window.sizes,
    }
    if not window.page.hasFocus():
        qtbot.keyClick(QApplication.focusWidget(), Key.Key_Escape)
    assert window.page.hasFocus()


@pytest.mark.parametrize("name", ["kinds", "sizes", "up", "down", "undo", "redo"])
def test_escape_gives_the_keyboard_back_to_the_same_place(open_window, qtbot, name: str) -> None:
    window = open_window()
    qtbot.keyClicks(window.page, "abc")
    there = window.page.textCursor().position()
    control = getattr(window, name)
    control.setFocus()
    assert control.hasFocus()

    qtbot.keyClick(control, Key.Key_Escape)

    assert window.page.hasFocus()
    assert window.page.textCursor().position() == there
    qtbot.keyClick(window.page, Key.Key_Escape)
    assert window.kinds.hasFocus()


def assert_keyboard_is_back(window: TypingTest, widget: QWidget, qtbot) -> None:
    """Closing a popup has to leave the window's keyboard where it was. Offscreen on macOS no window
    is active afterwards, so this one is made active again, as a desktop would."""
    assert window.focusWidget() is widget
    if QApplication.activeWindow() is None:
        window.activateWindow()
    qtbot.waitUntil(widget.hasFocus, timeout=2_000)


@pytest.mark.parametrize("name", ["kinds", "sizes"])
def test_escape_closes_an_open_list_first(open_window, qtbot, name: str) -> None:
    window = open_window()
    box = getattr(window, name)
    box.setFocus()
    box.showPopup()
    QApplication.processEvents()
    assert QApplication.activePopupWidget() is not None

    qtbot.keyClick(QApplication.focusWidget(), Key.Key_Escape)
    QApplication.processEvents()

    assert QApplication.activePopupWidget() is None
    assert_keyboard_is_back(window, box, qtbot)


def test_escape_closes_the_menu_first(open_window, qtbot) -> None:
    window = open_window()
    at = window.page.rect().center()
    reason = QContextMenuEvent.Reason.Keyboard
    QApplication.sendEvent(window.page, QContextMenuEvent(reason, at, window.page.mapToGlobal(at)))
    QApplication.processEvents()
    menu = QApplication.activePopupWidget()
    assert isinstance(menu, QMenu)

    qtbot.keyClick(menu, Key.Key_Escape)

    assert not menu.isVisible()
    assert_keyboard_is_back(window, window.page, qtbot)


def test_holding_escape_down_does_not_go_to_and_fro(open_window) -> None:
    window = open_window()
    held = Qt.KeyboardModifier.NoModifier
    again = QKeyEvent(QEvent.Type.KeyPress, Key.Key_Escape, held, "", True)
    QApplication.sendEvent(window.page, again)

    assert window.page.hasFocus()


def test_no_key_of_ecrit_is_an_f_key() -> None:
    """Many keyboards and all Macs use them for brightness, sound and the like."""
    f_key = re.compile(r"""\bKey_F[0-9]+\b|["'](?:(?:Ctrl|Shift|Alt|Meta)\+)*F[0-9]{1,2}["']""")
    sources = sorted(Path(ecrit.__file__).parent.rglob("*.py"))
    found = [
        f"{source.name}: {match[0]}"
        for source in sources
        for match in f_key.finditer(source.read_text(encoding="utf-8"))
    ]

    assert len(sources) > 5
    assert found == []


def test_clicking_a_button_leaves_the_keyboard_on_the_page(open_window, qtbot) -> None:
    window = open_window()
    qtbot.mouseClick(window.down, Qt.MouseButton.LeftButton)

    assert window.page.hasFocus()


def test_the_times_are_shown(open_window, qtbot) -> None:
    window = open_window()
    assert "Last key" in window.times.text()
    for letter in "abc":
        with qtbot.waitSignal(window.page.key_painted, timeout=2_000):
            qtbot.keyClick(window.page, letter)
    window.show_time(3.24)
    window.show_time(1.0)

    slowest = float(window.times.text().rpartition("Slowest key: ")[2].split()[0])
    assert "Last key: 1.0 ms" in window.times.text()
    assert slowest >= 3.2


@pytest.mark.parametrize("size", [100, 200])
def test_text_size(open_window, size: int) -> None:
    window = open_window()
    window.sizes.setCurrentIndex(window.sizes.findData(size))
    QApplication.processEvents()

    assert window.page.font().pixelSize() == 16 * size // 100
    assert window.undo.font().pixelSize() == 16 * size // 100
    assert window.minimumSizeHint().width() <= 1_280
    assert window.undo.sizeHint().width() <= window.undo.width()


def press(key: Qt.Key) -> QKeyEvent:
    return QKeyEvent(QEvent.Type.KeyPress, key, Qt.KeyboardModifier.NoModifier)


class Stopped:
    def __init__(self, part: LivePart) -> None:
        self._part = part

    def __getattr__(self, name: str) -> object:
        return getattr(self._part, name)

    def replace(self, *_: object) -> None:
        refusal = CoreRefusal("The script core stopped.")
        refusal.reason = "stopped"
        raise refusal


def test_a_core_that_has_stopped(open_window, live_part) -> None:
    part = live_part([(None, "action", "kept"), (None, "action", "words")])
    window = open_window(Stopped(part))

    [message] = [line for line in words(window) if "Typing has stopped" in line]
    assert "copy" in message
    assert window.page.isReadOnly()
    assert window.page.toPlainText() == "kept\nwords"
    for control in (window.kinds, window.up, window.down, window.undo, window.redo):
        assert not control.isEnabled()
    window.copy_all.click()
    assert QApplication.clipboard().text() == "kept\nwords"

    # The page can still be left and come back to.
    window.page.setFocus()
    QApplication.sendEvent(window.page, press(Key.Key_Escape))
    assert window.copy_all.hasFocus()
    QApplication.sendEvent(window.copy_all, press(Key.Key_Escape))
    assert window.page.hasFocus()


def test_nothing_about_stopping_is_shown_while_all_is_well(open_window) -> None:
    window = open_window()

    assert not any("stopped" in line for line in words(window))
    assert not window.copy_all.isVisible()


# The option


@pytest.mark.parametrize(("given", "pages"), [([], 120), (["3"], 3)])
def test_the_option_opens_the_window(monkeypatch, given: list[str], pages: int) -> None:
    asked = []
    monkeypatch.setattr(module, "run", lambda pages: asked.append(pages) or 0)

    assert main(["--typing-test", *given]) == 0
    assert asked == [pages]


@pytest.mark.parametrize("pages", ["0", "-1", "100000"])
def test_a_senseless_number_of_pages_is_refused(pages: str, capsys) -> None:
    with pytest.raises(SystemExit):
        main(["--typing-test", pages])
    assert "pages" in capsys.readouterr().err


def test_run_opens_the_window_and_ends_when_it_closes(qapp, monkeypatch) -> None:
    opened = []

    def finish() -> int:
        opened.extend(w for w in QApplication.topLevelWidgets() if isinstance(w, TypingTest))
        return 7

    monkeypatch.setattr(QApplication, "exec", staticmethod(finish))
    assert module.run(1) == 7
    [window] = [window for window in opened if window.isVisible()]
    assert len(window.page.ids) == 35
    window.close()


# A script of one's own


SCRIPT = b"Title: Own\r\n\r\nINT. HUT - DAY\r\n\r\nJUN\r\nHi.\r\n"


def state(path: Path) -> tuple:
    content = path.read_bytes()
    stat = path.stat()
    return content, stat.st_mtime_ns, stat.st_ctime_ns, sorted(path.parent.iterdir())


def opened_with(monkeypatch, path: Path, act: Callable[[TypingTest], None]) -> int:
    """Runs the option on a file, does something in the window, and closes it."""

    def use() -> int:
        [window] = [
            widget
            for widget in QApplication.topLevelWidgets()
            if isinstance(widget, TypingTest) and widget.isVisible()
        ]
        act(window)
        window.close()
        window.deleteLater()
        QApplication.sendPostedEvents(None, QEvent.Type.DeferredDelete)
        return 0

    monkeypatch.setattr(QApplication, "exec", staticmethod(use))
    return main(["--typing-test", str(path)])


def test_a_file_is_opened_in_the_window_and_stays_as_it_is(
    qapp, qtbot, tmp_path: Path, monkeypatch
) -> None:
    path = tmp_path / "Low Water.fountain"
    path.write_bytes(SCRIPT)
    before = state(path)
    seen = {}

    def write(window: TypingTest) -> None:
        seen["title"], seen["words"] = window.windowTitle(), words(window)
        seen["paras"] = [(kind, text) for _, kind, text in window.page.part.paragraphs()]
        window.page.setFocus()
        qtbot.keyClicks(window.page, "typed over it ")
        qtbot.keyClick(window.page, Key.Key_Return)
        assert "typed over it" in window.page.toPlainText()

    assert opened_with(monkeypatch, path, write) == 0

    assert seen["title"] == "Écrit typing test: Low Water.fountain"
    assert "Test window. Nothing you type is saved, and the file is not changed." in seen["words"]
    assert SAVED_NOWHERE not in seen["words"]
    assert seen["paras"] == [
        ("scene_heading", "INT. HUT - DAY"),
        ("character", "JUN"),
        ("dialogue", "Hi."),
    ]
    assert state(path) == before


def test_an_empty_script_opens_with_one_empty_paragraph(qapp, tmp_path: Path, monkeypatch) -> None:
    path = tmp_path / "empty.fountain"
    path.write_bytes(b"")
    seen = []

    def look(window: TypingTest) -> None:
        seen.extend((kind, text) for _, kind, text in window.page.part.paragraphs())

    assert opened_with(monkeypatch, path, look) == 0
    assert seen == [("action", "")]


def _gone() -> str:
    """The system's own words for a file that is not there."""
    try:
        Path(__file__).with_name("gone.fountain").stat()
    except OSError as error:
        return str(error.strerror)
    raise AssertionError("There is such a file here.")


@pytest.mark.parametrize(
    ("name", "data", "said"),
    [
        ("gone.fountain", None, f"cannot be opened: {_gone()}."),
        ("", None, "cannot be opened: Not a file."),
        ("old.fountain", b"Caf\xe9.\n", "This file is not UTF-8 text."),
        ("many", None, "cannot be opened"),
    ],
)
def test_a_file_that_cannot_be_read_opens_no_window(
    qapp, tmp_path: Path, monkeypatch, capsys, name: str, data: bytes | None, said: str
) -> None:
    path = tmp_path / name
    if data is not None:
        path.write_bytes(data)
    monkeypatch.setattr(module, "TypingTest", None)  # Making a window would fail.

    assert main(["--typing-test", str(path)]) == 1

    [line] = capsys.readouterr().err.splitlines()
    assert line.startswith(f"{path}")
    assert said in line
