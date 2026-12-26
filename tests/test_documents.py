# SPDX-License-Identifier: GPL-3.0-or-later
"""The title above the page and the plan documents beside it, in the window of the real program."""

import os
import random
from collections.abc import Iterator

import pytest
from PySide6.QtCore import QEvent, QPoint, Qt
from PySide6.QtGui import (
    QAccessible,
    QColor,
    QContextMenuEvent,
    QFont,
    QInputMethodEvent,
    QPalette,
)
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication, QWidget
from test_scenes import HUT, PIER, Desk, contrast, desk, opens

from ecrit._core import CoreRefusal
from ecrit.app import sentences
from ecrit.app.live import Change, LivePart
from ecrit.app.sentences import MOST_SHOWN
from ecrit.ui import title as title_module
from ecrit.ui.documents import NAMELESS, SCRIPT
from ecrit.ui.title import MOST_LINES, NOTHING, TitleField

__all__ = ["desk", "opens"]
Key, Mod = Qt.Key, Qt.KeyboardModifier


def field(desk: Desk) -> TitleField:
    return desk.window.title.field


def documents(desk: Desk) -> list[str]:
    model = desk.program.documents.model
    return [model.index(row).data() for row in range(model.rowCount())]


def makes(desk: Desk, title: str, *lines: str) -> str:
    """Makes a plan document with the keyboard."""
    desk.program.new_document()
    desk.type(title)
    desk.press(Key.Key_Return)
    for n, line in enumerate(lines):
        if n:
            desk.press(Key.Key_Return)
        desk.type(line)
    return desk.program.part.id


def compose(field: QWidget, letters: str, done: str = "") -> None:
    event = QInputMethodEvent(letters, [])
    event.setCommitString(done)
    QApplication.sendEvent(field, event)


@pytest.fixture
def titled(opens) -> Desk:
    desk = opens(f"Title: Low Water\n\n{HUT}\n\nRain.\n\n{PIER}\n\nWind.\n")
    desk.window.go_to_title()
    return desk


# The title


def test_what_is_typed_goes_to_the_core_at_once(titled: Desk) -> None:
    own, script = field(titled), titled.program.script
    titled.type("!")
    assert (own.text, script.title()) == ("Low Water!", "Low Water!")
    titled.press(Key.Key_Home)
    titled.type("A ")
    assert script.title() == "A Low Water!"
    # The cursor was moved in between, so these are two steps. The cursor stays at the change.
    titled.does("edit.undo")
    assert (own.text, own.textCursor().position()) == ("Low Water!", 0)
    titled.does("edit.undo")
    assert (own.text, own.textCursor().position()) == ("Low Water", 9)
    titled.does("edit.undo")
    assert own.text == "Low Water" and own.hasFocus()
    titled.press(Key.Key_Backspace)
    assert script.title() == "Low Wate"
    titled.does("edit.select_all")
    titled.press(Key.Key_Delete)
    assert (script.title(), own.text) == ("", "")
    assert script.labels()[0] == "Change Title"


def test_the_keys_of_the_title(titled: Desk) -> None:
    own, page = field(titled), titled.page
    before = page.toPlainText()
    titled.press(Key.Key_Return, Mod.ShiftModifier)
    titled.type("Two")
    assert titled.program.script.title() == "Low Water\nTwo"
    assert titled.window.windowTitle() == "Low Water Two (salt 0.fountain)"
    for key in (Key.Key_Return, Key.Key_Enter, Key.Key_Escape):
        own.setFocus()
        titled.press(key)
        assert page.hasFocus() and own.text == "Low Water\nTwo"
    own.setFocus()
    titled.press(Key.Key_Tab)
    assert titled.window.line.hasFocus()
    assert page.toPlainText() == before


def test_the_menu_edit_works_in_the_title(titled: Desk) -> None:
    own, clipboard = field(titled), QApplication.clipboard()
    run = titled.window._controls.run
    run("edit.select_all")
    assert own.has_selection and not titled.page.has_selection
    run("edit.copy")
    assert clipboard.text() == "Low Water"
    run("edit.cut")
    assert (titled.program.script.title(), clipboard.text()) == ("", "Low Water")
    # Only the words come in, and hard spaces stay what they are.
    clipboard.setText("One\nand\u00a0two")
    run("edit.paste")
    assert titled.program.script.title() == "One\nand\u00a0two" == own.text
    assert titled.program.script.labels()[0] == "Paste"
    run("edit.select_all")
    run("edit.delete")
    assert titled.program.script.title() == ""
    run("edit.undo")
    run("edit.undo")
    run("edit.undo")
    assert own.text == "Low Water"
    assert titled.page.toPlainText().startswith(HUT)


def test_undo_that_still_waits_is_called_off_by_a_letter_in_the_title(
    titled: Desk, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Or else it would take that letter back as soon as the history had been read."""

    def waits(_: int) -> None:
        refusal = CoreRefusal("The history is still being read.")
        refusal.reason = "not_yet"
        raise refusal

    with monkeypatch.context() as patched:
        patched.setattr(titled.program.part, "undo", waits)
        titled.does("edit.undo")
    titled.type("!")
    titled.page.look_again.emit()
    QApplication.processEvents()
    assert field(titled).text == "Low Water!"


def test_several_undos_that_wait_go_on_in_another_part(
    titled: Desk, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The first of them brings another part to the page, and the next one has to be read first."""
    program = titled.program
    titled.type("!")
    outline = makes(titled, "Outline", "One.")
    program.show_script()
    titled.type("a")
    program.show_part(outline)
    asked: list[str] = []

    def undo(own: LivePart, now: int) -> Change:
        asked.append(own.id)
        if len(asked) in (1, 3):
            refusal = CoreRefusal("The history is still being read.")
            refusal.reason = "not_yet"
            raise refusal
        return own._edit("undo", now)

    monkeypatch.setattr(LivePart, "undo", undo)
    titled.does("edit.undo")
    assert asked == [outline]
    titled.does("edit.undo")
    assert program.part.id == program.script.id and titled.page.words.startswith(HUT)
    assert program.live.part(outline).words() == "One."
    titled.page.look_again.emit()
    QApplication.processEvents()
    assert program.live.part(outline).words() == "" == titled.page.words


def test_composing_in_the_title(titled: Desk, monkeypatch: pytest.MonkeyPatch) -> None:
    own, script = field(titled), titled.program.script
    compose(own, "にほ")
    assert script.title() == own.text == "Low Water"
    compose(own, "", "日本")
    assert script.title() == own.text == "Low Water日本"
    # Whoever changes something elsewhere has it finished first.
    compose(own, "ご")

    asked: list[str] = []

    class Method:
        commit = staticmethod(lambda: compose(own, "", "語"))
        reset = staticmethod(lambda: (asked.append("reset"), compose(own, "")))

    class Application:
        inputMethod = staticmethod(Method)

    monkeypatch.setattr(title_module, "QGuiApplication", Application)
    titled.program.new_document()
    assert script.title() == "Low Water日本語"
    assert (own.text, titled.program.part.title(), asked) == ("", "", [])
    # One that does not finish has to give up, or it would go on in the title of something else.
    compose(own, "x")
    Method.commit = staticmethod(lambda: None)
    titled.program.show_script()
    assert asked == ["reset"]


def test_what_is_selected_in_the_title_stays_until_composing_is_finished(titled: Desk) -> None:
    """As on the page, so that giving up changes nothing."""
    own, script = field(titled), titled.program.script

    def marked() -> list[str]:
        return [mark.cursor.selectedText() for mark in own.extraSelections()]

    titled.does("edit.select_all")
    compose(own, "に")
    compose(own, "にほ")
    assert (own.text, script.title(), marked()) == ("Low Water", "Low Water", ["Low Water"])
    compose(own, "")  # The writer has pressed Escape.
    assert (own.text, script.title(), marked()) == ("Low Water", "Low Water", [])
    assert own.textCursor().selectedText() == "Low Water"
    # What is finished takes its place, also in several parts.
    compose(own, "に")
    compose(own, "ほ", "日")
    assert (own.text, script.title(), marked()) == ("日", "日", [])
    compose(own, "", "本")
    assert (own.text, script.title(), own.has_selection) == ("日本", "日本", False)
    titled.does("edit.undo")
    assert script.title() == own.text == "Low Water"
    # Whoever goes away in the middle of it has not finished it, and it is not to be seen any more.
    titled.does("edit.select_all")
    compose(own, "に")
    assert own.textCursor().block().layout().preeditAreaText() == "に"
    titled.page.setFocus()
    assert own.textCursor().block().layout().preeditAreaText() == ""
    assert (own.text, script.title(), marked()) == ("Low Water", "Low Water", [])


def test_a_letter_in_the_title_waits_for_what_is_pending_on_the_page(titled: Desk) -> None:
    """Something that Qt does by itself can have changed the page, and that came first."""
    page = titled.page
    page.strict = False
    cursor = page.textCursor()
    cursor.insertText("The ")
    titled.type("!")
    script = titled.program.script
    assert (script.words()[:8], script.title()) == ("The INT.", "Low Water!")
    titled.does("edit.undo")
    assert (page.words[:8], field(titled).text) == ("The INT.", "Low Water")


def test_a_title_that_the_core_did_not_take_stays_there(
    titled: Desk, monkeypatch: pytest.MonkeyPatch
) -> None:
    program, own = titled.program, field(titled)
    plan = makes(titled, "Outline", "One.")
    program.show_script()
    own.setFocus()

    def fails(*_: object) -> None:
        refusal = CoreRefusal("The script core stopped.")
        refusal.reason = "stopped"
        raise refusal

    monkeypatch.setattr(program.part, "set_title", fails)
    titled.type("!")
    assert program.messages.text("stopped") == sentences.STOPPED
    assert (own.text, own.can_write, program.script.title()) == ("Low Water!", False, "Low Water")
    # Nothing takes it away from there, and it is in what is copied.
    program.show_part(plan)
    assert own.text == "Low Water!" and program.part.id == program.script.id
    program.copy_everything()
    copied = QApplication.clipboard().text()
    assert copied == f"Low Water!\n\n{HUT}\nRain.\n{PIER}\nWind.\n\nOutline\n\nOne."


def test_a_title_can_have_any_length(titled: Desk) -> None:
    own = field(titled)
    one = own.height()
    bar = Qt.ScrollBarPolicy
    assert own.verticalScrollBarPolicy() == bar.ScrollBarAlwaysOff
    QApplication.clipboard().setText(" and Iron" * 20_000)
    titled.does("edit.paste")
    assert titled.program.script.title() == "Low Water" + " and Iron" * 20_000
    line = own.fontMetrics().lineSpacing()
    assert own.height() == one + (MOST_LINES - 1) * line
    assert own.verticalScrollBarPolicy() == bar.ScrollBarAlwaysOn
    assert own.cursorRect().bottom() <= own.viewport().height()
    assert len(titled.window.windowTitle()) < MOST_SHOWN + 30


@pytest.mark.parametrize("percent", [100, 200])
def test_an_empty_title_says_so(opens, percent: int) -> None:
    """In a wide window, and with large letters in one that is as narrow as it can be."""
    desk = opens("INT. HUT - DAY\n\nRain.\n")
    desk.window.set_text_size(percent)
    own, narrowest = field(desk), desk.window.minimumSizeHint().width()
    assert own.placeholderText() == NOTHING and own.text == ""
    own.setPlaceholderText("")
    assert desk.window.minimumSizeHint().width() == narrowest  # It needs no room for these words.
    own.setPlaceholderText(NOTHING)
    desk.window.resize(1_000 if percent == 100 else narrowest, 900)
    QApplication.processEvents()
    picture = own.grab().toImage()
    base = own.palette().base().color()
    # All of it is there, also where it needs more lines: none is cut off below.
    dark = {
        y
        for y in range(picture.height())
        for x in range(picture.width())
        if contrast(picture.pixelColor(x, y), base) > 3
    }
    assert dark and min(dark) >= 2 and max(dark) <= picture.height() - 3
    lines = own.height() // own.fontMetrics().lineSpacing()
    assert (lines > 1) == (percent == 200)
    grey = own.palette().color(QPalette.ColorRole.PlaceholderText)
    assert contrast(grey, base) >= 4.5


def test_the_line_around_the_title_can_be_seen(titled: Desk) -> None:
    row, own = titled.window.title, field(titled)
    ground = row.palette().window().color()

    def around() -> list[QColor]:
        """What stands next to the field, from outside to inside."""
        picture = row.grab().toImage()
        left, middle = own.x(), own.geometry().center().y()
        return [picture.pixelColor(x, middle) for x in (left - 2, left - 1)]

    with_keyboard = around()
    titled.page.setFocus()
    without = around()
    assert all(contrast(color, ground) > 10 for color in with_keyboard)
    assert contrast(without[0], ground) == 1 and contrast(without[1], ground) >= 3


def test_what_a_screen_reader_finds_there(titled: Desk) -> None:
    def name() -> str:
        return QAccessible.queryAccessibleInterface(field(titled)).text(QAccessible.Text.Name)

    assert name() == "Script title" == titled.window.title.name.text()
    makes(titled, "Outline")
    assert name() == "Document title" == titled.window.title.name.text()
    view = QAccessible.queryAccessibleInterface(titled.program.documents.view)
    assert view.text(QAccessible.Text.Name) == "Documents"
    rows = [view.child(row).text(QAccessible.Text.Name) for row in range(view.childCount())]
    assert rows == ["Script", "Outline, on the page now"]


def test_the_bar_of_the_window() -> None:
    says = sentences.window_title
    assert says("", "salt.fountain") == "salt.fountain" == says(" \n ", "salt.fountain")
    assert says("Low Water", "salt.fountain") == "Low Water (salt.fountain)"
    assert says("_**LOW**_\n _**WATER**_", "a.fountain") == "LOW WATER (a.fountain)"
    assert says("A [*]", "b[*].fountain") == "A [*][*] (b[*][*].fountain)"


# The list of documents


def test_documents_are_made_named_and_deleted(desk: Desk) -> None:
    program, page = desk.program, desk.page
    assert documents(desk) == [SCRIPT] and not program.documents.delete.isEnabled()
    outline = makes(desk, "Outline", "One.", "Two.")
    assert documents(desk) == [SCRIPT, "Outline"] and program.documents.delete.isEnabled()
    makes(desk, "", "Three.")
    assert documents(desk) == [SCRIPT, "Outline", NAMELESS]
    program.show_part(outline)
    assert page.toPlainText() == "One.\nTwo."
    program.delete_document()
    assert documents(desk) == [SCRIPT, NAMELESS]
    assert (program.part.id, page.toPlainText()) == (program.script.id, HUT_AND_ALL)
    desk.does("edit.undo")
    assert documents(desk) == [SCRIPT, "Outline", NAMELESS]
    assert (program.part.id, page.toPlainText()) == (outline, "One.\nTwo.")


HUT_AND_ALL = f"{HUT}\nRain.\n{PIER}\nWind.\nAct Two\nINT. ARCHIVE - DAY\nDust."


def test_a_document_that_undo_takes_away(desk: Desk) -> None:
    """The writer is back at the place where they were when they made it."""
    program, page = desk.program, desk.page
    page.go_to(page.ids[3])
    first = program.part.id
    program.new_document()
    assert field(desk).hasFocus()
    desk.does("edit.undo")
    assert (program.part.id, documents(desk)) == (first, [SCRIPT])
    # Whoever goes on typing does not change the title of the script.
    assert page.hasFocus() and page.selected[1] == (page.ids[3], 0)
    desk.does("edit.redo")
    assert documents(desk) == [SCRIPT, NAMELESS] and program.part.id != first
    # If it takes away one that is not on the page, the writer stays where they are.
    second = program.part.id
    program.new_document()
    program.show_part(second)
    desk.does("edit.undo")
    assert (program.part.id, documents(desk)) == (second, [SCRIPT, NAMELESS])


def test_undo_shows_the_place_that_it_changed(opens) -> None:
    """Also if that is in a part that is not on the page, where the writer had gone on elsewhere."""
    desk = opens("\n\n".join(f"Line {n}." for n in range(200)))
    program, page = desk.program, desk.page
    outline = makes(desk, "Outline", "One.")
    program.show_script()
    page.go_to(page.ids[150])
    desk.type("x")
    for step, line in (("edit.undo", "Line 150."), ("edit.redo", "xLine 150.")):
        page.go_to(page.ids[0])
        page.verticalScrollBar().setValue(0)
        program.show_part(outline)
        desk.does(step)
        assert program.part.id == program.script.id
        assert page.toPlainText().split("\n")[150] == line
        assert page.selected[1][0] == page.ids[150]
        assert 0 <= page.cursorRect().top() < page.viewport().height()


def test_each_part_is_found_as_it_was_left(opens) -> None:
    desk = opens("\n\n".join(f"Line {n}." for n in range(200)))
    program, page = desk.program, desk.page
    page.go_to(page.ids[120])
    desk.press(Key.Key_End, Mod.ShiftModifier)
    page.verticalScrollBar().setValue(page.verticalScrollBar().value() + 37)
    stood = page.selected, page.verticalScrollBar().value()
    outline = makes(desk, "Outline", "One.")
    program.show_script()
    assert (page.selected, page.verticalScrollBar().value()) == stood
    # Something above it goes, and the same lines are in view still.
    top = page.cursorRect().top()
    program.show_part(outline)
    here = outline, (page.ids[0], 0), (page.ids[0], 0)
    lines = [para for para, *_ in program.script.paragraphs()]
    delete = ("delete_paras", program.script.id, lines[:50])
    program.live.edit("run", [delete], "menu", 0, here, here)
    program.show_script()
    assert page.selected == stood[0] and page.cursorRect().top() == top
    # The line itself goes.
    program.show_part(outline)
    delete = ("delete_paras", program.script.id, lines[100:150])
    program.live.edit("run", [delete], "menu", 0, here, here)
    program.show_script()
    assert page.selected[1] == (page.ids[0], 0)


def test_the_list_is_as_high_as_its_rows(desk: Desk) -> None:
    view, window = desk.program.documents.view, desk.window
    bar = Qt.ScrollBarPolicy

    def heights() -> tuple[int, int]:
        QApplication.processEvents()
        rows = sum(view.visualRect(view.model().index(n)).height() for n in range(len(titles) + 1))
        return view.viewport().height(), rows

    titles: list[str] = []
    for n in range(20):
        titles.append(f"Notes {n}")
        makes(desk, titles[-1])
        high, rows = heights()
        if view.verticalScrollBarPolicy() == bar.ScrollBarAlwaysOff:
            assert high == rows <= window.height() / 4
            shown = n
        else:
            assert high < rows and rows + 2 * view.frameWidth() > window.height() // 4
    assert 0 < shown < 19
    assert view.visualRect(view.currentIndex()).bottom() <= view.viewport().height()
    assert desk.view.height() > window.height() / 4  # There is still room for the scenes.


def test_a_row_has_its_height_as_soon_as_the_list_is_wider(opens) -> None:
    desk = opens("INT. THE OLD HARBORMASTER'S OFFICE ABOVE THE PIER - NIGHT\n\nRain.\n\n" * 9)
    view = desk.view
    before = view.visualRect(desk.scenes.model.index(1)).top()
    desk.window.resize(700, 900)
    QApplication.processEvents()
    assert not view.isVisible()
    desk.window.go_to_scenes()
    QApplication.processEvents()  # Qt's own tenth of a second is not over yet.
    assert view.viewport().width() > 600
    assert view.visualRect(desk.scenes.model.index(1)).top() < before


def test_a_click_opens_a_document(desk: Desk) -> None:
    makes(desk, "Outline", "One.")
    view = desk.program.documents.view
    for row, words in ((0, HUT), (1, "One.")):
        at: QPoint = view.visualRect(view.model().index(row)).center()
        QTest.mouseClick(view.viewport(), Qt.MouseButton.LeftButton, pos=at)
        assert desk.page.toPlainText().startswith(words) and desk.page.hasFocus()


def test_whoever_leaves_the_list_leaves_no_other_row_chosen(desk: Desk) -> None:
    makes(desk, "Outline", "One.")
    desk.window.go_to_documents()
    view = desk.program.documents.view
    desk.press(Key.Key_Up)
    assert view.currentIndex().data() == SCRIPT
    desk.press(Key.Key_Escape)
    assert view.currentIndex().data() == "Outline" and desk.page.toPlainText() == "One."


def test_nothing_changes_while_the_history_is_closing(titled: Desk) -> None:
    program = titled.program
    makes(titled, "Outline", "One.")
    program._hold()
    assert not field(titled).can_write
    assert not program.documents.new.isEnabled() and not program.documents.delete.isEnabled()
    titled.window.go_to_title()
    titled.type("x")
    assert program.part.title() == "Outline"
    # Also for whoever looks at another document meanwhile.
    outline = program.part.id
    program.show_script()
    assert not titled.page.can_write and not field(titled).can_write
    titled.type("x")
    assert titled.page.toPlainText() == f"{HUT}\nRain.\n{PIER}\nWind."
    program.show_part(outline)
    titled.window.go_to_title()
    program._let_go()
    titled.type("x")
    assert program.part.title() == "Outlinex"
    assert program.documents.new.isEnabled() and program.documents.delete.isEnabled()


@pytest.fixture
def font_of_the_desktop(qapp: QApplication) -> Iterator[None]:
    """A desktop can have a font of its own for menus."""
    usual, small = qapp.font(), QFont(qapp.font())
    small.setPixelSize(11)
    qapp.setFont(small, "QMenu")
    yield
    qapp.setFont(usual)


@pytest.mark.usefixtures("font_of_the_desktop")
def test_a_right_click_on_the_title_opens_the_menu_of_the_window(titled: Desk) -> None:
    own = field(titled)
    titled.window.set_text_size(200)
    own.selectAll()
    at = own.viewport().rect().center()
    reason = QContextMenuEvent.Reason.Mouse
    event = QContextMenuEvent(reason, at, own.viewport().mapToGlobal(at))
    QApplication.sendEvent(own.viewport(), event)
    menu = QApplication.activePopupWidget()
    assert menu is not None
    entries = {entry.text().replace("&", ""): entry for entry in menu.actions()}
    assert menu.font().pixelSize() == 32
    entries["Copy"].trigger()
    menu.close()
    QApplication.sendPostedEvents(None, QEvent.Type.DeferredDelete)
    assert QApplication.clipboard().text() == "Low Water"


# Everything together

SEEDS = range(*(int(end) for end in os.environ.get("ECRIT_SEEDS", "1-13").split("-")))
"""As in `tests/page/test_random.py`."""


def whole(desk: Desk) -> dict[str, tuple[str, list]]:
    """The title and paragraphs of the script and of every plan document, from the core."""
    live = desk.program.live
    parts = [desk.program.script.id, *(own for own, _ in live.plan())]
    return {own: (live.title(own), live.part(own).paragraphs()) for own in parts}


def check(desk: Desk) -> None:
    """What is on the screen is what the core has."""
    program, page = desk.program, desk.page
    title, paras = whole(desk)[program.part.id]
    assert (field(desk).text, page.words) == (title, program.part.words())
    assert page.ids == [para for para, *_ in paras]
    assert documents(desk) == [
        SCRIPT,
        *(" ".join(name.split()) or NAMELESS for _, name in program.live.plan()),
    ]
    assert program.documents.model.here == program.part.id
    assert field(desk).can_write and page.can_write


@pytest.mark.parametrize("seed", SEEDS)
def test_whatever_a_writer_does_undo_and_redo_bring_it_all_back(opens, seed: int) -> None:
    desk, dice = opens(f"Title: Salt\n\n{HUT}\n\nRain.\n"), random.Random(seed)
    program, page = desk.program, desk.page
    letters = "ab é\u00a0😀"

    def go_somewhere() -> None:
        program.show_part(dice.choice(list(whole(desk))))

    def write() -> None:
        dice.choice([program.window.show_page, program.window.go_to_title])()
        desk.press(dice.choice([Key.Key_Home, Key.Key_End, Key.Key_Left, Key.Key_Up]))
        for letter in dice.choices(letters, k=3):
            if letter.isascii():
                QTest.keyClick(desk.window.windowHandle(), letter)
            else:  # QTest has no keys for these.
                compose(QApplication.focusWidget(), "", letter)

    def press() -> None:
        dice.choice([program.window.show_page, program.window.go_to_title])()
        desk.press(dice.choice([Key.Key_Backspace, Key.Key_Delete, Key.Key_Return]))

    def paste() -> None:
        dice.choice([program.window.show_page, program.window.go_to_title])()
        QApplication.clipboard().setText(
            dice.choice(["One\nTwo", "\n", " x ", "a\r\nb\tc\x00\x85d"])
        )
        program.window._controls.run("edit.paste")

    def delete() -> None:
        if program.part.id != program.script.id:
            program.delete_document()

    def undo(step: str = "edit.undo") -> None:
        before = whole(desk)
        desk.does(step)
        now = whole(desk)
        changed = {own for own in now if before.get(own) != now[own]}
        assert not changed or program.part.id in changed  # The writer sees what it did.

    def redo() -> None:
        undo("edit.redo")

    first = whole(desk)
    kinds = [go_somewhere, write, press, paste, program.new_document, delete, undo, redo]
    for _ in range(80):
        dice.choices(kinds, [4, 6, 3, 2, 2, 1, 4, 2])[0]()
        desk.catch_up()
        check(desk)
    last = whole(desk)
    states = [last]
    while program.live._core.labels()[0] is not None:
        undo()
        check(desk)
        states.append(whole(desk))
    assert states[-1] == first and len(states) > 10
    for before in reversed(states[:-1]):
        redo()
        check(desk)
        assert whole(desk) == before
    assert page.words == program.part.words()
