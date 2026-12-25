# Do the parts talk to each other?

A look at the code on 2026-12-24, asked for by the owner. It compares section 3 of the design ("How the parts talk to each other") with
`main` (4a9c66b), `feat/history-store` and `feat/combine-versions`. By reading and searching, not by running.

## What is really connected
- Page, core and undo: every edit goes through named commands, and the page draws the core's notices. Runs in the test window.
- Fountain reader: a script opens in the test window. Paste uses it too.

## Built and tested, but not part of the running program
- Fountain writer: used only by `--check-script`. Nothing saves.
- History: the binding has it, the page is ready for it, and no window opens one.
- Combining versions: no binding yet.

These wait for `safe-saving`, which is planned.

## Missing, and no step of the plan builds it
1. **Everybody hears every change.** Only the page gets the notices of its own session. The scene list, story map, page counter and word
   count have no way to hear of anything.
2. **Jobs.** No code for slow work in the background: snapshot in, result out, dropped when the script has moved on.
3. **The command table.** One list that feeds menus, shortcuts and screen reader names. Named in the design, owned by no step.
4. **The whole project as one live document.** The core holds one script. Title page, plan documents, ideas, scene colors and drafts are
   not in it, so one undo across all of them is impossible. The research of 2026-12-23 warned that adding this late forces a rebuild.
5. **One test through everything.** Each part has its own tests. None starts the program, types, and follows the words through all parts.

## What to do
A step `project-backbone`, before `safe-saving` and before any screen. Format 1 of the history is merged only after it, because the
commands for a whole project belong in it. From then on every step ends with its feature working in the running program, in that one test.
