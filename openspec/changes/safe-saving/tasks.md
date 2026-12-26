# Tasks

Starts when `history-store`, `project-backbone` and `combine-versions` are merged. High risk: built by Opus, attacked by another Opus agent.

## 1. Files

- [x] 1.1 Reading a file again with known IDs (D5). Closing, opening and saving gives the same bytes, also for paragraphs that Fountain stores differently.
- [x] 1.2 The folder that was opened once, and links (D3).
- [ ] 1.3 The swap and the spare (D1, D2), permissions, attributes, hard links, on three systems.
  Built, and shown on Linux. Open until the CI is green on macOS and Windows.
- [ ] 1.4 The rare cases that long random runs still find when a file is read again, and a title field with control characters between its lines, which
  loses a line break. Each has a test of its own.

## 2. The open script

- [ ] 2.1 Opening in every state of the table (D5), each from a prepared folder.
- [ ] 2.2 Saving in the order of D1, with a kill between any two steps. What a failed save has left beside the script is dealt with after the next good one, too.
- [ ] 2.3 When it saves (D4), and one save at a time.
- [ ] 2.4 Outside changes (D6), questions, and an open composition. A file that another program is still writing, in pieces and with pauses.
- [ ] 2.5 Closing (D7), a copy elsewhere, states (D8), and a test with a very large script (D9).
- [ ] 2.6 A folder or a script that is moved, renamed, put into the trash or replaced while it is open (D10).

## 3. The app

- [ ] 3.0 Jobs that have to be finished (`project-backbone` D7): never dropped, run in order, and closing waits for them and says so if one cannot end. Saving is their
  first user. `ecrit/app/jobs.py` has only jobs for the screen until then.
- [ ] 3.1 The live project saves by itself, and closing waits for it. The table for a changed file in `project-backbone` D10 is replaced.
- [ ] 3.2 The plain window with a line for the state, recovered words and questions. `tests/program/` saves, and finds the words in the file. Typing speed is as before.

## 4. Proof

- [ ] 4.1 500 kills of the real app at random moments, during typing and saving, each followed by opening and comparing with what was typed.
- [ ] 4.2 300 power cuts each on ext4, btrfs and FAT during real saves, with controls that fail.
- [ ] 4.3 Full disk, read-only file and folder, failed flush, a disk that hangs for five seconds, a folder that disappears.
- [ ] 4.4 Another program that saves at random moments, and two copies of the app on one file: every word typed in either is in the script or in a kept version.
- [ ] 4.5 A folder prepared by an attacker: links, pipes, huge files, names with odd characters. Nothing outside the folder is touched.
- [ ] 4.6 An Opus agent that did not write it tries to lose a word. Findings fixed.
- [ ] 4.7 CI is green on three systems, and this change is archived.
