# Research: unlimited undo

Gathered 2026-12-23, then checked by a second reviewer who tried to disprove it. Where a claim was corrected, the reviewer's note replaces it. Paths under `/tmp` were temporary.

## Answer

Yes. Undo can be unlimited and survive closing the app, and it needs no encryption. Encryption only hides text from other people. What makes endless undo possible is a small diary of changes that is never thrown away.

I measured it. One million changes to a 120-page script took 0.9 MB for the diary, or about 7 MB with a full copy of the script saved every 10,000 changes. Jumping to any moment took about half a millisecond at worst on a fast desktop. A real three-month typing record behaved the same way.

So leave out the "number of undos" slider. It solves a memory problem that text does not have.

The real problem is people. A writer makes about 1,000 undo steps in a day of writing, so nobody can press undo back to last month. Give them two tools: Command-Z (Ctrl+Z on Linux) for recent work, and a History window with days, a slider and named versions for everything older.

Pause undo at the start of today's session, because users of another editor were angry when it silently undid older work. Undoing and then typing must never destroy anything.

Do not use git for undo. It suits finished versions better than keystrokes.

Deleted text stays on disk, so History needs an honest Erase command and must stay out of shared copies.

## Proposal

UNDO AND HISTORY: PROPOSED DESIGN

1. What the writer sees
- Edit menu: Undo and Redo, always naming the action and the place, for example "Undo Typing in Scene 12" or "Undo Move Scene". Command-Z and Shift-Command-Z on Mac; Ctrl+Z and Ctrl+Shift+Z on Linux.
- File menu: "Name This Version..." and "Show History".
- Nothing else in the main window. No slider for the number of undos, no undo tree, no save prompts.

2. How keystrokes become steps
A typing step ends when any of these happens:
- a pause of 2 seconds or more
- the cursor moves by mouse, arrow keys or search
- a sentence ends and a space follows, or Enter is pressed
- 200 changes have gone by
Backspacing over something typed in the same step stays in that step, so fixing a typo is not a separate undo. Paste, cut, deleting a selection, moving a scene, changing a line type, find-and-replace-all and each node graph action are one step each. Automatic changes, such as turning a line into a scene heading, belong to the keystroke that caused them. One input-method word or one dictated phrase is one step. Autosave never creates a step. The 2-second and 200-change values are starting points to tune with writers.

3. One list per project
- Script, outline, plan, notes and node graph share one list, in the order things happened.
- Every undo shows its result: open the right view, scroll there, mark the change briefly (no animation when reduced motion is on) and announce it to screen readers.
- Not in the list: scrolling, selecting, zooming, folding, window layout and settings.
- Search boxes and rename fields keep their own small undo until confirmed.

4. Starting a new session
- Undo history, including redo, is there after closing and reopening.
- At the start of the current session the first Command-Z changes nothing and shows one quiet line: "That is everything from this session. Undo again to go back into Tuesday's changes." with a Show History button. The next press continues.
- If the project was closed less than 30 minutes earlier, or the app crashed, there is no pause. The 30 minutes is a judgement to test.

5. Undoing and then typing
- Redo goes grey, as people expect.
- Nothing is discarded. If three or more steps were undone, History gets an automatic entry such as "Set aside, Tuesday 3:14 PM, 212 words". It can be read, copied from or brought back.
- The log is a straight line in time. Undo itself is recorded as a change, so every state that ever existed can be reached by time.

6. The History window
- Left: a plain list grouped by day, then by writing session, such as "Tuesday, 2:10 to 3:40 PM, Scenes 12 to 14, 612 words added". Named versions, set-aside work, imports and outside changes appear in the same list with a text label.
- Right: the script as it was, read-only, in normal script layout. A "Show changes" switch is off by default.
- Bottom: a slider for the selected day or for the whole project, with step buttons and full keyboard control. The list does everything the slider does.
- Top: a search box that also finds deleted text.
- Three actions: "Bring Back This Version", "Bring Back Selected Text" and "Open as a Copy". Bringing something back is an ordinary change, so one undo reverses it.
- In the editor, "Earlier Versions of This Line" shows past wordings of one paragraph, using its permanent ID. This can come after the first pass.

7. Storage
- A history folder inside the project, with one append-only file per session and device. This is the backbone's recovery log, kept instead of thrown away. There is no second system.
- Compact change records. Session ID, format version and origin are written once per file or run. Paragraph IDs and positions are stored as differences. Deleted text is stored, so any step can be reversed and checked.
- One time per step, in whole seconds. No timing of individual keys.
- While open: small checksummed records, flushed at the end of each step and at least once a second. Flush speed on real disks still has to be measured.
- When closed: compress with zstd level 9 in the background and never change the file again, which also suits cloud folders.
- A full copy of the project every 10,000 changes, counted across sessions, and before any restore, import, generated script or large outside change. A named version is a bookmark in the log and needs no copy.
- Expected size: about 1 MB for 150,000 changes and 7 MB for 1,000,000, before pictures.
- Pictures are stored once and kept while any point in history uses them. Settings shows their size separately.
- The script file never depends on history. If the folder is missing or damaged, the script opens and only the affected stretch of history is lost.
- Publish the file format, so the history can be read without the app.

8. When another program changed the script
- On opening, or when the file changes while open, compare it with the last known version.
- Record the difference as one step named "Changed outside Ecrit". Earlier history stays usable and one undo reverses it.
- If almost nothing matches, treat it as a whole-script replacement: make a full copy first, then one undoable step.

9. Privacy and erasing
- Project settings shows one line: "History: 2.1 MB, since 4 March" with an "Erase History..." button.
- Choices: everything before today, everything before a chosen date, or a stretch selected in History. A checkbox decides whether named versions are kept.
- The message says: "This cannot be undone. Your script stays as it is. Backups, cloud copies and files you already sent may still contain older text."
- How it works: write a fresh full copy at the cut point, check it, then delete the older files. Do not claim a secure wipe of the drive.
- Send, share and export never include history. "Duplicate Project" for the writer's own use keeps it.
- History and recovery files are left out of anything sent to git.

10. Relation to git and the draft map
- Undo and History run on this log. Git never sees keystrokes.
- Named versions are the bridge. They are what the draft map shows, what two drafts are compared from, and what a git remote would receive if one is connected.

11. First pass
- Include: the log, step grouping, undo across the whole project, undo after reopening, set-aside entries, outside changes as one step, a simple History list with preview and bring back, named versions, and Erase History.
- Later: search of deleted text, line history, and the slider if time is short. The storage above supports all of them without a format change.

12. Tests
- Undo every change in a 1,000,000-change project and get the exact starting text; redo everything and get the exact final text.
- Any jump, including drawing the visible page, finishes within 16 ms on an ordinary laptop.
- Force-quit during typing: reopening loses at most the last second, and undo still works.
- Type, close, edit the file elsewhere, reopen: one undo removes the outside edit and the next undoes the writer's own last step.
- Undo five steps, type a word, then bring back the set-aside text from History.
- After erasing, a phrase that existed only in the erased period cannot be rebuilt from any file in the project.
- A shared copy contains no history files.
- Damage one history file: the script opens, and only that stretch is reported missing.

NOT TESTED
Laptop and Mac speed, real-disk flush time, outline, plan, notes and node graph changes, pictures, and how writers react to the pause at the start of a session.

## Findings

### U1 (corrected): Unlimited, permanent undo is cheap for text. One million keystroke-level changes to a 120-page script fit in under 1 MB compressed, or about 7 MB with full copies of the script every 10,000 changes.

Scratch Rust test with zstd 0.14.6. 1,000,000 changes (blank page, full draft, then heavy revision; final script 144,256 bytes): log 2.39 MB raw, 0.92 MB at zstd level 9, 0.89 MB at level 19. With 100 full copies the total is 6.76 MB, or 2.77 MB if most copies are stored as differences from a nearby full one. 150,000 changes to a finished script: log 0.37 MB raw, 0.14 MB compressed, 1.07 MB with copies. Typing was simulated from a public sample screenplay and public-domain plays. Only script changes were tested, not outline, plan, notes or node graph.

Source: Own measurement, 2026-12-23: /tmp/claude-1000/s/298517898425/scratchpad/undo-track/bench/src/main.rs, results in out-1m.txt and out-150k.txt in the same undo-track folder

For the design: Keep every change for the life of the project. No step limit and no automatic pruning.

Reviewer: Reproduced exactly, but the test numbered paragraphs 1, 2, 3, which compresses far better than the random IDs the backbone allows. With random 128-bit IDs I got 1.01 MB of log and 10.1 MB with full copies every 10,000 changes, against 0.92 and 6.8 MB. Session-plus-counter IDs, also allowed, should stay near the lower figure (not tested). The conclusion stands for script text. Outline, plan, notes, node graph and pictures are still unmeasured.

### U2 (confirmed): Jumping to any past moment is effectively instant.

With a full copy every 10,000 changes, median / 99th percentile / worst: 0.30 / 0.45 / 0.54 ms at 1,000,000 changes and 0.36 / 0.72 / 0.83 ms at 150,000. Each of about 1,000 random jumps per setting was checked against a checksum recorded during writing, and all matched. Replaying all 1,000,000 changes took 11 ms, and undoing all of them restored the exact start in 12 ms. Ryzen 9 9950X desktop, files already in memory, other jobs running. No laptop was tested.

Source: Same benchmark, out-1m.txt and out-150k.txt

For the design: A history slider can show the script live while it is dragged. No loading state is needed.

### U3 (confirmed): Real human typing compresses as well as the simulated typing.

A public trace of one person writing a prose article (May to August 2021, 137,993 edits) became 141,819 changes: 0.55 MB raw, 0.17 MB compressed, 0.37 MB with full copies every 10,000. Worst jump 0.51 ms. The author made about 2.4 edits per character that survived. At that rate a finished 120-page script is roughly 350,000 changes, so 1,000,000 is about three scripts' worth of work. It is an article, not a screenplay.

Source: https://github.com/josephg/editing-traces (sequential_traces/seph-blog1); out-seph-blog1.txt in the undo-track folder

For the design: The size estimate is safe to plan on. A normal finished script should need a few megabytes of history at most.

### U4 (corrected): A full copy every 10,000 changes is a sound interval.

At 1,000,000 changes, total size and worst jump: every 1,000 = 59.8 MB, 0.34 ms; 5,000 = 12.7 MB, 0.34 ms; 10,000 = 6.8 MB, 0.54 ms; 20,000 = 3.8 MB, 1.16 ms; 50,000 = 2.0 MB, 1.47 ms; 100,000 = 1.3 MB, 3.03 ms. Making the copy and compressing the stretch took at most 2.7 ms at 10,000.

Source: Same benchmark, out-1m.txt

For the design: Use 10,000 changes, counted across sessions, plus one copy before any whole-script replacement. Do not make a copy at every app close: 1,000 closes would add about 58 MB. Damage to one stretch then costs at most 10,000 changes of history and never the script.

Reviewer: The interval is reasonable and the original table reproduces for the rows I compared. With random 128-bit IDs the totals rise to 92.7 MB at 1,000 changes, 10.1 MB at 10,000 and 1.7 MB at 100,000. The choice of 10,000 still holds.

### U5 (corrected): The log should record shared details once per file, not on every keystroke.

One descriptive line per keystroke, with session, sequence, base version, origin, time and paragraph ID, took 183 bytes per change: 182.9 MB raw and 11.2 MB compressed for 1,000,000 changes. The compact form took 2.4 bytes raw. Each keystroke written as its own checksummed record averaged 17 bytes and 0.4 microseconds to append, on a memory disk with no flush to a real drive.

Source: Same benchmark, out-1m.txt

For the design: The backbone rule that every command carries session, sequence, base version, origin and format version still holds, but those fields are written in a file header or run header and derived for each record. Real-disk flush time still needs testing in the app.

Reviewer: The figures reproduce (183 bytes against 2.4, and 16.9 framed). But the backbone rule does not 'still hold' as written: its test says every record in a saved log has all of those fields. Amend that rule openly to 'recoverable for every record'.

### U6 (confirmed): Do not store the exact time of each keystroke.

Simulated millisecond timing added 1.27 MB compressed to a 0.89 MB log at 1,000,000 changes. Researchers train models to tell people apart from free-text typing rhythm.

Source: Own benchmark; https://arxiv.org/abs/2107.07409 (2021)

For the design: Store one time per undo step, in whole seconds. History can still say 'Tuesday 3:14 PM' without keeping a typing fingerprint.

### U7 (confirmed): Encryption is not what makes undo unlimited.

Vim's persistent undo is an ordinary file, encrypted only when the document itself is. The Emacs session tool offers ordinary compression and by default skips encrypted files.

Source: https://vimhelp.org/undo.txt.html; https://codeberg.org/ideasman42/emacs-undo-fu-session

For the design: Use a compact log with zstd. Leave disk encryption to the operating system. Encrypting history beside a plain Fountain script would protect only the deleted text.

### U8 (confirmed): Undo limits elsewhere mostly exist because history is kept in memory or because images are large.

Vim defaults to 1,000 changes on Unix and Windows and explains that undo is kept in memory. Affinity has an undo-limit slider and warns that saved history can greatly enlarge files. Procreate allows 250 steps per session and forgets them on exit. Procreate Dreams keeps undo in the file, 250 by default and adjustable from 10 to infinite. Photoshop community posts give a maximum of 1,000 states, cleared on close; Adobe's own page was blocked, so that is unconfirmed.

Source: https://vimhelp.org/options.txt.html; https://www.affinity.studio/help/design-aids-undo/; https://help.procreate.com/articles/tvicQm-undo-and-redo; https://help.procreate.com/articles/dxxgnk-managing-undo-history; https://community.adobe.com/t5/photoshop-ecosystem-discussions/history-states/td-p/14437331

For the design: Drop the slider for text. Only pictures placed in comics plans could make history large, so report their size separately.

### U9 (confirmed): Writing apps have offered endless or full history before, so the idea is proven but not unique.

PCWorld praised the Write! app in 2015 for undo that ran from the blank page to the last word across saves and closes, stored in its file format. WriterDuet's paid Timeline stores the full edit history, with a draggable marker and single-edit arrows. Its paid line history shows all drafts of one line.

Source: https://www.pcworld.com/article/427073/write-review-the-text-processor-that-can-remember-and-redo-everything.html (18 Aug 2015); https://writerduet.helpscoutdocs.com/article/256-timeline (4 Nov 2025); https://writerduet.helpscoutdocs.com/article/104-revert-line-to-previous-draft (19 July 2024)

For the design: Offer the same power locally and without an account. 'Earlier versions of this line' is a feature screenwriters already pay for, and the permanent paragraph IDs support it.

### U10 (confirmed): Undo that silently runs past the moment a file was opened makes some users angry.

Sublime Text 4 (from build 4075, according to a user) began keeping undo in its session file. One user wrote 'That's why i deleted sublime text.' Another called it 'unnatural to be able to Ctrl + Z past the state of the file before it was reopened' and feared removing work they meant to keep. Complaints continued in 2025. Apple says people generally expect to undo everything 'since taking a logical step like opening a document or saving their work'.

Source: https://forum.sublimetext.com/t/disable-saving-session-of-a-file-after-closing-sublime-text-4/58267 (2021 to 2025); https://developer.apple.com/design/human-interface-guidelines/undo-and-redo

For the design: Older work stays undoable, but undo pauses once with a plain message when it reaches the start of the current session.

### U11 (confirmed): Undoing and then typing should keep the undone work, without showing writers a tree.

Vim turns undone changes into a branch and can also move through all states by time. Affinity keeps a hidden branch that can be reinstated. Procreate Dreams saves a recovery point whenever someone undoes three or more steps and then acts. Visible undo trees such as Emacs vundo need commands for branch points. The earlier Ink & Switch research found railroad-track diagrams hard to understand.

Source: https://vimhelp.org/undo.txt.html; https://www.affinity.studio/help/design-aids-undo/; https://help.procreate.com/articles/LAifDP-save-and-restore-recovery-points; https://github.com/casouri/vundo; https://www.inkandswitch.com/upwelling/

For the design: Redo goes grey as Mac users expect. The log is a straight line in time that also records the undos, and History marks the abandoned stretch as 'Set aside'.

### U12 (confirmed): Nobody can travel back weeks by pressing undo.

Grouping the real prose trace with the proposed rule gave 18,117 steps from 137,993 edits, about 7.6 edits per step, over 18 days of writing. That is roughly 1,000 presses per writing day.

Source: Own analysis of https://github.com/josephg/editing-traces (seph-blog1)

For the design: Command-Z is for minutes and hours. A separate History window handles days and weeks.

### U13 (confirmed): Existing editors group typing mainly by short pauses, which makes steps too small for prose.

Defaults: Zed 300 ms, CodeMirror 500 ms, Loro 1,000 ms, Emacs up to 20 commands per group. On the real trace, a one-second pause rule that also splits at every typing/deleting switch gave 34,650 steps. A two-second rule that keeps small typo fixes in the step gave about half as many. The trace has one-second time resolution.

Source: https://raw.githubusercontent.com/zed-industries/zed/main/crates/text/src/text.rs; https://codemirror.net/docs/ref/; https://loro.dev/docs/advanced/undo; https://www.gnu.org/software/emacs/manual/html_node/elisp/Undo.html

For the design: Use a rule based on pauses, sentences and cursor moves, given in the proposal. The two-second value should be tuned with real writers.

### U14 (corrected): One undo list across script, outline, plan and notes only works if the result is always visible.

Excel shares one undo list across open workbooks, and users complain that it changes things elsewhere. Scrivener does the opposite: a forum reply says each document, synopsis card and notes area has its own undo memory, lost when the project closes, and the cursor must be in the right area. VS Code asks before undoing a change that spans several files. Apple calls it crucial to highlight each undo's result, scroll to it and name the action in the menu.

Source: https://learn.microsoft.com/en-us/answers/questions/5135933/excel-undo-stack; https://forum.literatureandlatte.com/t/recovering-content-after-accidental-delete-not-in-trash/3593; https://raw.githubusercontent.com/microsoft/vscode/main/src/vs/platform/undoRedo/common/undoRedoService.ts; https://developer.apple.com/design/human-interface-guidelines/undo-and-redo

For the design: Keep the backbone's single list per project. Undo must open the right view, scroll to the change, mark it briefly and name it in the Edit menu. Never share a list between two open projects.

Reviewer: The content is accurate, but the Scrivener thread dates from March 2008 and the Excel post from December 2021, and neither date was given. Do not present the 2008 reply as how Scrivener works now. Apple's advice and the VS Code source are current and carry the point.

### U15 (confirmed): The editors checked abandon saved undo when another program changes the file. Écrit can do better.

Vim compares a hash of the file and ignores the undo file when it differs. VS Code restores a closed file's undo stack only when the checksum matches. The Emacs session tool restores only when length and checksum match.

Source: https://vimhelp.org/undo.txt.html; https://raw.githubusercontent.com/microsoft/vscode/main/src/vs/editor/common/services/modelService.ts; https://codeberg.org/ideasman42/emacs-undo-fu-session

For the design: The backbone already turns an outside edit into commands. Record it as one step called 'Changed outside Écrit', so earlier history stays usable and one undo reverses it. This was not tested here.

### U16 (confirmed): Hourly or per-save versions are too coarse, and lists of automatic saves become clutter.

macOS saves a version every hour, or more often when many changes are made, and on open and save. VS Code keeps 50 saved copies per file and merges those within 10 seconds. JetBrains keeps 5 working days. Google Docs may merge revisions and allows 40 named versions per document. A Scrivener forum reply says periodic snapshots 'just spam clutter that you have to wade through'.

Source: https://support.apple.com/guide/mac-help/view-and-restore-past-versions-of-documents-mh40710/mac; https://code.visualstudio.com/updates/v1_66; https://www.jetbrains.com/help/idea/local-history.html; https://support.google.com/docs/answer/190843; https://forum.literatureandlatte.com/t/version-history/124722 (3 Dec 2021)

For the design: Record everything, but list only days, writing sessions, named versions and important events. Never list autosaves.

### U17 (corrected): Git is a poor undo engine, although it can hold finished versions.

1,000 one-step commits of a 120-page script took 68.4 MB before git's clean-up and 2.6 MB after, at a median 3.9 ms per commit through the git command. The whole 1,000,000-change log, about 52,000 undo steps, needed 0.9 MB and about 0.4 microseconds per change. Git would normally clean up by itself from time to time, so the 68 MB is a peak.

Source: Own measurement, 2026-12-23: /tmp/claude-1000/s/298517898425/scratchpad/undo-track/gitcmp/run.py

For the design: Undo and History use the project's own log. If git is used, it receives versions the writer has chosen, never keystrokes.

Reviewer: Figures reproduce (68.4 MB, 2.63 MB, 3.5 ms), but the comparison is unfair. It starts the git program for each step and compares that with a memory write. Through a library a commit took 0.59 ms, and 20,000 commits packed to 10 MB. Git is wasteful for undo, but not for the speed reason given.

### U18 (confirmed): Permanent undo means deleted text stays on disk, and hidden history has embarrassed people before.

A 2004 accounting journal describes a public company embarrassed when tracked changes were uncovered in a financial press release. The Draftback browser extension replays a Google Doc's revision history for anyone who can edit it. Google Docs lets some owners delete history permanently, and named versions survive that deletion.

Source: https://www.journalofaccountancy.com/issues/2004/jul/keepyourworddocumentsprivate/; https://chromewebstore.google.com/detail/draftback/nnajoiemfpldioamchanognpjmocgkbg; https://support.google.com/docs/answer/190843

For the design: Shared, sent and exported copies never contain history. Provide a visible Erase History command that says what it cannot reach, such as backups, cloud copies and files already sent. Do not promise a secure wipe of the drive.

### U19 (confirmed): Qt can redraw an old version fast enough for a live slider on a fast desktop.

PySide6 6.12.1, offscreen: rebuilding and painting the whole 2,776-paragraph script took a median 9.6 ms and a worst 12.5 ms. Rebuilding only the 80 paragraphs in view took 1.3 and 1.6 ms. No real display, Mac or laptop was tested.

Source: Own measurement, 2026-12-23: /tmp/claude-1000/s/298517898425/scratchpad/undo-track/qt.py

For the design: While the slider moves, draw only the visible part. The screen, not the log, is the limit.

### U20 (confirmed): The whole past can be searched quickly for a lost line.

Replaying 1,000,000 changes and testing the edited paragraph after each step for a phrase took 13 ms.

Source: Same benchmark, out-1m.txt

For the design: Add a search box to History that also finds deleted text. For a writer, 'find the line I cut' is more useful than a slider.

## Questions for the owner

- Should a project's history travel with its folder? If it does (recommended), a second computer or a cloud folder gets the full undo history, but anyone given the raw folder could also read deleted text. If it stays on one computer, it is more private, but a second computer starts with no history. The app's own Share and Send would leave history out either way.
- When undo reaches the start of the current writing session, should it pause with a short message and continue on the next press (recommended), or run straight on into older work with no pause?

## Reviewer's case against (git, undo)

THE CASE THAT GIT SHOULD BE EVERYTHING

The git track defeats a weak version of the idea: a repository inside the synced folder, one commit per letter, default settings and git's own text merge. A serious version avoids all four.

1. Location. Git can keep its store outside the project folder. I tested this, and only the script was left in the folder. The iCloud findings (G1 to G3) then apply equally to the track's own design (b), so they do not favour it. Its first condition for git winning, that projects are never kept in iCloud, is therefore wrong.
2. Undo. Save one commit per undo step, with the cursor position and action name in the commit message. The real typing trace gives about 1,000 steps a day. A commit took about 0.6 ms on a memory disk, and 20,000 commits packed to 10 MB.
3. Durability. One setting makes git2 flush each save.
4. Merging. Git accepts custom merge rules. I tested one, and the app's paragraph merge could run there. So 'git cannot follow a moved scene' is not a fatal condition.
5. Longevity. One documented format that ordinary tools can read outlives a home-made log format. It also fits the owner's rule to use existing tools before writing code, while the undo track proposes a new file format, compression scheme and snapshot system.
6. Precedent. OpenDraft already ships built-in git for screenwriters.

WHY I STILL WOULD NOT CHOOSE IT

Any editor needs a live document in memory. Work inside the current undo step still needs a crash log. Loose commits run to roughly 90 MB a day before packing at that rate. Erasing one passage means rewriting history. After all that, the writer sees nothing extra. The owner's idea was reasonable, though, and 'bad idea' should be softened to 'more machinery for the same result'.

THE STRONGER CASE, AGAINST THE GIT TRACK'S DESIGN (b)

Git may not be needed at all in the first releases. The undo log already keeps every state for the life of the project and can reopen any of them in under a millisecond. A named version is a bookmark in that log. The git store would keep a second, coarser copy of the same past, with its own flushing, packing, locks, repair and erasing. The two tracks together propose two histories, and the undo track itself says 'There is no second system.'

Drafts could be ordinary Fountain files in a Drafts folder inside the project. They would sync, open in any editor and survive the app. They also match what writers already do: the project's own notes say 9 of 13 playwrights in one study kept 'draft n+1' files. Git would then appear only when the writer connects a remote, as a way of sending.

THE CASE AGAINST THE UNDO VERDICT

Keeping every deletion for ever inside a folder people zip, email and share is a privacy risk that the app's own Share command cannot control. Writers in the earlier research wanted private drafting. Several parts also go beyond 'as minimal as possible': set-aside entries, range erasing, a slider, deleted-text search and line history. A capped history with a few named versions would be easier to explain. I still think unlimited undo is right, because the size evidence is strong and the owner asked for it. The default for what sits in the shared folder deserves a harder look.

WHAT I WOULD TELL THE OWNER

Use one permanent change log for undo, crash recovery and versions. Keep drafts as visible script files. Bring in hidden git only for remotes.

## Problems found in the proposals

- The two proposals contradict each other on where history lives. Git: outside the project folder, on one computer. Undo: inside the project folder, travelling with it. Both cannot be the default, and each asks the owner a separate question about it. Merge them into one decision.
- Two stores hold the same past. The undo log keeps every state for ever and calls named versions bookmarks in the log. The git store saves whole versions every five minutes. Choose one system of record for versions.
- Drafts can be stranded on one Mac. In the git design they live only in the hidden local store, so a draft started on a laptop never appears on the desktop Mac, and copying or backing up the project folder silently leaves it behind. This breaks the project's local-first test that copying the folder brings the complete script and history, and the rule that the script on disk is plain Fountain in the project folder.
- Neither proposal says what script.fountain contains while the writer is working in a draft. If it holds the draft, a second Mac or another program sees the draft as the main script. If it holds the main script, the work in progress is not on disk as a readable file.
- Undo across drafts is undefined. The undo design has one list and one straight line in time per project. It does not say whether switching drafts is an undo step, whether each draft has its own history, or what Command-Z does just after a switch.
- Erase History would not erase. It rewrites only the log files in the project folder, while the git store elsewhere still holds the deleted text. The undo track's own test checks only files in the project, so it would pass. Removing one passage from git also means rewriting every later version.
- Menus and words clash: 'Save a Version...' and 'Browse Versions...' in one proposal, 'Name This Version...' and 'Show History' in the other. Writers need one pair of names.
- Command-S opens a naming step in the git proposal ('Save a Version...', name optional), while the undo proposal promises no save prompts. Many Mac writers press Command-S out of habit. It should save silently, with naming as a separate menu item.
- Automatic versions every five minutes, never thinned, would put thousands of entries in Browse Versions. The undo track's finding U16 says never to list autosaves.
- The combining prototype silently doubles text. When both sides split a paragraph at the same place, it keeps the second half twice and asks nothing. It also fails the proposal's own test 7: in 339 of 2,000 harder trials the result depended on which side went first. Add a rule for double splits and joins, state that the main script's order wins ties, and widen the tests before relying on it.
- Combining may be more than the owner asked for. He wants to compare and bring back the version the writer has chosen. 'Use This Draft' with the old version kept does that with no questions. 'Combine Both' could wait until people ask for it.
- Writers often realise late that they have started a different version. Neither proposal lets them turn the current session's changes into a draft afterwards. The project's own research (C11, Patchwork) found this useful.
- The tree of drafts has been dropped without comment. The existing version-history proposal draws drafts as nodes on the same canvas as the story outline. The git proposal offers a submenu list, and the undo proposal mentions a 'draft map' without describing it. Say whether the picture is deferred or abandoned.
- Hidden stores can be deleted by accident. Removing the app's data, resetting it, or using a cleaner tool on a Mac could take every version and draft with it. The proposal covers deleting a project but not deleting the app.
- The Linux path is wrong for the chosen package. The packaging research picks Flatpak first, and a Flatpak has its own data folder. Ask the system for the data location instead of fixing ~/.local/share. The AppImage and the Flatpak could otherwise each have a separate history on one machine.
- Opening a lone script file is not covered. Double-clicking a Fountain file in the Flatpak grants only that file, so a history folder or project ID file beside it is invisible. A script opened from Downloads has no project folder on any system. Decide where its undo history goes.
- Copy, move and same project are hard to tell apart by an ID file alone. If the original is on an unplugged drive, a duplicate looks like a moved project and the two would share one history. If an ID is then changed inside a synced folder, the other Mac may lose its link to its versions.
- iCloud can remove older files from the Mac to save space. Apple says it keeps only recently opened files on the Mac when space is needed. A project opened offline could then have missing history files or a missing script. Neither proposal covers this, and it touches the rule that being offline never stops writing.
- The flush fix is incomplete on Macs. libgit2 uses plain fsync, which Apple's manual says may not survive a power cut. The recovery log must use the stronger Mac flush, and its cost needs measuring on a real Mac.
- The session pause may not work. The first Command-Z does nothing and the next one continues, so someone holding the key or tapping quickly goes straight through. Apple warns that people repeat undo when they think nothing happened. Require a fresh key press after a short gap, or show the boundary without swallowing a press.
- Raw folder sharing leaks deleted text. With history inside the project folder, zipping it or sharing it through iCloud or Dropbox hands over every deleted line. The app's own Share command leaves history out but cannot control Finder. If history stays in the folder, writers need a plain warning and an obvious 'copy without history'.
- The picture rules conflict. Git track: versions record only a name and fingerprint, so a deleted picture cannot return. Undo track: pictures stay while any point in history uses them. Undoing a picture deletion must work, so the undo rule should win.
- The token warning is understated. The git track says the access token is written briefly while pushing. The code also stores it permanently, only base64-encoded, in .ecrit/sync.json inside the project folder. The snapshot code runs 'git add -A' there, and I found no exclusion rule, so from reading the code the token could be committed and pushed. I did not run it. It breaks the backbone rule on credentials and should be fixed first.
- The first undo pass is too large for a 'simplest possible' product. A smaller one would be: the permanent log, undo across the project and after reopening, a list of days with preview and Bring Back, named versions, and Erase All History. Set-aside entries, range erasing, the slider and line history can follow.
- Accessibility is missing from the compare page. Two script columns side by side will not fit at 200% text size, and changes must be marked by words or symbols as well as colour. It needs a single-column reading order, keyboard movement between changes and screen-reader labels. The history slider needs the same care.
- The home-made formats need justifying under the owner's rule to use existing tools first. SQLite inside the project folder is ruled out by the Flatpak lock problem, which is a fair reason, but the undo proposal should say so and name the alternatives it rejected.
- The main speed promises are unproven for this audience. No test ran on a Mac, a laptop or a real disk, and none covered outline, plan, notes or the node graph. The 16 ms tests should be a gate before either design is called settled.
