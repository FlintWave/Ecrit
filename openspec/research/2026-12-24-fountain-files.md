# Research: Fountain files that survive opening and saving

Every link was read on 2026-12-24. **[ran]** means I ran it here on small samples. **[code]** means I read it in source
code and did not run it. **[says]** is what a page or issue states. **[inferred]** is my conclusion. It extends section 5 of
`2026-12-23-screenplay-layout-and-editing.md`.

## Conclusions

1. `rustwell` 0.4.0 is still the newest, still MIT, and all five known gaps remain. **[ran]** It has more faults than we
   knew. A file with old Mac line endings reads as one big title page with no script. In a Windows file, a stray `[[`
   swallows paragraphs across blank lines. A byte order mark turns a first-line heading into action.
2. The specification says extra blank lines print. The open-source apps I checked mostly drop them on screen or in the PDF.
   **[ran/code]** Keeping them in the file is essential. Counting them on the page will make some scripts longer here than
   in those apps.
3. No app I ran handles encodings safely. Refusing anything but UTF-8, with a clear message, is the right first step.
4. The usual round-trip losses are line endings, the final newline, blank lines, hidden blocks added by other apps, and
   text that an app silently cannot hold.
5. Keeping the original bytes per block is the common technique. Its reported faults are all at the edges: line endings,
   byte order mark, final newline, and blank space that belongs to no block.
6. Very little sample script material is freely licensed. Big Fish and the other fountain.io samples should stay local.

## 1. rustwell

- Newest release is 0.4.0 of 2026-12-01, MIT, with no commits since. [crates.io](https://crates.io/api/v1/crates/rustwell),
  [repository](https://github.com/frblo/rustwell) **[says]**
- Still wrong **[ran]**: `EXT/INT.` is action (`EXT./INT.` works); `INT. HOUSE - DAY` with text on the next line is a name
  and speech; `CUT TO:` with a trailing space is a transition; `FADE IN:` is a title page; extra blank lines belong to no
  element.
- New findings **[ran]**:
  - Lines ending only in CR: 0 elements, everything becomes the title page. The scanner splits on LF only **[code]**.
  - CRLF: element ranges include the CR. A `[[` closed several paragraphs later becomes one note, because a line holding
    only CR does not count as empty. The same text with LF stays three paragraphs.
  - Byte order mark: a first-line `INT.` heading becomes action, and a `Title` key is read with the mark glued to it, so our
    known-key test would fail.
  - A blank line before `Title:` turns the title page into action.
  - In writing without capital letters, two lines of action become a name and speech (tried with Japanese). The `looks like
    a name` test only asks for letters and no lower case **[code]**.
  - An unclosed `/*` hides everything to the end of the file.
  - NUL, form feed and non-breaking spaces pass through; text that is not UTF-8 cannot be passed in at all.
- Accented and Japanese text kept correct positions, and every non-blank character was covered.
- No open issue reports wrong positions or lost text. Open ones are about features and a parser rewrite
  ([#83](https://github.com/frblo/rustwell/issues/83), [#85](https://github.com/frblo/rustwell/issues/85)); #83 says the
  old parser deleted notes and tracked lines only. A specification of rustwell's own choices is wanted
  ([#92](https://github.com/frblo/rustwell/issues/92)). **[says]** Expect upstream to keep moving under our copy.
  **[inferred]**

## 2. Extra blank lines

The [syntax page](https://fountain.io/syntax/), word for word **[says]**:

- Action: "Action also respects vertical whitespace. Any number of empty lines in the Fountain file will be passed
  faithfully through to the formatted output as empty Action lines." Also: "Fountain respects your line-by-line decision to
  single or double-space, taking every carriage return as intentional."
- Before scene headings, nothing about extra lines. Only: "A Scene Heading always has at least one blank line preceding it."
- Start and end of file, nothing about blank lines. Only: "The optional Title Page is always the first thing in a Fountain
  document." and "Just drop down two lines and start writing your screenplay."

| App | Two or more blank lines | Basis |
|---|---|---|
| Screenplain | Collapsed to one; 40 headings gave 5 pages either way | **[ran]**, [code](https://github.com/vilcans/screenplain/blob/ce77b42/screenplain/parsers/fountain.py) |
| Afterwriting | Merged by default, 6 pages either way; with "merge empty lines" off, kept, 7 pages | **[ran]**, [code](https://github.com/ifrost/afterwriting-labs/blob/f1912c0/js/core/model/settings.js) |
| fountain-js | Not present in its tokens or HTML | **[ran]**, [code](https://github.com/jonnygreenwald/fountain-js/blob/a0e57b7/src/lexer.ts) |
| Beat | Page layout skips empty lines and uses its own spacing; space before headings is a setting, default 2. A user asked for triple spaces; the author said they work for forcing a break | **[code]** [layout](https://github.com/lmparppei/Beat/blob/239a783/Frameworks/BeatPagination2/BeatPagination2/Pagination/BeatPagination.m), **[says]** [#70](https://github.com/lmparppei/Beat/issues/70); page count not run |
| Slugline | Asks for "one, and only one, empty line" between elements; one or two lines before headings is a setting that strongly affects page count | **[says]** [help](https://www.slugline.co/writing) |
| Fade In | Changelog 4.0.12: Fountain import "treats non-printing lines as blank (in some cases) à la Highland" | **[says]** [changelog](https://www.fadeinpro.com/page.pl?content=changelog_old); result unknown |
| Highland | No documented rule found | unknown |
| Final Draft | Its help page refused the fetch. A search excerpt says it cannot import Fountain | unconfirmed [page](https://kb.finaldraft.com/hc/en-us/articles/15575076862228-Can-Final-Draft-import-a-file-written-in-a-Fountain-based-screenwriting-program) |

## 3. Encodings and odd files

| Input | Screenplain | Afterwriting | fountain-js, fed text decoded as UTF-8 |
|---|---|---|---|
| UTF-8 with byte order mark, CRLF, CR only | fine | fine | fine |
| Windows-1252 | stops with a decode error | makes a PDF with the accented characters missing | replacement characters |
| UTF-16 | stops with a decode error | makes a PDF, with characters missing | garbage |
| NUL, control characters | not checked | text in the PDF is damaged | kept |

All **[ran]**. Screenplain can be told another encoding on the command line, and turns tabs into four spaces
([main](https://github.com/vilcans/screenplain/blob/ce77b42/screenplain/main.py)) **[code]**.

- Beat opens files as UTF-8 only ([BeatDocument](https://github.com/lmparppei/Beat/blob/239a783/Frameworks/BeatCore/BeatCore/BeatDocument.m)).
  It turns CRLF into LF on reading and joins lines with LF on saving, so a Windows file changes on every line. It does not
  split on CR alone
  ([parser](https://github.com/lmparppei/Beat/blob/239a783/Frameworks/BeatParsing/BeatParsing/Parsing/ContinuousFountainParser.m)). **[code]**
- Trelby opens UTF-8 only, turns every line ending into LF and deletes cut text on import
  ([import](https://github.com/trelby/trelby/blob/master/trelby/myimport.py),
  [util](https://github.com/trelby/trelby/blob/master/trelby/util.py)). **[code]**
- Fountain.io's own Brick & Steel sample mixes CRLF and LF, so mixed endings are normal. **[ran]**
- I found nothing on how Highland, Fade In or WriterSolo treat encodings.

## 4. Losses writers report

| Report | Test it gives us |
|---|---|
| Blank lines vanished in Beat's FDX export ([Beat 112](https://github.com/lmparppei/Beat/issues/112)) | blank lines survive export |
| One space on an "empty" line made the blank line disappear from print ([Beat 80](https://github.com/lmparppei/Beat/issues/80)) | blank lines holding 0, 1, 2 and 3 spaces |
| Two-space blank line in a speech not printed ([BetterFountain 168](https://github.com/piersdeseilligny/betterfountain/issues/168), [237](https://github.com/piersdeseilligny/betterfountain/issues/237)) | held blank line in dialogue |
| Numbering on save wrote `#1#` into unrelated files ([BetterFountain 256](https://github.com/piersdeseilligny/betterfountain/issues/256)) | saving changes only what was asked |
| Title page author and notes not imported ([Starc 200](https://github.com/story-apps/starc/issues/200)) | Big Fish title page, tab-indented values |
| Cut text appears as script ([Starc 297](https://github.com/story-apps/starc/issues/297)) | `/* */` stays hidden and stays in the file |
| Notes over several lines unsupported ([Obsidian Fountain 43](https://github.com/bgrundmann/obsidian-fountain/issues/43)) | `[[` with the text on later lines |
| Editor comments stop all formatting after them ([Fountain Editor 57](https://github.com/chuangcaleb/obsidian-fountain-editor/issues/57)) | `%%x%%` is ordinary text to us |
| Lines imported as the wrong type ([Trelby 135](https://github.com/trelby/trelby/pull/135)) | every pair of kinds, saved and reread |

These are **[says]**. I found no specific report for WriterSolo, Logline or Highland. Data loss reports for Beat on iOS
([181](https://github.com/lmparppei/Beat/issues/181), [209](https://github.com/lmparppei/Beat/issues/209)) are about saving
and storage, not Fountain.

**Hidden blocks.** Beat appends its settings at the end as `/* If you're seeing this, you can remove the following stuff -
BEAT: … END_BEAT */`, and alternative line versions as `/** ALTERNATIVES: … */` at the end of a line
([settings](https://github.com/lmparppei/Beat/blob/239a783/Frameworks/BeatParsing/BeatParsing/ScreenplayData/BeatDocumentSettings.m),
[parser](https://github.com/lmparppei/Beat/blob/239a783/Frameworks/BeatParsing/BeatParsing/Parsing/ContinuousFountainParser.m))
**[code]**. Slugline also keeps "a tiny bit of metadata at the end of the file"
([help](https://www.slugline.co/writing)) **[says]**.

## 5. Keeping untouched text in other editors

- `toml_edit` keeps comments and spacing but documents losing a missing final newline and dotted-key order
  ([docs](https://docs.rs/toml_edit/latest/toml_edit/)). Open reports: an untouched CRLF file comes back with mixed endings
  ([1213](https://github.com/toml-rs/toml/issues/1213)); repeated keys take the first spelling
  ([1214](https://github.com/toml-rs/toml/issues/1214)); byte order mark handling once regressed
  ([255](https://github.com/toml-rs/toml/issues/255)). **[says]**
- `ruamel.yaml` keeps comments but not uneven indentation, and a replaced string loses its style
  ([docs](https://yaml.dev/doc/ruamel.yaml/detail/)). **[says]**
- `rowan` trees are lossless because every space and comment is a token
  ([README](https://github.com/rust-analyzer/rowan),
  [design](https://rust-analyzer.github.io/book/contributing/syntax.html)). **[says]**
- Markdown editors on ProseMirror that rewrite the whole document change it: empty paragraphs added
  ([Tiptap 8719](https://github.com/ueberdosis/tiptap/issues/8719)), two line breaks in a row becoming a paragraph break
  ([8478](https://github.com/ueberdosis/tiptap/issues/8478)). **[says]** The second is our Shift+Enter twice.
- Org mode's printer has lost blank lines after elements
  ([report](https://www.mail-archive.com/emacs-orgmode@gnu.org/msg163481.html)); seen as a search excerpt only.
- I did not research tree-sitter editors.
- What applies here **[inferred]**: never regenerate an untouched block; blank space and line endings need an owner; test
  unedited files with CRLF, no final newline and a byte order mark; a copied block can change meaning beside a new
  neighbour, so reread the whole file.

## 6. Sample scripts

| Material | Licence, in its own words | Use |
|---|---|---|
| [Der Beker](https://github.com/rubenxyz/der_beker), short, Fountain, 457 lines, with cut text and forced lines | "Distributed under a Creative Commons Attribution 4.0 International license" ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/legalcode)) | commit with credit |
| [Sintel first-minute script](https://durian.blender.org/first-minute/1st-minute-script-breakdown/), 2-page PDF | [Durian](https://durian.blender.org/sharing/): "licensed under the Creative Commons Attribution 3.0 license"; credit "© copyright Blender Foundation \| durian.blender.org" ([CC BY 3.0](https://creativecommons.org/licenses/by/3.0/legalcode)) | convert, commit |
| [Pepper&Carrot scenarios](https://framagit.org/peppercarrot/scenarios), comics in Markdown | README: authors release their work under "[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/legalcode)" | convert, commit |
| Tears of Steel script ([Blender Studio](https://studio.blender.org/projects/tears-of-steel/55f344892beb3300251b0172/)) | [Mango](https://mango.blender.org/sharing/): "Creative Commons Attribution 3.0" | likely usable; script file not opened |
| Parser test files of [screenplain](https://github.com/vilcans/screenplain/blob/master/LICENSE.txt), [fountain-js](https://github.com/jonnygreenwald/fountain-js/blob/a0e57b7/LICENSE), [screenplay-tools](https://github.com/wildwinter/screenplay-tools/blob/main/LICENSE) | MIT | commit with the licence |

- **Big Fish** says in the file "Copyright: (c) 2003 Columbia Pictures". Local use only. **[ran]**
- **Brick & Steel** and **The Last Birthday Card** name Stu Maschwitz and give no licence in the file. The pages I read show
  "© 2023 Quote-Unquote Apps"; the MIT statement on the
  [developers page](https://fountain.io/developers/) covers "All code". Local only unless the authors agree. **[inferred]**
- Copies of these inside MIT repositories do not get the MIT licence. **[inferred]**
- I found no freely licensed feature and no licensed non-English Fountain script. We should write our own samples for
  length and for other languages. I left out a CC0 repository whose script names an AI as author.
- Whether CC BY files may sit in a GPL repository was not researched; keep them in their own folder with their licence.

## For the plan

**Rules**

1. Keep the file's bytes. Give the parser a view without the byte order mark and with LF endings, and map positions back.
2. Keep each paragraph's own line ending; new lines use the file's most common one. Keep a missing final newline.
3. Never trim, expand tabs, or change Unicode form in untouched text. Keep NUL and control characters and report them.
4. Refuse non-UTF-8, and name UTF-16 and Windows-1252 as likely causes. Conversion is a separate step the writer sees.
5. Hidden blocks at the end stay at the end: new paragraphs go before them. A comment inside a line stays with its line.
6. After writing, reread the whole file. A typed `/*`, `[[`, all-capitals or caseless line must not change its neighbours;
   use `!` on caseless action.
7. Allow blank lines before the title page: keep them, and still recognise it.
8. Blank lines: keep them all in the file. Treating one extra line before a heading as spacing matches common practice.
   Counting other extra lines on the page follows the specification but not most apps; say so where page counts are
   compared.

**Test cases** (each: open and save unchanged; then change one paragraph)

- CR only; CRLF; mixed; byte order mark with a title page and with a heading first; no final newline; empty file.
- CRLF with `[[` closed three paragraphs later, and never closed; unclosed `/*`.
- Windows-1252, UTF-16 both byte orders: refused, file untouched.
- NUL, form feed, `0x1A`, non-breaking space, U+2028, tabs, trailing spaces, decomposed accents, emoji, right-to-left text.
- Japanese or Hebrew action over two lines; `CUT TO: `; `EXT/INT.`; heading with no blank line after; `FADE IN:` first.
- Blank lines holding 0 to 3 spaces; two to five blank lines before action, before a heading, at both ends.
- A Beat settings block and an alternatives comment; add a paragraph at the end of the script.
- Local only: the three fountain.io samples.

## How the reader and writer held up

Checked on 2026-12-24, after building.

- **Two readers.** `tests/second_reader.py` was written from the syntax page and the design alone, by someone who did not see
  the Rust code. Both agree on all 73 samples. On random texts the first comparisons found two real mistakes in the Rust
  reader (`JOHN (30s) walks in.` was a name, and a tab held a speech together), which are fixed. What still differs:
  - which spaces stay beside a mark that was taken out;
  - U+2028 or U+2029 alone on a line, and next to a title page key;
  - a tab followed by two spaces in a speech; ours calls the line blank;
  - a name with a bracket that is never closed, `INT` followed by nothing but a space, and `Draft : x` with a space before the
    colon.

  None of these loses a word. Without them, 297 of 2.9 million texts differ, all for one reason: a line of spaces behind the
  hidden settings of Beat. Ours is right there.

  Since 2026-12-25 none of this differs any more. How each was decided is under D2 in the design of `project-backbone`.
- **An attack** by an agent that did not write the code: 6 million random files and 11 million saves in random sessions. No
  word was lost, changed, doubled or moved. Seven smaller faults were found and fixed.
- **Real scripts:** Big Fish, the two other fountain.io samples and the Fountain files on the owner's computer come back
  byte for byte. Each also went through hundreds of random edits, saved after every one and opened again after every second
  one, without a fault. None of them is in the repository.
