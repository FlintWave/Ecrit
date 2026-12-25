# Connect the parts

## Why

Each part of Écrit works in its own tests, and only the page, the core and undo work together in a running program
(`openspec/research/2026-12-24-backbone-gaps.md`). Everything still to come, such as the scene list, the story map, page numbers and the plan,
needs the same few connections. If they are added screen by screen, each one gets its own way of doing it, and undo across the script
and the plan would force a rebuild.

## What changes

- The core holds the whole project: every draft with its title page, the plan documents, and what belongs to the project itself. There is one order
  of undo steps over all of it.
- Whoever changes something, every part of the app hears of it, in the same order, and typing never waits for them.
- Slow work runs in the background. Its result is dropped when the script has moved on.
- One table lists every command. Menus, buttons, keys and screen readers use it.
- `python -m ecrit FILE` starts a real, plain program: it opens a script, keeps every edit, brings everything back at the next start, remembers its
  settings, and says when something fails. It is for our tests until step 7, and says so.
- One test starts that program, writes, closes or kills it, starts it again and looks for the words.

## Not in this change

Saving the script file (`safe-saving`), project folders on the disk (`project-folder`), and how the app will look (step 6). The plain
window has no design of its own to approve, because step 6 replaces it and keeps what is behind it.

## Impact

`ecrit-core` (project, title page, undo), `ecrit-store` (format 1 for whole projects, before it is merged), the binding, the page, and a new
`ecrit/app`. `history-store` is merged together with this change.
