# The history of a project, format 1

Écrit keeps every edit of a project. This describes how, so that a history can be read without Écrit and by every later
version of it. What is written here does not change any more. A change that an older reader must not overlook gets a new
format number. Fields that a reader does not know are ignored.

## The folder

| File | What it is |
|---|---|
| `history-3.db` | The history, an SQLite database. The one with the highest number counts. The number goes up when a new file takes the place of the old one: after erasing, or after trouble with the disk |
| `history-3.db-wal` | Belongs to it. The newest edits may be only in here. Never move or copy one without the other |
| `second-copy.db` | A copy from when the project was last closed |
| `set-aside-20261224T153012Z-history-2.db` | An earlier file that had a fault. It is kept until its edits have been taken over |
| `flushed` | One line of text: which file, the number of the last edit that was flushed to the disk, and a checksum |
| `*.new` | The rest of something that was interrupted. It can be deleted |

While Écrit has a project open, no other program can read its history.

## What every row has

- **`crc`**, a CRC-32 (the one of zip and PNG) over all columns before it, in their order. Each column is followed by one line
  feed. Whole numbers are written in decimal, blobs as they are, and `NULL` as nothing.
- **IDs** of paragraphs, drafts, sessions and projects are random: 32 lowercase hexadecimal characters.
- **Times** are milliseconds since 1970 in UTC, by the clock of the computer. That clock can be set back. The order of edits is
  the order of their numbers.
- **Packed data** is a zstd frame with a checksum. `zstd -d` reads it.

`PRAGMA user_version` is 1, and `PRAGMA application_id` is `0x45637274` ("Ecrt").

## `meta`: about the file

`key`, `value`, `crc`

| Key | Value |
|---|---|
| `format` | `1` |
| `project` | The ID of the project, or nothing |
| `made` | Why the file was begun: `new`, `trouble` or `erased` |
| `follows` | The number of the file whose place it took, or nothing |
| `takes_over` | Only after trouble, and only until it is done: the edits before this number are still to be taken over from the file that was set aside |

## `records`: edits, one in a row

`id`, `format`, `session`, `seq`, `at_ms`, `draft`, `base`, `origin`, `step_session`, `step`, `edit`, `crc`

| Column | Meaning |
|---|---|
| `id` | The number of the edit, from 1, one more for each edit as long as the project exists. A number is missing only where edits were lost. The next full copy then has `starts` = 1 |
| `format` | 1 |
| `session` | The sitting in which it was made: from opening the project to closing it |
| `seq` | Its number in that session, from 0 |
| `at_ms` | When it was made |
| `draft` | The draft it changed. Everything in the row is about this draft |
| `base` | The version of the draft before it. Each command makes one new version, so the next edit of the draft has `base` + the number of commands |
| `origin` | What it came from: `typing`, `paste`, `drop`, `input_method`, `menu`, `story_map`, `outside_file`, `restore`, `dictation`, `co_writer`, `undo` or `redo` |
| `step_session`, `step` | The undo step it belongs to: the session that made the step, and the number of the step in it, from 0. Edits that follow each other and name the same step are taken back together. `undo` and `redo` name the step that they take back or repeat, which may be of an earlier session. Both columns are `NULL` for an edit that belongs to no step, because it was not the writer's own |
| `edit` | The edit, as JSON |

### The JSON of an edit

```json
{"before": ["8c1f…", 5], "after": ["8c1f…", 6], "commands": [{"insert_text": {"at": ["8c1f…", 5], "text": "a"}}]}
```

- A **place** is `[paragraph, position]`. A position is a number of Unicode code points from the start of the paragraph.
- **`before`** and **`after`** say what was selected before and after the edit: a place, or `{"anchor": place, "cursor": place}`
  when something was selected.
- **`commands`** are applied one after another. Each is an object with one key:

| Command | Fields | What it does |
|---|---|---|
| `insert_text` | `at`: place, `text` | Puts text in |
| `delete_text` | `paragraph`, `start`, `end` | Takes out the code points from `start` up to but not including `end` |
| `split` | `at`: place, `new_id`, `new_kind` | Moves the text behind the place into a new paragraph right below |
| `join` | `first`, `second` | Adds the text of the second to the first, which stands right above it. The second is gone |
| `change_kind` | `paragraph`, `kind` | |
| `insert_paragraphs` | `after`: ID or `null`, `paragraphs`: list of `{"id", "kind", "text"}` | Puts paragraphs right below another, or at the start of the script |
| `delete_paragraphs` | `ids` | Takes out paragraphs that stand next to each other, named from the top down |
| `move_paragraphs` | `ids`, `after`: ID or `null` | Moves paragraphs that stand next to each other to right below another, or to the start |

- **Kinds** are `scene_heading`, `action`, `character`, `dialogue`, `parenthetical`, `transition`, `lyric`, `centered`, `synopsis`,
  `note`, `page_break`, `cut_text`, `comic_page`, `comic_panel`, and `section_0` to `section_255`.
- **Text** may hold `\n`, a line break inside the paragraph, and tabs. It holds no other control characters, no U+2028, U+2029,
  U+FEFF, U+200B, U+2060, U+202A to U+202E, U+FDD0 or U+FDD1.

## `packs`: the edits of closed sessions

`first_id`, `last_id`, `session`, `first_ms`, `last_ms`, `data`, `crc`

`data` is packed. Inside is one JSON object in each line, for the edits from `first_id` to `last_id` in their order:

```json
{"id": 1, "format": 1, "session": "…", "seq": 0, "at_ms": 1798123456789, "draft": "…", "base": 0, "origin": "typing", "step": ["…", 0], "edit": {…}}
```

The fields are the columns of `records`. `step` holds `step_session` and `step`, or is `null`. A long session is in several packs.
An edit is either in `records` or in one pack.

## `copies`: full scripts

`after_id`, `draft`, `at_ms`, `starts`, `data`, `crc`

The draft as it was after the edit `after_id`, and before the next one. To get the script after any edit, take the last copy
before it and apply the edits of that draft that follow.

`starts` is 1 where the history begins anew: at its first copy, after erasing, and after trouble. Edits with lower numbers do not
lead to such a copy. Otherwise it is 0.

`data` is packed JSON:

```json
{"format": 1, "draft": "…", "version": 1234, "paragraphs": [{"id": "…", "kind": "scene_heading", "text": "INT. LIGHTHOUSE - NIGHT"}, …]}
```

`version` is the `base` of the next edit of the draft.

## `files`: script files on the disk

`id`, `draft`, `sha256`, `size`, `at_ms`, `state`, `after_id`, `saves`, `data`, `crc`

Every script file that Écrit has written, read or combined, so that a file can be recognized later.

| Column | Meaning |
|---|---|
| `id` | From 1, in the order in which it happened |
| `draft` | The draft the file belongs to |
| `sha256`, `size` | Of the whole file. The hash is a blob of 32 bytes |
| `at_ms` | When it happened. A finished save keeps the time when it was started |
| `state` | `started`: Écrit was about to write it. `finished`: it was written. `read`: it was found on the disk and opened. `combined`: it was found and its changes were taken in |
| `after_id` | The number of the last edit that is in the file |
| `saves` | JSON: an object with the save counts of other computers. So far always `{}` |
| `data` | `NULL` when the script in the file is the draft exactly as it was after that edit. Otherwise a full copy, packed as in `copies` |

After erasing, rows from before the chosen point have no `data` any more, and the edit they name is gone. Only that the file was
known is left.
