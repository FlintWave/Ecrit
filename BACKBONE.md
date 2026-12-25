# Backbone: do the parts talk to each other?

Features wait until every part below is connected in the running program. CI reads this file (`tools/backbone_gate.py`): while the
gate is closed it refuses every branch that is not on the list, and every later step that claims to be done. A part is
connected only with a test that proves it. How this was found out: `openspec/research/2026-12-24-backbone-gaps.md`. How they are connected: `openspec/changes/project-backbone/design.md`.

GATE: closed

| Part | State | Proof |
|---|---|---|
| Every edit is a named command to the core, and the page draws the core's answer | connected | `tests/page/test_random.py::test_the_page_and_the_core_never_disagree` |
| Every part hears every change, in the same order, without holding up typing | missing | |
| Slow work runs in the background and is dropped when the script has moved on | missing | |
| One command table feeds menus, shortcuts and screen reader names | missing | |
| The whole project is one live document: title page, plan, scene colors, drafts, one undo | missing | |
| The program starts, remembers its settings, tells of every failure and closes in one known order | missing | |
| The running program keeps the history and saves every part of the project | missing | |
| One test starts the program, types, saves, closes, opens again, and finds the words | missing | |

## Branches that may be merged while the gate is closed

ALLOW backbone/*
ALLOW chore/*
ALLOW docs/*
ALLOW plan/*
ALLOW fix/*
ALLOW dependabot/*
