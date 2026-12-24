# Handoff: Écrit — screenplay writing app

## Overview

Écrit is a cross-platform desktop app (macOS / Windows / Linux) with an Android companion for writing scripts in Fountain and Fountain-derived dialects: feature film, US and UK television, audio drama, comics (several house styles), stage, and interactive dialogue. The writer moves through five phases — Plan, Outline, Manuscript, Proofread, Deliver — from one workspace, and exports paginated PDF / ODT. Projects are plain files that can be versioned with local git and synced to GitHub / GitLab / self-hosted remotes.

Design principle that drove every screen: **zero friction between opening the app and writing**. No AI features, no "format may be wrong" warnings (formatting is enforced by paragraph type, so the app is always confident), no explanatory copy the writer has to read. Tools are offered, never imposed.

## About the design files

The `.dc.html` files in this bundle are **design references built in HTML** — interactive prototypes showing look, layout and behaviour. They are not production code. Recreate them in the target codebase using its own component library and patterns (Tauri/Electron + web UI, Qt, Compose for Android, etc.). If no codebase exists yet, pick the framework that best fits a document-centric desktop app with a shared core (e.g. a Rust/TS core with Tauri desktop + Compose Android).

Open any `.dc.html` in a browser (they need `support.js`, `_ds/` and `android-frame.jsx` beside them — all included). Screens link to each other in-file.

## Fidelity

**High-fidelity.** Colours, type, spacing, states and copy are final. Interactions that are wired in the prototypes (tabs, overlays, drag-to-resize rails, graph zoom/pan, context menu, modals) show intended behaviour and should be reproduced.

## Design systems and theming

Two bound design systems: **Nocturne** = dark theme, **Organic** = light theme. Each file has a dark and `Light` twin. Token files are at `_ds/nocturne-…/styles.css` and `_ds/organic-…/styles.css`; every colour in the mockups is a `var(--color-*)` from those sheets, so implement theming as a single token swap.

Ramps: each role (`neutral`, `accent`, `accent-2`) has 100–900 steps. **The light theme is the dark theme with ramp steps mirrored** (100↔900, 200↔800, …, 500 stays). Scrim: `rgba(0,0,0,.55)` dark / `rgba(0,0,0,.25)` light.

Key tokens:

| Role | Dark (Nocturne) | Light (Organic) |
|---|---|---|
| `--color-bg` | #161826 | #f5ead8 |
| `--color-surface` | slightly lifted neutral | slightly lifted cream |
| `--color-text` | #e9e9ed | #201e1d |
| `--color-accent` | #9184d9 (blurple) | #c67139 (terracotta) |
| `--color-accent-2` | (same as accent) | #7a8a5e (sage) |
| `--color-divider` | neutral-800 | neutral-200 |
| `--radius-sm/md/lg` | 6 / 8 / 12 px | 12 / 16 / 20 px |
| `--shadow-sm/md/lg` | from token sheet | from token sheet |

**Typography (overrides both systems' defaults — do not use Inter, Caprasimo or Figtree):**
- UI, headings, body: **Liberation Serif** (mockups load Google's metric-identical **Tinos**; ship Liberation Serif, SIL OFL). Stack: `'Tinos','Liberation Serif','Times New Roman',serif`. Heading weight 500, never bolder.
- Script text, sluglines, monospace data: **Courier Prime** (SIL OFL). Stack `'Courier Prime',Courier,monospace`.
- Short technical labels (dialect names, shortcuts, paths): `ui-monospace, Menlo, monospace`.

Sizes used: 11 / 11.5 / 12 / 12.5 / 13 / 13.5 / 14 / 16 px UI; 28 px stat numerals; kicker labels 12 px, `letter-spacing:.09em`, uppercase, `--color-neutral-500`.

**Icons:** only real open-source icon sets — Lucide (24-grid, stroke 2, round caps) and Phosphor (256-grid, filled). Never hand-drawn glyphs. Every icon-only button has `aria-label` and `title`.

**Rules that fade:** dividers between major regions use `linear-gradient(to right, transparent, var(--color-divider) 48px, var(--color-divider) calc(100% - 48px), transparent)` (Nocturne convention; also used in light).

## Global chrome (desktop)

- **Title bar** 44 px, `--color-surface`, bottom `1px var(--color-divider)`. Left: three 11 px decorative dots (`--color-neutral-800`), wordmark `Écrit` + accent full stop (16 px, 500). Then context (project · author, 13 px neutral-500). Centre: phase tabs (Editor only). Right: `⌘K` chip, save indicator (8 px dot `--color-accent-2-500` with `0 0 8px` glow).
- **Home button** fixed bottom-right, 34×34, `--radius-sm`, Lucide `house`, `--color-surface` + `1px --color-neutral-800`; hover accent border. Links to Dashboard. (Modelled on DaVinci Resolve's project-manager button.)
- **Status bar** (Editor) 28 px, `--color-surface`, top divider, 12 px neutral-500, `white-space:nowrap`. Left → right: `Page 34 of 112` · current slugline (Courier Prime, `flex:1 1 0; min-width:0; text-overflow:ellipsis`) · daily words `1,842 / 2,500 today` with 60×3 px bar · sprint `⏱ 14:22` (accent-300) · `typewriter` · right toolbar (7 icon buttons 22×22, 14 px icons: Find, Statistics, Compare drafts, Reading mode, Modules, Shortcuts, Theme) · 1×14 divider · dialect label `fountain/core` · home button.
- `.btn` everywhere: `white-space:nowrap`. Primary = accent outline (dark) / accent fill (light) — comes from the token sheet.
- Focus: `:focus-visible { outline:2px solid var(--color-accent); outline-offset:2px }`.

---

## Screen 1 — Dashboard (`Ecrit Dashboard.dc.html`)

**Purpose:** land, resume writing, or start/import a project. Also hosts Settings.

**Layout:** column; content `max-width:1060px`, `padding:44px`, centred.

1. **Hero row** — grid `1.6fr 1fr`, gap 22.
   - **Continue writing card** (`--color-surface`, `--radius-lg`, `1px neutral-800`, `padding:28px 30px`, subtle accent radial tint). Kicker `CONTINUE WRITING`. Title 26 px 500 ("Saltwater"). Meta line: format tag `.tag-neutral`, `p. 34 · Act Two`, `edited 2h ago`, sync state. Fountain excerpt in Courier Prime 13 px, 6 lines, faded bottom. Primary button `Open`.
   - **Act indicator** is derived from act-break nodes in the Outline graph (Fountain `#` sections); no progress bar — planned length is unknowable mid-draft. If no act breaks exist, show pages only.
   - Right stack: `New project` (`.btn-primary`, `height:44px; padding:0 16px`) and `Import script` (`.btn-secondary`, same size) side by side; below, **This week** card: 4 numbers (`words`, `sessions`, `pages`, `best day`) 20 px monospace, 12 px labels.
2. **Projects grid** — 3 columns, gap 16. Card `--radius-md`, `padding:16px 18px`, hover: border accent-700. Top: format `.tag-neutral`. Title 15 px 500. Subtitle 12.5 neutral-500. Bottom row: `edited 3d ago` left; **sync indicator** right on the same line — Lucide `git-branch` 12 px + one word: `synced` (accent-300) or `local` (neutral-500, dashed-style icon). Clicking either opens Settings → Sync & backup. One word only so it never wraps.
3. **Quick-start** — row of format links (`Standard screenplay · BBC Scene Style · Full script (comic) · Audio drama · Stage play`), 13 px accent-300.

**Settings modal** (gear in title bar, or any sync indicator): 880×600, `--radius-lg`, `--shadow-lg`, scrim. Left rail 190 px with tabs `General · Editor · Formats · Modules · Sync & backup` (13.5 px, active = accent-900 tint + accent-200 text on dark). Content scrolls; each page has `h5` title + ✕ close; sections are kicker + fields, `max-width:560–600px`. Fields use `.field`, `.input`, `.seg` with `role=radiogroup`.

- **General:** Theme seg (Light / Dark / System); Language select; Default project folder (monospace input + `Change…`); checkboxes: reopen last project, auto-snapshot every N minutes (inline 52 px number), show daily target; **Author defaults** (Name, Email, Representation/contact block textarea — prefills wizard and cover page); Updates row + auto-install.
- **Editor:** Script font select (Courier Prime / Courier Screenplay / Courier New); editing size; Fountain markup seg (Shown / Live-styled / Hidden) with note "Printed output always uses the format's own font"; Behaviour checkboxes (typewriter scrolling, autocomplete names/sluglines, smart quotes, focus mode, page breaks); Rails seg (Left / Right / Hidden) + remember widths; Proofreading: dictionary select, treat character names as correct, personal dictionary `Edit…`.
- **Formats:** Starting format select + Paper seg (US Letter / A4 / By format); **Installed formats table** — grid `1fr 150px 90px 60px`, header 11.5 px uppercase; rows: name, dialect (monospace), paper, `built in` tag or `Edit` link; 19 built in, 2 custom shown (`Image Comics House`, `Netflix Delivery Spec`). Buttons `New format from…`, `Import format file`, link `Browse community formats →`. Note: a format is a small plain-text file. Delivery checkboxes: embed fonts, cover page by default, scene numbers.
- **Modules:** Installed list — each row `1px neutral-800`, `--radius-md`, name 14 px, meta 12.5 (description · version · source), `Settings` link, 34×20 toggle (track accent-700 / knob accent-200 when on; neutral-800 / neutral-500 when off; whole row 70 % opacity when off). Update banner (accent-900 tint, accent-800 border) with `What's new` + `Update`. Developer: modules folder + "load unpacked" checkbox + note that modules can add rails, exports, Fountain elements and node types but never change how the core saves text.
- **Sync & backup:** Provider cards GitHub (connected, `@adareyes`, `Disconnect`), GitLab (`Sign in`), Codeberg / self-hosted (`Add remote…`). Note: "Connecting opens the provider's own sign-in page in your browser." **Project repositories** table: project, repo path (monospace), last sync, `Change` / `Publish`. Local git is always on; remotes are optional.

---

## Screen 2 — New Project wizard (`Ecrit New Project.dc.html`)

**Purpose:** pick medium → format, name it, create. Single smart screen, no steps.

**Layout:** grid `240px 1fr 380px`, full height under title bar.

- **Left — media list.** Six items: Feature Film (4), Television (4), Audio & Radio (3), Comics & Graphic Novels (4), Stage (2), Interactive (2). Row: 6 px dot, name 14 px, count 12 px neutral-500. Active: accent-900 tint, accent dot.
- **Centre — format cards.** 2-col grid, gap 12. Card `padding:16px 18px`, name 15 px 500, description 13 px neutral-400, lineage 12 px neutral-500. Active: accent tint + accent-700 border.
- **Right — preview & setup.** Live sample in Courier Prime 12.5 px showing the chosen format's conventions (screenplay, panel/caption for comics, cue numbers for radio, stage directions). Comic formats add a serif/sans seg. Fields: Title, Author (prefilled from Settings), Paper (auto: Letter or A4 by format, editable). `Create project` primary + `Cancel` ghost. **No mention of dialects or what a format "compiles to" — writers don't need it here.**

Formats (name → dialect id → paper):

Feature Film: Standard Screenplay `fountain/core` Letter · Shooting Script `fountain+shooting` Letter · Classic Studio 1930s–50s `fountain+studio47` Letter · European A4 `fountain+a4` A4
Television: US Single-Camera Drama `fountain/core` Letter · US Multi-Camera Sitcom `fountain+multicam` Letter · BBC Screenplay `fountain+bbc-screen` A4 · BBC Scene Style `fountain+bbc-scene` A4
Audio: BBC Radio Scene Style `fountain+radio-scene` A4 · BBC Radio Cue Style `fountain+radio-cue` A4 · US Audio Drama `fountain+audio-us` Letter
Comics: Full Script — DC House `fountain+comic-full` · Marvel Method `fountain+comic-plot` · Panel-per-line `fountain+comic-lean` · Graphic Novel `fountain+comic-gn` (all Letter)
Stage: US Stage Play `fountain+stage-us` Letter · UK Stage Play `fountain+stage-uk` A4
Interactive: Branching Dialogue `fountain+branch` · Barks & Systemic VO `fountain+barks`

---

## Screen 3 — Import (`Ecrit Import.dc.html`)

**Purpose:** bring an existing script in.

**Layout:** grid `1fr 380px`. Left `padding:40px 44px`, `max-width:640px`: drop zone (2 px dashed accent-700, `--radius-lg`, 44 px padding, Phosphor `file` icon, "Drop a file here, or click to browse", accepted `.pdf · .fdx · .fountain · .txt · .rtf · .odt · .highland · .celtx`); "or" divider; `Paste Fountain text` / `Paste a URL`; **Import from cloud** 3×2 grid: Google Drive, iCloud, Dropbox, OneDrive, GitHub repo, Other… (ghost buttons, `1px neutral-800`, icon over 12.5 px label).
Right rail (surface-tinted, left divider): "PDF import" note in plain language (no mention of parsing/geometry), sample result showing real script lines with uncertain lines highlighted accent 16 %, "click one to tell it what it is", supported-formats list (each → Fountain).

---

## Screen 4 — Editor (`Ecrit Editor.dc.html`)

**Phase tabs** centred in title bar: `Plan · Outline · Manuscript · Proofread · Deliver`. 13 px; active: accent-200 text + 2 px accent underline; hover neutral-200. `⌘]` / `⌘[` cycle.

**Rails** are resizable: 5 px grab strip on the inner edge (`cursor:col-resize`), hover shows accent-700 line; widths persisted per project. Defaults / min / max: Plan left 216 / 150 / 380; Manuscript left 216, right 264 (min 200, max 420); Outline inspector 300 / 240 / 520; Proofread right 300; Deliver right 360 / 280 / 520. Rail side (left/right) is a setting.

### 4a Plan
Left rail: documents — Logline, Synopsis, One-page pitch, Treatment, `+ New document`. Centre: prose editor `max-width:620px`, Liberation Serif 16 px / 1.7, `Draft` label, blinking cursor. Plain rich text; not Fountain.

### 4b Outline (graph corkboard)
Whole area is a **zoomable, pannable node graph** — the only outline view (no list). Dot-grid background (22 px, neutral-800 dots). Toolbar top-left: layout `⇢` / `⇣` (horizontal / vertical), zoom `−  100 %  +`, `Fit`. Zoom: wheel / two-finger scroll, 50–160 %, anchored at cursor. Pan: click-drag empty canvas (`grab` → `grabbing`). Graph is centred on load.

**Node palette:** `+ Add node` pill top-right expands to a tray: Act break, Scene, Transition, Note, Section; drag from tray onto canvas. Dropping between two connected nodes splices it in (connectors re-route). **Right-click** anywhere: context menu (`--color-surface`, `--shadow-lg`, 13 px) — Add scene here, Add act break, Add transition, Add note, ─, Align horizontally, Align vertically, Distribute evenly, Fit to view.

Node kinds (all Courier Prime):
- **Act break** 220 px, accent-900 tint, accent-700 border, `#` label — Fountain `# ACT TWO`.
- **Scene** 190×92, surface, `1px neutral-800`, number + slugline 12 px 700, synopsis 11.5 px neutral-400 2-line clamp, 3 px thread stripe bottom-left; selected: accent tint + accent border.
- **Transition** pill 110×36 — Fountain `CUT TO:`.
- **Note** 160 px, dashed border, italic — Fountain `[[note]]`.
- **Section** — Fountain `## sequence`.
Ports: 9 px circles at right/left (horizontal) or bottom/top (vertical). Connectors: 1.5 px neutral-600 bezier, accent when selected.

**Inspector (right rail, "game-engine style"):** kicker with node type, then every field of the selected node editable: Slugline, Synopsis, Thread (colour select), Time/Location, Characters (tags), **In the manuscript** — a full Courier Prime editor of that node's script text (the whole script is writable from the graph). Footer: `Open in Manuscript`.

**Two-way sync:** graph ⇄ manuscript. Manuscript edits re-parse into nodes; graph edits (order, act breaks, transitions, notes, section headers) write back as the matching Fountain elements. Writers may work entirely linearly, entirely non-linearly, or switch.

### 4c Manuscript
Three columns: left scene navigator (rail), centre page, right character rail.
- **Left:** scene list (number, slugline Courier Prime 12 px, page), current highlighted; act group headers.
- **Centre:** page `max-width:680px`, surface card `--shadow-md`, Courier Prime 15 px / 1.6, standard indents (character centred, dialogue 2.5″ equivalent, parenthetical). Live-styled Fountain (markup hidden but each paragraph is typed; Tab cycles type). Typewriter scrolling keeps caret centred. Scene-heading autocompletion. Inline `[[notes]]` shown as accent-900 chips. Alternates (`⌘⇧A`) stack under a line as ghost variants. Page break shown as fading rule + page number.
- **Right — Characters rail:** seg `In scene` / `All`. Card per character: 28 px initial circle, name 13 px, line count, `Open sheet` on hover. `+ New character`.

**Character sheet modal** (760 wide, 86 vh): header name + role tag; grid `1fr 300px`. Left: Name, Age, Pronouns, Occupation, Wants / Needs, Voice notes, Arc; **Scenes with** (auto counts from script — `MARCUS 14 scenes` …); **Relationships** textarea. Right: **Moodboard** 2×3 drop tiles (image-slot), **Notes** textarea. Footer `Done`.

### 4d Proofread
Centre: the same page, read-only styling, spelling/consistency marks (wavy underline accent-2 for spelling, dotted for continuity: a character named two ways, a slugline that changes time within a scene). Right rail: issues list grouped Spelling / Continuity / Style, each row → jumps. Top: `Read aloud` (system TTS), `Reading mode`. No AI.

### 4e Deliver
Centre: paginated **print preview** — pages as cards (Letter/A4 per format) with correct fonts and margins, page thumbnails strip below, `Print preview` full-screen button. Right rail (360): **Cover page** editor — Title, Byline (`Written by`), Based on (optional), Draft/date, **Contact block** textarea, **Copyright / notice** textarea, `Show on cover` checkboxes; values prefilled from wizard + Settings author defaults, fully editable. Options: scene numbers, revision colour (WGA set), watermark. **Export**: `Export PDF` primary, `Export ODT`, `Fountain (.fountain)`, filenames preview in monospace. **Save exports to** tags: This computer / Google Drive / Dropbox / OneDrive / Nextcloud. **Whole project**: `Export project bundle .zip` and `Import project… .zip / folder`, note "One zip for two jobs: import it on another machine and keep writing, or drop it on any drive as an offline backup. Plain files inside."

### Overlays (any phase, status-bar toolbar)
- **Find & Replace** (`⌘F`) — anchored top-right 420 px panel, not modal. Find / Replace inputs; **Scope** tags: Everywhere · Dialogue only · Action only · Character names · Sluglines; Case / Whole word / Regex; `14 matches` · Prev · Next · Replace · All.
- **Statistics** — 780 px modal: pages, words, scenes, characters (28 px numerals); **Dialogue balance** bars per character (%); **Scene length** bar chart per scene; content breakdown.
- **Compare drafts** — modal, two snapshot selects, side-by-side or inline diff with additions (accent-2 tint) and deletions (struck, neutral).
- **Module gallery** — modal grid of community modules (name, blurb, version, author, `Install`), search, installed tab. Same rows as Settings › Modules.
- **Reading mode** (`⌘⇧R`) — hides all chrome, script centred, `Esc` to exit.
- **Keyboard shortcuts** — 620 px modal, two columns Navigation / Writing (⌘K, ⌘F, ⌘G, ⌘], ⌘⇧R; Tab, ⌘⏎, ⌘⇧A, ⌘S, ⌘⇧X, ⌘⇧D).
- **Theme toggle** (`⌘⇧D`) — swaps token sheet.
- **Snapshots / history** (Manuscript header: `Snapshot`, `History`) — each snapshot is a git commit; History lists them with restore.
- **Scratchpad** (`⌘⇧X` cuts to it) — right-rail tab holding cut text.
- **Sprint timer** — click status-bar timer to start 15/25/45 min.

---

## Screen 5 — Android (`Ecrit Mobile.dc.html`)

Four phones in `android-frame.jsx`. Bottom nav (Lucide): Projects, Write, Outline, Cast. Same tokens and fonts; 44 px minimum targets; `--radius-lg` cards.
1. **Projects** — recent list with sync word, `+` FAB (accent).
2. **Write** — full-bleed Courier Prime page, floating paragraph-type chips above the keyboard (Scene · Action · Character · Dialogue · Paren · Transition), page/scene in a thin top strip.
3. **Outline** — the graph in vertical layout, pinch to zoom, tap node → bottom-sheet inspector.
4. **Cast** — character cards; tap → sheet with the same fields as desktop, moodboard as horizontal scroller.

---

## Plan phase additions

- **Logline builder** — madlibs-style: pick a shape (`When … a … must … before … or else`, `In a world where …`, etc.), fill five labelled slots (inciting incident / protagonist + flaw / goal / stakes / what's lost), each with a hint. `Edit as free text`, `Shuffle a variant`. Result feeds cover page and pitch.
- **Structure templates** — Freeform, Three acts, Save the Cat (15), Hero's Journey (12), Story Circle (8), Eight sequences, TV four-act + teaser, Kishōtenketsu. Picking one adds beat markers to the Outline graph and matching `#`/`##` section headers in the Manuscript; each beat has a one-line synopsis input, page target and placed-scene reference. Dot = placed (accent) / not yet (neutral-700). Swap or remove any time — scenes stay.
- **Series bible** (series projects only) — premise, tone & rules, season arc; episode list with add; shared cast tags and recurring locations (derived from sluglines). Renaming here renames everywhere.

## Proofread additions

- **Revisions** — WGA colour list (White, Blue, Pink, Yellow, Green, Goldenrod, Buff, Salmon, Cherry). `Lock pages` marks the current text; later edits get `*` in the margin and print on the next colour. `Next revision` advances.
- **Scene numbers** — `Lock numbers` / `Renumber`; inserted scenes get A-numbers (12A), omitted scenes keep a struck-through number.

## Deliver additions

- **Production reports** — Scene, Cast, Location, Day/Night, Sides (scenes for one actor). Generated from the script; export PDF or print.
- **Share for review** — read-only browser link, reader highlights and margin notes return to the Proofread rail; watermarked with recipient name, 14-day expiry; list of active/expired links.
- **Contest presets** — Nicholl, BBC Writersroom, Austin, PAGE, BlueCat: strips name, applies title-page rules, exports.

## Series projects

Wizard: `Project kind` seg — Single script / Series. Dashboard card shows `Series · 3 episodes · format`. Editor title bar gets an episode switcher pill (`E1 Spring Tide ▾`) opening a listbox: episodes with scene/page/draft meta, `＋ New episode`, `Series bible…`. Cast, locations and bible are shared; each episode has its own graph, manuscript, revisions and exports.

## Mobile type

All text inside phone frames ≥ 16 px (body 18 px, headings 24 px); weight 500 for UI text. Light mobile overrides Organic's ground to `#faf6f0` / surface `#f2ece3` / text `#0f0e0d` with a darkened neutral ramp for contrast.

## Interactions summary

| Trigger | Result |
|---|---|
| Phase tab / `⌘]` `⌘[` | switch phase; rails keep widths |
| Drag rail edge | resize within min/max, content reflows |
| Wheel / two-finger on graph | zoom 50–160 % around cursor |
| Drag empty graph | pan |
| Drag from palette / right-click → add | new node; splice if dropped on a connector |
| Select node | inspector shows all fields; edits write Fountain |
| Sync indicator (dashboard) | Settings › Sync & backup |
| Gear | Settings modal, last tab remembered |
| Status-bar icons | overlays above |
| Home button | Dashboard |
| Provider `Sign in` | system browser OAuth, return with token |

Transitions: overlays fade/scale 120 ms ease-out; tab underline slides 160 ms; rail resize instant; graph zoom 80 ms.

## State

Per app: theme, language, author defaults, editor prefs, connected providers. Per project: format id, paper, rail widths, current phase, last scene, snapshots (git), remote, cover-page fields, characters, plan docs, graph positions (persisted in a sidecar JSON; the script itself stays pure Fountain + dialect extensions).

## Assets

- Fonts: Courier Prime, Liberation Serif (both SIL OFL) — bundle with the app.
- Icons: Lucide, Phosphor.
- `android-frame.jsx` — mock device frame only, not shipped.
- No photographs; moodboard tiles are user uploads.

## Files

| Screen | Dark | Light |
|---|---|---|
| Dashboard + Settings | `Ecrit Dashboard.dc.html` | `Ecrit Dashboard Light.dc.html` |
| New Project wizard | `Ecrit New Project.dc.html` | `Ecrit New Project Light.dc.html` |
| Import | `Ecrit Import.dc.html` | `Ecrit Import Light.dc.html` |
| Editor (5 phases + overlays) | `Ecrit Editor.dc.html` | `Ecrit Editor Light.dc.html` |
| Android | `Ecrit Mobile.dc.html` | `Ecrit Mobile Light.dc.html` |

Support: `support.js`, `android-frame.jsx`, `_ds/nocturne-…/`, `_ds/organic-…/` (token sheets + component CSS).
