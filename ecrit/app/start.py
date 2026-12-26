# SPDX-License-Identifier: GPL-3.0-or-later
"""The program from its start to its end.

It starts in this order: the arguments and the check that the core is there (`ecrit/__main__.py`),
the log, the settings, the font for scripts, the project with its history, the window. It ends in
this order: the page finishes what is being written and takes no more edits, the history is closed,
no job reaches the window any more, the settings are written, the window goes away, the last job
ends. If the words are not safe, the window stays and says why.
"""

from __future__ import annotations

import logging
import platform
import sys
from functools import partial
from pathlib import Path
from typing import TYPE_CHECKING, NamedTuple

from PySide6.QtCore import QObject, QStandardPaths, Qt, QTimer, Signal, qVersion
from PySide6.QtWidgets import QApplication, QMessageBox

from ecrit import __version__, fonts
from ecrit._core import CoreRefusal, HistoryFault
from ecrit.app import histories, sentences
from ecrit.app.jobs import Jobs
from ecrit.app.live import Change, LivePart, LiveProject
from ecrit.app.opening import Opened, open_script, words_in
from ecrit.app.settings import FILE, SIZES, Settings
from ecrit.app.trouble import TOLD, Ours, Trouble
from ecrit.ui.controls import Controls
from ecrit.ui.scenes import NAME as SCENES
from ecrit.ui.window import Window
from ecrit.ui.word_count import NAME as COUNT

if TYPE_CHECKING:
    from collections.abc import Callable

    from ecrit._core import Found, Outcome, SceneGoal
    from ecrit.ui.messages import Button, Words
    from ecrit.ui.page import ScriptPage
    from ecrit.ui.title import TitleField

log = logging.getLogger(__name__)

APP_ID = "org.flintwave.Ecrit"
LOG = "ecrit.log"
ATTEMPT_MS = 1_000
"""So long the window waits for the disk without being painted, and then again."""
PAUSE_MS = 50
ATTEMPTS = 10
"""After so many the disk does not answer, and the writer has to decide."""


class Folders(NamedTuple):
    """Where the app puts what it keeps for itself."""

    data: Path
    """With the histories. It holds words of the writer, but no script."""
    settings: Path
    log: Path

    @classmethod
    def of_this_account(cls) -> Folders:
        """Each system has places for these."""
        place = QStandardPaths.StandardLocation
        return cls(
            *(
                Path(QStandardPaths.writableLocation(own)) / APP_ID
                for own in (
                    place.GenericDataLocation,
                    place.GenericConfigLocation,
                    place.GenericStateLocation,
                )
            )
        )


def run(script: Path, folder: Path | None = None, trial: Trial | None = None) -> int:
    """Opens the window on a script and waits until it is closed. If there is a folder, everything
    that the app keeps for itself is in there, and nothing of this account is touched."""
    folders = Folders(folder, folder, folder) if folder else Folders.of_this_account()
    trouble = Trouble(folders.log / LOG)
    trouble.begin()
    try:
        versions = __version__, platform.python_version(), qVersion(), platform.platform()
        log.info("Écrit %s starts, with Python %s and Qt %s on %s.", *map(Ours, versions))
        app = QApplication.instance() or QApplication(sys.argv[:1])
        app.setApplicationDisplayName("Écrit")
        settings = Settings(folders.settings / FILE)
        fonts.script_font()
        program = Program(script, folders.data, trial, settings, trouble)
        program.show()
    except (KeyboardInterrupt, SystemExit):
        raise
    except BaseException as mistake:
        log.exception("Écrit could not start.", extra=TOLD)
        # A panic in the core is no `Exception`, and all that it has to do with here is the script.
        is_panic = not isinstance(mistake, Exception)
        said = sentences.breaks_on(script) if is_panic else sentences.NOT_STARTED
        QMessageBox.critical(None, "Écrit", said + _noted(trouble))
        trouble.end()
        return 1
    code = app.exec()
    if program.jobs is not None:
        program.jobs.wait()
    log.info("Écrit ends.")
    trouble.end()
    return code


def _noted(trouble: Trouble) -> str:
    return f" {sentences.noted(trouble.file)}" if trouble.is_written else ""


class Trial(NamedTuple):
    """A script to try the window with. Nothing of it is ever kept."""

    opened: Opened
    said: str
    """What the line below the page says about that."""


class Program(QObject):
    """One script that is open in one window, and the history that keeps it."""

    look_again = Signal()
    """The history has something new to say. It calls from a thread of its own, and this brings it
    to the thread of the window."""

    def __init__(
        self,
        script: Path,
        data: Path,
        trial: Trial | None = None,
        settings: Settings | None = None,
        trouble: Trouble | None = None,
    ) -> None:
        super().__init__()
        self.settings, self._trouble = settings or Settings(), trouble
        if trial is None:
            opened = open_script(script, data / "histories", self.look_again.emit)
        else:
            opened = trial.opened
        self.history, self._place = opened.history, opened.place
        self._kept = opened.kept
        """Other histories with changes, of which a message tells."""
        self.script: LivePart | None = None
        """The draft that is open."""
        self.part: LivePart | None = None
        """What is on the page: the script or a plan document."""
        self._name = sentences.name_of(Path(script.name))
        self.jobs: Jobs | None = None
        self._controls = Controls(self)
        self.window = Window(self._name, self.may_close, self._controls)
        self.page, self.messages = self.window.page, self.window.messages
        self.scenes, self.documents = self.window.scenes, self.window.documents
        self.window.set_text_size(self.text_size)
        self._opened: tuple = ()
        """All parts with their versions, as they were when the window came."""
        self._step: Outcome | None = None
        """The last step that was undone or redone."""

        self._told: str | None = None
        """What was told last about the history, as long as it is not acknowledged."""
        self._tellings = 0
        self._found: dict[str, Found] = {}
        """What the messages with these keys tell, until somebody can have read it."""
        self._findings: dict[str, Callable[..., str]] = {}
        """The words of these messages, which depend on whether everything is there."""
        self._at_opening: dict[str, bool] = {}
        """What is only known since the opening, until the writer can have read it."""
        self._has_told_mistake = self._has_told_unfinished = False
        self._has_told_no_count = False
        self._troubles = 0
        self._is_in_trouble = False
        self._is_all_there = True
        """Nothing has been found to be lost while this window is open."""

        self._attempts = 0
        self._handed_over: int | None = None
        """How many edits the history had when it could not be closed."""
        self._is_cut_off = False
        """The history takes nothing more, although the window is still open."""
        self._may_go = trial is not None

        self.messages.shown.connect(self._acknowledge)
        if trouble is not None:
            # Not at once, because that may be in the middle of painting.
            trouble.happened.connect(self._tell_trouble, Qt.ConnectionType.QueuedConnection)
            if trouble.has_happened:
                self._tell_trouble()
        copy = [self._controls.button("message.copy_kept")] if opened.kept else []
        if opened.why_not is not None:
            self.messages.tell("opening", opened.why_not, copy)
        if opened.news is not None:
            self._tell_once("news", opened.news, *copy)
        if self.settings.is_unreadable:
            self._tell_once("settings", sentences.no_settings(self.settings.set_aside))
        if opened.project is None:
            self.window.show_no_page()
            return
        self.live = LiveProject(opened.project)
        self.live.removed.connect(self._listener_failed)
        self.live.stepped.connect(self._show_step)
        self.script = self.part = self.live.part()
        self.page.stopped.connect(self._stopped)
        self.page.tab_pressed.connect(lambda: self._tell_once("tab", sentences.TAB))
        self.page.other_draft.connect(lambda: self._tell_once("draft", sentences.OTHER_DRAFT))
        self.page.stepped.connect(self._show_what_changed)
        self.jobs = Jobs(self.live)
        self.jobs.failed.connect(self._job_failed)
        self.live.named.connect(self._show_names)
        self.documents.chosen.connect(self._go_to_document)
        self._show_names()
        self._put_on_page()
        self._connect_scenes()
        self._opened = self.live.parts()
        if self.history is None:
            self.window.line.setText(sentences.NEVER_KEPT if trial is None else trial.said)
            return
        self.look_again.connect(self._look)
        self.look_again.connect(self.page.look_again)
        self.live.edited.connect(self._is_it_taken)
        # Trouble while it was opened is over, and what came of it is in what was found.
        self._troubles = self.history.standing().troubles
        self._at_opening = {
            "is_older": opened.project.is_older,
            "is_from_file": opened.is_from_file,
        }
        self._look()

    def show(self) -> None:
        self.window.come_back(self.settings.window_size, self.settings.window_stood_at)
        self.window.show()
        if self.part is not None:
            self.page.setFocus()

    @property
    def place(self) -> ScriptPage | TitleField | Words:
        """Where Cut, Copy and Paste do something."""
        return self.window.place

    def _tell_trouble(self) -> None:
        self._tell_once("trouble", sentences.WENT_WRONG + _noted(self._trouble))

    # The size of the text

    @property
    def text_size(self) -> int:
        """In percent."""
        return self.settings.text_size

    def set_text_size(self, percent: int) -> None:
        self.settings.text_size = percent
        self.window.set_text_size(percent)

    def change_text_size(self, way: int) -> None:
        """To the next larger one or, with -1, to the next smaller one, as long as there is one."""
        further = [size for size in SIZES[::way] if (size - self.text_size) * way > 0]
        self.set_text_size(further[0] if further else self.text_size)

    def _show_step(self, outcome: Outcome) -> None:
        """Whoever undoes something sees what that did. The list shows only where scenes stand."""
        self._step = outcome
        notices = [notice for _, _, _, told in outcome.changes for notice in told]
        if self.window.is_list_alone and any(name != "paras_moved" for name, *_ in notices):
            self.window.show_page()

    # The documents

    def _put_on_page(self) -> None:
        """Shows a part, with everything around the page that is about it."""
        is_script = self.part.id == self.script.id
        self.page.set_part(self.part)
        name = "Script title" if is_script else "Document title"
        self.window.title.set_part(self.part, self.page, name)
        self.window.count.set_part(self.part, self.jobs)
        self.documents.mark(self.part.id)
        self._let_change()

    def show_part(self, part: str) -> None:
        """Puts the script or a plan document on the page, as it was left."""
        if part == self.part.id:
            return
        if not self.page.can_write and (self.page.is_behind or self.window.title.field.is_behind):
            self._stopped()  # These words are nowhere else, so they stay.
            return
        self.part = self.live.part(part)
        self._put_on_page()
        self._mark_scene()

    def show_script(self) -> None:
        self.show_part(self.script.id)
        self.window.show_page()

    def _go_to_document(self, part: str) -> None:
        self.show_part(part)
        self.window.show_page()

    def _show_names(self) -> None:
        """In the list and in the bar of the window."""
        title = self.live.title(self.script.id)
        self.window.setWindowTitle(sentences.window_title(title, self._name))
        self.documents.show_documents(self.script.id, self.live.plan())

    def _is_shown_in_list(self, part: str) -> bool:
        """The script always is, and a plan document until it is deleted."""
        return part == self.script.id or any(own == part for own, _ in self.live.plan())

    def new_document(self) -> None:
        """Makes one and shows it. The writer can type its title at once."""
        self.page.finish()
        try:
            new = self.part.add_plan_document(self.page.clock(), *self.page.selected)
        except CoreRefusal as refusal:
            self.page.refused(refusal)
            return
        self.show_part(new)
        self.window.go_to_title()

    def delete_document(self) -> None:
        """The one on the page. The script is there then, and undo brings the document back."""
        self.page.finish()
        try:
            self.part.delete(self.page.clock(), *self.page.selected)
        except CoreRefusal as refusal:
            self.page.refused(refusal)
            return
        self.show_script()

    def _show_what_changed(self) -> None:
        """Undo and redo reach the script and all plan documents. If the step was in one that is not
        on the page, that one is shown. If it took away the one on the page, the writer is back
        where they were when it was made."""
        step, spot = self._step, self._step.selection
        changed = {part: notices for part, _, _, notices in step.changes}
        is_gone = not self._is_shown_in_list(self.part.id)
        if self.part.id in changed and not is_gone:
            return
        where = [spot[0]] if spot is not None else []
        if not is_gone:
            where = [part for part in where if part in changed]
        where = [part for part in (*where, *changed) if self._is_shown_in_list(part)]
        if not where and not is_gone:
            return  # It took away a document that was not on the page.
        show = where[0] if where else self.script.id
        self.show_part(show)
        is_about_title = any(name.startswith("field_") for name, *_ in changed.get(show, ()))
        if self.window.title.field.hasFocus() and not is_about_title:
            self.window.show_page()
        selection = spot[1:] if spot is not None and spot[0] == show else None
        self.page.show_change(Change(changed.get(show, ()), selection, step.label))

    # The scenes

    def _connect_scenes(self) -> None:
        self.scenes.chosen.connect(self._go_to_scene)
        self.scenes.move_asked.connect(self._move_scene)
        self.scenes.followed.connect(self._mark_scene)
        self.page.moved_to.connect(self._mark_scene)
        self.scenes.set_part(self.script)

    def _mark_scene(self) -> None:
        """The cursor is in another paragraph, or that paragraph is in another scene."""
        (para, _) = self.page.selected[1]
        is_script = self.part.id == self.script.id
        self.scenes.mark(self.script.scene_of(para) if is_script else None)

    def _go_to_scene(self, scene: str) -> None:
        self.show_script()
        self.page.go_to(scene)

    def _move_scene(self, scene: str, to: SceneGoal) -> None:
        self.page.finish()
        is_script = self.part.id == self.script.id
        selected = self.page.selected if is_script else ((scene, 0), (scene, 0))
        try:
            self.script.move_scene(scene, to, self.page.clock(), *selected)
        except CoreRefusal as refusal:
            if refusal.reason in ("no_scene", "unknown_paragraph"):
                log.info("The list of scenes had not heard yet of the last change: %s", refusal)
            else:
                self.page.refused(refusal)

    def _listener_failed(self, name: str) -> None:
        if name == SCENES:
            self.window.take_away_scenes()
            self._tell_once("scenes", sentences.NO_SCENES)
        elif name == COUNT:
            self.window.count.failed()
            self._job_failed(name)

    def _job_failed(self, name: str) -> None:
        """The next change has the words counted again, so the same mistake can come with every key.
        It is told once."""
        if name == COUNT and not self._has_told_no_count:
            self._has_told_no_count = True
            self._tell_once("count", sentences.NO_COUNT)

    # What the history has to say

    def _look(self) -> None:
        """Tells the writer what is new."""
        if self._may_go:
            return  # The history is closed, and nobody looks at the window any more.
        # In this order: if nothing is being read any more, everything that was lost is found.
        standing, found = self.history.standing(), self.history.found()
        self._tell_found(found, is_known=not standing.is_reading_older)
        trouble = sentences.trouble(standing)
        is_over = trouble is None and (self._is_in_trouble or standing.troubles > self._troubles)
        self._is_in_trouble, self._troubles = trouble is not None, standing.troubles
        if trouble is not None:
            log.warning("Changes are not kept now: %s", Ours(standing.reason or standing.keeping))
            self.messages.tell("keeping", trouble)
        elif is_over:
            log.warning("The trouble with the history is over.")
            self.messages.take_back("closing")
            try:
                histories.look_after(self._place)
            except OSError as error:  # Closing tries it again, and does not close without it.
                log.warning("The note of the history could not be written: %s", error)
        if trouble is None and (is_over or self.messages.text("keeping") is not None):
            # The older file is still being read to its end, and may turn out to be damaged.
            is_all_there = self._is_all_there and not standing.is_reading_older
            self._tell_once("keeping", sentences.trouble_is_over(is_all_there=is_all_there))
        if standing.mistake is not None and trouble is None and not self._has_told_mistake:
            log.error("Écrit made a mistake while keeping the history.", extra=TOLD)
            self._has_told_mistake = True
            self._tell_once("mistake", sentences.MISTAKE)
        self.window.line.setText(sentences.line(standing))

    def _tell_found(self, found: Found, *, is_known: bool) -> None:
        """With `is_known` somebody has looked through everything. What was told before is told
        otherwise if it does not hold any more."""
        titles = dict(self.live.plan()) | {self.script.id: None}
        words = partial(sentences.found, found, titles=titles, **self._at_opening)
        said, key = words(), None
        if said is None:
            self._at_opening = {}  # What comes to light from now on has to do with the window.
        elif said != self._told:
            self._tellings += 1
            key = f"found {self._tellings}"
            self._found[key], self._findings[key] = found, words
            is_less = found.lost or found.older or found.missing or found.is_end_unknown
            if is_less or any(self._at_opening.values()):
                self._is_all_there = False
        self._told = said
        for own, words in tuple(self._findings.items()):
            if own == key or self.messages.text(own) is not None:
                self._tell_once(own, words(is_all_there=is_known and self._is_all_there))
            else:
                del self._findings[own]  # The writer has taken it away.
        if found.unfinished is not None and not self._has_told_unfinished:
            log.warning("Not everything could be taken over.")
            self._has_told_unfinished = True
            self._tell_once("unfinished", sentences.UNFINISHED)

    def _acknowledge(self, key: str) -> None:
        """A message is on the screen. What it says about the history need not be told again."""
        found = self._found.pop(key, None)
        if found is not None:
            try:
                self.history.acknowledge(found)
            except HistoryFault as fault:  # It is closed already, and tells it the next time.
                log.info("What was found could not be acknowledged: %s", fault)
                return
            self._told, self._at_opening = None, {}
            self._look()  # More may have come to light since, and may read the same.

    def _stopped(self) -> None:
        self._let_change()
        buttons = [self._controls.button("message.copy_everything")]
        self.messages.tell("stopped", sentences.STOPPED, buttons)

    def _tell_once(self, key: str, text: str, *buttons: Button) -> None:
        """A message that has done its work once it was read."""
        self.messages.tell(key, text, [*buttons, self._controls.button("message.done", key)])

    def has_read(self, key: str) -> None:
        """The writer has pressed OK."""
        self.messages.take_back(key)
        if key == "news" and self._kept:
            try:
                self._place = histories.know(self._place, self._kept)
            except OSError as error:  # Then the message comes again the next time.
                log.warning("What the writer knows could not be written down: %s", error)

    def copy_kept(self) -> None:
        """The scripts of which a message tells, each as the writer has left it. If there are
        several, each has a line before it that says which one it is."""
        copied, whole, less, failed = [], [], [], []
        for place in self._kept:
            try:
                read = words_in(place)
            except (KeyboardInterrupt, SystemExit):
                raise
            except BaseException:  # A panic in the core is no `Exception`.
                log.warning("Another history cannot be read.", exc_info=True)
                read = None
            if read is None:
                failed.append(place.script)
                continue
            words, is_less = read
            (less if is_less else whole).append(place.script)
            copied.append(sentences.name_of(place.script))
            copied.append(words)
        if copied:
            QApplication.clipboard().setText(
                "\n\n".join(copied if len(self._kept) > 1 else copied[1:])
            )
        self._tell_once("copied", sentences.copied(whole, less, failed))

    # The end

    def may_close(self) -> bool:
        """Whether the window may go. The first attempt to close the history is made right here, so
        that a computer that is being shut down gets its answer at once."""
        try:
            if not self._is_everything_safe():
                return False
        except BaseException:  # A panic in the core is no `Exception`.
            log.exception("Closing has failed.", extra=TOLD)
            return self._stay(sentences.NOT_CLOSED)
        if self.jobs is not None:
            self.jobs.close()
        self._keep_settings()
        return True

    def _keep_settings(self) -> None:
        """The words are safe, so whatever happens here, the window goes."""
        try:
            self.settings.window_size = self.window.usual_size
            self.settings.window_stood_at = self.window.stands_at
            self.settings.save()
        except Exception:
            log.warning("The settings could not be written.", exc_info=True)

    def _is_everything_safe(self) -> bool:
        if self._may_go or self.part is None:
            return True
        if self._attempts:
            return False
        self._hold()
        if self._is_cut_off:
            return self._stay(sentences.CUT_OFF)
        if self.history is None:
            return self.live.parts() == self._opened or self._stay(sentences.ONLY_HERE)
        return self._close_history()

    def _close_history(self) -> bool:
        """Makes one attempt. Between two of them the window is painted and hears the writer."""
        self._attempts += 1
        try:
            left = self.history.close(limit_ms=ATTEMPT_MS)
            histories.look_after(self._place)
        except OSError as error:
            log.warning("The history is closed, but nobody would find it: %s", error)
            self._is_cut_off = True
            return self._stay(sentences.CUT_OFF)
        except HistoryFault as fault:
            if fault.reason == "no_answer" and self._attempts < ATTEMPTS:
                self.messages.tell("closing", sentences.STILL_KEEPING)
                QTimer.singleShot(PAUSE_MS, self, self._try_again)
                return False
            log.warning("The history could not be closed: %s", fault)
            self._handed_over = self.history.standing().handed_over
            return self._stay(sentences.still_open(fault))
        if left:
            log.info("Files that are left for the next start: %d", len(left))
        self._may_go = True
        return True

    def _try_again(self) -> None:
        if self._close_history():
            self.window.close()

    def _stay(self, why: str) -> bool:
        """The window stays open and says why. Always `False`."""
        self._attempts = 0
        if not self._is_cut_off:
            self._let_go()
        self.messages.take_back("closing")  # So that it is read out again.
        self.messages.tell(
            "closing",
            why,
            [
                self._controls.button("message.copy_everything"),
                self._controls.button("message.close_anyway"),
            ],
        )
        return False

    def _is_it_taken(self) -> None:
        """If the files of the history go away just while it is being closed, it takes no more
        edits, and does not say so. The first edit after closing has failed shows it."""
        if self._handed_over is None:
            return
        is_taken = self.history.standing().handed_over > self._handed_over
        self._handed_over = None
        if not is_taken:
            self._is_cut_off = True
            QTimer.singleShot(0, self, self._cut_off)  # The page is still at work.

    def _hold(self) -> None:
        """Nothing in the script changes from now on. What is being composed is finished first."""
        self.window.title.field.settle()
        self.page.hold()
        self._let_change()

    def _let_go(self) -> None:
        self.page.let_go()
        self._let_change()

    def _let_change(self) -> None:
        """What stands around the page can change something as long as the page can."""
        may = self.page.can_write
        self.window.title.field.let_write(may)
        self.scenes.let_move(may)
        is_document = self.part.id != self.script.id
        self.documents.let_change(may_add=may, may_delete=may and is_document)

    def _cut_off(self) -> None:
        self._hold()
        self._stay(sentences.CUT_OFF)

    def copy_everything(self) -> None:
        """The script and every plan document, each with its title. What is on the page comes from
        there, because if the core has failed, only the page has the last words."""
        if not self.live.plan() and not self.window.title.field.text:
            self.page.selectAll()
            self.page.copy()  # Another window of Écrit gets the line types too.
            return
        shown = {self.part.id: (self.window.title.field.text, self.page.words)}
        QApplication.clipboard().setText(self.live.everything(shown))

    def close_anyway(self) -> None:
        log.warning("The window was closed although not everything was kept.")
        if self.history is not None:
            self.history.leave()
        self._may_go = True
        self.window.close()
