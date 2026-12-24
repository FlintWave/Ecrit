# Research: draft tools

Gathered 2026-12-23, then checked by a second reviewer who tried to disprove it. Where a claim was corrected, the reviewer's note replaces it. Paths under `/tmp` were temporary.

## Answer

Yes to alternative drafts. No to git's words, git's merge or Git Flow in front of the writer.

Writers already know two words. A "version" is a saved moment you can look back at. A "draft" is a script you write in. Add one idea: a project can hold several drafts, and one of them is the main draft.

That needs five File menu items: Save, Name This Version, Browse All Versions, New Draft, Compare Drafts. There is one comparison page. It lists the scenes that differ, then shows the chosen scene side by side.

Picking a winner is not a merge. The writer marks that draft as the main one, and the old main draft stays. Taking scenes means selecting them and pressing Bring In. The other draft never changes, and one undo reverses it.

The best warning comes from Arc Studio, a screenwriting app that offers "Branch Copies". A paying writer called the wording "developer-speak" and said his co-writers were so intimidated they went back to Final Draft. He only wanted to start his next draft.

Revision colours stay in a separate Production menu and never appear in history or comparison.

These words passed a word-list and reading-level check. No writer has tried them yet.

## Proposal

**1. The model in the writer's terms**

- **Version**: a saved moment. You look at it or restore it. Made automatically.
- **Draft**: a script you write in, with its own outline and notes.
- **Main draft** (the only new idea): the draft the app opens, exports and sends.

Any draft can be copied into a new one. Drafts never update each other by themselves, which avoids the dependent-draft confusion Upwelling reported. Each draft remembers what it was copied from. A later "map of drafts" on the outline canvas can use that, with the list always available as an equivalent.

**2. Menu (same on Mac and Linux, with Ctrl in place of Command)**

```
File
  New Project…              Cmd N
  Open…                     Cmd O
  Open Recent               >
  ---------------------------------
  Save                      Cmd S      marks a version, no dialog
  Name This Version…
  Browse All Versions…
  ---------------------------------
  New Draft…                Shift Cmd S
  Compare Drafts…
  ---------------------------------
  Import…   Export >   Print…
```

Later, with online features: `File > Share > Send Changes… / Get Changes…`

The draft name in the title bar opens a short list. Nothing extra shows while a project has one draft.

```
 The Long Tide - Second Draft v
 +--------------------------------------+
 | [x] Second Draft          Main draft |
 |     Darker Ending         yesterday  |
 |     First Draft           12 Dec     |
 |--------------------------------------|
 |     New Draft…                       |
 |     Compare Drafts…                  |
 +--------------------------------------+
 On each draft: Rename…, Make Main Draft, Move to Trash…
```

When a draft that is not the main one is open, a bar above the page says: "You are in Darker Ending. The main draft is Second Draft." with the button "Go to Main Draft".

**3. New Draft**

```
 New Draft
 Name   [ Third Draft                 ]
 Starts as a copy of Second Draft, as it is now.
 Second Draft stays exactly as it is.
 [x] Make this the main draft
     The main draft is the one Écrit opens, exports and sends.
     You can change it at any time.
                              [Cancel]  [Create]
```

The name is prefilled with the next number.

**4. Browse All Versions**

```
 Versions of Second Draft             [ ] Only named versions
 +----------------------------+--------------------------------------+
 | TODAY                      |  Before Act 3 rewrite                |
 |  14:05  2 scenes changed   |  Today 11:20                         |
 |  11:20  Before Act 3       |                                      |
 |         rewrite            |  (the script as it was, read only,   |
 | YESTERDAY                  |   text can be selected and copied)   |
 |  22:10  1 scene cut        |                                      |
 | 12 DEC                     |                                      |
 |  Copied from First Draft   |                                      |
 +----------------------------+--------------------------------------+
  [Compare with Now]  [New Draft from This Version…]        [Restore]
```

- Versions form after a pause in writing, on close, on Save, and before every large action. Undo and the recovery log cover everything in between.
- Restore saves what you had first, then replaces the draft as one undo step.
- Footer text: "All your typing is kept automatically. Name a version to find it easily later." Check this against whatever storage limits the history track sets.

**5. The one comparison page**

It serves four jobs: two drafts, a version against now, a file someone emailed, and later a co-writer's changes. The right-hand choice offers Drafts, Earlier Version… and File… . File… lets two people work together before any online feature exists.

```
 Compare Drafts                                                    [Done]
 Second Draft (you are here)      with   [ Darker Ending v ]
 6 scenes differ. 184 scenes are the same.
+-------------------------------------+--------------------------------------+
| Select the scenes to bring into     | 41  INT. LIGHTHOUSE - NIGHT          |
| Second Draft.                       |                                      |
| Darker Ending will not change.      |  SECOND DRAFT     |  DARKER ENDING   |
|                                     |                   |                  |
| [ ] 12 INT. KITCHEN - DAY           |  MARCUS           |  MARCUS          |
|     Cut in Darker Ending            |  I kept it lit    |  I let it go out |
| [x] 30 EXT. PIER - DUSK             |    ____________   |    ____________  |
|     Moved: now after scene 36       |  for you.         |  for you.        |
| [x] 41 INT. LIGHTHOUSE - NIGHT      |                   |                  |
|     Changed in both. MARCUS +4 lines|  Both drafts changed this line.      |
| [ ] 42 INT. LAMP ROOM - NIGHT       |  (o) Keep Second Draft               |
|     New in Darker Ending            |  ( ) Use Darker Ending               |
|                                     |  ( ) Keep Both                       |
| OUTLINE                             |                                      |
| [ ] 2 cards only in Darker Ending   |  Words that differ are underlined.   |
+-------------------------------------+--------------------------------------+
 [Make Darker Ending the Main Draft]                    [Bring In 2 Scenes]
```

Rules:
- Every row states its change in words. Colour is never the only sign.
- Rows cover the other draft's changes. Scenes changed only in your draft sit under a closed line, "3 scenes changed only in Second Draft", because nothing needs deciding.
- Between your own drafts nothing is selected at first, so doing nothing keeps your script. For changes a co-writer sent, everything that does not clash is already selected.
- A scene can be opened to select single paragraphs. If only some are chosen, its box shows a partly selected state.
- The choice of three appears only where both sides changed the same paragraph. The app never blends two people's words inside one paragraph by itself.
- Comics list pages, then panels ("Page 7: 2 panels changed"). Stage and audio list scenes.
- Arrow keys move through the rows, Space selects, and a screen reader hears the whole row. On a narrow window the two texts stack.

**6. Which draft wins**

- **All of it**: Make Main Draft. This only changes a label. If the current main draft has newer changes, the app asks once: "Second Draft has 3 changed scenes that Darker Ending does not have. Compare them first?" with [Compare] and [Make Main Draft].
- **Some of it**: select scenes, then Bring In. The message reads "2 scenes brought in from Darker Ending. [Undo]".

**7. Notes, outline cards and plan documents**

| Item | What happens |
|---|---|
| A scene's card, synopsis, notes and comments | Travel with the scene |
| Your note on a line that was replaced | Moves to the top of that scene with the old words quoted, and the result message says so |
| Your note in a scene that is now cut | Goes to a "Notes without a scene" list, never deleted |
| Card position on the canvas | Your layout wins; a new card is placed beside the scene before it |
| Links between cards | Kept if both cards still exist; otherwise listed as removed |
| Cards with no scene yet | Shown under Outline in the same list |
| Treatment, character sheets, locations | Recommended: shared by all drafts, so there is nothing to combine |

**8. Two people changing one paragraph (later release)**

- "Sam sent changes to 3 scenes. 1 line needs your choice."
- On the page: "You and Sam both changed this line. Your words stay in the script until you choose." Choices: Keep Mine, Use Sam's, Keep Both. Keep Both places Sam's paragraph directly after yours.
- If one person cut what the other changed: "Sam cut this scene. You changed it." Choices: Keep Mine, Cut It.
- Unanswered choices wait in the list and block nothing. The next Send must carry the open choice so that Sam's words are not overwritten.

**9. Sending and getting (later release)**

- States in words: Up to date, 3 scenes to send, Changes from Sam, Offline. "You are offline. Everything is saved on this computer."
- The Send window says exactly what goes: "Sam will get Second Draft with its outline and notes. Your other drafts and earlier versions stay on this computer."
- So the local history must never be what is uploaded. If git is the carrier, send a separate, clean series that holds only what was sent.

**10. Ways back from a mistake**

1. Command-Z, with the action named in the Edit menu.
2. A version saved automatically before every Restore, Bring In, Import and Get, for example "Before bringing in scenes from Darker Ending".
3. The other draft, which bringing in never changes.
4. A deleted draft goes to the system Trash.

**11. Revision colours and locked pages**

| Drafts and versions | Production revisions |
|---|---|
| For the writer | For the crew |
| File menu | Production menu |
| Underlines, on the comparison page only | Asterisks and paper colours, on script pages only |
| Any draft | The main draft only |

- The asterisks are worked out by comparing the script with the last issued version, so the same comparison code serves both.
- Issuing pages saves a named version such as "Blue Revisions, issued 23 Dec 2026".
- Bringing scenes into a locked script counts as ordinary editing: "Pages are locked. Scenes you bring in will be marked as Blue changes." New scenes become 41A, cut scenes read OMITTED, and locked numbers do not move.
- While pages are locked, New Draft leaves "Make this the main draft" off.
- If another draft becomes main while pages are locked, the locks stay and every difference from the last issued version is marked.

**12. Words that must never appear in the interface**

commit, branch, merge, rebase, conflict, repository, remote, push, pull, fetch, clone, fork, stash, checkout, check in, head, hash or commit codes, origin, upstream, index, staging, cherry-pick, squash, detached, master, tracked, diff, patch, tag, reset, revert, tree, snapshot. "Revision" is allowed only in Production. Also remove the branch icon. Enforce this with an automated test over all interface text.

**13. What this asks of the storage design**

- Drafts should be plain, readable files in the project folder. As git branches, only one draft would be visible in Finder or Files; the rest would be hidden inside git's data.
- The core needs a comparison of three texts (yours, theirs, and the point where they were last the same) that works on paragraph IDs. If that point is unknown, every difference is offered as a choice.
- Bring In and Restore are single commands on the one undo stack.

**14. Order of work**

1. Automatic versions, naming, browsing, restoring, New Draft, Make Main Draft, and a read-only comparison page.
2. Bring In, including choices inside a scene and comparison with a file.
3. Production links.
4. Send and Get.

Before step 2, show the menu and page to three to five writers. Ask them to start their next draft, try a different ending, and get one old scene back, without help.

## Findings

### D1 (corrected): Branch wording has already failed with working screenwriters. An Arc Studio customer wrote that "alternates and branch copies" were unintuitive and felt like "developer-speak". He asked for "our regular vocabulary of drafts and revisions". He approached a new draft "with dread", and his co-writers "were so intimidated they insisted on going back to final draft". An Arc Studio respondent agreed it was "not very intuitive".

Read in full on the feedback board, post #903, dated 2025-11-06, 2 upvotes, status Seen. It is one customer's report, but it is from the exact audience and about the exact feature.

Source: https://arcstudio.nolt.io/903

For the design: Never show branch, merge, alternate or copy as nouns. Use draft and version only.

Reviewer: The post, date (2025-11-06), 2 upvotes, 'Seen' status and quotes are all real. Three points are overstated. (1) Nothing on the page says the writer pays, though the verdict calls him 'a paying writer'. (2) His dread and his co-writers' fear were about 'creating a new draft', not specifically the branch wording. The link to the words is an inference. (3) The track left out part of the Arc Studio reply: 'this is actually where we deliver tons of value (especially to writers who rewrite a lot)'. One customer is thin evidence for 'has already failed with working screenwriters'. Banning 'alternate' also goes too far: Final Draft 13 has its own 'Add Alt (Alternate Dialogue)' command (manual section 1.10.1). Source: https://arcstudio.nolt.io/903

### D2 (confirmed): What writers mean by "new draft" is usually the next draft, not a side experiment. Nine of 13 playwrights duplicated their latest file, titled it "draft n+1" and worked from there. The Arc Studio complaint was also about moving on to the next draft.

Thesis section 4.3.2, PDF page 52, read directly. PDF page 55 adds numbered names (V1, V2) and names that give a purpose or deadline. Playwrights, not screenwriters.

Source: https://escholarship.org/uc/item/0bk7t3tx (10 June 2026); https://arcstudio.nolt.io/903

For the design: One command, New Draft, serves both the next draft and an experiment. It copies what is on screen, leaves the old draft alone, and by default makes the new one the main draft.

### D3 (confirmed): Arc Studio has the closest existing feature set and shows the cost of too many nouns. It has a Main Draft, Snapshots, Autosaves, Revisions (a snapshot with a colour), Branch Copies and a Stash. It must explain that branch copies are not for new standalone drafts and that you cannot copy a copy. After a merge, the branch copy disappears.

Branch & Merge guide and Draft & Revision Management guide, read 2026-12-23. A search result carries the title "Alternate drafts are now called Branch Copies", while the live page at that address is now titled "How Do I Create a Private Version of My Draft?"

Source: https://help.arcstudiopro.com/guides/branch-and-merge/ ; https://help.arcstudiopro.com/guides/draft-and-revision-management

For the design: Two nouns, not six. A draft never vanishes because its scenes were used.

### D4 (confirmed): Arc Studio also has ideas worth copying: private by default, side-by-side view with the main draft on the left, accept or discard per change, deleted words can be hidden, and old drafts look different on screen so nobody types in the wrong one.

Same two guides. Old drafts turn from white to off-white "recycled paper".

Source: https://help.arcstudiopro.com/guides/branch-and-merge/ ; https://help.arcstudiopro.com/how-tos/history/how-can-i-tell-if-im-looking-at-an-old-draft

For the design: Show a plain bar with words, not only a tint, when an older version or a draft that is not the main one is open.

### D5 (corrected): "Version" is the shared word for saved history, and it lives in the File menu. macOS uses File > Revert To > Browse All Versions with a Restore button, and its guide says File > Save explicitly saves a version. Google Docs has Name this version, Restore this version and Only show named versions. Final Draft Cloud reportedly uses File > Versions and Restore Version.

Apple and Google pages read directly. The Final Draft Cloud page refused my request, so I saw it only through a search summary; treat it as unconfirmed.

Source: https://support.apple.com/guide/mac-help/mh40710/mac ; https://support.google.com/docs/answer/190843 ; https://kb.finaldraft.com/hc/en-us/articles/52981162685076

For the design: Use version, Browse All Versions, Name This Version and Restore. Drop the current "Snapshot" label.

Reviewer: The Apple and Google wording is confirmed. 'Version is the shared word' is not. The track had pages in its own cache that disagree and did not mention them. Scrivener calls saved history 'Snapshots', and so does Arc Studio. StudioBinder defines a script version as one 'counted after a script has been locked', with Version 2 being the 'Blue Draft' (https://www.studiobinder.com/blog/how-to-create-and-organize-script-versions/). 'Version' is still a good choice for Mac users because Apple uses it, but it overlaps with production colours. The Final Draft Cloud page returned 403 to me too. A search summary supports File > Versions and roughly hourly saves, but not the button name.

### D6 (confirmed): Apple's interface guidelines ask apps to save automatically, to prefer Duplicate over Save As, to name the action in the Undo item, to show the result of an undo, and to avoid needless undo limits. Shift-Command-S is the Mac shortcut for Save As or Duplicate.

Apple Human Interface Guidelines data files for the menu bar, file management, and undo and redo, plus Apple's keyboard shortcut page, fetched 2026-12-23.

Source: https://developer.apple.com/design/human-interface-guidelines/the-menu-bar ; https://developer.apple.com/design/human-interface-guidelines/undo-and-redo ; https://support.apple.com/en-us/102650

For the design: Command-S marks a version with no dialog. Shift-Command-S opens New Draft, which is this app's Duplicate. The undo item reads Undo Bring In Scenes.

### D7 (confirmed): Another screenwriting app has already put git underneath. OpenDraft (MIT licence, desktop and browser) says its history is "powered by Git under the hood". Its server code uses a git library, but its desktop database file defines version tables in SQLite and its manual says version history lives inside OpenDraft's database.

Repository cloned at commit 67210d1, 24 December 2026 India time; 125 stars per the GitHub API. Read git_service.py, db.ts, the manual and docs/cloud-sync-merge.md. I did not run the app.

Source: https://github.com/Proteus-Technologies-Private-Limited/OpenDraft ; https://proteus-technologies-private-limited.github.io/OpenDraft/user-manual/version-history.html

For the design: The idea is not new, so copy the good parts. Git can be a storage choice, but nothing in the screens should depend on it.

### D8 (confirmed): OpenDraft does not rely on git's text merge for scripts. It wrote its own three-way merge over whole paragraphs, matches notes and cards by ID, and asks Keep this device, Keep the cloud or Keep both where both sides changed the same place. It never writes into a script that is open in an editor.

docs/cloud-sync-merge.md and the dialog wording in the projects.json language file.

Source: https://github.com/Proteus-Technologies-Private-Limited/OpenDraft/blob/main/docs/cloud-sync-merge.md

For the design: Independent support for combining drafts in our own code by paragraph ID, with git at most storing the results.

### D9 (confirmed): Checking differences before showing them is where Figma's branches go wrong. Users complain that a clash is flagged with no sign of what or where, that they must choose blind, and that there is no way to simply replace the main file. Figma's help says specific changes cannot be selected; the whole branch goes in.

Two Figma forum threads and the merge help page, read directly. Forum posts, not a survey.

Source: https://forum.figma.com/suggest-a-feature-11/need-a-better-solution-for-resolving-branch-conflicts-42217 ; https://forum.figma.com/suggest-a-feature-11/let-branches-overwrite-main-without-merge-38627 ; https://help.figma.com/hc/en-us/articles/5691189138839

For the design: Always show both texts before asking. Let a writer pick a whole draft as the winner with no review. Let single scenes be chosen.

### D10 (corrected): Final Draft's ScriptCompare makes a third document that mixes both scripts, with one in red and the other in blue. The manual describes no scene summary and no way to pick changes.

Final Draft 13 Mac user guide, printed page 216.

Source: https://www.finaldraft.com/downloads/manuals/fd13-user-guide-mac-exported.pdf

For the design: A scene list plus side-by-side text is a real improvement for people coming from Final Draft. Do not mix two scripts into one page.

Reviewer: ScriptCompare is described correctly (printed page 216). The impression that Final Draft offers no way to pick changes is wrong for the app as a whole. The same manual (page 66) describes Track Changes with Accept Change, Reject Change, and Next and Previous. People coming from Final Draft may already know that way of working.

### D11 (confirmed): A scene-by-scene report is what script professionals already pay for. Scriptation, an app for reading and marking up scripts, sells a scene-by-scene list of insertions, deletions and changes in its top tier.

Help page updated 16 October 2026.

Source: https://help.scriptation.com/en/article/how-do-i-use-compare-scripts-c6e3pc/

For the design: Lead the comparison page with scenes. Later the same list could be printed or exported.

### D12 (corrected): Heavy change marking is hard to read. Upwelling's interviewees found struck-out text and many colours overwhelming, and the lab avoided strikethrough. The existing research note adds that a dyslexic fiction writer called such markup nearly impossible.

Upwelling text re-read for this track, plus item C9 in the research note.

Source: https://www.inkandswitch.com/upwelling/ (March 2023); openspec/research/2026-12-23-local-first-backbone.md

For the design: Use one mark only: words that differ are underlined on both sides. No strikethrough, no red and green, no inline mixed view in the first release.

Reviewer: The Upwelling quote and the dyslexic writer (item C9) are confirmed. The design rule does not follow from them. Upwelling kept changes marked inside the text, with a light background for additions and a small mark for deletions. Underlining is also a poor choice for scripts: Fountain reserves underscores for underlining, and the Big Fish sample itself has '_I_ do not like the story'. A writer could not tell a changed word from an underlined one.

### D13 (confirmed): Notes attached to changed lines need a visible landing place. Scriptation counts notes as imported, changed or deleted after a new draft, flags notes whose line changed, and keeps a list of notes whose line was cut.

Two help pages updated 10 and 15 October 2026.

Source: https://help.scriptation.com/en/article/yellow-sticky-notes-appear-after-a-transfer-changed-annotations-21n7ch/ ; https://help.scriptation.com/en/article/what-are-deleted-annotations-12eiwnm/

For the design: Never drop a note silently. Move it to the top of its scene with the words it pointed at, and say so in the result message.

### D14 (confirmed): Revision colours are for issued pages, not for drafting. Highland's makers say scripts in development do not have coloured pages; they generally start once a script is locked for scheduling and budgeting. Production people also say "Green Draft", so the word draft overlaps.

Highland colour guide, read directly. Final Draft's manual advises saving every revision set as its own file and says revision mode is not recommended for writing partners editing separately.

Source: https://blog.quoteunquoteapps.com/script-revision-colors-how-to-track-your-screenplay-changes/ ; https://www.finaldraft.com/downloads/manuals/fd13-user-guide-mac-exported.pdf (printed pages 288 to 291)

For the design: Reserve the word revision and all paper colour names for a Production menu. Issuing a colour saves a named version automatically.

### D15 (corrected): Git Flow is the wrong model here. Its author added a note in 2020 saying teams that ship continuously should use something simpler, and that it suits software that is explicitly versioned or supported in several versions at once.

Note of reflection dated 5 March 2020 at the top of the original article.

Source: https://nvie.com/posts/a-successful-git-branching-model/

For the design: No develop, release or feature structure, even internally. A list of drafts with one main draft is enough.

Reviewer: The note of 5 March 2020 is real, but it does not say Git Flow is wrong here. It steers teams doing continuous delivery to something simpler, and says Git Flow 'may still be as good of a fit' for software that is 'explicitly versioned'. A script with numbered drafts and issued colours is closer to that second group. Dropping Git Flow is still right, because one writer has no release process to manage. That is our own reasoning, and the article does not say it.

### D16 (corrected): A scene-level comparison is fast and can be said in writers' words when paragraphs keep their IDs. In a small test on a real 190-scene script, seven planted differences were all listed correctly in 0.5 ms: changed, changed on one side only, cut, moved, renamed heading, changed in both, and new. Git's file merge on the same three texts stopped with two conflict blocks, one wrapped around a whole cut scene.

My prototype on the public Big Fish sample from fountain.io: 1,860 paragraphs, Python, IDs carried over from the copy. It did not test IDs lost through outside edits, repeated runs or a slow laptop.

Source: /tmp/claude-1000/s/298517898425/scratchpad/drafts-track/proto/cmp.py ; https://fountain.io/_downloads/Big-Fish.fountain

For the design: The page can open with no spinner. The comparison belongs in the Rust core and works from paragraph IDs, not from git output.

Reviewer: I reran the prototype five times on a fresh download: same rows, 0.5 to 0.6 ms. The comparison with git is unfair. Git's two conflict blocks are the same two clashes the prototype flags as needing a choice. I checked git's merged output, and it got the other five planted changes right, including the moved scene, the new scene and the renamed heading. So this test shows better labels, not a better merge. The timing covers only the comparison step: no file loading, word-level marking or drawing on screen. Stronger evidence against git is in the backbone note, where a scene moved on both sides was duplicated.

### D17 (confirmed): An unanswered clash does not have to block anyone. Jujutsu, a version control tool, records conflicted states and lets people resolve them whenever they want.

Jujutsu documentation page on conflicts, read 2026-12-23.

Source: https://docs.jj-vcs.dev/latest/conflicts/

For the design: When two people change one line, the writer's own words stay in the script and the other text waits in a list. Writing never stops.

### D18 (confirmed): The proposed wording passes a mechanical check. In 41 interface strings, none used a word on my list of git terms. The longest sentence is 12 words and the reading level is about US grade 2. In general English, version (5.1) is far more common than snapshot (3.4), revision (3.8) or checkpoint (3.4), and combine (4.1) is more common than merge (3.8).

My script, using the wordfreq and textstat packages. The numbers are on a log scale where one point means ten times as common. Reading formulas are weak evidence on short labels, and branch (4.6) is as common as draft (4.6), so frequency alone does not prove a word is clear.

Source: /tmp/claude-1000/s/298517898425/scratchpad/drafts-track/lint.py ; https://digital.gov/guides/plain-language/principles/avoid-jargon

For the design: Keep the word list as an automated test on all interface text. Still show the words to three to five writers before building the second step.

### D19 (confirmed): The current app and the design handoff already break these rules. They use Snapshot, a git-branch icon, "Project repositories" and "Publish". The compare window can fall back to showing a commit code, counts lines as additions and deletions, and its side-by-side mode highlights nothing.

ecrit/ui/overlays/compare_drafts.py (set_snapshots, _show_diff), ecrit/ui/overlays/snapshots.py, and the handoff README lines 69, 78, 155 and 160. Read, not run.

Source: ecrit/ui/overlays/compare_drafts.py

For the design: Replace both windows rather than restyling them.

## Questions for the owner

- When a writer starts a new draft, should the treatment, character sheets and locations be shared by all drafts, or copied with each one? I recommend shared: a character note is then never missing from the draft you are in, and there is less to combine. The catch is that a treatment changed for one draft changes for all.
- Should New Draft make the new one the main draft by default? I recommend yes, because most writers mean "my next draft". If you see it mainly as a place for experiments, the default should be off.
- When a script is later sent to a co-writer, should the writer's notes go with it by default? I recommend yes for co-writers, with the send window saying so plainly, and never sending other drafts or earlier versions.

## Reviewer's case against (drafts)

**The case that git really should be everything**

The track's evidence is about words and screens. D1, D3 and D9 show that writers and designers dislike branch language and blind conflict windows. None of them shows that git fails underneath. An app can say 'draft' and 'version' on screen and still keep every draft in git.

The proposal also rebuilds much of git by hand:

| Proposal | Git |
|---|---|
| Version | commit |
| Draft | branch |
| Named version | tag |
| 'Copied from' | parent |
| The point where two drafts were last the same | merge base |
| Bringing in chosen scenes | cherry-pick |

Git already does this storage work. It is well tested, it checks its own data for damage, and the history stays readable if this app disappears.

The track's own test does not count against git. On the same three texts, git stopped only at the two real clashes and got the other five changes right, including the moved scene.

Keeping every draft as a visible file also brings back a known problem. The thesis describes one script growing into 'dozens of files' and a playwright asking 'where does it go?'. Arc Studio's guide sells its draft list as the cure for a folder full of 'Save as' copies. One visible script with the other drafts held out of sight is arguably cleaner for non-technical people.

The evidence against branches is also thin: one customer post with 2 upvotes. The company's reply in that thread says this feature is where it delivers 'tons of value' to writers who rewrite a lot, and its guide still offers Branch Copies today.

**Where that case fails**

- Git has no answer for typing-level undo.
- When both sides move the same scene, git reports a clean merge and leaves the scene in twice (tested in the backbone note).
- A draft held only as a git branch cannot be seen in Finder.
- OpenDraft advertises git, yet its desktop code keeps versions in SQLite.
- The one playwright in the thesis who used git was a software engineer. He called his efforts to convert playwright friends 'completely futile'.

The fair conclusion is that git remains a reasonable hidden store for versions, and this track has not ruled that out. It has only shown that git should not supply the words, the comparison or the merge.

**The opposite case: this is still too much**

Most of the 13 playwrights simply copied a file and carried on. Automatic versions, New Draft and a read-only comparison with copy and paste may cover nearly everything.

When a writer wants to try something different, it is often one scene or one line. Final Draft stores alternate speeches in place, and OpenDraft keeps several versions of a single scene. That may suit writers better than copying a whole script and later picking scenes back out of it. The track never considered it.

## Problems found in the proposals

- 'Bring In' can delete a scene. The list includes scenes that were cut in the other draft, under the heading 'Select the scenes to bring into Second Draft'. A writer who ticks '12 INT. KITCHEN - DAY' probably wants that scene, but ticking it removes it from their script. Cuts need their own wording, such as 'Cut this scene here too', or a separate group.
- The wrong script can be printed or sent. The main draft is 'the one Écrit opens, exports and sends', but a writer can be working in a different draft. If they press Print or Export while Darker Ending is on screen, the proposal implies they get Second Draft. Print and Export should use the draft on screen and name it in the window.
- Underlining cannot be the only mark for changed words. Underline is normal script formatting and is part of Fountain, so changed words and emphasised words would look the same. The proposal also does not say how a screen reader hears which words differ.
- The comparison page is too complex for the target writer. It has a three-way source chooser, tick boxes, partly ticked boxes, paragraph picking inside scenes, a three-way choice for clashes, a closed list of your own changes, an outline section and two large action buttons. The owner asked for 'as minimal as possible'. The first release could offer only the scene list, the side-by-side text and Make Main Draft.
- The mock-up contradicts itself. Scene 41 is ticked to be brought in while its clash choice is set to 'Keep Second Draft', so it is unclear what will happen. The header says 6 scenes differ but only 4 rows are shown.
- It breaks its own rule on revision colours. The verdict says they 'never appear in history or comparison'. Yet issuing pages saves a version named 'Blue Revisions, issued 23 Dec 2026', which would show in Browse All Versions, and bringing in scenes shows a message about 'Blue changes'.
- The banned-word test would reject ordinary words. 'Tag' is banned, but the app already has a Scene Tags feature in its README. 'Index' would block 'index cards', a common screenwriting term. 'Revert' is Apple's own File menu word. The list should ban git meanings in the version screens, not these words everywhere.
- Undo across drafts is not defined. The approved design has one undo stack for the project. If a writer edits Second Draft, switches to Darker Ending and presses Command-Z, the proposal does not say which draft changes. The owner cares about generous undo, so this must be settled first.
- Copied drafts repeat paragraph IDs. Comparing by ID needs a new draft to keep the old IDs, but the backbone has commands and comments point at a paragraph ID alone. With two drafts in one project, the same ID exists twice. Every command, comment and bookmark would also need to name its draft.
- Shared character sheets, treatment and locations have no history of their own. 'Versions of Second Draft' covers one draft. If shared documents are changed or restored, the proposal does not say where their older versions are or whether restoring a draft affects them.
- Comparing with an emailed file will often lack the common earlier copy. The app saves a version before Restore, Bring In, Import and Get, but not when a script is exported. Saving a version at every export would give it something to compare against when the file comes back.
- Changes made in Finder or the Linux file manager are not covered. Drafts are meant to be plain files, and writers already duplicate files by hand. The proposal does not say what happens when someone copies, renames or deletes a draft file outside the app.
- Alternates for one scene or one line are missing. Trying a different version of a single scene needs a whole new draft, then a comparison, then Bring In. Final Draft and OpenDraft both keep alternates in place.
- Comics have no evidence behind them. They are one of the first two formats, but the page-and-panel comparison was not researched or tested, and the backbone note says how comics fit the paragraph model is still open.
- The list of automatic versions could become very long. Versions form after a pause, on close, on Save and before large actions, but no pause length, grouping or thinning rule is given. For comparison, Arc Studio waits ten minutes and macOS saves about hourly.
- Command-S gives no stated feedback. With 'no dialog' and nothing else specified, an anxious writer may think nothing happened. A brief 'Saved' message in words would fix this.
- Making every new draft the main one is risky. In the thesis, P6 made a 10-minute cut for a submission and then returned to the longer script. With the proposed default, the short cut would become the draft the app opens and exports. The New Draft window should make this an equal choice, or ask what the draft is for.
- Testing with writers comes too late. The proposal shows the design to three to five writers before step 2, but step 1 already ships the words, the main-draft idea and the menu. Paper or click-through tests should come before step 1.
- The verdict undersells the size of the feature. It says 'add one idea' and five menu items, but the full proposal also introduces Bring In, Make Main Draft, Restore, named versions, a 'Notes without a scene' list, waiting choices, and later Send and Get. The owner should see that full list before approving.
