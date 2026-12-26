# Roadmap

The one living list. Update it whenever work finishes, plans change or problems are found. The design is
`changes/first-working-version/design.md`.

**Is it safe to write in? No.** It stays that way until step 8 passes.

## First working version

| Step | Change | Ends with | State |
|---|---|---|---|
| 0 | `rebuild-foundation` | Core builds in CI, old app tagged, roadmap in place | Done 2026-12-24 |
| 1 | `typing-core` | A plain window that types, splits, moves and undoes, with Rust owning the text | Done 2026-12-24 |
| 2 | `fountain-file` | Any sample script opens and saves back unchanged | Done 2026-12-24 |
| 3 | `project-and-history` | Projects save safely; force-quit and reopen loses nothing | In progress. This is the backbone, in five parts: `history-store`, `project-backbone` and `combine-versions` (done 2026-12-26), `safe-saving` (writing the file is done, the open script comes next), `project-folder`. Steps 4 to 13 wait until every part in `BACKBONE.md` is connected |
| 4 | `linux-packages` | That window runs as a Flatpak and an AppImage | Not started |
| 5 | `screenplay-pages` | A script becomes a correct PDF from the command line | Not started |
| 6 | `app-frame` | Projects, new project, menus, settings and both themes | Not started |
| 7 | `writing-screen` | Real screenplay writing. First Try-out | Not started |
| 8 | `safe-to-use` | Every check green, then the two-week trial | Not started |
| 9 | `comic-script` | A comic script from typing to PDF | Not started |
| 10 | `drafts-and-versions` | Named versions, drafts, compare | Not started |
| 11 | `story-map` | Acts and scenes that open and close, scene colors, one undo | Not started |
| 12 | `plan-documents` | Plan pages | Not started |
| 13 | `proofread-deliver` | Notes list, page preview, title page | Not started |

## Found while testing, for later steps

From the desktop check of 2026-12-24 (`research/2026-12-24-desktop-check.md`) and from building step 2:

- **Very large scripts:** there is no limit on size any more (task 2.5 of `project-backbone`). The page is what is slow with
  them: with 10 MB, which is some 60 films, Qt takes 2 s to lay it out and 70 ms for a letter. In Python 100 MB of tiny
  paragraphs take more than 4 GB of memory.
- **Step 6:** follow the system's dark style and its large text setting. At 200% in half a screen, no box may cut off its text.
- **Step 7:** a screen reader says nothing after Move Up, Move Down, Undo, Redo, Enter and Tab. It has to say what was
  undone, where a paragraph went, and the type of a new line. Arrow keys in the closed line type box change the script at
  every step.
- **Step 7:** the line with the cursor has to stay in view when the window gets shorter or the text size changes. Text
  dragged in over the scroll bar and dropped beside the column does not arrive. One Escape while composing Korean also
  leaves the page. None of these loses words.
- **Steps 7 and 9:** the Orca screen reader still skips a change between types with similar names: Comic Page and Comic
  Panel, and the section depths. An announcement of its own would get through.
- **Step 8:** repeat the desktop check with emoji pickers, KDE, X11, a touchpad, high contrast and a real core failure.

From the last test of `project-backbone`, in which a project has two drafts:

- **Step 10, before there is a way to make a second draft:** Copy Kept Changes and Copy Everything take only the open draft
  and the plan, so another draft would be left out without a word. And the program opens the draft that was open last under the name
  of the script's file, and says nowhere which draft it is.
- **Step 11:** the scene list shows the color of a scene as the note that it is, `[[COLOR BLUE]]`.

From `reopen-at-once`:

- **Step 6:** the window comes only after the script has been opened. If the disk is slow and Écrit is still busy closing the same
  script, there is nothing to see for as long as ten seconds. The window has to come first and say what it waits for.

From the CI of `page-width-and-escape`:

- **Before a macOS version:** try on a real Mac that the keyboard is back where it was after Escape closes a list, such as the
  line type box. For the menus it was tried on 2026-12-26 with real menus, and the page has the keyboard again (D12 of
  `project-backbone`).

## After that

In rough order: Final Draft files and spell check, podcast and audio play formats, stage plays, git and cloud
sync, sharing, voice read-back through Vocalist, dictation through Hex, alternates, a map of drafts
(`ideas/visual-version-history.md`), production features, series, live collaboration, phone companion (see below), plugins,
game scripts with branching dialogue, more languages.

**Android and iOS** (the owner, 2026-12-25: wanted later, not to be planned yet). They get apps of their own, in Kotlin and in Swift, on the same Rust crates. So
whatever a phone would need too belongs in Rust: the project, undo, the history, files, combining versions, pages and PDF. Python has the windows and what holds
them together, and no rule about scripts. Apple's store needs more rights than the GPL gives, so the
terms for contributors have to cover that.
What goes through a store costs a few dollars there. The code stays open source, and the same app stays free to download from the project itself.

**Code from other people** waits for a legal review of the terms for contributors. What is planned is in `CONTRIBUTING.md`.

Before a Windows version: measure typing speed on a real PC, above all emoji. On GitHub's Windows machines every emoji in a
paragraph makes each key in the same paragraph 0.3 ms slower, and symbols such as ☂ 0.2 ms: with 60 of them a key takes 24 ms, against
16 ms for a whole frame. Other paragraphs are as fast as before. It is the same with a release core, letters with accents and Chinese
characters cost nothing extra, and on Linux emoji do not either. So it is Qt on Windows, and most of the time goes into the layout
of the paragraph, not into painting it (measured 2026-12-26).

## The 55 features of the September prototype

It listed all of them as done. This is what testing and code reading found on 2026-12-23. The code is not in
this repository, because it never worked well enough to build on. The owner keeps a copy.

| Feature | Old milestone | Tested state | Comes back in |
|---|---|---|---|
| rust-core | v0.1 | Works in part | Steps 1 to 3 |
| fountain-parser | v0.1 | Works in part | Steps 1 to 3 |
| design-system | v0.1 | Does what it says | Step 6 |
| dashboard | v0.1 | Works in part | Step 6 |
| manuscript-editor-basic | v0.1 | Works in part | Step 7 |
| project-file-management | v0.1 | Loses or damages work | Steps 1 to 3 |
| plan-phase | v0.2 | Loses or damages work | Step 12 |
| outline-graph | v0.2 | Loses or damages work | Step 11 |
| proofread-phase | v0.2 | Works in part | Step 13 |
| deliver-phase | v0.2 | Works in part | Step 13 |
| character-sheets | v0.2 | Shown but never saved or connected | Next, after step 13 |
| scene-navigator | v0.2 | Works in part | Step 7 |
| new-project-wizard | v0.3 | Works in part | Step 6 |
| import-screen | v0.3 | Loses or damages work | Step 6 |
| settings-modal | v0.3 | Does what it says | Step 6 |
| format-system | v0.3 | Works in part | Step 6 |
| find-replace | v0.4 | Does what it says | Step 7 |
| statistics-modal | v0.4 | Works in part | Next, after step 13 |
| keyboard-shortcuts | v0.4 | Works in part | Step 6 |
| compare-drafts | v0.4 | Works in part | Step 10 |
| reading-mode | v0.4 | Works in part | Next, after step 13 |
| sprint-timer | v0.4 | Does what it says | Next, after step 13 |
| theme-toggle | v0.4 | Does what it says | Step 6 |
| command-palette | v0.4 | Does what it says | Next, after step 13 |
| scratchpad | v0.4 | Works in part | Next, after step 13 |
| pdf-export | v0.5 | Wrong output | Step 5 |
| odt-export | v0.5 | Wrong output | Next, after step 13 |
| fountain-export | v0.5 | Does what it says | Step 7 |
| git-snapshots | v0.5 | Works in part | Steps 1 to 3 |
| remote-sync | v0.5 | Loses or damages work | Online pass |
| cloud-drive-export | v0.5 | Placeholder | Online pass |
| series-projects | v1.0 | Loses or damages work | Series pass |
| module-system | v1.0 | Works in part | Plugins pass |
| production-reports | v1.0 | Works in part | Production pass |
| share-for-review | v1.0 | Works in part | Online pass |
| contest-presets | v1.0 | Wrong output | Production pass |
| logline-builder | v1.0 | Does what it says | Next, after step 13 |
| structure-templates | v1.0 | Works in part | Next, after step 13 |
| revisions-wga | v1.0 | Shown but never saved or connected | Production pass |
| scene-numbers | v1.0 | Shown but never saved or connected | Production pass |
| i18n | v1.5 | Works in part | Languages pass |
| plugin-marketplace | v1.5 | Shown but never saved or connected | Plugins pass |
| android-companion | v1.5 | Shown but never saved or connected | Online pass |
| real-time-collaboration | v1.5 | Loses or damages work | Online pass |
| fdx-import | v1.5 | Works in part | Next, after step 13 |
| bookmarks | v2.0 | Shown but never saved or connected | Next, after step 13 |
| scene-tags | v2.0 | Shown but never saved or connected | Step 11 |
| autosave | v2.0 | Loses or damages work | Steps 1 to 3 |
| epub-export | v2.0 | Works in part | Next, after step 13 |
| orphan-finder | v2.0 | Works in part | Next, after step 13 |
| annotations | v2.0 | Shown but never saved or connected | Step 13 |
| analytics | v2.0 | Works in part | Next, after step 13 |
| spellcheck | v2.0 | Wrong output | Next, after step 13 |
| title-templates | v2.0 | Does what it says | Step 7 |
| character-cards | v2.0 | Works in part | Next, after step 13 |

Designed in September but never built: writing inside an outline card, alternates, read aloud, smart quotes,
locked pages, omitted scenes, a true print preview, a cover page editor, import from PDF, RTF, ODT, Celtx and
Highland, custom format files, panels that remember their width, an episode switcher, expiring review links,
and contest export without the writer's name.
