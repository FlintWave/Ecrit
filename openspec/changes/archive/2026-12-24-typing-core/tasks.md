# Typing core: tasks

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:subagent-driven-development. Read `design.md` here
> first; its Interfaces block is the contract. The wider spec is `../first-working-version/design.md`.

**Goal:** a plain window where someone types, pastes, drags and undoes while Rust holds the only editable script.

**Architecture:** `ecrit-core` holds the document, commands, undo and range edits, with no Python or Qt.
`ecrit-py` converts types and offsets. `ScriptPage`, a `QTextEdit`, turns input into commands and draws the notices.

**Tech stack:** Rust edition 2024, PyO3 0.30.1, PySide6-Essentials 6.12.1, proptest 1.12, getrandom for IDs, pytest, pytest-qt.

## Global constraints

- Commands name paragraphs by ID, never by index. Structural edits are recorded as themselves.
- The core counts code points; only `ecrit-py` converts to and from UTF-16. `\n` inside a paragraph is U+2028 in Qt.
- `ecrit-core` keeps `#![forbid(unsafe_code)]` and gains only `getrandom` as a dependency (`proptest` for tests).
- Qt's own undo is off. No key takes more than 16 ms from press to paint with 4,200 paragraphs.
- The binding releases Python's lock for anything that could take over 1 ms.
- Interface text is American English. Nothing under 14 px.

## Review focus

1. Emoji, flags and letters built from several code points: Backspace and arrows treat what a person sees as one letter as one letter.
2. Pasting 5 MB of text by accident: the window answers within 2 seconds and one undo removes it.
3. Pasted null characters, U+2028, U+2029 and lone line feeds: no page and core mismatch, no invisible characters left.
4. Selecting everything and pressing Delete: one empty Action paragraph remains, and typing continues.
5. Dragging a selection onto itself, or into its own middle: nothing changes and nothing is lost.

## 1. The document (Rust)

**Files:** `crates/ecrit-core/src/{lib,ids,paragraph,command,notice,document,snapshot}.rs`, tests in `crates/ecrit-core/tests/document.rs`.

- [x] 1.1 `ids.rs`: `ParaId`, `DraftId`, `SessionId` with `random()`, `Display` and `FromStr` as 32 lowercase hex characters. Test: 100,000 random IDs differ; text form round-trips; bad text is refused.
- [x] 1.2 `Document::apply(&mut self, &Command) -> Result<(Vec<Notice>, Vec<Command>), Refusal>` returns the notices and the exact reverse commands. One test per command and per `Refusal`, each asserting the document is unchanged after a refusal. A document always has at least one paragraph.
- [x] 1.3 `Document::apply_all(&mut self, &[Command])`: all or nothing. Test: the third of three is refused, and the document equals its earlier snapshot.
- [x] 1.4 `Snapshot` shares paragraphs through `Arc`. Tests: unchanged after 1,000 edits; `Send + Sync` asserted at compile time; taking one of 4,200 paragraphs stays under 200 microseconds in release.
- [x] 1.5 `tests/properties.rs` with proptest: a mirror updated only from notices equals the document after every command; applying the reverse commands restores it exactly; replaying the records on the first snapshot gives the last. 256 cases of up to 200 commands.

## 2. Editing ranges and undo (Rust)

**Files:** `crates/ecrit-core/src/{edit,undo,session}.rs`, tests in `crates/ecrit-core/tests/{edit,undo}.rs`.

- [x] 2.1 `edit::replace_range(&Document, DraftId, start, end, text, new_ids: &mut dyn FnMut() -> ParaId) -> Result<Vec<Command>, Refusal>`. `\r\n`, `\r`, `\n`, U+2029 split paragraphs; U+2028 becomes `\n` inside the paragraph; other control characters except tab are dropped. New paragraphs take the kind of the paragraph they split from. Tests: insert, erase inside one paragraph, erase across three (first keeps ID and kind), paste five lines over three paragraphs, empty text, reversed places, everything selected and deleted.
- [x] 2.2 `UndoLog` behind `trait UndoProvider { record, end_step, undo, redo, labels }`. Steps per the `undo-history` spec: 2,000 ms, 200 changes, sentence end (`.`, `!`, `?`, optional closing quote, then a space), cursor move, new paragraph. Labels: Typing, Erasing, Paste, Drop, Split Paragraph, Join Paragraphs, Change Type, Move Paragraphs, Delete, Insert.
- [x] 2.3 `Session` per the contract. Tests: every scenario in the `undo-history` spec by name; 10,000 random edits undone and redone exactly (5 seeds of 2,000).
- [x] 2.4 Criterion-free timing test in release, printed and asserted: one typed letter in 4,200 paragraphs, median under 20 microseconds, worst under 1 ms.

- [x] 2.5 Decisions D8 to D11: whole-line erasing, Enter at the start, joining an empty paragraph, `move_range`, `BadText`, and `Record.step`. Tests name each rule, and the fuzzer's own model is updated to match before it runs again.

## 3. The binding

**Files:** `crates/ecrit-py/src/{lib,convert,session}.rs`, `ecrit/_core.pyi`, `tests/test_core_binding.py`.

- [x] 3.1 Offset conversion both ways with a fast path for text without surrogate pairs. Tests with `"a😀é\u0301🇨🇦z"` at every UTF-16 offset; an offset inside a surrogate pair is refused.
- [x] 3.2 `Session` with `run`-level methods Python needs: `replace(start, end, text, origin, now_ms, anchor, cursor)`, `move_range(start, end, to, now_ms, anchor, cursor)`, `split(place, kind, now_ms, anchor, cursor)`, `change_kind(ids, kind, now_ms, anchor, cursor)`, `move(ids, after, now_ms, anchor, cursor)`, `labels()`, `undo(now_ms)`, `redo(now_ms)`, `end_step()`, `paragraphs() -> list[tuple[str, str, str]]`, `text(id)`, `version`. Every method is typed in `_core.pyi`, and a test compares the stub's names with the module's.
- [x] 3.3 A refusal raises `CoreRefusal` with plain words. A panic in Rust reaches Python as an exception and leaves the session refusing further edits with "The script core stopped".

- [x] 3.4 Findings of the first adversarial review and decisions D12 to D14: records per edit, words kept after a panic halfway, drops beside the selection, honest labels, the lock rule counting line breaks, invisible characters, the listed test gaps, `insert_paras`. Each fix starts from a failing test.
- [x] 3.5 Decisions added to D14 on 2026-12-24: `insert_paras(start, end, paras, origin, now_ms, anchor, cursor)` replaces a range in one step, part of one paragraph can be dropped at the edge of the next, lines after a page break and lines pasted in front of a heading are Action. The time Python's lock is held at the 200 line limit is measured.

## 4. The page

**Files:** `ecrit/ui/page/{__init__,script_page,places,look,drawing,clipboard}.py`, `ecrit/app/typing_test.py`, `ecrit/__main__.py`, tests in `tests/page/`.

- [x] 4.1 `ScriptPage(QTextEdit)` with `set_session(session)`. It keeps `ids: list[str]`, one per block. `apply(outcome)` draws notices through a `QTextCursor` inside one edit block and restores the selection. `look.py` gives each kind its margins, alignment and capitals.
- [x] 4.2 Input: `keyPressEvent`, `inputMethodEvent`, `insertFromMimeData`, `dropEvent`, `cut`, `paste`, the context menu and undo and redo keys all go through `_replace(start, end, text, origin)` or a named method. Erasing uses a probe cursor, so word and grapheme rules are Qt's own, except that a flag behind another emoji stays whole. Copy and cut put plain text on the clipboard, and `application/x-ecrit-paragraphs` with kinds, with IDs for whole paragraphs, and with the line breaks inside them. Paste uses that if it is valid, through `insert_paras` for paragraphs and `replace` for words, and the plain text otherwise.
- [x] 4.3 The guard from D1: `contentsChange` outside `apply` raises `PageDrift` when `ECRIT_STRICT=1`. Otherwise the change is sent to the core as an edit, the page is redrawn from the answer, and it is logged. Tests: a direct `QTextCursor` insertion, deletion and replacement across paragraphs, in both modes; in the second mode the words are in the core and one undo removes them.
- [x] 4.4 `tests/page/test_random.py`: 5 seeds of 2,000 edits (letters, emoji, accents, Chinese through input method events, Enter, Backspace, Delete, word erase, selections, paste with Windows and Unix endings, drops, paragraphs pasted with their kinds from good and damaged data, changes from outside at any position, kind changes, moves, undo, redo). After every edit the page's texts, kinds and IDs equal the core's. The seeds run as separate tests.
- [x] 4.5 One named test for each line of the Review focus, and one for each scenario in the `page-editing` spec.
- [x] 4.6 `tests/page/test_speed.py`: 4,200 paragraphs, 500 letters in the middle, key press through paint: worst under 16 ms, median under 4 ms. On CI only the median is checked, at 12 ms (25 ms on Windows), because shared machines stall.
- [x] 4.7 `python -m ecrit --typing-test [PAGES]` opens a plain window: the page, a line type box, Move Up and Move Down, Undo and Redo, the time of the last and the slowest key from press to paint, and a line reading "Test window. Nothing you type is saved."
- [x] 4.8 Findings of the page review of 2026-12-24, each fixed from a failing test:
  - the guard checks the paragraph that starts where a change ends, and never trusts a stale block of a composition (crash);
  - copied words keep their Shift+Enter line breaks when pasted in Écrit, also as part of a paragraph;
  - a drop is refused if the script changed, or another one was opened, since the drag began;
  - words marked by an input method are not erased when it gives up;
  - `set_session` first finishes pending work in the script that is being left;
  - words written from outside stay on the page if the core stops while taking them in;
  - copying takes in a pending outside change first; pasted paragraphs without a usable character are refused;
  - the line type shown is that of the selected paragraph, and the mouse wheel does not change it;
  - tests for the 15 planted bugs that were missed;
  - on CI, a wider limit for pasting 5 MB, and fonts for the offscreen tests on Windows.
- [x] 4.9 Findings of the desktop check (5.3), each fixed from a failing test: the middle mouse button pastes where the mouse is, and leaves a selection elsewhere alone; the page's description for screen readers is the line type alone, so that Orca says it when it changes; Ctrl+Y and Ctrl+Shift+Z redo on every system.

## 5. Proof

- [x] 5.1 Opus reviews try to make the page and the core disagree, and to lose or duplicate text: the core (done 2026-12-24, nothing lost), then the page (done 2026-12-24, ordinary editing lost nothing, rare faults fixed in 4.8).
- [x] 5.2 On a throwaway branch `trial/co-writer`, Loro runs beside the document while a simulated co-writer sends edits, splits, deletes and type changes during typing. Record in `openspec/research/` whether the cursor jumps, all copies end equal, and undo removes only the writer's own work. Delete the branch. Done 2026-12-24: Loro can be attached later and no stored format has to change. Undo of one's own work and speed need work then (`openspec/research/2026-12-24-co-writer-trial.md`).
- [x] 5.3 In a virtual machine with its own desktop: a real input method, real drag and drop, and the Orca screen reader reading the page. Record the result, or say plainly what could not be tested. Done 2026-12-24 on Fedora 45 with GNOME (`openspec/research/2026-12-24-desktop-check.md`).
- [x] 5.4 CI is green, the roadmap and umbrella change are ticked, and this change is archived.
