# Tasks

Built on `feat/history-store`, on the branch `backbone/project`. Each task starts from failing tests and ends with the program running. High risk: groups 1 and
2 are built by Opus, and the whole is attacked by another Opus agent. A part of `BACKBONE.md` is marked connected in the commit that proves it.

## 1. The core holds the project

- [x] 1.1 Parts with paragraphs and fields, `set_field` and `add_part` (D1). Every existing test passes for a draft, and the random tests also run on several parts.
- [x] 1.2 The title page as fields, read and written (D2). All sample scripts still come back byte for byte.
- [x] 1.3 Undo, redo and setting aside over all parts (D3), and edits of several parts (D4), against the slow model.

## 2. The history keeps the project

- [x] 2.1 Format 1 with parts, fields, the open draft and points (D5), in `FORMAT.md` and in the stored sample. Everything the core has is kept, so nothing is refused any more because there is no place for it.
- [x] 2.2 Reading back, resuming, older steps, erasing and repairing, for whole projects. All tests of `history-store` pass in the new form.
- [x] 2.3 The binding: one `Project` with parts, snapshots and the word count. A keystroke through Python costs no more than before.
- [x] 2.4 Repairs after the fourth review (`history-findings-4.md`, D5): edits of several parts under damage and a point after each of them; what was found is written
  with the point that makes it permanent; a repair never begins one file after another; copies from before a new beginning do not count; lost copies name their part;
  the project ID tells whose file it is. Each has a test that failed first, and the weak tests that the review names can fail now.
  CI on Linux is red since 2.2 (run 51862545884): `tests/hostile.rs` took 280 s on two cores and two of its files 202 and 207 MB, where 200 are allowed. Find out how much
  of that is the store and how much the test itself holds, and make both smaller. Neither limit is raised to make it pass.
- [x] 2.5 No limit that a writer can reach (D13): files of any size, no change refused for its size, nothing dropped while the disk hangs, and undo after damage as far
  back as it can be had. `TooLarge` and `TooMuch` are gone for everything that Écrit makes itself. The bounds for damaged files grow with the file, and the memory in
  `tests/hostile.rs` is measured without what the test itself holds.

## 3. The program

- [x] 3.1 `python -m ecrit FILE` opens the plain window with the page, keeps the history (D10), closes in order (D9), and brings everything back. `tests/program/` does this with real keys, once closing it and once killing it (D12).
- [x] 3.2 The live project (D6): the page on a live part, two pages on one part, batches after painting, the scene list as the first listener. After 10,000 random edits the list and both pages equal the core.
- [x] 3.3 Jobs (D7) with the word count as the first. A job that sleeps for half a second delays no key.
- [x] 3.4 The command table (D8), and the menu, buttons and keys of the window made from it. With it: the list of scenes within reach in a
  narrow window and with large text, and headings in the list in capitals as on the page (D11).
- [x] 3.5 Settings and trouble (D9): a mistake in a slot, a listener and a job each reach the message row and the log.
- [x] 3.6 Plan documents and the title in the window (D11). The test undoes across script, plan and title, and again after a restart.

## 4. Proof

- [x] 4.1 The limits of step 1 hold with everything connected: 16 ms worst from key to screen at 120 pages. Going from a plan document back to the script has
  a limit of its own, 100 ms (D12). Measured last on 2026-12-26: a letter takes 1 ms, the slowest key took 11.5 ms, and going back to the script 53 ms.
- [x] 4.2 The open proofs of `history-store` (its tasks 4.2 to 4.4), run on whole projects and on the real program.
- [x] 4.3 An Opus agent that did not write it tries to lose a word, to make two views differ, and to make undo surprise the writer. Findings fixed.
- [x] 4.4 The two Fountain readers agree on random texts. They differed on about one text in eight. Each kind of difference is decided, by `fountain-file` or under D2,
  and the reader that was wrong is corrected. `tests/test_compare_readers.py` compares them in CI, and `tests/compare_readers.py --random` does it with as many texts as wanted.
- [x] 4.5 CI is green on three systems. `history-store` and this change are merged and archived, and five more parts in `BACKBONE.md` are connected. Saving stays missing until `safe-saving` and `project-folder`.
