# Research: connecting the parts

Gathered 2026-12-25 for `project-backbone`. Three sources were read in full, the others only as search results, which is said each
time. It adds to `2026-12-23-local-first-backbone.md` and `2026-12-23-unlimited-undo.md`.

## One undo over several documents

- **Eclipse keeps one history for all editors.** Each operation is tagged with the contexts it belongs to, and undo "will obtain the most
  recently performed operation that has the given context". This "effectively implements multiple undo 'stacks' in a single history". An
  operation on several files shows up in the Undo of each. Read:
  [undo contexts](https://help.eclipse.org/latest/topic/org.eclipse.emf.workspace.doc/references/overview/undocontext.html),
  [undoable operations](https://help.eclipse.org/latest/topic/org.eclipse.platform.doc.isv/guide/wrkAdv_undo.htm).
- **VS Code keeps one stack for each file** and puts an edit of several files into all of them. Undo has to check that it is the last one
  everywhere, asks "across all files?", and splits or drops history when something does not fit. Read:
  [undoRedoService.ts](https://raw.githubusercontent.com/microsoft/vscode/main/src/vs/platform/undoRedo/common/undoRedoService.ts).
- **What we take:** one history with contexts. Our rule "the draft on screen or the shared plan" is such a context. Dropping history, as VS Code
  does when in doubt, is not allowed here.

## What may happen later than the keystroke

- **The author of the xi editor** split the core from the window and made everything asynchronous. Looking back: "adding async made
  everything more complicated", and it is "difficult to avoid tearing-style artifacts". He calls the split between window and core "not a
  good idea", and finds it supportable for plug-ins. Read: [xi retrospective](https://raphlinus.github.io/xi/2020/06/27/xi-retrospective.html).
- **What we take:** the page is drawn in the same call as the edit, in one process, as it is today. Only what stands beside the page comes later.

## Threads and Qt

- A signal sent from another thread arrives through the event loop of the thread that the receiver belongs to. Work in a thread pool is
  stopped by a flag that it looks at. From search results: [QThread](https://doc.qt.io/qtforpython-6.10/PySide6/QtCore/QThread.html). The history already
  uses such a signal, tested on three systems.
- No source was found for results that come too late. We number the scripts, so a result says which one it belongs to.

## One list of commands

- KDE keeps all actions of a window in one collection, and its command search is built from that collection (`KCommandBar`), with the text and
  the shortcut of each. From search results: [KCommandBar](https://api.kde.org/frameworks/kconfigwidgets/html/classKCommandBar.html). Nothing was found on names
  for screen readers. Qt gives them the text of the action.

## Building the thinnest whole first

- The "walking skeleton" is a tiny version of the system that does one small thing from end to end and links the main parts. It is production
  code and grows. From search results, among them [this collection](https://imode.gitlab.io/projects/c2/WalkingSkeleton).
- **What we take:** the real program with one test through it comes at the start of this change, and every later task makes that test longer.
