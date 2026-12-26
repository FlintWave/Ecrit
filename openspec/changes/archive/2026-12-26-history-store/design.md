# Design

Measured settings, schema and faults: `openspec/research/2026-12-24-sqlite-history.md`. Rules: sections 4 and 5 of the design in
`first-working-version`. How a whole project of several parts is stored and read back is decided in D5 of `project-backbone`.

## Parts

| Part | Does |
|---|---|
| `ecrit-core` | `Record.step` becomes optional. `Session::resume` starts a session from a full copy and the records after it |
| `ecrit-store/src/history/format.rs` | Records and full copies as documented JSON, format 1 |
| `.../history/database.rs`, `rows.rs`, `stretch.rs`, `check.rs` | One database file: append, read back in parts, pack, check. Used by one thread at a time |
| `.../history/folder.rs`, `open.rs`, `take_over.rs`, `erase.rs` | The folder of a history: opening, what is flushed, trouble, the second copy, erasing |
| `.../history/keeper.rs`, `waiting.rs` | What the app uses: takes edits without waiting and says how things stand. And what the threads share |
| `.../history/writer.rs`, `flushing.rs`, `watch.rs` | The threads: one writes, one flushes, one watches the other two |
| `ecrit-py` | `History`, `Session(paras, history)` and `Session.resume(history, draft)`. Edits go from the core to the keeper without passing through Python |

`ecrit-store` may touch the disk. The core still may not. `test_boundaries.py` checks both.

## Decisions

### D1. One database for each project, used by one process
Exclusive locking, set before anything else is read. A second process that wants the same history is refused with a reason, and
the caller decides what to do. The path comes from the caller; the crate knows no folders of its own.
In one process only one keeper has a folder. On Linux and macOS a process loses its locks on a file as soon as it closes that file
anywhere, so a second keeper would lose its lock without a sign when the first lets go of its files. It gets the folder when the
first is completely done with it. It waits up to a second for that, and is then refused like another process.

### D2. What is stored
The tables of the research note, with the part of the project (a draft, a plan document or the project itself) added to records and copies:
- `records`: one row for each part that an edit changes, with format, session, number in the session, how many rows of the same edit
  follow, time of day, part, version it was made to, origin, step, the draft that was open, the edit as JSON, and a checksum over the row
- `packs`: closed sessions, packed with zstd in frames of 100 edits, so that damage costs only those. Larger frames do not pack
  better
- `points`: where the whole project is known, at the start of a session and every 10,000 edits, whatever parts they are of. An edit
  with a great deal of text counts for several, one for about every 800 bytes. Each has the fields of the project and a list of all documents
- `copies`: full documents with IDs and kinds, made at a point if the document has changed since its last copy
- `files`: every script file the app has written, read or combined: draft, SHA-256, size, time of day, what happened to it (`started`,
  `finished`, `read`, `combined`), the number of the last edit it contains, room for the save counts of other computers, and a full
  copy with IDs when its script is not exactly the one after that edit. Also its frame: packed JSON with what surrounds the script
  in the file, that is `top` (byte order mark, title page, blank lines), `end` (blank lines, the settings of Beat) and `line_ending`,
  or `NULL` when it is the same as in the row before it of that draft. `safe-saving` and `project-folder` need it to know which
  version a file on the disk is
- `sessions`: session, version of Écrit, when it was opened and closed. Not closed means a crash
- `meta`: format and project ID, why the file was begun and which one it follows, what is still to be taken over or removed, and the
  edits that are lost for good. Any other number that is missing means damage

Plan documents share the one order of undo steps with the drafts. Ideas and the color key (step 12) can do so too, as parts or in rows with
a format number of their own. Rows of different formats can stand in one file.
A history made by a newer Écrit, by `user_version` or by the format of a row that is needed, is refused with a reason of its own. It is
never set aside, repaired, packed or changed, and no new history is started in its place.
After erasing, only the newest frame of each draft is left, because a title page can hold erased words too.
`FORMAT.md` has the exact SQL, the exact line of the file `flushed`, and one worked checksum.

The JSON is written for people too: names in place of numbers, IDs in hex. A test reads a stored history of format 1 that is kept
in the repository, so that later versions of the app can never lose the ability.

### D3. The writer never waits
An edit is handed to the writing thread through a queue and the key press goes on. The writing thread commits each one. The
flushing thread calls `sync_data` on the `-wal` file at most every 500 ms while something is new, and at once when asked.
`flush` returns when everything handed over before it is on the disk, or says that it is not. It looks whether the file is still in
its place, because what is flushed into a deleted file is gone after a power cut all the same.
It never says that something is safe that is not. Once the history is closed, and once a session has left out an edit, it says so every
time. When a file that somebody has deleted cannot even be read any more, `flush` and `close` say so to everyone, until the app has shown
which edits are gone (D13). After trouble it counts only when the new file has the rows about script files too.
The lock that handing over takes is held only for a few moves in memory. Of what is waiting, everything is written at once.

### D4. How things stand
At any time the keeper can tell: the last edit handed over, committed and flushed, and whether the history is being kept. A write
or flush that takes longer than a second counts as trouble while it lasts. A state change reaches the caller through a
callback, never through the typing path.
Both threads can be stuck in the disk at the same time. So a third one, which never touches it, looks how long they take, calls the
app, and goes through what was read for undo. It counts its own looks and not the clock, or a computer that wakes up would find every
disk hanging. The callback comes when something changes for the page or for undo, and not for every edit.

### D5. When it goes wrong
After any failed write or flush the file is not used any more: it is set aside under a name with the date, and a new one is started
from full copies of the whole project and the edits that are still in memory. What is in the old one comes over in small portions, the newest
first, and what is damaged there comes from the second copy. The old file goes when all of it could be read and nothing is missing
(D13). If that fails too, the keeper tries again every few seconds. Edits stay in memory until they are flushed, not only until they
are committed: after a failed flush nobody knows what became of the last ones. They wait for as long as it takes, however many they
are. One that waits takes 48 bytes, because the session has the same records for undo anyway.
The keeper looks every few seconds whether the path still leads to the file it has open. A file that was deleted or replaced can still
be read through the open one, so all of it is written once more before a new one is begun, byte for byte, as a file that was set aside.
Every file that was given up stays open for that until all of it has come over, whatever its fault was. So does every file that an
earlier repair has not finished with, from the start. If another file stands where the next opening would look first, that is set aside
too (D14).
The app can be killed at every step of that. The database is written under a `.new` name and flushed, then its `-wal` file, also when
that is empty, and only then both get their names. A `-wal` file under a `.new` name says that the database beside it is whole, and the
next opening finishes the work. No `-wal` file is removed while its database is not whole somewhere else.
If there is no room to write an old file once more, the new one is begun all the same, because it is small and new edits have to get to
the disk. Its number is higher than that of every file that is held. The old one stays open and is tried again, and until it is written
nothing in it is called safe. If a file that was deleted cannot be read any more through the open one, it is given up. `flush` and
`close` say so until everything else has come over and nothing is missing, or the app has shown what is lost.
Closing looks as well, before anything that takes long and once more when the file is closed. What is gone is saved first, however
short the time is, and `close` is only `Ok` when the next opening finds every edit. Otherwise it says why, and the keeper goes on trying,
also when nobody holds on to it any more, for as long as the program runs. After the last look the files are only held for some
microseconds longer, so a deletion that nobody notices is one that could as well have come right after closing.
The mark is only written on closing when the file it speaks of is still there.
What reads the history while that goes on (opening a draft, older steps, a question) waits for the new file, and what was read from the
old one is not mixed with it.
Trouble that comes back within a few seconds waits as long before the next attempt, so that a disk that fails again and again is not
filled with new files. The full copies come from a project that the keeper keeps for itself, never from a live session, which may have
stopped halfway. A mistake in one of the threads is trouble like any other. It is told as such and counted (`Standing.troubles`), because
nothing else would show that a new file was begun for no good reason. In a process that was forked off nothing is kept.
A file is known by its number. On a network share that can change while the file is open. So when both files have other numbers, it counts
whether what is written into the open `-wal` file is also in the one at that path. That was only tested with numbers that were noted
wrongly, not on a share.

### D6. Opening
In the order of the research note: settings, tables, newest number, newest point, records after it with their checksums, then packing
of closed sessions, and `quick_check` when nothing else is to do. Beside the database a small file holds the highest numbers of
edits and of rows about files that were flushed. If the database ends before them, the caller is told how many are missing. If that file
is missing or damaged, the caller is told that nobody knows. Where the history begins is known as well: with the first edit, or with
the one that erasing wrote down in the file. A file that ends too early is read up to there, though SQLite refuses it otherwise, and
packed edits are read up to the first page that cannot be. A new file that was whole, but had not got its name yet when the app was
killed, gets it now. A damaged database is set aside,
what can be read from it and from the second copy goes into a new one, and the caller is told, at every opening until the app says that
it has shown it (D13).

### D7. Undo after reopening
`Session::resume` takes the project at a point and the records after it and gives the session as it was: the same parts, steps, labels and
selections, the same redo, the same steps set aside. The new session has its own ID and starts a new step. It opens the draft that was
asked for, or else the one that was open last.
Not everything is read at once. At opening at least the last 10,000 edits are there, and everything that redo needs. Older ones are
read in the background when undo comes within 1,000 edits of the oldest, and added in front. The writer never waits for
that: the only sign is that undo goes on. If undo gets there first, the page asks again when they have arrived. If they are damaged, the
history is repaired once for them. If that does not bring them back, undo ends there and the session says why.
When a project opens there is a new point if anything was written since the last one. Only documents that have changed get a copy there. So
opening takes as long after a year in another draft as after a day in this one.
The core can tell whether the next undo step belongs to an earlier session, because step 7 pauses there.

### D8. Records without a step
An edit from outside that is not the writer's own (a co-writer, later) belongs to no undo step. `Record.step` is optional from the
first stored format on. What the app itself does in the writer's name, such as taking in an outside change, has a step.

### D9. Time
The core counts a clock that only goes forward. The store adds the time of day. A clock that was set back changes no order: that is
the row number.

### D10. The second copy
Made with `VACUUM INTO` under a temporary name when a session closes, looked through, flushed, and then renamed. If the project stays
open, that waits until nothing was written for some seconds, and an edit interrupts it. Without looking
through it, a byte that has changed unnoticed would get into both copies.
When it cannot be made because the disk is full, only the second copy waits, up to five minutes. Everything that belongs to the history
itself goes on, above all its full copies.

### D11. Erasing
As in the research note: a new numbered file without what is erased, flushed, before the old one, its `-wal`, the second copy and all
files set aside are removed. What was erased cannot be undone to any more, also not in the open session. If the power goes out
half-way, the next opening finishes the work or finds the old file whole, and says which. That it was finished is said once, also when
a file is left that cannot be removed. While a project is open, the keeper does it
between the edits, and lets go of what it has in memory. Every open session then has to forget the same. The caller learns which files could
not be removed, and the new file remembers that some are left, so that every opening tries again. The new file begins with a point of the
whole project. A draft can only be left out while no session is open, and stays if anything later names it. A session that is opened
while something is erased is read again afterwards.
What erasing does not bring over is gone with the old files. So if anything that stays cannot be read, or an edit is missing that was not
told yet, nothing is erased. The history is repaired, the caller is told, and erasing can be tried again.

### D12. A file from a stranger
A history can be damaged in any byte, or made by someone who means harm. Nothing in it decides how much memory or time is used.
`FORMAT.md` lists the bounds of what a file may hold. What goes beyond them is damage like any other: the file is set aside, and what
can be read goes into a new one. Besides:
- The schema has to be the one that Écrit makes, word for word, so no trigger, view or column can run anything. Rows are only read in
  ascending order, each query may take a number of steps that follows from the size of the file, and an index is never believed: a full
  copy it leads to has to be the one that was asked for, and one it does not know is looked for in the table.
- Edits that would unpack to far more than the bytes they take on the disk are not read back. Écrit makes a pack larger when so much is
  in it, so this never happens to a writer.
- Links and pipes in the folder are neither read nor written. A history that is one is refused, and nothing is changed.

**Honest work is never called damage.** Every bound in `FORMAT.md` comes with a calculation that says why no writer reaches it, and the
closest ones with a test that writes up to them. Two things look like bounds and are none:
- **How much work the edits are.** Someone pastes a novel without blank lines, which is one paragraph of 5 MB, and types in it. Every
  letter used to be looked for from the start of the paragraph, and 3,000 letters took 23 seconds to read back. A limit of some seconds
  then called the rest damaged. Now a script remembers the last place in a paragraph, so the next letter there costs next to nothing,
  and it counts the bytes that were moved and passed over. When going through the edits since the last full copy would move more than
  8 GB, a new copy is due, at the earliest after 500 edits. That takes 0.1 to 1.4 seconds on a good computer, because text is counted at
  5 GB a second and moved much faster.
- **How much is needed for undo and redo.** When more than 32 MB or 8 GB of work have been read on opening, no older edits are read than
  undo and redo need next. The rest comes when somebody gets there, like all older edits.

What a stranger makes can still be a great deal of work. So reading back goes on in portions: the thread that watches the disk looks at
it between them, what is taken over after trouble lets waiting edits pass after a tenth of a second, and opening a draft and erasing end
when nobody waits any more. Only one edit cannot be interrupted. How long that takes grows with its size and that of the script, and
not with one times the other (D13 of `project-backbone`), so it needs no bound.

### D13. What was found stays in the file
A repair has many steps, and the app can be killed between any two of them. What a step finds, what is lost and which files have to stay
is therefore written in the same transaction as what the step takes over. No step relies on what an earlier one found and kept in memory
only.
- **What came to light** is told at every opening until the app says that it has shown it. That is one call, and it takes back exactly
  what was shown: what came to light in between is still told. Every new file begins with what the one before it had not told yet.
- **What is lost** is stored for good: edits, rows about script files, and full copies. So it is told once and not after every later
  trouble.
- **A file that was set aside stays for good if anything in it could not be read,** also when the second copy had it, until the writer
  erases the history. Its number is stored, so no later repair, trouble or kill lets go of it. If something is missing and every file can
  be read, all of them stay: rows can vanish from a table without a sign of damage. Someone with better tools may still find it. The
  second copy is set aside then too, before a new one takes its place.
- If a file cannot say which earlier ones have to stay, all earlier ones do. If it cannot say what was already told, everything is told
  again.

### D14. Files of another history
Somebody can put files of another history into the folder: another project, or a copy of this one in which someone went on writing. They
can have the same names and the same edit numbers. Nothing of two histories is mixed, no file is lost, and it is told (D13).
- **What is ours.** A keeper knows the numbers of its files. After a kill the files say it: each names the one whose place it took. A
  file with a number that none of them names was put there by somebody. Below a file that is gone nobody can tell, and there it counts
  as ours unless its edits say otherwise.
- **Comparing edits.** Two files are compared at the highest edit number that both have. A session has a random ID and only one history
  goes on with it, so if that edit is the same, everything before it is too. If it is another edit, the file is left out. Our own files
  come first, so that what is compared with is ours. This reads one edit of each file, and only when there is something to take over
  or files were set aside.
- **A copy that went another way** is taken as ours up to the last edit that is the same. What is behind that stays where it is.
- **Its name.** It is set aside as `other-history`. It stays, and so do all other files that were there then, until the history is erased.
- **A `-wal` file without its database** is never used for another one, and only erasing removes it.
What cannot be told: another history takes the place of ours, and the app is killed in the moment before the keeper has noticed. That
looks the same as somebody who has changed the files while the app was closed. Then the history in the folder is opened.

### D15. What is tested on Windows
Windows does not let anybody delete, move or replace a file that a program has open, so there is nothing to hold there, and the tests in
which somebody does that cannot run. They are left out there with their reason, and the output says so. It is never a test that returns
at once, because that looks like one that has passed. `tests/test_no_stand_ins.py` refuses a test that is left out without a reason.
- **What carries this is tested itself:** `files_in_use_can_only_be_taken_away_where_they_are_held` tries to delete, move and replace the
  files in use, on every system. If Windows ever allowed that, it would fail.
- **What can happen on Windows runs there,** also the parts of these tests that only need a name which is still free:
  `another_history_in_front_of_ours_takes_nothing_away`, `another_history_in_front_can_come_while_a_new_file_is_begun`,
  `the_app_can_be_killed_at_every_step_when_another_history_is_in_front`, `whatever_the_disk_does_nothing_is_lost`.
- **The other way round,** half of the rounds of `whatever_the_disk_does_nothing_is_lost` hold no file on any system, as on Windows.

## Risks

- **A resumed session differs from the one that was closed.** A model test closes and reopens after every few random edits, with
  copies every 5 edits and packs of 3, and compares everything with a session that was never closed.
- **The format is for good.** It is reviewed before the change is merged, and the stored sample keeps it.
- **SQLite and zstd are C code.** Both are built in, with their versions pinned. The licenses go into the package.
