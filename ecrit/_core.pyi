# SPDX-License-Identifier: GPL-3.0-or-later
"""The script core, written in Rust. It holds the only copy of the project that can be edited.

Everything here counts the way Qt does. A position is a number of UTF-16 units from the start of the
paragraph, as in `QTextBlock.position()` and `QTextCursor.positionInBlock()`. A line break inside a
paragraph is U+2028, as in `QTextBlock.text()`.

The type names (`Place`, `Notice` and so on) exist only for type checkers. Import them under
`if TYPE_CHECKING:`.
"""

from collections.abc import Callable, Sequence
from os import PathLike
from typing import Literal, final

type Place = tuple[str, int]
"""The ID of a paragraph, which is 32 hexadecimal characters, and a position in its text."""

type Spot = tuple[str, Place, Place]
"""What is selected: the ID of the document, the anchor and the cursor. Both are the same place if
nothing is selected. The document is part of it because a paragraph has the same ID in a draft and
in its copy."""

type PartKind = Literal["draft", "plan", "project"]
"""A draft and a plan document have paragraphs and fields. The project itself has only fields."""

type Kind = str
"""One of `scene_heading`, `action`, `character`, `dialogue`, `parenthetical`, `transition`,
`lyric`, `centered`, `synopsis`, `note`, `page_break`, `cut_text`, `comic_page`, `comic_panel`, or a
section with its depth from 0 to 255, such as `section_1`."""

type Origin = Literal[
    "typing",
    "paste",
    "drop",
    "input_method",
    "menu",
    "story_map",
    "outside_file",
    "restore",
    "dictation",
    "co_writer",
]
"""What a change came from. `typing` and `input_method` join into one undo step while someone types.
Everything else is a step of its own."""

type Para = tuple[str, Kind, str]
"""The ID, the kind and the text of a paragraph."""

type Field = tuple[str, str]
"""The name and the text of a field, such as a key of the title page and what stands there. There
is `\\n` between the lines of the text. No two fields have the same name, and capitals from A to Z
make no difference. A name that starts with a colon belongs to Écrit and is on no title page."""

type Notice = (
    tuple[Literal["text_inserted"], str, int, str]  # paragraph, position, text
    | tuple[Literal["text_deleted"], str, int, int]  # paragraph, start, end
    | tuple[
        Literal["split"], str, int, tuple[str, Kind]
    ]  # paragraph, position, the new one below with the text from there on
    | tuple[Literal["joined"], str, int, str]  # first, its length before, second (now gone)
    | tuple[Literal["kind_changed"], str, Kind]  # paragraph, its kind now
    | tuple[
        Literal["paras_inserted"], str | None, tuple[Para, ...]
    ]  # after which one, the new ones
    | tuple[Literal["paras_deleted"], tuple[str, ...]]  # neighbors, from the top down
    | tuple[Literal["paras_moved"], tuple[str, ...], str | None]  # neighbors, after which one now
    | tuple[Literal["field_set"], str, str]  # name, its text now
    | tuple[Literal["field_added"], str | None, str, str]  # after which one, name, text
    | tuple[Literal["field_removed"], str]  # name
    | tuple[Literal["part_added"], Snapshot, str | None]  # the new part, which one it was made from
)
"""One change that has happened to a part. Positions are those at that moment, so notices have to be
followed in order. Where a notice says after which paragraph or field, `None` means at the start.
The text of a `split` stood behind the position, and has to be taken out of the first paragraph."""

type Change = tuple[str, int, int, tuple[Notice, ...]]
"""What an edit did to one part: its ID, its version before and after, and the notices. The version
goes up by one with every notice. A part that was added comes from version 0."""

type Command = (
    tuple[Literal["insert_text"], str, str, int, str]  # paragraph, position, text
    | tuple[Literal["delete_text"], str, str, int, int]  # paragraph, start, end
    | tuple[Literal["split"], str, str, int, str | None, Kind]  # paragraph, position, new ID, kind
    | tuple[Literal["join"], str, str, str]  # two neighbors
    | tuple[Literal["change_kind"], str, str, Kind]  # paragraph, its new kind
    | tuple[
        Literal["insert_paras"], str, str | None, Sequence[tuple[str | None, Kind, str]]
    ]  # after which one, the new ones
    | tuple[Literal["delete_paras"], str, Sequence[str]]  # neighbors, from the top down
    | tuple[Literal["move_paras"], str, Sequence[str], str | None]  # neighbors, after which one
    | tuple[Literal["set_field"], str, str, str]  # name, its new text
    | tuple[Literal["add_field"], str, str | None, str, str]  # after which one, name, text
    | tuple[Literal["remove_field"], str, str]  # name
)
"""One change for `Project.run`. The part always stands behind the name of the command. Positions
are those at the moment when the commands before it are done. A new paragraph without an ID gets
one."""

type SceneGoal = Literal["up", "down"] | tuple[Literal["above", "below"], str]
"""Where a scene goes: past its neighbor, or beside another scene, by the ID of its heading. A
neighbor is of its own rank or a higher one. So a page of a comic goes past a whole page, and is
never put between the panels of one. A panel goes from page to page."""

type Reason = Literal[
    "nothing",
    "not_yet",
    "stopped",
    "out_of_range",
    "unknown_paragraph",
    "bad_text",
    "not_together",
    "unknown_kind",
    "unknown_origin",
    "unknown_command",
    "unknown_part",
    "no_draft",
    "no_plan",
    "no_scene",
    "no_paragraphs",
    "other_draft",
    "two_drafts",
    "not_alone",
    "duplicate_part",
    "duplicate_id",
    "not_neighbors",
    "would_empty",
    "unknown_field",
    "duplicate_field",
    "bad_name",
    "wrong_neighbor",
    "not_utf8",
    "not_text",
]

class CoreRefusal(ValueError):
    """The core did not do what was asked, and nothing changed. The message is in plain words.

    `reason` is `nothing` when there was nothing to change, undo or redo. That is ordinary, and
    needs no message. It is `not_yet` when undo has reached steps that are still being read from the
    history. That is ordinary too: `look_again` of the `History` is called when they are there, and
    then undo can be tried again.

    It is `other_draft` when the step to undo or redo also changes a draft that is not open. `draft`
    is the ID of that one then, and `None` for every other reason. Once it is open, undo works.

    It is `stopped` when the core has failed. Then every later edit is refused too, but everything
    that only reads gives the project from before the edit that failed, so that the words can be
    saved. If it failed in this very call, `__cause__` is a `RuntimeError` with what it said.
    """

    reason: Reason
    draft: str | None

@final
class Snapshot:
    """A part of the project as it was at one version. It never changes, and any thread can read it
    while the writer goes on."""

    @property
    def part(self) -> str: ...
    @property
    def kind(self) -> PartKind: ...
    @property
    def version(self) -> int: ...
    def paragraphs(self) -> list[Para]:
        """The whole document. There is always at least one paragraph, and none only in the project
        itself."""

    def fields(self) -> tuple[Field, ...]:
        """What is known about the part besides its paragraphs. For a draft that is its title page,
        in the order of the page."""

@final
class Outcome:
    """What an edit did."""

    @property
    def changes(self) -> tuple[Change, ...]:
        """What happened to each part that the edit changed. Following the notices in order turns a
        copy of the part from before into the part now."""

    @property
    def selection(self) -> Spot | None:
        """Where the selection belongs now. `None` if it stays where it is, because undo or redo was
        for a step whose own place is in a draft that is not open, or is gone."""

    @property
    def label(self) -> str | None:
        """The name of the step that was undone or redone, such as `Typing`. Otherwise `None`."""

@final
class Project:
    """A whole project that is open: its drafts, its plan documents and the project itself.

    Every edit is applied whole and returned as an `Outcome`, or refused with `CoreRefusal`. Every
    edit names the part that it changes, and what is selected just before, which undo gives back.
    `now_ms` is a clock in milliseconds that only has to go forward. It decides where one step of
    typing ends.

    One draft is open. It decides what undo and redo reach: the steps in this draft, in the plan
    documents and in the project itself.

    The methods can be called from any thread.
    """

    def __new__(
        cls,
        paras: Sequence[tuple[str | None, Kind, str]] = ...,
        fields: Sequence[Field] = ...,
    ) -> Project:
        """Starts a new project with one draft of these paragraphs, each an ID or `None` for a new
        one, a kind and a text, and with these fields. A script from a file needs the `fields` of
        the file, or its title page is gone when it is written.

        With no paragraphs there is one empty `action`. If two have the same ID, the later one gets
        a new one. Text is cleaned as in `replace`, except that both `\\n` and U+2028 are line
        breaks inside the paragraph. Fields are taken as they are, or refused with `bad_name`,
        `bad_text` or `duplicate_field`.
        """

    @staticmethod
    def resume(history: History, draft: str | None = ..., limit_ms: int = ...) -> Project | None:
        """Goes on with a project where its history ends, as if it had never been closed: undo and
        redo reach back to the first edit. The open draft is the one named here, or the one that was
        open last. `None` if there is no project in the history, or no such draft in it.

        It reads from the disk, which takes a moment, and seconds if something has to be repaired.
        Without an answer in time it is refused with `HistoryFault`. What cannot be read never keeps
        the rest back: see `is_older`, and `History.found()` says what is missing.
        """

    def keep(self, history: History) -> None:
        """Has a history keep the project from now on. Every edit is kept as it is made, and none
        ever waits for the disk. A history has room for one project, and a second one is refused
        with `HistoryFault`. The project counts as closed when nothing holds on to it any more, or
        when the history is closed."""

    @property
    def id(self) -> str:
        """The ID of the project itself, which is a part like the others."""

    @property
    def draft(self) -> str:
        """The ID of the draft that is open."""

    @property
    def is_older(self) -> bool:
        """Something in the project is older than it was in the end, or gone, because the history
        was damaged."""

    @property
    def undo_ends(self) -> str | None:
        """Why undo does not reach back to the first edit, if something of the history could not be
        read. Then it ends where the damage begins."""

    def parts(self) -> tuple[tuple[str, PartKind, int], ...]:
        """The ID, the kind and the version of every part. The project itself comes last."""

    def version(self, part: str) -> int: ...
    def title(self, part: str) -> str:
        """The title of a draft, which is a field of its title page, or of a plan document. Empty
        when there is none, and it can have several lines."""

    def plan(self) -> tuple[tuple[str, str], ...]:
        """The ID and the title of every plan document that was not deleted, in their order."""

    def text(self, part: str, id: str) -> str:
        """The text of one paragraph."""

    def snapshot(self, part: str) -> Snapshot:
        """The part as it is now, to read here or on another thread. It costs microseconds."""

    def open_draft(self, draft: str) -> None:
        """Opens another draft. What is typed next is a new undo step."""

    def labels(self) -> tuple[str | None, str | None]:
        """The names of the steps that undo and redo would act on, or `None` when there is none.
        The name is empty when there is a step that is still being read from the history. Both are
        `None` once the core has failed."""

    def end_step(self) -> None:
        """Call this when the writer moves the cursor or selects something, so that what they type
        next is a new undo step. Do not call it for the cursor moving along with the typing."""

    def replace(
        self,
        part: str,
        start: Place,
        end: Place,
        text: str,
        origin: Origin,
        now_ms: int,
        anchor: Place,
        cursor: Place,
    ) -> Outcome:
        """Replaces everything between two places, in either order, with text.

        Every kind of line ending starts a new paragraph. U+2028 and the vertical tab are line
        breaks inside one. Control characters other than the tab, and a few others that nobody can
        see, are dropped. Text with nothing else in it is refused with `nothing`, and what was to be
        replaced stays.

        The first line takes the kind of the first paragraph in the range, and the lines after it
        the kind that follows that one: `action` after a heading, `dialogue` after a name. Several
        lines at the start of a paragraph with words go above it, and are `action` if it is a
        heading, a name or anything else that does not repeat. A lone line ending is Enter. At the
        spot where the edit before joined two paragraphs it gives the second one back, with its ID
        and kind.
        """

    def paste(
        self,
        part: str,
        start: Place,
        end: Place,
        text: str,
        origin: Origin,
        now_ms: int,
        anchor: Place,
        cursor: Place,
    ) -> Outcome:
        """Puts in text from another program, in place of everything between two places.

        Text with the shape of a script arrives as headings, action, names and speeches, as
        `read_fountain` reads it, and goes in as `insert_paras` puts it. Any other text goes in as
        `replace` does it. Either way it is one step. The rule for what has a shape is in the core,
        in `fountain/paste.rs`.
        """

    def move_range(
        self,
        part: str,
        start: Place,
        end: Place,
        to: Place,
        now_ms: int,
        anchor: Place,
        cursor: Place,
    ) -> Outcome:
        """Moves everything between two places to a third, as dragging does. Whole paragraphs keep
        their IDs. Dropping a range into itself is refused with `nothing`, and so is dropping whole
        paragraphs, or a range over several, right beside where they stand. A copy is a `replace` or
        an `insert_paras`."""

    def insert_paras(
        self,
        part: str,
        start: Place,
        end: Place,
        paras: Sequence[tuple[str | None, Kind, str]],
        origin: Origin,
        now_ms: int,
        anchor: Place,
        cursor: Place,
    ) -> Outcome:
        """Replaces everything between two places, in either order, with whole paragraphs, as
        pasting a scene does. Each is an ID or `None` for a new one, a kind and a text, as in
        `Project`.

        An ID that is already in the script is replaced by a new one, so a scene that was cut and
        pasted is the same scene, and a copy is a new one. IDs of paragraphs that this edit removes
        are free, so a scene pasted over itself stays the same scene. That is an edit like any
        other, with a step for undo.

        Words left at either end of the range stay in their own paragraph, with its ID and kind. In
        the middle of one paragraph, the words after the range become a new one of the same kind. A
        paragraph that nothing is left of is gone, also when it was empty before. If the range ends
        at the start of a paragraph, that one is not touched. No paragraphs at all are refused with
        `nothing`, and what was to be replaced stays.
        """

    def split(
        self,
        part: str,
        place: Place,
        kind: Kind,
        now_ms: int,
        anchor: Place,
        cursor: Place,
    ) -> Outcome:
        """Starts a new paragraph of the given kind, as Enter does. It stands below and takes the
        text behind the place. At the start of a paragraph with text it stands above and is empty.
        At the spot where the edit before joined two paragraphs it gives the second one back
        instead, with its own ID and kind.
        """

    def change_kind(
        self,
        part: str,
        ids: Sequence[str],
        kind: Kind,
        now_ms: int,
        anchor: Place,
        cursor: Place,
    ) -> Outcome:
        """Changes the kind of these paragraphs. Those already of that kind are left out."""

    def move(
        self,
        part: str,
        ids: Sequence[str],
        after: str | None,
        now_ms: int,
        anchor: Place,
        cursor: Place,
    ) -> Outcome:
        """Moves neighbors, named from the top down, to after another paragraph or to the start."""

    def move_scene(
        self, part: str, scene: str, to: SceneGoal, now_ms: int, anchor: Place, cursor: Place
    ) -> Outcome:
        """Moves a scene, a page or a panel whole: its heading, whose ID names it, and everything up
        to the next heading. Refused with `nothing` if there is nothing to move it past or it is
        there already, and with `no_scene` if the paragraph is not such a heading."""

    def scene_of(self, part: str, para: str) -> str | None:
        """The scene, page or panel that a paragraph belongs to, by the ID of its heading. `None`
        for what stands before the first one, or between the heading of an act and its first
        scene."""

    def can_move_scene(self, part: str, scene: str, to: SceneGoal) -> bool:
        """Whether `move_scene` would do this, or refuse it with `nothing`."""

    def set_field(self, part: str, name: str, text: str, now_ms: int, before: Spot) -> Outcome:
        """Gives a field another text. Every kind of line ending starts a new line of it, and
        characters that nobody can see are dropped, as in `replace`. Each time is a step of its
        own, so this is for a text that the writer has finished, and not for every letter. Fields of
        Écrit's own, which start with a colon, are out of reach of undo. `before` is what was
        selected, in whichever document that is."""

    def add_field(
        self, part: str, name: str, text: str, after: str | None, now_ms: int, before: Spot
    ) -> Outcome:
        """Adds a field below another one, or as the first. The name is one line without a colon,
        and no space or tab at its start or end. Any other is refused with `bad_name`."""

    def remove_field(self, part: str, name: str, now_ms: int, before: Spot) -> Outcome: ...
    def add_part(
        self,
        kind: Literal["draft", "plan"],
        paras: Sequence[tuple[str | None, Kind, str]],
        fields: Sequence[Field],
        copied_from: str | None,
        now_ms: int,
        before: Spot,
    ) -> Outcome:
        """Adds a draft or a plan document. For a new plan document there is `add_plan_document`.
        `copied_from` is the one that it was made from, if any.
        The paragraphs of both have the same IDs then, by which they can be compared. The ID of the
        new part is in the `changes`. This is no step of undo, and nothing takes a part away again.
        It does not open the draft."""

    def set_title(self, part: str, text: str, origin: Origin, now_ms: int, before: Spot) -> Outcome:
        """Gives a draft or a plan document another title. Letters that are typed soon after each
        other are one step of undo, so this can be called for every letter. An empty text takes the
        title away."""

    def add_plan_document(self, now_ms: int, before: Spot) -> Outcome:
        """Makes an empty plan document below the others. Its ID is the only one in the `changes`.
        This is a step of undo."""

    def delete_plan_document(self, part: str, now_ms: int, before: Spot) -> Outcome:
        """Deletes a plan document, which is a step of undo. It keeps its words and its title. Any
        other part is refused with `no_plan`."""

    def run(
        self, commands: Sequence[Command], origin: Origin, now_ms: int, before: Spot, after: Spot
    ) -> Outcome:
        """Makes one edit, and one step of undo, of several commands for any parts. Either all of
        them are carried out or none. `after` is what to select then, and may be in a paragraph that
        the edit makes.

        No more than one draft can be changed in one edit, since otherwise neither could undo it:
        that is refused with `two_drafts`. Fields of Écrit's own cannot be changed together with
        anything else, which is `not_alone`. Text is taken as it is, and refused with `bad_text` if
        a paragraph cannot hold it."""

    def undo(self, now_ms: int) -> Outcome: ...
    def redo(self, now_ms: int) -> Outcome: ...

type FaultReason = Literal[
    "in_use",
    "still_closing",
    "newer",
    "damaged",
    "full",
    "disk",
    "no_answer",
    "gone",
    "misuse",
    "mistake",
]

class HistoryFault(RuntimeError):
    """The history could not do what was asked. The message is in plain words.

    `reason` is `in_use` when another program has the history open, `still_closing` when nobody
    writes in it any more but closing it takes too long, and `newer` when a later version of Écrit
    has written it. None of these is touched then. It is `full` when the disk is full, `disk` when
    it refused something, `no_answer` when it did not answer in time, and `gone` when somebody has
    deleted or moved the file. It is `misuse` when the app asked for something that cannot be, such
    as keeping two projects in one history. `__cause__` holds what the system said, if it said
    anything.
    """

    reason: FaultReason

@final
class Standing:
    """How the history stands at a moment."""

    @property
    def keeping(self) -> Literal["kept", "behind", "not_kept"]:
        """`kept` when all is well. `behind` when edits have been waiting for the disk for more than
        a second. `not_kept` when they are only in memory. The history goes on by itself as soon as
        that is possible, and nothing is lost as long as the app runs."""

    @property
    def reason(self) -> FaultReason | None:
        """Why nothing is kept, in one word."""

    @property
    def message(self) -> str | None:
        """The same in plain words."""

    @property
    def handed_over(self) -> int:
        """The number of the last edit. All drafts of a project share one count."""

    @property
    def committed(self) -> int:
        """The last edit that is still there if the app crashes."""

    @property
    def flushed(self) -> int:
        """The last edit that is still there after a power cut."""

    @property
    def troubles(self) -> int:
        """How often something went wrong, also when it is over by now."""

    @property
    def last_trouble(self) -> str | None:
        """What it was the last time, in plain words."""

    @property
    def mistake(self) -> str | None:
        """The first mistake of Écrit's own since the history was opened, in technical words. The
        history goes on in a new file after one, as after trouble with the disk, so nothing else
        would tell. This is always a bug."""

    @property
    def is_reading_older(self) -> bool:
        """After trouble a new file was begun, and an older one is still being read or written once
        more. Until this is over, nobody knows whether something was lost with it."""

@final
class Found:
    """What came to light about the history when it was opened, and since. All of it but the first
    two is told at every opening until it was given to `History.acknowledge()`."""

    @property
    def is_new(self) -> bool:
        """There was no history before."""

    @property
    def has_crashed(self) -> bool:
        """The app did not close it the last time."""

    @property
    def damaged(self) -> str | None:
        """What was wrong with it on opening. It has been repaired."""

    @property
    def lost(self) -> int:
        """How many edits are gone for good."""

    @property
    def lost_files(self) -> int:
        """How many notes about script files are gone."""

    @property
    def lost_copies(self) -> int:
        """How many full copies of a part are gone. If the edits before one are there, the part
        still is. If not, nothing leads to it any more."""

    @property
    def older(self) -> tuple[str, ...]:
        """The IDs of the parts in which something is missing that was written last. They are older
        than they were in the end, or something that was moved from them has arrived nowhere."""

    @property
    def missing(self) -> tuple[str, ...]:
        """The IDs of the parts of which nothing is left."""

    @property
    def is_end_unknown(self) -> bool:
        """Nobody knows whether edits are missing at the end."""

    @property
    def erasing(self) -> Literal["finished", "not_done"] | None:
        """Erasing had been interrupted. It is finished now, or nothing was erased."""

    @property
    def unfinished(self) -> str | None:
        """Why not all could be taken over from a file that was set aside, in plain words. It is
        tried again at the next opening, and told until it has worked."""

    @property
    def left(self) -> tuple[str, ...]:
        """Files with something that was erased. They could not be removed."""

@final
class History:
    """The history of a project: every edit ever made, in a folder of its own.

    It is kept by threads that nobody has to wait for. A project hands over its edits by itself.
    The methods can be called from any thread. `standing()`, `found()` and `acknowledge()` take no
    time. All others may read or write, so they do not belong on the thread of the window. Python's
    other threads run meanwhile.
    """

    def __new__(
        cls,
        folder: str | PathLike[str],
        look_again: Callable[[], object] | None = ...,
        limit_ms: int = ...,
    ) -> History:
        """Opens the history in a folder, or begins one there. If something in it is damaged, all
        that can be read is saved first, which can take seconds. If it cannot be opened, that is a
        `HistoryFault`. `limit_ms` is how long to wait for somebody who is only closing the same
        history, in this program or in another one.

        `look_again` is called without anything when `standing()` or `found()` have something new,
        or when undo that was refused with `not_yet` can go on. The call comes from a thread of the
        history. It must not wait for anything. Emitting a signal of Qt is right, and the slot runs
        on the thread of its own object. It is not called for every edit, and not while Python ends.
        The history holds on to it until it is closed.
        """

    def standing(self) -> Standing: ...
    def found(self) -> Found: ...
    def acknowledge(self, found: Found) -> None:
        """Says that the writer has seen this, so it is not told again. What came to light after
        this `Found` was asked for still is."""

    def add_read_file(self, draft: str, sha256: bytes, size: int, source: FountainSource) -> None:
        """Remembers a script file that a draft was read from. It never waits for the disk, and is
        safe when a later `flush()` says so."""

    def last_file(self, limit_ms: int = ...) -> KnownFile | None:
        """The script file that was read or written last. `None` if none ever was, or if the note
        about it is gone, which `Found.lost_files` says."""

    def flush(self, limit_ms: int = ...) -> int:
        """Puts every edit on the disk that was made before, and returns the number of the last one.
        No power cut loses them after that. Otherwise it is a `HistoryFault`. After trouble with the
        disk the edits are still in memory, and it can be asked again. Edits that were made after
        the history was closed are not kept.

        If a file that somebody has deleted cannot even be read any more, that is a `HistoryFault`
        every time, until `acknowledge()` was called with what is gone. All other edits are on the
        disk then."""

    def close(self, limit_ms: int = ...) -> tuple[str, ...]:
        """Closes the project and the history. Edits that are made later are not kept.

        If the edits cannot be put on the disk in time, or if some are gone as `flush()` says, that
        is a `HistoryFault`, and nothing is closed: the history goes on, and closing can be tried
        again. That is so too when someone has deleted the files and they cannot be written again.
        If that happens only while it is being closed, no more edits are taken, but closing can
        still be tried again. When all are safe, it returns what there was no time for:
        `end_sessions`, `pack`, `second_copy` or `close_file`. The next opening makes up for it. A
        history that is not closed looks like a crash the next time.
        """

    def leave(self) -> None:
        """The program ends although the history could not be closed. It goes on trying as long as
        the program is there, and whoever opens the history next waits for that. Edits that are made
        later may not be kept."""

@final
class KnownFile:
    """A script file that the history knows, as it was when it was read or written."""

    @property
    def part(self) -> str | None:
        """The ID of the draft in it."""

    @property
    def sha256(self) -> bytes: ...
    @property
    def size(self) -> int: ...
    @property
    def at_ms(self) -> int:
        """When that was, in milliseconds since 1970."""

    @property
    def state(self) -> Literal["started", "finished", "read", "combined"]: ...

@final
class FountainSource:
    """How a script was spelled in the file that was opened, so that what nobody touched goes back
    as it came. It never changes, and any thread can use it."""

    def __new__(cls) -> FountainSource:
        """That of a script that was never in a file."""

@final
class OpenedScript:
    """What was in a Fountain file."""

    @property
    def paragraphs(self) -> tuple[Para, ...]:
        """The script, with new IDs. Empty when the file holds none. Give this to `Project`,
        together with `fields`."""

    @property
    def source(self) -> FountainSource:
        """What to give to `write_fountain`."""

    @property
    def fields(self) -> tuple[Field, ...]:
        """The title page: every key with its lines. A key that comes twice is one field with the
        lines of both."""

@final
class WrittenScript:
    """A script as a Fountain file."""

    @property
    def file(self) -> bytes: ...
    @property
    def source(self) -> FountainSource:
        """What to give to the next `write_fountain`: the same one again. What was only written does
        not count as spelled by the writer, so a mark that is not needed any more goes away."""

    @property
    def stored_differently(self) -> tuple[tuple[str, Kind, Kind], ...]:
        """Paragraphs that will not come back as they are: the ID, the kind, and the kind that the
        words are stored as. Fountain has no way to say a speech without a name, for example. Both
        kinds are the same when the words come back as several paragraphs, join the speech above, or
        lose the spaces in front of a spoken or sung line. Empty paragraphs are not named here."""

@final
class TextLook:
    """Looks whether a file is text while it is read piece by piece, so that a film that was picked
    by mistake is refused at its first bytes. `read_fountain` looks at the whole again."""

    def __new__(cls) -> TextLook: ...
    def take(self, piece: bytes) -> None:
        """Looks at the next piece. Raises the same `CoreRefusal` as `read_fountain` would, as soon
        as no file that begins like this can be read."""

def read_fountain(data: bytes) -> OpenedScript:
    """Reads a Fountain file. Every visible character of it is in a field or in a paragraph,
    except marks and the hidden settings of Beat, which `source` keeps.

    A file that is not UTF-8 text is refused with `CoreRefusal`, and nothing is guessed at. The
    `reason` is `not_utf8` or `not_text`, and the message names the line. A file can have any size.
    """

def write_fountain(snapshot: Snapshot, source: FountainSource) -> WrittenScript:
    """Writes a script, with its fields as the title page. `source` is that of the file it was read
    from. Paragraphs and fields that are as they were there are copied byte for byte.

    This never leaves out a word. It touches no file on disk. Python's other threads run meanwhile.
    """

def edits_on_disk(folder: str | PathLike[str]) -> int | None:
    """How many edits the history in a folder has, by the line in it that says how far it was
    flushed. This does not open the history, so it can be asked while another window has it. There
    may be a few more by now. `None` if there is no such line, or none that makes sense."""

def starts_scene(kind: Kind) -> bool:
    """Whether a paragraph of this kind is the heading of a scene, or of a page or a panel of a
    comic. A section heading, such as that of an act, is not."""

def count_words(snapshot: Snapshot) -> int:
    """How many words a draft or a plan document has. A word is a stretch without blank space that
    has a letter or a digit in it, and a Chinese or Japanese character is one by itself. Notes, cut
    text, synopses, sections and page breaks do not count in a draft, and in a plan document
    everything does. The project itself is refused with `no_paragraphs`. Python's other threads run
    meanwhile."""

def core_version() -> str: ...
def take_failures() -> list[str]:
    """Where the core has failed since this was asked last, as files and lines of its source code.
    What it said is left out here and on standard error, because it can quote the script."""

def is_debug_build() -> bool:
    """Whether the core was built for finding bugs. Such a core is many times slower."""
