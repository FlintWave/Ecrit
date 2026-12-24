# Research: existing code reuse

Gathered 2026-12-23, then checked by a second reviewer who tried to disprove it. Where a claim was corrected, the reviewer's note replaces it. Paths under `/tmp` were temporary.

## Summary

I read or skimmed all 95 non-empty code files (23,351 lines), built the Rust core in a scratch copy and ran the tests. The real repo is unchanged. By lines: keep 986, keep after moving onto the new core 4,044, rewrite 8,218, shelve 10,103.

All 976 tests pass, yet PDF and ODT exports leave out every character's name. Neither CI nor the release workflow builds the Rust core, and 926 tests still pass without it. The suite cannot show that the app works.

The look is the most reusable part: theme colours, icons, stylesheet, title and status bars, dashboard and small tools. File handling, parser, editor, outline and PDF should be rewritten. There are 12 copies of the script-reading rules. On one published script whose PDF is 128 pages, the app reports 61, 84 or 42 pages depending on the screen.

Most of the pure logic is worth saving but needs correction: scene numbering, Three-Act and Save the Cat data, comic templates, contest rules and the revision colour cycle. The logline builder needs one small fix.

Tests: 161 keep, 302 port to the new core, 340 shelve with their feature, 173 retire.

The first pass is 13 small packages. The riskiest is typing in Qt while Rust owns the text, so it comes second, straight after housekeeping.

OpenSpec needs `openspec init`, a home for the parked proposal, and one ROADMAP.md listing all 55 features with their tested state. I proved the format with strict validation in scratch.

## Proposal

# What survives, and the order of work

## 1. Rules for the clear-out

- Tag today's main commit `prototype-2026-09`. Everything stays readable there for good.
- Code a later pass will really read moves to a top-level `shelved/` folder, outside the package, tests and linting. A short table in it names the owning roadmap item, what to reuse and the known faults.
- Code that must not be a starting point (the collaboration engine, the old save code) lives only in the tag, so nobody copies it by accident.
- `src-tauri/` becomes `crates/`. Nothing in it uses Tauri. One crate is the pure core, one is the thin Python binding.
- No Python fallback engine. If the core is missing, the app says so and stops.

| Verdict | Files | Lines |
|---|---|---|
| Keep as is | 8 | 986 |
| Keep after moving onto the new core | 15 | 4,044 |
| Rewrite | 21 | 8,218 (about 1,330 are the word list) |
| Shelve | 51 | 10,103 (548 are translation files) |

## 2. Module verdicts

"Pass 1" is the first working version. "Pass 2" is writing extras. "Production", "Series", "Online" and "Plugins" are later passes.

### Rust (`src-tauri/src`)

| Module | Lines | Verdict | Reason |
|---|---|---|---|
| lib.rs | 129 | Rewrite, pass 1 | Passes whole scripts as JSON and holds Python's lock during disk work |
| fountain/parser.rs | 552 | Rewrite, pass 1 | Loses text and misses Fountain rules (R5). Keep the comic caption words as data |
| fountain/elements.rs | 74 | Rewrite, pass 1 | Becomes the typed paragraph list. The type names carry over |
| fountain/dialect.rs | 261 | Move, pass 1 | Good names and descriptions. Only finished formats may be offered |
| project/manager.rs | 229 | Rewrite, pass 1 | Source of the overwrite and empty-file losses |
| project/types.rs | 156 | Rewrite, pass 1 | Field lists for characters and cover are useful. AppSettings is never used |
| two mod.rs files | 12 | Rewrite, pass 1 | Follow the new layout |

### App core (`ecrit/`)

| Module | Lines | Verdict | Reason |
|---|---|---|---|
| main.py | 1,379 | Rewrite, pass 1 | One class wires everything and saves on the interface thread. Keep the command names |
| __main__.py | 6 | Keep | Correct |
| stores/app_state.py | 386 | Rewrite, pass 1 | Second save path and second parser. Preferences become a small separate module |

### Screenplay logic (`ecrit/screenplay`)

| Module | Lines | Verdict | Reason |
|---|---|---|---|
| structure_templates.py | 790 | Move, pass 1 | Valuable data with errors to fix (section 3) |
| logline_builder.py | 155 | Keep | Correct apart from "a aging" and a missing first capital |
| name_generator.py | 55 | Keep | Works. Pass 2 screen |
| title_templates.py | 387 | Move, pass 1 | Layout data is good. The keys need fixing |
| outline_sync.py | 312 | Rewrite, pass 1 | Copies between two models. The outline becomes a view of the one document |
| autosave.py | 136 | Rewrite, pass 1 | Replaced by the recovery log and drafts |
| annotations.py, bookmarks.py, scene_tags.py | 145, 97, 99 | Rewrite, pass 2 | Tied to line or scene position and never saved. Keep categories and colours |
| spellcheck.py | 1,518 | Rewrite, pass 2 | Replace with Hunspell dictionaries through spellbook |
| scene_numbers.py | 537 | Shelve, Production | Good base for the Rust version, with faults to fix (R7) |
| revisions.py | 243 | Shelve, Production | Good colour list. Tracks page numbers, which move |
| production_reports.py | 417 | Shelve, pass 2 | Report shapes are right. Feed them from the core |
| analytics.py | 369 | Shelve, pass 2 | Same. "Tension" is only a count of exclamation marks |
| orphan_finder.py | 311 | Shelve, pass 2 | Guesses line widths and pages. Redo on the real layout |
| contest_presets.py | 201 | Shelve, pass 2 | Rules out of date and page estimate wrong (R10) |
| character_cards.py | 286 | Shelve, pass 2 | Merge with the character sheet and characters.json, three stores today |
| series_projects.py | 220 | Shelve, Series | Sound data shape, never loaded back |
| module_system.py | 220 | Shelve, Plugins | Runs any Python file unprotected |

### Export, sync and the rest

| Module | Lines | Verdict | Reason |
|---|---|---|---|
| export/pdf_export.py | 197 | Rewrite, pass 1 | Drops names and has no real pagination |
| export/fountain_export.py | 26 | Rewrite, pass 1 | One safe core call |
| export/fdx_import.py | 109 | Rewrite, pass 1 | JumpCut does it better (R6) |
| export/odt_export.py | 183 | Shelve, pass 2 | Drops names. Rebuild on the core paragraphs |
| export/epub_export.py | 550 | Shelve, pass 2 | Packaging part is reusable. Remove its own parser |
| export/share_review.py | 485 | Shelve, Online | Page styling and escaping are reusable |
| i18n/ (code and 6 files) | 622 | Shelve | Use Qt's own translation tools. Keep strings as drafts |
| sync/remote_sync.py | 501 | Shelve, Online | Rewrite then. Stores tokens in the project |
| sync/cloud_export.py | 278 | Shelve, Online | Placeholder only |
| collab/ (6 files) | 1,035 | Shelve, Online, tag only | Audit found it unsafe as a base |
| companion/ (4 files) | 389 | Shelve, Online | File transfer idea only. There is no phone app |
| plugins/ (3 files) | 297 | Shelve, Plugins | Second plugin system, not connected to the first |

### Interface (`ecrit/ui`)

| Module | Lines | Verdict | Reason |
|---|---|---|---|
| styles/theme.py, icons.py | 172, 96 | Keep | The look the owner likes. The design track checks contrast |
| styles/stylesheet.py | 547 | Move, pass 1 | Remove the tab underline and use one adjustable text scale |
| components/title_bar.py, status_bar.py | 222, 132 | Move, pass 1 | Add system window moving and real numbers |
| components/presence_indicators.py | 67 | Shelve, Online | Only for live co-writing |
| screens/dashboard.py, new_project.py | 331, 237 | Move, pass 1 | Remove the false week card and offer only finished formats |
| screens/editor.py | 2,384 | Rewrite, pass 1 | 13 classes in one file, all built on raw text. Reuse the completion pop-up, node drawing and rail layouts |
| overlays: find_replace, sprint_timer, logline_builder | 132, 120, 250 | Keep | Self-contained widgets |
| overlays: command_palette, shortcuts, scratchpad, reading_mode, statistics, settings, title_template_dialog | 150, 101, 78, 68, 139, 472, 129 | Move, pass 1 or 2 | Good shells. Feed them from the core and drop emoji and unbound shortcuts |
| overlays: snapshots, autosave_browser | 177, 101 | Rewrite, pass 1 | Become one Drafts window where bringing back a draft can be undone |
| overlays: character_sheet, character_cards_panel, annotations_panel, reports, analytics_dialog, orphan_finder_dialog, spellcheck_dialog, compare_drafts | 211, 281, 118, 189, 206, 78, 86, 178 | Shelve, pass 2 | Return with their feature |
| overlays: series_panel | 330 | Shelve, Series | Returns with series |
| overlays: sync_settings, cloud_export, share_review, collaboration, companion, marketplace | 194, 169, 181, 272, 182, 217 | Shelve, Online and Plugins | Must not appear in the app until they work |

## 3. Corrections to the logic worth saving

| Logic | Correct | Must change |
|---|---|---|
| Save the Cat | 15 beats, right order | Fractions of 110 pages: catalyst .11, break into two .23, midpoint .50, all is lost .68, break into three .77 |
| Three acts | Act split | Write its own beats: set-up, inciting incident, first turning point, midpoint, second turning point, climax, resolution |
| Hero's Journey, Story Circle, Five-Act, Kishotenketsu, Eight Sequences | Names, counts and order look right. I did not check them against the original books | Mark positions as approximate |
| Missing against the design | n/a | Freeform, and TV four-act with teaser |
| Comic templates | Page counts, and spreads on left-hand pages | Remove the duplicate spread entry |
| Loglines | Five templates and the length check | a/an, first capital |
| Title pages | Six layouts | Merge "Written by" and "Art by" correctly. Use one key per fact |
| Scene numbers | Locking, simple inserts | No repeats, keep order, accept A1 and 1a, read existing numbers, OMITTED, US or UK style |
| Revision colours | First ten | Editable cycle with ivory and second white offered |
| Contests | The idea | New dated data with links, real page count |

## 4. Tests

| Group | Count | What it covers |
|---|---|---|
| Keep, runs unchanged | 161 | Theme, stylesheet, icons, palette, timer, scratchpad, find bar, loglines, title templates, screenplay templates, names |
| Port, keep the case and call the new core | 302 | Comic parsing (45), outline (34), snapshots (23), scene numbers (17), production reports (19), autocompletion (12), PDF, find and replace, bookmarks, annotations |
| Shelve with the feature | 340 | Cloud, plugins, modules, companion, series, sharing, ODT, EPUB, revisions, reports screens |
| Retire | 173 | Old collaboration engine, old state object, "has this attribute" checks, tests with no assertion |

A ported case is a plain file: script in, expected paragraphs or pages out. Rust and the interface can then share it. New tests that matter most:

- open a script and close it, and the bytes match
- read the PDF text back
- compare page counts with reference PDFs
- kill the app mid-typing and reopen

## 5. First pass, in order

Each package is one OpenSpec change and ends in something that runs. Size is relative.

| # | Change | Size | Ends with | Needs |
|---|---|---|---|---|
| 0 | `rebuild-foundation` | S | CI builds the core and is green. OpenSpec valid. Old app tagged. README says it is not safe for real work | none |
| 1 | `typing-core` | L | A plain window: type, paste, split, join, undo, force-kill, reopen, nothing lost | 0, and the comics track's answer on paragraph types |
| 2 | `linux-packages` | S | That same window installs and runs as a Flatpak and an AppImage | 1 |
| 3 | `fountain-file` | M | A command that opens any sample script and writes it back unchanged | 1 (paragraph types) |
| 4 | `project-folder` | M | The window opens and saves real projects. Full disk, outside edits and same-name projects are all safe | 1, 3 |
| 5 | `screenplay-pages` | L | A command that turns a script into a correct PDF, checked against reference PDFs | 3 |
| 6 | `app-frame` | M | Dashboard, new project, import, settings and both themes in the kept look | 4 |
| 7 | `writing-screen` | L | Formatted screenplay typing with scenes, characters, completion and true page numbers | 4, 5, 6 |
| 8 | `comic-format` | L | A comic script written and printed from the same window | 5, 7 |
| 9 | `outline-view` | M | Move a scene on the outline, type on the page, undo both in order | 7 |
| 10 | `plan-documents` | S | Plan pages, loglines and structure templates saved in the project | 6, 9 |
| 11 | `proofread-deliver` | M | Page preview, title page, PDF and Fountain copy | 5, 7, 8 |
| 12 | `local-drafts` | M | Save a draft, see it in a list, bring it back, undo that | 4, 7 |

Packages 5 and 6 can run beside 4 and 7 where the table allows. The app is worth trying after 7. The first pass is done after 12.

### Riskiest first

1. **Typing in Qt while Rust owns the text (1).** Everything depends on it. Pass mark: no key over 16 ms from press to paint, and 10,000 random edits with paste, drag, emoji and input methods leave both sides identical. The throwaway live co-writing test from the backbone research runs here, on a branch that is then deleted. If this fails, stop and rethink before building screens.
2. **Comic paragraphs (1, then 8).** Pages, panels and balloons must fit the paragraph list before its types are fixed. Settle this on paper before package 1 starts.
3. **Page layout (5).** Screen, page count and PDF must come from one calculation. Start early, since it needs no interface.
4. **Matching paragraphs after an outside edit (4).** Names repeat too often to match by text alone.
5. **Flatpak file access (2).** Early on purpose, so folder permissions shape the project code.

### Left out of pass 1 on purpose

Spell check, reports, analytics, annotations, bookmarks, tags, character sheets, ODT, EPUB, contests, scene locking, revision colours, series and everything online. Each keeps a roadmap line.

## 6. Making openspec/ valid without losing anything

1. Run `openspec init --tools none --no-animation`. In my trial it only added `config.yaml`, `specs/` and `changes/archive/`.
2. Put the project's fixed rules in `config.yaml`: Rust and PySide6, local-first, no AI features, WCAG 2.2 AA. Add the rules "list research with links and dates" and "each task group ends in something that runs". The CLI feeds these into each artifact's instructions.
3. Move `changes/visual-version-history/proposal.md` to `openspec/ideas/visual-version-history.md` with git mv. It returns to `changes/` when it has requirements. Do not mark it `skip_specs`, because it does change behaviour.
4. Move `roadmap.yaml` and `status.yaml` unchanged to `openspec/history/2026-09/`.
5. Create `openspec/ROADMAP.md`, the one living list. Columns: feature, old milestone, tested state, pass, change. Correct the links in README.md and `openspec/README.md`.
6. Do not write main specs for the 55 "done" features. Specs arrive when each change is archived.
7. Package 0 carries `skip_specs: true`. Every other package has specs with `### Requirement`, SHALL, and `#### Scenario` with WHEN and THEN. Requirement text stays under 500 characters.
8. CI runs `openspec validate --all --strict` and `openspec validate --archived`.

Suggested spec names: `script-document`, `undo-history`, `crash-recovery`, `script-file`, `project-storage`, `page-layout`, `pdf-export`, `app-shell`, `appearance`, `script-editor`, `comic-script`, `outline`, `plan-documents`, `proofreading`, `delivery`, `drafts`, `linux-install`.

### Tested state of the 55 existing features

Based on my tests, code reading and the earlier audit.

| State | Features |
|---|---|
| Does what it says | design-system, settings-modal, find-replace, theme-toggle, sprint-timer (no 60-minute preset), command-palette (simple match, not fuzzy), fountain-export, logline-builder, title-templates |
| Works in part | rust-core, fountain-parser, dashboard, manuscript-editor-basic, proofread-phase, deliver-phase, new-project-wizard, scene-navigator, statistics-modal, keyboard-shortcuts, format-system (17, not 19), compare-drafts, reading-mode, scratchpad (not saved), git-snapshots, structure-templates, production-reports, share-for-review (local file only), i18n, module-system, epub-export, analytics, fdx-import, character-cards, orphan-finder (a line-shortening tool, not what the entry says) |
| Loses or damages work | project-file-management, plan-phase, outline-graph, import-screen, autosave (restore), remote-sync, real-time-collaboration, series-projects |
| Wrong output | pdf-export, odt-export, contest-presets, spellcheck |
| Shown but never saved or connected | character-sheets, bookmarks, scene-tags, annotations, scene-numbers, revisions-wga, plugin-marketplace, android-companion (desktop half only) |
| Placeholder | cloud-drive-export |

Designed but never built, to add to the roadmap: outline inspector with in-node writing, dropping a node between two others, alternates, read aloud, smart quotes, locked pages, omitted scenes, true print preview, cover page editor, import from PDF, RTF, ODT, Celtx and Highland, custom format files, resizable rails that remember their width, episode switcher, expiring review links, contest export that removes the writer's name.

## 7. For the coordinator

- If packaged versions were ever published, their release pages need a clear warning, because the audit found ways they lose work. I did not check whether any are public.
- The pagination choice (JumpCut or our own layout) belongs to the screenplay track. My package order works either way.
- My scratch copy, probes and trial OpenSpec project are in `/tmp/claude-1000/s/298517898425/scratchpad/reuse`.

## Findings

### R1 (confirmed): PDF and ODT exports silently drop every character name.

Exported a sample with SARAH and MARCUS speaking, then read the PDF back with pdftotext: the parentheticals and dialogue are there, the names are not. The ODT has empty Character paragraphs. The Rust parser stores the name in `name`, while both exporters read `text`. The comic PDF loses speaker names the same way. The PDF also printed *asterisks* literally, left-aligned centred text and used Noto Sans, because no font files are bundled in the repo.

Source: src-tauri/src/fountain/elements.rs:8; ecrit/export/pdf_export.py:91,119-131; ecrit/export/odt_export.py:131; scratch probe pdfprobe.py

For the design: Rewrite PDF export. Accept a layout only by reading the PDF's text back and comparing page counts with reference scripts. Bundle the fonts.

### R2 (confirmed): Neither CI nor the release builds compile or include the Rust core.

No mention of maturin, cargo, rust or ecrit_core in either workflow file. With the core blocked, 926 tests pass and 1 file is skipped, so CI would stay green. In that state PDF export writes the raw Fountain text. I did not check which releases were actually published.

Source: .github/workflows/ci.yml; .github/workflows/release.yml:88-165; scratch probes nocore.py and p7.py

For the design: Package 0 makes CI build the core and fail without it. Delete every Python fallback, so there is one engine and no silent second mode.

### R3 (corrected): All 976 tests pass, but many prove little.

976 passed in 51.6 s with 67% line coverage. Of 964 test functions, 31 assert nothing, 105 assert only weak things (exists, not None, hasattr, size above zero) and 163 reach into private fields. The PDF tests check that a file exists, not what it says. Nine dialogs or panels have 0% coverage.

Source: pytest --cov run and probe/ta.py in the scratch copy; tests/test_exports.py:180-250

For the design: Do not use the test count as a progress measure. Port the cases as data and add read-back tests for files and PDFs.

Reviewer: 976 passed at 67% coverage, and the 964 / 31 / 105 / 163 counts reproduce. Only eight dialogs or panels have 0% coverage; the ninth zero-coverage file is __main__.py.

### R4 (corrected): Twelve separate pieces of code decide what a script line is, and they disagree.

On the public Big Fish script (reference PDF 128 pages) the app reports: pages 61 (Rust stats), 84 (status bar and analytics), 42 (contest check), 41 (reader export); characters 48, 79, 107, 89, 43 or 80; scenes 190, 196 or 197. The cast report lists 'A FAT CATFISH' and 'CUT TO BLACK.' as cast.

Source: scratch probe p3.py; copies in parser.rs, app_state.py, analytics.py, production_reports.py, scene_numbers.py, orphan_finder.py, spellcheck.py, character_cards.py, outline_sync.py, share_review.py plus epub_export.py, reader_export.py, editor.py

For the design: One paragraph list and one page layout in the core. Reports, statistics, exports and rails read those and never look at raw text.

Reviewer: Every page, scene and character number reproduces, and the reference PDF has 128 pages. The evidence lists 13 files, not 12, and several of them hold more than one copy of the rules.

### R5 (confirmed): The Rust parser loses text and misses published Fountain rules.

Tested: '...and then nothing' becomes a scene heading and loses a dot; lower-case 'int. house' and 'INT HOUSE' are missed; '!' stays in forced action; ÉLISE, 'BOB & SUE' and one-letter names are not characters; extra title page keys are dropped; if the first line contains a colon, that opening block disappears; '# SPREAD (4-5)' is not a page; 'Panel discussion breaks out' becomes a panel. Cut text (boneyard) is discarded.

Source: scratch probe p2.py; https://fountain.io/syntax/

For the design: Rewrite the reader. Turn these cases into the first acceptance tests.

### R6 (confirmed): An open-source tool already covers much of the script and Final Draft conversion, but it does not save files byte for byte.

JumpCut 2.1.0 (MIT, 2026-09-14) reads and writes Fountain and FDX and makes paginated PDFs. On the same FDX file the existing importer lost scene numbers, title page keys, the page break and centring, and repeated the two-speaker dialogue as one garbled line. JumpCut kept all of it, adding one 'Fmt:' line. A Fountain-to-Fountain pass of Big Fish still differed from the original (33 lines in the diff).

Source: https://github.com/SimonGZ/jumpcut ; https://crates.io/crates/jumpcut ; scratch probe p6.py

For the design: Drop the FDX importer. Use JumpCut for FDX, and for pagination if the screenplay track agrees. Do not use its writer for normal saves.

### R7 (confirmed): Scene numbering is sound for simple cases and wrong for real production cases.

Adding a scene between locked 5 and 5A gives a second '5A' on renumber. Insert between 5 and 5A gives 5, 5B, 5A. In 5,000 random runs of 1 to 4 inserts, 1,710 ended out of order. The 27th insert is '5AA', which the module's own ordering places before 5B. Numbers already in the script are ignored. OMITTED scenes are not supported. US practice is A11 between 10 and 11; UK practice is 10A, then 10aA between 10 and 10A.

Source: ecrit/screenplay/scene_numbers.py:268-352,466-528; scratch probes p1.py and p8.py; https://en.wikipedia.org/wiki/Shooting_script

For the design: Keep the lock-and-insert idea and tests, move them into Rust keyed by paragraph ID, add US/UK as a setting and add OMITTED. Belongs to the production pass.

### R8 (confirmed): The Three-Act template is Save the Cat under another name, and Save the Cat's percentages are partly page numbers.

All 13 Three-Act beats are Save the Cat beats. All Is Lost is 75 and Catalyst 12, which are pages in a 110-page script (about 68% and 11%), while Midpoint 50 is a true percentage. Break into Three is 80; the usual page is 85, or 77%. The field is never used in the app. Page figures came from a web search summary, not Snyder's book.

Source: ecrit/screenplay/structure_templates.py:49-242; scratch probe p4.py; https://www.studiobinder.com/blog/save-the-cat-beat-sheet/

For the design: Rewrite Three-Act with its own beats. Store beats as fractions and work out the page target from the planned length.

### R9 (confirmed): Comic templates create each double-page spread twice, and beats become nonsense scene headings.

'# PAGES 4-5' is followed by '# SPREAD (4-5)', and the 22-page issue counts as 19 pages. Screenplay beats turn into 'INT. THEME STATED - DAY'. Spreads do start on even, left-hand pages, which is right for print.

Source: ecrit/screenplay/structure_templates.py:502-551; ecrit/screenplay/outline_sync.py:63-67; scratch probe p4.py

For the design: Fix the data. Beats become outline cards or section headings, never scene headings.

### R10 (confirmed): The contest checks are out of date and measure pages wrongly.

Big Fish is judged 'approximately 42 pages' and fails all seven contests. Big Break: the app requires a title page and allows 80-130 pages; the rules say remove the title page or its contact details, suggest 80-120 and disqualify over 150. PAGE: app 70-120; rules 80-120 with a hard limit of 135. Austin: app 70-130; rules about 90-120. Nicholl: the app says no WGA number on the title page; the Academy page (still showing the 2024 round) allows it. I did not find page limits for BBC, BlueCat or Sundance.

Source: ecrit/screenplay/contest_presets.py:29-150; https://www.finaldraft.com/big-break-screenwriting-contest/ ; https://pageawards.com/the-contest/the-rules/ ; https://austinfilmfestival.com/wp-content/uploads/2026/12/SPLAY-COMPETITION-RULES.pdf ; https://www.oscars.org/nicholl/about

For the design: Shelve until real page counts exist. Rebuild as a dated data file with a link and 'checked on' date per contest, shown to the writer.

### R11 (confirmed): Revision colours are right for the first ten and incomplete after that. The feature is a label only.

White to Tan matches common lists. The app then jumps to '2nd Blue'. Wikipedia lists tan, ivory, double white, then double blue, and says the order varies by production. A search summary of Final Draft's help page also puts a second White after Tan; the page itself returned 403. In the app the colour is never saved, and 'Revision marks' changes nothing in any export.

Source: ecrit/screenplay/revisions.py:20-40; ecrit/main.py:930-957; https://en.wikipedia.org/wiki/Shooting_script

For the design: Make the colour cycle an editable list with a sensible default. Mark revisions per paragraph, not by page number. Production pass.

### R12 (confirmed): Bookmarks, scene tags, annotations, revision state, scene locks, added dictionary words and character sheet edits are never saved, and several leak into the next project.

Set a bookmark, tag, annotation, lock and revision, saved and went to the dashboard: none were in any project file. Opening a second project showed the first one's bookmark, tag, annotation and Blue revision. No code calls the save functions. Nothing in the app can add an annotation. The status file says bookmarks and tags persist per project.

Source: scratch probe p5.py; grep of ecrit/ for to_json, to_dict and save_characters callers; openspec/status.yaml:171-189

For the design: Rebuild all of these as items anchored to paragraph IDs inside the one document. Keep their categories and colours as data.

### R13 (confirmed): The spell checker flags mostly correct words.

Its list holds 7,841 words. On Big Fish it flagged 1,305 distinct words; Hunspell's US English dictionary accepted all but 50. The list takes up about 1,330 of the file's 1,518 lines.

Source: ecrit/screenplay/spellcheck.py:9-1340; scratch run with hunspell -d en_US; https://crates.io/crates/spellbook (0.4.2, MPL-2.0, 2026-06-03)

For the design: Replace the list with Hunspell dictionaries through the spellbook crate. Keep the idea of skipping headings, cues and notes, driven by paragraph type.

### R14 (confirmed): The interface code is the best reuse, with known rule breaks.

Theme tokens match the written spec for the main colours. 18 of 33 stylesheet text sizes and 31 of 73 inline ones are under 14 px. The active tab has a 2 px underline. Command palette rows use emoji. The window has no title bar of its own and moves itself with move(), with no system-move call; from my knowledge of Wayland this does not work there, not tested. The shortcuts panel lists six shortcuts that are not bound, including Ctrl+S and Ctrl+O.

Source: ecrit/ui/styles/theme.py; ecrit/ui/styles/stylesheet.py:60-63; ecrit/ui/overlays/command_palette.py:106; ecrit/main.py:51,1236-1260; ecrit/ui/overlays/shortcuts.py:12-46

For the design: Keep tokens, icons and widget shapes. Replace fixed sizes with one text-size scale, build the shortcut list from the real commands, and use Qt's system move and resize.

### R15 (confirmed): Some screens show misleading information.

'This week, words written' shows the open script's total. Comic projects get no category label because the dashboard still uses old format names. Double-clicking a series episode opens nothing. Clicking a scene jumps to the first heading with the same text. The scratchpad is lost on closing.

Source: ecrit/main.py:1346-1353; ecrit/ui/screens/dashboard.py:63-98,291-312; ecrit/ui/screens/editor.py:2137-2155; scratch probe p8.py

For the design: Show a number only when it is measured. Leave the week card out until writing sessions are recorded.

### R16 (confirmed): Translation reaches almost nothing a writer sees.

Only the companion, marketplace and collaboration dialogs call the translator. English has 178 keys, Spanish 107, French 79, German 42, Japanese 40, Portuguese 40. About 250 source lines hold fixed English text. I did not assess translation quality.

Source: ecrit/i18n/; grep of ecrit/

For the design: Shelve the custom translator. Wrap every new string with Qt's own translation call from the first package, and use the existing strings as drafts for a translator to check.

### R17 (confirmed): openspec/ is not yet a valid OpenSpec 2.3.0 project.

`openspec doctor` reports 'unhealthy: Missing openspec/config.yaml'. `openspec validate --all --strict` fails visual-version-history because it has no spec deltas. No specs exist. In a scratch copy, `openspec init --tools none` added only config.yaml, specs/ and changes/archive/ and left the roadmap, status and research files alone. A full trial change then passed strict validation and archived correctly.

Source: openspec CLI 2.3.0 run in scratch folder reuse/ospec

For the design: Setup is small and safe. Steps are in the proposal.

### R18 (corrected): The existing roadmap marks all 55 features done, which testing does not support.

Its targets run from 2025-Q1, but the first commit is 2026-09-09. By my reading plus the earlier audit, about 9 of the 55 do what their entry says. Several designed features have no code and are not on the roadmap: alternates, read aloud, page locking, omitted scenes, PDF/RTF/Celtx/Highland import, the outline inspector, smart quotes, expiring review links.

Source: openspec/roadmap.yaml; openspec/status.yaml; git log; grep of ecrit/; design package README.md

For the design: Carry all 55 names into one ROADMAP.md with a tested state each, and add the designed-but-missing items so nothing is lost.

Reviewer: 55 features, all marked done, with targets from 2025-Q1 and a first commit on 2026-09-09: all right. 'About 9 do what their entry says' is one too many. The title-templates entry promises thriller, comedy, drama, horror and sci-fi templates, and none exist. Its comic title page also loses the artist and issue number when the app reads it back.

### R19 (confirmed): OpenSpec will archive a change with unfinished tasks if told yes.

`openspec archive <name> -y` archived a change at 1 of 2 tasks. `openspec validate --archived` then failed it with '1 incomplete task'.

Source: scratch folder reuse/ospec

For the design: Run both `openspec validate --all --strict` and `openspec validate --archived` in CI.

## Questions for the owner


## Problems found in the proposals (screens, reuse)

- CONTRADICTION, Qt version: screens requires PySide6 6.12 or newer. The packaging research pins 6.11.3 because Flathub's PySide base has no 6.12, and reuse schedules the Flatpak as package 2. Reuse does not mention a version. Suggested fix: pin 6.11, ship no animations, and read the desktop's reduced-motion setting directly if it is ever needed.
- CONTRADICTION, title bar: screens uses the desktop's own frame and removes the drawn bar. Reuse keeps components/title_bar.py in pass 1 and adds system move and resize to it. Only one can be built. The tested evidence favours the desktop frame.
- CONTRADICTION, drafts: reuse puts a Drafts window in pass 1 (package 12). Screens puts snapshots and comparing drafts in 'soon after' and designs no screen for them. The September Manuscript screen has a History card with drafts, Snapshot and Compare at the top of its right panel. Screens drops it without telling the owner, who has asked for drafts and versions.
- CONTRADICTION, notes: the screens first pass depends on notes (scene notes in Manuscript, notes in the Outline inspector, and a Proofread stage that is only a notes list with 'Add note'). Reuse moves annotations to pass 2, and package 11 lists no notes. Neither says whether a note is saved as Fountain [[note]] text or in a side file. 'Current line' is also undefined in a read-only Proofread page.
- CONTRADICTION, scope: reuse package 6 includes an import screen and package 10 includes loglines and structure templates; screens defers all three. Reuse marks the Final Draft importer 'rewrite, pass 1' but no package contains it. Screens puts Find and replace in the first pass, but no reuse package contains it, and replace-all needs a core command that undoes in one step.
- CONTRADICTION, order: screens builds Deliver second, before Outline and Plan. Reuse builds it eleventh. In reuse's order a writer cannot export a PDF from the app until package 11, although PDF is part of doing each format properly. Move a plain 'Export PDF' button into package 7.
- OVERBUILDING: together the first pass is 13 packages and all five stages, with a command finder, five layout widths with drawers, six text sizes, an inspector and a drafts window. The owner asked for working software with few features first. A smaller first release would be packages 0 to 8 plus PDF export and plain drafts, with Outline, Plan and Proofread following one at a time.
- Header fit fails the screens track's own check 3. In OpenDyslexic it overflows a 1440px window at 100%, and at 200% on 1280, 1366 and 1440. Liberation Sans overflows 1280 at 200%. The proposal does not say that the mock hides the save word on narrow windows, so 'Not saved' would vanish exactly where space is short. The save state must always be visible, and the tabs should fold when they do not fit rather than at a fixed 620.
- The outline graph is reduced to a straight row of cards in script order; free placement and threads wait. The owner named the node graph as the one new idea he wants to show writers. This cut may be right, but it should be put to him as a question. It is not in owner_questions.
- More of the look changes than the rules require: all shadows go, light corners shrink from 12/16/20 to 10/12/16, and the History, Scratchpad and This week cards disappear. The owner said to change only what breaks the rules. Some removals follow from 'nothing appears until it works', but they should be listed for him.
- The colour table misses roles a writing app needs: selected text, find matches, the message row, hover and spelling marks. Its automated check covers only listed pairs, so these would go untested. The light primary button's edge is 2.87 on side rails and 2.69 on panels, below the proposal's own 3:1 line. Accent and error text on a selected row fall below 4.5 in the dark theme.
- Missing messages: folder permission lost or folder moved, read-only file, and an outside edit that cannot be combined. The backbone rules require keeping both versions and saying so in that last case. Opening a single .fountain file in the Flatpak grants only that file, so side files are invisible, and neither proposal handles this. It is also undefined when 'Saved' turns to 'Not saved' while autosave and the recovery log run.
- The 'keep unchanged: 161 tests' figure is wrong. At least 10 of them require commands for features the same proposal removes: Remote Sync, Cloud Export, Share for Review, Series Manager, bookmarks, annotations, EPUB, Production Reports, totals of at least 25, 29 and 44 commands, and at least three export commands. One also needs the old main window that is being rewritten.
- theme.py is marked 'keep as is', but the light palette fails contrast and screens changes colours and corner sizes in both themes. A kept test also fixes heading weight at 500, while screens sets headings to regular. Theme and stylesheet belong under 'move', with the new token table as the target.
- No package owns accessibility. Screens lists checks (Orca pass, 100 to 200% text, three fonts, keyboard only), but no reuse package ends with them. Bundling the fonts is also unassigned. The owner requires an accessibility pass for every interface, so add these to the finish line of packages 6 to 11.
- The drafts package does not say how drafts are stored. Today's snapshots call the git program, and the packaging research says the KDE Flatpak runtimes contain no git. The choice (that research recommends the git2 library) affects packages 2 and 12 and needs stating now.
- Comic line types are incomplete. Screens lists Page, Panel, Dialogue, Caption and SFX, with nothing for panel description, speaker name or a balloon note such as 'off' or 'burst'. Its mock joins the speaker to the dialogue on one line. Reuse says these types must be settled before package 1, so this list should not be treated as final.
- S15's advice to paint script colours from the line type adds work for no gain. On a full script, rewriting the view's formats took about 25 ms. Qt's syntax highlighter, the obvious way to follow that advice, froze for about 1.1 seconds, which would break the 'no waits' rule.
- The beat corrections are partial. Reuse gives new fractions for five of the 15 Save the Cat beats and leaves the other ten unchecked. All 15 should be rebuilt from one source, with the page numbers kept beside them.
- Keeping 51 shelved files (10,103 lines) in a shelved/ folder as well as in the tag creates two homes for dead code. The tag alone would do, with each roadmap line naming the file path at that tag.
- Ctrl+= and Ctrl+- change text size everywhere except on the Outline, where they zoom the canvas. Someone who relies on larger text loses that shortcut on one screen. Give canvas zoom its own keys.
