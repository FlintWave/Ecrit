# Research: screenplay layout and editing

Gathered 2026-12-23, then checked by a second reviewer who tried to disprove it. Where a claim was corrected, the reviewer's note replaces it. Paths under `/tmp` were temporary.

## Summary

Use jumpcut 2.1.0 for page breaks, PDF and FDX, never for reading or saving the writer's Fountain file.

- **Page breaks:** its PDFs reproduced Final Draft 11's page breaks on public scripts: Big Fish 128 of 128 pages, a 53-page sitcom 50 of 53 on the default profile and 53 of 53 on "industry".
- **Speed:** it accepts our paragraphs with our own IDs and returns a page for each. That took 7.5 ms at 127 pages and 37 ms at 631 (one core, Ryzen 9 9950X; laptop not tested). Live page numbers are practical from a background worker.
- **Its Fountain reader and writer damage files:** "FADE IN:" leaves the body, notes move, cut text is deleted, and a forced action line comes back as dialogue. rustwell 0.4.0 (MIT) read the same cases correctly except "FADE IN:", with exact positions. Vendor its parser and write a small saver that keeps untouched bytes.
- **Text loss in PDFs:** a paragraph too long for one split runs off the page. In one test 52 of 150 sentences vanished. Export needs a guard and a small patch.
- **Provenance:** the "industry" profile was tuned by decompiling Final Draft 11. Default to "jumpcut".
- **Maintainer:** one person, 3 stars. Vendor it, pin it, hide it behind our own interface.
- **Keys:** the proposed table mostly follows Final Draft, with one Tab loop outside speeches and one inside.

Unconfirmed: laptop speed, the Python crossing, Qt line-wrap agreement, Fade In's live behaviour (read from a sample file), Highland Pro, and Nicholl rules (search excerpts only).

## Proposal

# Screenplay: page layout and writing behaviour

## 1. Which tools do what

| Job | Tool | Notes |
|---|---|---|
| Read a Fountain file | rustwell 0.4.0 parser files, vendored (MIT) | Gives type, "forced" flag and exact byte range for every element, note and cut section. Leave out its PDF code so krilla is not pulled in. |
| Save a Fountain file | Our own small writer | No tested crate keeps the writer's bytes. See section 5. |
| Page breaks and page numbers | jumpcut 2.1.0, vendored and pinned (MIT) | Default `jumpcut` profile. |
| PDF | jumpcut, same paragraphs | Same breaks as the live page count. |
| Final Draft (.fdx) in and out | jumpcut | Script text only. |

One module, `page_layout`, is the only code allowed to name jumpcut. It offers three calls:

- `paginate(snapshot, page_setup) -> PageMap`
- `export_pdf(snapshot, page_setup, fonts) -> bytes or a list of problems`
- `fdx_in / fdx_out`

`PageMap` holds, for each paragraph ID: the page it starts on, the page it ends on, and the text offset where it splits. Page breaks are never stored in the script.

### How our paragraphs go in

**Live count**
1. Turn each printed paragraph into a `NormalizedElement`, with our permanent ID as `element_id`. Name, parenthetical and dialogue share a `block_id`; the two sides of dual dialogue share a `dual_dialogue_group`.
2. Call `build_semantic_screenplay_with_options`, `composer::compose_with_wrap`, then `paginator::paginate_with_policy`.
3. Read back `unit`, `fragment`, `flow_split.top_end_offset` and `dialogue_split.parts[].top_end_offset`.

**PDF**
Build a `jumpcut::Screenplay` from the same snapshot, with bold, italic and underline as styled runs, and call `to_pdf_with_font_family`. Do not pass raw Fountain text.

Sections, synopses, notes and cut text are not passed in. They show the page of the next printed paragraph.

### Live page numbers
- Every edit marks the page map out of date. A background worker takes the newest snapshot, recalculates, and publishes. Results for an older version are thrown away.
- The last known number stays on screen until the new one arrives. There is no spinner and no "calculating" text.
- Measured on a Ryzen 9 9950X: 7.5 ms at 127 pages, 37 ms at 631.
- Target: new number within 50 ms at 120 pages and 150 ms at 600, on the slowest supported laptop. If the laptop test misses this, add the cached route (measured at 1.7 and 6.2 ms), which re-wraps only the changed paragraph.

### Limits we must handle

| Limit | What we do |
|---|---|
| A paragraph or speech too long for one split runs off the page and vanishes from the PDF | Before export, add up the lines on every page. If one is over, stop and say: "This speech is too long to print on one page: [first words]. Split it into two." Pre-split long action (tested). Patch the vendored copy to split speeches repeatedly. |
| Dual dialogue and lyrics never split | Same check and message. |
| Characters missing from the font print as "?" | Check first. List the characters and jump to the first one. |
| Right-hand scene number overlaps long headings | When numbers print, set the heading's right edge to 7.0 in. |
| Copyright line on the title page is ignored | Add it as the last line of the contact block. |
| No locked pages, A-pages or revision marks | Later pass. Needs our own work on top. |

### If the maintainer stops
We already hold the MIT source, a pinned version and our own reference tests. The rest of the app sees only `page_layout`. Upgrades are deliberate: a new version is accepted only if every reference script keeps its page breaks. Small fixes are offered upstream first.

## 2. Page rules

Inches from the left edge of the page. 12-point Courier Prime, 6 lines to the inch.

| Paragraph | Left | Right | Characters per line | Blank lines before |
|---|---|---|---|---|
| Scene heading | 1.5 | 7.5 | 61 | 2 (setting: 1) |
| Action | 1.5 | 7.5 | 61 | 1 |
| Character | 3.5 | 7.25 | 38 | 1 |
| Parenthetical | 2.9, then 3.0 | 5.5 | 26 | 0 |
| Dialogue | 2.5 | 6.0 | 35 | 0 |
| Transition | right-aligned | 7.1 | 16 | 1 |
| Lyric (italic) | 2.5 | 7.375 | 49 | 0 |
| Centred text | 1.5 | 7.5 | 61 | 1 |
| Dual dialogue, left | 1.5 | 4.375 | 29 | 1 |
| Dual dialogue, right | 4.625 | 7.5 | 29 | 1 |

| Page | Size | Top and bottom margin | Lines |
|---|---|---|---|
| US Letter | 8.5 x 11 in | 1 in | 54 |
| A4 | 210 x 297 mm | 1 in | 58 |

Changing paper keeps all left and right positions, so lines wrap the same and only the page count moves. Big Fish is 127 pages on Letter and 118 on A4.

**Page numbers.** Top right, ending at 7.25 in, 0.5 in down, written "2." None on the title page or page 1.

**Page breaks**
- A scene heading is never last on a page.
- Action and dialogue split only at the end of a sentence, with at least two lines on each page. If that is impossible, the whole paragraph moves.
- A split speech gets (MORE) under it and the name with (CONT'D) on the next page. (MORE) may sit one line below the normal last line, as in Final Draft.
- A page never starts with a transition; the paragraph before it moves too.
- With the default profile, a page avoids starting with a parenthetical.
- `===` in the script always starts a new page.

**(CONT'D) after a name.** Added automatically when the same character speaks again in the same scene with only action between. Not after a new heading and not for (V.O.). It is drawn, not stored. If the file already contains it, it is kept and not doubled. One setting turns it off.

**Scene numbers.** Kept in the file when present. Printed in both margins only when the writer turns them on.

**Title page.** Title, credit, author and source centred; contact lower left; draft date lower right; copyright under contact. It does not count as a page.

**Not offered at first.** (CONTINUED) at scene breaks, "tight" line spacing, custom margins.

**On screen**
- With a fixed-width script font, each paragraph is as wide as its characters-per-line figure, so line endings should mostly match print. Check this against Qt's wrapping.
- With the serif, sans or dyslexia-friendly font, line endings differ but page numbers stay right. Print always uses Courier Prime.
- A page break is a full-width thin line with the page number in text at 14 px or more. It is drawn, not typed, and the cursor skips it.

## 3. Keys

Two rules explain almost everything:
- **Enter** makes the paragraph that usually comes next.
- **Tab** makes the other likely one.

### Cursor at the end of a paragraph with text

| You are in | Enter makes | Tab makes |
|---|---|---|
| Scene heading | Action | Next part of the heading (place, then time), then Action |
| Action | Action | Character |
| Character | Dialogue | Parenthetical |
| Parenthetical | Dialogue | Dialogue |
| Dialogue | Action (setting: Character) | Parenthetical |
| Transition | Scene heading | Scene heading |
| Lyric | Lyric | Dialogue in a speech, otherwise Action |
| Centred text | Action | Action |
| Section | Scene heading | Synopsis |
| Synopsis or note | Action | Action |

### Empty paragraph
No new paragraph is made; the type changes.

| You are in | Enter | Tab |
|---|---|---|
| Action | Opens the type list | Character |
| Character | Becomes Action | Transition |
| Transition | Becomes Action | Scene heading |
| Scene heading | Becomes Action | Action |
| Dialogue | Becomes Action | Parenthetical |
| Parenthetical | Becomes Dialogue | Dialogue |

Outside a speech, Tab goes round Action, Character, Transition, Scene heading. Inside a speech it swaps Dialogue and Parenthetical.

### Other cases
- **Enter in the middle of text** splits it. Action, dialogue and lyrics keep their type. After a heading the rest becomes Action; after a name the rest becomes Dialogue. This is one split command.
- **Tab in the middle of text** does nothing. It never changes or moves words.
- **Shift+Enter** starts a new line inside the same paragraph.
- **Shift+Tab** steps the current paragraph to the next type, with or without text. This keeps the "Tab cycles type" idea from the original design without risking it on plain Tab.
- **Ctrl+1 to Ctrl+6** set the type directly: Scene heading, Action, Character, Parenthetical, Dialogue, Transition. The same list is on the type button in the status bar, which always names the current type in words.
- **Backspace at the start** of a paragraph joins it to the one before. In an empty paragraph it removes it.
- **Changing type never changes letters.** Capitals for headings, names and transitions are display and print styling. Adding or removing the brackets of a parenthetical is the only exception, and it is part of the same undo step.

### What the app recognises while you type
- Action starting with `INT.`, `EXT.`, `EST.`, `INT./EXT.` or `I/E.` plus a space becomes a scene heading.
- Action that is all capitals and ends in `TO:` becomes a transition on Enter.
- `(` as the first character of dialogue becomes a parenthetical, with the closing bracket added.
- Action that is exactly a known character's name in capitals becomes a Character on Enter. New names in capitals are left as Action, because lines like SCANNING THE AISLES look the same.

Each automatic change is its own undo step. Ctrl+Z reverses only the change and keeps the words, and the app does not repeat it on that paragraph.

### Leaving the page by keyboard
Tab is used for writing, so F6 and Shift+F6 move between the page and the panels. This is shown in the shortcuts list and announced to screen readers when the page first gets focus (WCAG 2.1.2).

## 4. Suggestions for names and places

| Where | What is offered, in order |
|---|---|
| Character | The other recent speaker in this scene, then others in the scene, then the whole script by number of speeches |
| After a name and "(" | V.O., O.S., O.C., then extensions already used in this script |
| Heading, first part | INT., EXT., INT./EXT., I/E. |
| Heading, place | Places already used, those with the same first part first |
| Heading, time | DAY, NIGHT, then times already used, then LATER, CONTINUOUS, SAME, DAWN, DUSK |
| Transition | Ones already used, then CUT TO:, SMASH CUT TO:, MATCH CUT TO:, DISSOLVE TO:, FADE OUT. |

- **Tab** accepts the first suggestion and moves on.
- **Down/Up** choose another; **Enter** then accepts it.
- **Enter without choosing** keeps exactly what was typed. A new character TOM is never turned into TOMMY.
- **Esc** closes the list until the next paragraph.
- At most six rows, 16 px text, chosen row shown with a filled background and a marker. It never covers the line being typed.
- The core keeps the name and place lists up to date from commands, so no key press scans the script.
- A name used only once and similar to a frequent one is not corrected. That belongs in Proofread.

## 5. Fountain reading and saving

### Saving rule
Each paragraph remembers the exact bytes it was read from.
1. Untouched paragraphs, and the blank lines around them, are written back byte for byte.
2. A changed paragraph is written in its plain form and read back at once in its place between its neighbours.
3. If it does not come back as the same type and text, the force mark is added (`!` action, `.` heading, `@` name, `>` transition) and it is checked again.
4. Dialogue or a parenthetical with no name above it cannot exist in Fountain, so the core turns it into Action.
5. Empty typed paragraphs are not written to the script. They live in the recovery log until they have text.

### Title page rule
A block at the top is a title page only if at least one key is a known one: Title, Credit, Author, Authors, Source, Draft, Draft date, Date, Contact, Copyright, Notes, Revision, Format, Fmt. Otherwise it is script. This keeps `FADE IN:` on the page; both tested crates get this wrong.

### Syntax and the cases to test

| Element | How it is written | Cases that must survive |
|---|---|---|
| Scene heading | INT, EXT, EST, INT./EXT, INT/EXT, I/E with dot or space; or `.` | Lower case; `...ellipsis` stays action; `INTERVAL begins.` stays action; heading with no blank line after it |
| Scene number | `#1A#` at the end of the heading | `#1#`, `#1a#`, `#A1#`, `#I-1-A#`, `#1.#`, `(1944) #110A#` |
| Action | Anything else; `!` forces it | Leading spaces and tabs; several blank lines; capitals followed by a second line; `!` kept |
| Character | Capitals, blank line before, none after; `@` forces it | `R2D2` yes, `23` no; `HANS (on the radio)`; `MOM (O. S.)`; `@McCLANE`; written (CONT'D) |
| Dialogue | Line after a name or parenthetical | Several lines; a blank line held by two spaces |
| Parenthetical | `(text)` in a speech | At the start, middle and end; two in a row |
| Dual dialogue | `^` after the second name | `STEEL ^`, `JACK^`; removing it later |
| Lyrics | `~` | Alone and inside a speech |
| Transition | Capitals ending `TO:`, blank lines around; `>` forces it | `He hands it to:` stays action; `CUT TO:` plus a space; `>Burn to White.` |
| Centred | `>text<` | With and without inner spaces; bold inside |
| Emphasis | `*i*`, `**b**`, `***bi***`, `_u_` | `**\*9765\***`; `*69 and then *23`; nested; not across lines; `snake_case_name` |
| Title page | `Key: value` or indented lines | Several values; styled title; unknown keys kept with their capitals; date only; none at all |
| Page break | `===` or more | `====` keeps its length; at the start; two in a row; directly under text (stays text) |
| Notes | `[[text]]` | Mid-line; own line; in a name; several lines; blank line held by two spaces; unclosed |
| Cut text | `/* text */` | Mid-line; whole scenes; `*` inside; unclosed; whole block returned by undo |
| Sections | `#`, `##`, `###` | No blank line before or after |
| Synopses | `= text` | Under a section and under a heading |

### File-level tests
- Open and save without editing: identical bytes. Include Windows line endings, a byte-order mark, no final newline, non-breaking spaces and emoji.
- Change one paragraph: only that paragraph's bytes change.
- Take every pair of types next to each other, save, reopen: same types and text.
- Random edits on Big Fish and the Fountain samples, then save and reopen: same types, text and order.
- A paragraph typed to look like something else (action "INT. NOTHING", dialogue "(aside)", action "CUT TO:") keeps the type the writer gave it, or the core refuses the change as in rule 4.

## 6. First version and later

**A working screenwriter needs these from the start**
1. Typing that never loses words: save, recovery, undo.
2. The keys and suggestions above.
3. Correct pages on Letter and A4, with live page numbers and breaks.
4. PDF export with title page.
5. Automatic (MORE) and (CONT'D).
6. Dual dialogue, bold, italic, underline, centred text, notes.
7. Scene list with page numbers; click to jump.
8. Find and replace; spell check that learns names.
9. Open and save Fountain.
10. FDX export, because agents, producers and budgeting software ask for it.
11. FDX import, so a writer can bring a current script. Say plainly that script notes, revision marks and locked pages are not brought in.

**Next pass, in this order**
1. Revisions: marks in the margin, colours in the standard order, revision header. Named by working writers as essential, but only after a script is sold or in production.
2. Locked scene numbers, then locked pages and A-pages, then OMITTED scenes.
3. (CONTINUED) at scene breaks, watermarks, reports, contest presets.
4. Alternate lines, statistics, multi-camera layout, reading aloud.
5. Alphabets beyond Latin, unless the owner needs them sooner.

**Leave room now**
- Revision marks attach to a paragraph ID and a text range, and need a place in the side file.
- Scene numbers belong to the heading's ID, so locking them later needs no conversion.
- `PageMap` uses page labels ("12A") as text, not only whole numbers.

## 7. Acceptance checks
- Big Fish on US Letter with the default profile gives 128 PDF pages with the same text on each as Final Draft's PDF.
- Little Women, the numbered Big Fish sample and Mostly Genius keep today's results (15/16, 9/9, 50/53) or better.
- The page number shown for every paragraph equals its page in the PDF, on Letter and A4.
- A 150-sentence paragraph, a two-page speech, a long dual dialogue and an 80-line lyric either print completely or stop with a message. No text is ever missing from a PDF without a message.
- Typing while a 600-page script exports to PDF never takes over 16 ms per key.
- Every row of the key tables has a test, and each automatic type change undoes in one step.
- All of section 5's cases pass.

## Findings

### SP-01 (corrected): jumpcut's page breaks match Final Draft 11's own PDFs almost exactly on public scripts.

I rendered the crate's public test scripts and compared page text with the Final Draft 11 PDFs in the same repository. Big Fish: 128/128 pages identical on both profiles. Big Fish numbered-scenes sample: 9/9 on both. Little Women sample: 15/16 on both; the one difference is the title page (Final Draft's has a stray 'by'). Mostly Genius (double-spaced sitcom): 53/53 on 'industry', 50/53 on 'jumpcut' (pages 6-8 differ). Total page counts were equal in all four. Two other samples (vikings, gumshoe) could not be compared because their extracted text did not line up.

Source: https://github.com/SimonGZ/jumpcut/tree/main/tests/fixtures/corpus/public ; python3 -I /tmp/claude-1000/s/298517898425/scratchpad/screenplay-track/src/cmp.py (run in ../samples)

For the design: Use the crate for pagination and PDF instead of writing our own. Copy these reference comparisons into our test suite as the pass bar.

Reviewer: The four results reproduce exactly. Three things were left out. (1) The two excluded samples can be compared, and Gumshoe is bad news: once its title page is offset, the 'industry' profile starts all 37 pages where Final Draft does, but the recommended 'jumpcut' profile starts only 13 of 37 there and drifts from page 11 to the end. The Vikings samples differ between profiles on 3 of 114 pages. (2) These are the crate's own test scripts, so this is not an independent check. (3) The match used jumpcut's own Fountain reader, which the proposal forbids. Reading Big Fish with rustwell instead gives 112 of 128 pages (see SP-10).

### SP-02 (confirmed): Margins and line positions also match Final Draft's PDFs.

Measured from both Big Fish PDFs: action from 1.50 in, dialogue 2.50 in, names 3.50 in, parentheticals 2.90 in, transitions ending at 7.10 in, page number ending at 7.25 in, 12 pt line step. The count of pages ending on each line (47 to 55) was identical, and (MORE) fell on lines 53, 54 and 55 in both.

Source: python3 -I /tmp/claude-1000/s/298517898425/scratchpad/screenplay-track/src/geom.py big-fish.source.pdf big-fish.industry.pdf

For the design: The page-rule table in the proposal can be used as written for US Letter.

### SP-03 (confirmed): Our paragraphs and permanent IDs can go straight into the crate and come back attached to page numbers.

I filled NormalizedElement.element_id with 128-bit test IDs, then called build_semantic_screenplay_with_options and PaginatedScreenplay::paginate. All 2,754 and 13,770 IDs came back, with 0 differences from the crate's normal Screenplay route on both profiles and on A4.

Source: /tmp/claude-1000/s/298517898425/scratchpad/screenplay-track/bench/src/main.rs (fn direct); bin/spbench direct bigfish.fountain

For the design: No line-number mapping is needed. The page map is keyed by paragraph ID.

### SP-04 (confirmed): A page number per paragraph is fast enough to show live, even with full recalculation.

One pinned core, 40 runs, median. 127 pages / 2,754 paragraphs: 6.5 ms ('industry') and 7.5 ms ('jumpcut'). 631 pages / 13,770 paragraphs (Big Fish x5): 33.5 and 37.2 ms. A4 was similar. The laptop, the Python crossing and Qt painting were not measured.

Source: taskset -c 6 /tmp/claude-1000/s/298517898425/scratchpad/screenplay-track/bin/spbench direct bigfish.fountain ; same with 'bench ... 5'

For the design: First version: recalculate everything on a background worker after each edit and drop stale results. No clever caching is needed yet.

### SP-05 (confirmed): A cached route is available if long scripts or slow laptops need it.

Most of the time is wrapping every paragraph (4.8 of 6.3 ms). Keeping each block's measured height and re-wrapping only the edited one took 0.39 ms ('industry') or 1.65 ms ('jumpcut') per edit at 130 pages, and 2.1 or 6.2 ms at 635 pages. Over 400 random text edits, spot checks and the final page numbers equalled the crate's full result.

Source: bin/spbench incr bigfish.fountain ; composer::compose_with_wrap and paginator::paginate_with_policy are public

For the design: Keep the page-layout interface able to accept 'only this paragraph's text changed'. Build the cache only if a laptop test needs it.

### SP-06 (confirmed): The live page map agrees with the exported PDF.

For Big Fish I looked for the first 40 letters of each paragraph on the PDF page the live map named: 2,754/2,754 on A4 and 2,753/2,754 on Letter for both profiles. The one miss is a speech that splits after its first short sentence, so my 40-letter window crossed the page break.

Source: bin/spbench livepdf bigfish.fountain out.pdf <profile>, compared with pdftotext

For the design: The page number in the status bar can be promised to equal the PDF. Keep this as an automatic test.

### SP-07 (confirmed): PDF export takes long enough that it must run in the background.

to_pdf median 133 ms at 127 pages and 666 ms at 631 pages. The output is tagged, has scene bookmarks and embeds Courier Prime.

Source: bin/spbench bench bigfish.fountain 5 ; pdfinfo on the output ; jumpcut 2.1.0 CHANGELOG.md

For the design: Export from a numbered snapshot on a worker. Typing continues during export and no spinner is shown.

### SP-08 (confirmed): The crate silently loses text when one block is too long to fit after a single split.

A 150-sentence action paragraph gave 3 pages with only 98 sentences visible; the rest ran off the bottom of page 2. The same overflow happened with a long speech, a dual-dialogue side longer than a page, and an 80-line lyric. No error was returned. paginate_with_policy splits a block once and never re-checks the remainder, and dual dialogue and lyrics are not splittable.

Source: ~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/jumpcut-2.1.0/src/pagination/paginator.rs (single split, then continue) and composer.rs (can_split) ; /tmp/claude-1000/s/298517898425/scratchpad/screenplay-track/t/L_*.fountain

For the design: Before any export, check that no page's total lines exceed the limit; if one does, stop and name the paragraph. Patch the vendored copy to split repeatedly and offer the patch upstream. Splitting long action before layout already worked in my test (150/150 kept).

### SP-09 (confirmed): The crate's Fountain reader and writer are not safe for the writer's own file.

Run on examples from the official syntax page: a script opening with 'FADE IN:' loses that line into title-page data; '!SCANNING THE AISLES...' plus a second line is written back without '!', so it reopens as dialogue; cut text in /* */ is deleted, and one containing * leaks into the page; notes move to the end of the paragraph; '1995' becomes a character name; 'HANS (on the radio)' is not recognised as a name; 'He hands it to:' becomes a transition; bold on '\*9765\*' and on the title is lost.

Source: src/parser.rs and src/rendering/fountain.rs in jumpcut-2.1.0 ; bin/spbench parse and roundtrip on /tmp/claude-1000/s/298517898425/scratchpad/screenplay-track/t/*.fountain ; https://fountain.io/syntax/

For the design: Never open or save a project file through jumpcut. Hand it paragraphs only.

### SP-10 (corrected): rustwell 0.4.0 is a much better existing Fountain reader and keeps exact file positions.

It gave the spec's result on all the cases above except 'FADE IN:' (also read as a title page) and 'CUT TO:' with one trailing space (read as a transition). Every element, note and cut section has a byte range and a 'forced' flag. Every non-blank character after the title page was accounted for in all 13 small cases and three public scripts. Big Fish parsed in 1.3 ms. MIT, released 2026-12-01, 2 contributors, 6 stars, 101 tests. It has no Fountain writer, and it pulls in the krilla PDF library as a required dependency.

Source: https://crates.io/crates/rustwell ; https://github.com/frblo/rustwell ; bin/rwtest on t/*.fountain

For the design: Vendor only its parser files. We write the saver and our own title-page test.

Reviewer: Better than jumpcut's reader and exact on positions, but two failures were not reported. (1) It reads 'EXT/INT. SWAMP SHACK - DAY' as action. That heading form occurs twice in Big Fish. Feeding rustwell's result to jumpcut gave 112 of 128 matching pages instead of 128, with (CONT'D) added wrongly. Forcing those two headings restored 128 of 128. (2) 'INT. HOUSE - DAY' with text on the next line becomes a character cue with dialogue. It also discards extra blank lines, which the Fountain spec says should print. Licence, date, two authors and the krilla dependency are right. I did not verify the star count.

### SP-11 (corrected): The 'industry' profile was tuned by decompiling Final Draft 11.

The repository history contains a 365-line note, 'Final Draft 11 pagination reverse engineering', plus Ghidra scripts, added and removed around 2026-08-04/05. Source comments still mention a recogniser 'recovered from the macOS build'. The note says no proprietary code was copied. Final Draft's enterprise licence forbids decompiling; I did not find such a clause in the public consumer EULA page. This is a flag, not legal advice.

Source: https://github.com/SimonGZ/jumpcut commits def03f27b996308757d5d08ba19e244e4f1e17c7 and 72b52d77db6a29e786bc873486f86b44b5c4ae27 ; src/pagination/sentence_boundary.rs:45 ; https://www.finaldraft.com/company/legal/enterprise-license/ ; https://www.finaldraft.com/company/legal/eula/

For the design: Default to the 'jumpcut' profile, whose results are nearly the same. Do not offer 'industry' unless the owner accepts the risk. If we fork, that code can be removed.

Reviewer: The provenance facts check out: a 365-line note and Ghidra scripts added 2026-08-04 and removed 2026-08-05, the 'recovered from the macOS build' comment, and a decompiling ban in the enterprise licence but none I found on the consumer page. The consequence is wrong: the default profile's results are not always 'nearly the same'. The two profiles differ on 27 of 37 Gumshoe pages. The owner question should say so.

### SP-12 (corrected): The maintainer risk is real but contained.

All 81 commits are by one person; 3 stars, no crates depending on it, 190 recent downloads. Active until 2026-09-14. The public API broke between 1.0.0 (2026-08-02) and 2.0.0 (2026-09-11). MIT licence. Pagination is about 7,400 lines and the PDF writer about 7,150, tests included. The PDF writer builds on the separate pdf-writer crate.

Source: https://api.github.com/repos/SimonGZ/jumpcut ; https://crates.io/api/v1/crates/jumpcut ; CHANGELOG.md ; wc -l

For the design: Vendor the source, pin =2.1.0, and allow only one adapter module to name it. If he stops, we keep a working MIT copy and our own tests.

Reviewer: The commit count is wrong. The repository has 392 commits, not 81; 81 is only those under one email address. They carry three names: SimonGZ 154, Simon Ganz 72 and 'Ductor' 166, the last with a local-only address. I could not tell who or what Ductor is. Release dates, breaking changes, 190 recent downloads, no dependents, MIT and about 7,400 plus 7,150 lines are right.

### SP-13 (confirmed): Characters outside Courier Prime print as '?'.

A page with Russian, Japanese, Arabic and emoji printed question marks, although the hidden text layer was right. Western European accents, curly quotes and dashes printed properly. The crate accepts a custom family of four TrueType files. Fade In's help also says screenplay Couriers mainly cover Latin alphabets.

Source: t/L_unicode.fountain rendered with pdftoppm ; jumpcut docs/rust.md and src/rendering/pdf.rs ; https://www.fadeinpro.com/kb/content/3/72/en/what-font-should-i-use.html

For the design: Check characters before export and name the ones that cannot print. Wider alphabets need another bundled font (owner question).

### SP-14 (confirmed): Three smaller print faults need handling in our adapter.

(1) The right-hand scene number prints on top of scene headings longer than about 55 characters. (2) Copyright and Notes lines on the title page are not printed at all. (3) A transition wraps after 16 characters, for example 'TIME DISSOLVE SLOWLY TO:'.

Source: t/L_scenenum.fountain, t/tp.fountain, t/tr.fountain ; src/model/title_page.rs (block kinds) ; bin/spbench widths

For the design: When scene numbers print, set the heading's right edge to 7.0 in (56 characters). Print copyright as the last line of the contact block. Leave transitions as they are, since Final Draft uses the same width.

### SP-15 (confirmed): FDX import and export work for script text but drop review and production data.

Three Final Draft files imported at the same page counts as their PDFs (128, 16, 53). The importer has no handling for script notes, revisions, summaries, scene properties, locked pages, alternates or tags. Re-exported files had 0 to 3 fewer paragraphs.

Source: jumpcut-2.1.0/src/fdx.rs (searched for these names) ; /tmp/claude-1000/s/298517898425/scratchpad/screenplay-track/samples/*.back.fdx

For the design: Offer FDX in the first version with a plain statement of what is not carried over. Never treat FDX as the saved copy.

### SP-16 (confirmed): Final Draft publishes its full Enter and Tab table.

Enter: Scene Heading to Action, Action to Action, Character to Dialogue, Dialogue to Action, Parenthetical to Dialogue, Transition to Scene Heading. Tab: Scene Heading to Action, Action to Character, blank Character to Transition, Transition to Scene Heading, Dialogue to Parenthetical, Parenthetical to Dialogue. Enter on a blank paragraph opens the element list. Tab accepts a suggestion, and steps through a scene heading's parts. Typing int. or ext. in action makes a heading.

Source: https://www.finaldraft.com/downloads/manuals/fd13-user-guide-mac-exported.pdf (sections 1.25.1, 1.26.1, 1.26.2, 1.26.5)

For the design: Base our table on this one, since it is documented and widely known.

### SP-17 (confirmed): The other apps differ mainly after dialogue and after a character name.

Trelby (source): after dialogue Enter gives Character and Tab gives Action; after a name Tab gives Parenthetical. Fade In (its built-in styles in a sample file, not the running app): Enter after dialogue gives Action, Tab after action gives Character, Tab on a name gives Action, dialogue and parenthetical swap on Tab; all can be changed. Beat (source): Tab after a name adds '()' for an extension, Tab on empty dialogue makes a parenthetical, elsewhere it starts a new name. Highland 2: 'You never need to hit the Tab key. Just Return.' Arc Studio: Enter after dialogue gives Character. Beat's Enter behaviour was not confirmed.

Source: https://raw.githubusercontent.com/trelby/trelby/master/trelby/config.py lines 624-683 ; https://raw.githubusercontent.com/rsdoiel/osf/HEAD/testdata/OSF-2.0.xml ; https://www.fadeinpro.com/kb/content/3/156/en/enter-and-tab-key-behavior.html ; https://github.com/lmparppei/Beat (BeatTextView+TabBehavior.swift) ; https://highland-kb.quoteunquoteapps.com/kb/getting-started/get-started-in-30-seconds ; https://help.arcstudiopro.com/guides/quick-formatting-shortcuts-keystrokes-guide

For the design: Make 'after dialogue' the one setting offered (Action or Character). Everything else is fixed in the first version.

### SP-18 (confirmed): The present app's Tab handler cannot be kept.

_cycle_element_type guesses the type from the text, strips it and types it back: it can add 'INT. ' to a line, capitalise a name or lower-case the start of dialogue. It does nothing on an empty line, which is where writers use Tab most.

Source: ecrit/ui/screens/editor.py:515-600

For the design: Replace it. Type changes become a command that never alters the letters typed.

### SP-19 (confirmed): Working writers point to PDF, FDX, reliable saving and revisions.

Craig Mazin (2014): studios budget from a PDF, and 'revisions aren't bells and whistles... that's a huge part of what we do'. Final Draft's owner in the same talk: about 36 to 38 other programs rely on FDX. Kelly Marcel praises Fade In for keeping unsaved work through a power cut, has not used its production features, and exports FDX for budgeting and scheduling. Highland hands production work over by FDX. No study ranking features turned up, so the split below is my judgement from these statements.

Source: https://johnaugust.com/2014/scriptnotes-ep-129-the-one-with-the-guys-from-final-draft-transcript ; https://filmmakermagazine.com/?p=120862

For the design: First version: safe saving, correct pages, PDF, FDX. Revisions come first in the next pass, and the document model must leave room for them now.

### SP-20 (confirmed): Contest and spec-script rules are simple and support a small first version.

Final Draft's guide: 1.5 in left, 1 in on the other sides, page number top right 0.5 in down, none on the title page or page 1, scene numbers not used in spec scripts. John August: let the software add (CONT'D). Search excerpts say the Nicholl takes PDF only, 12-point Courier, Letter or A4; oscars.org refused my download, so that is unconfirmed.

Source: https://www.finaldraft.com/blog/what-are-the-margins-for-a-screenplay ; https://johnaugust.com/2010/contd-vs-continuous ; https://www.oscars.org/nicholl/about (search excerpt)

For the design: Scene numbers and CONTINUED lines are off by default. (MORE) and (CONT'D) are on.

## Questions for the owner

- The page-break tool has an optional mode that copies Final Draft's page breaks even more closely, but its author worked those rules out by taking Final Draft's program apart. The normal mode already matched 128 of 128 pages of Big Fish and 50 of 53 of a sitcom. Shall we leave the closer mode out? Recommended: yes, leave it out.
- Do you, or the first people you want using this, write in alphabets other than Latin (for example Russian, Greek, Arabic, Japanese)? The screenplay font only covers Latin, so anything else prints as question marks. If yes, we choose and test another font for the first version; if no, the app warns before export and we add it later.

## Problems found in the proposals (comics, screenplay)

- CONTRADICTION, two readers: the screenplay track vendors rustwell to read Fountain, while the comics track has its own hand-written reader and never mentions rustwell. They disagree on the same file: a panel description 'INT. LIGHTHOUSE - NIGHT. Mara waits.' is description in one and a scene heading in the other, and 'CUT TO:' is description in one and a transition in the other. Each writer checks its output only against its own reader, so the safety check does not protect files that cross over. rustwell read the whole comic sample with nothing missed. Use one shared reader and one writer, with a thin comic step that turns .PAGE and .PANEL headings into pages and panels.
- FAILS ITS OWN ACCEPTANCE TEST: the screenplay plan requires Big Fish to match Final Draft on all 128 pages. With the recommended reader (rustwell) feeding jumpcut, I measured 112 of 128, because 'EXT/INT.' is read as action. The plan's own list of heading forms omits EXT/INT and EXT./INT too. Add them, and test the real chain (rustwell, our paragraphs, jumpcut), which neither agent ran.
- DATA LOSS IN THE COMIC SPELLING: a writer's note after a page or panel number breaks the heading when the note starts with a number word or digit. '.PANEL 1 - TWO-SHOT of Mara and Toller' loses the panel, and '.PAGE 2 - 1986' becomes a 1,985-page spread. These are ordinary comic notes. Allow a range only after the plural PAGES or PANELS when reading our own files, and make the writer check headings as it already checks descriptions.
- CONTRADICTION, title page rule: comics says the first line must be a recognised title key. Screenplay says any one known key in the top block is enough. A script opening 'PANEL 1: Wide on the harbour.' followed by 'Notes: keep it dark.' loses its first panel under the screenplay rule. The known-key list also omits 'Issue', which the comics sample uses.
- CONTRADICTION, empty and orphaned paragraphs: screenplay says empty paragraphs are never written to the script and live only in the recovery log, while comics writes an empty cue as '@MARA'. Two of the three other programs print that literally as '@MARA'. Leaving empty paragraphs only in the recovery log also means a normal save, or copying the folder, can drop them.
- INTERNAL CONTRADICTION in the screenplay save rules: rule 4 says dialogue with no name above it is turned into Action, but the file-level test says the paragraph keeps its type 'or the core refuses the change as in rule 4'. Converting and refusing are different. Deleting a character name would silently retype the speech below it. State one behaviour, tell the writer, and make it one undo step.
- INTERNAL CONTRADICTION, Tab and suggestions: the plan promises 'A new character TOM is never turned into TOMMY', but that covers Enter only. Tab accepts the first suggestion, and Tab after a name is also the key for a parenthetical. Typing TOM and pressing Tab would give TOMMY. The same happens with a new place name that begins like an old one. Tab should accept only a row the writer has chosen.
- KEY CLASHES with what the owner already has: Ctrl+1 to Ctrl+6 are proposed for paragraph types, but Ctrl+1 to Ctrl+5 already switch Plan, Outline, Manuscript, Proofread and Deliver (ecrit/main.py:220). Ctrl+Enter is 'New scene heading' in the design package; comics uses it for a linked balloon, and the screenplay plan does not mention it. Neither proposal checked the existing shortcuts.
- TWO DIFFERENT KEYBOARDS: Enter on an empty cue makes a new panel in comics and an action line in screenplays. Enter after speech makes a new cue in comics and Action in screenplays. The comics plan has only a few lines on keys: nothing on empty page or panel headings, Backspace at a heading, Shift+Tab, suggestions, or direct type shortcuts. One shared key table with a column per format is needed.
- COMIC PDF HAS NO TOOL AND NO ENGINE: the owner asked for each format to be done properly through to PDF. The screenplay track names a library. The comics track gives measurements from a throwaway Python script and names no Rust library, no text wrapper and no plan for tagged PDFs or fonts. jumpcut's layout is fixed-width and cannot be assumed to do this page. An open-source layout library must be researched before this format is estimated.
- MISSING from the comic PDF: a title page or first-page contact block (the sample has Contact and Draft date, and Dark Horse asks for name and address on the first page), characters the font cannot print, and a balloon or caption longer than a sheet. 'Never split a balloon' has no fallback, which is the same kind of silent loss the screenplay track found in jumpcut.
- RENUMBERING HARMS SYNC: page numbers written into every heading mean one inserted page rewrites every later heading. In a 22-page test, one insertion gave 44 changed lines in the diff. When two copies each inserted a page, git merged with no conflict and left two '.PAGE 14' headings, 24 pages numbered only to 23. The proposed reader would treat the repeated number as fixed by the writer. This also breaks the screenplay track's test that changing one paragraph changes only that paragraph's bytes. Define what happens after a merge now, for example by ignoring heading numbers when IDs match.
- FIXED NUMBERS do not fit the types described: comics allows 'PANEL A' when reading but stores a number, and the prototype turned 'PANEL A' into description. Screenplay keeps scene numbers and page labels as text so that '12A' works. Use text labels in both.
- REFUSING TO EXPORT breaks the spirit of the owner's rule that the tool never gets in the way. The plan stops the PDF and tells the writer to cut a speech in two because the library cannot split it. It also proposes patching that library. The patch should be required for the first version, with the refusal only as a last safety net. Long dual dialogue and lyrics have no fix at all, only the message.
- BLANK LINES: the Fountain spec says extra blank lines in action should print. rustwell drops them, so the PDF and page count would ignore spacing the writer typed. The plan preserves them in the file but says nothing about the page. Two Shift+Enter presses inside an action paragraph also create a blank line that Fountain reads as a new paragraph; no rule covers this. Nor does any rule cover Shift+Enter inside headings, names or transitions, which must stay on one line.
- NOTES AND CUT TEXT INSIDE A PARAGRAPH have no place in either model. The screenplay plan tests '[[note]]' in the middle of a line, in a name and in cut text, but never says how they are held or shown while that paragraph is edited, or how 'written in its plain form' avoids moving or losing them.
- OVERBUILT for 'few features first' (screenplay): eleven starting items include FDX both ways, a five-part suggestion engine with ranking, automatic type changes with their own undo, find and replace, spell check, lyrics and dual dialogue. A smaller first step is typing, save and recovery, Enter and Tab, correct pages, PDF, and opening and saving Fountain. FDX, suggestions and spell check can follow one at a time.
- OVERBUILT for a first pass (comics): fixed page and panel numbers, headings covering several panels, a renumber-or-keep prompt, odd-page spread warnings with a setting, remembering each heading's spelling, reading four other spellings, and settings for typeface, paper, number style and sheet breaks. One spelling written, Johnston's and the app's old spelling read, spreads, automatic numbers and one good layout would be enough.
- OWNER QUESTION IS MISLEADING: the question about the closer page-break mode quotes only Big Fish and the sitcom. It should also say that on a third test script the normal mode placed breaks differently from Final Draft on most pages after page 10, though the total was the same. Leaving that mode out is still reasonable, but the owner should decide on the full facts.
- ACCESSIBILITY GAPS: suggestion rows are given as a fixed 16 px, although all text must scale from 100 to 200 percent. The at-most-six-rows and never-cover-the-line rules need checking at 200 percent. Comics leaves screen-reader access to painted page labels and lettering numbers as an open question, with no fallback if Qt cannot do it.
- SHIFT+TAB as 'change this paragraph's type, with or without text' puts a one-key type change on real text where most programs move focus backwards. The plan's reason is to keep an old idea from the mockup. It duplicates the type button and direct shortcuts and could be dropped from the first version.
