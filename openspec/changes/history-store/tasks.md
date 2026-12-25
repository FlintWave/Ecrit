# Tasks

Each task starts from failing tests. High risk: built by Opus, attacked by another Opus agent.

## 1. The core

- [x] 1.1 `Record.step` is optional (D8). Nothing else in the record changes.
- [x] 1.2 `Session::resume` from a copy and records (D7), with steps, redo, steps set aside, labels and selections. A record that does not fit is refused with its number, and nothing panics.
- [x] 1.3 Older steps can be added in front of a live session (D7). The core tells when it wants them, and whether the next undo belongs to an earlier session.

## 2. The database

- [ ] 2.1 The crate, its pinned dependencies, licenses in the package, and the boundary test.
- [ ] 2.2 Format 1 (D2): JSON both ways for every command, kind, origin and selection, with property tests, a description in `crates/ecrit-store/FORMAT.md`, and a stored sample that is read in a test for good.
- [ ] 2.3 Open, append, copies, packs, files, reading back in parts, checksums, the mark for the last flushed edit (D1, D2, D6, D10). The script after any stored edit, and of any stored file, can be read back with its IDs.
- [ ] 2.4 Damage: each case of section 5 of the research note, and what can still be read (D5, D6).
- [ ] 2.5 Erasing (D11), with a search in every file and inside packed data, and with a kill at every step of it.

## 3. The keeper

- [ ] 3.1 The two threads, `flush`, the states and the callback (D3, D4).
- [ ] 3.2 Trouble: full disk, failed flush, disk that hangs, deleted or replaced file, second process (D5). Each with a control that shows the test can fail.
- [ ] 3.3 The binding: a session that is kept, opening with resume, states for the page. Typing speed is as before.

## 4. Proof

- [ ] 4.1 The model test under Risks, 10,000 rounds in CI and more by hand.
- [ ] 4.2 500 kills of a real process with real records, in CI a few dozen. The controls fail.
- [ ] 4.3 Power cuts with the harness of the research, adapted to the real code and kept in `tests/power/`, by hand: ext4 and btrfs, 300 each, with the controls.
- [ ] 4.4 A year of writing, 1.5 million edits made by the real core: size, time to open, memory. The numbers go into the research note.
- [ ] 4.5 An Opus agent that did not write it tries to lose an edit, to make undo differ, and to find an erased word. Findings fixed.
- [ ] 4.6 CI is green on three systems, and this change is archived.
