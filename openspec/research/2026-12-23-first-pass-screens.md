# Research: first pass screens

Gathered 2026-12-23, then checked by a second reviewer who tried to disprove it. Where a claim was corrected, the reviewer's note replaces it. Paths under `/tmp` were temporary.

## Summary

The September look can stay almost untouched. In Qt Widgets, the dark Manuscript screen needed only a filled stage tab, larger text and brighter control borders. All dark text already meets the 4.5:1 contrast rule. The light theme needs more repair: its muted text (2.15 to 2.42:1), rail text and accent text all fail. Darkening them within the same hue fixes it, and the terracotta stays on buttons.

455 of the 501 text sizes written into the desktop mockups are under 14px. The new scale runs 14 to 32px at 100% and doubles at 200%, with side panels turning into drawers as space shrinks.

Use the desktop's own title bar. In a private headless GNOME session, a frameless Qt window lost its frame and resize margins. The mockup's three dots are decoration, so they go.

Three gaps need new design:
- No editor screen shows a comic.
- Nothing shows the current line type.
- There are no messages for failed saves, recovery or outside edits.

Qt's stock graphics view hides its cards from screen readers. A custom canvas exposed them in an in-process test, and a plain scene list serves as the equivalent.

Not tested: Orca, a real KDE session, or live typing in this layout.

Mock images are in /tmp/claude-1000/s/298517898425/scratchpad/screens/:
- manuscript-dark.png
- manuscript-light.png
- manuscript-dark-200pc.png
- manuscript-light-small.png
- manuscript-comic-dark.png
- states.png

The title strip in them stands in for the desktop's own.

## Proposal

# Screens for the first pass

## 1. What stays and what changes

These stay: the five stages (Plan, Outline, Manuscript, Proofread, Deliver), the node-graph outline, the three-column Manuscript, the dark blue-grey theme with the purple accent, the cream theme with its terracotta accent, Liberation Serif for the interface and Courier Prime for scripts.

These change:
- The underline on the active tab becomes a filled tab.
- Text is larger.
- Control borders are easier to see.
- Light-theme greys are darker.
- Glows, gradients and side stripes go.

Two rules apply to every screen. Nothing appears until it works, so there are no greyed-out online buttons. Nothing important is said by colour alone.

## 2. Every screen, sorted

| Area | First pass | Soon after | Later |
|---|---|---|---|
| Frame | Header with stage tabs, status bar, message row, command finder, shortcuts list | Combined title bar as an option | Episode switcher |
| Projects (Dashboard) | Continue writing, New project, Open script, project cards | This week, Import screen (.fdx first) | Sync word on cards |
| New project | Screenplay, Comic script, title, author, paper, live sample | More formats as each is finished | Series |
| Import | Open a .fountain or .txt file through the system file picker | Paste text, .fdx, the drop area | PDF, .celtx, .highland, cloud, URL |
| Plan | Logline, Synopsis, One-page pitch, Treatment, New document | Logline builder, structure templates | Series bible |
| Outline | Canvas, scene list, inspector, automatic layout, add, move | Free placement, threads, drag-from-tray palette | Beat markers |
| Manuscript | Scene rail, page, line-type picker, scene notes, character list | Character sheet, scratchpad, alternates, focus mode, typewriter scrolling | Moodboard, relationships |
| Proofread | Page with notes, notes list | Spelling, name-spelled-two-ways check, highlighters | Revisions, scene-number locking, read aloud |
| Deliver | Page preview, cover page, PDF and Fountain export | Scene numbers, watermark, ODT, project zip | Reports, contest presets, share for review, cloud targets |
| Overlays | Find and replace | Statistics, reading mode, snapshots, compare drafts | Sprint timer, module gallery |
| Settings | General, Editor | Formats | Modules, Sync and backup |
| Android (four screens) | | | All |

**Build order inside the first pass**
1. Frame, Manuscript, General settings, Projects, New project.
2. Deliver.
3. Outline.
4. Plan, Proofread, Find.

## 3. First-pass screens

### Frame
- **Window title bar:** drawn by the desktop, titled "Saltwater — Écrit".
- **Header, 48px:** wordmark, project and author, the five stage tabs in the centre, "Find a command Ctrl+K", then the save word.
- **Save word:** "Saved" or "Not saved". "Saving" appears only if a save takes over a second. It replaces the glowing dot.
- **Message row:** sits under the header and appears only when something needs attention. It stays until dealt with.
- **Status bar, 40px:** page position, current scene, line-type picker, word count, buttons for Find, Shortcuts, Theme and Settings, and "Projects".

### Projects
- Greeting and date.
- **Continue writing card:** title, format, page and act, "Edited 2 hours ago", and the last two script lines in a tinted box.
- Beside it, **New project** and **Open script**.
- Below, project cards in three columns: format as plain text, title, position, last edited.
- With no projects, the screen shows only the two buttons and one line of text.
- Cards are single buttons. Arrow keys move between them and Enter opens.

### New project
One screen with three columns, as drawn.
- **Left:** formats that work today, so two at first.
- **Centre:** format cards. The chosen one has a tint, a full border and a tick.
- **Right:** live sample, title, author (filled from Settings), paper, **Create project** and **Cancel**.
- Comic script keeps the serif or sans choice.
- Dialect names are not shown.

### Manuscript
- **Left rail, 264px:** act headings, then scenes with number, heading and page. The current scene has a tint, a full border, bold text and an arrow mark. Enter jumps to the scene and puts the cursor in the page.
- **Centre:** a 60-character column on the plain background. Indents and page breaks come from the same page layout as the PDF, so character names sit at their fixed indent.
- **Line types:** Tab and Shift+Tab change the line type. The status bar shows it and also offers it as a menu.
- **Right panel, 300px:** Scene notes, then Characters with "Scene" and "All". Clicking a name goes to that character's next line until the character sheet exists.

**Comic wording**

| Place | Screenplay | Comic |
|---|---|---|
| Left rail | Scenes, with page | Pages, with panel count |
| Status bar | Page 34 of 112 | Page 14 of 22, panel 2 of 5 |
| Line types | Scene heading, Action, Character, Parenthetical, Dialogue, Transition | Page, Panel, Dialogue, Caption, SFX |
| Right panel | Scene 12 | Page 14, left-hand page |
| Character count | Lines | Balloons |
| Outline card | Scene | Page, marked left or right, and "splash" if one panel |

### Outline
- **Left:** the same scene list as Manuscript. It is the full equivalent of the canvas and can reorder scenes.
- **Centre:** the dotted canvas with act, scene, note and transition cards joined by wires. A bar at the top holds the across/down layout switch and **Add**. A bar at the bottom holds zoom and Fit.
- **Scene card, 232 x 112px:** number, heading and two lines of synopsis at 14px. Below 70% zoom, cards show only number and place, drawn at 14px on screen.
- **Moving:** dragging a card to a new place in the row reorders the script. "Move earlier" and "Move later" do the same without dragging.
- **Layout:** automatic in the first pass, because the order is the only thing stored.
- **Right inspector:** heading, synopsis, notes, the scene's script text, and **Open in Manuscript**.

### Plan
- **Left:** list of documents.
- **Centre:** plain prose at 18px in a 620px column.
- Word count goes in the status bar.

### Proofread
- **Centre:** the script, read-only.
- **Right:** every note, with page and scene. Selecting one jumps to it. **Add note** attaches one to the current line.
- Spelling joins the same list later as a second group.

### Deliver
- **Centre:** a switch between Cover page and Script pages. Pages are black on white in both themes because they are the real PDF pages.
- **Default view:** one page at readable size, with thumbnails beside it.
- **Right:** cover page on or off, paper, file name, **Export PDF** and **Export Fountain**. Afterwards a line reads "Saved to …" with **Show in folder**.
- **Cover page view:** the preview beside its fields (title, credit, author, draft, date, contact, notices).

### Settings
- **General:** theme (System, Light, Dark), text size, interface font, script font on screen, steady cursor, project folder, your name and contact block.
- **Editor:** suggest names and headings, smart quotes, show page breaks.

### Find, commands, shortcuts
- **Find (Ctrl+F):** a 420px panel at top right that leaves the page usable. It has find, replace, scope as a drop-down, match options and a match count.
- **Command finder (Ctrl+K):** a list of every command with its shortcut.
- **Shortcuts:** key names come from the system, so Linux shows Ctrl instead of ⌘.

### Messages the design lacked
The saving and recovery design owns the exact behaviour. These are the slots and draft wording.

| Event | Message | Actions |
|---|---|---|
| Save fails | "Not saved. The disk is full. You can keep writing while Écrit tries again." | Save a copy elsewhere, Details |
| Restart after a crash | "Recovered 214 words typed after the last save." | Show them, Close |
| File changed elsewhere | "This script was also changed outside Écrit. Both sets of changes are in." | Review, Undo |
| Unreadable characters | "Part of this file can't be read. It is open for reading only and has not been changed." | Open a copy, Close |

## 4. What broke the rules, and the smallest fix

| Where | Problem | Fix |
|---|---|---|
| Stage tabs (Editor line 44) | Underline | Filled tint with a full 1px border |
| Save dot (Editor 50) | Glow, colour only | The word "Saved" |
| Continue card (Dashboard 273) | Gradient | Flat panel colour |
| Script excerpt (Dashboard 282) | Left accent stripe | Tinted box, no stripe |
| Rules in Deliver and New Project, table rows | Fading gradient lines | Plain 1px line |
| Outline title (Editor 374) | Text shadow | Remove |
| Reading mode button (Editor 909) | Blurred glass | Solid button |
| Moodboard placeholders (Editor 955-957) | Gradients | Flat tint |
| Scene card thread mark (Editor 347) | Colour only | Small square plus the thread's name |
| Tags (44 in the editor, 12 on the dashboard) | Pill badges used as buttons and labels | Plain text for facts, drop-downs or 4px-corner buttons for choices |
| Logline shapes, CUT TO (Editor 188, 353) | Full pills | 6px corners |
| All light-theme controls | 999px corners, which clip text in tall fields | 10px controls, 12px cards, 16px dialogs |
| Statistics (soon after) | Four identical number tiles | Label and number rows |
| Off or future rows | Text faded to 50-75% | Full-strength muted text plus the word "off" or "next" |
| Status icons 22px | Under the 24px target | 30px or more |
| "Chrome fades while typing" | Motion, needs a mouse to undo | Leave out; optional focus mode later |
| Three window dots | Look like buttons but do nothing | Remove |
| ⏱ ⎇ ⇢ characters | Depend on whichever font is present | Lucide icons |

## 5. Colours

Ratios are the lowest across the window, side panels and header. Text needs 4.5:1; borders and focus rings need 3:1.

| Role | Dark | Lowest | Light | Was | Lowest |
|---|---|---|---|---|---|
| Window | #161826 | | #f5ead8 | | |
| Panel, header | #232532 | | #ebddc5 | | |
| Side rail | #1c1e2b | | #f0e4cf | | |
| Text | #e9e9ed | 12.55 | #201e1d | | 12.40 |
| Script (on window) | #e4e7f5 | 14.29 | #474238 | | 8.38 |
| Scene heading | #d2cefd | 10.12 | #8c491a | | 5.09 |
| Secondary text | #cfd3e5 | 10.20 | #645c50 | | 4.92 |
| List text | #b2b6ca | 7.55 | **#6b6152** | #82796a (3.21) | 4.54 |
| Muted text | #9397ab | 5.25 | **#6b6152** | #a19786 (2.15) | 4.54 |
| Accent (marks, fills) | #9184d9 | 4.71 | #c67139 | | 2.69, never text |
| Accent text, links | #9184d9 | 4.71 | **#9d4c08** | #c67139 (2.69) | 4.52 |
| Focus ring | #9184d9 | 4.43 | **#9d4c08** | #c67139 (2.69) | 4.52 |
| Control border | **#75798c** (was 1.56) | 3.52 | **#82796a** | 1.37 | 3.21 |
| Selected fill | #2b2741 | | #fff2eb | | |
| Selected text | #e7e5fe | 11.60 | #643312 | | 9.46 |
| Selected border | **#796cbf** (was #5d5294, 2.60 on canvas) | 3.21 | **#b2622d** | #ffc6a5 (1.27 on canvas) | 3.35 |
| Outline wires | **#75798c** (was #595d6c, 2.69) | 4.08 | **#82796a** | #dcd3c4 (1.25) | 3.61 |
| Error text | #f35558 | 4.5 | #c01f2f | | 4.5 |
| Dividers, card outlines | #383946, #3f424d | decorative | #d3c9ba | | decorative |

- **Primary button, dark:** accent outline, as designed.
- **Primary button, light:** #c67139 with #201e1d text, 4.60:1. The original cream text was 3.03:1.
- **Shadows:** none. A 1px outline does the job.
- **Corners:** 6 / 8 / 12px dark, 10 / 12 / 16px light. The spec said 12 / 16 / 20 for light, which looks like a pill on a 32px control.

## 6. Text sizes and reflow

| Name | 100% | 150% | 200% | Used for |
|---|---|---|---|---|
| Small | 14 | 21 | 28 | Counts, page numbers, status bar, section labels, card synopsis |
| List | 15 | 22 | 30 | Scene headings in rails |
| Body | 16 | 24 | 32 | Controls, fields, notes |
| Script | 16 | 24 | 32 | Courier Prime; 16px is 12pt at standard screen density |
| Prose | 18 | 27 | 36 | Plan documents, comic scripts |
| Section | 20 | 30 | 40 | Dialog and panel titles |
| Title | 24 | 36 | 48 | Screen titles |
| Greeting | 32 | 48 | 64 | Projects |

- One setting scales everything in steps of 100, 110, 125, 150, 175 and 200%. Ctrl+= and Ctrl+- change it; on the Outline canvas they zoom instead.
- On first run it starts from the desktop's own text scale when one is set.
- Line spacing is 1.5 for script and prose.
- Weight is regular, with bold only for script headings and the current scene.

**Interface fonts:** Liberation Serif (default), Liberation Sans, OpenDyslexic. **Script on screen:** Courier Prime or the interface font. Page counts and PDFs always use the format's own font, so a screen font never changes the page count.

**Layout depends on scaled width**, which is window width divided by text scale.

| Scaled width | Result |
|---|---|
| 1180 and up | Both side panels open |
| 860 to 1179 | Left rail open; right panel becomes a drawer opened from the header |
| Under 1000 | Project name leaves the header; the command finder shrinks to an icon |
| Under 860 | Both side panels are drawers |
| Under 620 | Stage tabs fold into one menu button |

- Drawers slide over the page without animation, take focus when opened, close with Esc and return focus.
- Project cards go from three columns to two to one. The New project sample moves below the cards. The Settings list becomes a drop-down.
- Dialogs never exceed 94% of the window and always scroll.
- Measured: at 200% the header fits a 1280px window. About 8 to 9 script lines show at 1280x720 and 12 at 1440x900.

## 7. Building it in Qt Widgets

| Piece | Build |
|---|---|
| Window | Normal QMainWindow with the system frame |
| Theme | Fusion style plus one style sheet generated from the token table and text scale |
| Stage tabs, Scene/All | QTabBar, which already reports itself as a tab list. The mock used buttons |
| Settings choices | Styled QRadioButton groups; QComboBox for longer lists |
| Rails | QSplitter, widths saved per project, each with a Hide button |
| Scene list | QListView with a painted delegate that recalculates row heights on resize |
| Page | One Qt text widget, own undo off, spacing and indents set per line from the page layout |
| Outline canvas | Our own QWidget drawn with QPainter, plus an accessible child per card. Avoid QGraphicsView |
| PDF preview | Images rendered from the exported PDF |
| Focus ring | One transparent overlay that follows keyboard focus: 2px accent ring, 2px gap |
| Icons | Lucide SVGs, tinted from the tokens |
| Dialogs | QDialog, which handles focus and Esc |

**Title bar.** GNOME expects apps to draw their own frame. Qt does this for a normal window, including shadow, resize edges and buttons. A frameless window loses all of that and we would have to rebuild it, including behaviour under tiling. The cost of the safe choice is one extra row of about 38px. The packaged app must include Qt's Adwaita decoration plugin, which the PySide6 6.12.1 download does.

## 8. Keyboard, screen readers and motion

**Keys**

| Key | Action |
|---|---|
| F6, Shift+F6 | Next or previous area: header, left rail, page, right panel, status bar |
| Alt+1 to Alt+5, Ctrl+PageUp/PageDown | Change stage |
| Tab, Shift+Tab in the page | Change line type. F6 is the way out, stated in the shortcuts list and the page's spoken description |
| Ctrl+S | Save now. The original used this for a snapshot |
| Ctrl+F, Ctrl+K, Ctrl+G | Find, commands, go to scene |
| Canvas: arrows | Move between cards in story order |
| Canvas: Alt+arrows | Move the card earlier or later |
| Canvas: Enter, Shift+F10 | Open the inspector, open the menu |

**Spoken names**
- Scene row: "Scene 12, INT. OBSERVATORY, NIGHT, page 34, current".
- Outline card: the same, plus its synopsis.
- Line-type picker: "Line type, Dialogue".
- Section labels are read in normal case even though they are shown in capitals.

**Announcements**
- Polite: line-type changes, scene moves ("Scene 12 is now after scene 14"), match counts, export finished.
- Immediate: save trouble.

**Motion**
- The first pass has no animations. The cursor blinks as the desktop says, or stays steady if chosen.
- Any later animation must check Qt's motion setting first, which needs PySide6 6.12 or newer.

## 9. Checks before calling a screen done

1. Automated: every text and border pair in the token table meets its ratio in both themes.
2. Automated: no font below 14px at 100%, apart from pictures of printed pages.
3. At 100%, 150% and 200%, in all three interface fonts, at 1280x720 and 1440x900: no clipped or overlapping text.
4. Every task on the screen works with the keyboard only, and with a mouse without dragging.
5. Each control has a spoken name. One full pass is made with Orca on GNOME.
6. In greyscale, the current tab, scene and choice are still obvious.
7. Side by side with the September screenshots, the owner agrees it is the same design.

## 10. Mock images

All are in /tmp/claude-1000/s/298517898425/scratchpad/screens/ and will be lost when that folder is cleared, so copy any worth keeping.
- manuscript-dark.png and manuscript-light.png
- manuscript-dark-200pc.png: 200% text, with side panels as drawers
- manuscript-light-small.png: a 924 x 578 window
- manuscript-comic-dark.png: the comic version
- states.png: tab, selected, focused and button states in both themes

The top strip in each image is a drawing of the desktop's title bar.

## Findings

### S1 (corrected): Dark theme text passes AA everywhere it was checked; its control borders do not.

Muted #9397ab is 6.08 on the window, 5.71 on rails and 5.25 on panels. Accent #9184d9 is 5.45 / 5.12 / 4.71. Field borders (16% text over the panel colour) are 1.56 to 1.58:1 against a 3:1 need.

Source: _ds/nocturne-*/styles.css in the design package; /tmp/claude-1000/s/298517898425/scratchpad/screens/src/contrast.py

For the design: Leave the dark palette alone. Use the existing neutral-600 step (#75798c, at least 3.52:1) for borders of fields, buttons and scroll handles.

Reviewer: The palette ratios are right (I recomputed them separately), and so are the 1.54 to 1.58 field borders. 'Passes everywhere it was checked' is wrong. The track's own contrast.py shows dark text failing where the mockup fades rows (Editor lines 503-504, 642-643, 648-652): accent text is 2.28 at 50%, 2.71 at 60% and 3.50 at 75%, and muted text is 2.43 at 50%. Accent text on the selected fill is 4.43 and the proposed error red there is 4.25, both under 4.5.

### S2 (confirmed): The light theme fails AA for most secondary text and for its accent.

neutral-500 #a19786 is 2.42 / 2.29 / 2.15 on window / rail / panel and is referenced 216 times in the editor file. neutral-600 #82796a is 3.21 to 3.61. Terracotta #c67139 as text is 2.69 to 3.03, as is cream text on a terracotta button (3.03).

Source: _ds/organic-*/styles.css and 'Ecrit Editor Light.dc.html'; screens/src/contrast.py

For the design: One darker muted colour (#6b6152) and one darker accent for text and focus (#9d4c08). Keep #c67139 as the button fill with dark text, which gives 4.60:1.

### S3 (confirmed): Nearly all of the original interface text is below the 14px floor.

501 text sizes are written into the four desktop mockups; 455 are below 14px and 58 are below 12px. Most common in the editor: 12px (118) and 12.5px (75). Script text is 15px. A few of the smallest are drawings of printed pages.

Source: screens/src/count.py run over Dashboard, New Project, Import and Editor .dc.html

For the design: Use the new type scale and widen the rails (216 to 264px left, 264 to 300px right) so scene headings still wrap in two or three lines.

### S4 (confirmed): The system title bar is the safer default on Linux.

In a private headless GNOME compositor with Qt 6.12.1, a normal window had frame margins of 11, 49, 11, 11 (Qt's Adwaita frame with shadow, title bar and buttons). A frameless window had 0, 0, 0, 0. Qt's source turns decoration off whenever the frameless flag is set. A 2024 KDE developer post says GNOME does not draw frames for apps.

Source: screens/src/wl.py run in 'mutter --headless'; qtbase 6.12 src/plugins/platforms/wayland/qwaylandwindow.cpp lines 1100-1135; https://planet.kde.org/kai-uwe-broulik-2024-02-06-qt-wayland-supercharged

For the design: Ship with the normal window frame and put the stage tabs in the app's own row beneath it. Remove the three decorative dots. A combined bar can be an option later.

### S5 (confirmed): Qt's newer 'expanded client area' flag does not merge the title bar with the app on Wayland.

A window with ExpandedClientAreaHint and NoTitleBarBackgroundHint reported the same frame margins as a normal window and zero safe-area margins.

Source: screens/src/wl.py; https://www.qt.io/blog/expanded-client-areas-and-safe-areas-in-qt-6.9

For the design: There is no easy middle route on Linux today. Do not plan on this flag.

### S6 (confirmed): On GNOME, the title bar colour follows the desktop's light or dark setting and ignores the app's theme.

The decoration code picks its colours from the org.freedesktop.appearance color-scheme setting. This machine reports 'prefer-dark'.

Source: https://raw.githubusercontent.com/qt/qtwayland/6.12/src/plugins/decorations/adwaita/qwaylandadwaitadecoration.cpp lines 332-333, 370-380, 427-428; portal Settings.ReadAll

For the design: Default the app theme to 'System' so the bar and the app match. Someone who picks the light theme on a dark desktop will see a dark bar.

### S7 (confirmed): Qt's stock graphics view gives screen readers nothing, while a custom widget with Python accessible children works.

A QGraphicsView holding five items exposed one empty child. A custom canvas using QAccessible.installFactory exposed a List with named ListItem children. This was read inside the process, without a running screen reader.

Source: screens/src/acc.py with PySide6 6.12.1

For the design: Draw the Outline in our own widget and expose each card. Put a plain scene list beside it as the full equivalent.

### S8 (confirmed): Dragging cannot be the only way to do anything, and keyboard support alone does not satisfy the rule.

WCAG 2.5.7 (AA) requires a single-pointer route without dragging. Its guidance says keyboard equivalence does not automatically meet it and gives up/down controls as a list example.

Source: https://www.w3.org/WAI/WCAG22/Understanding/dragging-movements.html

For the design: Give the Outline 'Move earlier', 'Move later' and 'Add after' buttons, zoom buttons and scroll bars. Give side panels a hide button and width commands.

### S9 (corrected): Reduced motion is available from Qt 6.12, and Qt leaves the response to the app.

QAccessibilityHints.motionPreference is documented as new in 6.12 and is present in PySide6 6.12.1. Qt's GNOME theme reads it from the desktop portal. Calling accessibility() twice on temporary objects raised 'Internal C++ object already deleted'.

Source: https://doc.qt.io/qt-6/qaccessibilityhints.html; qtbase 6.12 src/gui/platform/unix/qgnometheme.cpp and qdbuslistener.cpp; screens/src/wl.py

For the design: Require PySide6 6.12 or newer (pyproject.toml currently says 6.5), keep one reference to the hints object, and ship the first pass with no animations.

Reviewer: The facts hold: motionPreference is new in 6.12, the 6.11 header lacks it, and I reproduced the 'already deleted' error. The consequence, 'require PySide6 6.12 or newer', conflicts with the packaging research in the repo (openspec/research/2026-12-23-packaging.md), which pins 6.11.3 because Flathub's PySide base stops at branch 6.11. I confirmed those branches with git ls-remote. A first pass with no animation does not need this setting.

### S10 (confirmed): Spoken announcements are supported by both Qt and the installed screen reader.

Qt's Linux bridge sends an Announcement signal with a politeness level. Orca 51.2's event manager has a branch for 'object:announcement'. The two were not run together.

Source: qtbase 6.12 src/gui/accessible/linux/atspiadaptor.cpp lines 987-1005; /usr/lib/python3.15/site-packages/orca/event_manager.py:221

For the design: Announce line-type changes, scene moves, search counts and save trouble with QAccessibleAnnouncementEvent. Test with Orca before release.

### S11 (confirmed): No editor mockup shows a comic, although comic script is one of the two first formats.

The only comic layout is a small preview in New Project. The editor file contains no PANEL text.

Source: 'Ecrit New Project.dc.html'; grep of 'Ecrit Editor.dc.html'

For the design: The rail, status bar, Outline cards and character counts need comic wording. A mock is at /tmp/claude-1000/s/298517898425/scratchpad/screens/manuscript-comic-dark.png.

### S12 (confirmed): The mockups never show what type the current line is.

Tab cycles the line type, but the only hint is a help card. The status bar shows page, scene, word target, sprint, 'typewriter' and 'fountain/core'.

Source: 'Ecrit Editor.dc.html' status bar (typewriter line 997, fountain/core line 1007)

For the design: Replace 'fountain/core' with a line-type picker reading 'Dialogue', 'Action' and so on, usable by mouse and announced on change.

### S13 (confirmed): The written spec, the mockups and the owner's rules disagree in a few places.

The README says the Outline has no list view, wires are neutral-600 and formatting is never flagged as wrong. The mockup draws wires in neutral-700 (2.69:1 dark, 1.25:1 light) and shows a 'Format: Unclosed parenthetical' card. The README bans explanatory copy, yet the mockup has many help lines.

Source: README.md sections 4a-4e; 'Ecrit Editor.dc.html' line 528

For the design: Use neutral-600 wires (4.08 dark, 3.61 light), drop the format card and most help lines, and add the scene list for access.

### S14 (confirmed): Bold text on a selected tab clips in Qt.

In the first render 'Manuscript' lost its first and last letters, because the button had been sized for regular weight. Liberation Serif is installed only in regular and bold, so the spec's weight 500 has no matching font file.

Source: screens/src/mock.py, first render

For the design: Keep the selected tab at regular weight and mark it with a filled tint and a full border. Set headings to regular weight explicitly.

### S15 (corrected): A whole-window theme change is cheap when the styling is one generated sheet.

Median 8.0 ms and maximum 10.5 ms over 21 switches with 56 widgets, including a full repaint, drawn offscreen on this desktop. It did not include recolouring the script text.

Source: screens/src/mock.py timing block

For the design: Generate one style sheet from the token table. Script colours should be painted from the line type so a theme change does not rewrite the document.

Reviewer: The timing holds: my reruns gave a median of 6.4 ms and a worst case of 7.3 to 8.5 ms. The advice drawn from it does not. On a full script (2,776 paragraphs) in a Qt text widget, rewriting every paragraph's colours took about 25 ms and going from 100% to 200% text about 25 ms. Recolouring through Qt's syntax highlighter took about 1,135 ms, repeatably. Rewriting the view's formats is the cheap route, and it changes only the widget because the core owns the text.

### S16 (confirmed): OpenDyslexic can be bundled, but it should be offered without claims.

Its licence is OFL-1.1 and its repository is archived (last push August 2025). A 2026 meta-analysis of 15 studies found no consistent effect on speed or accuracy (g = -0.04). The repository has source for a mono version but no compiled mono file.

Source: https://github.com/antijingoist/opendyslexic; https://strathprints.strath.ac.uk/id/eprint/97732

For the design: List it as a font choice, off by default. For the script on screen, offer Courier Prime or 'same as the interface'.

### S17 (corrected): The stage tabs and header fit at 200% on a common laptop.

The compact header needs 618 to 670 scaled px. A 1280px window at 200% has 640 and needed 618. About 8.6 script lines remain visible at 1280x720, and about 12 at 1440x900.

Source: screens/src/check.py

For the design: Keep the tabs visible until the scaled width falls below 620, then fold them into one menu button.

Reviewer: The numbers reproduce, but only in Liberation Serif and only because the mock hides the 'Saved' word below a scaled width of 700. With 'Not saved' shown, the header needs 1,390px and overflows both 1280 and 1366 at 200%. In Liberation Sans it needs 1,283px even without the word. In OpenDyslexic it needs 1,688px at 200% on a 1280 window, and 1,456px at 100% on a 1440 window. The two other offered fonts therefore fail, and the 620 cut-off is too low.

## Questions for the owner

- Your September picture had one bar at the top holding the window buttons, the name and the stage tabs. The safe version on Linux has two rows: the desktop's normal title bar (about 38px, with working close and resize), then your bar with the stage tabs. Is that acceptable for the first version, with a single combined bar offered later as an option? I recommend yes. A combined bar means rebuilding window shadows, resizing and snapping ourselves. The images manuscript-dark.png and manuscript-light.png show the two-row version.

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
