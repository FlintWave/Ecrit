# Keep every edit

## Why

Undo without a limit, recovery after a crash and automatic versions all need the same thing: a history on the disk that
cannot lose what was typed. Everything else in step 3 stands on it.

## What changes

- A new crate, `ecrit-store`, keeps the history of a project in one SQLite database in the app's data folder. Every edit is
  written as it happens and is safe from a power cut within half a second.
- Undo and redo work after closing and reopening as if the app had never been closed.
- If the history cannot be kept, typing goes on, the app is told, and it starts again as soon as it can.
- Everything before a date, or everything, can be erased so that no file of the app holds it any more.

## Not in this change

Saving the script file, outside changes, projects and drafts, all in the other parts of step 3. The windows for old versions
and for erasing (step 7).

## Impact

New crate `crates/ecrit-store`. In the core: records without a step, and starting a session from a history. In the binding: a
session that is kept.
