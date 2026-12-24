# Open and save Fountain

## Why

Fountain is how a script leaves Écrit and how it comes in. The September app lost words both ways: it dropped the first line
of some scripts, notes moved and cut text vanished. Before projects and saving (step 3), reading and writing have to be
beyond doubt.

## What changes

- The core reads any Fountain file into paragraphs and writes them back. What the writer did not touch comes back byte for
  byte.
- Every file the core writes is read again before it counts as written. If a paragraph could not be stored as its kind, its
  words are there all the same, and the app is told which one it was.
- Several lines of pasted text are read as Fountain, so a pasted scene arrives as a heading, action, names and speeches.
- `python -m ecrit --check-script FILE...` says for each script whether it survives being opened and saved. It writes
  nothing. `--typing-test FILE` shows a script of one's own on the page.

## Not in this change

Saving to disk, projects and history (step 3). Page breaks and PDF (step 5). Comic pages and panels as such (step 9): until
then a comic script opens as a screenplay and is saved back unchanged. Editing the title page (step 13).

## Impact

New module `fountain` in `crates/ecrit-core`, with the parser files of `rustwell` (MIT) inside it. New functions in the
binding. Small changes to paste and to the start command.
