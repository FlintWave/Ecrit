# Proposal: typing-core (step 1)

Design: `../first-working-version/design.md` sections 3, 4 and 18. Research: `local-first-backbone`,
`unlimited-undo`, `screenplay-layout-and-editing`, `comic-scripts`.

## Why

Everything in Écrit depends on one thing working: Rust owns the script while someone types in a Qt page. If
that is slow, or the two ever disagree, every later step is built on sand. So it is proven first, with a
plain window and nothing else.

## What Changes

- The live document in Rust: typed paragraphs with permanent random IDs, changed only by named commands.
- Numbered notices that say exactly what changed.
- Undo and redo without a limit, in sensible steps.
- A page widget that turns every kind of input into commands and draws what the core answers.
- A plain test window: `python -m ecrit --typing-test`.

## Capabilities

### New Capabilities
- `script-document`: paragraphs, commands, notices and snapshots.
- `undo-history`: steps, undo, redo.
- `page-editing`: typing, pasting, dragging and input methods on the page.

## Out of scope

Files, saving, crash recovery (steps 2 and 3), page breaks (step 5), the Enter and Tab tables, suggestions and
the September look (steps 6 and 7).

## Pass mark

Ten thousand random edits leave the page and the core identical, and no key takes more than 16 ms from press to
paint in a 120-page script. If this cannot be met, work stops and the design is reconsidered.
