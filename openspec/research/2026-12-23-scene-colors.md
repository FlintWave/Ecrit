# Research: scene colors, collapsible scenes, and Fade In

Gathered 2026-12-23 from source code, public sample files and the makers' own pages. Not checked by a
second reviewer.

## How other apps store a scene's color

| App | How | Meaning of the color stored? |
|---|---|---|
| **Beat** (free, Mac, Fountain) | A note on the scene heading: `EXT. BEACH - NIGHT [[COLOR RED]]`, or just `[[red]]`. Seen in its sample files `Outlining.fountain` and `Big-Fish.fountain` and in its code (`BeatNoteData.m`) | No |
| **Final Draft** (.fdx) | `<SceneProperties Color="#RRRRGGGGBBBB" Title="...">` on the scene heading. Seen in several public .fdx files. Beat's importer turns the Final Draft palette into color names (`FDXElement.m`) | No |
| **Fade In** (.fadein) | A zipped XML file in the Open Screenplay Format. Its settings include `index_cards_use_colors`. The public sample has no colored scene, so the exact field is unconfirmed | Not seen |

All three hold one color per scene. Beat's color names include red, orange, yellow, green, teal, blue,
purple, pink and gray. Beat ignores the case of the word.

Sources: https://github.com/lmparppei/Beat (commit 239a783), https://github.com/rsdoiel/osf (sample-01.fadein),
GitHub code search for `SceneProperties Color`.

## Fade In

From https://www.fadeinpro.com (feature page and Linux screenshot, read 2026-12-23):

- Runs on Mac, Windows and Linux. A log on the owner's computer shows version 5.0.11, last started 17 June 2026.
- "You can organize it and color-code it however you like, marking significant sequences, plot points,
  themes, characters, and other story elements."
- The Navigator is a side list with scene heading, page, length, one-line summary and a color square. Scenes can
  be put in folders to make nested sequences.
- Dialogue Tuner shows every line one character speaks, in one place.
- The Linux screenshot shows an old-style menu bar, a row of small icons, and format, characters,
  locations and navigator panels all open at once.
- Reviews split on looks. The most repeated complaint is weak index cards: they come from existing scene
  headings, so a story cannot be planned before it is written. Those reviews are mostly old.

## For the design

- Write colors in Beat's form inside the Fountain file. Write the Final Draft field when exporting .fdx.
- Keep the meanings in the project and as one readable note in the script, because no other app has a
  place for them.
- Test what Fade In keeps when it opens our Fountain and .fdx files. Untested so far.
- Consider a view of all of one character's lines later.
