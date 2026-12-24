# Sample scripts

`../second_reader.py` reads all of them, and `../test_second_reader.py` compares what it reads with `expected/`, which
was written down by hand from the scripts. The licensed ones have no expectations and only have to be read.

## Ours

- `screenplay.fountain`: a short screenplay, "Low Water", with every element of https://fountain.io/syntax/
- `comic.fountain`: a comic of four pages with `.PAGE` and `.PANEL` headings
- `comic-johnston.fountain`: the same pages with `**PAGE 1**` and `_PANEL 1_`, as in Antony Johnston's template
- `languages.fountain`: scenes in French, German, Polish, Greek, Russian, Hebrew, Arabic, Japanese, Hindi and Korean
- `make_odd.py`: writes the files in `odd/`. Change them there, never in an editor
- `expected/`: one JSON file for each script above and in `odd/`, with the paragraphs or `refused`

## odd/

- `cr-only.fountain`: old Mac line endings
- `crlf.fountain`: Windows line endings
- `mixed-line-endings.fountain`: CRLF, LF and CR in one file
- `bom-title-page.fountain`: a byte order mark in front of a title page
- `bom-heading-first.fountain`: a byte order mark in front of a scene heading
- `no-final-newline.fountain`: ends in the middle of its last line
- `empty-file.fountain`: no bytes at all
- `crlf-note-closed-three-paragraphs-later.fountain`: a stray `[[` whose `]]` comes after blank lines
- `crlf-note-never-closed.fountain`: a `[[` with no `]]`
- `unclosed-cut-text.fountain`: a `/*` with no `*/`
- `windows-1252.fountain`: an old Windows encoding, refused
- `utf16-little-endian.fountain`: UTF-16 with a byte order mark, refused
- `utf16-big-endian.fountain`: the other byte order, refused
- `utf16-without-byte-order-mark.fountain`: mostly control characters when read as UTF-8, refused
- `utf16-without-byte-order-mark-cyrillic.fountain`: the same with few NUL characters
- `nul-characters.fountain`: NUL characters inside words
- `form-feed.fountain`: form feeds on a line of their own and inside a line
- `ctrl-z-at-the-end.fountain`: the end-of-file mark of DOS
- `non-breaking-spaces.fountain`: a line holding only a non-breaking space, and one inside a line
- `line-separator-u2028.fountain`: U+2028, U+2029, U+0085 and the vertical tab inside lines
- `word-joiner-inside-marks.fountain`: U+2060 keeps `[[` and `/*` from being marks
- `tabs.fountain`: tabs in front of action, names and speeches, and inside words
- `trailing-spaces.fountain`: spaces at the ends of a heading, action, a name and a speech
- `decomposed-accents.fountain`: accents written as separate characters
- `emoji.fountain`: emoji made of several code points
- `right-to-left.fountain`: Hebrew and Arabic with right-to-left marks
- `japanese-action-over-two-lines.fountain`: two lines without capitals that are not a name and a speech
- `hebrew-action-over-two-lines.fountain`: the same in Hebrew
- `cut-to-with-a-space.fountain`: `CUT TO: ` with a trailing space or a note behind it, which is action
- `ext-int-headings.fountain`: every spelling of an inside-and-outside heading
- `heading-with-no-blank-line-after.fountain`: text directly under a heading
- `fade-in-first.fountain`: `FADE IN:` as the first line is not a title page
- `panel-line-first.fountain`: `PANEL 1:` as the first line is not a title page
- `looks-like-something-else.fountain`: action that is nearly a heading, a transition or a name
- `heading-directly-under-a-section.fountain`: what counts as a blank line before
- `forced-name-with-nothing-below.fountain`: `@` makes a name even alone
- `page-breaks.fountain`: at the start, two in a row, longer than three, directly under text and beside words or a note
- `kinds-side-by-side.fountain`: many kinds with no more space between them than they need
- `blank-lines-holding-spaces.fountain`: empty lines with no, one, two and three spaces (Beat 80)
- `held-blank-line-in-a-speech.fountain`: two spaces keep a speech together (BetterFountain 168 and 237)
- `two-to-five-blank-lines.fountain`: before action, before headings and at both ends (Beat 112)
- `hand-typed-scene-numbers.fountain`: numbers on some headings only (BetterFountain 256)
- `title-page-indented-with-tabs.fountain`: authors and notes on indented lines (Starc 200)
- `blank-lines-before-the-title-page.fountain`: a title page that does not start on the first line
- `cut-text-stays-hidden.fountain`: cut text alone and inside a line (Starc 297)
- `note-over-several-lines.fountain`: `[[` with the text on later lines (Obsidian Fountain 43)
- `percent-comments.fountain`: `%%x%%` is ordinary text (Fountain Editor 57)
- `beat-settings-and-alternatives.fountain`: the hidden blocks of Beat
- `beat-settings-more-than-once.fountain`: several blocks at the end, and one with other words in it

## licensed/

Other people's files, unchanged. Each folder has the license in `LICENSE` and the source, date and credit in `SOURCE.md`.

- `der-beker/der_beker.fountain`: a short film script, CC BY 4.0
- `screenplain/dialogue.fountain`: an indented speech
- `screenplain/dual-dialogue.fountain`: two speakers at once
- `screenplain/extended-characters.fountain`: several writing systems
- `screenplain/forced-action.fountain`: `!`
- `screenplain/forced-transition.fountain`: `>`
- `screenplain/indentation.fountain`: action with leading spaces
- `screenplain/notes.fountain`: notes in every position
- `screenplain/page-break.fountain`: `====`
- `screenplain/parenthetical.fountain`: a parenthetical, with no final newline
- `screenplain/scene-numbers.fountain`: numbered headings
- `screenplain/sections.fountain`: sections and synopses
- `screenplain/simple.fountain`: a small scene
- `screenplain/title-page.fountain`: a title page followed by `FADE IN:`
- `screenplain/utf-8-bom.fountain`: a byte order mark
- `screenplay-tools/Append-output.fountain`: speeches indented with tabs
- `screenplay-tools/Lyrics.fountain`: lyrics inside and outside speeches
- `screenplay-tools/Transition.fountain`: transitions and near misses
- `screenplay-tools/TestFDX-FD.fountain`: a small two-scene script
- `screenplay-tools/TestFDX-FI.fountain`: the same with a title page

Not here: the Sintel script, because the page with its license refused to be read, and the Pepper&Carrot scenarios,
because their author has asked since October 2026 that nothing be derived from his work with AI.
