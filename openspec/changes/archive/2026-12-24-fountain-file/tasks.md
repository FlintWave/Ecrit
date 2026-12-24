# Tasks

Each task starts from failing tests. High risk: a mistake here loses a writer's words, so an Opus agent builds groups 1 to 3
and another one attacks them.

## 1. Reading

- [x] 1.1 Vendor the scanner and parser of `rustwell` with its license and a README of changes. No new dependency in `Cargo.toml`. Its own tests for these files run in ours.
- [x] 1.2 The view with LF endings and the corrections of D9, each with a test.
- [x] 1.3 `read`: paragraphs with kinds and texts (D2), blank lines (D3), title page (D8), line endings, byte order mark, refusal of other encodings (D10), hidden blocks (D13). One test per row of the syntax table in the research, and one per case that must survive.
- [x] 1.4 Property test: every visible character of a random file is in the title page or in exactly one paragraph, in order.

## 2. Writing

- [x] 2.1 `Source` and copying of what is untouched (D1, D4). Every fixture opens and saves with the same bytes. One edit changes one paragraph's bytes. Edit and undo gives the original bytes.
- [x] 2.2 Plain spelling and force marks for every kind (D5), and reading again (D6). Every pair of kinds next to each other, each with awkward texts, comes back the same.
- [x] 2.3 Words before kinds (D7), with a test for each case Fountain cannot express.
- [x] 2.4 Property tests: random scripts written and read back; random edits, splits, joins, moves, kind changes and undo on real scripts, saved and opened after each round, 20,000 rounds in CI and more by hand.
- [x] 2.5 Speed: a 120-page script is read in under 5 ms and written in under 10 ms in a release build. The odd files under Risks each take under a second.

## 3. The binding and the start command

- [x] 3.1 `read_fountain(data)`, `write_fountain(session, source)` and their types in `_core.pyi`. Refusals in plain words. Python's lock is released while they work.
- [x] 3.2 `python -m ecrit --check-script FILE...`: one line per file, "comes back unchanged" or what differs and where. It exits with 1 if any differs and never writes to a file.
- [x] 3.3 `python -m ecrit --typing-test FILE` opens a script of one's own in the test window. Nothing is saved, and the window says so.
- [x] 3.4 Pasting text with the shape of a script (D12), in the core and on the page, in one undo step.

## 4. Proof

- [x] 4.1 Our own sample scripts in `tests/scripts/`: a short screenplay that uses every element, a comic in the `.PAGE` spelling, one in Antony Johnston's style, and a folder of odd files. Openly licensed scripts from section 6 of `openspec/research/2026-12-24-fountain-files.md`, in a folder of their own with their licenses and credits. The odd files are its list of test cases and the losses that writers report in other programs.
- [x] 4.2 A second reader, written by another agent from the syntax page alone, agrees with ours on all samples and on 100,000 random files, or the difference is explained in the research note.
- [x] 4.3 An Opus agent that did not write the code tries to lose, change or move a word. Findings fixed.
- [x] 4.4 Every Fountain script found on this computer and the fountain.io samples pass `--check-script`. None of them goes into the repository without an open license.
- [x] 4.5 CI is green on three systems, the roadmap is updated, and this change is archived.
