# rustwell, corrected

The scanner and the parser of [rustwell](https://github.com/frblo/rustwell) 0.4.0 by Fredrik Blomqvist and Emil
Hultcrantz, under the MIT license in `LICENSE`. Taken from the package on crates.io (SHA-256
`584e40225d4749e568c0bb8a4db0cf67afcf8541db42b91ce666c398168cc4e7`, commit `05df5b3410ed004a4be5aa27f16155f59571ef9e`).
The package has no license file, so `LICENSE` comes from that commit.

To compare with a later version: `parser.rs`, `parser/scanner.rs` and `screenplay.rs` stand here as in its `src` folder.
Its own tests for these files run with ours. Each correction has a test in `crates/ecrit-core/tests/fountain_read.rs`. The
decisions named here are those in `openspec/changes/fountain-file/design.md`.

## Left out

- Reading bold, italic and underline, and everything that makes PDF or HTML. `rich_string.rs` stands in for the first and
  keeps the text as it is written, so a tab stays a tab.
- `range.rs` stands in for `core::range::Range`, which needs Rust 1.96.

## Corrected in the scanner

- A `/*` that is never closed is text. It hid everything to the end of the file (D9).
- Notes and cut text are not nested. A `/*` inside a note is part of the note, and the first `]]` ends it (D14).
- A blank line that ends the search for `]]` may hold tabs, and characters that nobody can see. Two spaces hold it (D3).
- Characters that the document cannot hold are left out of the text by which a line is judged (D14).
- The last line is kept when it holds only a note or cut text.
- Everything takes linear time. Each `[[` or `/*` without an end was searched for to the end of the file, and finding a place in
  a line with many notes went through all of them.

## Corrected in the parser

- **Blank space** is spaces and tabs. A line with a non-breaking space is not blank. Two spaces hold a blank line only in a
  speech, and a tab holds none (D3).
- **Headings:** `EXT/INT` is one, and so is a heading with text directly below it. What stands there is action (D9, D14).
  `INT` with nothing but a space behind it is one too.
- **Transitions:** a space behind `CUT TO:` makes it action. The line below a transition was skipped, and its text was lost.
- **Names** end behind their brackets, so `JOHN (30s) walks in.` is none. A bracket that is never closed is part of the name, so
  small letters behind it make the line action. Names need a capital letter in front of the brackets, and text on the line
  below, not counting notes and cut text on lines of their own. `@` makes a name directly below action too, and out of a line
  that ends in `TO:` (D9, D14).
- **What needs no blank line above:** `#`, `=`, `!`, `>`, `~` and `@`, except in a speech. Headings, page breaks, natural
  transitions and natural names need one. A section, a synopsis, a page break and a note or cut text on lines of its own count as
  one (D14).
- **In a speech** a line with `~` is a lyric. A note or cut text on lines of its own does not end the speech (D14).
- **Action:** `!` is a mark on every line of a paragraph and not only on its first. Without that, an action paragraph with a later
  line such as `=x` could not be written.
- **Page breaks** hold nothing but `=`. `=== x` was a page break, and its text was lost. It is a synopsis (D14).
- **Synopses** are one line each.
- **The title page** starts with a known key, may have blank lines above it and ends at the first blank line. A line without a key
  goes on with the value above. Notes and cut text mean nothing in it, so that a mark there cannot reach into the script (D8, D14).
  A word joiner (U+2060) holds what would mean nothing: an empty line, blank space at the edge of a value, and as the first key one
  that is not known. The first key is known by its name, without characters that nobody can see.

What has no decision named here is under D2 in `openspec/changes/archive/2026-12-26-project-backbone/design.md`.

Tests of its own that were changed for this: unclosed cut text, cut text inside notes, `!` below action, two synopses in a row,
and a line with only a tab in a speech.
