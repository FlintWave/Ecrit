# SPDX-License-Identifier: GPL-3.0-or-later
"""The message row and the window around the page."""

from collections.abc import Iterator
from types import SimpleNamespace

import pytest
from PySide6.QtCore import QEvent, QPoint, QRect, Qt
from PySide6.QtGui import QAccessible
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication, QLabel, QPushButton, QWidget
from pytestqt.qtbot import QtBot

from ecrit._core import Project
from ecrit.app.live import LiveProject
from ecrit.ui import messages as messages_module
from ecrit.ui.controls import Controls
from ecrit.ui.window import Window

ESCAPE = Qt.Key.Key_Escape


def controls() -> Controls:
    """The menus are there, and nothing stands behind them."""
    return Controls(SimpleNamespace())


@pytest.fixture
def window(qapp: QApplication) -> Iterator[Window]:
    project = Project([(None, "action", "Rain.")])
    window = Window("salt.fountain", lambda: True, controls())
    window.page.set_part(LiveProject(project).part())
    window.resize(800, 600)
    window.show()
    window.page.setFocus()
    assert QTest.qWaitForWindowActive(window)
    qapp.processEvents()
    yield window
    qapp.clipboard().clear()
    window.close()
    window.deleteLater()
    qapp.sendPostedEvents(None, QEvent.Type.DeferredDelete)


@pytest.fixture
def heard(monkeypatch: pytest.MonkeyPatch) -> list[str]:
    """What a screen reader is told."""
    told: list[str] = []

    class Accessible:
        updateAccessibility = staticmethod(lambda event: told.append(event.message()))

    assert QAccessible.updateAccessibility
    monkeypatch.setattr(messages_module, "QAccessible", Accessible)
    return told


def button(window: Window, name: str) -> QPushButton:
    [found] = [own for own in window.findChildren(QPushButton) if own.text() == name]
    return found


def press(window: Window, *keys: Qt.Key) -> None:
    for key in keys:
        QTest.keyClick(window.windowHandle(), key)


def test_a_message_is_there_until_it_is_taken_back(window: Window, heard: list[str]) -> None:
    row = window.messages
    assert not row.isVisible()
    row.tell("a", "One")
    row.tell("b", "Two")
    assert row.isVisible() and (row.text("a"), row.text("b")) == ("One", "Two")
    row.tell("a", "One")
    assert heard == ["One", "Two"]  # The same words are not read out twice.
    row.tell("a", "Three")
    assert (heard[2:], row.text("a")) == (["Three"], "Three")
    row.take_back("a")
    row.take_back("a")
    assert row.isVisible() and row.text("a") is None
    row.take_back("b")
    assert not row.isVisible()


def test_a_message_is_shown_once_it_was_painted(
    window: Window, qapp: QApplication, qtbot: QtBot
) -> None:
    shown: list[str] = []
    window.messages.shown.connect(shown.append)
    window.hide()
    window.messages.tell("a", "One")
    qapp.processEvents()
    assert shown == []  # Nobody can have read it.
    window.show()
    qtbot.waitUntil(lambda: shown == ["a"])
    window.repaint()
    qapp.processEvents()
    assert shown == ["a"]


def test_a_path_is_shown_letter_by_letter(window: Window) -> None:
    window.messages.tell("a", "<b>bold</b> &amp; so on")
    window.messages.focus_first(Qt.FocusReason.OtherFocusReason)
    words = QApplication.focusWidget()
    assert words.textFormat() == Qt.TextFormat.PlainText
    assert words.text() == "<b>bold</b> &amp; so on"


def test_escape_goes_to_the_message_and_back(window: Window) -> None:
    press(window, ESCAPE)
    assert window.line.hasFocus()  # There is no message, and this is all there is besides the page.
    press(window, ESCAPE)
    assert window.page.hasFocus()
    done: list[str] = []
    window.messages.tell("a", "One", [("Fine", lambda: done.append("a"))])
    window.messages.tell("b", "Two", [("Good", lambda: done.append("b"))])
    assert window.page.hasFocus()  # A message never takes the keyboard from somebody who writes.
    press(window, ESCAPE)
    assert QApplication.focusWidget().text() == "One"
    press(window, Qt.Key.Key_Tab)
    assert button(window, "Fine").hasFocus()
    press(window, Qt.Key.Key_Return)
    press(window, Qt.Key.Key_Tab, Qt.Key.Key_Tab, Qt.Key.Key_Space)
    assert done == ["a", "b"]
    press(window, ESCAPE)
    assert window.page.hasFocus()


def test_a_click_on_a_button_leaves_the_keyboard_on_the_page(window: Window) -> None:
    done: list[str] = []
    window.messages.tell("a", "One", [("Fine", lambda: done.append("a"))])
    QApplication.processEvents()
    QTest.mouseClick(button(window, "Fine"), Qt.MouseButton.LeftButton)
    assert done == ["a"] and window.page.hasFocus()


def test_the_page_gets_the_keyboard_when_its_message_goes(window: Window) -> None:
    """Also if there is another message, which would be next in line."""
    window.messages.tell("a", "One", [("Fine", lambda: window.messages.take_back("a"))])
    window.messages.tell("b", "Two", [("Good", lambda: None)])
    press(window, ESCAPE, Qt.Key.Key_Tab, Qt.Key.Key_Return)
    assert (window.messages.text("a"), window.messages.text("b")) == (None, "Two")
    assert window.page.hasFocus()


def test_where_the_keyboard_is_can_be_seen(window: Window) -> None:
    """A frame of two pixels in the color of the text, around whatever has the keyboard."""
    window.line.setText("How it stands.")
    window.messages.tell("a", "One")
    QApplication.processEvents()
    window.messages.focus_first(Qt.FocusReason.OtherFocusReason)
    words = QApplication.focusWidget()
    for own in (words, window.line):
        own.setFocus()
        QApplication.processEvents()
        focused = own.grab().toImage()
        window.page.setFocus()
        QApplication.processEvents()
        without = own.grab().toImage()
        ink = own.palette().windowText().color().rgb()
        middle = focused.height() // 2
        assert [focused.pixel(x, middle) for x in (0, 1)] == [ink, ink]
        assert ink not in [without.pixel(x, middle) for x in (0, 1)]


def test_text_is_large_enough(window: Window) -> None:
    window.messages.tell("a", "One", [("Fine", lambda: None)])
    window.messages.focus_first(Qt.FocusReason.OtherFocusReason)
    for own in (QApplication.focusWidget(), button(window, "Fine"), window.line, window.page):
        assert own.fontInfo().pixelSize() >= 16


def test_a_long_message_does_not_make_the_window_wider(window: Window) -> None:
    window.messages.tell("a", "word " * 200, [("Fine", lambda: None)])
    QApplication.processEvents()
    assert window.width() == 800
    assert window.minimumSizeHint().width() < 400


LONG = "The rain has not stopped since morning, and nobody knows when it will. " * 4


def in_view(window: Window, own: QWidget) -> bool:
    """Whether all of it can be seen."""
    viewport = window.messages.viewport()
    place = QRect(own.mapTo(viewport, QPoint()), own.size())
    return own.isVisible() and viewport.rect().contains(place)


def is_whole(window: Window, words: QLabel) -> bool:
    """Whether all of it can be seen, and nothing is cut off."""
    return in_view(window, words) and words.height() >= words.heightForWidth(words.width())


@pytest.mark.parametrize("percent", [100, 200])
def test_messages_can_be_read_however_many_there_are(
    window: Window, qtbot: QtBot, percent: int
) -> None:
    window.set_text_size(percent)
    window.resize(1000, 900)
    window.messages.tell("0", LONG, [("OK 0", lambda: None)])
    QApplication.processEvents()
    [words] = [own for own in window.findChildren(QLabel) if own.text() == LONG]
    # One of them has all the room it needs.
    qtbot.waitUntil(lambda: is_whole(window, words))
    height = window.height()
    for n in range(1, 6):
        window.messages.tell(str(n), f"{n}. {LONG}", [(f"OK {n}", lambda: None)])
        newest = button(window, f"OK {n}")
        qtbot.waitUntil(lambda newest=newest: in_view(window, newest))
    assert window.height() == height and window.page.height() > height / 4
    assert window.minimumSizeHint().height() < 500
    # All others are reached with the keyboard, and their words are not cut off.
    press(window, ESCAPE)
    for n in range(6):
        words = QApplication.focusWidget()
        assert words.text().endswith(LONG) and words.text().startswith(str(n) if n else "The")
        assert is_whole(window, words)
        press(window, Qt.Key.Key_Tab)
        assert QApplication.focusWidget() is button(window, f"OK {n}")
        assert in_view(window, QApplication.focusWidget())
        press(window, Qt.Key.Key_Tab)
    for n in range(6):
        window.messages.take_back(str(n))
    QApplication.processEvents()
    assert not window.messages.isVisible() and window.page.y() < 100


def test_a_message_that_is_higher_than_its_room(window: Window, qtbot: QtBot) -> None:
    """The keys that scroll a page do it, and nothing is out of reach."""
    window.messages.tell("a", LONG * 6, [("Fine", lambda: None)])
    QApplication.processEvents()
    bar = window.messages.verticalScrollBar()
    assert bar.value() == 0 < bar.maximum()  # It is read from its beginning.
    # What can be done is seen at once.
    qtbot.waitUntil(lambda: in_view(window, button(window, "Fine")))
    assert bar.value() == 0
    press(window, ESCAPE)
    for _ in range(20):
        press(window, Qt.Key.Key_PageDown)
    assert bar.value() == bar.maximum()
    for _ in range(20):
        press(window, Qt.Key.Key_PageUp)
    assert bar.value() == 0
    assert window.height() == 600 and window.page.height() > 200


def test_without_a_page_the_messages_have_the_whole_window(window: Window, qtbot: QtBot) -> None:
    window.show_no_page()
    window.set_text_size(200)
    window.resize(700, 700)
    text, height = "", 0
    while height <= 0.4 * window.height():  # Beside a page it would have to be scrolled.
        text += "The rain has not stopped. "
        window.messages.tell("a", text)
        [words] = [own for own in window.findChildren(QLabel) if own.text() == text]
        qtbot.waitUntil(lambda words=words: is_whole(window, words))
        height = words.height()


def test_a_message_that_has_room_is_not_scrolled(window: Window, qtbot: QtBot) -> None:
    """With a scroll bar beside it, it may need one more line. That line is no reason for the bar.
    With every font there are widths where this makes a difference."""
    window.show_no_page()
    window.set_text_size(200)
    window.messages.tell("a", LONG)
    [words] = [own for own in window.findChildren(QLabel) if own.text() == LONG]
    for width in range(700, 1000, 5):
        window.resize(width, 200)
        qtbot.waitUntil(lambda: not in_view(window, words))
        window.resize(width, 900)
        qtbot.waitUntil(lambda: is_whole(window, words))


@pytest.mark.parametrize("percent", [125, 200])
def test_another_size_for_all_text(window: Window, percent: int) -> None:
    window.messages.tell("a", "One", [("Fine", lambda: None)])
    window.set_text_size(percent)
    window.messages.tell("b", "Two", [("Good", lambda: None)])
    QApplication.processEvents()
    shown = [own for own in window.findChildren(QWidget) if isinstance(own, QLabel | QPushButton)]
    menus = [own.menu() for own in window.menu_bar.actions()]
    everything = [window.page, window.scenes.view, window.menu_bar, *menus, *shown]
    assert len(shown) > 6
    assert {own.fontInfo().pixelSize() for own in everything} == {16 * percent // 100}


def test_whoever_may_not_close_stays(qapp: QApplication) -> None:
    answers = [False, True]
    window = Window("salt.fountain", lambda: answers.pop(0), controls())
    window.show()
    assert not window.close() and window.isVisible()
    assert window.close() and not window.isVisible()
    window.deleteLater()
    qapp.sendPostedEvents(None, QEvent.Type.DeferredDelete)
