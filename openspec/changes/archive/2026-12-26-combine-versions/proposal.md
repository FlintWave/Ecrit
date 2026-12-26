# Combine two versions of a script

## Why

A script file changes behind the app's back: in another editor, through a cloud folder, on the writer's other computer. The app has
to take that in without losing or doubling a word, and without giving one scene the notes and history of another. The same
code will compare drafts (step 10).

## What changes

- The core can tell which paragraph of a new file is which paragraph of the script it knows, also after lines were moved,
  split, joined, renamed or rewritten.
- The core can combine two versions that grew from a shared one. The result is the same on every computer, and it is applied
  as one step that can be undone.
- Where both sides changed the same line, one stands and the other is kept in a note directly below it.

## Not in this change

Noticing that a file has changed, choosing the version to compare with, and the messages for the writer (`safe-saving`,
`project-folder` and step 7). Plan documents (step 12).

## Impact

New module `combine` in `crates/ecrit-core`, and in `fountain` the script as its file will be read. The title page changes through `set_field`.
No new library. No change for the page.
