# SPDX-License-Identifier: GPL-3.0-or-later
"""The list of scenes beside the page. In a comic it lists the pages and their panels.

It follows the script from what the live project tells it, and never reads the whole script again.
It changes nothing by itself: it says where the writer wants to go and what is to be moved.
"""

from __future__ import annotations

from collections.abc import Callable, Sequence
from functools import cache
from typing import TYPE_CHECKING

from PySide6.QtCore import (
    QAbstractListModel,
    QMimeData,
    QModelIndex,
    QPersistentModelIndex,
    Qt,
    Signal,
)
from PySide6.QtGui import (
    QAccessible,
    QAccessibleAnnouncementEvent,
    QDrag,
    QDragEnterEvent,
    QDragLeaveEvent,
    QDropEvent,
    QFont,
)
from PySide6.QtWidgets import (
    QAbstractItemView,
    QHBoxLayout,
    QLabel,
    QVBoxLayout,
    QWidget,
)

from ecrit._core import CoreRefusal, starts_scene
from ecrit.app.commands import keys_as_text
from ecrit.app.sentences import shortened
from ecrit.ui.guard import guarded
from ecrit.ui.kinds import CAPITALS, name_of
from ecrit.ui.messages import Words, button
from ecrit.ui.page.places import row_of
from ecrit.ui.rows import Row, RowsView

if TYPE_CHECKING:
    from ecrit._core import Notice, SceneGoal, Snapshot
    from ecrit.app.live import Batch, LivePart
    from ecrit.ui.controls import Controls

NOTHING = "When the script has scene headings, they are listed here."
NAME = "The list of scenes"
"""What the log and the messages call it."""
FORMAT = "application/x-ecrit-scene"

_Role = Qt.ItemDataRole
_Index = QModelIndex | QPersistentModelIndex

_starts_scene = cache(starts_scene)


class Scene(Row):
    """One row: a heading, by the ID of its paragraph."""

    __slots__ = ("kind",)

    def __init__(self, para: str, kind: str) -> None:
        super().__init__(para)
        self.kind = kind

    @property
    def shown(self) -> str:
        return shortened(self.text) or f"{name_of(self.kind).split()[-1]} without a name"

    @property
    def is_in_capitals(self) -> bool:
        """As on the page. What stands in for a name that is missing is nobody's heading."""
        return self.kind in CAPITALS and bool(self.text.strip())

    @property
    def steps_in(self) -> int:
        """Panels stand in, because they belong to the page above them."""
        return 2 if self.kind == "comic_panel" else 1


@guarded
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
        """Where a paragraph is in the script."""
        self._near = row_of(self._paras, para, self._near)
        return self._near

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

    def row_at(self, index: _Index) -> Scene:
        return self.scenes[index.row()]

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


@guarded
class View(RowsView):
    asked = Signal(str, object)
    """This scene is to be moved there."""

    def __init__(self, model: SceneModel) -> None:
        super().__init__(model)
        self.setDragDropMode(self.DragDropMode.DragDrop)
        self.setDefaultDropAction(Qt.DropAction.MoveAction)
        self.carry: Callable[[QDrag], object] = lambda drag: drag.exec(Qt.DropAction.MoveAction)
        """Hands a drag to the desktop. Tests put something else here."""
        self._carried: str | None = None
        """The scene that is being dragged."""
        self.may_move = True

    def move(self, to: SceneGoal) -> None:
        scene = self.model().at(self.currentIndex())
        if self.may_move and scene is not None:
            self.asked.emit(scene, to)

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
        """Only a scene from this very list. Another window may show another script. Of a drag that
        is not taken here nothing more is heard."""
        if self._carried is None:
            event.ignore()
        else:
            super().dragEnterEvent(event)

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
    followed = Signal()
    """The list has heard of changes, so the cursor may be in another scene now."""
    focus_left = Signal()
    """The list had the keyboard, and there is nothing left in it."""

    def __init__(self, controls: Controls) -> None:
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
            f"Enter goes to a scene, {keys_as_text('scene.move_up')} and "
            f"{keys_as_text('scene.move_down')} move it, Escape goes back to the page."
        )
        self.nothing = Words(NOTHING)
        self.up = button(*controls.button("scene.move_up"))
        self.down = button(*controls.button("scene.move_down"))
        self.view.chosen.connect(self.chosen)
        self.view.asked.connect(self._ask)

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

    def let_move(self, may: bool) -> None:
        """While nothing in the script can be changed, scenes can still be looked at and gone to."""
        self.view.may_move = may
        self.up.setEnabled(may)
        self.down.setEnabled(may)

    def move(self, way: str) -> None:
        """Moves the chosen scene past the next one."""
        self.view.move(way)

    def why_not_move(self, way: str) -> str | None:
        """In a few words, or `None` if it can be moved that way."""
        scene = self.model.at(self.view.currentIndex())
        if scene is None:
            return "no scene is chosen" if self.model.scenes else "there are no scenes"
        try:
            can = self._part.can_move_scene(scene, way)
        except CoreRefusal:  # The list has not heard yet that it is gone.
            can = False
        return None if can else f"nothing is {'above' if way == 'up' else 'below'} it"

    def _ask(self, scene: str, to: SceneGoal) -> None:
        self._moved = scene
        self.move_asked.emit(scene, to)
