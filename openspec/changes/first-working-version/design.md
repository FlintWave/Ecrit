# Design: first working version

Date: 2026-12-23. Status: approved by the owner on 2026-12-24.

Research notes named here live in `openspec/research/` and start with `2026-12-23-`. Their detailed
tables apply unless this document says otherwise. Where two notes disagree, this document decides.

## 1. Intent

Écrit is for people who write scripts for a living or for love and who do not think about software.
It must open instantly, never make them wait, never lose a word, and never need the internet to write.

**What makes it worth using:** formatting is always right without effort, the story map shows the
script from above, and every past state of the work can be brought back.

**Owner's rules that shape everything**

- Working software with few features first, then more.
- Writing, and everything between the core and the window, is local and immediate. No spinners.
- Losing the internet never stops anyone writing. Online features come later and are required then.
- Keep the September look. Change only what breaks the owner's interface rules.
- Friendly to people coming from a Mac, not a copy of macOS and no glass effects. Equal on Linux,
  Windows and macOS.
- Simplest possible layouts. No AI features in this version. Later ones are possible (the owner, 2026-12-26).

**This fails, even if it runs, if:** a writer loses text; a button does nothing; the page count on
screen differs from the PDF; a non-technical writer meets a word like "commit" or "node"; or a later
feature needs the core rebuilt.

## 2. Approaches considered

### How the parts share the script

| Approach | Good | Bad |
|---|---|---|
| **A. One live document in the core (chosen)** | One undo everywhere, notes stay attached, sync can attach later | More work before the first features show |
| B. Every part reads and rewrites the script file | Quick to build | Notes drift, two undo systems, close to today's faults |
| C. Core and window as separate programs | One can crash alone | Every key makes a round trip. The author of the Xi editor wrote that this split ["was not a good idea"](https://raphlinus.github.io/xi/2020/06/27/xi-retrospective.html) |

The owner chose A on 2026-12-23.

### Whether to build on a sync library now

Loro, Automerge and Yrs were measured in Rust and all are fast enough for local typing. None is needed
in this version. A trial attached Loro beside a plain model and kept two copies identical through 150
rounds of mixed edits (`local-first-backbone`). It had no Python or Qt in it and no type changes, and
identical copies do not prove the result is what the writers meant. Step 1 repeats it in the real stack.

### Git as the save and undo system

The owner asked whether git could be the file system for the whole program. It could be made to work,
but the app would still need a live document and a crash log, so git would add machinery and give the
writer nothing extra. Its normal merge left a scene in the script twice when both copies had moved it,
and its manual warns against keeping any part of a repository in a cloud-synced folder. So this version
has no git. It returns, hidden, when sending to and getting from remotes is built (section 13).

## 3. How the parts talk to each other

This is the shared language. Every module uses these five things and nothing else.

| Thing | What it is | Rule |
|---|---|---|
| **Document** | The live project, held once, in Rust | Nobody else keeps a second copy that can be edited |
| **Command** | A named request to change it: "split paragraph 8f3a at 12" | The only way anything changes |
| **Notice** | What actually changed, numbered in order | Every module gets the same notices in the same order |
| **Snapshot** | A frozen, numbered, read-only view | Slow work reads this, never the live document |
| **Job** | Slow work running in the background | Results for the screen, such as page numbers, are dropped if the document has moved on. Saves and exports always finish the snapshot they started from |

**One edit, start to finish**

1. The writer presses a key. The page widget turns it into a command.
2. The core applies it completely or refuses it with a reason. Nothing is half applied.
3. The page updates at once from the core's answer. This is the only work done during the keystroke.
4. The command goes to the history writer, which runs on its own thread.
5. The notice goes to everyone else: scene list, story map, page counter, word count. They catch up
   within a frame or two, and page numbers within about 50 ms. What is quick runs on the window's thread
   after the page is painted, and is measured. Everything else is a job (`project-backbone`).

### Commands

Every command carries: a random session ID, a sequence number, the document version it was made
against, where it came from (typing, paste, menu, story map, outside file, restore, dictation, later a
co-writer), and a format version number.

- **Text:** insert text, delete text, split paragraph, join paragraphs, change type, insert
  paragraphs, delete paragraphs, move paragraphs.
- **Structure:** move scene, move page, move panel, set pages covered. These are groups of the above
  that undo as one step.
- **Story:** set scene summary, set scene color, edit the color key, add idea, turn idea into scene, set
  two speeches side by side.
- **Project:** set title-page field, set project setting, edit plan document, new draft, rename draft,
  remove draft, set main draft, name version, set format.

Rules, each with an automated test:

- Commands name paragraphs by ID, never by line number or list position.
- Splitting, joining, moving and changing type are always recorded as exactly that. No command
  replaces a whole paragraph or the whole script as a shortcut.
- The core has no Python, Qt, network or disk code. It builds and tests on a machine without them.
- Only `fountain` reads or writes Fountain. Only `pages` decides page breaks. Only `store` touches the
  project folder. A test fails the build if another module does.
- No disk, network or slow work runs on the interface thread, and the core lets go of Python's lock
  during long calls.
- A listener that sleeps for half a second does not delay typing.

### Modules

```
crates/ecrit-core    document, commands, undo rules, Fountain reading and writing, numbering
crates/ecrit-store   project folder, safe saving, history database, outside changes
crates/ecrit-pages   page breaks, page numbers, PDF, later Final Draft files
crates/ecrit-py      thin Python binding, one module: ecrit._core
ecrit/app            start-up, command table, jobs, settings
ecrit/ui             frame, stages, panels, dialogs, theme
```

If the Rust core is missing the app says so and stops. There is no Python stand-in for it.

**One command table** feeds the menus, shortcuts and screen reader names, so a feature is described
once. A command search box can use it later.

## 4. The project document

One project holds:

- project settings, plan documents and the color key, shared by all drafts
- one or more **drafts**, each with its title page, script and notes; one is the **main draft**
- **ideas:** cards that are not in the script yet, kept as plain text in `Plan/Ideas.md`

### Paragraphs

A script is one flat, ordered list of paragraphs. Each has a permanent ID, a type, its text, and the
exact bytes it was read from. Nesting is not needed: scenes, pages and panels are headings that own
what follows them. This was tested for comics with 60,000 random moves (`comic-scripts`).

| Type | Screenplay | Comic script |
|---|---|---|
| Scene heading, Transition, Lyric, Centred | yes | no |
| Comic page, Comic panel | no | yes |
| Action | action | description |
| Character | name | speaker, caption or sound-effect cue |
| Dialogue | speech | one balloon |
| Parenthetical | yes | modifier line such as `(link)` |
| Section, Synopsis, Note, Page break, Cut text | yes | yes |

- **Numbers are worked out:** scene, page, panel and lettering numbers. The document keeps only what the
  writer chose, as a text label, so "12A" and "Panel A" both work. One exception reaches the file:
  automatic comic page and panel headings are rewritten on save when their numbers change, and that
  does not count as an edit. Headings the writer numbered stay as typed.
- **IDs** are random, so two offline copies never clash. A draft made from another keeps the same
  paragraph IDs, which is how drafts are compared. A command therefore names the draft and the
  paragraph.
- **Bold, italic, underline, inline notes and cut text** stay in the paragraph's text as Fountain
  marks. The page shows the marks in a muted colour. Hiding them can come later.
- **Notes** are Fountain notes in the script file, so they survive in any app. A scene note is a note
  paragraph under the heading.
- **Text positions** count Unicode code points in the core. Conversion to Qt's counting happens in
  the binding and nowhere else.

### Undo and redo

- There is no limit and no slider. Undo and Redo both work after closing and reopening. Redo is
  Ctrl+Shift+Z, or Shift-Command-Z on a Mac.
- One order of steps covers the script, map, notes and plan. Undo takes the most recent step that
  belongs to the draft on screen or to the shared plan. Steps made in another draft are left alone.
- **Undo shows what it did.** It opens the place that changed and names the step in the message row, so
  a plan edit is never undone out of sight.
- If something in another draft depends on the step, such as an idea already turned into a scene there,
  undo stops and offers to go to that draft.
- Making, renaming, removing and choosing the main draft are not on this list. Each can be reversed
  from the draft menu.
- A step is a sensible unit: a run of typing ends at a pause of two seconds, a sentence, a cursor move
  or 200 changes. Paste, move, type change and replace-all are one step each. One dictated phrase is
  one step.
- The menu names the step: "Undo Move Scene".
- Undoing and then typing never destroys anything. The undone work appears in Browse Versions as
  "Set aside, Tuesday 3:14 PM, 212 words".
- When undo reaches the start of today's session it says so in the message row, and continues on the
  next separate key press.
- Changes from outside, imports and restores are ordinary steps and can be undone.

## 5. Files and history

### The project folder

```
Saltwater/
  Second Draft.fountain      every .fountain file here is a draft
  Darker Ending.fountain
  Plan/Synopsis.md, Ideas.md plain text
  Versions/                  one folder per version the writer named
  data/                      project ID, format, settings, paragraph IDs (documented JSON)
```

- Everything a writer made on purpose is in the folder and readable without Écrit.
- **The script opens even if `data/` is missing or damaged.** Settings come back from this
  computer's history if it has them, and paragraphs get their IDs back by comparison or get new ones.
- Matching paragraphs after an outside edit uses rules of our own, tested on 5.7 million paragraphs with
  known answers: 0.07 wrong in 1,000. The move detection of the `similar` library made 1.39
  (`2026-12-24-outside-changes`).
- There are no lock files or databases in the project folder. Locks do not work through the Flatpak
  file portal in any released version checked (`packaging`).
- Nothing depends on the folder's name. On macOS it can later be given an `.ecrit` ending so that it
  shows as a single document. That is untested.
- A single `.fountain` file opens directly. Nothing is added beside it until a feature needs it, and
  then the app offers to make a project.
- Names for drafts and versions follow the same rules as project titles: never overwrite, add a number
  when needed, keep the writer's exact wording in `data/`.

### History

One permanent history per project, in a SQLite database in the app's own data folder on this computer.
It serves undo, crash recovery and automatic versions. There is no second system.

**What you name travels with the project; what is automatic stays on this computer.** The history
holds every deleted line, and project folders get emailed, zipped and shared. The cost is that a second
computer starts without the automatic history. It still has every draft and named version. **Save a
Copy with History** makes a complete private backup when the writer wants one.

**Finding the right history.** `data/` holds a random project ID. The history remembers that ID, the
folder's last location and the last saved hash of each script.

| What the app finds | What it does |
|---|---|
| Same ID, same place | Uses the history |
| Different ID, same place | Another computer changed the ID. Keeps the history and takes on the new ID |
| Same ID, new place, old place gone | The folder was moved. Uses the history |
| Same ID, new place, old place still there or cannot be checked | It is a copy. Gives it a new ID and its own copy of the history |
| An ID this computer has not seen | Starts a new history |
| No ID, single file | Matches by location and content |
| Any doubt | Opens the file as it is on disk and never applies recovered text without asking |

Two paths that lead to one folder are not a copy.

**How it is kept**

- SQLite in write-ahead mode, with exclusive locking. Each edit is committed as it arrives. A thread of its own
  flushes it to the disk at least every half second and on save, paste, losing focus and closing. Macs use
  their stronger flush.
- Every row has a checksum, because SQLite does not notice a changed byte. The app remembers outside the
  database how far it was flushed, and watches that the file is still there.
- Recent changes are rows. Closed sessions are packed with zstd. A full copy is kept every 10,000
  changes and before restores, imports and large outside changes.
- **Why SQLite:** it is an existing, proven tool, and locks work normally in the app's own folder. It lost no
  confirmed record in 3,300 forced kills and more than 7,000 power cuts of a virtual machine
  (`2026-12-24-sqlite-history`). While the app runs, no other program can read the database.
- **Size:** in a plain log, a million simulated changes to a 120-page script took about 1 MB, or about
  10 MB with the full copies. Step 3 measures SQLite with plan and notes included.

**When the history itself has a problem**

1. Saving the script never depends on it.
2. If it cannot be written, the message row says "Undo history is not being kept" and the app keeps
   trying.
3. After any gap, or if it is damaged or missing, recording starts again with a full copy of the
   project. A damaged file is set aside and the writer is told. The database is checked on opening, and a second copy is kept.
4. The Flatpak and the AppImage each have their own data folder and so their own history. Removing the
   app's data removes it. The app says so when a known project opens with no history.

**Erase History** removes everything, or everything before a date. It finishes a save first, and refuses
if the disk is not answering. It lists removed drafts, set-aside work and missing projects that exist
nowhere else, and the drafts and named versions that still hold older text, and lets the writer choose.
A clean history is written and flushed before the old one, its second copy, any damaged files set aside
and undo in memory are deleted. It says plainly what it cannot reach: backups, cloud copies, a second computer, the other package, and files
already sent. Settings lists every history on the computer, including projects whose folder is gone.

### Saving

The writer never has to save. The script file is rewritten after a short pause, when the window loses
focus, and at once on Ctrl+S or Command-S.

1. If the file is read-only, stop, say so, and keep the changes in the history.
2. Compare the file on disk with the last known version. If it differs, use the outside-change route.
3. Record in the history what is about to be written: its size and hash.
4. Write a new file beside it, flush it, swap it in, flush the folder. On FAT, where the swap failed
   every power-cut test, keep a complete spare copy while writing in place, and do the same on exFAT as
   a precaution. ext4 and btrfs passed. Mac and Windows disks are not tested yet.
   A spare never ends in `.fountain`, so it is never taken for a draft.
5. Check the file that was just replaced. If another program saved it in that instant, keep it and treat
   it as an outside change.
6. Show "Saved" only after the flush succeeds, and record that the save finished.

Every file in the folder is compared before it is written, not only scripts. `data/` is never
rewritten just because it did not match.

**On opening**

| The script on disk | What happens |
|---|---|
| Matches the last finished save | Newer changes in the history are replayed, with "Recovered 214 words" |
| Matches a save that was started | The save is marked finished, then newer changes are replayed |
| Cannot be read, or is a cut-off or mixed piece of that save | It is set aside, and the text is restored from the history or the spare |
| Anything else | It is an outside change |

**Closing** while words are not safely on disk tries the script, then the history, then offers "Save a
copy somewhere else". The app does not quit silently while anything exists only in memory, including
when the computer is shutting down.

**What we aim to promise,** once step 3 has tested it on SQLite:

- An app crash loses at most the last key. If the disk is stalled at that moment, it loses what was typed since
  the stall.
- A power cut loses at most about a second, on drives that honour a flush.
- If the disk stops responding, typing continues and the message row says so within a second. Until it
  recovers, those words exist only in memory and a crash would lose them.

### Changes made outside Écrit

Cloud folders, other programs and, later, git all come in this way. The app checks on opening, on
returning to the window, every few seconds, and before each save.

- **It compares with the right version.** A cloud service can swap in a file from another computer that
  never saw today's work. Comparing that with the last save would look like a deletion. So `data/` holds one
  small file per computer, written only by that computer. It says which script it describes and, for each
  computer, the number of the newest save the script contains. From these the app knows which version is
  newer, and which one both sides share.
- **When in doubt, nothing is removed.** If no shared version is found, words that are on only one side
  are kept and marked. If the file is simply an older version, perhaps a backup put back on purpose, the
  app asks which to keep.
- **It never removes text this computer added without saying so.** The message row names what changed,
  with Undo.
- Differences become one undoable step, "Changed outside Écrit". If both sides changed the same
  paragraph, one version stands and the other is in a note directly below it, which does not print. If one
  side deleted what the other changed, the changed text stays.
- Either computer gets the same result, whichever side is "here". For that, both sides are matched by
  paragraph ID only when `data/` describes both, and otherwise both by their words. The history remembers
  every file it has combined, so combining the same two files twice adds nothing.
- The app asks when the file is an older version, when less than 40% of its words are recognized, and when it
  holds git's conflict marks.
- Plan documents are treated like scripts.

| A draft file is | What happens |
|---|---|
| Renamed | Recognised by its content and kept as the same draft |
| New, including a cloud service's "conflicted copy" | Announced, and offered as a draft or for comparison |
| Gone | "This draft's file is gone", with Put It Back or Remove Draft |

**Two copies of the app.** A second start of the same package brings the first window forward. A
Flatpak and an AppImage, or two computers, cannot see each other, so each treats the other's saves as
outside changes. The test: every word typed in either copy is in the script or in a kept version.

### Opening and importing

- A file that cannot be fully read opens read-only with a message, and is never written.
- Creating or importing always makes a new folder. Nothing existing is overwritten.
- Settings, scripts or side files from someone else can never run anything or point outside the
  project.
- A folder that moved or lost permission shows "Choose this project's folder again". A file still in
  the cloud shows "This file has not been downloaded yet". Neither ever shows an empty script.
- Folders made by the September version open as plain scripts and are never changed. That version was
  never published, and none were found on the owner's computer.

## 6. Reading and writing Fountain

One reader and one writer, used by both formats. Only the parser files of `rustwell` (MIT) are vendored.
It gives the exact position of every element. It has gaps we must fill: `EXT/INT` headings, headings
followed directly by text, extra blank lines, a space after `CUT TO:`, and the title page rule below.
It cannot write Fountain, so the writer is ours.

- **Untouched paragraphs go back exactly as they came,** byte for byte, including blank lines.
- A changed paragraph is written plainly, read back in place, and given a force mark if it would come
  back as something else.
- **Title page:** the block counts as a title page only when its first line starts with a known key.
  `Issue` is one of the known keys. This keeps `FADE IN:` and `PANEL 1: Wide` in the script.
- **Blank lines** the writer adds are kept in the file and count on the page. A blank line inside one
  paragraph is held with Fountain's two-space mark.
- **Which format?** A project records it. A single file with numbered `.PAGE` or `.PANEL` headings opens
  as a comic. The format is shown, and switching it is one undoable step that changes no words.
- **Comic scripts** read only comic headings. `INT. LIGHTHOUSE` and `CUT TO:` are description there.
- Comic pages and panels are written as `.PAGE 4`, `.PAGES 2-3` and `.PANEL 1`, which printed in all
  three Fountain programs tested (fountain-js, Screenplain, Afterwriting). The old `# PAGE ONE`
  spelling and Antony Johnston's template are read and kept.
- A range is read only after the plural, so `.PANEL 1 - TWO-SHOT` and `.PAGE 2 - 1986` keep their notes.
- When an outside edit changes comic page numbers only, that is not treated as twenty edits. Repeated
  numbers after a merge are renumbered and reported.
- **Speech without a name** cannot exist in Fountain. While a name is empty the speech stays a speech,
  so clearing MARCUS and typing LENA is safe. It becomes action only when the cursor leaves the empty
  name or the name's line is removed, as part of that undo step.
- **Empty paragraphs** live in the document and history and are not written to the script.

Full syntax and test cases: `screenplay-layout-and-editing` section 5 and `comic-scripts`.

## 7. Screenplay pages

`ecrit-pages` is the only module that knows about page layout. The scene list, status bar, on-screen
page breaks and PDF all use its one answer.

- **`jumpcut` 2.1.0** (MIT) is vendored and pinned, and used for page breaks and PDF only. It is fed our
  paragraphs, with our IDs, never Fountain text.
- **How close it is to Final Draft,** on its own test scripts: 128 of 128 pages of *Big Fish*, 50 of 53 of
  a sitcom, but only 13 of 37 page starts in *Gumshoe*, which drifts from page 11. Its closer
  "industry" mode matched all of them. We leave that mode out because its author tuned it by
  decompiling Final Draft. We look for the cause of the drift ourselves.
- **It must be patched** to keep splitting any paragraph too long for a page: action, speeches, dual
  dialogue and lyrics. Unpatched, 52 of 150 sentences of one long paragraph vanished from the PDF with
  no error. Before any export the module checks that every word that should print is there. If something still cannot
  fit, the app names the paragraph and does not produce a PDF with missing words.
- The copyright line is added to the contact block by our code.
- Characters the script font lacks are listed before export. Other alphabets come later.
- US Letter and A4. Automatic (MORE) and (CONT'D), dual dialogue, title page, scene numbers in the
  margin when switched on. On the writing page, dual dialogue is shown one speaker above the other with
  a label. The preview and PDF show it side by side.
- Exact measurements are in `screenplay-layout-and-editing` section 2.

**Pass mark:** through the real chain (our reader, our paragraphs, `jumpcut`), *Big Fish* matches on 128
of 128 pages. The sitcom and *Gumshoe* score at least 50 of 53 and 13 of 37, and the gap stays visible
in every test run.

## 8. Comic pages

- One format, **Comic script**. The September choices return later as starting templates.
- Lettering numbers restart on every page, are drawn beside the text, print in the PDF, and are never
  written to the file.
- **On the writing page** a cue sits above its balloon and a panel heading above its description, each on
  its own line. The preview and PDF join them as in the September comic preview: "PANEL 1. Wide..." and
  "2. LENA: It was never about the stars." Measurements are in `comic-scripts`.
- The drawn page, panel and lettering numbers must also be spoken by a screen reader.
- The PDF starts with the title page or a contact block, as publishers ask.
- Each comic page starts a new sheet. A balloon may split across sheets only when it is longer than a
  sheet, and is then marked as continued.
- A spread that starts on an odd page gets a quiet notice.
- **Still to choose: the layout engine.** `jumpcut` lays out fixed-width screenplay only. The comic
  step starts with a short test of existing Rust text-layout and PDF libraries on the four-page sample
  script. Needs: serif text, wrapping columns, embedded fonts, US Letter and A4.

## 9. Keys

Two rules cover nearly everything. **Enter** makes the paragraph that usually comes next. **Tab**
makes the other likely one.

| At the end of | Enter | Tab |
|---|---|---|
| Scene heading | Action | Action |
| Action | Action | Character |
| Character | Dialogue | Parenthetical |
| Parenthetical | Dialogue | Dialogue |
| Dialogue (screenplay) | Action | Parenthetical |
| Transition | Scene heading | Scene heading |
| Comic page | Panel | Description |
| Comic panel | Description | Cue |
| Description (comic) | Description | Cue |
| Cue | Balloon | Modifier line |
| Balloon | Cue | Modifier line |

- **Comic page and panel headings** have no typed text, so they are not "empty". Enter makes the next
  line and Backspace removes the heading.
- On any other **empty** line nothing is added. Enter and Tab change the line's type instead: in a screenplay
  an empty name becomes action; in a comic an empty cue becomes a new panel.
- **Tab in the middle of text** does nothing. **Shift+Enter** adds a line inside a paragraph, except in
  headings, names and transitions.
- **Ctrl+Enter** starts a new scene heading in a screenplay and a linked balloon in a comic.
- **Ctrl+1 to Ctrl+6** choose the line type. The status bar always names the type and
  offers the list. In the September code Ctrl+1 to 5 switched stages.
- **Stages** move with Ctrl+[ and Ctrl+], as in the September design package, and with Ctrl+PageUp and
  PageDown.
- **Suggestions** for names and places never replace typed text unless the writer picks one with the
  arrow keys. Typing TOM never becomes TOMMY.
- Automatic changes (a line starting `INT.` becomes a heading) undo on their own and are not repeated
  on that line.
- On macOS, Command replaces Ctrl.
- **Escape** moves from the page to the panels and back, since Tab is used for writing. Something open closes first.
- **No F keys, for anything.** Many keyboards and all Macs use them for brightness, sound and the like.

## 10. Screens

The September design is in `openspec/design/september-2026/` and governs every screen it covers. Any
screen it does not cover, such as Browse Versions, Compare Drafts and the ordered map, gets a mock-up
that the owner approves before it is built.

`mockups/` shows the writing screen in the September look with larger text and repaired contrast. The
mock-ups are redrawn before step 6, because they differ from this text:

- the right panel starts closed
- a Menu button sits at the left of the header on Linux and Windows
- the header shows the draft name, not the author, and has no "Find a command" box
- the row of icons and the scene heading in the status bar go
- in a comic, the speaker sits above the speech

### The frame

- **A normal window frame,** so moving, resizing, snapping and full screen work as people expect. macOS,
  Windows and KDE draw it. On GNOME, Qt draws it with a plugin we ship, and it follows the desktop's
  light or dark setting. Checked on GNOME and KDE in step 4.
- **Header:** project and draft name, the stage tabs, and the word "Saved" or "Not saved", which is
  always visible.
- **Menus:** the system menu bar on macOS. On Linux and Windows one "Menu" button at the left of the
  header holds the same menus, and Alt+M opens it.
- **Three parts, the same in every stage:** list on the left, work in the middle, details on the right.
  The right panel is closed until asked for. It sits beside the page when there is room and slides over
  it only in narrow windows, never covering the line being typed. On the map it always slides over, so
  cards do not jump.
- **Status bar:** page position, line type, word count.
- **Message row** under the header, only when something needs attention. It stays until dealt with and
  is read out by screen readers.
- Stages not built yet are not shown.

### Stages

| Stage | First version |
|---|---|
| **Projects** | Continue writing, New project, Open, project cards |
| **Plan** | Logline, Synopsis, Pitch, Treatment, New document |
| **Outline** | The story map (section 11) |
| **Manuscript** | Scene or page list, the formatted page, notes and characters in the right panel, find and replace |
| **Proofread** | The script read-only with a list of every note |
| **Deliver** | Page preview, title page, Export PDF, copy as Fountain |

### Look

What changes from September, and why:

| Change | Reason |
|---|---|
| Filled stage tab instead of an underline | Owner's rule |
| Glows, gradients, side stripes and glass gone | Owner's rule |
| Text at least 14 px, body 16 to 18 px, scaling to 200% | Owner's rule |
| Darker light-theme greys, brighter control edges | Contrast rule |
| Fully rounded controls become 10 px corners | Owner's rule on pills, and tall text was clipped |
| Normal title bar above the header, so two rows at the top | Safer on Linux. A single bar can come later |
| Bottom-right icons move into the menus | Simplest possible layout |
| History, Scratchpad and This Week cards missing | Not built yet. They return with their feature |

Everything else stays: colours, serif type, Courier Prime page, purple accent in the dark theme,
terracotta in the light theme, plain shadows and other corner sizes.

- The colour table in `first-pass-screens` section 5 is a starting point. Four pairs in it still fail:
  the light button edge on rails and on panels, and dark accent and error text on a selected row. It
  also lacks selected text, find matches, hover, the message row and spelling marks. An automated check
  covers every pair the app really uses.
- The header folds its tabs into a menu when they stop fitting.
- Interface fonts: Liberation Serif, Liberation Sans, or OpenDyslexic. A screen font never changes the
  page count. All fonts ship with the app.
- No animations. Nothing is shown by colour alone.

### Accessibility

Every step ends with its own check: keyboard only, 100% to 200% text in all three fonts, contrast in
both themes, and spoken names read automatically through Qt. Passes with the Orca screen reader, real
input methods and drag and drop run in a virtual machine with its own desktop, so they never touch the
owner's session.

## 11. The story map

A script is one line from the first page to the last, so the map is too: a single line running down the
page. The owner chose this on 2026-12-23. Pictures: `mockups/map-1-all-scenes.png`,
`map-2-scene-open.png` and `map-3-one-scene.png`.

**Boxes inside boxes**

- **Acts are boxes that hold scenes. Scenes are boxes that hold their action and speeches.** If the
  writer uses sequences, they are boxes between the two. A script without acts just has scenes.
- Every box opens and closes. With all scenes closed, the map is a clean list of the whole story, one
  row per scene: number, place, time, one-line summary and color.
- **The arrow** opens a scene in place, with the rest of the story still around it.
- **Opening the scene itself** (double-click or Enter) shows only that scene. **Whole story** goes back to
  the same spot. Esc does the same.
- The app remembers which boxes were open. Opening and closing is not an undo step.

**One line**

- The line joins each box to the next. It never connects two scenes that are not neighbors, and scenes
  never branch, because only one is on the page or screen at a time.
- **The only split is speech.** When two characters talk at once, the line divides into two boxes side by
  side and joins again straight after. This is the same dual dialogue the script page and PDF show. Two
  is the limit, because that is what the format prints.
- **Dragging a scene moves it in the script,** also into another act. Dragging a closed act moves all of
  it. Move Up and Move Down do the same.
- **Ideas** wait in their own box at the end until dragged into the story.
- Opening Outline is never blank. The writer's scenes are already there.
- The scene list on the left starts closed here, because the map already is that list.

**Scene colors**

- **The writer picks the color and decides what it means.** Nine swatches, and a name typed once: "Blue
  means Lena's story". That is the color key, one per project, the same everywhere in the app.
- One color per scene. Beat and Final Draft store one, so more would be lost on the way out.
- The name always shows beside the color, so nothing depends on seeing the difference.
- The app never chooses colors by reading a scene. A later option could color by day and night or
  inside and outside, using only the scene heading.
- **Colors travel.** Each is written into the script file the way the Beat app does it:
  `INT. KITCHEN - DAY [[COLOR BLUE]]`. The key is written as one readable note, such as
  `[[Scene colors: blue = Lena's story, red = Danger]]`, so anyone who gets the project or only the script
  has both. Apps that do not know colors show them as notes, which do not print.
- Final Draft files carry the color of each scene when that export is built. They have no place for the
  meanings. What Fade In keeps is still to be tested. Details: `scene-colors`.

**Other formats**

- **Comics:** pages are boxes that hold panels, and panels hold captions and balloons. Issues or chapters
  are the outer boxes. Facing pages are marked as a pair.
- **Podcasts and audio plays,** when they come: episodes hold segments, with the same split for people
  talking over each other.
- **Game scripts** are the one place for real branching dialogue. They come much later as their own
  template, and work with existing systems such as ink, Yarn Spinner and Unity dialogue tools.

**Rules for all of it**

- To a screen reader the map is an outline that opens and closes: Up and Down move between rows, Right
  opens, Left closes. Everything can be done from the keyboard.
- The map keeps no copy of the story. It draws from the document and changes it with commands.
- It says "map", "act", "scene" and "idea", never "node" or "graph". Écrit does not claim to be the
  first: Fade In, Causality, Scrite, WriterDuet, Final Draft and others show scenes visually.

## 12. Drafts and versions

Two words. A **version** is a saved moment. A **draft** is a script you write in.

- **Browse Versions:** a list by day and writing session, with the script as it was beside it.
  Bring Back replaces the draft as one undoable step. Open as New Draft leaves it alone.
- **Name This Version** saves the draft and the plan documents in a folder under `Versions/`,
  as plain files. Bring Back can restore it on any computer.
- **Plan documents have their own Browse Versions.** Bringing back a draft leaves the plan alone, and
  the app says so.
- **New Draft** copies the current one and asks whether it is the next draft or an experiment. Only
  the first choice makes it the main draft. Each draft remembers what it was copied from.
- **Remove Draft** takes the file away and keeps its text in the history.
- **Compare Drafts** lists the scenes that differ, in words, and shows the chosen scene side by side,
  or one above the other in a narrow window. Changed words are marked with a symbol and tint, because
  underlining already means something in a script. A screen reader hears "added" and "removed" with the
  words.
- **Make Main Draft** changes a label and nothing else.
- Export always uses the draft on screen, and names it.
- **Copy as Fountain** leaves out notes, cut text and scene colors unless the writer asks for them, and
  says what the copy contains. Colors have their own choice.
- **This version cannot combine two drafts.** You can compare them, copy text across, and choose the main
  one. Bringing chosen scenes over from another draft is the next addition here.
- A test bans git's terms from the version screens.

## 13. Where later features attach

Two attachment points, both in place from the first version.

| Later feature | Attaches at | Note |
|---|---|---|
| Git remotes, cloud drives, sharing by file | **Files:** the outside-change route | Git runs hidden, outside the project folder, and sends only chosen versions, never the history |
| Picture of draft history | Each draft's "copied from" record | The owner's idea, postponed and not dropped: a map of drafts, with a list beside it. Proposal: `openspec/ideas/visual-version-history.md` |
| Alternates for one line or scene | Paragraph IDs | Trying another version without a whole new draft |
| Phone companion | Files first, then commands | The core has no Python or Qt, so a phone app can reuse it |
| Live collaboration | **Commands:** a co-writer is another source of commands | Loro is the leading candidate. A separate project, with a review screen |
| Vocalist read-back | Snapshot in, position notices out | Reads by paragraph, so the page can follow the voice. Uses Vocalist's local address, which in the Flatpak needs a network permission, so that is added only when voice ships |
| Hex dictation | Ordinary typing today, commands later | Hex types at the cursor, so it should work from the start. Its command line can add vocabulary, so character names could be offered to it |
| Plugins | The same commands and notices | The current plugin code runs anything it finds and is removed |
| More formats | A format is a table: paragraph types, keys, page layout | Podcast, audio play and stage come first after this version |
| Game scripts with branching dialogue | A format with choices, plus import and export for existing dialogue systems | Much later, and the only format whose map branches |
| Final Draft files, spell check | `ecrit-pages` and the page widget | First additions after this version |
| Structure templates, logline builder | A plan document listing the beats | Never touches the script or map by itself |

Voice and dictation stay optional. Whether they are suggested apps or downloads inside Écrit is
decided when that work starts.

## 14. Speed

| Action | Limit on the reference laptop |
|---|---|
| Key press to letter on screen | 16 ms worst, 2 ms typical in our code |
| Open a 120-page script | 200 ms |
| Correct page numbers after an edit | 50 ms at 120 pages, 150 ms at 600 |
| Undo, or jump to any past version | 16 ms |
| Story map with 300 scenes | no visible wait |

The reference laptop is the owner's (Intel i7-8750H, already used to measure Vocalist). So far the parts
were timed one at a time on a fast desktop, drawn off-screen: a key press 0.8 ms typical and 3 ms worst
without the core, page numbers 7.5 ms at 127 pages, and a jump to an old version about 2 ms. The whole
chain, a real display and a laptop have not been measured.

## 15. When it is safe to write in

The owner will not use Écrit until told it is safe. There are three answers.

| Answer | Meaning | Needs |
|---|---|---|
| **Stop** (now) | Do not write in it. Do not open project folders from other people | |
| **Try-out** | Throwaway text or copies only, if the owner agrees to try it | The core checks below pass on the exact package handed over |
| **Safe** | Real writing | Every check in `safe-to-use-gate`, as corrected by its reviewer, passes on that package. Then two weeks of try-out with no lost text, and a second reviewer finds no way to lose work |

Four checks in that note change. The one that says a deleted sentence is found nowhere after closing
becomes the Erase History check below, because the history keeps deleted lines on purpose. The size
limit on the recovery log becomes a check that closed sessions are packed. Rewriting September projects
is dropped, because they are never changed. Final Draft file checks wait until that feature is built. If the owner prefers not to
do the try-out, someone else does, or a longer automated run takes its place.

**Core checks for Try-out**

- Kill the app at 500 random moments, reopen, and compare with what was typed.
- Cut the power of a virtual machine during saving, on btrfs, ext4 and FAT, with a virtual drive that
  drops unflushed writes. The old way of saving must fail this test, to prove the test works.
- Full disk, read-only file, failed flush, and a disk that hangs for five seconds while typing.
- Every kind of unreadable byte: the file on disk does not change.
- Change one word in real published scripts, save, and check that nothing else changed.
- Another program changes the file during unsaved typing: both edits survive.
- A cloud service swaps in a file from another computer that never saw today's work: both sides'
  words survive.
- Two copies of the app on one project, including Flatpak beside AppImage: every word typed in either is
  in the script or in a kept version.
- The project folder is copied, renamed, moved, or restored from a backup: the right history is used.
- The history is full, damaged or deleted: the script still saves and the writer is told.
- The app is closed, or the computer shut down, while words are not yet on disk.
- A project prepared by an attacker runs nothing and reaches nothing outside its folder.
- A full session sends nothing over the network. The first version contains no network code.
- After Erase History, a deleted sentence is found nowhere in the app's files or the project, apart from
  drafts and named versions the writer chose to keep.
- A script copied as Fountain contains no notes or cut text unless asked for.

**Later packages.** Features already trialled stay Safe if every check passes again on the new package. New
ones are Try-out until they have had two weeks of their own.

Any later bug that loses text returns the answer to Stop until it has a test and a fix.

## 16. Tools and platforms

- **Python with PySide6 Essentials 6.12.1**, shipped inside every package so the Qt that was tested is
  the Qt that runs. This is untested in a Flatpak. Step 4 decides it, including accented and Asian input
  and X11. It needs macOS 14. If it fails, fall back to 6.11.3 with Flathub's base, and record the Qt
  version in every safety report, because that Qt updates separately.
- **Rust** core through PyO3 0.30, built as part of the normal Python build.
- Vendored: `rustwell`, `jumpcut`. Libraries: `similar`, `rusqlite` with SQLite built in, `zstd`.
  Licences are checked against GPL-3.0 in CI.
- **Linux first:** our own Flatpak file and an AppImage. The .deb and .rpm are dropped.
- **App ID:** `org.flintwave.Ecrit`, matching Vocalist. It names the data folder that holds the history, so
  it is fixed before step 3. Flathub would also require control of that web address.
- **Flathub** waits. The owner would have to write the packaging file and the submission personally, with no
  AI help, answer the reviewers personally, and say which code was AI-written. They could still refuse.
- **macOS and Windows** build and run their tests in CI from the start, so nothing Linux-only creeps
  in. Giving them to people waits for signing ($99 a year for Apple) and testing on a real Mac.
- **CI** builds the core, fails if it is missing, and runs the tests with networking off. The
  runs on a Mac and on Windows are nightly and on request, because they take the longest.
- Interface tests use Qt's offscreen mode only. No test starts a nested desktop session.

## 17. What happens to the existing code

Of 23,351 lines, not counting tests: about 800 stay as they are, about 4,200 move onto the new core,
about 8,200 are rewritten, and about 10,100 are set aside. Some of those return with their feature. The
collaboration code is not reused, because it was found unsafe (`existing-code-reuse`).

- The theme, icons, dashboard, new-project screen, logline builder, timer and template data survive,
  with the corrections listed in the note.
- Everything else is in a copy that the owner keeps outside of this repository (since 2026-12-26). There is no second
  folder of unused code.
- `openspec/` becomes a valid OpenSpec project. The old roadmap files move to `openspec/history/`, and
  one `openspec/ROADMAP.md` lists all 55 old features with their tested state, so nothing is forgotten.

## 18. Order of work

Each step is its own OpenSpec change with requirements and tasks, and ends with something that runs.

| # | Step | Ends with |
|---|---|---|
| 0 | `rebuild-foundation` | Core builds in CI, old app tagged, roadmap in place |
| 1 | `typing-core` | A plain window that types, splits, moves and undoes, with Rust owning the text |
| 2 | `fountain-file` | Any sample script opens and saves back unchanged |
| 3 | `project-and-history` | Projects save safely; force-quit and reopen loses nothing |
| 4 | `linux-packages` | That window runs as a Flatpak and an AppImage |
| 5 | `screenplay-pages` | A script becomes a correct PDF from the command line |
| 6 | `app-frame` | Projects, new project, menus, settings and both themes |
| 7 | `writing-screen` | Real screenplay writing, true page numbers, find, Export PDF, Browse Versions, Erase History. **First Try-out** |
| 8 | `safe-to-use` | Every check green, then the two-week trial. **First version that is safe for screenplays** |
| 9 | `comic-script` | A comic script from typing to PDF |
| 10 | `drafts-and-versions` | Named versions, drafts, compare |
| 11 | `story-map` | Open and close acts and scenes, color them, move one, type on the page, undo in order |
| 12 | `plan-documents` | Plan pages |
| 13 | `proofread-deliver` | Notes list, page preview, title page |

Step 8 has no comics, drafts, named versions, story map or plan pages yet. Its checks run again before
each later step is handed over. Work on step 9 can start while
the two-week trial runs.

Step 3 has five parts, and together they are the backbone: `history-store`, `project-backbone`,
`combine-versions`, `safe-saving`, `project-folder`. No later step starts before every part in
`BACKBONE.md` is connected in the running program (owner, 2026-12-24).

**Step 1 is the riskiest and comes first on purpose.** Its pass mark: 10,000 random edits, with paste,
drag, emoji and input methods, leave the page and the core identical, and no key takes over 16 ms. If
it fails, the work stops and the design is reconsidered before any screens are built.

On a throwaway branch, a simulated co-writer then sends edits through Loro while someone types,
including splits, deletes and type changes. This does not block the first version, but its result is
settled before step 3 fixes the file formats.

**Before step 6,** two or three writers look at clickable pictures of the main screens, if the owner can
find them.

## 19. Left to the builder

- Exact JSON layout of `data/`, database tables, and thread structure, within the rules above.
- How the page widget catches edits, as long as the pass mark in step 1 is met.
- The comic layout engine, chosen by the test in section 8.
- Pause lengths for autosave and step grouping, within the promises in section 5.
- Which reference scripts are used in tests, if their licences allow it.

## 20. Still open for the owner

| Question | What is assumed | Needed before |
|---|---|---|
| Will you spend two weeks trying it with throwaway text once the core checks pass? | Asked again at step 7 | Step 8 |
| Do you control `flintwave.org`? | Yes, as Vocalist uses it | Step 3 |
| Leave out the page-break mode that was tuned by decompiling Final Draft? Without it, page numbers in some scripts will differ from Final Draft's | Yes, leave it out | Step 5 |
| Comics: also webcomics or right-to-left? | Print, left to right | Step 9 |
| Alphabets beyond Latin? | Not at first | Step 5 |
| Apple's $99 a year, and access to a real Mac? | Not yet | Giving it to Mac users |
| Can you find two or three writers to look at pictures of it? | Optional | Step 6 |
