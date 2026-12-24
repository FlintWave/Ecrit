# SPDX-License-Identifier: GPL-3.0-or-later
"""The page is as wide as a script page and stands in the middle. A narrow window gets a narrow
look, and the mouse works beside the column as if it were at the nearest place in the text."""

from collections.abc import Callable
from itertools import pairwise

import pytest
from PySide6.QtCore import QEvent, QMimeData, QPoint, QPointF, Qt
from PySide6.QtGui import (
    QContextMenuEvent,
    QDragEnterEvent,
    QDragLeaveEvent,
    QDragMoveEvent,
    QDropEvent,
    QFont,
    QFontDatabase,
    QFontInfo,
    QMouseEvent,
    QTextBlock,
    QWheelEvent,
)
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication, QMenu

from ecrit.ui.page import ScriptPage

Mod = Qt.KeyboardModifier
Button = Qt.MouseButton
Action = Qt.DropAction

# How many letters fit in a line of each kind, and how far in from the left it starts.
WIDE = {
    "scene_heading": (0, 61),
    "action": (0, 61),
    "centered": (0, 61),
    "section_1": (0, 61),
    "synopsis": (0, 61),
    "note": (0, 61),
    "cut_text": (0, 61),
    "character": (20, 38),
    "parenthetical": (14, 26),
    "dialogue": (10, 35),
    "lyric": (10, 49),
    "transition": (0, 57),
}
SIZES = (100, 125, 150, 175, 200)


def resize(page: ScriptPage, width: int, height: int = 700) -> None:
    page.resize(width, height)
    QApplication.processEvents()


def set_size(page: ScriptPage, percent: int) -> None:
    font = page.font()
    font.setPixelSize(16 * percent // 100)
    page.setFont(font)
    QApplication.processEvents()


def letter(page: ScriptPage) -> float:
    return page.fontMetrics().horizontalAdvance("0" * 100) / 100


def row(page: ScriptPage, number: int) -> QTextBlock:
    return page.document().findBlockByNumber(number)


def line_lengths(block: QTextBlock) -> list[int]:
    layout = block.layout()
    return [layout.lineAt(n).textLength() for n in range(layout.lineCount())]


def beside(page: ScriptPage) -> tuple[int, int]:
    """The empty space left and right of the column."""
    inside, column = page.contentsRect(), page.viewport().geometry()
    bar = page.verticalScrollBar().parentWidget()
    return column.left() - inside.left(), bar.geometry().left() - column.right() - 1


def is_narrow(page: ScriptPage) -> bool:
    dialogue = next(
        row(page, n) for n in range(page.document().blockCount()) if "say" in row(page, n).text()
    )
    return dialogue.blockFormat().leftMargin() < 9 * letter(page)


SCRIPT = [
    ("action", "The lamp swings and nobody moves."),
    ("character", "Mara"),
    ("dialogue", "You say the last boat was at nine."),
    ("transition", "Cut to:"),
]


# The column


@pytest.mark.parametrize("percent", SIZES)
def test_letters_per_line_of_every_kind(open_page, percent: int) -> None:
    writer = open_page(*((kind, "a" * 200) for kind in WIDE))
    page = writer.page
    resize(page, 1600)
    set_size(page, percent)
    for number, (kind, (indent, most)) in enumerate(WIDE.items()):
        block = row(page, number)
        assert line_lengths(block)[0] == most, kind
        assert block.blockFormat().leftMargin() == pytest.approx(indent * letter(page), abs=1), kind
    writer.check_look()


@pytest.mark.parametrize("percent", SIZES)
def test_words_fill_a_line_to_the_last_letter(open_page, percent: int) -> None:
    full = {"action": 61, "dialogue": 35, "character": 38, "parenthetical": 26, "lyric": 49}
    writer = open_page(
        *((kind, "x" * 10 + " " + "y" * (most - 11)) for kind, most in full.items()),
        *((kind, "x" * 10 + " " + "y" * (most - 10)) for kind, most in full.items()),
    )
    resize(writer.page, 1600)
    set_size(writer.page, percent)
    lines = [row(writer.page, n).layout().lineCount() for n in range(10)]

    assert lines == [1] * 5 + [2] * 5


@pytest.mark.parametrize("percent", SIZES)
def test_a_full_line_of_slanted_letters_is_not_broken_early(open_page, percent: int) -> None:
    full = {"lyric": 49, "synopsis": 61, "note": 61}
    writer = open_page(*((kind, "f" * 200) for kind in full))
    resize(writer.page, 1600)
    set_size(writer.page, percent)

    assert [line_lengths(row(writer.page, n))[0] for n in range(3)] == list(full.values())


def test_a_transition_ends_four_letters_before_the_right_edge(open_page) -> None:
    writer = open_page(("action", "a" * 61), ("transition", "Cut to:"))
    resize(writer.page, 1200)
    edge = writer.page.viewport().width() - writer.page.document().documentMargin()
    end = row(writer.page, 1).layout().lineAt(0).naturalTextRect().right()

    assert edge - end == pytest.approx(4.5 * letter(writer.page), abs=letter(writer.page) / 2)


@pytest.mark.parametrize(("width", "percent"), [(900, 100), (1600, 100), (1601, 150), (1600, 200)])
def test_the_column_stands_in_the_middle(open_page, width: int, percent: int) -> None:
    page = open_page(*SCRIPT).page
    set_size(page, percent)
    resize(page, width)
    left, right = beside(page)

    assert abs(left - right) <= 1
    assert left > letter(page) / 2
    assert page.viewport().width() == pytest.approx(61.5 * letter(page) + 8, abs=letter(page) / 2)
    assert page.verticalScrollBar().parentWidget().geometry().right() >= width - 4


def test_the_input_method_is_told_where_the_cursor_is_in_the_window(open_page) -> None:
    page = open_page(*SCRIPT).page
    resize(page, 1400)
    told = page.inputMethodQuery(Qt.InputMethodQuery.ImCursorRectangle)
    there = page.cursorRect().translated(page.viewport().pos())

    assert told.left() == pytest.approx(there.left(), abs=1)


# The script font


@pytest.mark.parametrize("percent", SIZES)
def test_the_page_is_written_in_courier_prime(open_page, percent: int) -> None:
    page = open_page(*SCRIPT).page
    set_size(page, percent)
    used = QFontInfo(page.font())

    assert used.family() == "Courier Prime"
    assert used.pixelSize() == 16 * percent // 100
    assert letter(page) == pytest.approx(0.6 * used.pixelSize(), abs=0.02)


def test_a_computer_without_a_fixed_width_font_has_the_same_page(open_page, monkeypatch) -> None:
    proportional = QFont("serif")
    proportional.setPixelSize(16)
    monkeypatch.setattr(QFontDatabase, "systemFont", lambda _: QFont(proportional))
    writer = open_page(("action", "i" * 200), ("dialogue", "W" * 200))
    resize(writer.page, 1400)

    assert [line_lengths(row(writer.page, n))[0] for n in (0, 1)] == [61, 35]


def baselines(page: ScriptPage, number: int) -> list[float]:
    """How far down the page the letters of each line of a paragraph stand."""
    block = row(page, number)
    top = page.document().documentLayout().blockBoundingRect(block).top()
    layout = block.layout()
    lines = [layout.lineAt(n) for n in range(layout.lineCount())]
    return [top + line.y() + line.ascent() for line in lines]


@pytest.mark.parametrize("percent", SIZES)
def test_lines_stand_one_and_a_half_sizes_apart(open_page, percent: int) -> None:
    writer = open_page(
        ("action", "one\u2028two\u2028three " + "word " * 40),
        ("character", "Mara"),
        ("dialogue", "Yes.\u2028No."),
        ("action", "After."),
    )
    resize(writer.page, 1600)
    set_size(writer.page, percent)
    pitch = 1.5 * 16 * percent // 100
    lines = [y for number in range(4) for y in baselines(writer.page, number)]
    steps = [below - above for above, below in pairwise(lines)]
    long = len(baselines(writer.page, 0))
    # One line more between paragraphs, but none inside a speech.
    expected = [pitch] * (long - 1) + [2 * pitch, pitch, pitch, 2 * pitch]

    assert steps == pytest.approx(expected, abs=0.5)
    writer.check_look()


@pytest.mark.parametrize("percent", SIZES)
def test_every_line_is_inside_its_paragraph(open_page, percent: int) -> None:
    """Qt paints a changed paragraph anew only inside its own rectangle. What stands below it would
    be cut off at the end of the script, and would stay behind after erasing."""
    words = "gjpqy\u2028gjpqy 😀 日本\u2028gjpqy"
    writer = open_page(*((kind, words) for kind in WIDE), ("action", "gjpqy"))
    resize(writer.page, 1600)
    set_size(writer.page, percent)
    layout = writer.page.document().documentLayout()
    for number in range(len(WIDE) + 1):
        block = row(writer.page, number)
        lines = block.layout()
        lowest = max(lines.lineAt(n).rect().bottom() for n in range(lines.lineCount()))
        assert lowest <= layout.blockBoundingRect(block).height() + 0.5, number
        for above, below in pairwise(baselines(writer.page, number)):
            assert below - above >= 1.5 * 16 * percent // 100 - 0.5, number


# A narrow window


@pytest.mark.parametrize(("width", "percent"), [(600, 100), (400, 100), (900, 200), (500, 200)])
def test_a_narrow_window_cuts_nothing_off(open_page, width: int, percent: int) -> None:
    words = "The harbormaster reads the letter twice and says nothing at all. " * 3
    writer = open_page(*((kind, words) for kind in WIDE))
    page = writer.page
    set_size(page, percent)
    resize(page, width)

    assert beside(page) == (0, 0)
    assert page.horizontalScrollBar().maximum() == 0
    assert page.document().size().width() <= page.viewport().width()
    for number in range(len(WIDE)):
        layout = row(page, number).layout()
        for n in range(layout.lineCount()):
            line = layout.lineAt(n)
            assert layout.position().x() + line.naturalTextRect().right() <= page.viewport().width()
    writer.check_look()


def test_the_steps_shrink_in_a_narrow_window(open_page) -> None:
    writer = open_page(*((kind, "a" * 200) for kind in WIDE))
    page = writer.page
    resize(page, 500)
    whole = line_lengths(row(page, list(WIDE).index("action")))[0]
    for kind, most in (("dialogue", 6), ("character", 8), ("parenthetical", 10)):
        block = row(page, list(WIDE).index(kind))
        assert 0 < block.blockFormat().leftMargin() <= 8 * letter(page) + 1, kind
        assert line_lengths(block)[0] >= whole - most, kind


def test_changing_between_the_looks_both_ways(open_page, signals) -> None:
    writer = open_page(*SCRIPT)
    page = writer.page
    writer.type("x")
    writer.place(2, 4, 2, 12)
    before = writer.session.version, writer.session.labels(), writer.selection
    heard = signals(page, "changed")

    for width, narrow in ((500, True), (900, False), (450, True), (1400, False)):
        resize(page, width)
        assert is_narrow(page) == narrow, width
        assert (writer.session.version, writer.session.labels(), writer.selection) == before
        writer.check()
        writer.check_look()
    assert heard == []


def test_from_very_wide_to_narrow_in_one_step(open_page) -> None:
    """The empty space at the sides is then wider than the whole new window."""
    writer = open_page(*SCRIPT)
    for wide, narrow in ((2000, 450), (1600, 300)):
        resize(writer.page, wide)
        resize(writer.page, narrow)
        assert is_narrow(writer.page), narrow
        assert beside(writer.page) == (0, 0), narrow
        writer.check_look()


def test_a_composition_goes_on_when_the_look_changes(open_page, input_method) -> None:
    writer = open_page(*SCRIPT)
    writer.place(2, 0, 2, 3)
    input_method.compose(writer, "ni hao")
    version = writer.session.version

    for width in (500, 900):
        resize(writer.page, width)
        assert writer.composing == "ni hao"
        assert writer.session.version == version
        writer.check()
    input_method.commit()
    assert writer.texts[2].startswith("ni hao say")


def test_it_takes_more_room_to_go_wide_than_to_stay_wide(open_page) -> None:
    page = open_page(*SCRIPT).page
    width = 900
    while not is_narrow(page) and width > 300:
        width -= 1
        resize(page, width)
    narrow_at = width
    # A hand that wavers at this point does not change the look back and forth.
    for width in (narrow_at + 1, narrow_at, narrow_at + int(letter(page)), narrow_at):
        resize(page, width)
        assert is_narrow(page), width
    resize(page, narrow_at + int(4 * letter(page)))
    assert not is_narrow(page)
    resize(page, narrow_at + 1)
    assert not is_narrow(page)


def test_the_line_with_the_cursor_stays_where_it_is(open_page) -> None:
    words = "The harbormaster reads the letter twice and says nothing at all. " * 2
    writer = open_page(*[("dialogue", words)] * 80)
    page = writer.page
    writer.place(40, 0)
    page.ensureCursorVisible()
    top = page.cursorRect().top()

    for width in (500, 450, 900):
        resize(page, width)
        assert page.cursorRect().top() == pytest.approx(top, abs=2), width


def test_a_page_that_is_not_shown_yet_has_the_look_of_its_width(open_page) -> None:
    hidden = open_page(*SCRIPT, show=False).page
    assert not is_narrow(hidden)
    hidden.resize(500, 700)
    hidden.set_session(hidden.session)
    assert is_narrow(hidden)


# Resizing a wide window


def test_resizing_a_wide_window_lays_nothing_out_again(open_page) -> None:
    writer = open_page(*SCRIPT * 20)
    page = writer.page
    resize(page, 900)
    blocks = [row(page, n) for n in range(page.document().blockCount())]
    for block in blocks:
        block.layout().clearLayout()  # Qt gives a paragraph lines again only by laying it out.

    for width in (901, 950, 1300, 2000, 700, 900):
        resize(page, width, 600 + width % 7)
    assert not any(block.layout().lineCount() for block in blocks)
    resize(page, 500)
    assert all(block.layout().lineCount() for block in blocks)


# The mouse beside the column


def spot(page: ScriptPage, number: int, at: int, side: str) -> QPoint:
    """A point in the empty space, level with a place in the text, in the page's own coordinates."""
    cursor = page.textCursor()
    cursor.setPosition(row(page, number).position() + at)
    y = page.cursorRect(cursor).center().y() + page.viewport().y()
    column = page.viewport().geometry()
    return QPoint(column.left() // 2 if side == "left" else column.right() + 40, y)


def hover(widget, at: QPoint) -> None:
    """Moves the mouse with its button down. The one that got the press gets every move."""
    button = Button.LeftButton
    where, everywhere = QPointF(at), QPointF(widget.mapToGlobal(at))
    move = QEvent.Type.MouseMove
    event = QMouseEvent(move, where, everywhere, Button.NoButton, button, Mod.NoModifier)
    QApplication.sendEvent(widget, event)


@pytest.fixture
def wide(open_page) -> Callable:
    def start(*paras, height: int = 700):
        writer = open_page(*(paras or SCRIPT))
        resize(writer.page, 1400, height)
        return writer

    return start


@pytest.mark.parametrize(("side", "at"), [("left", 0), ("right", 34)])
@pytest.mark.parametrize("number", [1, 2])
def test_a_click_beside_a_line_goes_to_that_end_of_it(
    wide, number: int, side: str, at: int
) -> None:
    writer = wide()
    page = writer.page
    QTest.mouseClick(page, Button.LeftButton, Mod.NoModifier, spot(page, number, 0, side))
    writer.check()

    end = min(at, row(page, number).length() - 1)
    assert writer.selection == (number, end, number, end)


def test_a_drag_from_beside_the_column_across_it_selects(wide) -> None:
    writer = wide()
    page = writer.page
    start, end = spot(page, 0, 0, "left"), spot(page, 2, 0, "right")
    QTest.mousePress(page, Button.LeftButton, Mod.NoModifier, start)
    hover(page, end)
    QTest.mouseRelease(page, Button.LeftButton, Mod.NoModifier, end)
    writer.check()

    assert writer.selection == (0, 0, 2, 34)


def test_a_drag_out_of_the_column_selects_to_the_end_of_the_line(wide) -> None:
    writer = wide(*SCRIPT * 40)
    page = writer.page
    writer.place(2, 4)
    start = page.cursorRect().center()
    out = QPoint(-200, start.y())
    QTest.mousePress(page.viewport(), Button.LeftButton, Mod.NoModifier, start)
    hover(page.viewport(), out)
    QTest.qWait(400)  # Qt scrolls by itself while the mouse is outside, but only up and down.
    QTest.mouseRelease(page.viewport(), Button.LeftButton, Mod.NoModifier, out)
    writer.check()

    assert writer.selection == (2, 4, 2, 0)
    assert page.verticalScrollBar().value() == 0


def test_shift_and_a_click_beside_the_column_selects_up_to_there(wide) -> None:
    writer = wide()
    page = writer.page
    writer.place(0, 4)
    QTest.mouseClick(page, Button.LeftButton, Mod.ShiftModifier, spot(page, 2, 0, "right"))
    writer.check()

    assert writer.selection == (0, 4, 2, 34)


def test_a_press_beside_selected_words_does_not_drag_them(wide) -> None:
    writer = wide()
    page = writer.page
    writer.place(0, 0, 0, 33)
    page.carry = lambda _: pytest.fail("the words were picked up")
    start = spot(page, 0, 0, "left")
    QTest.mousePress(page, Button.LeftButton, Mod.NoModifier, start)
    hover(page, start + QPoint(60, 0))
    QTest.mouseRelease(page, Button.LeftButton, Mod.NoModifier, start + QPoint(60, 0))
    writer.check()


@pytest.mark.parametrize(("side", "words"), [("left", "XThe lamp"), ("right", "moves.X")])
def test_a_drop_beside_a_line_lands_at_that_end(wide, side: str, words: str) -> None:
    writer = wide()
    page = writer.page
    mime = QMimeData()
    mime.setText("X")
    at = spot(page, 0, 0, side)
    both = Action.CopyAction | Action.MoveAction
    assert page.acceptDrops()
    for kind in (QDragEnterEvent, QDragMoveEvent):
        event = kind(QPointF(at), both, mime, Button.LeftButton, Mod.NoModifier)
        event.setDropAction(Action.CopyAction)
        QApplication.sendEvent(page, event)
        assert event.isAccepted(), kind
    event = QDropEvent(QPointF(at), both, mime, Button.LeftButton, Mod.NoModifier)
    event.setDropAction(Action.CopyAction)
    QApplication.sendEvent(page, event)
    writer.check()

    assert event.isAccepted() and event.dropAction() == Action.CopyAction
    assert words in writer.texts[0]


class ProposesToMove(QDragEnterEvent):
    """A drag that starts in Écrit asks to move, not to copy. Only the desktop can make such an
    event, so this one says so."""

    def proposedAction(self) -> Qt.DropAction:
        return Action.MoveAction


def test_a_drag_that_asks_to_move_still_does_beside_the_column(wide) -> None:
    page = wide().page
    mime = QMimeData()
    mime.setText("X")
    at = QPointF(spot(page, 0, 0, "left"))
    both = Action.CopyAction | Action.MoveAction
    event = ProposesToMove(at, both, mime, Button.LeftButton, Mod.NoModifier)
    QApplication.sendEvent(page, event)

    assert event.isAccepted()
    assert event.dropAction() == Action.MoveAction
    QApplication.sendEvent(page, QDragLeaveEvent())


@pytest.mark.parametrize("side", ["left", "right"])
def test_the_wheel_scrolls_beside_the_column(wide, side: str) -> None:
    page = wide(*SCRIPT * 40).page
    at = spot(page, 0, 0, side)
    event = QWheelEvent(
        QPointF(at),
        QPointF(page.mapToGlobal(at)),
        QPoint(0, -120),
        QPoint(0, -120),
        Button.NoButton,
        Mod.NoModifier,
        Qt.ScrollPhase.NoScrollPhase,
        False,
    )
    QApplication.sendEvent(page, event)

    assert event.isAccepted()
    assert page.verticalScrollBar().value() > 0


class Watching(ScriptPage):
    """Notes what reaches Qt's handlers of the mouse. Offscreen there is no middle-click paste."""

    def __init__(self) -> None:
        self.released: list[tuple[Qt.MouseButton, QPointF]] = []
        super().__init__()

    def mouseReleaseEvent(self, event) -> None:
        self.released.append((event.button(), event.position()))
        super().mouseReleaseEvent(event)


def test_the_middle_button_beside_the_column_is_at_the_nearest_place(wide) -> None:
    writer = wide()
    page = Watching()
    page.set_session(writer.session)
    page.resize(1400, 700)
    page.show()
    QApplication.processEvents()
    at = spot(page, 0, 0, "right")
    QTest.mouseClick(page, Button.MiddleButton, Mod.NoModifier, at)

    [(button, where)] = page.released
    assert button == Button.MiddleButton
    assert where.x() == page.viewport().width() - 1
    assert where.y() == at.y() - page.viewport().y()
    page.close()
    page.deleteLater()


def test_the_menu_opens_beside_the_column(wide) -> None:
    page = wide().page
    at = spot(page, 0, 0, "left")
    reason = QContextMenuEvent.Reason.Mouse
    QApplication.sendEvent(page, QContextMenuEvent(reason, at, page.mapToGlobal(at)))
    menu = QApplication.activePopupWidget()

    assert isinstance(menu, QMenu)
    assert "Select All" in [action.text() for action in menu.actions()]
    menu.close()


def test_the_scroll_bar_is_not_part_of_the_text(wide) -> None:
    """It takes no drops, so Qt brings those to the page. They are not for the text."""
    writer = wide(*SCRIPT * 40)
    page = writer.page
    bar = page.verticalScrollBar()
    at = bar.mapTo(page, QPoint(bar.width() // 2, bar.height() // 2))
    mime = QMimeData()
    mime.setText("X")
    before = writer.paras
    both = Action.CopyAction | Action.MoveAction
    try:
        for kind in (QDragEnterEvent, QDragMoveEvent, QDropEvent):
            event = kind(QPointF(at), both, mime, Button.LeftButton, Mod.NoModifier)
            event.setAccepted(False)
            QApplication.sendEvent(page, event)
            assert not event.isAccepted(), kind
    finally:
        # A drag left hovering over a page that is then deleted crashes a later test.
        QApplication.sendEvent(page.viewport(), QDragLeaveEvent())
    writer.check()

    assert writer.paras == before
    assert bar.cursor().shape() == Qt.CursorShape.ArrowCursor


def test_a_click_beside_the_column_gives_the_page_the_keyboard(wide) -> None:
    page = wide().page
    page.clearFocus()
    QTest.mouseClick(page, Button.LeftButton, Mod.NoModifier, spot(page, 0, 0, "left"))

    assert page.hasFocus()


def test_what_the_text_does_not_want_is_not_offered_to_it_again(wide, monkeypatch) -> None:
    """Qt takes what the viewport ignores to the page. That is not from beside the column."""
    page = wide().page
    taken = []
    monkeypatch.setattr(page, "_begin", lambda: taken.append(True))
    mime = QMimeData()
    mime.setData("application/x-nothing-for-a-page", b"x")
    at = page.viewport().rect().center()
    both = Action.CopyAction | Action.MoveAction
    event = QDragEnterEvent(QPointF(at), both, mime, Button.LeftButton, Mod.NoModifier)
    QApplication.sendEvent(page.viewport(), event)

    assert not event.isAccepted()
    assert len(taken) == 1


def test_the_mouse_looks_like_text_beside_the_column(wide) -> None:
    assert wide().page.cursor().shape() == Qt.CursorShape.IBeamCursor
