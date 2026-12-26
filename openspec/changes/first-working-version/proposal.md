# Proposal: first working version

Status: approved by the owner on 2026-12-24.

## Why

The September 2026 build is a design mock-up that a coding agent filled in overnight. It looks far
along, but it loses work, its parts disagree about what a script contains, and 14 of its 17 formats
are the same plain screenplay. Its 976 tests pass anyway.

Écrit needs a solid core first: one live copy of the project that every part works from, saving that
does not lose words, and two formats that are right all the way to PDF. Everything else gets added on
top without rebuilding it.

## Who it is for

Writers who are not technical, many of them coming from Macs. The app should feel calm and familiar to
them and look equally good on Linux, Windows and macOS.

## What Changes

- **One live project document** in the Rust core. Script, outline, plan and notes change only through
  named commands, and every part of the app hears about every change.
- **Work is not lost.** Every change goes to a permanent history as it happens. That one history does
  undo, crash recovery and older versions.
- **Two finished formats:** screenplay and comic script, from typing to PDF.
- **The September look, kept,** with a normal window frame, larger text and repaired contrast. Menus are
  in the system menu bar on macOS and behind one Menu button on Linux and Windows.
- **Drafts and versions** in plain words, with no git terms.
- **The story map:** one line down the page, in script order. Acts are boxes that hold scenes, scenes hold
  their action and speeches, and every box opens and closes. Writers can color scenes and name what
  each color means. The line splits only when two characters speak at once.
- **Nothing fake.** A button appears only when the feature behind it works.
- **A safety gate** that must pass before anyone is told to write real work in it.

## What waits

The first version is handed out on Linux only. macOS and Windows follow after signing and testing on real
machines. Mac users are the main audience, so that comes soon after.

Also waiting: git remotes, cloud drives, sharing, live collaboration, combining two drafts, a picture of
the draft history, plugins, the phone companion, more formats, voice read-back through Vocalist and
built-in dictation. All of them stay on the roadmap. The design
says where each one attaches, so adding them does not mean rebuilding.

## Impact

- `src-tauri/` becomes `crates/`. The Python app is rebuilt around the new core, reusing the theme,
  icons, dashboard and self-contained tools.
- The September code is in a copy that the owner keeps outside of this repository (since 2026-12-26).
- Research behind every decision: `openspec/research/2026-12-23-*.md`.
