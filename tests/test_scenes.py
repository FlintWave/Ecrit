# SPDX-License-Identifier: GPL-3.0-or-later
"""The list of scenes in the window of the real program, with keys, clicks and drags."""

from collections.abc import Callable, Iterator
from pathlib import Path

import pytest
from PySide6.QtCore import QEvent, QMimeData, QPoint, QPointF, QRect, Qt
from PySide6.QtGui import QAccessible, QColor, QDragEnterEvent, QDragMoveEvent, QDropEvent, QImage
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication, QPushButton

from ecrit._core import CoreRefusal
from ecrit.app import sentences
from ecrit.app.commands import keys_as_text, keys_of
from ecrit.app.sentences import MOST_SHOWN
from ecrit.app.start import Program
from ecrit.ui import scenes as scenes_module
from ecrit.ui.scenes import FORMAT, NOTHING

Key = Qt.Key
Mod = Qt.KeyboardModifier

FILM = """INT. HUT - DAY

Rain.

EXT. PIER - NIGHT

Wind.

# Act Two

INT. ARCHIVE - DAY

Dust.
"""
HUT, PIER, ARCHIVE = "INT. HUT - DAY", "EXT. PIER - NIGHT", "INT. ARCHIVE - DAY"


class Desk:
    """Someone at the real window."""

    def __init__(self, program: Program) -> None:
        self.program = program
        self.window, self.page, self.scenes = program.window, program.page, program.scenes
        self.view = self.scenes.view

    def press(self, key: Key, held: Mod = Mod.NoModifier) -> None:
        QTest.keyClick(self.window.windowHandle(), key, held)
        self.catch_up()

    def does(self, command: str) -> None:
        """Presses the keys that this system has for a command."""
        keys = keys_of(command)[0][0]
        self.press(keys.key(), keys.keyboardModifiers())

    def type(self, text: str) -> None:
        for letter in text:
            QTest.keyClick(self.window.windowHandle(), letter)
        self.catch_up()

    def catch_up(self) -> None:
        """Until the listeners have heard of everything."""
        while self.program.live._waiting:
            QApplication.processEvents()

    @property
    def rows(self) -> list[str]:
        model = self.scenes.model
        return [model.index(row).data() for row in range(model.rowCount())]

    @property
    def here(self) -> str | None:
        """The row that is marked."""
        model = self.scenes.model
        row = model.row_of(model.here)
        return self.rows[row] if row >= 0 else None

    @property
    def chosen(self) -> str | None:
        return self.view.currentIndex().data()

    def at(self, row: int, down: float = 0.5) -> QPoint:
        rect = self.view.visualRect(self.scenes.model.index(row))
        return QPoint(rect.center().x(), rect.top() + int(down * rect.height()))

    def click(self, row: int) -> None:
        QTest.mouseClick(self.view.viewport(), Qt.MouseButton.LeftButton, pos=self.at(row))
        self.catch_up()

    def button(self, name: str) -> QPushButton:
        found = self.window.findChildren(QPushButton)
        [button] = [own for own in found if own.text() == name and own.isVisible()]
        return button

    def drag(self, row: int, to: int, down: float) -> None:
        """Drags a row to a place in another one: 0 is its upper edge, and 1 its lower."""
        left, move = Qt.MouseButton.LeftButton, Qt.DropAction.MoveAction

        def carry(drag: object) -> None:
            for kind in (QDragEnterEvent, QDragMoveEvent):
                where = QPointF(self.at(to, down)) if to >= 0 else QPointF(20, 600)
                event = kind(where, move, drag.mimeData(), left, Mod.NoModifier)
                self.send(event)
                assert event.isAccepted()
            self.send(QDropEvent(where, move, drag.mimeData(), left, Mod.NoModifier))

        self.view.carry = carry
        viewport = self.view.viewport()
        QTest.mousePress(viewport, left, pos=self.at(row))
        QTest.mouseMove(viewport, self.at(row) + QPoint(0, 5))
        QTest.mouseMove(viewport, self.at(row) + QPoint(0, 30))
        QTest.mouseRelease(viewport, left, pos=self.at(row))
        self.catch_up()

    def send(self, event: QEvent) -> None:
        QApplication.sendEvent(self.view.viewport(), event)


@pytest.fixture
def opens(qapp: QApplication, tmp_path: Path, monkeypatch) -> Iterator[Callable[[str], Desk]]:
    monkeypatch.setenv("ECRIT_STRICT", "1")
    programs: list[Program] = []

    def start(text: str = FILM) -> Desk:
        script = tmp_path / f"salt {len(programs)}.fountain"
        script.write_text(text, encoding="utf-8")
        program = Program(script, tmp_path / "data")
        programs.append(program)
        program.show()
        assert QTest.qWaitForWindowActive(program.window)
        qapp.processEvents()
        return Desk(program)

    yield start
    qapp.clipboard().clear()
    for program in programs:
        program.close_anyway()
        program.jobs.wait()
        program.history.close()
        program.window.deleteLater()
    qapp.sendPostedEvents(None, QEvent.Type.DeferredDelete)


@pytest.fixture
def desk(opens) -> Desk:
    return opens()


@pytest.fixture
def said(monkeypatch: pytest.MonkeyPatch) -> list[str]:
    """What a screen reader is told."""
    told: list[str] = []

    class Accessible:
        updateAccessibility = staticmethod(lambda event: told.append(event.message()))

    assert QAccessible.updateAccessibility
    monkeypatch.setattr(scenes_module, "QAccessible", Accessible)
    return told


# What is in the list


def test_the_list_follows_what_is_typed(desk: Desk) -> None:
    assert desk.rows == [HUT, PIER, ARCHIVE]
    desk.type("The ")
    assert desk.rows[0] == f"The {HUT}"
    desk.press(Key.Key_End)
    desk.press(Key.Key_Return)  # Another scene heading, which is empty still.
    assert desk.rows == [f"The {HUT}", "Heading without a name", PIER, ARCHIVE]
    desk.type("Cellar")
    desk.page.change_kind("action")
    desk.catch_up()
    assert desk.rows == [f"The {HUT}", PIER, ARCHIVE]
    desk.page.undo()
    desk.catch_up()
    assert desk.rows[1] == "Cellar"
    desk.does("edit.select_all")
    desk.press(Key.Key_Delete)
    assert desk.rows == [] and desk.page.toPlainText() == ""


def test_the_scene_of_the_cursor_is_marked(desk: Desk) -> None:
    assert (desk.here, desk.chosen) == (HUT, HUT)
    for here in (HUT, PIER, PIER, None, ARCHIVE, ARCHIVE):  # The act belongs to no scene.
        desk.press(Key.Key_Down)
        assert (desk.here, desk.chosen) == (here, here)
    # The heading above the cursor goes, so it is in another scene without having moved.
    desk.page.go_to(desk.page.ids[3])
    here = desk.page.ids[0], 0
    desk.program.part.change_kind([desk.page.ids[2]], "action", 0, here, here)
    desk.catch_up()
    assert desk.here == HUT


def test_a_comic_lists_pages_and_panels(opens) -> None:
    desk = opens("Page 1\n\nPanel 1\n\nPanel 2\n\nPage 2\n")
    for kind, rows in [("comic_page", (0, 3)), ("comic_panel", (1, 2))]:
        for row in rows:
            desk.page.go_to(desk.page.ids[row])
            desk.page.change_kind(kind)
    desk.catch_up()
    assert desk.rows == ["Page 1", "Panel 1", "Panel 2", "Page 2"]
    model, view = desk.scenes.model, desk.view
    described = [
        model.data(model.index(row), Qt.ItemDataRole.AccessibleDescriptionRole) for row in (0, 1)
    ]
    assert described == ["Comic Page", "Comic Panel"]
    # A panel stands in, so that it is seen where it belongs.
    left = [view.itemDelegate()._left(scene) for scene in model.scenes]
    assert left[0] == left[3] < left[1] == left[2]
    desk.page.go_to(desk.page.ids[3])
    desk.press(Key.Key_Escape)
    desk.does("scene.move_up")
    assert desk.rows == ["Page 2", "Page 1", "Panel 1", "Panel 2"]


@pytest.mark.parametrize("text", ["", "Rain.\n"])
def test_a_script_without_scenes_says_so(opens, text: str) -> None:
    desk = opens(text)
    nothing = desk.scenes.nothing
    assert (nothing.text(), nothing.isVisible(), desk.view.isVisible()) == (NOTHING, True, False)
    assert not desk.scenes.up.isVisible()
    desk.press(Key.Key_Escape)
    assert nothing.hasFocus()
    desk.press(Key.Key_Escape)
    desk.page.change_kind("scene_heading")
    desk.catch_up()
    assert (nothing.isVisible(), desk.view.isVisible(), len(desk.rows)) == (False, True, 1)
    # The last scene goes while the list has the keyboard.
    desk.press(Key.Key_Escape)
    assert desk.view.hasFocus()
    desk.does("edit.undo")
    assert nothing.isVisible() and desk.page.hasFocus()


def test_long_headings(opens) -> None:
    desk = opens(f"INT. {'word ' * 40}- DAY\n\nRain.\n\nINT. {'x' * 5_000}\n\nEXT. B\n")
    view, model = desk.view, desk.scenes.model
    rows = [view.visualRect(model.index(row)) for row in range(3)]
    assert rows[0].height() > 5 * rows[2].height() > 0
    assert len(desk.rows[1]) == MOST_SHOWN + 1 and desk.rows[1].endswith("…")
    assert rows[1].top() == rows[0].bottom() + 1 and rows[2].top() == rows[1].bottom() + 1
    # It is broken into lines anew when it changes.
    desk.page.selectAll()
    desk.type("INT. A")
    assert view.visualRect(model.index(0)).height() == rows[2].height()


# Going to a scene


def test_a_click_goes_to_the_scene_and_the_page_keeps_the_keyboard(desk: Desk) -> None:
    desk.click(2)
    assert desk.page.hasFocus() and desk.here == ARCHIVE
    desk.type("The ")
    assert desk.rows == [HUT, PIER, f"The {ARCHIVE}"]


def test_enter_goes_to_the_scene(desk: Desk) -> None:
    desk.press(Key.Key_Escape)
    assert desk.view.hasFocus() and desk.chosen == HUT
    desk.press(Key.Key_Down)
    assert (desk.here, desk.chosen) == (HUT, PIER)
    desk.press(Key.Key_Return)
    assert desk.page.hasFocus() and (desk.here, desk.chosen) == (PIER, PIER)
    # Whoever goes back without choosing leaves everything as it was.
    desk.press(Key.Key_Escape)
    desk.press(Key.Key_Down)
    desk.press(Key.Key_Escape)
    assert desk.page.hasFocus() and (desk.here, desk.chosen) == (PIER, PIER)


def test_where_escape_and_tab_go(desk: Desk) -> None:
    """The first message, or else the list, or else the line. Tab goes around all of them, and never
    onto the page, where it would be stuck."""
    window = desk.window
    lists = [desk.view, desk.scenes.up, desk.scenes.down, window.documents.view]
    # Nothing can be deleted while the script is on the page.
    order = [*lists, window.documents.new, window.title.field, window.line, window.count]
    desk.press(Key.Key_Escape)
    for widget in (*order, *order):
        assert widget.hasFocus()
        desk.press(Key.Key_Tab)
    desk.press(Key.Key_Escape)
    desk.program.messages.tell("a", "One", [("Fine", lambda: None)])
    desk.press(Key.Key_Escape)
    assert QApplication.focusWidget().text() == "One"
    desk.press(Key.Key_Tab)
    assert desk.button("Fine").hasFocus()
    desk.press(Key.Key_Tab)
    assert desk.view.hasFocus()


# Moving a scene

WHOLE = "INT. HUT - DAY\nRain.\nEXT. PIER - NIGHT\nWind.\nAct Two\nINT. ARCHIVE - DAY\nDust."
PIER_FIRST = "EXT. PIER - NIGHT\nWind.\nINT. HUT - DAY\nRain.\nAct Two\nINT. ARCHIVE - DAY\nDust."
HUT_LAST = "EXT. PIER - NIGHT\nWind.\nAct Two\nINT. ARCHIVE - DAY\nDust.\nINT. HUT - DAY\nRain."


def test_moving_with_the_keyboard(desk: Desk, said: list[str]) -> None:
    ids = dict(zip(desk.page.toPlainText().split("\n"), desk.page.ids, strict=True))
    desk.press(Key.Key_Escape)
    desk.does("scene.move_down")
    assert (desk.rows, desk.page.toPlainText()) == ([PIER, HUT, ARCHIVE], PIER_FIRST)
    assert desk.view.hasFocus() and desk.chosen == HUT  # So the same keys move it on.
    desk.does("scene.move_down")
    assert (desk.rows, desk.page.toPlainText()) == ([PIER, ARCHIVE, HUT], HUT_LAST)
    assert dict(zip(HUT_LAST.split("\n"), desk.page.ids, strict=True)) == ids
    assert said == [f"{HUT}, now 2 of 3", f"{HUT}, now 3 of 3"]
    desk.does("scene.move_down")  # There is nothing below it.
    assert desk.page.toPlainText() == HUT_LAST and len(said) == 2
    assert desk.program.live.part().labels()[0] == "Move Scene"
    # Undo and redo work here too, one scene at a time.
    desk.does("edit.undo")
    assert (desk.rows, desk.page.toPlainText()) == ([PIER, HUT, ARCHIVE], PIER_FIRST)
    desk.does("edit.undo")
    assert (desk.rows, desk.page.toPlainText()) == ([HUT, PIER, ARCHIVE], WHOLE)
    desk.does("edit.redo")
    desk.does("edit.redo")
    assert (desk.rows, desk.page.toPlainText()) == ([PIER, ARCHIVE, HUT], HUT_LAST)
    assert desk.view.hasFocus()
    desk.does("scene.move_up")
    assert desk.page.toPlainText() == PIER_FIRST.replace("Act Two\n", "", 1).replace(
        "INT. HUT - DAY\nRain.\n", "Act Two\nINT. HUT - DAY\nRain.\n"
    )


def test_moving_a_scene_that_nobody_writes_in(desk: Desk) -> None:
    """The keyboard stays with it, and the cursor where it is on the page."""
    desk.press(Key.Key_Escape)
    desk.press(Key.Key_Down)
    for way, rows in [
        ("scene.move_down", [HUT, ARCHIVE, PIER]),
        ("scene.move_up", [HUT, PIER, ARCHIVE]),
        ("scene.move_up", [PIER, HUT, ARCHIVE]),
    ]:
        desk.does(way)
        assert (desk.rows, desk.chosen, desk.here) == (rows, PIER, HUT)


def test_moving_with_the_buttons(desk: Desk) -> None:
    """They move the scene that is written in, and nobody has to drag anything."""
    desk.press(Key.Key_Down)
    QTest.mouseClick(desk.button("Move Down"), Qt.MouseButton.LeftButton)
    desk.catch_up()
    assert desk.page.hasFocus() and desk.page.toPlainText() == PIER_FIRST
    assert desk.here == HUT  # The cursor went along.
    desk.type("New ")
    assert "New Rain." in desk.page.toPlainText()
    QTest.mouseClick(desk.button("Move Up"), Qt.MouseButton.LeftButton)
    desk.catch_up()
    assert desk.rows == [HUT, PIER, ARCHIVE]


@pytest.mark.parametrize(
    ("row", "to", "down", "rows"),
    [
        (0, 2, 0.1, [PIER, HUT, ARCHIVE]),
        (0, 2, 0.9, [PIER, ARCHIVE, HUT]),
        (2, 0, 0.1, [ARCHIVE, HUT, PIER]),
        (2, 0, 0.9, [HUT, ARCHIVE, PIER]),
        (0, -1, 0, [PIER, ARCHIVE, HUT]),  # Below all rows.
        (1, 1, 0.9, None),
        (1, 0, 0.9, None),
        (1, 2, 0.1, None),
    ],
)
def test_moving_with_the_mouse(desk: Desk, row: int, to: int, down: float, rows) -> None:
    version = desk.program.part.version
    desk.drag(row, to, down)
    assert desk.rows == (rows or [HUT, PIER, ARCHIVE])
    assert desk.program.part.version == version + (rows is not None)
    assert desk.page.hasFocus() and desk.here == HUT  # Dragging goes to no other scene.
    assert desk.view.state() == desk.view.State.NoState


def test_a_drop_after_the_script_was_held_does_nothing(desk: Desk) -> None:
    """The window may begin to close while a scene is on its way."""
    position = desk.view.dropEvent

    def holds(event: QDropEvent) -> None:
        desk.program._hold()
        position(event)
        assert not event.isAccepted()

    desk.view.dropEvent = holds
    desk.drag(0, 2, 0.9)
    assert not desk.scenes.down.isEnabled() and desk.page.toPlainText() == WHOLE


def test_a_drop_from_elsewhere_is_nothing_to_the_list(desk: Desk) -> None:
    mime = QMimeData()
    mime.setText("words")
    mime.setData(FORMAT, desk.page.ids[0].encode())
    move = Qt.DropAction.MoveAction
    for kind in (QDragEnterEvent, QDropEvent):
        event = kind(QPointF(desk.at(2)), move, mime, Qt.MouseButton.LeftButton, Mod.NoModifier)
        desk.send(event)
        assert not event.isAccepted()
    assert desk.page.toPlainText() == WHOLE


def test_the_list_may_be_behind(desk: Desk) -> None:
    """It hears of an edit only after the page was painted, and may ask for what is gone."""
    pier = desk.page.ids[2]
    here = desk.page.ids[0], 0
    desk.program.part.change_kind([pier], "action", 0, here, here)
    desk.scenes.move_asked.emit(pier, "up")
    desk.scenes.move_asked.emit("0" * 32, "up")
    assert desk.page.toPlainText() == WHOLE


# When something is wrong


def test_nothing_is_moved_while_the_window_closes(desk: Desk) -> None:
    desk.press(Key.Key_Escape)
    desk.program._hold()
    desk.does("scene.move_down")
    assert desk.page.toPlainText() == WHOLE and not desk.scenes.down.isEnabled()
    desk.click(2)  # Looking is still possible.
    assert desk.here == ARCHIVE
    desk.program._let_go()
    desk.press(Key.Key_Escape)
    desk.does("scene.move_up")
    assert desk.rows == [HUT, ARCHIVE, PIER] and desk.scenes.up.isEnabled()


def test_the_core_stops_when_a_scene_is_moved(desk: Desk, monkeypatch: pytest.MonkeyPatch) -> None:
    def stopped(*_: object) -> None:
        refusal = CoreRefusal("The script core stopped.")
        refusal.reason = "stopped"
        raise refusal

    monkeypatch.setattr(desk.program.part, "move_scene", stopped)
    desk.press(Key.Key_Escape)
    desk.does("scene.move_down")
    assert desk.program.messages.text("stopped") == sentences.STOPPED
    assert desk.page.isReadOnly() and not desk.scenes.down.isEnabled()


def test_a_list_that_fails_goes_away_and_says_so(
    desk: Desk, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(desk.scenes.model, "follow", lambda *_: 1 / 0)
    desk.press(Key.Key_Escape)
    desk.does("scene.move_down")
    assert not desk.scenes.isVisible() and desk.page.hasFocus()
    assert desk.program.messages.text("scenes") == sentences.NO_SCENES
    desk.window.resize(1400, 900)
    assert not desk.scenes.isVisible()
    desk.type("Still ")
    assert desk.page.toPlainText().startswith("EXT. PIER - NIGHT")
    assert "Still " in desk.page.toPlainText()


def test_a_step_of_another_draft_is_told(desk: Desk, monkeypatch: pytest.MonkeyPatch) -> None:
    def other(_: int) -> None:
        refusal = CoreRefusal("That step also changed another draft. Open that one first.")
        refusal.reason = "other_draft"
        raise refusal

    monkeypatch.setattr(desk.program.part, "undo", other)
    desk.does("edit.undo")
    assert desk.program.messages.text("draft") == sentences.OTHER_DRAFT
    assert desk.page.toPlainText() == WHOLE and not desk.page.isReadOnly()


# How it looks


def test_the_page_comes_first_in_a_narrow_window(desk: Desk) -> None:
    whole = desk.page.whole_width()
    for width in range(1400, 380, -20):
        desk.window.resize(width, 700)
        QApplication.processEvents()
        assert desk.window.width() == width
        if desk.scenes.isVisible():
            assert desk.page.width() >= whole and not desk.page._look.narrow
        else:
            assert desk.page.width() >= width - 30
            assert desk.page.width() - desk.scenes.width() - 12 < whole
    assert not desk.scenes.isVisible()
    desk.press(Key.Key_Escape)
    assert desk.window.line.hasFocus()
    desk.press(Key.Key_Escape)
    desk.window.resize(1000, 700)
    QApplication.processEvents()
    assert desk.scenes.isVisible()
    # If the list goes while it has the keyboard, the page gets it.
    desk.press(Key.Key_Escape)
    assert desk.view.hasFocus()
    desk.window.resize(600, 700)
    QApplication.processEvents()
    assert desk.page.hasFocus()


def light(color: QColor) -> float:
    """The relative luminance of WCAG."""
    parts = [part / 255 for part in color.getRgb()[:3]]
    red, green, blue = [p / 12.92 if p <= 0.04045 else ((p + 0.055) / 1.055) ** 2.4 for p in parts]
    return 0.2126 * red + 0.7152 * green + 0.0722 * blue


def contrast(one: QColor, other: QColor) -> float:
    lighter, darker = sorted((light(one), light(other)), reverse=True)
    return (lighter + 0.05) / (darker + 0.05)


def test_rows_can_be_read_and_told_apart(desk: Desk) -> None:
    desk.press(Key.Key_Escape)
    desk.press(Key.Key_Down)
    picture = desk.view.viewport().grab().toImage()
    here, chosen, other = (desk.view.visualRect(desk.scenes.model.index(row)) for row in range(3))
    text, base = desk.view.palette().text().color(), desk.view.palette().base().color()
    tint = picture.pixelColor(here.right() - 3, here.top() + 3)
    line = picture.pixelColor(here.center().x(), here.top())
    assert tint != base and contrast(text, tint) >= 4.5 and contrast(line, base) >= 3
    # All around, and not only on one side.
    for x, y in [(here.left(), here.center().y()), (here.right(), here.center().y())]:
        assert picture.pixelColor(x, y) == line

    # The mark in front, which no other row has.
    def ink(row, left: int, right: int) -> int:
        return sum(
            contrast(picture.pixelColor(x, y), base) > 4.5
            for x in range(row.left() + left, row.left() + right)
            for y in range(row.top() + 3, row.bottom() - 3)
        )

    assert ink(here, 4, 17) > 5 and ink(other, 4, 17) == 0
    # The one with the keyboard has a frame of two pixels.
    middle = chosen.center().y()
    assert [picture.pixelColor(chosen.left() + x, middle) for x in (0, 1)] == [text, text]
    assert picture.pixelColor(other.left(), other.center().y()) == base
    for own in (desk.view, desk.scenes.title, desk.scenes.up, desk.scenes.nothing):
        assert own.fontInfo().pixelSize() >= 16


def ink_in(picture: QImage, row: QRect, ground: QColor, left: int) -> list[int]:
    """The lines of a row that have letters in them, counted from its upper edge. The frame and the
    mark do not count, which are to the left of the words."""
    return [
        y - row.top()
        for y in range(row.top() + 2, row.bottom() - 1)
        if any(
            contrast(picture.pixelColor(x, y), ground) > 2
            for x in range(row.left() + left, row.right() - 3)
        )
    ]


@pytest.mark.parametrize("pixels", [16, 20, 24, 32])
def test_a_row_is_as_high_as_what_stands_in_it(opens, pixels: int) -> None:
    """For headings of every length, so that some just fit and others just do not. In the last line
    there may be a single letter. The bold letters of the scene with the cursor are wider, and its
    row stays as it is all the same."""
    words = "I/E GAUGE HUT - NIGHT #6# THE LAMP TURNS OVER THE WATER AGAIN AND AGAIN"
    headings = [f"INT. {words[: n * 2]}Y" for n in range(1, len(words) // 2)]
    desk = opens("\n\n".join(headings))
    desk.window.resize(2_400, 1_200)
    desk.window.set_text_size(pixels * 100 // 16)
    QApplication.processEvents()
    assert desk.scenes.isVisible() and len(desk.rows) == len(headings)
    line = desk.view.fontMetrics().height()
    index, viewport = desk.scenes.model.index, desk.view.viewport()
    heights = [desk.view.visualRect(index(row)).height() for row in range(len(headings))]
    assert max(heights) >= 3 * line and min(heights) < 2 * line
    for row, scene in enumerate(desk.scenes.model.scenes):
        desk.view.scrollTo(index(row))
        seen = []
        for here in (None, scene.id):
            desk.scenes.model.mark(here)
            QApplication.processEvents()
            rect = desk.view.visualRect(index(row))
            assert rect.height() == heights[row] and rect.width() == viewport.width()
            picture = viewport.grab(rect).toImage()
            own = QRect(0, 0, rect.width(), rect.height())
            ground = picture.pixelColor(rect.width() - 3, 3)
            ink = ink_in(picture, own, ground, desk.view._painter._left(scene))
            # As much room above the letters as below, and none of them is cut off.
            assert line // 8 < ink[0] < line and line // 8 < rect.height() - ink[-1] < line, (
                scene.text,
                here,
                ink,
                rect.height(),
            )
            seen.append(len(scene.lines))
        assert seen[0] == seen[1] == round((rect.height() - 12) / line)


def test_headings_are_in_capitals_as_on_the_page(opens) -> None:
    """What is stored stays as it was typed."""
    lower, upper = opens("Int. hut - day\n\nRain."), opens("INT. HUT - DAY\n\nRain.")
    pictures = [own.view.viewport().grab().toImage() for own in (lower, upper)]
    assert pictures[0] == pictures[1]
    assert lower.rows == ["Int. hut - day"] and lower.page.toPlainText() == "Int. hut - day\nRain."
    # Nobody has typed this, so it does not look like a heading.
    empty = opens("")
    empty.does("line.scene_heading")
    [scene] = empty.scenes.model.scenes
    assert scene.shown == "Heading without a name" and not scene.is_in_capitals
    # A panel is no heading in capitals on the page, so it is none in the list.
    comic = opens("### PAGE ONE\n")
    assert not any(own.is_in_capitals for own in comic.scenes.model.scenes)


@pytest.mark.parametrize(("pixels", "width"), [(16, 500), (32, 1_600)])
def test_the_list_without_room_for_it(opens, pixels: int, width: int) -> None:
    desk = opens(f"{FILM}\n{'Dust falls.\n\n' * 60}")
    desk.window.set_text_size(pixels * 100 // 16)
    desk.window.resize(width, 900)
    QApplication.processEvents()
    assert not desk.scenes.isVisible() and desk.page.isVisible()
    desk.does("view.scenes")
    assert desk.view.hasFocus() and not desk.page.isVisible()
    assert desk.view.width() > width - 40  # It has the room of the page.
    desk.does("view.scenes")
    assert desk.view.hasFocus() and not desk.page.isVisible()
    desk.click(2)
    assert desk.page.hasFocus() and not desk.scenes.isVisible() and desk.here == ARCHIVE
    top = desk.page.cursorRect().top()
    assert 0 <= top < 3 * pixels  # The scene stands at the top.
    # A list that fails takes the keyboard back to the page. The documents are still there.
    desk.does("view.scenes")
    desk.window.take_away_scenes()
    assert desk.page.isVisible() and desk.page.hasFocus()
    desk.does("view.documents")
    assert desk.window.documents.view.hasFocus() and not desk.page.isVisible()
    assert not desk.scenes.isVisible()
    desk.press(Key.Key_Escape)
    desk.does("view.scenes")
    assert desk.page.hasFocus()


def test_the_last_scene_goes_while_the_list_stands_alone(opens) -> None:
    desk = opens("INT. HUT - DAY\n\nRain.")
    desk.window.resize(500, 900)
    desk.does("view.scenes")
    assert not desk.page.isVisible()
    desk.program.live.edit(
        "change_kind", desk.program.part.id, [desk.page.ids[0]], "action", 0, *desk.page.selected
    )
    desk.catch_up()
    assert desk.page.isVisible() and desk.page.hasFocus()


def test_what_a_screen_reader_finds(desk: Desk) -> None:
    view = QAccessible.queryAccessibleInterface(desk.view)
    assert view.text(QAccessible.Text.Name) == "Scenes"
    said = view.text(QAccessible.Text.Description)
    assert all(keys_as_text(f"scene.move_{way}") in said for way in ("up", "down"))
    rows = [view.child(row).text(QAccessible.Text.Name) for row in range(view.childCount())]
    assert rows == [f"{HUT}, the cursor is here", PIER, ARCHIVE]
