# SPDX-License-Identifier: GPL-3.0-or-later
"""The list of scenes beside the page. In a comic it lists the pages and their panels.

It follows the script from what the live project tells it, and never reads the whole script again.
It changes nothing by itself: it says where the writer wants to go and what is to be moved.
"""

from __future__ import annotations

import math
from collections.abc import Callable, Sequence
from functools import cache
from typing import TYPE_CHECKING

from PySide6.QtCore import (
    QAbstractListModel,
    QMimeData,
    QModelIndex,
    QPersistentModelIndex,
    QSize,
    Qt,
    Signal,
)
from PySide6.QtGui import (
    QAccessible,
    QAccessibleAnnouncementEvent,
    QColor,
    QDrag,
    QDragEnterEvent,
    QDragLeaveEvent,
    QDragMoveEvent,
    QDropEvent,
    QFont,
    QFontMetrics,
    QKeyEvent,
    QKeySequence,
    QPainter,
    QPen,
    QStaticText,
    QTextOption,
)
from PySide6.QtWidgets import (
    QAbstractItemView,
    QHBoxLayout,
    QLabel,
    QListView,
    QStyledItemDelegate,
    QStyleOptionViewItem,
    QVBoxLayout,
    QWidget,
)

from ecrit._core import starts_scene
from ecrit.ui.messages import Words, button
from ecrit.ui.page.look import name_of
from ecrit.ui.page.script_page import REDO_KEYS

if TYPE_CHECKING:
    from ecrit._core import Notice, SceneGoal, Snapshot
    from ecrit.app.live import Batch, LivePart

NOTHING = "When the script has scene headings, they are listed here."
NAME = "The list of scenes"
"""What the log and the messages call it."""
FORMAT = "application/x-ecrit-scene"

_Role = Qt.ItemDataRole
_Index = QModelIndex | QPersistentModelIndex

LETTERS_ACROSS = 16
"""The width of the list, in heights of its letters."""
MOST_SHOWN = 300
"""A heading can be as long as a novel. The list shows so many letters of it."""
_PAD = 6
_MARK = ">"
_LINES = QTextOption()
_LINES.setWrapMode(QTextOption.WrapMode.WrapAtWordBoundaryOrAnywhere)

_starts_scene = cache(starts_scene)


class Scene:
    """One row: a heading, by the ID of its paragraph."""

    __slots__ = ("height", "id", "kind", "measured", "text")

    def __init__(self, para: str, kind: str) -> None:
        self.id, self.kind, self.text = para, kind, ""
        self.height, self.measured = 0, None

    @property
    def shown(self) -> str:
        words = " ".join(self.text[: MOST_SHOWN + 1].split())
        if not words:
            return f"{name_of(self.kind).split()[-1]} without a name"
        return words if len(self.text) <= MOST_SHOWN else f"{words[:MOST_SHOWN]}…"


class SceneModel(QAbstractListModel):
    """The scenes in the order of the script."""

    def __init__(self) -> None:
        super().__init__()
        self.scenes: list[Scene] = []
        self.here: str | None = None
        """The scene that the cursor is in. It may be one that the list has not heard of yet."""
        self._paras: list[str] = []
        """The ID of every paragraph, because only that says between which scenes a new one goes."""
        self._by_id: dict[str, Scene] = {}
        self._near = 0

    # What the script says

    def begin(self, snapshot: Snapshot) -> None:
        self.beginResetModel()
        paras = snapshot.paragraphs()
        self._paras = [para for para, _, _ in paras]
        self.scenes, self._near = [], 0
        for para, kind, text in paras:
            if _starts_scene(kind):
                self.scenes.append(scene := Scene(para, kind))
                scene.text = text
        self._by_id = {scene.id: scene for scene in self.scenes}
        self.endResetModel()

    def follow(self, batches: Sequence[Batch], text_of: Callable[[str], str]) -> None:
        """`text_of` gives the text of a paragraph as it is now, after the last batch."""
        changed: dict[str, None] = {}
        for batch in batches:
            for notice in batch.notices:
                self._follow_one(notice, changed)
        for para in changed:
            scene = self._by_id.get(para)  # It may be gone again by now.
            if scene is not None:
                scene.text = text_of(para)
                self._tell_changed(scene)

    def _follow_one(self, notice: Notice, changed: dict[str, None]) -> None:
        """Notes in `changed` the scenes that need another text."""
        match notice:
            case (("text_inserted" | "text_deleted"), para, _, _):
                if para in self._by_id:
                    changed[para] = None
            case "split", para, _, (new, kind, *_):
                if para in self._by_id:
                    changed[para] = None
                self._put_in(self._row(para) + 1, [(new, kind)], changed)
            case "joined", para, _, second:
                self._take_out([second])
                if para in self._by_id:
                    changed[para] = None
            case "kind_changed", para, kind:
                self._change_kind(para, kind, changed)
            case "paras_inserted", after, paras:
                row = 0 if after is None else self._row(after) + 1
                self._put_in(row, [(para, kind) for para, kind, _ in paras], changed)
            case "paras_deleted", paras:
                self._take_out(paras)
            case "paras_moved", paras, after:
                self._move(paras, after)
            case (("field_set" | "field_added" | "field_removed"), *_):
                pass  # The title page is not in the list.
            case _:
                raise ValueError(f"The list does not know the notice {notice[0]!r}.")

    def _put_in(self, row: int, paras: list[tuple[str, str]], changed: dict[str, None]) -> None:
        self._paras[row:row] = [para for para, _ in paras]
        new = [Scene(para, kind) for para, kind in paras if _starts_scene(kind)]
        if new:
            first = self._scenes_above(row)
            self.beginInsertRows(QModelIndex(), first, first + len(new) - 1)
            self.scenes[first:first] = new
            for scene in new:
                self._by_id[scene.id] = scene
                changed[scene.id] = None
            self.endInsertRows()

    def _take_out(self, paras: Sequence[str]) -> None:
        self._drop([para for para in paras if para in self._by_id])
        row = self._row(paras[0])
        del self._paras[row : row + len(paras)]

    def _drop(self, scenes: list[str]) -> None:
        """Takes neighbors out of the list."""
        if scenes:
            first = self.row_of(scenes[0])
            self.beginRemoveRows(QModelIndex(), first, first + len(scenes) - 1)
            del self.scenes[first : first + len(scenes)]
            for scene in scenes:
                del self._by_id[scene]
            self.endRemoveRows()

    def _change_kind(self, para: str, kind: str, changed: dict[str, None]) -> None:
        scene = self._by_id.get(para)
        if not _starts_scene(kind):
            self._drop([] if scene is None else [para])
        elif scene is not None:
            scene.kind = kind
            changed[para] = None
        else:
            row = self._row(para)
            del self._paras[row]
            self._put_in(row, [(para, kind)], changed)

    def _move(self, paras: Sequence[str], after: str | None) -> None:
        moved = [self._by_id[para] for para in paras if para in self._by_id]
        below = 0 if after is None else self._row(after) + 1
        to = self._scenes_above(below)
        start = self._row(paras[0])
        del self._paras[start : start + len(paras)]
        row = 0 if after is None else self._row(after) + 1
        self._paras[row:row] = paras
        if not moved:
            return
        first, count = self.scenes.index(moved[0]), len(moved)
        # Qt keeps the chosen row and the one with the keyboard at the scene that is moved. It says
        # no if nothing changes places, as when a scene is moved past an ordinary line.
        if self.beginMoveRows(QModelIndex(), first, first + count - 1, QModelIndex(), to):
            del self.scenes[first : first + count]
            to -= count if to > first else 0
            self.scenes[to:to] = moved
            self.endMoveRows()

    def _row(self, para: str) -> int:
        """Where a paragraph is in the script. Edits come in clusters, so it looks there first."""
        paras = self._paras
        for row in (self._near, self._near + 1, self._near - 1):
            if 0 <= row < len(paras) and paras[row] == para:
                break
        else:
            row = paras.index(para)
        self._near = row
        return row

    def _scenes_above(self, row: int) -> int:
        while row > 0:
            row -= 1
            if (scene := self._by_id.get(self._paras[row])) is not None:
                return self.scenes.index(scene) + 1
        return 0

    # What the view asks

    def row_of(self, scene: str | None) -> int:
        """The row of a scene, or -1."""
        own = self._by_id.get(scene)
        return -1 if own is None else self.scenes.index(own)

    def index_of(self, scene: str | None) -> QModelIndex:
        return self.index(self.row_of(scene))

    def at(self, index: _Index) -> str | None:
        return self.scenes[index.row()].id if index.isValid() else None

    def mark(self, here: str | None) -> None:
        before, self.here = self.here, here
        for scene in {before, here}:
            if (own := self._by_id.get(scene)) is not None:
                self._tell_changed(own)

    def _tell_changed(self, scene: Scene) -> None:
        index = self.index(self.scenes.index(scene))
        self.dataChanged.emit(index, index)

    def rowCount(self, parent: _Index | None = None) -> int:
        return 0 if parent is not None and parent.isValid() else len(self.scenes)

    def data(self, index: _Index, role: int = _Role.DisplayRole) -> object:
        if not index.isValid():
            return None
        scene = self.scenes[index.row()]
        if role == _Role.DisplayRole:
            return scene.shown
        if role == _Role.AccessibleTextRole:
            here = ", the cursor is here" if scene.id == self.here else ""
            return f"{scene.shown}{here}"
        if role == _Role.AccessibleDescriptionRole:
            return name_of(scene.kind)
        return None

    def flags(self, index: _Index) -> Qt.ItemFlag:
        """A scene can be dropped between two rows, and never on one."""
        if not index.isValid():
            return Qt.ItemFlag.ItemIsDropEnabled
        flag = Qt.ItemFlag
        return flag.ItemIsEnabled | flag.ItemIsSelectable | flag.ItemIsDragEnabled

    def mimeTypes(self) -> list[str]:
        return [FORMAT]

    def supportedDropActions(self) -> Qt.DropAction:
        return Qt.DropAction.MoveAction


class _Rows(QStyledItemDelegate):
    """Draws the rows. The scene with the cursor in it is tinted, has a line all around it, is bold
    and has a mark in front, so nobody has to see a color. The row that has the keyboard has a
    frame."""

    def __init__(self, view: View) -> None:
        super().__init__(view)
        self._view = view
        self.set_font(view.font())

    def set_font(self, font: QFont) -> None:
        self._plain, self._bold = QFont(font), QFont(font)
        self._bold.setBold(True)
        # Bold letters are wider. A row has room for them always, so that it never changes its size.
        self._metrics = QFontMetrics(self._bold)
        self._mark = self._metrics.horizontalAdvance(f"{_MARK} ")

    def _left(self, scene: Scene) -> int:
        """Where the words begin. Panels stand in, because they belong to the page above them."""
        steps = 2 if scene.kind == "comic_panel" else 1
        return _PAD + steps * self._mark

    def sizeHint(self, _: QStyleOptionViewItem, index: _Index) -> QSize:
        scene = self._view.model().scenes[index.row()]
        width = self._view.viewport().width()
        measured = width, self._mark, scene.kind, scene.text
        if scene.measured != measured:
            words = _broken(scene.shown, self._bold, width - self._left(scene) - _PAD)
            scene.height = math.ceil(words.size().height()) + 2 * _PAD
            scene.measured = measured
        return QSize(width, scene.height)

    def paint(self, painter: QPainter, option: QStyleOptionViewItem, index: _Index) -> None:
        model = self._view.model()
        scene = model.scenes[index.row()]
        is_here = scene.id == model.here
        palette, row = self._view.palette(), option.rect
        painter.save()
        if is_here:
            painter.setPen(QPen(palette.highlight(), 1))
            painter.setBrush(_mixed(palette.highlight().color(), palette.base().color()))
            painter.drawRect(row.adjusted(0, 0, -1, -1))
        painter.setBrush(Qt.BrushStyle.NoBrush)
        painter.setPen(QPen(palette.text(), 1))
        font, left = self._bold if is_here else self._plain, self._left(scene)
        painter.setFont(font)
        words = _broken(scene.shown, font, row.width() - left - _PAD)
        painter.drawStaticText(row.left() + left, row.top() + _PAD, words)
        if is_here:
            painter.drawText(row.adjusted(_PAD, _PAD, 0, 0), 0, _MARK)
        if index == self._view.currentIndex():
            if self._view.hasFocus():
                painter.setPen(QPen(palette.text(), 2))
                painter.drawRect(row.adjusted(1, 1, -1, -1))
            elif not is_here:  # What the buttons would move.
                painter.drawRect(row.adjusted(0, 0, -1, -1))
        painter.restore()


def _broken(words: str, font: QFont, width: int) -> QStaticText:
    """The words in lines of this width. Only a word that is wider than that is broken itself."""
    text = QStaticText(words)
    text.setTextFormat(Qt.TextFormat.PlainText)
    text.setTextOption(_LINES)
    text.setTextWidth(max(1, width))
    text.prepare(font=font)
    return text


def _mixed(color: QColor, ground: QColor) -> QColor:
    """A light tint on this ground, on which the words can still be read."""
    pairs = zip(color.getRgb(), ground.getRgb(), strict=True)
    return QColor(*(round(0.2 * one + 0.8 * other) for one, other in pairs))


class View(QListView):
    asked = Signal(str, object)
    """This scene is to be moved there."""
    chosen = Signal(str)
    undo_asked = Signal()
    redo_asked = Signal()

    def __init__(self, model: SceneModel) -> None:
        super().__init__()
        self.setModel(model)
        self._rows = _Rows(self)
        self.setItemDelegate(self._rows)
        self.setEditTriggers(self.EditTrigger.NoEditTriggers)
        self.setSelectionMode(self.SelectionMode.SingleSelection)
        self.setVerticalScrollMode(self.ScrollMode.ScrollPerPixel)
        self.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self.setVerticalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOn)
        self.setResizeMode(self.ResizeMode.Adjust)
        self.setDragDropMode(self.DragDropMode.DragDrop)
        self.setDefaultDropAction(Qt.DropAction.MoveAction)
        self.setFocusPolicy(Qt.FocusPolicy.TabFocus)
        self.carry: Callable[[QDrag], object] = lambda drag: drag.exec(Qt.DropAction.MoveAction)
        """Hands a drag to the desktop. Tests put something else here."""
        self._carried: str | None = None
        """The scene that is being dragged."""
        self.may_move = True
        self.clicked.connect(lambda index: self.chosen.emit(model.at(index)))

    def set_font(self, font: QFont) -> None:
        self._rows.set_font(font)
        self.scheduleDelayedItemsLayout()

    def move(self, to: SceneGoal) -> None:
        scene = self.model().at(self.currentIndex())
        if self.may_move and scene is not None:
            self.asked.emit(scene, to)

    def keyPressEvent(self, event: QKeyEvent) -> None:
        keys = event.keyCombination()
        held = event.modifiers() & ~Qt.KeyboardModifier.KeypadModifier
        ways = {Qt.Key.Key_Up: "up", Qt.Key.Key_Down: "down"}
        if held == Qt.KeyboardModifier.AltModifier and event.key() in ways:
            self.move(ways[event.key()])
        elif not held and event.key() in (Qt.Key.Key_Return, Qt.Key.Key_Enter):
            if scene := self.model().at(self.currentIndex()):
                self.chosen.emit(scene)
        elif event.matches(QKeySequence.StandardKey.Undo):
            self.undo_asked.emit()
        elif event.matches(QKeySequence.StandardKey.Redo) or QKeySequence(keys) in REDO_KEYS:
            self.redo_asked.emit()
        else:
            super().keyPressEvent(event)
            return
        event.accept()

    # Dragging. Qt would change the model by itself, and only the core may do that.

    def startDrag(self, _: Qt.DropAction) -> None:
        self._carried = self.model().at(self.currentIndex())
        if self.may_move and self._carried is not None:
            drag, mime = QDrag(self), QMimeData()
            mime.setData(FORMAT, self._carried.encode())
            drag.setMimeData(mime)
            self.carry(drag)
        self._carried = None

    def dragEnterEvent(self, event: QDragEnterEvent) -> None:
        """Only a scene from this very list. Another window may show another script."""
        if self._carried is None:
            event.ignore()
        else:
            super().dragEnterEvent(event)

    def dragMoveEvent(self, event: QDragMoveEvent) -> None:
        if self._carried is None:
            event.ignore()
        else:
            super().dragMoveEvent(event)

    def dropEvent(self, event: QDropEvent) -> None:
        side = self.dropIndicatorPosition()
        beside = self.model().at(self.indexAt(event.position().toPoint()))
        super().dragLeaveEvent(QDragLeaveEvent())  # Takes away the line that showed the place.
        if not self.may_move or (scene := self._carried) is None:
            event.ignore()
            return
        if beside is None:  # Below all of them.
            self.asked.emit(scene, ("below", self.model().scenes[-1].id))
        elif side == QAbstractItemView.DropIndicatorPosition.AboveItem:
            self.asked.emit(scene, ("above", beside))
        else:
            self.asked.emit(scene, ("below", beside))
        event.acceptProposedAction()


class SceneList(QWidget):
    chosen = Signal(str)
    """The writer wants to go to this scene."""
    move_asked = Signal(str, object)
    """The writer wants this scene moved, and where to, as `LivePart.move_scene` takes it."""
    undo_asked = Signal()
    redo_asked = Signal()
    followed = Signal()
    """The list has heard of changes, so the cursor may be in another scene now."""
    focus_left = Signal()
    """The list had the keyboard, and there is nothing left in it."""

    def __init__(self) -> None:
        super().__init__()
        self._part: LivePart | None = None
        self._moved: str | None = None
        """The scene that was moved from here, until the list has heard of it."""
        self.model = SceneModel()
        self.title = QLabel("Scenes")
        self.title.setMargin(4)  # In line with the sentences in the window.
        self.view = View(self.model)
        self.view.setAccessibleName("Scenes")
        self.view.setAccessibleDescription(
            "Enter goes to a scene, Alt+Up and Alt+Down move it, Escape goes back to the page."
        )
        self.nothing = Words(NOTHING)
        self.up = button("Move Up", lambda: self._ask_to_move("up"))
        self.down = button("Move Down", lambda: self._ask_to_move("down"))
        self.view.chosen.connect(self.chosen)
        self.view.asked.connect(self._ask)
        self.view.undo_asked.connect(self.undo_asked)
        self.view.redo_asked.connect(self.redo_asked)

        moves = QHBoxLayout()
        moves.addWidget(self.up)
        moves.addWidget(self.down)
        moves.addStretch(1)
        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.addWidget(self.title)
        layout.addWidget(self.view, 1)
        layout.addWidget(self.nothing)
        layout.addStretch(0)
        layout.addLayout(moves)
        self._show_what_there_is()

    def set_part(self, part: LivePart) -> None:
        """Lists the scenes of this part from now on."""
        self._part = part
        part.listen(NAME, self)

    # What the live project tells

    def begin(self, snapshot: Snapshot) -> None:
        self.model.begin(snapshot)
        self._show_what_there_is()
        self.followed.emit()

    def follow(self, batches: Sequence[Batch]) -> None:
        self.model.follow(batches, self._part.text)
        self._show_what_there_is()
        self.followed.emit()
        moved, self._moved = self._moved, None
        if moved is not None and (row := self.model.row_of(moved)) >= 0:
            self.view.scrollTo(self.model.index(row))
            # A screen reader says nothing by itself when a row goes to another place.
            said = f"{self.model.scenes[row].shown}, now {row + 1} of {len(self.model.scenes)}"
            QAccessible.updateAccessibility(QAccessibleAnnouncementEvent(self.view, said))

    def _show_what_there_is(self) -> None:
        is_any = bool(self.model.scenes)
        had_focus = self.view.hasFocus()
        for widget in (self.view, self.up, self.down):
            widget.setVisible(is_any)
        self.nothing.setVisible(not is_any)
        if had_focus and not is_any:
            self.focus_left.emit()

    # What the window tells

    def mark(self, here: str | None) -> None:
        """Shows which scene the cursor is in. The chosen row goes there too, unless the writer is
        at work in the list."""
        if here != self.model.here:
            self.model.mark(here)
        if not self.view.hasFocus():
            self.come_back()

    def come_back(self) -> None:
        """The scene with the cursor in it is the chosen one again."""
        index = self.model.index_of(self.model.here)
        if index != self.view.currentIndex():
            self.view.setCurrentIndex(index)

    def take_focus(self, reason: Qt.FocusReason) -> None:
        if not self.model.scenes:
            self.nothing.setFocus(reason)
            return
        if not self.view.currentIndex().isValid():
            self.view.setCurrentIndex(self.model.index(0))
        self.view.setFocus(reason)

    def set_font(self, font: QFont) -> None:
        self.setFont(font)
        bold = QFont(font)
        bold.setBold(True)
        self.title.setFont(bold)
        self.view.set_font(font)
        self.setFixedWidth(LETTERS_ACROSS * font.pixelSize())

    def let_move(self, may: bool) -> None:
        """While nothing in the script can be changed, scenes can still be looked at and gone to."""
        self.view.may_move = may
        self.up.setEnabled(may)
        self.down.setEnabled(may)

    def _ask_to_move(self, way: str) -> None:
        self.view.move(way)

    def _ask(self, scene: str, to: SceneGoal) -> None:
        self._moved = scene
        self.move_asked.emit(scene, to)
