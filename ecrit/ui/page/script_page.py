# SPDX-License-Identifier: GPL-3.0-or-later
"""The page. It works out what the writer asked for, tells the core, and draws the answer.

The page never edits its own text. Qt's text widget has many ways to do so by itself, so each is
either taken over here or caught by `_watch`.
"""

from __future__ import annotations

import logging
import math
import os
import time
import unicodedata
from collections.abc import Callable, Iterable, Iterator
from contextlib import contextmanager
from typing import TYPE_CHECKING, NamedTuple, NoReturn

from PySide6.QtCore import (
    QDeadlineTimer,
    QEvent,
    QMimeData,
    QPoint,
    QPointF,
    QRect,
    Qt,
    QTimer,
    Signal,
)
from PySide6.QtGui import (
    QClipboard,
    QContextMenuEvent,
    QDrag,
    QDragEnterEvent,
    QDragLeaveEvent,
    QDragMoveEvent,
    QDropEvent,
    QFocusEvent,
    QGuiApplication,
    QInputMethodEvent,
    QKeyEvent,
    QKeySequence,
    QMouseEvent,
    QPaintEvent,
    QPalette,
    QResizeEvent,
    QTextBlock,
    QTextCursor,
    QTextDocument,
    QWheelEvent,
)
from PySide6.QtWidgets import QApplication, QTextEdit, QWidget

from ecrit._core import CoreRefusal
from ecrit.app.commands import is_pressed
from ecrit.app.trouble import TOLD
from ecrit.fonts import script_font
from ecrit.ui.guard import guarded
from ecrit.ui.kinds import name_of
from ecrit.ui.page.clipboard import FORMAT, Copied, clean, pack, plain_text, unpack
from ecrit.ui.page.drawing import Drawing
from ecrit.ui.page.look import Look, kind_of
from ecrit.ui.page.places import Places, text_of, units

if TYPE_CHECKING:
    from ecrit._core import Notice, Origin, Para, Place
    from ecrit.app.live import Change, LivePart

log = logging.getLogger(__name__)

_Action = Qt.DropAction
_Flag = Qt.TextInteractionFlag
_Key = QKeySequence.StandardKey
_Mod = Qt.KeyboardModifier
_Move = QTextCursor.MoveOperation
_Selection = QInputMethodEvent.AttributeType.Selection

_Event = QEvent.Type
_READING = _Flag.TextSelectableByMouse | _Flag.TextSelectableByKeyboard

_KEEP = QTextCursor.MoveMode.KeepAnchor
_LEFT = Qt.MouseButton.LeftButton
_LINE = "\u2028"
_BREAK = "\u2029"
# What the mouse does beside the column is passed on to the text.
_PRESSES = (_Event.MouseButtonPress, _Event.MouseButtonDblClick, _Event.Wheel, _Event.ContextMenu)
_DRAGS = (_Event.DragEnter, _Event.DragMove, _Event.Drop)
_POINTED = (*_PRESSES, *_DRAGS, _Event.MouseButtonRelease, _Event.MouseMove, _Event.DragLeave)
# These are commands of the window too, and the table says what their keys are.
_COMMANDS = ("undo", "redo", "cut", "copy", "paste")
_BREAKS = (
    (_Key.InsertParagraphSeparator, "_start_paragraph"),
    (_Key.InsertLineSeparator, "_start_line"),
)
_ERASERS = (
    (_Key.Delete, _Move.NextCharacter),
    (_Key.Backspace, _Move.PreviousCharacter),
    (_Key.DeleteEndOfWord, _Move.NextWord),
    (_Key.DeleteStartOfWord, _Move.PreviousWord),
    (_Key.DeleteEndOfLine, _Move.EndOfBlock),
    (_Key.DeleteCompleteLine, _Move.StartOfBlock),
)
# Only these keys are left to Qt. They move the cursor or select, and cannot change the text.
_PLACES = (
    *("NextChar", "PreviousChar", "NextWord", "PreviousWord", "NextLine", "PreviousLine"),
    *("StartOfLine", "EndOfLine", "StartOfBlock", "EndOfBlock", "StartOfDocument"),
    *("EndOfDocument", "NextPage", "PreviousPage"),
)
_MOVES = (
    *(getattr(_Key, f"MoveTo{place}") for place in _PLACES),
    *(getattr(_Key, f"Select{place}") for place in _PLACES),
    *(_Key.SelectAll, _Key.Deselect),
)


class PageDrift(RuntimeError):
    """The page and the core no longer hold the same script. This is always a bug."""


class _Left(NamedTuple):
    selected: tuple[Place, Place]
    first: Place
    """The first place that was in view, and how far below the upper edge its line was."""
    top: int


class _Dragged(NamedTuple):
    """What the mouse picked up on the page, and the script as it was then."""

    start: Place
    end: Place
    part: LivePart
    version: int


@guarded
class ScriptPage(QTextEdit):
    changed = Signal()
    """The core made an edit, and it has been drawn."""
    stopped = Signal()
    """The core has failed. The words can still be read and copied, but not changed."""
    tab_pressed = Signal()
    """Tab does nothing yet. The window says so, and how to leave the page."""
    stepped = Signal()
    """Something was undone or redone, and what of it is in this part has been drawn."""
    other_draft = Signal()
    """The step to undo or redo also changed a draft that is not open, so nothing was done."""
    moved_to = Signal(str)
    """The cursor is in the paragraph with this ID now, and was in another one before."""
    look_again = Signal()
    """The history has something new. A `History` gets `look_again.emit`, which any thread may call,
    and the page goes on with what had to wait for older steps."""
    menu_asked = Signal(QPoint)
    """The writer wants a menu at this place on the screen. Qt's own would act on the text."""
    key_painted = Signal(float)
    """A key press that changed something is on the screen, this many milliseconds later."""

    def __init__(self, parent: QWidget | None = None) -> None:
        # Qt sends events while it is being set up, so these have to be there first.
        self._look: Look | None = None
        self._part: LivePart | None = None
        self._left: dict[str, _Left] = {}
        """How each part stood when another one took its place."""
        super().__init__(parent)
        # The column has a width of its own, and the margins around the viewport put it in the
        # middle. So a wider or narrower window moves it, and no line has to be broken anew.
        self.setLineWrapMode(QTextEdit.LineWrapMode.FixedPixelWidth)
        self.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self.setAutoFillBackground(True)
        self.setBackgroundRole(QPalette.ColorRole.Base)  # Beside the column it is the same page.
        self.setCursor(Qt.CursorShape.IBeamCursor)
        self.verticalScrollBar().setCursor(Qt.CursorShape.ArrowCursor)
        self.clock: Callable[[], int] = lambda: time.monotonic_ns() // 1_000_000
        """Milliseconds. The core ends a step of typing after a pause."""
        self.carry: Callable[[QDrag], _Action] = _carry
        """Hands a drag to the desktop and says how it ended. Tests put something else here."""
        self.strict = os.environ.get("ECRIT_STRICT") == "1"

        self._places = Places(self.document())
        self._drawing = False
        self._asking = False
        """The core is making an edit for this page, which gets it as the answer."""
        self._stood = (0, 0)
        """Where the selection was when the core last heard of it, as Qt counts."""
        self._selected: tuple[Place, Place] = ("", 0), ("", 0)
        """The same as places. The anchor comes first and the cursor second."""
        self._outside: tuple[int, int] | None = None
        """What was changed without the core: from this position, up to this far from the end. If
        the core stops at such a change, this stays, and the IDs no longer match the blocks."""
        self._composing_in: str | None = None
        """The ID of the paragraph that shows unfinished text."""
        self._composing_over: tuple[Place, Place] | None = None
        """The selection that a composition will replace once it is finished."""
        self._showing = False
        self._is_held = False
        self._grabbed_at: QPoint | None = None
        """The mouse went down on the selection here, and may be about to drag it."""
        self._dragged: _Dragged | None = None
        self._landed_here = False
        self._second_click = (QDeadlineTimer(0), QPoint())
        self._pressed_at: int | None = None
        self._undos_waiting = 0
        """So often undo was asked for since it reached steps that are still being read."""
        self._kind = ""
        self._blank = QTextEdit()

        font = script_font()
        font.setPixelSize(16)
        self.setFont(font)
        self.setCursorWidth(2)
        # A scroll bar that appears makes the page narrower, and Qt lays out the whole script again.
        self.setVerticalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOn)
        self.setAcceptRichText(False)
        self.setUndoRedoEnabled(False)
        self.setReadOnly(True)
        # The way out is in the name, so that the description can be the line type alone.
        self.setAccessibleName("Script page, Escape to leave")
        self.document().contentsChange.connect(self._watch)
        self.cursorPositionChanged.connect(self._look_where)
        self.selectionChanged.connect(self._look_where)
        self.look_again.connect(self._go_on)

    # The script

    @property
    def part(self) -> LivePart | None:
        return self._part

    @property
    def ids(self) -> list[str]:
        """The ID of every paragraph, in the order of the blocks."""
        return self._places.ids

    @property
    def kind(self) -> str:
        """The kind of the first paragraph that is selected, or that has the cursor in it. This is
        the first of those that `change_kind` changes."""
        return kind_of(self._places.block(self._selected_rows()[0]))

    def set_part(self, part: LivePart) -> None:
        """Shows this script and lets the writer work on it. What is still pending is finished in
        the script that was shown before. That one is found again as it was left. Another page can
        show the same part, and each of them follows the other. `hold` goes on for a part of the
        same project.
        """
        if self._part is not None:
            if self._failure(self._part) is None:
                self._begin()
            else:
                self._drop_composing()
            self._leave()
            self._is_held = self._is_held and part.live is self._part.live
        self._part = part
        part.show_on(self)
        self._selected = ("", 0), ("", 0)
        self._outside = self._grabbed_at = self._pressed_at = None
        self._undos_waiting = 0
        self._fit_column()  # A page that was never shown has not heard of its size yet.
        with self._quietly():
            self.document().clear()
            self._draw_again((0, 0))
            self.moveCursor(_Move.Start)
        self._lay_out()
        if (left := self._left.get(part.id)) is not None:
            self._stand_as_before(left)
        self.setTextInteractionFlags(_READING if self._is_held else _Flag.TextEditorInteraction)
        self._remember()
        self._describe()
        if refusal := self._failure(part):
            self.refused(refusal)

    def _leave(self) -> None:
        if self._outside is None:
            first = self.cursorForPosition(QPoint(0, 0))
            place = self._places.at(first.position())
            top = self.cursorRect(first).top()
            self._left[self._part.id] = _Left(self._selected, place, top)

    def _stand_as_before(self, left: _Left) -> None:
        """A part can have changed while it was not on the page."""
        anchor, cursor = left.selected
        with self._quietly():
            if anchor[0] in self.ids and cursor[0] in self.ids:
                self._select(anchor, cursor)
        if left.first[0] in self.ids:
            first = self.textCursor()
            first.setPosition(self._places.position(left.first))
            bar = self.verticalScrollBar()
            bar.setValue(bar.value() + self.cursorRect(first).top() - left.top)

    def finish(self) -> None:
        """Gives the core all that is being written here, before an edit beside the page. Undo that
        still waits for the history is called off, as for an edit on the page."""
        self._begin()

    @property
    def is_behind(self) -> bool:
        """There are words here that a core which has failed did not take."""
        return self._outside is not None

    def hold(self) -> None:
        """Finishes what is being written, and takes no more edits until `let_go`. The words can
        still be read and copied."""
        if self._begin():
            self._is_held = True
            self.setTextInteractionFlags(_READING)
            self._describe()

    def let_go(self) -> None:
        """The writer goes on after `hold`."""
        if self._is_held:
            self._is_held = False
            self.setTextInteractionFlags(_Flag.TextEditorInteraction)
            self._describe()

    def _failure(self, part: LivePart) -> CoreRefusal | None:
        """Why a core no longer works, if so. It is asked for an edit that changes nothing. A core
        that works refuses that too, but for another reason."""
        place = part.paragraphs()[0][0], 0
        try:
            part.replace(place, place, "", "typing", self.clock(), place, place)
        except CoreRefusal as refusal:
            return None if refusal.reason == "nothing" else refusal
        return None

    def apply(self, change: Change) -> None:
        """Draws what the core did and selects what it says. Qt scrolls to the cursor by itself.
        Undo can change something far from it, and then the page scrolls there."""
        selection = change.selection
        if self._composing_in is not None:
            self._drop_composing()  # Not an edit of this page, which would have finished it.
        try:
            with self._quietly():
                with Drawing(self._places, self._look) as drawing:
                    drawing.follow(change.notices)
                if selection is not None:
                    self._select(*selection)
            if self.document().blockCount() != len(self.ids):
                raise PageDrift("The page has more or fewer paragraphs than the core.")
        except Exception:
            if self.strict:
                raise
            log.exception("An answer of the core could not be drawn. The page is drawn anew.")
            self._start_over(*(selection or self._selected))
        self._remember()
        if change.label is not None and drawing.row is not None:
            self._show_row(drawing.row)
        self.changed.emit()

    def follow(self, change: Change) -> None:
        """Draws what somebody else did to the script. The cursor and the selection stay at their
        words, also when these go to another place. What is in view stays where it is on the screen,
        and what is being composed goes on, unless the words that it stands for were changed."""
        if self._asking:
            return
        self._undos_waiting = 0  # It would take back what somebody else has just done.
        if self._outside is not None:
            log.error("The page was changed without the core, and cannot follow. It is drawn anew.")
            self._outside = None
            self._drop_composing()
            self._start_over(*self._selected)
            self._remember()
            self.changed.emit()
            return
        composing = self._lift_composing(change)
        held = self.textCursor()
        is_in_view = self.viewport().rect().intersects(self.cursorRect(held))
        if not is_in_view:
            held = self.cursorForPosition(QPoint(0, 0))
        top = self.cursorRect(held).top()
        self._draw_what_others_did(change)
        if composing is not None:
            self._go_on_composing(*composing)
        if is_in_view:
            held = self.textCursor()
        self._lay_out()
        bar = self.verticalScrollBar()
        bar.setValue(bar.value() + self.cursorRect(held).top() - top)
        self.changed.emit()

    def show_change(self, change: Change) -> None:
        """Shows where an edit was that this part has already. The page was not there for it."""
        if change.selection is not None:
            with self._quietly():
                self._select(*change.selection)
            self._remember()
        changed = _paras_in(change.notices)
        rows = [row for row, para in enumerate(self.ids) if para in changed]
        if rows:
            self._show_row(rows[0])

    def _draw_what_others_did(self, change: Change) -> None:
        anchor, cursor = self._selected
        run = self._run(anchor, cursor)
        is_moved = run and any(name == "paras_moved" for name, *_ in change.notices)
        backwards = self._stood[1] < self._stood[0]
        try:
            with self._quietly():
                with Drawing(self._places, self._look) as drawing:
                    # Words that are put in at either edge of a selection stay out of it.
                    drawing.carried = [
                        (anchor, anchor != cursor and not backwards),
                        (cursor, backwards),
                    ]
                    drawing.follow(change.notices)
                (anchor, _), (cursor, _) = drawing.carried
                if is_moved and self._run(anchor, cursor) != run:
                    # Other words lie between the two ends now, and the next letter would take them.
                    anchor = cursor
                self._select(anchor, cursor)
            if self.document().blockCount() != len(self.ids):
                raise PageDrift("The page has more or fewer paragraphs than the core.")
        except Exception:
            if self.strict:
                raise
            log.exception("What others did could not be drawn. The page is drawn anew.")
            self._start_over(anchor, cursor)
        self._remember()

    def _run(self, anchor: Place, cursor: Place) -> list[str]:
        """The paragraphs from one place to the other, or none if both are in the same one."""
        if anchor[0] == cursor[0]:
            return []
        first, last = sorted((self._places.row(anchor[0]), self._places.row(cursor[0])))
        return self.ids[first : last + 1]

    # What a writer can do

    def go_to(self, para: str) -> None:
        """Puts the cursor in front of a paragraph and shows it at the top."""
        if self._part is None or para not in self.ids:
            return
        self._begin()
        cursor = self.textCursor()
        cursor.setPosition(self._places.position((para, 0)))
        self.setTextCursor(cursor)
        block = self._places.block(self._places.row(para))
        top = self.document().documentLayout().blockBoundingRect(block).top()
        self.verticalScrollBar().setValue(int(top) - self.fontMetrics().height() // 2)

    @property
    def selected(self) -> tuple[Place, Place]:
        """The anchor and the cursor. An edit that is asked for beside the page needs them, because
        undo gives them back."""
        return self._selected

    @property
    def words(self) -> str:
        """All of them, as another program gets them."""
        return self.document().toRawText().replace(_BREAK, "\n").replace(_LINE, "\n")

    @property
    def rows(self) -> tuple[int, int]:
        """The first and the last paragraph with something selected in it."""
        return self._selected_rows()

    @property
    def can_write(self) -> bool:
        return self._part is not None and not self.isReadOnly()

    @property
    def has_selection(self) -> bool:
        return self.textCursor().hasSelection()

    @property
    def can_paste(self) -> bool:
        there = QGuiApplication.clipboard().mimeData()
        return there is not None and self.canInsertFromMimeData(there)

    def undo(self) -> None:
        self._undo(1 + self._undos_waiting)

    def _undo(self, times: int) -> None:
        if self._begin():
            self._undos_waiting, has_done = times, False
            while self._undos_waiting and self._ask("undo", self.clock()):
                self._undos_waiting, has_done = self._undos_waiting - 1, True
            if has_done:
                self._tell_stepped()

    def _tell_stepped(self) -> None:
        waiting = self._undos_waiting
        self.stepped.emit()  # Another part may be on the page after this.
        self._undos_waiting = waiting

    def _go_on(self) -> None:
        """Undoes what the writer has asked for and what had to be read first, unless they have gone
        on to something else."""
        if self._undos_waiting and self._composing_in is None:
            self._undo(self._undos_waiting)

    def redo(self) -> None:
        if self._begin() and self._ask("redo", self.clock()):
            self._tell_stepped()

    def copy(self) -> None:
        self.settle()
        if self.textCursor().hasSelection():
            QGuiApplication.clipboard().setMimeData(self._packed_selection())

    def cut(self) -> None:
        if self._begin() and self.textCursor().hasSelection():
            self.copy()
            self._erase_selection()

    def erase(self) -> None:
        """Takes out what is selected, as the entry Delete of a menu does."""
        if self._begin() and self.textCursor().hasSelection():
            self._erase_selection()

    def change_kind(self, kind: str) -> None:
        """Changes the kind of every paragraph that is at least partly selected."""
        if self._begin():
            first, last = self._selected_rows()
            self._ask("change_kind", self.ids[first : last + 1], kind, *self._now())

    def move_up(self) -> None:
        """Moves the selected paragraphs above the one before them."""
        if self._begin():
            first, last = self._selected_rows()
            if first > 0:
                after = self.ids[first - 2] if first > 1 else None
                self._ask("move", self.ids[first : last + 1], after, *self._now())

    def move_down(self) -> None:
        """Moves the selected paragraphs below the one after them."""
        if self._begin():
            first, last = self._selected_rows()
            if last + 1 < len(self.ids):
                after = self.ids[last + 1]
                self._ask("move", self.ids[first : last + 1], after, *self._now())

    def _erase_selection(self) -> None:
        self._remove(*self._selected, "menu")

    def _start_paragraph(self) -> None:
        if not self._begin():
            return
        start, end = self._selected
        if start != end:
            self._insert(start, end, "\n", "typing")
        else:
            self._ask("split", end, self.kind, *self._now())

    def _start_line(self) -> None:
        if self._begin():
            self._insert(*self._selected, _LINE, "typing")

    def _erase(self, reach: _Move) -> None:
        """Erases the selection, or as far as the cursor would move. The probe makes Qt decide what
        is a word, and what a person sees as one letter."""
        probe = self.textCursor()
        if not probe.hasSelection():
            if reach == _Move.StartOfBlock:
                probe.movePosition(reach)
                reach = _Move.EndOfBlock
            elif reach == _Move.EndOfBlock and probe.atBlockEnd():
                reach = _Move.NextCharacter
            probe.movePosition(reach, _KEEP)
        forward = probe.position() > probe.anchor()
        end = self._places.at(probe.position(), after=forward)
        self._remove(self._places.at(probe.anchor()), end, "typing")

    # Asking the core

    def _begin(self) -> bool:
        """Puts everything in order before an edit. False if there can be none."""
        self._undos_waiting = 0
        if self._part is None or self.isReadOnly():
            return False
        self._part.settle()
        self._catch_up()
        self._finish_composing()
        return not self.isReadOnly()

    def _catch_up(self) -> None:
        """Takes note of where Qt's cursor really is. For the middle mouse button, Qt moves it to
        the mouse and has the words put in before it says that it moved. What was being composed is
        finished first, with the cursor back where it was begun."""
        moved = self.textCursor()
        if (moved.anchor(), moved.position()) == self._stood:
            return
        if self._composing_in is not None:
            with self._quietly():
                back = self.textCursor()
                back.setPosition(self._stood[0])
                back.setPosition(self._stood[1], _KEEP)
                self.setTextCursor(back)
            self._finish_composing()
            with self._quietly():
                self.setTextCursor(moved)  # Qt kept it in its place while the words went in.
        self._look_where()

    def _now(self) -> tuple[int, Place, Place]:
        return self.clock(), *self._selected

    def _insert(self, start: Place, end: Place, text: str, origin: Origin) -> bool:
        """Puts text in, in place of what stands there. If nothing in it is usable, that stays."""
        text = clean(text)
        return bool(text) and self._ask("replace", start, end, text, origin, *self._now())

    def _remove(self, start: Place, end: Place, origin: Origin) -> bool:
        return self._ask("replace", start, end, "", origin, *self._now())

    def _ask(self, edit: str, *details: object) -> bool:
        """Has the core make an edit, and draws the answer. False if it did nothing."""
        self._asking = True
        try:
            change = getattr(self._part, edit)(*details)
        except CoreRefusal as refusal:
            self.refused(refusal)
            return False
        finally:
            self._asking = False
        self.apply(change)
        return True

    def refused(self, refusal: CoreRefusal) -> None:
        """The core has not made an edit that was asked for here or beside the page."""
        if refusal.reason == "not_yet":
            return  # The history says when it can go on.
        self._undos_waiting = 0
        if refusal.reason == "nothing":
            return
        if refusal.reason == "other_draft":
            self.other_draft.emit()
            return
        if refusal.reason == "stopped":
            log.error("The core has stopped.", exc_info=refusal, extra=TOLD)
            self._drop_composing()
            self.setTextInteractionFlags(_READING)
            self._describe()
            self.stopped.emit()
            return
        if self.strict:
            raise PageDrift("The core refused what the page asked for.") from refusal
        log.error("The core refused an edit. The page is drawn anew.", exc_info=refusal)
        self._start_over(*self._selected)
        self._remember()

    # The selection

    @contextmanager
    def _quietly(self) -> Iterator[None]:
        """What happens in here is the core's doing, and not the writer's."""
        before, self._drawing = self._drawing, True
        try:
            yield
        finally:
            self._drawing = before

    def _select(self, anchor: Place, cursor: Place) -> None:
        selection = self.textCursor()
        selection.setPosition(self._places.position(anchor))
        if cursor != anchor:
            selection.setPosition(self._places.position(cursor), _KEEP)
        self.setTextCursor(selection)

    def _look_where(self) -> None:
        """Qt says that the cursor or the selection may have changed. If the writer did that, what
        they type next is a new undo step."""
        if self._drawing or self._part is None or self._outside is not None:
            return
        cursor = self.textCursor()
        if (cursor.anchor(), cursor.position()) == self._stood:
            return
        if self._composing_in is not None and not self._showing:
            # Something jumped away from what was being composed. It is too late to finish it, since
            # it would land here, and Qt would erase what is selected here to make room.
            self._drop_composing()
        self._undos_waiting = 0
        self._remember()
        self._part.end_step()

    def _remember(self) -> None:
        """Takes note of the selection. Neither end may stand inside a letter, not even in a flag
        that came about because what stood between its halves was erased. The cursor goes on in the
        direction it came from."""
        cursor = self.textCursor()
        anchor, position = cursor.anchor(), cursor.position()
        end = self._places.beside(position, after=position > self._stood[1])
        start = end if anchor == position else self._places.beside(anchor, after=anchor > position)
        if (start, end) != (anchor, position):
            cursor.setPosition(start)
            cursor.setPosition(end, _KEEP)
            with self._quietly():
                self.setTextCursor(cursor)
        self._stood = start, end
        place = self._places.at(end)
        was_in = self._selected[1][0]
        self._selected = place if start == end else self._places.at(start), place
        if self.kind != self._kind:
            self._describe()
        if place[0] != was_in:
            self.moved_to.emit(place[0])

    def _describe(self) -> None:
        self._kind = self.kind
        if self._is_held:
            self.setAccessibleDescription("Typing is off for a moment.")
        elif self._part is not None and self.isReadOnly():
            self.setAccessibleDescription("Typing has stopped. The words can still be copied.")
        else:
            # Orca says nothing about a new description that is much like the last one.
            self.setAccessibleDescription(name_of(self._kind))

    def _selected_rows(self) -> tuple[int, int]:
        """The first and the last row with something selected in it."""
        cursor = self.textCursor()
        start, end = cursor.selectionStart(), cursor.selectionEnd()
        first = self.document().findBlock(start)
        last = self.document().findBlock(end)
        if last.position() == end and first != last:
            last = last.previous()  # Only the paragraph break above it is selected.
        return first.blockNumber(), last.blockNumber()

    def _show_row(self, row: int) -> None:
        """Scrolls as little as it takes to see a paragraph."""
        layout = self.document().documentLayout()
        block = layout.blockBoundingRect(self._places.block(min(row, len(self.ids) - 1)))
        bar = self.verticalScrollBar()
        page = self.viewport().height()
        if block.bottom() <= bar.value():
            bar.setValue(int(block.top()))
        elif block.top() >= bar.value() + page:
            bar.setValue(int(min(block.top(), block.bottom() - page)) + 1)

    # Keys

    def keyPressEvent(self, event: QKeyEvent) -> None:
        started = time.perf_counter_ns()
        if event.key() == Qt.Key.Key_Escape and self._is_composing():
            # The input method gets it first. If it comes this far, only the composing ends here,
            # and the window hears of the next one.
            QGuiApplication.inputMethod().reset()
            self._hide_composing()
            self._give_up_composing_over()
            event.accept()
            return
        if self._part is None or self.isReadOnly():
            super().keyPressEvent(event)
            return
        before = self._part.version, self._stood
        self._press(event)
        if before != (self._part.version, self._stood):
            self._pressed_at = self._pressed_at or started

    def _press(self, event: QKeyEvent) -> None:
        text, key = event.text(), event.key()
        if _is_typed(text, event.modifiers()):
            if self._begin():
                self._insert(*self._selected, text, "typing")
        elif key in (Qt.Key.Key_Tab, Qt.Key.Key_Backtab):
            self.tab_pressed.emit()
        elif command := next((name for keys, name in _BREAKS if event.matches(keys)), None):
            getattr(self, command)()
        elif command := next((own for own in _COMMANDS if is_pressed(f"edit.{own}", event)), None):
            both = _Mod.ControlModifier | _Mod.ShiftModifier
            clipboard = QGuiApplication.clipboard()
            if key == Qt.Key.Key_Insert and event.modifiers() == both:
                # On X11 this pastes what was selected last, like the middle mouse button.
                mode = QClipboard.Mode.Selection
                if clipboard.supportsSelection() and (mime := clipboard.mimeData(mode)):
                    self.insertFromMimeData(mime)
            else:
                getattr(self, command)()
        elif (reach := _reach(event)) is not None:
            if self._begin():
                self._erase(reach)
        elif any(event.matches(keys) for keys in _MOVES):
            if self._begin():
                super().keyPressEvent(event)
        else:
            event.ignore()
            return
        event.accept()

    def paintEvent(self, event: QPaintEvent) -> None:
        super().paintEvent(event)
        if self._pressed_at is not None:
            taken = time.perf_counter_ns() - self._pressed_at
            self._pressed_at = None
            self.key_painted.emit(taken / 1_000_000)
        if self._part is not None:
            self._part.painted()

    # Input methods

    def inputMethodEvent(self, event: QInputMethodEvent) -> None:
        """An input method shows what it is composing, and later sends the finished text. Only that
        goes to the core. A selection stays until then, so that giving up changes nothing."""
        started = time.perf_counter_ns()
        if self._part is None or self.isReadOnly():
            event.ignore()  # Qt would put finished text even into a page that is only for reading.
            return
        self._part.settle()
        if not self._is_composing():
            self._look_where()  # Qt may have moved the cursor without saying so.
        shows = bool(event.preeditString()) or self._is_composing()
        text, start, length = (
            event.commitString(),
            event.replacementStart(),
            event.replacementLength(),
        )
        if text or length:
            self._hide_composing()
            self._commit(text, start, length)
            event.setCommitString("")
            if self.isReadOnly():
                return
        marks = [mark for mark in event.attributes() if mark.type == _Selection]
        if marks:
            self._hide_composing()
            self._mark(marks[-1])
            # Qt would erase what is marked as soon as the next event comes, even one that gives up.
            others = [mark for mark in event.attributes() if mark.type != _Selection]
            event = QInputMethodEvent(event.preeditString(), others)
        if event.preeditString() and self.textCursor().hasSelection():
            self._composing_over = self._selected
            with self._quietly():
                cursor = self.textCursor()
                self._mark_composing_over(self._selected)
                # What is composed is shown behind the selection, or the marking would slip.
                cursor.setPosition(cursor.selectionEnd())
                self.setTextCursor(cursor)
            self._remember()
        self._show_composing(event)
        if not self._is_composing():
            self._give_up_composing_over()
        if shows or text or length:
            self._pressed_at = self._pressed_at or started

    def _mark(self, mark: QInputMethodEvent.Attribute) -> None:
        """Selects what the input method asks for, counted from the start of the paragraph."""
        cursor = self.textCursor()
        start = cursor.block().position() + mark.start
        cursor.setPosition(self._places.beside(start, after=False))
        cursor.setPosition(self._places.beside(start + mark.length, after=False), _KEEP)
        if (cursor.anchor(), cursor.position()) != self._stood:
            self._forget_composing_over()
            with self._quietly():
                self.setTextCursor(cursor)
            self._remember()
            self._part.end_step()

    def _composing_blocks(self) -> list[QTextBlock]:
        """The blocks that show unfinished text. They are looked up each time, because Qt forgets
        blocks when the page changes, and asking a forgotten one for anything crashes the app."""
        if self._composing_in is None:
            return []
        if self._outside is None:
            blocks = [self._places.block(self._places.row(self._composing_in))]
        else:
            blocks = self._blocks()  # The rows are not to be trusted now.
        return [block for block in blocks if block.layout().preeditAreaText()]

    def _is_composing(self) -> bool:
        return bool(self._composing_blocks())

    def _show_composing(self, event: QInputMethodEvent) -> None:
        """Lets Qt show unfinished text, which is not part of the document. The event must not hold
        any finished text, because Qt would put it in."""
        self._undos_waiting = 0
        self._showing = True
        try:
            super().inputMethodEvent(event)
        finally:
            self._showing = False
        row = self.textCursor().blockNumber()
        self._composing_in = self.ids[row] if event.preeditString() else None

    def _mark_composing_over(self, over: tuple[Place, Place]) -> None:
        """The selection that is to be replaced looks selected while something is composed."""
        cursor = self.textCursor()
        cursor.setPosition(self._places.position(over[0]))
        cursor.setPosition(self._places.position(over[1]), _KEEP)
        marked = QTextEdit.ExtraSelection()
        marked.cursor = cursor
        marked.format.setBackground(self.palette().highlight())
        marked.format.setForeground(self.palette().highlightedText())
        self.setExtraSelections([marked])

    def _hide_composing(self) -> None:
        """Takes unfinished text off the page, wherever the cursor is by now."""
        for block in self._composing_blocks():
            pen = QTextCursor(self.document())
            with self._quietly():
                pen.beginEditBlock()  # Qt draws the paragraph again when this ends.
                block.layout().setPreeditArea(-1, "")
                block.layout().clearFormats()
                pen.endEditBlock()
        self._composing_in = None

    def _lift_composing(self, change: Change) -> tuple[str, list, str] | None:
        """Takes unfinished text off the page while somebody else's edit is drawn. Gives what is
        needed to go on with it, or nothing if it has to end here: it was to replace a selection,
        and that is no longer what the writer selected."""
        if self._composing_in is None:
            return None
        over = self._composing_over
        if over is not None:
            selected = {over[0][0], over[1][0], *self._run(*over)}
            if not selected.isdisjoint(_paras_in(change.notices)):
                self._drop_composing()
                return None
        para = self._composing_in
        [layout] = [block.layout() for block in self._composing_blocks()]
        composing = layout.preeditAreaText(), layout.formats(), para
        self._hide_composing()
        return composing

    def _go_on_composing(self, text: str, formats: list, para: str) -> None:
        (here, at), over = self._selected[1], self._composing_over
        if here != para:
            QGuiApplication.inputMethod().reset()  # Its paragraph is gone.
            self._forget_composing_over()
            return
        layout = self._places.block(self._places.row(para)).layout()
        layout.setPreeditArea(at, text)
        layout.setFormats(formats)
        self._composing_in = para
        if over is not None:
            self._mark_composing_over(over)

    def _drop_composing(self) -> None:
        """Ends a composition that can no longer be finished."""
        if self._composing_in is not None:
            QGuiApplication.inputMethod().reset()
        self._hide_composing()
        self._forget_composing_over()

    def _forget_composing_over(self) -> tuple[Place, Place] | None:
        selection, self._composing_over = self._composing_over, None
        if selection is not None:
            self.setExtraSelections([])
        return selection

    def _give_up_composing_over(self) -> None:
        if selection := self._forget_composing_over():
            with self._quietly():
                self._select(*selection)
            self._remember()

    def _commit(self, text: str, start: int, length: int) -> None:
        """Puts in finished text. It replaces the selection, and the units from `start`, counted
        from the cursor, that the input method asks for."""
        at = self.textCursor().position()
        self._selected = self._forget_composing_over() or self._selected
        first, last = sorted(self._places.position(place) for place in self._selected)
        if start or length:
            size = self.document().characterCount() - 1
            wanted = max(0, min(at + start, size)), max(0, min(at + start + length, size))
            if first == last:
                first, last = wanted
            elif wanted[0] <= last and first <= wanted[1]:
                first, last = min(first, wanted[0]), max(last, wanted[1])
            else:
                # Somewhere else entirely. The selection goes first, as it does in Qt.
                if not self._remove(*self._selected, "input_method"):
                    return
                gone = last - first if wanted[0] >= last else 0
                first, last = wanted[0] - gone, wanted[1] - gone
        start, end = self._places.at(first), self._places.at(last, after=True)
        behind = max(0, self.textCursor().position() - self._places.position(end))
        if text:
            done = self._insert(start, end, text, "input_method")
        else:
            done = self._remove(start, end, "input_method")
        if done and behind:
            # A word before the cursor was put right. The cursor stays where the writer is.
            with self._quietly():
                cursor = self.textCursor()
                cursor.setPosition(cursor.position() + behind)
                self.setTextCursor(cursor)
            self._remember()

    def _finish_composing(self) -> None:
        """Has the input method finish. If it does not, what it was composing is dropped, as in
        every text field of Qt, and it is told so. Otherwise it would go on with the next key."""
        if self._is_composing():
            QGuiApplication.inputMethod().commit()
        if self._is_composing():
            QGuiApplication.inputMethod().reset()
        self._hide_composing()
        self._give_up_composing_over()

    def focusOutEvent(self, event: QFocusEvent) -> None:
        if self._part is not None:
            self._finish_composing()
        super().focusOutEvent(event)

    # The clipboard. Paste and the middle mouse button are Qt's own, and come through here.

    def createMimeDataFromSelection(self) -> QMimeData:
        """The selected words. On Linux, Qt asks for this whenever the selection changes, for the
        middle mouse button, so it has to be quick even when the whole script is selected."""
        # The clipboard may keep this until after Python has shut down, and then one made in Python
        # crashes the app on its way out. An empty text field makes one that is Qt's own.
        mime = QTextEdit.createMimeDataFromSelection(self._blank)
        words = self.textCursor().selectedText()
        mime.setText(words.replace(_BREAK, "\n").replace(_LINE, "\n"))
        return mime

    def _packed_selection(self) -> QMimeData:
        """The selected words, and for Écrit itself the paragraphs."""
        mime = self.createMimeDataFromSelection()
        if self._outside is None and (copied := self._selected_paras()):
            mime.setData(FORMAT, pack(copied))
        return mime

    def _selected_paras(self) -> Copied | None:
        """What is selected, paragraph by paragraph. A break at either edge is easily selected by
        accident, so it adds no empty paragraph."""
        cursor = self.textCursor()
        start, end = cursor.selectionStart(), cursor.selectionEnd()
        first, last = self.document().findBlock(start), self.document().findBlock(end)
        if not self.ids or start == end:
            return None
        lines = first != last
        if lines and start > first.position() and start == first.position() + first.length() - 1:
            first = first.next()
        if last.position() == end and first != last:
            last = last.previous()
        paras = []
        for row in range(first.blockNumber(), last.blockNumber() + 1):
            block = self._places.block(row)
            from_, to = block.position(), block.position() + block.length() - 1
            cursor.setPosition(max(start, from_))
            cursor.setPosition(min(end, to), _KEEP)
            is_whole = start <= from_ and to <= end
            para = self.ids[row] if is_whole else None
            paras.append((para, kind_of(block), cursor.selectedText()))
        if len(paras) == 1 and paras[0][0] is None and not paras[0][2]:
            return None  # Only a paragraph break. That is no paragraph, and plain text has it too.
        return Copied(paras, lines)

    def canInsertFromMimeData(self, source: QMimeData) -> bool:
        return source.hasFormat("text/plain") or source.hasHtml()

    def insertFromMimeData(self, source: QMimeData) -> None:
        if not self._begin():
            return
        cursor = self.textCursor()
        start = self._places.at(cursor.selectionStart())
        end = self._places.at(cursor.selectionEnd())
        # The words of one paragraph become a paragraph only where nothing else is left of a line.
        is_own_line = start[1] == 0 and end[1] == self._length(end[0])
        self._bring_in(*self._selected, source, "paste", is_own_line)

    def _bring_in(
        self, start: Place, end: Place, source: QMimeData, origin: Origin, is_own_line: bool
    ) -> bool:
        """Puts in what comes from the clipboard or was dropped, as paragraphs or as words."""
        copied = unpack(source)
        if copied is None:
            # From another program. The core sees whether it has the shape of a script.
            text = clean(plain_text(source))
            return bool(text) and self._ask("paste", start, end, text, origin, *self._now())
        if not (copied.lines or (is_own_line and copied.is_whole)):
            return self._insert(start, end, copied.words, origin)
        if start != end and not copied.has_words():
            return False  # Nothing usable came, so what is selected stays.
        return self._ask("insert_paras", start, end, copied.paras, origin, *self._now())

    def _length(self, para: str) -> int:
        return self._places.block(self._places.row(para)).length() - 1

    # The mouse, and dragging. Qt would erase text that was dragged away by itself, so a press on
    # the selection never reaches Qt. The page starts the drag and cleans up after it.

    def mousePressEvent(self, event: QMouseEvent) -> None:
        at = event.position().toPoint()
        timer, where = self._second_click
        near = (at - where).manhattanLength() < QApplication.startDragDistance()
        is_third_click = near and not timer.hasExpired()
        self.settle()
        if (
            event.button() == _LEFT
            and event.modifiers() != _Mod.ShiftModifier
            and self._part is not None
            and not self.isReadOnly()
            and not is_third_click
            and self._is_on_selection(at)
        ):
            self._grabbed_at = at
            event.accept()
            return
        super().mousePressEvent(event)
        if not self._is_composing():
            # Qt ends a composition when the writer clicks elsewhere. That place counts from now on.
            self._forget_composing_over()

    def mouseMoveEvent(self, event: QMouseEvent) -> None:
        if self._grabbed_at is None:
            # Qt goes on scrolling while the mouse is outside, so beside the column does not count.
            super().mouseMoveEvent(_moved(event, self.viewport().rect()))
        elif not event.buttons() & _LEFT:
            self._grabbed_at = None
        else:
            way = event.position().toPoint() - self._grabbed_at
            if way.manhattanLength() >= QApplication.startDragDistance():
                self._grabbed_at = None
                self._drag_selection()

    def mouseReleaseEvent(self, event: QMouseEvent) -> None:
        if self._grabbed_at is not None and event.button() == _LEFT:
            self._grabbed_at = None
            self.setTextCursor(self.cursorForPosition(event.position().toPoint()))
        super().mouseReleaseEvent(event)

    def mouseDoubleClickEvent(self, event: QMouseEvent) -> None:
        super().mouseDoubleClickEvent(event)
        # Qt waits for a third click too. This has to give up first, or Qt would get a press on the
        # selection as an ordinary one, and drag the text in its own way.
        wait = max(0, QApplication.doubleClickInterval() - 50)
        self._second_click = QDeadlineTimer(wait), event.position().toPoint()

    def _is_on_selection(self, at: QPoint) -> bool:
        cursor = self.textCursor()
        across, down = self.horizontalScrollBar().value(), self.verticalScrollBar().value()
        exact = Qt.HitTestAccuracy.ExactHit
        hit = self.document().documentLayout().hitTest(QPointF(at + QPoint(across, down)), exact)
        return cursor.hasSelection() and cursor.selectionStart() <= hit <= cursor.selectionEnd()

    def _drag_selection(self) -> None:
        if not self._begin():
            return
        self._dragged = _Dragged(*self._selected, self._part, self._part.version)
        self._landed_here = False
        drag = QDrag(self.viewport())
        drag.setMimeData(self._packed_selection())
        try:
            action = self.carry(drag)
        finally:
            dragged, self._dragged = self._dragged, None
        if action != _Action.MoveAction or self._landed_here or not self._begin():
            return
        if self._is_as_when(dragged):
            self._remove(dragged.start, dragged.end, "drop")
        else:
            log.warning("The script changed while text was dragged out of it, so the text stays.")

    def _is_as_when(self, dragged: _Dragged) -> bool:
        """Whether the places in what is dragged still mean the same words."""
        return self._part is dragged.part and self._part.version == dragged.version

    def dragEnterEvent(self, event: QDragEnterEvent) -> None:
        self._begin()  # Qt cannot tell where the mouse is while unfinished text is shown.
        super().dragEnterEvent(event)

    def dropEvent(self, event: QDropEvent) -> None:
        # Takes away the mark that showed where the text would go.
        super().dragLeaveEvent(QDragLeaveEvent())
        is_ours = self._dragged is not None
        self._landed_here = is_ours
        if not self.canInsertFromMimeData(event.mimeData()) or not self._begin():
            event.ignore()
            return
        if is_ours and not self._is_as_when(self._dragged):
            log.warning("The script changed while text was dragged in it, so nothing is moved.")
            event.setDropAction(_Action.IgnoreAction)
            event.ignore()
            return
        to = self._places.at(self.cursorForPosition(event.position().toPoint()).position())
        if is_ours and event.dropAction() == _Action.MoveAction:
            start, end = self._dragged.start, self._dragged.end
            done = self._ask("move_range", start, end, to, *self._now())
        else:
            # As when they are moved, the words of one paragraph stay words among others.
            among_words = 0 < to[1] < self._length(to[0])
            done = self._bring_in(to, to, event.mimeData(), "drop", not among_words)
        if done or is_ours:
            event.accept()
        else:
            # The other program must not erase words that never arrived.
            event.setDropAction(_Action.IgnoreAction)
            event.ignore()

    # The menu

    def contextMenuEvent(self, event: QContextMenuEvent) -> None:
        self.menu_asked.emit(event.globalPos())

    # The guard

    def setDocument(self, document: QTextDocument) -> NoReturn:
        raise TypeError("A page keeps its document. Use set_part to show another script.")

    def _watch(self, position: int, _: int, added: int) -> None:
        """Qt says that the page changed. If the core did not do that, it has to be told."""
        if self._drawing or self._part is None:
            return
        if self._outside is None and self._is_in_step(position, position + added):
            return
        rest = max(0, self.document().characterCount() - position - added)
        if self._outside is not None:
            position, rest = min(position, self._outside[0]), min(rest, self._outside[1])
        self._outside = position, rest
        if self.strict:
            raise PageDrift("Something changed the page without the core.")
        # Whoever is changing the page may not be done, so this waits until they are.
        QTimer.singleShot(0, self, self.settle)

    def _is_in_step(self, start: int, end: int) -> bool:
        """Whether the page still holds the core's script between two positions. Qt also reports a
        change when only text that is being composed was drawn.

        The last paragraph to look at is the one that holds the first letter behind the change, even
        if it starts there: the change may have taken away what stood in front of that letter. Those
        after it, and the breaks before them, are untouched. So with as many paragraphs as before,
        they are the same ones."""
        document = self.document()
        if document.blockCount() != len(self.ids):
            return False
        core = None if self._showing else self._part.paragraphs()
        block = document.findBlock(start)
        while block.isValid():
            row = block.blockNumber()
            if core is None:
                same = text_of(block) == self._part.text(self.ids[row])
            else:
                _, kind, text = core[row]
                same = text_of(block) == text and self._look.fits(block, kind)
            if not same:
                return False
            block = block.next()
            if block.position() > end:
                break
        return True

    def settle(self) -> None:
        """Gives the core what something else wrote on the page, and draws its answer."""
        if self._outside is None:
            return
        if self.strict:
            raise PageDrift("Something changed the page without the core.")
        if self.isReadOnly():
            return  # No core takes the words any more, but they can be copied from the page.
        if self._composing_in is not None:
            self._drop_composing()
        changed, self._outside = self._outside, None
        log.warning("Something changed the page without the core. The change is kept.")
        core = _BREAK.join(text for _, _, text in self._part.paragraphs())
        page = _BREAK.join(block.text() for block in self._blocks())
        same = _same(core, page)
        rest = _same(core[same:][::-1], page[same:][::-1])
        cursor = self.textCursor()
        stood = cursor.anchor(), cursor.position()
        if core != page:
            start = self._place_after(core[:same])
            end = self._place_after(core[: len(core) - rest])
            self._part.end_step()
            text = clean(page[same : len(page) - rest])
            self._asking = True
            try:
                self._part.replace(start, end, text, "typing", *self._now())
            except CoreRefusal as refusal:
                self.refused(refusal)
                if self.isReadOnly():
                    self._outside = changed
                    return
            finally:
                self._asking = False
            self._part.end_step()
        with self._quietly():
            self._draw_again(changed)
            cursor = self.textCursor()
            cursor.setPosition(self._places.beside(stood[0], after=False))
            cursor.setPosition(self._places.beside(stood[1], after=False), _KEEP)
            self.setTextCursor(cursor)
        self._remember()
        self.changed.emit()

    def _place_after(self, text: str) -> Place:
        """The place where this much of the script ends."""
        line = text.rpartition(_BREAK)[2]
        return self.ids[text.count(_BREAK)], units(line)

    def _blocks(self) -> Iterator[QTextBlock]:
        block = self.document().begin()
        while block.isValid():
            yield block
            block = block.next()

    def _draw_again(self, changed: tuple[int, int]) -> None:
        """Puts right every paragraph that differs from the core's. `changed` says where the look
        may be wrong too: from a position, up to a distance from the end."""
        document = self.document()
        paras: list[Para] = self._part.paragraphs()
        if document.rootFrame().childFrames():
            document.clear()  # Tables and frames cannot be taken out piece by piece.
        rows = [(kind_of(block), text_of(block)) for block in self._blocks()]
        wanted = [(kind, text) for _, kind, text in paras]
        top = _same(rows, wanted)
        bottom = _same(rows[top:][::-1], wanted[top:][::-1])
        first = document.findBlock(changed[0]).blockNumber()
        last = document.findBlock(max(0, document.characterCount() - 1 - changed[1]))
        below = len(rows) - 1 - last.blockNumber()
        self.ids[:] = [""] * len(rows)
        with Drawing(self._places, self._look) as drawing:
            if new := paras[top : len(paras) - bottom]:
                drawing.put(top, new)
            if old := len(rows) - bottom - top:
                drawing.drop(top + len(new), old)
            self.ids[:] = [para for para, _, _ in paras]
            for row in range(max(0, first - 1), min(len(paras), len(paras) - below + 1)):
                block = self._places.block(row)
                if not self._look.fits(block, paras[row][1]):
                    drawing.dress(block, paras[row][1])

    def _start_over(self, anchor: Place, cursor: Place) -> None:
        """Draws the whole page from the core, for when it cannot be trusted."""
        with self._quietly():
            self.document().clear()
            self._draw_again((0, 0))
            if anchor[0] in self.ids and cursor[0] in self.ids:
                self._select(anchor, cursor)

    # The window around the page

    def changeEvent(self, event: QEvent) -> None:
        if event.type() != QEvent.Type.FontChange:
            super().changeEvent(event)
            return
        with self._holding_the_place():
            super().changeEvent(event)
            look = Look(self.font())
            if self._is_too_narrow(look, was_narrow=False):
                look = Look(self.font(), narrow=True)
            self._dress_in(look)
            self._set_column()

    def event(self, event: QEvent) -> bool:
        kind = event.type()
        if kind == _Event.ShortcutOverride and self.can_write and _is_for_page(event):
            # Qt asks this before it looks for a command with these keys. Whatever writes, erases or
            # moves the cursor belongs to the page.
            event.accept()
            return True
        if kind in _POINTED and self._is_beside_the_text(event):
            return self._pass_to_the_text(event)
        done = super().event(event)
        if kind == _Event.Resize and self._look is not None:
            self._fit_column()
        return done

    # The column

    def _room(self) -> int:
        """How wide the text could be, from one side of the frame to the scroll bar. The margins are
        taken away to measure it, because those of a wider window can be wider than this one. That
        also has Qt place the viewport of a page that is not shown yet."""
        self.setViewportMargins(0, 0, 0, 0)
        return self.viewport().width()

    def _is_too_narrow(self, look: Look, *, was_narrow: bool) -> bool:
        """Whether there is room for the column and half a letter on each side. To go back to the
        wide look takes two letters more, so that a hand that wavers does not flip between them."""
        spare = 3 if was_narrow else 1
        return self._room() < look.column(self.document().documentMargin()) + spare * look.letter

    def whole_width(self) -> int:
        """How wide the page has to be to show the column of a script page as it should be."""
        look = Look(self.font())
        beside = 2 * self.frameWidth() + self.verticalScrollBar().sizeHint().width()
        return math.ceil(look.column(self.document().documentMargin()) + 3 * look.letter) + beside

    def _fit_column(self) -> None:
        """Gives the column the width of the window it is in now."""
        narrow = self._is_too_narrow(self._look, was_narrow=self._look.narrow)
        with self._holding_the_place():
            if narrow != self._look.narrow:
                self._dress_in(Look(self.font(), narrow=narrow))
            self._set_column()

    def _set_column(self) -> None:
        """A wide column keeps its width and stands in the middle. A narrow one fills the room."""
        room = self._room()
        width = room if self._look.narrow else self._look.column(self.document().documentMargin())
        left = (room - width) // 2
        # Qt breaks every line anew when it is given a width, even the one it already has.
        if width != self.lineWrapColumnOrWidth():
            self.setLineWrapColumnOrWidth(width)
        self.setViewportMargins(left, 0, room - width - left, 0)

    def _dress_in(self, look: Look) -> None:
        """Makes every paragraph look anew. The script, the selection and unfinished text stay."""
        self._look = look
        if self._part is None:
            return
        with self._quietly(), Drawing(self._places, look) as drawing:
            for block in self._blocks():
                drawing.dress(block, kind_of(block))

    @contextmanager
    def _holding_the_place(self) -> Iterator[None]:
        """Keeps the line that is being written, or else the top one, where it is on the screen
        while the lines around it are broken anew."""
        if self._part is None:
            yield
            return
        held = self.textCursor()
        if not self.viewport().rect().intersects(self.cursorRect(held)):
            held = self.cursorForPosition(QPoint(0, 0))
        top = self.cursorRect(held).top()
        yield
        self._lay_out()
        bar = self.verticalScrollBar()
        bar.setValue(bar.value() + self.cursorRect(held).top() - top)

    # The mouse beside the column

    def _is_beside_the_text(self, event: QEvent) -> bool:
        """Whether the mouse did something next to the column that is meant for the text. What the
        viewport ignores comes to the page too, and so does what the scroll bar ignores. Neither is
        beside the column. A menu asked for by key is not a matter of the mouse."""
        kind = event.type()
        if kind == _Event.ContextMenu and event.reason() != QContextMenuEvent.Reason.Mouse:
            return False
        if kind not in (*_PRESSES, *_DRAGS):
            return True  # A button that went down beside the column stays with the page.
        at = event.pos() if kind == _Event.ContextMenu else event.position().toPoint()
        bar = self.verticalScrollBar()
        on_bar = bar.rect().contains(bar.mapFrom(self, at))
        return not on_bar and not self.viewport().geometry().contains(at)

    def _pass_to_the_text(self, event: QEvent) -> bool:
        """Has Qt's handlers for the text deal with it, as if it had happened at the nearest
        place in the column. Sending it to the viewport would bring what is ignored back here."""
        if event.type() == _Event.DragLeave:
            return self.viewportEvent(event)
        moved = _moved(event, self.viewport().geometry())
        self.viewportEvent(moved)
        if event.type() in _DRAGS:
            event.setDropAction(moved.dropAction())
        event.setAccepted(moved.isAccepted())
        return True

    def resizeEvent(self, event: QResizeEvent) -> None:
        super().resizeEvent(event)
        if self._part is not None:
            self._lay_out()

    def _lay_out(self) -> None:
        """Qt lays out a long page bit by bit, in steps that can take longer than a key press may.
        This does it at once."""
        self.document().documentLayout().documentSize()


def _moved(event: QEvent, column: QRect) -> QEvent:
    """A copy of what the mouse did to the page, in the viewport's own count, and no further to the
    side than the column is."""
    kind = event.type()
    at = event.pos() if kind == _Event.ContextMenu else event.position()
    x = min(max(at.x() - column.x(), 0), column.width() - 1)
    y = at.y() - column.y()
    if kind == _Event.ContextMenu:
        where = QPoint(x, y)
        return QContextMenuEvent(event.reason(), where, event.globalPos(), event.modifiers())
    if kind == _Event.Wheel:
        moved = QWheelEvent(
            QPointF(x, y),
            event.globalPosition(),
            event.pixelDelta(),
            event.angleDelta(),
            event.buttons(),
            event.modifiers(),
            event.phase(),
            event.inverted(),
            event.source(),
            event.pointingDevice(),
        )
    elif kind in _DRAGS:
        types = {_Event.DragEnter: QDragEnterEvent, _Event.DragMove: QDragMoveEvent}
        # A new event proposes to copy unless it has no choice. A drag from the page asks to move.
        moved = types.get(kind, QDropEvent)(
            QPointF(x, y),
            event.proposedAction(),
            event.mimeData(),
            event.buttons(),
            event.modifiers(),
        )
        moved.setDropAction(event.dropAction())
    else:
        moved = QMouseEvent(
            kind,
            QPointF(x, y),
            event.globalPosition(),
            event.button(),
            event.buttons(),
            event.modifiers(),
            event.pointingDevice(),
        )
    return moved


def _carry(drag: QDrag) -> _Action:
    return drag.exec(_Action.CopyAction | _Action.MoveAction, _Action.MoveAction)


def _same[T: (str, list)](one: T, other: T) -> int:
    """How many letters or items from the start are equal. Whole slices are compared, because doing
    it one by one takes too long in Python."""
    low, high = 0, min(len(one), len(other))
    while low < high:
        middle = (low + high + 1) // 2
        if one[low:middle] == other[low:middle]:
            low = middle
        else:
            high = middle - 1
    return low


def _paras_in(notices: Iterable[Notice]) -> set[str]:
    """Every paragraph that somebody else has changed, moved, or put something beside."""
    paras: set[str] = set()
    for name, first, *rest in notices:
        if name in ("paras_deleted", "paras_moved"):
            paras.update(first)
        elif first is not None:
            paras.add(first)
        if name == "joined":
            paras.add(rest[1])
    return paras


def _is_typed(text: str, modifiers: _Mod) -> bool:
    """Whether a key press is text, by the same rules as in Qt's own fields. AltGr counts as text.
    Ctrl does not, except for marks that nobody sees, such as those that join letters."""
    if not text:
        return False
    category = unicodedata.category(text[0])
    if category == "Cf":
        return True
    ctrl = _Mod.ControlModifier
    return category not in ("Cc", "Cs") and modifiers not in (ctrl, ctrl | _Mod.ShiftModifier)


def _reach(event: QKeyEvent) -> _Move | None:
    """How far a key press erases, or `None` if it does not."""
    others = _Mod.ControlModifier | _Mod.AltModifier | _Mod.MetaModifier
    if event.key() == Qt.Key.Key_Backspace and not event.modifiers() & others:
        return _Move.PreviousCharacter  # Qt lists no key for this on most systems.
    return next((reach for keys, reach in _ERASERS if event.matches(keys)), None)


def _is_for_page(event: QKeyEvent) -> bool:
    """Whether these keys are the page's own, and not those of a command."""
    held = event.modifiers() & (_Mod.ControlModifier | _Mod.AltModifier | _Mod.MetaModifier)
    if not held and event.key() < Qt.Key.Key_Escape:
        return False  # Letters. No command has one alone, and Qt sees to them.
    return (
        any(is_pressed(f"edit.{own}", event) for own in _COMMANDS)
        or any(event.matches(keys) for keys in (*(keys for keys, _ in _BREAKS), *_MOVES))
        or _reach(event) is not None
    )
