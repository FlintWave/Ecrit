# Implementation notes for coding agents

Read `README.md` first — it is the spec. This file is the short list of things that are easy to get wrong.

## Where to start
1. Core model: a project is a folder of plain files. `script.fountain` (+ dialect extensions), `plan/*.md`, `characters.json`, `graph.json` (node positions only — never story content), `cover.json`, `.git/`. Series projects: `episodes/E01/…` each with its own script + graph, shared `bible.md`, `characters.json`, `locations.json` at the root.
2. Fountain parser first, with a dialect plug-in interface (`fountain/core`, `fountain+bbc-scene`, `fountain+comic-full`, …). Every dialect declares: extra element types, element → page geometry, paper default. The parser output drives Manuscript, the Outline graph, stats, reports and pagination — one source of truth.
3. Then Manuscript (typed paragraphs; Tab cycles type; Fountain is never invalid because the editor only emits valid elements).
4. Then Outline graph ⇄ parser round-trip. Graph edits write Fountain elements; manuscript edits re-parse into nodes. Positions persist in `graph.json`.
5. Then Deliver (deterministic pagination → PDF/ODT), Plan, Proofread, Settings, Sync.

## Non-negotiables from the design
- No AI features anywhere. Extensibility is the module system.
- Never show a "formatting may be wrong" state. Formatting is enforced by element type.
- Type: Liberation Serif for UI (bundle it), Courier Prime for script text. Do not use the design systems' default fonts.
- Theming is a token swap (Nocturne ↔ Organic sheets in `_ds/`); light = dark with ramp steps mirrored. Light mobile additionally overrides bg/surface/text per README.
- Minimum text sizes: desktop UI 12 px, mobile 16 px body / 14 px labels; hit targets ≥ 44 px on mobile.
- Icons: Lucide / Phosphor only. Every icon-only control has `aria-label`.
- Rails resizable with persisted widths; side (left/right) is a setting.
- Local git is always on (snapshots = commits). Remotes via provider OAuth in the system browser; never a custom login form.
- Cloud drives are just export/import targets for files, not a sync layer.

## Prototype → code mapping
- `*.dc.html` files are React-like templates with inline styles; every `var(--color-*)` maps to the design-system token sheet. Copy values, not markup.
- `renderVals()` in each file's logic class lists the state each screen needs.
- `sc-if` / `sc-for` blocks show conditional regions and repeated items.
- Overlays (`findOpen`, `statsOpen`, `diffOpen`, `modulesOpen`, `kbOpen`, `readingMode`, `charOpen`, `episodesOpen`, `ctxV`) are all boolean state on the Editor.

## Suggested stack (if none is chosen)
Desktop: Tauri (Rust core: parser, pagination, git via libgit2) + TypeScript/React UI. Android: Kotlin + Compose, sharing the Rust core via UniFFI. PDF: render from the paginated model, embed fonts. ODT: zip of XML with the same paragraph styles.
