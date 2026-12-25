# Design

Measured settings, schema and faults: `openspec/research/2026-12-24-sqlite-history.md`. Rules: sections 4 and 5 of the design in
`first-working-version`.

## Parts

| Part | Does |
|---|---|
| `ecrit-core` | `Record.step` becomes optional. `Session::resume` starts a session from a full copy and the records after it |
| `ecrit-store/src/history/format.rs` | Records and full copies as documented JSON, format 1 |
| `.../history/database.rs`, `rows.rs`, `stretch.rs`, `check.rs` | One database file: append, read back in parts, pack, check. Used by one thread at a time |
| `.../history/folder.rs`, `open.rs`, `take_over.rs`, `erase.rs` | The folder of a history: opening, what is flushed, trouble, the second copy, erasing |
| `.../history/keeper.rs` | The threads: one writes, one flushes. Takes edits without waiting and says how things stand |
| `ecrit-py` | `Session.keep(history)`. Edits go from the core to the keeper without passing through Python |

`ecrit-store` may touch the disk. The core still may not. `test_boundaries.py` checks both.

## Decisions

### D1. One database for each project, used by one process
Exclusive locking, set before anything else is read. A second process that wants the same history is refused with a reason, and
the caller decides what to do. The path comes from the caller; the crate knows no folders of its own.

### D2. What is stored
The tables of the research note, with the draft added to records and copies:
- `records`: one row for each edit with format, session, number in the session, time of day, version it was made to, origin,
  step, draft, the edit as JSON, and a checksum over the row
- `packs`: closed sessions, packed with zstd in frames of 100 edits, so that damage costs only those. Larger frames do not pack
  better
- `copies`: full scripts with IDs and kinds, at the start of a session, every 10,000 edits, and before large outside changes
- `files`: every script file the app has written, read or combined: draft, SHA-256, size, time of day, what happened to it (`started`,
  `finished`, `read`, `combined`), the number of the last edit it contains, room for the save counts of other computers, and a full
  copy with IDs when its script is not exactly the one after that edit. Also its frame: packed JSON with what surrounds the script
  in the file, that is `top` (byte order mark, title page, blank lines), `end` (blank lines, the settings of Beat) and `line_ending`,
  or `NULL` when it is the same as in the row before it of that draft. `safe-saving` and `project-folder` need it to know which
  version a file on the disk is
- `sessions`: session, version of Écrit, when it was opened and closed. Not closed means a crash
- `meta`: format and project ID, why the file was begun and which one it follows, what is still to be taken over or removed, and the
  edits that are lost for good. Any other number that is missing means damage

`draft` may be `NULL`: plan documents, ideas and the color key (step 12) will share the one order of undo steps, in rows with a format
number of their own. Rows of different formats can stand in one file.
A history made by a newer Écrit, by `user_version` or by the format of a row that is needed, is refused with a reason of its own. It is
never set aside, repaired, packed or changed, and no new history is started in its place.
After erasing, only the newest frame of each draft is left, because a title page can hold erased words too.
`FORMAT.md` has the exact SQL, the exact line of the file `flushed`, and one worked checksum.

The JSON is written for people too: names in place of numbers, IDs in hex. A test reads a stored history of format 1 that is kept
in the repository, so that later versions of the app can never lose the ability.

### D3. The writer never waits
An edit is handed to the writing thread through a queue and the key press goes on. The writing thread commits each one. The
flushing thread calls `sync_data` on the `-wal` file at most every 500 ms while something is new, and at once when asked.
`flush` returns when everything handed over before it is on the disk, or says that it is not.

### D4. How things stand
At any time the keeper can tell: the last edit handed over, committed and flushed, and whether the history is being kept. A write
or flush that takes longer than a second counts as trouble while it lasts. A state change reaches the caller through a
callback, never through the typing path.

### D5. When it goes wrong
After any failed write or flush the file is not used any more: it is set aside under a name with the date, and a new one is started
from a full copy of the script and the edits that are still in memory. What is in the old one comes over in small portions, the newest
first, and what is damaged there comes from the second copy. The old file goes when nothing of it was lost. If that fails too, the keeper tries again every few
seconds. Edits stay in memory until they are committed. At most 200,000 wait there, then the oldest make room for a full copy.
The keeper looks every few seconds whether the path still leads to the file it has open.

### D6. Opening
In the order of the research note: settings, tables, newest number, newest copy, records after it with their checksums, then packing
of closed sessions, and `quick_check` when nothing else is to do. Beside the database a small file holds the highest numbers of
edits and of rows about files that were flushed. If the database ends before them, the caller is told how many are missing. If that file
is missing or damaged, the caller is told that nobody knows. A damaged database is set aside,
what can be read from it and from the second copy goes into a new one, and the caller is told.

### D7. Undo after reopening
`Session::resume` takes a full copy and the records after it and gives the session as it was: the same script, steps, labels and
selections, the same redo, the same steps set aside. The new session has its own ID and starts a new step.
Not everything is read at once. At opening at least the last 10,000 edits are there, and everything that redo needs. Older ones are
read in the background when undo comes within 1,000 edits of the oldest, and added in front. The writer never waits for
that: the only sign is that undo goes on.
The core can tell whether the next undo step belongs to an earlier session, because step 7 pauses there.

### D8. Records without a step
An edit from outside that is not the writer's own (a co-writer, later) belongs to no undo step. `Record.step` is optional from the
first stored format on. What the app itself does in the writer's name, such as taking in an outside change, has a step.

### D9. Time
The core counts a clock that only goes forward. The store adds the time of day. A clock that was set back changes no order: that is
the row number.

### D10. The second copy
Made with `VACUUM INTO` under a temporary name when a session closes, looked through, flushed, and then renamed. Without looking
through it, a byte that has changed unnoticed would get into both copies.

### D11. Erasing
As in the research note: a new numbered file without what is erased, flushed, before the old one, its `-wal`, the second copy and all
files set aside are removed. What was erased cannot be undone to any more, also not in the open session. If the power goes out
half-way, the next opening finishes the work or finds the old file whole, and says which. The caller learns which files could
not be removed, and the new file remembers that some are left, so that every opening tries again.

## Risks

- **A resumed session differs from the one that was closed.** A model test closes and reopens after every few random edits, with
  copies every 5 edits and packs of 3, and compares everything with a session that was never closed.
- **The format is for good.** It is reviewed before the change is merged, and the stored sample keeps it.
- **SQLite and zstd are C code.** Both are built in, with their versions pinned. The licenses go into the package.
