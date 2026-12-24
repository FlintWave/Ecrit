# Research: comic scripts

Gathered 2026-12-23, then checked by a second reviewer who tried to disprove it. Where a claim was corrected, the reviewer's note replaces it. Paths under `/tmp` were temporary.

## Summary

A flat list of typed paragraphs is enough for comic scripts; nesting is not needed. Comics add two paragraph types, comic page and comic panel, and reuse the screenplay types for everything else. A page owns what follows it until the next page, and a panel likewise.

I built a scratch Rust prototype. It handled moving a panel, splitting a panel, reordering pages, and a 2-3 spread. Its 20,000 random scripts survived write-then-read unchanged. Renumbering 10,000 paragraphs took about 12 microseconds. It does not cover title pages or run-in panel lines, and it does not keep extra blank lines.

Page, panel and lettering numbers are worked out from order, never typed. Lettering numbers restart on each page and are never written to the file.

In Fountain, write headings as `.PAGE 4`, `.PAGES 2-3` and `.PANEL 1`, with `===` before each page after the first. Captions and sound effects are ordinary cues. Three other Fountain programs opened this sensibly. The `# PAGE ONE` spelling used today vanishes from their printed output.

Today's parser finds 0 pages and 0 panels in a real 22-page Fountain comic script. It also counts a spread as one page, turns a sentence starting "Panel borders..." into a panel, and silently drops a first line such as `PANEL 1: Wide...`.

I checked conventions against 29 readable published scripts, the Dark Horse guide and Blambot's guide. I found no original Marvel-method plot to read, so that part rests on secondary descriptions.

The PDF layout follows the mockup's comic preview; a trial render came out clean.

## Proposal

## Comic scripts

### Decision

A comic script uses the same flat, ordered list of typed paragraphs as a screenplay. Two paragraph types are added: **comic page** and **comic panel**. A page owns every paragraph after it until the next page. A panel owns every paragraph after it until the next panel or page. The outline tree (page, then panels) is worked out from that order and never stored.

Page, panel and lettering numbers are also worked out from order. The document stores only what cannot be worked out: how many pages a heading covers, and a number the writer has chosen to fix.

### Tested against the hard cases

Results from a scratch Rust prototype. `P` is a page, `p` a panel, `[1:a]` is lettering number 1 with text "a".

| Case | What happens in the list | Result |
|---|---|---|
| Start | | `P1 p1 [1:a] p2 [2:b] [3:c] [4:d] / P2-3 p1 [1:e] / P4 p1 [1:f]` |
| Move page 1's panel 2 to page 4 | Move that run of paragraph IDs after the last ID of page 4 | `P1 p1 [1:a] / P2-3 p1 [1:e] / P4 p1 [1:f] p2 [2:b] [3:c] [4:d]` |
| Split panel 1 at the cursor | Split the description and insert a panel paragraph between the halves | `P1 p1 p2 [1:a] p3 [2:b] [3:c] [4:d] / ...` |
| Move page 4 to the front | Move one run of IDs | `P1 p1 [1:f] / P2 ... / P3-4 ...`, and the spread is flagged for starting on an odd page |
| Turn the spread into one page | Change one field from 2 to 1 | `P2-3, P4` becomes `P2, P3` |

- 60,000 random page and panel moves lost nothing and split no block.
- Renumbering 10,000 paragraphs took about 12 microseconds in Rust alone.

Nesting would add work and gain nothing in these cases. Splitting a panel would mean creating a container and moving children into it, and deleting a panel heading would raise the question of what happens to its contents. In a flat list the contents simply join the panel above.

**Still open:** live co-writing. If one person moves a panel while another adds a balloon to it, the new balloon could be left behind. Screenplay scenes have the same problem, so it belongs in the live-collaboration test, not here.

### Paragraph types

| Type | New? | Text the writer edits | Extra fields | Notes |
|---|---|---|---|---|
| Comic page | yes | optional note ("splash") | pages covered (1 or more), fixed number (optional) | The label "PAGE 4" is drawn by the app |
| Comic panel | yes | optional note ("inset, bottom right") | panels covered (1 or more), fixed number (optional) | Two published panel headings covered several panels |
| Description | no (Action) | the art description | | Also allowed directly under a page, before any panel |
| Cue | no (Character) | speaker and modifiers, e.g. `MARA (OFF, WHISPER)` | | |
| Balloon | no (Dialogue) | the lettered words | | One paragraph is one balloon. It may contain line breaks |
| Modifier line | no (Parenthetical) | `(link)`, `(burst)` | | Between two balloons it starts the next balloon |
| Note, Section, Synopsis, Page break | no | as in screenplays | | Sections hold chapters or acts |

The kind of lettering is worked out from the cue and never stored:

| Kind | Cue |
|---|---|
| Sound effect | `SFX`, `FX`, `SOUND FX` |
| Caption | `CAPTION`, `CAP`, `NARRATION`, `BANNER`, or a name ending `/CAP` or `/CAPTION` |
| Title or credits | `TITLE`, `CREDITS` |
| Thought | any name with `(THOUGHT)` |
| Speech | everything else |

Sound effects, bare captions and titles stay out of the cast list. `MARA/CAP` and `CAPTION (MARA)` count towards Mara only when MARA is already a known character.

The modifier menu offers OFF, WHISPER, BURST, THOUGHT, SMALL, WEAK, SINGING, RADIO, ELECTRIC, NO TAIL and LINK. Any other text is allowed, and the app never rewrites what was typed. The menu inserts capitals because one of the three Fountain programs tested did not recognise a cue with a lower-case modifier.

### Numbering

1. Pages count from 1. A heading covering two pages uses two numbers.
2. Panels restart at 1 on each page.
3. Lettering numbers restart at 1 on each page. Every balloon, caption, sound effect and title takes one, in reading order.
4. A fixed page number holds, and later pages count on from it.
5. The panel count shown beside a page is worked out, never typed.
6. When a file is opened and a page number skips or repeats, the app keeps the number as written and says so: "Page numbers skip or repeat at page 8." The choices are **Renumber** and **Keep these numbers**.
7. When a file was changed in another program, headings are matched by ID and position, ignoring their numbers. Inserting one page renumbers every later heading line, and that must not look like twenty edits.
8. If a spread starts on an odd page, show a text notice: "Pages 3-4 will not face each other in print. A spread has to start on an even page." Nothing moves by itself. A project setting turns this off for work that will not be printed.

### Commands

Each is one undo step and names paragraph IDs.

- Insert page; insert panel; insert cue, caption or sound effect.
- Split panel at the cursor. The rest of the description, and all lettering after it, goes to the new panel.
- Join panel or page to the one above, by deleting its heading.
- Move panel or page, with its contents, after a given ID.
- Make spread, and turn a spread back into one page. Combining two existing pages removes the second heading, and its panels carry on from the first page's.
- Fix page number, release it, renumber all.

### Typing

- Typing `page` or `panel` alone on a line and pressing Enter makes the heading.
- Enter moves on: page, panel, description, more description. Tab turns an empty line into a cue. After a cue comes a balloon, and after a balloon a new cue.
- Enter on an empty cue goes back to a new panel.
- Ctrl+Enter inside a balloon starts a linked balloon from the same speaker and inserts `(link)`.
- Page and panel labels and lettering numbers are drawn beside the text and cannot be edited. They must also reach screen readers. Qt's text widget will not do that for painted labels by itself, so the editor prototype has to test it.

### Fountain spelling

| Paragraph | Written as |
|---|---|
| Page | `.PAGE 4`, with `===` on its own line before every page except the first |
| Page with a note | `.PAGE 4 - splash` |
| Spread | `.PAGES 2-3` |
| Page with a fixed number | `.PAGE 14 #14#`, using Fountain's own scene-number mark |
| Panel | `.PANEL 1` or `.PANEL 2 - inset, bottom right` |
| Several panels at once | `.PANELS 2-4` |
| Description | plain paragraph, with a leading `!` only when it would otherwise be misread |
| Cue and balloon | `MARA (WHISPER)`, then the words on the next line |
| Linked balloon | `(link)` on its own line, then the next balloon |
| Caption, sound effect | `CAPTION` or `SFX`, then the words on the next line |
| Cue with no words yet, or lower-case name | leading `@` |
| Note, section, synopsis | `[[...]]`, `#`, `=` as in standard Fountain |

Reasons:

- `# PAGE ONE`, the current spelling, is a Fountain section. The specification says sections never print, and in all three programs tested (fountain-js, Screenplain, Afterwriting) the page and panel labels vanished. An artist would get a script with no page or panel numbers.
- `.PAGE` and `.PANEL` are forced scene headings. They printed in all three, and `===` put each page on a new sheet.
- Lettering numbers are never written to the file, because `1. MARA` would become a character called "1. MARA".

**Reading rules**

- A heading needs a number straight after the word: digits or words, or a single letter for `PANEL A`. "Panel borders shatter" stays description.
- After the number only these may follow: end of line, a note after a spaced dash, a note in brackets, or `:` or `.` followed by a description.
- A second number makes a range only if it is larger and is not followed by PANEL or PANELS. `PAGE ONE - 6 PANELS` is page 1.
- Also accepted: `**PAGE 1**` and `_PANEL 1_` (Antony Johnston's template), `# PAGE ONE` with a bare `PANEL 1` (files made by the current app), and `SFX: BOOM` or `CAP: text` on one line. One-line cues are accepted for reserved names only, because descriptions often begin "WIDE PANEL:" or "NOTE:".
- Each heading remembers its own spelling, so a file in Johnston's style stays in that style. New headings copy the nearest earlier one.
- Paragraphs nobody edited are written back exactly as read, including extra blank lines. Only a changed number is updated.
- A bare Fountain file with at least one numbered page heading opens as a comic. The status line says so and offers a switch. The project file stores the format.
- The writer checks its own output: if a plain description would be read back as something else, it adds the `!`.

**Known limit:** a balloon line entirely in brackets, followed by another balloon line, is read as a modifier. Screenplays have the same rule.

### What the current parser gets wrong

All in `src-tauri/src/fountain/parser.rs`, confirmed by compiling and running it.

1. It finds 0 pages and 0 panels in a real 22-page, 92-panel Fountain comic script (lines 46-47).
2. It reads `.PAGE 1` as a film scene heading.
3. It counts `PAGES 4-5` as one page, so every later page number is wrong (lines 90-101, 141-153).
4. "Panel borders shatter as he leaps." becomes a panel, and `# PAGEANT NIGHT` becomes a page (lines 47, 141).
5. A first line such as `PANEL 1: Wide on the harbour.` is taken as a title page field and lost (line 249).
6. Title page fields it does not know are dropped (lines 282-291).
7. `BISHOP/CAP`, `RENÉE`, `SFX (SMALL): tik` and `CHARACTER:` become description (lines 34, 48-49).
8. The second line of a `CAP:` caption becomes description.
9. Linked balloons share one lettering number (line 380).
10. `CAP` and `CAPTION`, and `VO` and `VOICE OVER`, are merged, so the original cannot be written back (lines 541-552).
11. `SFX` and `CAPTION` cues are listed as characters.
12. The Rust Fountain module has no writer.

The new-project template also writes the old spelling (`src-tauri/src/project/manager.rs`, from line 31). Existing tests in `tests/test_comic_fountain.py` that expect separate Sfx and Caption elements need rewriting. Their scripts stay useful as reading tests.

### Default PDF layout

It follows the comic preview in the September mockup: serif, "PAGE FOUR (five panels)", "PANEL 1." in bold running into the description, numbered lettering. Positions are measured from the left paper edge. 72 pt is one inch.

| Item | US Letter (612 x 792 pt) | A4 (595 x 842 pt) |
|---|---|---|
| Margins, all sides | 72 pt | 72 pt |
| Running head, 10 pt | 45 pt from the top: title, issue and writer at left, sheet number at right | same |
| Page heading | 16 pt bold, first line at the top margin | same |
| Gap under page heading | about 18 pt | same |
| Body text | 12 pt on 15 pt lines | same |
| Description width | 72 to 540 pt | 72 to 523 pt |
| Space above a panel | 18 pt | same |
| Space above each lettering line | 6 pt | same |
| Lettering number | right-aligned at 108 pt | same |
| Cue column | 115 to 262 pt, wraps if long | same |
| Balloon column | 270 to 540 pt, about 55 characters | 270 to 523 pt |

- **Type:** Liberation Serif by default, or Liberation Sans, as in the mockup. Courier Prime is a third choice.
- **Page numbers** print as words (PAGE FOUR), and panels as digits, so nobody confuses them with sheet numbers. A setting switches pages to digits.
- **Spread heading:** "PAGES TWO-THREE (double-page spread, two panels)".
- **Linked balloons** repeat the speaker: "6. MARA (LINK):".
- **Underlined words** in the script print bold and underlined, which letterers read as emphasis.
- **Notes** do not print unless chosen.

Sheet breaks:

1. Each comic page starts a new sheet. A setting allows running on.
2. A page that overflows continues under "PAGE TWO, CONTINUED".
3. Break between panels where possible. Never split a balloon.
4. Keep a panel label with at least two lines of its description, and a description's last line with its first lettering line.

The number that matters to a comic writer is the count of comic pages. The status bar shows comic pages and panels. The sheet count appears only in the export window.

A trial render of the sample gave three clean sheets on US Letter in the serif face. A4, the other faces and continued sheets have not been rendered.

### Sample script

Four comic pages including a spread, about two and a half sheets of content. The tested copy also had a `Format:` line on its title page, since dropped because Afterwriting prints unknown fields on the cover.

```
Title: SALT ROAD
Issue: 1
Credit: Written by
Author: Writer Name
Draft date: 23 December 2026
Contact:
    writer@example.com

.PAGE 1

.PANEL 1

Wide, across the full width of the page. Low tide before dawn. A causeway of black stone runs from the shore to a lighthouse with no light in it. MARA VOSS (50s, oilskin coat, lantern) walks it alone, small in the frame.

CAPTION (TIME/PLACE)
Hallan Sound. 4:12 a.m.

MARA/CAP
"The tide gives you forty minutes. My mother gave me thirty."

.PANEL 2

Close on Mara's boot. The water is already over the stone.

SFX (SMALL)
plish

MARA (THOUGHT)
That's early.

.PANEL 3

Mara, waist up, lifts the lantern toward us. Behind her, out of focus, a second set of wet footprints follows her own.

MARA
Toller? If that's you, say so.
(link)
If it isn't, say _nothing_.

.PANEL 4

Same angle. The lantern has gone out. We see only the whites of her eyes.

TOLLER (OFF, WHISPER)
Nothing.

===

.PAGES 2-3

[[Spread. Keep Mara clear of the fold.]]

.PANEL 1

One image across both pages. The causeway breaks open from end to end and the sea stands up on either side of it, higher than the lighthouse. Mara runs toward us. TOLLER (70s, barefoot, dressed for a funeral) stands still behind her with his hands in his pockets.

SFX
KRAAAKOOM

MARA (BURST)
RUN, you old fool!

TOLLER
I did, once.
(link)
It only made the water _curious_.

.PANEL 2 - inset, bottom right

A brass pocket watch, open in Toller's palm. It has no hands.

TOLLER (OFF)
Forty minutes, she told you?

===

.PAGE 4

.PANEL 1

Inside the lighthouse. Silence. Mara has her back against the shut door. Water beads on the wood above her head and runs upward.

RADIO (ELECTRIC)
--allan Light, Hallan Light, do you have her?

.PANEL 2

Mara looks at the radio. Its cord hangs loose, plugged into nothing.

CAPTION
To be continued.
```

Page 1 as the PDF shows it:

```
PAGE ONE (four panels)

PANEL 1.  Wide, across the full width of the page. Low tide before dawn...
     1.  CAPTION (TIME/PLACE):    Hallan Sound. 4:12 a.m.
     2.  MARA/CAP:                "The tide gives you forty minutes. My mother
                                  gave me thirty."
PANEL 2.  Close on Mara's boot. The water is already over the stone.
     3.  SFX (SMALL):             plish
     4.  MARA (THOUGHT):          That's early.
PANEL 3.  Mara, waist up, lifts the lantern toward us...
     5.  MARA:                    Toller? If that's you, say so.
     6.  MARA (LINK):             If it isn't, say nothing.
PANEL 4.  Same angle. The lantern has gone out...
     7.  TOLLER (OFF, WHISPER):   Nothing.
```

### Formats offered

First pass: one format, **Comic script**, with settings for typeface, paper, page numbers as words or digits, and new sheet per page. It replaces the three publisher-named formats in the code, which all behave the same today. The mockup's four choices (Full Script, Marvel Method, Panel-per-line, Graphic Novel) can return later as starting templates and layout settings, because all of them fit these paragraph types:

- **Marvel method:** description directly under each page, with panels and lettering added after the art. I could not find an original plot document to check this against.
- **Graphic novel:** sections for chapters.

### Tests that settle it

1. The sample opens and saves with no byte changed, and its title page survives.
2. 20,000 random scripts with awkward text come back with the same types, text, page spans and fixed numbers. The prototype passed this without title pages or comments. The real test includes both.
3. Johnston's published Fountain script opens with 22 pages, 92 panels and 176 balloons. Editing one balloon changes only that line on disk.
4. Each case in the table above gives the stated numbers, and one undo restores the exact earlier script.
5. `PAGE ONE - 6 PANELS` is one page with six panels, not a range.
6. `Panel borders shatter as he leaps.` stays description.
7. A first line `PANEL 1: Wide on the harbour.` is kept.
8. Pages 2-3 moved to 3-4 shows the spread notice, and nothing else changes.
9. The sample opens in Screenplain, Afterwriting and fountain-js with every page and panel label visible.
10. The PDF text for page 1 matches the listing above, and each comic page starts a new sheet.

### Left for later passes

- Locking lettering numbers after a script has gone to the letterer.
- Word-count hints per balloon and panel. Dark Horse suggests about 25 words per balloon and 50 per panel.
- Cover pages without a number.
- A copy-for-the-letterer export.
- Import from Word and PDF scripts, including typed lettering numbers.
- Page thumbnails showing left and right pages.

## Findings

### C1 (confirmed): A flat list of typed paragraphs is enough. Page and panel are heading paragraphs, and the page/panel tree is worked out from order when needed.

In a scratch Rust prototype, moving a panel to another page, splitting a panel, moving page 4 to the front, and turning a 2-3 spread back into one page each needed only a block move, a paragraph insert or one field change, and all numbers came out right. 60,000 random page and panel moves lost no paragraph and kept every block together. WriterDuet's documentation also lists Page, Panel, Action, Character, Dialogue, Parenthetical, Caption and SFX as line types side by side.

Source: /tmp/claude-1000/s/298517898425/scratchpad/comics/proto/src/main.rs (temporary); https://writerduet.helpscoutdocs.com/article/389-graphic-novel-template

For the design: Keep the single ordered paragraph list planned for screenplays. Add two types only: ComicPage and ComicPanel.

### C2 (confirmed): All comic numbering can be derived in one pass, fast enough to run on every edit.

Renumbering 10,000 paragraphs (506 pages) took about 12 microseconds in the release build. This was measured in Rust alone, without Python or Qt.

Source: /tmp/claude-1000/s/298517898425/scratchpad/comics/proto (command: ./target/release/proto; build output since deleted)

For the design: Store no page, panel or lettering number in the text. Store only how many pages a heading covers and an optional fixed number.

### C3 (corrected): Lettering numbers restart on every comic page and cover balloons, captions and sound effects in one sequence. Numbers typed by hand go wrong.

Four of the 29 readable scripts number their lettering (TMNT Universe 1, Teen Titans 34, Archer & Armstrong 1, Grief) and all four restart on each page. Teen Titans 34 has two number 11s on one page. Archer & Armstrong 1 has two 4s and no 10 on its first page. Blambot says each lettering item should be numbered because editors' placements refer to those numbers.

Source: https://comicsexperience.com/scripts/ ; https://blambot.com/pages/comic-script-basics

For the design: Number per page, automatically, in reading order. Print the numbers in the PDF and show them in the editor, but never write them into the Fountain file, where they would corrupt character names.

Reviewer: The rule holds but the count is wrong. At least seven scripts number their lettering, not four. The missed ones are The Once and Future Queen (252 numbers), Green Lantern 1 (about 280) and Casanova 8 (119), and all three restart on each page. Teen Titans 34 has two 11s on page three. Archer & Armstrong page one has two 4s and no 10. The evidence for per-page automatic numbering is stronger than claimed.

### C4 (confirmed): One cue can hold several linked balloons, separated by a bracketed line such as (link) or (cont). Each needs its own lettering number.

There are 543 stand-alone (link) lines across 8 of the published scripts. Antony Johnston's Fountain comic template uses (cont) for the same purpose and says so.

Source: https://antonyjohnston.com/forwriters/images/fountain/AJ-fountain-comics-template.fountain ; https://www.comicsexperience.com/wp-content/uploads/2018/09/Green_Lanterns_Annual.pdf

For the design: In comic format, each dialogue paragraph is one balloon, and a bracketed line between two of them starts the next balloon. The current parser gives both the same number.

### C5 (confirmed): Captions and sound effects are written like dialogue, so they do not need their own paragraph types.

Dark Horse's guide: 'Sound effects are indicated just like dialogue' and 'Captions are indicated the same way'. Written as cues, they appeared as character and dialogue in fountain-js, Screenplain and Afterwriting. Written as 'SFX: BOOM' on one line, they became plain action.

Source: https://images.darkhorse.com/darkhorse08/company/submissions/DHScriptFormatGuides.pdf ; local tests in /tmp/claude-1000/s/298517898425/scratchpad/comics/t

For the design: Reuse Character and Dialogue. Work out caption, sound effect, thought or speech from the cue text. Drop the separate Sfx and Caption elements from the core model.

### C6 (confirmed): Balloon modifiers belong on the cue line. The vocabulary is open-ended, so it cannot be a fixed list.

Dark Horse shows (thought), (OP), (whisper), (small), (burst) and (weak) after the name. Blambot adds OFF and SINGING. The published scripts also use electric, disembodied, tailless, jagged, ragged, wobbly, radio and combinations such as (OFF, BURST). Off-panel alone appears as off, OP, O/P, O.P. and off-panel.

Source: https://images.darkhorse.com/darkhorse08/company/submissions/DHScriptFormatGuides.pdf ; https://blambot.com/pages/comic-script-basics ; https://comicsexperience.com/scripts/

For the design: Keep the modifier as free text in the cue, offer a menu of common ones, and never rewrite what the writer typed.

### C7 (corrected): Writing pages and panels as Fountain sections (# PAGE ONE), as the app does now, loses them in other apps.

The Fountain specification says sections are ignored completely in formatted output. In Screenplain 0.12.0, Afterwriting 1.17.3 and fountain-js 1.2.4 the page and panel labels disappeared from the output. Forced headings (.PAGE 1, .PANEL 1) and Johnston's **PAGE 1** / _PANEL 1_ both printed in all three.

Source: https://fountain.io/syntax/ ; local tests in /tmp/claude-1000/s/298517898425/scratchpad/comics/t

For the design: Write .PAGE and .PANEL as forced headings, which also show up in other apps' scene lists. Keep reading the old spelling.

Reviewer: The spec quote is right. The test file used '## PANEL 1', which the app does not write. The app writes '# PAGE ONE' plus a bare 'PANEL 1'. With that spelling only the page labels vanish; panel labels print as action in fountain-js and Afterwriting (my rerun) and in Screenplain's PDF (the finder's own D_mixed file). Screenplain's HTML output also prints the page label as a heading. Forced headings still print everywhere, so the recommendation stands.

### C8 (refuted): The proposed Fountain spelling survives a round trip.

20,000 random scripts containing deliberately awkward text were written, read back and compared. None differed, and a second write gave the same bytes. Breaking two writer rules on purpose made 15,704 and 64 scripts fail, so the test can detect errors. The prototype ignored title pages, inline 'Panel 1: text' and extra blank lines.

Source: /tmp/claude-1000/s/298517898425/scratchpad/comics/proto/src/main.rs

For the design: Adopt the spelling and make this property test part of the real test suite, extended to title pages, comments and spacing.

Reviewer: The 20,000-script test passes only because heading notes were limited to '', 'splash', '(two columns)' and 'inset'. I added seven ordinary notes, such as 'TWO-SHOT of Mara', '3 birds' and '1986', and 11,611 of 20,000 scripts came back different. '.PANEL 1 - TWO-SHOT of Mara and Toller' stops being a panel and becomes description. '.PAGE 2 - 1986' is read as one spread covering pages 2 to 1986 and rewritten as '.PAGES 2-1986'. The proposal's written reading rules have the same fault. The spelling needs an unambiguous mark between number and note, or a range allowed only after PAGES or PANELS.

### C9 (confirmed): The current parser finds no pages or panels in a real Fountain comic script.

On Johnston's 22-page, 92-panel Shadowland script it reported pages=0 and panels=0, and listed CAPTION and TITLE as characters. The prototype read 22 pages, 92 panels and 176 balloons from the same file. The current parser also reads '.PAGE 1' as a film scene heading.

Source: src-tauri/src/fountain/parser.rs:46-47,90,103 ; https://antonyjohnston.com/forwriters/images/fountain/AJ-shadowlandbots1-script.fountain

For the design: Replace the comic branch of the parser instead of patching it.

### C10 (confirmed): The current parser miscounts spreads and creates false pages and panels.

PAGE THREE, PAGES 4-5, PAGE SIX came out numbered 1, 2, 3. '# PAGEANT NIGHT' became a page. The description 'Panel borders shatter as he leaps.' became a panel. The published script of Local 5 contains the real sentence 'Panel of him not replying', which matches the same rule.

Source: src-tauri/src/fountain/parser.rs:47,90-112,141-153

For the design: Require a number after PAGE or PANEL, and give a page heading a count of pages covered.

### C11 (confirmed): The current parser loses text and spelling.

A script whose first line is 'PANEL 1: Wide on the harbour.' has that line taken as a title page field and dropped. Title fields other than the seven known ones are dropped. CAP and CAPTION become the same thing, as do VO and VOICE OVER, so the original spelling cannot be written back. The second line of a two-line 'CAP:' caption becomes action. I found no function in the Rust Fountain module that writes Fountain.

Source: src-tauri/src/fountain/parser.rs:49,114-138,245-295,541-552

For the design: Only accept a title page when the first line is a recognised title key. Keep unknown keys. Keep each cue as typed.

### C12 (confirmed): The current parser misses common cue forms.

BISHOP/CAP, RENÉE, 'SFX (SMALL): tik' and Dark Horse's 'CHARACTER:' all became action. TMNT Universe 1 and both Bitch Planet scripts use the NAME/CAP or NAME/CAPTION form throughout. SFX and CAPTION written as cues are listed as characters in the statistics.

Source: src-tauri/src/fountain/parser.rs:34,48-49,302-389

For the design: Accept any uppercase letters, slashes and curly apostrophes in cues. Leave captions and sound effects out of the cast list.

### C13 (confirmed): Spreads are one heading covering two pages, and they start on an even page.

All 7 spreads found in 5 published scripts start on an even page: 2-3 (twice), 8-9, 16-17, 20-21, 24-25, 26-27. They are written PAGES EIGHT AND NINE, PAGES 2-3, PAGE TWO & THREE and so on.

Source: https://comicsexperience.com/scripts/ (Hellblazer 230, The Losers 1, 30 Days of Night, Gutter Magic 1, Green Lantern 1)

For the design: Give the page heading a 'pages covered' field and warn in words when a spread lands on an odd page. Do not move anything automatically.

### C14 (corrected): A heading like 'PAGE ONE - 6 PANELS' must not be read as pages 1 to 6.

My own first counting script made this mistake on Grief and TMNT Universe 1. Five published scripts put the panel count in the page heading.

Source: https://www.comicsexperience.com/wp-content/uploads/2018/03/GRIEF-Full-Script-1.pdf ; https://www.comicsexperience.com/wp-content/uploads/2018/09/TMNT-Universe-01-Paul-Allor.pdf

For the design: Treat the second number as a range only if it is larger and not followed by PANEL. Work out the panel count and print it, instead of storing it.

Reviewer: The problem is real, and five scripts do put a panel count in the heading. The rule offered ('only if larger and not followed by PANEL') is not enough. It still turns 'PAGE 4 - TEN MINUTES LATER', 'PANEL 1 - 3 birds' and 'PAGE 2 - 1986' into ranges or broken headings (see C8).

### C15 (confirmed): There is no single industry layout, but the common ground is clear: new sheet per comic page, clear page and panel labels, indented lettering, 1 to 1.25 inch margins.

Dark Horse asks for each story page on a new sheet with its panel count. In 18 of 26 scripts checked, every or nearly every page heading starts a sheet. Page numbers are digits in 19 scripts and words in 9 (one uses both). Four scripts mark overflow sheets as continued. Measured left margins were mostly 1.0 or 1.25 inch.

Source: https://images.darkhorse.com/darkhorse08/company/submissions/DHScriptFormatGuides.pdf ; https://comicsexperience.com/scripts/

For the design: One good default layout, close to the mockup's comic preview, with a few settings. Publisher-named formats are not needed in the first pass.

### C16 (corrected): Marvel-method plots fit the same paragraph types, but this rests on secondary sources.

Descriptions agree that the writer sends prose, the artist breaks it into pages and panels, and dialogue is added afterwards. I did not find an original plot document to read.

Source: https://en.wikipedia.org/wiki/Script_(comics) ; https://www.cbr.com/john-rozum-on-writing-marvel-style/ ; https://kennyporter.substack.com/p/how-to-easily-format-a-comic-book

For the design: Allow description directly under a page with no panels. No separate Marvel-method format in the first pass.

Reviewer: The secondary descriptions agree as stated. However, one of its own sources (the kennyporter.substack.com page) says it includes an example of a plot script from Alan Davis's website. A lead to an original was available and not followed. I did not open that document.

### C17 (confirmed): Modifiers should be written in capitals for other apps' sake.

Afterwriting treated 'MARA (whisper)' as action but 'MARA (WHISPER)' as a cue. Screenplain and fountain-js accepted both.

Source: local tests in /tmp/claude-1000/s/298517898425/scratchpad/comics/t

For the design: The modifier menu inserts capitals. Lower case typed by the writer or found in a file is still read correctly.

### C18 (confirmed): The proposed PDF measurements work on the page.

A trial render of the sample gave 3 sheets. 'CAPTION (TIME/PLACE):' (137 pt) and 'TOLLER (OFF, WHISPER):' (141 pt) fit the 147 pt cue column. The balloon column holds about 55 characters. This was a throwaway renderer in Liberation Serif on US Letter only.

Source: /tmp/claude-1000/s/298517898425/scratchpad/comics/layout.pdf (temporary)

For the design: Use these measurements as the default. A4, the sans face, Courier and continued sheets still need a test render.

## Questions for the owner

- Are your comics meant for print (issues or graphic novels, read left to right), or do you also want vertical-scroll webcomics or right-to-left manga? Print is the default in this design. The other two change the page and spread rules, so they would be added as separate settings.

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
