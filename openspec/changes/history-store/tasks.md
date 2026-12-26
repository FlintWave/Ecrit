# Tasks

Each task starts from failing tests. High risk: built by Opus, attacked by another Opus agent.

## 1. The core

- [x] 1.1 `Record.step` is optional (D8). Nothing else in the record changes.
- [x] 1.2 `Session::resume` from a copy and records (D7), with steps, redo, steps set aside, labels and selections. A record that does not fit is refused with its number, and nothing panics.
- [x] 1.3 Older steps can be added in front of a live session (D7). The core tells when it wants them, and whether the next undo belongs to an earlier session.

## 2. The database

- [x] 2.1 The crate, its pinned dependencies, licenses in the package, and the boundary test.
- [x] 2.2 Format 1 (D2): JSON both ways for every command, kind, origin and selection, with property tests, a description in `crates/ecrit-store/FORMAT.md`, and a stored sample that is read in a test for good.
- [x] 2.3 Open, append, copies, packs, files, reading back in parts, checksums, the mark for the last flushed edit (D1, D2, D6, D10). The script after any stored edit, and of any stored file, can be read back with its IDs.
- [x] 2.4 Damage: each case of section 5 of the research note, and what can still be read (D5, D6).
- [x] 2.5 Erasing (D11), with a search in every file and inside packed data, and with a kill at every step of it.

## 3. The keeper

- [x] 3.1 The two threads, `flush`, the states and the callback (D3, D4).
- [x] 3.2 Trouble: full disk, failed flush, disk that hangs, deleted or replaced file, second process (D5). Each with a control that shows the test can fail.
- [x] 3.3 The binding: a session that is kept, opening with resume, states for the page. Typing speed is as before.

## 4. Proof

- [x] 4.1 The model test under Risks, 10,000 rounds in CI and more by hand.
- [x] 4.2 500 kills of a real process with real records, in CI a few dozen. The controls fail.
- [x] 4.3 Power cuts with the harness of the research, adapted to the real code and kept in `tests/power/`, by hand: ext4 and btrfs, 300 each, with the controls.
- [x] 4.4 A year of writing, 1.5 million edits made by the real core: size, time to open, memory. The numbers go into the research note.
- [x] 4.5 An Opus agent that did not write it tries to lose an edit, to make undo differ, and to find an erased word. Findings fixed.
- [ ] 4.6 CI is green on three systems, and this change is archived.

## 5. After the second review

- [x] 5.1 The first fault of a file is told, and not hidden by one that follows from it.
- [x] 5.2 After a crash, what the app before had not flushed yet is flushed before it is called safe.
- [x] 5.3 What was found, what is lost and which files stay is stored with every step of a repair, until it was shown (D13). A kill at any moment hides nothing.
- [x] 5.4 `flush` and `close` say to every caller that edits are gone, until that was shown (D3). No edit has to make room any more.
- [x] 5.5 Erasing stops before it removes anything when something that stays cannot be read (D11).
- [x] 5.6 A file that was deleted while it was open is saved whatever fault is met first, and damage that is found on closing is told at the next opening (D5, D13).
- [x] 5.7 A second copy stays too when something is missing (D13).

## 6. After the third review

- [x] 6.1 No bound calls honest work damaged, and full copies come early enough where every edit is much work (D12). A novel in one paragraph is read back completely, in less than two seconds.
- [x] 6.2 When there is no room for the second copy, only that waits. The full copies in the history go on (D5).
- [x] 6.3 An unreadable page costs some milliseconds, and nothing that can be read behind it is given up, however many edits it hides.
- [x] 6.4 A history knows its first edit, so what is missing at the start is told too, and what was erased there is not (D6).
- [x] 6.5 A file that is too short costs only what was behind its end, and a page that is lost in packed edits only what comes after it.
- [x] 6.6 Files that only got other numbers, as on a network share, do not count as deleted (D5).
- [x] 6.7 The three longest tests of the store share their work among several that run at the same time. As many rounds as before.

## 7. After the fourth review

- [x] 7.1 Closing loses nothing when the files were deleted or replaced while they were open, at whatever moment, and says so when they cannot be saved (D5).

## 8. After the fifth review

- [x] 8.1 Files of another history are not mixed with ours, whenever they come into the folder. The files of both stay, and it is told (D14).
- [x] 8.2 Files that are still to be taken over are held from the start, so that deleting them loses nothing (D5).
- [x] 8.3 The app can be killed at every step of writing deleted files once more. Every edit is there at the next opening (D5).
- [x] 8.4 Without room for the old file a new one is begun all the same (D5).
- [x] 8.5 A second keeper in the same process gets the folder only when the first is completely done with it (D1).
- [x] 8.6 `flush` and `close` say when a deleted file was given up as unreadable (D5).
- [x] 8.7 A keeper that nobody holds on to goes on trying when the disk is full (D5).
- [x] 8.8 That erasing was finished is told once (D11).
- [x] 8.9 Long lists of lost edits take no noticeable time. Many damaged pages were measured, and need no bound of their own.
- [x] 8.10 The tests that could pass without the thing they test were made stricter.
