# SPDX-License-Identifier: GPL-3.0-or-later
"""The script core, written in Rust. It holds the only copy of the script that can be edited.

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
    | tuple[Literal["split"], str, int, Para]  # paragraph, position, the new paragraph below it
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
)
"""One change that has happened. Positions are those at that moment, so notices have to be followed
in order. Where a notice says after which paragraph or field, `None` means at the start. The text of
a `split` stood behind the position, and has to be taken out of the first paragraph."""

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
    "unknown_draft",
    "duplicate_id",
    "not_neighbors",
    "would_empty",
    "unknown_field",
    "duplicate_field",
    "bad_name",
    "wrong_neighbor",
    "too_much",
    "not_utf8",
    "not_text",
    "too_large",
]

class CoreRefusal(ValueError):
    """The core did not do what was asked, and nothing changed. The message is in plain words.

    `reason` is `nothing` when there was nothing to change, undo or redo. That is ordinary, and
    needs no message. It is `not_yet` when undo has reached steps that are still being read from the
    history. That is ordinary too: `look_again` of the `History` is called when they are there, and
    then undo can be tried again. It is `stopped` when the core has failed. Then
    every later edit is refused too, but `paragraphs()`, `text()` and `version` give the script from
    before the edit that failed, so that the words can be saved. If it failed in this very call,
    `__cause__` is a `RuntimeError` with what it said.
    """

    reason: Reason

@final
class Outcome:
    """What an edit did."""

    @property
    def version(self) -> int:
        """The version of the script now. It goes up by one with every notice."""

    @property
    def notices(self) -> tuple[Notice, ...]:
        """What changed, in order. Following them turns a copy from before into the script now."""

    @property
    def anchor(self) -> Place:
        """Where the selection belongs now. The same place as `cursor` if nothing is selected."""

    @property
    def cursor(self) -> Place: ...
    @property
    def label(self) -> str | None:
        """The name of the step that was undone or redone, such as `Typing`. Otherwise `None`."""

@final
class Session:
    """One open script.

    Every edit is applied whole and returned as an `Outcome`, or refused with `CoreRefusal`. Every
    edit takes `anchor` and `cursor`, which are what is selected on the page before the edit. Undo
    gives them back. `now_ms` is a clock in milliseconds that only has to go forward. It decides
    where one step of typing ends.

    With a `History` every edit is kept as it is made. No edit ever waits for the disk. The session
    counts as ended when nothing holds on to it any more, or when the history is closed.

    The methods can be called from any thread.
    """

    def __new__(
        cls,
        paras: Sequence[tuple[str | None, Kind, str]] = ...,
        history: History | None = ...,
        fields: Sequence[Field] = ...,
    ) -> Session:
        """Starts a new draft with these paragraphs, each an ID or `None` for a new one, a kind and
        a text, and with these fields. A script from a file needs the `fields` of the file, or its
        title page is gone when it is written.

        With no paragraphs there is one empty `action`. If two have the same ID, the later one gets
        a new one. Text is cleaned as in `replace`, except that both `\\n` and U+2028 are line
        breaks inside the paragraph. Fields are taken as they are, or refused with `bad_name`,
        `bad_text` or `duplicate_field`.
        """

    @staticmethod
    def resume(history: History, draft: str, limit_ms: int = ...) -> Session | None:
        """Goes on with a draft where its history ends, as if it had never been closed: undo and
        redo reach back to its first edit. `None` if the history does not know it. A session has the
        whole project, so a history has only one at a time, and another one is refused.

        It reads from the disk, which takes a moment, and seconds if something has to be repaired.
        Without an answer in time it is refused with `HistoryFault`. If the last edits cannot be
        read, the script is that from before them, and `History.found()` says how many are missing.
        """

    @property
    def draft(self) -> str:
        """The ID of the draft, for `resume`."""

    @property
    def undo_ends(self) -> str | None:
        """Why undo does not reach back to the first edit, if something of the history could not be
        read. Then it ends where the damage begins."""

    @property
    def version(self) -> int: ...
    def paragraphs(self) -> list[Para]:
        """The whole script. There is always at least one paragraph."""

    def fields(self) -> tuple[Field, ...]:
        """What is known about the draft besides its paragraphs: its title page, in the order of the
        page."""

    def text(self, id: str) -> str: ...
    def labels(self) -> tuple[str | None, str | None]:
        """The names of the steps that undo and redo would act on, or `None` when there is none.
        The name is empty when there is a step that is still being read from the history. Both are
        `None` once the core has failed."""

    def end_step(self) -> None:
        """Call this when the writer moves the cursor or selects something, so that what they type
        next is a new undo step. Do not call it for the cursor moving along with the typing."""

    def replace(
        self,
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
        `Session`.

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
        ids: Sequence[str],
        kind: Kind,
        now_ms: int,
        anchor: Place,
        cursor: Place,
    ) -> Outcome:
        """Changes the kind of these paragraphs. Those already of that kind are left out."""

    def move(
        self,
        ids: Sequence[str],
        after: str | None,
        now_ms: int,
        anchor: Place,
        cursor: Place,
    ) -> Outcome:
        """Moves neighbors, named from the top down, to after another paragraph or to the start."""

    def set_field(self, name: str, text: str, now_ms: int, anchor: Place, cursor: Place) -> Outcome:
        """Gives a field another text. Every kind of line ending starts a new line of it, and
        characters that nobody can see are dropped, as in `replace`. Each time is a step of its
        own, so this is for a text that the writer has finished, and not for every letter."""

    def add_field(
        self, name: str, text: str, after: str | None, now_ms: int, anchor: Place, cursor: Place
    ) -> Outcome:
        """Adds a field below another one, or as the first. The name is one line without a colon,
        and no space or tab at its start or end. Any other is refused with `bad_name`."""

    def remove_field(self, name: str, now_ms: int, anchor: Place, cursor: Place) -> Outcome: ...
    def undo(self, now_ms: int) -> Outcome: ...
    def redo(self, now_ms: int) -> Outcome: ...

type FaultReason = Literal[
    "in_use",
    "newer",
    "damaged",
    "full",
    "disk",
    "no_answer",
    "gone",
    "too_many",
    "misuse",
    "mistake",
]

class HistoryFault(RuntimeError):
    """The history could not do what was asked. The message is in plain words.

    `reason` is `in_use` when another program has the history open, and `newer` when a later version
    of Écrit has written it. Neither is touched then. It is `full` when the disk is full, `disk`
    when it refused something, `no_answer` when it did not answer in time, and `gone` when somebody
    has deleted or moved the file. It is `misuse` when the app asked for something that cannot be,
    such as opening a draft twice. `__cause__` holds what the system said, if it said anything.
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
    def missing(self) -> int:
        """How many edits are gone for good."""

    @property
    def missing_files(self) -> int:
        """How many notes about script files are gone."""

    @property
    def missing_copies(self) -> int:
        """How many full copies of a script are gone. If the edits before one are there, the script
        still is. If not, nothing leads to it any more."""

    @property
    def is_end_unknown(self) -> bool:
        """Nobody knows whether edits are missing at the end."""

    @property
    def left(self) -> tuple[str, ...]:
        """Files with something that was erased. They could not be removed."""

@final
class History:
    """The history of a project: every edit ever made, in a folder of its own.

    It is kept by threads that nobody has to wait for. Sessions hand over their edits by themselves.
    The methods can be called from any thread. `standing()`, `found()` and `acknowledge()` take no
    time. All others may read or write, so they do not belong on the thread of the window. Python's
    other threads run meanwhile.
    """

    def __new__(
        cls,
        folder: str | PathLike[str],
        look_again: Callable[[], object] | None = ...,
    ) -> History:
        """Opens the history in a folder, or begins one there. If something in it is damaged, all
        that can be read is saved first, which can take seconds. If it cannot be opened, that is a
        `HistoryFault`.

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

    def drafts(self, limit_ms: int = ...) -> list[str]:
        """The IDs of all drafts, the one that was open last coming first."""

    def flush(self, limit_ms: int = ...) -> int:
        """Puts every edit on the disk that was made before, and returns the number of the last one.
        No power cut loses them after that. Otherwise it is a `HistoryFault`. After trouble with the
        disk the edits are still in memory, and it can be asked again. Edits that were made after
        the history was closed are not kept.

        If so many were waiting that some had to make room and are gone, the reason is `too_many`,
        every time until `acknowledge()` was called with them. All others are on the disk then."""

    def close(self, limit_ms: int = ...) -> tuple[str, ...]:
        """Ends all sessions and closes the history. Edits that are made later are not kept.

        If the edits cannot be put on the disk in time, or if some are gone as `flush()` says, that
        is a `HistoryFault`, and nothing is closed: the history goes on, and closing can be tried
        again. That is so too when someone has deleted the files and they cannot be written again.
        If that happens only while it is being closed, no more edits are taken, but closing can
        still be tried again. When all are safe, it returns what there was no time for:
        `end_sessions`, `pack`, `second_copy` or `close_file`. The next opening makes up for it. A
        history that is not closed looks like a crash the next time.
        """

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
        """The script, with new IDs. Empty when the file holds none. Give this to `Session`,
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

def read_fountain(data: bytes) -> OpenedScript:
    """Reads a Fountain file. Every visible character of it is in a field or in a paragraph,
    except marks and the hidden settings of Beat, which `source` keeps.

    A file that is not UTF-8 text is refused with `CoreRefusal`, and nothing is guessed at. The
    `reason` is `not_utf8`, `not_text` or `too_large`, and the message names the line.
    """

def write_fountain(session: Session, source: FountainSource) -> WrittenScript:
    """Writes the script as it is now, with its fields as the title page. `source` is that of the
    file it was read from. Paragraphs and fields that are as they were there are copied byte for
    byte.

    This never leaves out a word. It works on a session that has stopped, too, and then writes the
    script from before the edit that failed. It touches no file on disk.
    """

def core_version() -> str: ...
def is_debug_build() -> bool:
    """Whether the core was built for finding bugs. Such a core is many times slower."""
