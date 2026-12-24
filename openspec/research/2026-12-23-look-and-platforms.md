# Research: look and platforms

Gathered 2026-12-23, then checked by a second reviewer who tried to disprove it. Where a claim was corrected, the reviewer's note replaces it. Paths under `/tmp` were temporary.

## Answer

A Qt Widgets app can feel right to Mac writers if the outside is native (window frame, top menu bar, file dialogs, full screen) and only the inside is ours.

Today's app has the reverse: a frameless window with its own title bar, and no menu bar. Fix that first.

Use one toolbar and one layout for all five stages: a list on the left, the work in the middle, details on the right. The bottom bar drops from 14 items to one. Everything else moves into the menus.

A project should look like one double-clickable document on the Mac and stay a plain folder underneath. It saves itself. A five-item Versions menu replaces every git word. Git is fine as a hidden store. It is a bad idea as something writers see, and thousands of small git files inside a cloud-synced project is a known way to lose work.

"Linux first" costs more than it sounds. You need $99 a year for signing and access to a real Apple silicon Mac. Without signing, Mac users must approve the app in System Settings before it opens. Build and test on Mac from the first pass; don't port later.

Skip the Mac App Store for now. The licence position is disputed, though one GPL screenwriting app is there.

## Proposal

THIRTEEN PRINCIPLES, EACH WITH AN EXAMPLE
1. The page comes first. Beat: no buttons on screen while writing.
2. The menu bar is the full list of what the app can do. Apple: every toolbar item is also a menu command.
3. One toolbar, three groups at most. Highland took its Share/Export button out of the toolbar.
4. Left is where I am, middle is the work, right is details. Keynote: slide list, slide, inspector.
5. One list, two levels. Acts contain scenes.
6. Saving is not a task. Apple: work is kept unless the person deletes it.
7. Undo has no limit and says what it will undo. "Undo Move Scene".
8. Old versions are one menu away. Mac: File > Revert To > Browse All Versions.
9. A planning view shows the script itself. Highland: "It's not a separate outline; it's your actual script."
10. Extras are off until asked for. Highland: right-click the status bar to add items.
11. Teach in place, once. Apple: short tips beside the thing, not a tour.
12. Few settings, good defaults. Apple: do not duplicate system settings.
13. Reopen where I stopped. Apple: restore window, position and scroll.

WHAT CHANGES FROM SEPTEMBER
Remove: drawn window dots, wordmark in the title bar, home button, command-key chip, glowing save dot, repository name and commit codes, format label (fountain/core), theme button, module gallery button, "side" button, greeting, streak and weekly numbers.
Merge: title bar and toolbar into one bar. History, Compare and Snapshot into the Versions menu. Scratchpad, Characters and Notes into one right-hand panel with three choices. The keyboard shortcuts window goes, because menus show shortcuts.
Hide until asked: word goal, sprint timer, typewriter mode, statistics, reports, find. Find opens as a bar at the top of the page, not a floating box.
Keep: colours, purple accent, serif type, Courier Prime page, five stages.
Stages become a filled segmented control. The current one is solid purple with bold text. No underline.
Text: 16 px interface, 14 px smallest. The September sizes of 11 to 13.5 px go. The top menu bar uses the system font because macOS draws it.

START
First launch: a small window with New Script, Open and Import, and recent projects below. Later launches open the last project at the last cursor position. New Script asks for Screenplay, Comic or More Formats, plus a title. The 19-format browser sits behind More Formats.

SHARED FRAME FOR EVERY STAGE
[list button]  Saltwater    [ Plan | Outline | Manuscript | Proofread | Deliver ]    [Find] [panel button]
The bottom edge shows only "Page 34 of 112". It can be hidden, and right-clicking adds the word goal or timer.

1. PLAN
+----------------+--------------------------------------+
| Logline        |  Synopsis                            |
| Synopsis  (*)  |  When the spring tide gives back...  |
| Pitch          |                                      |
| Treatment      |                                      |
| + New Document |                                      |
+----------------+--------------------------------------+
Panel closed. The logline builder and structure templates are in the Story menu.

2. OUTLINE
+----------------+-----------------------------+---------+
| ACT TWO        |  [9 Tidal Flats]--[10 Kit.] | Scene 12|
|  9 Tidal Flats |                      |      | Heading |
| 10 Kitchen     |               [11 Salvage]  | Summary |
| 12 Observ. (*) |                             | Thread  |
| + Add Scene    |   [ - 100% + ] [Fit]        |         |
+----------------+-----------------------------+---------+
The list and the graph are two views of one thing. Select in either and both highlight. Drag in either and both move. Everything on the graph can be done from the list by keyboard. Pinch zooms and two fingers pan. The panel opens when a card is selected. Double-click a card to go to that scene. The first time, one line above the graph says: "This is your script, seen from above. Drag a scene to move it. Undo puts it back."
Drop the node tray and the word "node". The button says Add Scene, with a small menu for act break, note and transition.

3. MANUSCRIPT
+----------------+--------------------------------------+
| ACT TWO        |     INT. OBSERVATORY - NIGHT         |
| 11 Salvage     |     The dome is cracked open...      |
| 12 Observ. (*) |              MARCUS                  |
| 13 Harbour Rd  |        You said the ledger...        |
+----------------+--------------------------------------+
Panel closed by default. When open: Notes, Characters or Clippings.

4. PROOFREAD
+----------------+---------------------------+-----------+
| scene list     |  same page, marks shown   | 14 to look|
|                |  MARCS (wavy line)        | at        |
|                |                           | MARCS ->  |
|                |                           | MARCUS?   |
|                |                           | [Fix all] |
+----------------+---------------------------+-----------+
Same page in the same place. Marks use shape as well as colour.

5. DELIVER
+----------------+---------------------------+-----------+
| page thumbnails|      page preview         | Title page|
|  33            |                           | Scene nos.|
|  34 (*)        |                           | For: name |
|  35            |                           | [Export   |
|                |                           |  PDF]     |
+----------------+---------------------------+-----------+
One main button. ODT, Fountain and other formats are in File > Export.

MENU BAR
App: About, Settings (Command-comma, its own window with panes), Quit.
File: New, Open, Open Recent, Import, Close, Save Version (Command-S), Duplicate, Rename, Move To, Export, Show Files in Finder, Page Setup, Print.
Edit: Undo and Redo with names, Cut, Copy, Paste, Move to Clippings, Find, Spelling.
Format: line types (Scene Heading, Action, Character, Dialogue and so on), Bold, Italic, Underline.
View: the five stages (Command-1 to 5), Show or Hide List, Show or Hide Panel, Text Size, Focus on Writing, Full Screen.
Story: Add Scene, Add Act Break, Logline Builder, Structure Templates, Characters, Statistics, Reports, Writing Timer.
Versions: Browse Versions, Try a Different Version, Compare Versions, Make This the Main Version, Name This Version.
Window and Help: standard items.
Linux shows the same menu bar in the window, or in the desktop's global menu where one exists.
Name collision to avoid: a Save Version command and a Try a Different Version command may read alike. Test "Try a Different Draft" with writers.

DOCUMENT MODEL
- A project is a folder named Saltwater.ecrit. The Mac app declares that ending as a package, so Finder shows one icon that double-clicks open. Linux shows a folder holding a plain script.fountain, and opening that file opens the project.
- The trade-off: on the Mac the Fountain file is one step away, through Show Files in Finder or Show Package Contents. That is the price of "one thing you double-click".
- A lone .fountain file opens directly. Nothing is added beside it until the writer uses a feature that needs it.
- History inside the project must be a few files. Loose git objects are unsafe in cloud folders.
- Send a Copy makes one zip. History is left out unless the writer ticks a box.
- Rename and Move work from the File menu while the project is open.

HOW TO BUILD IT IN QT
- QMainWindow, system frame, one fixed QToolBar with the joined title bar turned on, one QMenuBar. Qt 6.12.1 or later.
- One table of commands feeds the menus, toolbar, shortcuts and any later quick-search box.
- One shared style of our own draws the inside. Apple draws the frame, menus, file, print and alert windows.
- Theme follows the system by default. The override lives in Settings only.
- A small Mac-only file holds anything Qt cannot do. Everything else is shared.
- Avoid QListWidget (open crash with accessibility on) and an OpenGL canvas in the main window.
- Compile the Mac launcher with Xcode 16 to keep the pre-glass look. Fail the build if its SDK stamp changes.

MAC BUILD AND TEST PLAN
Every merge, on hosted Mac runners: build, run all tests in a real window, take screenshots at 100, 150 and 200% text in light and dark, check the SDK stamp.
Every release: sign, notarise, staple, make the DMG.
Only on a real Mac: downloading and opening the app for the first time, trackpad feel, VoiceOver by ear, accents and other-language typing, full screen and Spaces, multiple displays, sleep and wake, iCloud Drive folders, how text looks.
Also find three to five writers who use Macs daily. The owner cannot judge "feels right on a Mac" from Linux, and neither can CI.

WHAT "LINUX FIRST" COSTS
- Money: $99 a year, plus a Mac (new from $899). Both are needed whichever system comes first.
- Late surprises: window, menus, shortcuts, gestures and saving habits are exactly where the two systems differ. The current app already shows this, with a custom frame and no menu bar.
- Upkeep: every autumn a new macOS breaks some Qt controls. macOS 27 broke checkboxes, menu icons and the font window.
- Reputation: an unsigned or odd-feeling first build is what the main audience would meet.
Recommended rule: Linux is where it is written, and the Mac is where it is judged. A signed Mac build exists from the first pass, and no stage is called finished until it has been tried on a real Mac. The extra work stays small if the frame, menus and command table are right from the start. It becomes a rewrite if they are not.

ON GIT, FROM THE MAC SIDE
Keep it as a hidden store at most. Writers see the Versions menu and nothing else. Do not make git the save or undo system the writer waits on, and never let it write into the open script.

## Findings

### M1 (confirmed): The current app does the opposite of Apple's window advice: it hides the system frame, draws its own title bar, and has no menu bar.

ecrit/main.py sets FramelessWindowHint on the main window and builds a custom TitleBar with its own close, minimise and maximise signals. A search of the package found no QMenuBar. Minimum window size is 1100x700. Apple: 'Avoid making custom window frames or controls... can make your app feel broken' and 'it's essential to provide a consistent menu bar experience'.

Source: ecrit/main.py (read 2026-12-23); https://developer.apple.com/design/human-interface-guidelines/windows (last change listed June 9, 2025); https://developer.apple.com/design/human-interface-guidelines/the-menu-bar (last change listed June 9, 2025)

For the design: Remove the frameless window and drawn traffic-light dots. Use a normal window, a real QMenuBar and a real toolbar from the first pass, on both systems.

### M2 (confirmed): Apple wants every command in the menu bar, few toolbar items, and nothing important in a bottom bar.

'Make every toolbar item available as a command in the menu bar.' Toolbar groups: 'aim for a maximum of three'. 'Avoid putting critical information or actions in a bottom bar, because people often relocate a window in a way that hides its bottom edge.' Unavailable items should be dimmed, not hidden.

Source: https://developer.apple.com/design/human-interface-guidelines/toolbars (Dec 16, 2025); .../windows; .../the-menu-bar

For the design: The September bottom bar (5 readouts, 7 icon buttons, format label, home button) becomes one quiet page count. The tools move to menus.

### M3 (confirmed): Apple's sidebar rules suit one simple list: at most two levels, can be hidden, visible by default, nothing vital at the bottom.

'In general, show no more than two levels of hierarchy.' 'Avoid hiding the sidebar by default to ensure that it remains discoverable.' 'Avoid putting critical information or actions at the bottom of a sidebar.' It may collapse automatically when the window shrinks.

Source: https://developer.apple.com/design/human-interface-guidelines/sidebars (June 8, 2026)

For the design: One left list, acts containing scenes, the same in Outline, Manuscript and Proofread. It collapses by itself when space runs out.

### M4 (confirmed): On a Mac, saving is automatic, older versions are browsable, and Command-S saves a version.

Apple: 'avoid making people take an explicit action to save their work'. The File menu has 'Revert To' with recent versions. Command-S is 'Save a new document or save a version of a document'. The Mac user guide says a version is saved every hour, or more often during heavy editing, and also when a document is opened, saved, duplicated, renamed or reverted. If a user turns on 'Ask to keep changes when closing documents', Apple expects a save dialog.

Source: https://developer.apple.com/design/human-interface-guidelines/file-management (June 10, 2024); https://support.apple.com/guide/mac-help/mh40710; .../keyboards

For the design: No Save prompts and no unsaved dot. Command-S quietly records a version, with an optional name. Decide later whether to honour the 'Ask to keep changes' setting.

### M5 (confirmed): Apple's undo advice argues against a small limit, and against a settings slider for it.

'Avoid placing unnecessary limits on the number of times people can undo or redo. People generally expect to undo every action they've performed since taking a logical step like opening a document or saving.' Menu items should name the action, and the screen should scroll to show what changed. Separately: 'Minimize the number of settings you offer.'

Source: https://developer.apple.com/design/human-interface-guidelines/undo-and-redo; .../settings (June 10, 2024)

For the design: Unlimited undo with no slider. Edit > 'Undo Move Scene', then scroll to the change.

### M6 (confirmed): Four shortcuts in the September design clash with standard Mac ones.

Design: Command-H highlight, Command-G go to scene, Command-Shift-A add alternate, Command-] next stage. Apple's standard list: Command-H hides the app, Command-G finds next, Shift-Command-A deselects all, Command-] right-aligns. Command-S for a snapshot already matches.

Source: September README.md and screenshots/08-editor.png; https://developer.apple.com/design/human-interface-guidelines/keyboards

For the design: Reassign them. Suggested: Command-1 to 5 for stages, Command-J to jump to a scene, no single-key highlight shortcut at first.

### M7 (confirmed): The writing apps people praise as simple keep the screen to the words and put tools away until asked for.

Highland Pro: a reviewer notes 'no gizmos or weirdness crowding the screen'. It has a Navigator, a Shelf for cut text, right-click to customise the status bar (3.2.9), and it removed the Share/Export button from its toolbar. Beat: 'No buttons or other useless crap on screen.' Ulysses, per Zapier: 3 columns, a sparse toolbar that hides while you type. Bear: advanced features 'reveal themselves naturally once you dive in'.

Source: https://nofilmschool.com/highland-pro-screenwriting-software; https://apps.apple.com/us/app/highland-pro/id6612007609; https://www.beat-app.fi/; https://zapier.com/blog/ulysses-scrivener/; https://bear.app/

For the design: Two optional side areas around one page. Extras stay off until chosen from a menu.

### M8 (corrected): Highland's newest planning view is a direct lesson for the node graph: it edits the script itself.

Version 3.4.0 (Nov 3, 2026): 'Card View shows your script as index cards... It's not a separate outline; it's your actual script.' Its new Find and Replace promises 'One Undo puts everything back.'

Source: https://apps.apple.com/us/app/highland-pro/id6612007609 (version history)

For the design: Introduce the graph with one sentence of the same kind, such as 'This is your script, seen from above', and make one undo cover graph and page.

Reviewer: The wording is right. The date is not: Apple's version history lists the Card View note under 3.4.1, Nov 16, 2026. The 3.4.0 entry of Nov 3 has different notes, although Highland's own text labels Card View '3.4.0'. This also means a major Mac rival already ships 'cards that are your actual script'.

### M9 (confirmed): Scrivener shows the cost of offering many views and settings at once.

In a 2015 forum thread a helper explains the editor has 'FOUR different ways of showing you your draft, but only three buttons'. A regular describes six stages of learning, with Compile 'a complete mystery' early on. A 2019 user: 'It is not simple. Simplicity is the key. I've spent days on this.' Others in both threads like it once learned. This is a small, self-selected sample.

Source: https://forum.literatureandlatte.com/t/scrivener-is-way-more-difficult-than-i-expected/31289; https://forum.literatureandlatte.com/t/problems-at-first/48372

For the design: One view per stage, one export screen with working defaults, no project set-up beyond a title and a format.

### M10 (corrected): A project made of many small files inside a Mac package is a known hazard in cloud folders.

Scrivener's maker 'strongly' discourages Google Drive for live projects because it can rename or convert internal files, and says affected users had 'no way to recover the data' without local backups (June 2022). Its Dropbox advice is to wait for full sync before opening. Highland's co-creator calls iCloud syncing on iPhone and iPad 'a black box that should just work, but often doesn't' (April 2026).

Source: https://scrivener.tenderapp.com/help/kb/cloud-syncing/google-drive-advisory; https://scrivener.tenderapp.com/help/kb/features-and-usage/using-scrivener-with-dropbox; https://johnaugust.com/?p=23888

For the design: If git or any history sits inside the project, keep it to a few larger files, not loose objects. The script must open even if the history is damaged or missing.

Reviewer: The conclusion is right but the cited sources do not show it. The Google Drive advisory blames Google converting and renaming Scrivener's files, not their number. Scrivener's Dropbox page says Dropbox 'works well' with its many-file projects. The Highland quote is about iCloud syncing on iPhone and iPad in general. The proper source is Git's own FAQ (https://git-scm.com/docs/gitfaq): do not use a cloud service 'to sync any portion of a Git repository', because of missing objects, broken refs and data loss. That also means 'a few larger files' is not a fix if the store is git. A live git store should sit outside the synced project folder, or be copied in as one finished file.

### M11 (confirmed): A folder can appear as one document on the Mac, and Qt's file dialog handles it.

Apple: 'packages display to the user as if they were regular files'; the type is com.apple.package. A 2011 developer thread says the app's exported type must conform to it. Qt 6.12's Mac file dialog code treats packages as files and checks them against the name filter. Not tested on a Mac. My reasoning: on a Mac without the app installed, it will show as an ordinary folder.

Source: https://developer.apple.com/documentation/uniformtypeidentifiers/uttypepackage; https://lists.apple.com/archives/cocoa-dev/2011/Jul/msg00255.html; qtbase v6.12.0 qcocoafiledialoghelper.mm

For the design: Use a folder ending in .ecrit. The Mac shows one file and Linux shows the folder. Also open a bare .fountain file directly, as Beat does.

### M12 (confirmed): Qt does well on: native menu bar, full screen, dark mode, accent colour, pinch, title-bar file icon, contrast and motion settings.

Docs: QMenuBar becomes the system menu bar, and About, Settings and Quit move to the app menu automatically; Ctrl shortcuts map to Command. Source v6.12.0: full screen uses the system call; the accent palette role reads the system accent; pinch and smart zoom arrive as gesture events; window file path sets the title-bar icon; increase-contrast and reduce-motion are reported. Qt documents pinch on macOS and Wayland. I confirmed the Qt names exist in PySide6 6.12.1 on Linux only.

Source: https://doc.qt.io/qt-6.12/macos-issues.html; https://doc.qt.io/qt-6.12/qmenubar.html; https://doc.qt.io/qt-6.12/qnativegestureevent.html; qtbase v6.12.0 cocoa plugin sources

For the design: All of these can come from Qt with little or no Mac-only code. In the graph, pinch should zoom and two-finger scroll should pan. The September design zooms on two-finger scroll, which is wrong on a Mac.

### M13 (confirmed): The joined title bar and toolbar works again in Qt 6.12, with limits.

6.12 release notes: the unified mode 'has been modernized to use effect views' and now uses Qt::ExpandedClientAreaHint and Qt::NoTitleBarBackgroundHint. Docs still warn against OpenGL content and movable toolbars in such windows. On Linux the setting does nothing (tested).

Source: https://doc.qt.io/qt-6.12/whatsnew612.html; https://doc.qt.io/qt-6.12/qmainwindow.html

For the design: Use QMainWindow with one fixed QToolBar on Qt 6.12.1 or later. Linux gets the same toolbar under its normal title bar. Do not put an OpenGL canvas in the main window.

### M14 (confirmed): Qt lacks several things Mac writers may expect.

Source v6.12.0: native window tabs are turned off, and QMenu has no call to the native pop-up menu, so right-click menus are drawn by Qt. The general spell-checking request (QTBUG-14462) is still open. The Mac window code I read has no use of Apple's document class, so autosave, Versions browser and Revert To do not come for free. Press-and-hold accents, Look Up and system text replacement are unconfirmed.

Source: qtbase v6.12.0 qcocoawindow.mm and qmenu.cpp; https://qt-project.atlassian.net/browse/QTBUG-14462

For the design: The app supplies its own version browser, spelling and saving, the same on both systems. One project per window, no tabs.

### M15 (corrected): VoiceOver support exists but has open faults that affect long lists.

Open in Qt's tracker on 2026-12-23: off-screen elements not reachable with VoiceOver (QTBUG-135845); crash in QListWidget with accessibility on (QTBUG-146614, P1); inconsistent Tab focus (QTBUG-146739). A table-related crash was fixed in 6.12.1 (QTBUG-149612). From memory, unconfirmed: a Qt graphics canvas exposes nothing to screen readers by itself.

Source: https://qt-project.atlassian.net/browse/QTBUG-135845; .../QTBUG-146614; .../QTBUG-146739; .../QTBUG-149612

For the design: The scene list beside the graph must do everything the graph does, by keyboard. The September rule 'graph is the only outline view (no list)' has to go. Avoid QListWidget.

Reviewer: The bugs exist and are unresolved, but three carry the status 'Reported'. QTBUG-146614 was reproduced on Qt 6.8.3 with a list inside a dialog. The reporter says OBS Studio sees the same crash from other widgets, so 'avoid QListWidget' is not enough protection. QTBUG-135845 matters more: the v6.12.0 Mac source skips every off-screen element, which weakens the claim that a list is the safe VoiceOver route.

### M16 (confirmed): The glass look cannot be switched off for good, but an app built with older Apple tools keeps the earlier look.

Apple says the opt-out key is ignored 'when you build for... macOS 27 or later'. Qt 6.12 also ignores the key when running on macOS 27, and decides by the Apple SDK of the main program file. Qt 6.12 still accepts Xcode 16. Highland's co-creator held off glass and wrote: 'On macOS, it's generally a distracting mess.'

Source: https://developer.apple.com/documentation/bundleresources/information-property-list/uidesignrequirescompatibility; qtbase v6.12.0 qcore_mac.mm; https://doc.qt.io/qt-6.12/macos.html; https://johnaugust.com/?p=23888 (April 22, 2026)

For the design: Build the Mac launcher with Xcode 16 for now, which also fits the owner's no-glass rule. Treat this as borrowed time and plan for new-style window chrome later.

### M17 (refuted): The packaging tool the project already uses would switch glass on by accident.

I downloaded PyInstaller 6.22.3 and read its Mac launcher files: all are stamped with Apple SDK 26.2. By Qt's own check, an app packed with it counts as a glass app on macOS 26 and 27, whatever machine built it. Not run on a Mac.

Source: PyPI pyinstaller-6.22.3 macosx wheel, inspected 2026-12-23; qtbase v6.12.0 qcore_mac.mm

For the design: Rebuild the launcher ourselves with Xcode 16, or use another packager with a launcher we compile. Add a check that fails the build if the SDK stamp is wrong.

Reviewer: The raw launchers are stamped SDK 26.2. However, PyInstaller 6.22.3 (building/api.py, near line 886) rewrites the stamp when the Python library was built with an older SDK. The project's CI uses Python 3.12. The newest 3.12 Mac build in GitHub's manifest is 3.12.10, and its library is stamped SDK 12.1. The packed app would therefore be stamped 12.1 and, by Qt's own check, would not use glass. A custom launcher is not needed for this. A build check on the final stamp is still sensible, because a newer Python could change the result. Not run on a Mac.

### M18 (confirmed): Each yearly macOS release breaks parts of Qt's native-looking controls.

macOS 27 faults in Qt's tracker: list checkboxes invisible (fixed in 6.12.1), menu icons missing (QTBUG-151046, open, P1), native font dialog unusable (QTBUG-151608, open, P1), tray icon crash (fixed). The macOS 26 style tracking issue (QTBUG-138942) is still open.

Source: https://qt-project.atlassian.net/browse/QTBUG-150017; .../QTBUG-151046; .../QTBUG-151608; .../QTBUG-138942

For the design: Draw the inside controls ourselves in one shared style and rely on Apple's drawing only for frame, menus and dialogs. Budget a Mac check every September.

### M19 (confirmed): Signing and Apple's malware check are needed for non-technical users, and cost $99 a year.

Apple: membership is 99 USD a year. Fee waivers exclude individuals and single-person businesses. By default macOS requires apps from outside the store to be signed and notarised. Otherwise the user must go to System Settings > Privacy & Security and click 'Open Anyway'. The current release workflow has no signing or notarising step.

Source: https://developer.apple.com/programs/whats-included/; https://developer.apple.com/support/fee-waiver/; https://support.apple.com/en-us/102445; https://developer.apple.com/developer-id/; .github/workflows/release.yml

For the design: Join the programme before the first public Mac build. Store the certificate and key as CI secrets, never in the repo.

### M20 (confirmed): Whether a GPL-3.0 app may go in the Mac App Store is disputed, and Qt adds a second problem.

The FSF argued store terms add 'further restrictions' that all GPL versions forbid (blog post on the GNU Go case). Apple's current standard licence still says 'You may not transfer, redistribute or sublicense', with a carve-out for open-source licence terms that covers copying, modifying and reverse-engineering. Its minimum terms require a 'non-transferable license'. Qt warns online stores 'may have rules that are in conflict with LGPL'. Against that, Beat is GPL v3 and is on the Mac App Store today. This is not legal advice.

Source: https://www.fsf.org/blogs/licensing/more-about-the-app-store-gpl-enforcement; https://www.apple.com/legal/internet-services/itunes/us/terms.html; https://www.apple.com/legal/internet-services/itunes/dev/minterms/; https://www.qt.io/development/open-source-lgpl-obligations; https://github.com/lmparppei/Beat; https://apps.apple.com/us/app/beat/id1549538329

For the design: Ship a signed, notarised download from the project site. If the store is wanted later, all code contributors would have to grant an extra permission, so decide before taking outside code.

### M21 (corrected): Mac builds can be made without owning a Mac, at no cost for a public repository, but the present workflow is out of date.

GitHub: standard runners are free in public repositories. Labels include macos-15, macos-26, macos-26-intel and xcode-27. GitHub retired the macos-14 image on November 2, 2026, and release.yml still uses it for the Apple silicon build. Tests run on Ubuntu only. rcodesign can sign and notarise from Linux, but its last release (0.29.0) was November 29, 2024.

Source: https://docs.github.com/en/actions/reference/runners/github-hosted-runners; https://docs.github.com/en/billing/concepts/product-billing/github-actions; https://github.blog/changelog/2026-10-01-github-actions-macos-14-runner-image-retirement; .github/workflows; https://crates.io/crates/apple-codesign

For the design: Move the arm64 build to macos-15, run the test suite on a Mac runner for every merge, and sign there with Apple's own tools.

Reviewer: The GitHub facts are right, but the free-runner case does not apply today: this repository is PRIVATE (checked with gh). Mac runners are then billed at $0.062 a minute once included usage is spent, about ten times the standard Linux rate. The finding also misses a likely bug: release.yml builds 'macos-x86_64' on macos-15, which GitHub lists as an Apple silicon runner. That file is probably an arm64 build with the wrong name. Intel needs macos-15-intel or macos-26-intel.

### M22 (confirmed): A real Mac is still needed, and macOS may not be run on the owner's Linux machines.

Apple's macOS licence forbids running it on 'any non-Apple-branded computer' and allows two virtual copies on a Mac you own. macOS 27 runs only on Apple silicon. A new Mac mini starts at $899. VoiceOver automation on hosted runners is reported as awkward because of permission prompts.

Source: https://www.apple.com/legal/sla/docs/macOSGoldenGate.pdf; https://support.apple.com/en-us/127255; https://www.apple.com/newsroom/2026/08/apple-unveils-a-more-powerful-mac-mini-featuring-the-all-new-m6-and-m5-pro/; https://github.com/blueprintui/web-test-runner-voiceover

For the design: Buy or borrow an Apple silicon Mac before the first Mac release. A used one should do, but I did not check used prices.

### M23 (confirmed): Supported range today: Qt 6.12 needs macOS 14.4 or later. Intel Macs stop at macOS 26.

Qt 6.12 docs: macOS 14.4 or higher, including 26; macOS 27 is not yet named. PySide6 6.12.1 ships one file for Intel and Apple silicon. Apple: macOS 27 is the final release to run Intel-only apps through Rosetta.

Source: https://doc.qt.io/qt-6.12/macos.html; https://pypi.org/project/PySide6-Essentials/6.12.1/; https://developer.apple.com/news/?id=w5ngl9k2

For the design: Ship Apple silicon first. Add an Intel build only while hosted Intel runners last.

### M24 (confirmed): The light theme fails the contrast rule for most secondary text, and the September look breaks the owner's newer style rules.

Measured from the token sheets. Light: secondary text neutral-500 is 2.42:1 on the background, accent is 3.03:1. Needed: 4.5:1. Dark: neutral-500 passes at 6.08:1, neutral-600 fails at 4.08:1. Interface text goes down to 11 px. The design also has underlined tabs, a glowing save dot, fading gradient dividers, a tinted gradient card and a colour stripe on scene cards.

Source: September _ds token sheets and README.md; contrast computed 2026-12-23

For the design: Light theme: use neutral-700 (5.53:1) for secondary text and accent-700 (5.72:1) for links and button fills. Smallest text 14 px. Drop the five banned effects.

### M25 (confirmed): One toolbar fits a small laptop at 200% text, but side areas do not.

Measured with Liberation Serif in Qt 6.12.1. The toolbar with the five September stage names needs about 743 points at 100% and 1270 at 200%. Page plus left list needs 922 at 100%, 1332 at 150%, 1536 at 175% and 1741 at 200%. I assumed a 1470-point-wide laptop screen (from memory).

Source: Scratch measurement, 2026-12-23

For the design: The left list hides itself when the page would be squeezed, and the right side slides over the page. Lower the minimum window width from 1100. Below the toolbar's width, stages become one drop-down.

### M26 (corrected): Node canvases for story planning already exist on the Mac, so 'nobody does this' is not accurate.

SynapTree (Mac, version 1.0 in February 2026) offers a canvas of characters, locations, events and chapters joined by typed links, and mentions outlining a screenplay. I did not find in this pass a Mac screenwriting app where the graph is the script itself, but I did not search for that thoroughly.

Source: https://apps.apple.com/us/app/synaptree/id6759039947

For the design: Present the graph as 'your script seen from above', which is the part that may be new. Do not advertise it as the only node graph.

Reviewer: SynapTree is described correctly (1.0 on Feb 14, 2026; now 1.0.1). But the claim that no Mac screenwriting app was found where the graph is the script is overturned by the graph track's own G1: Causality runs on the Mac, and its manual says rearranging the whiteboard 'literally rearranges the script'. 'The part that may be new' is not new.

## Questions for the owner

- Will you pay Apple's $99 a year and buy or borrow an Apple silicon Mac before the first Mac release? Without both, this cannot honestly be called a Mac app for non-technical writers.
- On the Mac, is it fine for a project to look like one file, with the plain Fountain script one step away through a menu item? The other choice is a visible folder, which is more open but easier for writers to break.
- Do you ever want to be in the Mac App Store? If so, contributors must agree to an extra licence permission before you accept more outside code. If not, we plan for a signed download only.
- Can you name three to five writers who use Macs every day and would try early builds?

## Reviewer's case against (mac, graph)

GIT REALLY SHOULD BE EVERYTHING (best case)
- Writers already buy this idea. Arc Studio, a screenwriting app, sells 'Branch & Merge' as 'one of the most powerful and unique features': a Main Draft, a Branch Copy, a side-by-side view, and approval of each change before merging (https://help.arcstudiopro.com/guides/branch-and-merge/). That is almost exactly the owner's menu.
- Speed is no objection. I committed a 141 KB script 600 times: 2.3 ms median, 3.7 ms worst. The history was 24 MB loose and 1.1 MB in 29 files after git tidied it. This was a RAM disk on a desktop, so real disks will be slower.
- One well-known open store beats three home-made ones (undo log, recovery log, versions). Other tools can still read it if this app disappears. That fits local-first and the owner's rule to use existing open-source tools before writing code.
- The cloud-folder danger is about where the git store sits. It can live outside the project folder.

Where that case fails:
- Undo needs every keystroke and the cursor position. Git records whole saved files.
- The project's earlier tests showed git silently leaving a scene in the script twice when both sides move it.
- Git merges the script and its ID file separately, so they can disagree.
- Git's own FAQ says never to sync any part of a repository through a cloud service.
- The words matter. An Arc Studio user called 'alternates and branch copies' 'developer-speak' and said co-writers were 'so intimidated' they went back to Final Draft.

Fair reading: git is a good hidden store for saved versions and later exchange. It should not handle undo, crash recovery or combining scripts. The Mac track is too dismissive on versions and right about the rest.

AGAINST THE GRAPH VERDICT
- The owner asked for a node graph as the one new thing. The proposal hides the lines until a card is clicked and removes free placement, zoom and order lines. Until someone adds links it is a corkboard. Highland already ships Card View, which it describes as 'your actual script', to the same Mac audience. The one distinctive feature would be the least visible.
- The evidence for going this small is weaker than it looks. The 'zero crossings' result is built into the test. The main complaint about Causality came from a prose writer who said the tool suits screenwriters, and who had praised its cause-and-effect tracking. In the graph study, everyone except one person rated the graph above the AI chat on all measures but ease of use.
- Final Draft, WriterDuet, Scrite, Causality and Tascript all show lines or links. That is some sign writers want to see them.
- A fairer test would show writers two mock-ups: this one, and one where links stay faintly visible.

AGAINST THE MAC VERDICT
- 'Native outside, our own inside' can still feel wrong. Text fields, right-click menus, spelling and selection are where writers spend their time, and those stay Qt's.
- Staying on Xcode 16 to avoid glass goes against Qt's own advice and only delays the change.
- Requiring a real Mac test for every stage could stall a project whose owner has only Linux. A lighter rule would be a monthly check by one Mac-using writer.
- The five stages may themselves be the complexity. A simpler app has one writing window, one map and an Export command.

## Problems found in the proposals

- The two proposals describe different Outline screens. Mac has zoom buttons, Fit, pinch, two-finger panning and lines between scenes in order. Graph rules out zoom, sideways panning and order lines. One must be chosen before design starts.
- Clicking a card would make the cards jump. The Mac proposal opens the right panel when a card is selected, which takes about 300 points. In my layout check that cuts the map from 7 columns to 5, so the cards rearrange under the pointer, possibly in the middle of a double-click. The panel must slide over the map or stay closed.
- The scene list appears twice. The Mac layout always shows a scene list on the left, and the Graph proposal adds a Map / List switch in the middle. Choosing List puts two scene lists side by side.
- Too many switches for 'the simplest possible layout': a five-part stage control, a Map / List switch, Compact / With Summaries, a list button, a panel button, and a panel with three choices. Apple also advises a tab view, not a segmented control, for switching views in the main window area.
- Names and first-run messages conflict. Mac says 'Outline' and 'This is your script, seen from above. Drag a scene to move it.' Graph says 'Map' beside 'Script' and 'Click a scene, then Connect.' Writers need one name and one sentence.
- The Mac map offers act breaks, notes, transitions and a Thread field. The Graph proposal has only scenes, acts, summaries and an ideas shelf, and leaves storylines for later. It is unclear what happens to a note or a transition on the map.
- The Graph proposal may not be what the owner asked for. He wants to introduce a node graph, and this shows no connections at first glance. The proposal does ask him about free arrangement. It should also ask whether lines should be visible by default.
- The Mac sketches break their own finding M3 by placing '+ Add Scene' and '+ New Document' at the bottom of the left list, where Apple says not to put important actions.
- 'Solid purple' for the current stage only works in the dark theme. The light theme's accent is orange-brown, and the proposal follows the system theme, so Mac users in light mode would see orange. White text on the dark theme's purple is 3.23:1 and fails the owner's contrast rule. Both themes need a named fill colour with a checked text colour.
- Owner's rule missed: every interface must offer a font choice in settings, sans and serif, plus an optional dyslexia-friendly font. Neither proposal includes it. Mac keeps serif type and offers only Text Size, and all its measurements used one serif font.
- Owner's rule at risk: body text should be 16 to 18 px or more. The map's main text, the scene heading, is 14 px in Compact, and the claim that a whole script fits one screen depends on that size.
- Large text needs its own map plan. At 200%, 60 compact cards take 2.4 screens, or 8.1 with summaries, before allowing for a side panel. The promise of seeing the whole story at once does not hold there.
- The List is called the main screen reader route, but Qt's Mac code hides off-screen rows from VoiceOver (QTBUG-135845, unresolved). A long scene list could be partly unreachable. This needs an early test on a real Mac.
- Building cards from ordinary widgets is not automatically accessible. Plain QWidget and QFrame cards are skipped by Qt's Mac accessibility code. The design should require button-like cards or custom accessibility work.
- The Versions menu has near-duplicates: 'Save Version' in File, and 'Name This Version', 'Try a Different Version' and 'Make This the Main Version' in Versions. Drafts and saved moments are both called 'version'. Use two words, for example 'draft' and 'saved version'.
- The owner asked to merge a chosen version back. 'Make This the Main Version' only replaces the whole script. Nothing covers bringing back selected scenes, what happens to the old main version, or edits made in the main script meanwhile.
- The Mac proposal cites Apple's File > Revert To as its model, then leaves Revert To out of the File menu.
- The owner suggested a default of 50 or 100 undos with a slider. Unlimited undo without a slider is a sound answer, but the proposal does not say whether undo survives closing the app, how storage is limited, or how undo relates to versions. He should be told plainly why the slider was dropped.
- Keeping history 'as a few files' inside the project is not a safe fix if the store is git. Git's FAQ warns against cloud-syncing any part of a repository. The proposal must say whether live history sits outside the project folder and what travels when a writer copies the project to another computer.
- Showing the project as one file on the Mac hides the plain Fountain script that the approved backbone promises in an ordinary folder. It is also untested with iCloud Drive, Google Drive, email or USB sticks, and on a Mac without the app. Test these before fixing the .ecrit ending.
- Missing Linux case: a sandboxed Flatpak app may be given only the one file a writer picks, not its folder. Opening script.fountain might then fail to open the project. This is my reasoning and untested, but the owner's system relies on Flatpak.
- The custom launcher built with Xcode 16 rests on finding M17, which is wrong. PyInstaller lowers the stamp to match Python's, and the project's Python 3.12 build is stamped 12.1. Drop that work and keep only an automatic check of the finished app's stamp.
- The test plan assumes free Mac runners on every merge. The repository is private, so Mac minutes cost $0.062 each beyond the included usage. Decide whether to go public, or run Mac tests nightly or before releases.
- The release workflow probably ships a wrongly labelled file. The 'macos-x86_64' job runs on macos-15, an Apple silicon runner. The proposal fixes only the arm64 job.
- Links between scenes need rules that are missing: cutting and pasting a scene elsewhere, duplicating a scene, splitting one scene into two, editing the file in another program, and comparing or restoring versions that have different links.
- A single 'sets up' meaning with an order warning may annoy. Flashbacks work by page order, but a scene that echoes, contradicts or runs alongside another has no place. The cited 'therefore / but' advice covers more than setup. Test the wording with writers.
- Comics gaps: adding one page flips every later left and right page and changes the 'page turn after this' labels. Right-to-left books turn the other way, and scrolling webcomics have no page turns. Comics is a first-release format, yet its map may ship later than the screenplay map.
- Longer forms are missing: TV episodes and seasons, sequences inside acts, and scripts with more than two outline levels. The left list allows only acts and scenes, while Fountain sections can nest deeper.
- The gates depend on people and equipment the owner may not have: a real Mac for every stage, three to five Mac writers, and five to eight non-technical testers. The plan needs a fallback so Linux work is not blocked.
- The public story needs care. Causality, Scrite, WriterDuet, Tascript and now Highland each cover part of this. The Mac proposal's idea that 'your script seen from above' may be new is contradicted by the Graph track's own first finding.
