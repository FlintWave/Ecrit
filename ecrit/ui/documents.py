# SPDX-License-Identifier: GPL-3.0-or-later
"""The list of documents beside the page: the script, and below it the plan documents."""

from __future__ import annotations

from collections.abc import Sequence
from typing import TYPE_CHECKING

from PySide6.QtCore import QAbstractListModel, QModelIndex, QPersistentModelIndex, QSize, Qt, Signal
from PySide6.QtGui import QFont, QResizeEvent
from PySide6.QtWidgets import QHBoxLayout, QLabel, QSizePolicy, QVBoxLayout, QWidget

from ecrit.app.sentences import shortened
from ecrit.ui.guard import guarded
from ecrit.ui.messages import button
from ecrit.ui.rows import Row, RowsView

if TYPE_CHECKING:
    from ecrit.ui.controls import Controls

_Role = Qt.ItemDataRole
_Index = QModelIndex | QPersistentModelIndex

SCRIPT = "Script"
NAMELESS = "Document without a title"


class _Document(Row):
    __slots__ = ()

    @property
    def shown(self) -> str:
        return shortened(self.text) or NAMELESS


@guarded
class DocumentModel(QAbstractListModel):
    def __init__(self) -> None:
        super().__init__()
        self.rows: list[_Document] = []
        self.here: str | None = None
        """The one that is on the page."""

    def show(self, documents: Sequence[tuple[str, str]]) -> None:
        """The ID and the title of each. Only what differs is told to the view, so that the chosen
        row stays the chosen one."""
        wanted = [own for own, _ in documents]
        for row in reversed(range(len(self.rows))):
            if self.rows[row].id not in wanted:
                self.beginRemoveRows(QModelIndex(), row, row)
                del self.rows[row]
                self.endRemoveRows()
        for row, (own, title) in enumerate(documents):
            if row == len(self.rows) or self.rows[row].id != own:
                self.beginInsertRows(QModelIndex(), row, row)
                self.rows.insert(row, _Document(own, title))
                self.endInsertRows()
            elif self.rows[row].text != title:
                self.rows[row].text = title
                self._tell_changed(row)

    def mark(self, here: str) -> None:
        self.here = here
        for row in range(len(self.rows)):
            self._tell_changed(row)

    def _tell_changed(self, row: int) -> None:
        index = self.index(row)
        self.dataChanged.emit(index, index)

    # What the view asks

    def row_at(self, index: _Index) -> _Document:
        return self.rows[index.row()]

    def at(self, index: _Index) -> str | None:
        return self.rows[index.row()].id if index.isValid() else None

    def index_of(self, document: str | None) -> QModelIndex:
        return self.index(next((n for n, own in enumerate(self.rows) if own.id == document), -1))

    def rowCount(self, parent: _Index | None = None) -> int:
        return 0 if parent is not None and parent.isValid() else len(self.rows)

    def data(self, index: _Index, role: int = _Role.DisplayRole) -> object:
        if not index.isValid():
            return None
        own = self.rows[index.row()]
        if role == _Role.DisplayRole:
            return own.shown
        if role == _Role.AccessibleTextRole:
            return f"{own.shown}{', on the page now' if own.id == self.here else ''}"
        return None


@guarded
class _View(RowsView):
    """As high as its rows, if there is room for that."""

    most = 0
    """The height that it has room for."""

    def _height_of(self, rows: int) -> int:
        heights = [self.sizeHintForRow(row) for row in range(rows)]
        return sum(heights) + 2 * self.frameWidth()

    def fit(self, most: int) -> None:
        """Without a scroll bar if it needs none."""
        self.most = most
        bar = Qt.ScrollBarPolicy
        is_all = self._height_of(self.model().rowCount()) <= most
        self.setVerticalScrollBarPolicy(bar.ScrollBarAlwaysOff if is_all else bar.ScrollBarAlwaysOn)
        self.updateGeometry()

    def resizeEvent(self, event: QResizeEvent) -> None:
        """Rows need more lines if the list is narrow."""
        super().resizeEvent(event)
        self.fit(self.most)

    def sizeHint(self) -> QSize:
        needed = self._height_of(self.model().rowCount())
        return QSize(super().sizeHint().width(), max(min(needed, self.most), self._height_of(1)))

    def minimumSizeHint(self) -> QSize:
        return QSize(super().minimumSizeHint().width(), self._height_of(1))


class DocumentList(QWidget):
    chosen = Signal(str)
    """The writer wants this one on the page."""

    def __init__(self, controls: Controls) -> None:
        super().__init__()
        self.model = DocumentModel()
        self.title = QLabel("Documents")
        self.title.setMargin(4)
        self.view = _View(self.model)
        self.view.setAccessibleName("Documents")
        self.view.setAccessibleDescription("Enter opens a document, Escape goes back to the page.")
        self.view.setSizePolicy(QSizePolicy.Policy.Preferred, QSizePolicy.Policy.Maximum)
        self.view.chosen.connect(self.chosen)
        self.new = button(*controls.button("plan.new"))
        self.delete = button(*controls.button("plan.delete"))
        for own, name in ((self.new, "New Document"), (self.delete, "Delete Document")):
            own.setAccessibleName(name)

        acts = QHBoxLayout()
        acts.addWidget(self.new)
        acts.addWidget(self.delete)
        acts.addStretch(1)
        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.addWidget(self.title)
        layout.addWidget(self.view)
        layout.addLayout(acts)

    def show_documents(self, script: str, plan: Sequence[tuple[str, str]]) -> None:
        self.model.show([(script, SCRIPT), *plan])
        self.view.fit(self.view.most)

    def mark(self, here: str) -> None:
        """This one is on the page now, and so it is the chosen one again."""
        self.model.mark(here)
        self.come_back()

    def come_back(self) -> None:
        index = self.model.index_of(self.model.here)
        self.view.setCurrentIndex(index)
        self.view.scrollTo(index)

    def let_change(self, *, may_add: bool, may_delete: bool) -> None:
        self.new.setEnabled(may_add)
        self.delete.setEnabled(may_delete)

    def take_focus(self, reason: Qt.FocusReason) -> None:
        self.view.setFocus(reason)

    def set_font(self, font: QFont) -> None:
        self.setFont(font)
        bold = QFont(font)
        bold.setBold(True)
        self.title.setFont(bold)
        self.view.set_font(font)
        self.view.fit(self.view.most)

    def fit(self, most: int) -> None:
        """The rows get at most this height, and can be scrolled if they need more."""
        self.view.fit(most)
