# The history of a project, format 1

Écrit keeps every edit of a project. This describes how, so that a history can be read without Écrit and by every later
version of it. A project consists of **parts**: any number of drafts and plan documents, and the project itself, which has fields
and no paragraphs. Format 1 is not final until the first version of Écrit is given to writers. From then on, what is written here does
not change any more, and a change that an older reader must not overlook gets a new format number. Fields that a reader does not know
are ignored.

## Reading a project without Écrit

1. Close Écrit and copy the whole folder. Work with the copy. Of `history-1.db`, `history-2.db` and so on take the one with the
   highest number, and keep the file beside it that ends in `-wal`.
2. Open it with any SQLite. In `points`, find the row with the highest `after_id` that is not above the edit you want. Its `data`,
   unpacked with `zstd -d`, has the fields of the project itself and a list of all documents with their versions at that point.
3. For each of them, find the row in `copies` with its `part` and the highest `after_id` that is not above that of the point. Its
   `version` has to be the one in the list. Its `data`, unpacked in the same way, is the document at that point. Two things have to hold.
   No point with 1 in `starts` may lie between the copy and the point: the history began anew there, and what was before it can have the same
   version and other words. And `lost_copies` in `meta` must not say that a later copy of this document is gone. If a copy is missing or
   damaged, take an earlier point back to the last one with 1 in `starts`, and compare what comes of it with the list of the later
   one: a document that is at another version there is not what it was.
4. Apply the edits with higher numbers in the order of their numbers, each to the part that it names. They are in `records`, and older
   ones in `packs`. The `base` of each has to be the version that this part has reached so far. If it is not, an edit of this part is
   missing before it, and all later ones of the same part are to be left out as well. The other parts are not touched by that. An edit
   that changes several parts consists of several records. If one of them is missing or cannot be applied, the others count all the same.
   What such an edit has taken out of one part may then be in none of them. So compare: `parts` in the edit says who else it was about.

## The folder

| File | What it is |
|---|---|
| `history-3.db` | The history, an SQLite database. The one with the highest number counts. The number goes up when a new file takes the place of the old one: after erasing, or after trouble with the disk |
| `history-3.db-wal` | Belongs to it. The newest edits may be only in here. Never move or copy one without the other |
| `second-copy.db` | A copy from when the project was last closed |
| `set-aside-20261224T153012Z-history-2.db` | An earlier file that had a fault, or was deleted while it was open and written once more, with the time in UTC when that was found. It may have a `-wal` file too. It is removed when all that is in it has been taken over. If anything in it could not be read, it stays until the history is erased. When something is missing, the second copy of that time stays under such a name too |
| `set-aside-20261224T153012Z-other-history-2.db` | A file of another history that stood in this folder: of another project, or of a copy of this one in which someone went on writing. Nothing is taken from it but edits that both have. It stays until the history is erased |
| `flushed` | How far the history was flushed to the disk |
| `open` | Always empty, and it stays when the project is closed. Écrit has a lock on it while somebody may write in the history. The lock only tells another Écrit whether waiting makes sense. A history without this file is whole |
| `history-2.db-wal` without `history-2.db` | The database is gone, and the newest edits of it may be only in here. If the database is put back, it is read with it. It is never used for another one, and stays until the history is erased |
| `*.new`, `*.new-wal`, `*.new-journal` | Something that was interrupted, such as `history-4.db.erasing.new`. Écrit finishes or removes it at the next opening. Until then, keep it: a `set-aside-….db.new` with a `-wal` file beside it is a whole file that only lacks its name, and so is a `history-4.db.new` with `takes_over` in `meta` |

While Écrit has a project open, no other program can read its history.

`flushed` holds one line, filled up with spaces to 99 characters before the line feed:

```
history 3 edit 48210 file 96 crc32 935d8646
```

That is the number of the history file, the number of the last edit and of the last row in `files` that were flushed, and the CRC-32
of the text before ` crc32 ` in hexadecimal. If the history ends before that edit, something was lost. The line itself is not
always flushed, so after a power cut it may name an older edit or be missing. A line that is more than 2^40 edits or rows ahead of the
history is damaged: a thousand edits a second take 35 years for that many.

## The tables

```sql
CREATE TABLE meta(
  key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL, crc INTEGER NOT NULL);
CREATE TABLE sessions(
  session TEXT PRIMARY KEY NOT NULL, app TEXT NOT NULL, opened_ms INTEGER NOT NULL,
  closed_ms INTEGER, crc INTEGER NOT NULL);
CREATE TABLE records(
  id INTEGER PRIMARY KEY, format INTEGER NOT NULL, session TEXT NOT NULL, seq INTEGER NOT NULL,
  rest INTEGER NOT NULL, at_ms INTEGER NOT NULL, part TEXT NOT NULL, base INTEGER NOT NULL,
  origin TEXT NOT NULL, step_session TEXT, step INTEGER, open TEXT, edit TEXT NOT NULL,
  crc INTEGER NOT NULL);
CREATE TABLE packs(
  first_id INTEGER PRIMARY KEY, last_id INTEGER NOT NULL, session TEXT NOT NULL,
  first_ms INTEGER NOT NULL, last_ms INTEGER NOT NULL, data BLOB NOT NULL, crc INTEGER NOT NULL);
CREATE TABLE points(
  after_id INTEGER PRIMARY KEY, at_ms INTEGER NOT NULL, open TEXT NOT NULL,
  starts INTEGER NOT NULL, data BLOB NOT NULL, crc INTEGER NOT NULL);
CREATE TABLE copies(
  part TEXT NOT NULL, after_id INTEGER NOT NULL, version INTEGER NOT NULL, at_ms INTEGER NOT NULL,
  data BLOB NOT NULL, crc INTEGER NOT NULL, PRIMARY KEY(part, after_id));
CREATE TABLE files(
  id INTEGER PRIMARY KEY, part TEXT, sha256 BLOB NOT NULL, size INTEGER NOT NULL,
  at_ms INTEGER NOT NULL, state TEXT NOT NULL, after_id INTEGER NOT NULL, saves TEXT NOT NULL,
  data BLOB, frame BLOB, crc INTEGER NOT NULL);
CREATE INDEX files_by_hash ON files(sha256);
```

`PRAGMA user_version` is 1, and `PRAGMA application_id` is `0x45637274` ("Ecrt").

- **IDs** of paragraphs, parts and sessions are random: 32 lowercase hexadecimal characters.
- **Times** are milliseconds since 1970 in UTC, by the clock of the computer. That clock can be set back. The order of edits is
  the order of their numbers.
- **Packed data** is one zstd frame with a checksum, or several that follow each other. `zstd -d` reads both.
- **`part`** is the part that a row is about: a draft, a plan document or the project itself. In `files` it is `NULL` for a file that
  holds none of them. Format 1 writes no such rows. Later formats may.

### Later formats

Rows of a later format can stand in a file of format 1. In `records` and in the lines of a pack `format` tells, and in packed JSON the
field `format`. All columns but `edit` keep their meaning. An app that does not know the format reads everything that does
not need those rows, and refuses the rest. While repairing it passes over them, and the file with them stays. When a later version of Écrit writes something that an older one must not overlook, it raises
`user_version` and the `format` in `meta`. An older one then refuses the whole file and changes nothing about it. If only
`user_version` is higher, it is damaged, and the file is repaired. If `meta` cannot be read at all, `user_version` alone decides.

### Checksums

`crc` is a CRC-32, the one of zip and PNG, over all columns before it, in their order. Each column is followed by one line feed. Whole
numbers are written in decimal, blobs as they are, and `NULL` as nothing. The checksum of an edit with these columns is `2988021780`,
in hexadecimal `b2199814`:

```
9
1
000000000000000000000000005e5510
4
0
1798126212009
000000000000000000000000000d4af7
17
typing
000000000000000000000000005e5510
2

{"before":["0000000000000000000000000000000a",1],"after":["0000000000000000000000000000000a",2],"commands":[{"insert_text":{"at":["0000000000000000000000000000000a",1],"text":"é"}}]}
```

The empty line is `open`, which is `NULL` here. The last line has its line feed too. The text is UTF-8, so `é` counts as two bytes. For
an edit without a step, the lines for `step_session` and `step` are empty as well.

### Bounds

A history can come from someone else, or be damaged. Whatever goes beyond these bounds was not written by Écrit, and is treated as
damage. So nothing in a file can decide how much memory it takes to read it, or keep a computer busy for ever. Each bound is one that
no writer reaches, however large the script is:

- **Numbers** of edits, versions, rows and sessions' edits are at most 9007199254740991 (2^53 - 1), and numbers of files at most
  999999999. *Why nobody gets there:* a thousand edits a second, day and night, take 285,000 years. A new file is begun only after
  trouble and after erasing. One every second would take 31 years. If somebody has made a file that has used the highest number, everything
  in it can be read, and nothing more can be written into it. Écrit says so and begins no other file because of that.
- **Packed data** unpacks to at most 16 MB (16 × 2^20 bytes), or to 16 times its own size if that is more. Data that would unpack to
  more than that gets an empty frame behind it that makes it large enough: `50 2a 4d 18`, the length of the rest in four bytes with the
  lowest first, and zeros. Every zstd passes over it. No frame needs a window of more than 8 MB (2^23 bytes). *Why nobody gets there:*
  the frame is added whenever it is needed, whatever the text is. Compression at level 3 uses a window of 2 MB.
- **All packed data** is at least a 32nd of what it unpacks to. If it would be smaller, the same empty frame comes behind it. Typing packs
  to a 20th or a 30th and a script to about a fifth, so ordinary data hardly changes. Whatever else than a pack is smaller is damaged: a
  project has many copies and points, and each of a few bytes could become 16 MB.
- **Edits that are read back together** hold at most 32 MB (32 × 2^20 bytes), or 32 times what they take on the disk if that is more.
  Each counts for 170 bytes and its text in `edit`. *Why nobody gets there:* its line in a pack is never shorter than that, because
  the names of the columns, two IDs and the punctuation take that much. A pack is at least a 32nd of its lines, and an edit
  outside of a pack takes as much on the disk as it counts for. So the sum over any number of edits stays within 32 times their size.
- **One edit** has no bound, neither for how many commands it has nor for how much work they are. Whoever reads it back should take care
  that the time for it grows with the size of the edit and of the script, and not with one times the other: a hundred thousand
  new paragraphs at a hundred thousand places are one edit that a writer can make.
- **A point** is looked up in at most 100 steps back, and behind the first of them at most 100,000 documents are looked up on the way. After that
  everything is gone through in one go. *Why nobody gets there:* the last point is good unless the file is damaged. And if it is, only the way
  changes in which the project is read, and nothing of it is refused.
- **Very many points** are no bound either, but they are only gone through when the file is damaged. Then each document that a point lists is
  looked up once each time. That takes at least two bytes in the packed list and half a microsecond on a good computer, so it grows with
  the size of the file and not faster. Whoever puts something right at a point should take care that this costs as much as what was
  wrong there, and not as much as the whole project each time.
- **Where the history begins anew** after trouble, and behind every gap, it is looked whether the edits before a point lead to it. Everything
  that the project was there is read for that, and if they do not, the point gets a copy of all of it. A few bytes can be a point, so this is
  done, from the last point to the first, until it was as much work as moving 8,000,000,000 bytes and 20,000 more for each byte of the file.
  Each paragraph counts for 5,000, each document for 50,000, each byte of text for 50, and the edits for what they are. The copies may
  take 64 MB (64 × 2^20 bytes) and 8 times the size of the file. *Why nobody gets there:* a point where the history begins anew has a copy of
  everything. The IDs in it are random, so each paragraph takes 16 bytes at the least, and they are worth 320,000. Behind a gap edits are
  missing, and undo ends at the last one of those, which comes first. If the others are not looked at, nobody misses anything.
- **One query** may take SQLite 20,000,000 steps, and 2 more for each byte of the file. *Why nobody gets there:* a query looks at every
  row a few times at most. For the shortest rows there are, looking through the whole structure takes less than a fifth of what the size
  of the file alone allows. The query for one row of `meta` may take 50,000 steps. It looks at every row there, and there
  are never more than some twenty, at a few steps each. How long a value is makes no difference to that.

How much work it is to go through many edits is no bound. In a paragraph as long as a novel every edit may move all of it. A point is
therefore made after 10,000 edits, in whichever parts, where one counts once more for every 800 bytes in it, or already after 500 when
going through them again would move more than 8,000,000,000 bytes. If there are more all the same, reading takes longer. It is done in
portions, and ends when nobody waits for it any more.

- **The database** consists of exactly the tables and the index above. There are no views, no triggers and no other tables, and the
  text of their SQL is the one above.
- **The files** in the folder are plain files. A link, a pipe or a folder with the name of one is not followed and not read.

## `meta`: about the file

| `key` | `value` |
|---|---|
| `format` | `1` |
| `number` | The number in the name of the file. In the second copy that is the file it was made from |
| `project` | The ID of the project itself as a part, or nothing while there is no project. A file in the folder with another ID is of another project, unless both have an edit with the same number, session and time |
| `made` | Why the file was begun: `new`, `trouble` or `erased` |
| `follows` | The number of the file whose place it took, or nothing. Another history that stands in the folder with a number that none of the files names is not part of this one |
| `takes_over` | Only after trouble, and only until it is done: the edits before this number are still to be taken over from the files that were set aside and from the second copy. `0` when all have come over and only the old files are still to be removed. This may be one more than the highest number of an edit |
| `clears` | Only after erasing, and only until it is done: the number of the file that was begun then. All files with lower numbers, and a second copy of one, still hold what was erased. They are to be removed, and nothing is taken from them any more |
| `clears_told` | Only together with `clears`, and with the same number, when an opening has told the writer that this erasing was finished. As long as a file cannot be removed, that is not said again |
| `first` | Only after erasing: the number of the first edit that has to be there. Those before it were erased. In a history from which nothing was ever erased, it is 1 |
| `lost` | Only when edits are missing for good: the first and last numbers of every gap, as in `12-15 700-700`. Any other number that is missing from the first edit on means damage. A number in here can still have a row: what is left of an edit of several parts of which other records are gone. That is no whole edit, but it still counts for the part it changes |
| `lost_files` | The same for rows in `files` |
| `lost_copies` | The same for points and full copies, as a JSON object (see below). The numbers are those of the edits after which there was one that is gone. If nobody knows when a copy was made, it is the number of the point that lists it. The project is still there if an earlier point and the edits since are |
| `keeps` | Only after trouble: the numbers of the files that stay although everything has been taken over from them, written as in `lost`. Something in them could not be read, or something is missing and one of them may have it. They go when the history is erased. `0` means that the second copy of that time stays too. If taking over fails twice because of what is in the files, what it failed on is left out, and all of them stay |
| `found` | What has come to light about the history and was not shown to the writer yet, as a JSON object |

An object in `found` with everything that can be in it. What was not found is left out:

`{"damaged":"A row is damaged.","lost":"12-15 700-700","lost_files":"4-4","lost_copies":{"points":"0-0 7-7","starts":"0-0","copies":{"00000000000000000000000000000003":"0-0 7-7"},"unknown":"9-9"},"older":["00000000000000000000000000000003","00000000000000000000000000000005"],"missing":["00000000000000000000000000000004"],"is_end_unknown":true,"erasing":"not_done"}`

`damaged` says what was wrong, in at most 500 characters. `lost`, `lost_files` and `lost_copies` are the part of the keys above that is
new. In `lost_copies`, `points` are points, `starts` are those of them where the history began anew, `copies` are the full copies of each
document, and `unknown` are copies of which nobody knows the document. `older` are the parts that are known to be older than they were, and `missing` those of which nothing could be read. `is_end_unknown` means that `flushed` was missing or damaged, so nobody knows whether something is missing at the end. `erasing`
says what became of erasing that was interrupted: `finished` or `not_done`.

## `sessions`: when the project was open

| Column | Meaning |
|---|---|
| `session` | The sitting: from opening the project to closing it |
| `app` | The version of Écrit |
| `opened_ms` | When it began |
| `closed_ms` | When it ended. `NULL` while it goes on, and for good when it ended in a crash |

## `records`: edits, one in a row

An edit that changes one part is one record. One that changes several is one record for each of them, with numbers that follow each other.
They are written together, in one transaction with a point right after them, so none of them is ever missing unless the file was damaged.
What such an edit has moved is therefore in the copies of the parts as well.

| Column | Meaning |
|---|---|
| `id` | The number of the record, from 1, one more for each as long as the project exists, whatever part it is of. After erasing, the numbers before that point are gone |
| `format` | 1 |
| `session` | The sitting in which it was made |
| `seq` | Its number in that session, from 0 |
| `rest` | How many records of the same edit follow. It is 0 for the last one, and for every edit that changes only one part |
| `at_ms` | When it was made |
| `part` | The part it changed. All commands in the row are about this part |
| `base` | The version of the part before it. Each command makes one new version, so the next edit of the part has `base` + the number of commands. For a part that is added it is 0, and its version is 1 then |
| `origin` | What it came from: `typing`, `paste`, `drop`, `input_method`, `menu`, `story_map`, `outside_file`, `restore`, `dictation`, `co_writer`, `undo` or `redo` |
| `step_session`, `step` | The undo step it belongs to: the session that made the step, and the number of the step in it, from 0. Edits that follow each other and name the same step are taken back together. `undo` and `redo` name the step that they take back or repeat, which may be of an earlier session. Both columns are `NULL` for an edit that belongs to no step, because it was not the writer's own |
| `open` | The draft that was open, or `NULL` if that is `part` itself. Undo and redo reach the open draft and everything that is no draft |
| `edit` | The edit, as JSON |

### The JSON of an edit

```json
{"before": ["8c1f…", 5], "after": ["8c1f…", 6], "commands": [{"insert_text": {"at": ["8c1f…", 5], "text": "a"}}]}
```

- A **place** is `[paragraph, position]`. A position is a number of Unicode code points from the start of the paragraph.
- **`before`** and **`after`** say what was selected before and after the edit: a place, or `{"anchor": place, "cursor": place}`
  when something was selected.
- **`before_in`** and **`after_in`** name the document that those are in. They are left out when it is the part of the record.
- **`parts`** is there only when the edit changes several parts: all of them, in the order of its records. So any one of the records says
  what the others changed, also when those are gone.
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
| `set_field` | `name`, `change` | Changes a field, such as a line of the title page |
| `add_part` | `type`, `fields`, `paragraphs`: list of `{"id", "kind", "text"}`, `copied_from`: ID or `null` | Adds the document that `part` names to the project. `type` is `"plan"` for a plan document and is left out for a draft. `fields` is a list of `{"name", "text"}`, and is left out when there are none. `copied_from` says which document it was made from |

- **`change`** is `{"set": text}` for a field that is there, `{"add": {"text", "after": name or null}}` for a new one right below another
  or at the top, or `"remove"`.
- **A field** has a name and a text. No two fields of a part have the same name, and capitals (A to Z) make no difference. A name
  is one line that is not empty and has no space or tab at its start or end. A colon can only be its first character, and then
  the field is one of Écrit's own and not on the title page. Those stand below all others. A change to one of them has no `step`, and `after`
  only ever names a field of the same sort, with `null` for the first of its sort.
- **Fields with a meaning:** `Title` is the title of a draft or a plan document. A plan document with the field `Deleted` was deleted by the
  writer and is not shown. Its text means nothing, and undo removes the field again. `Place` is a whole number: plan documents stand in the
  order of these, those without one last, and otherwise by ID. A new plan document is added with `Deleted`, and the edit after it, which is a
  step, removes that.
- **Kinds** are `scene_heading`, `action`, `character`, `dialogue`, `parenthetical`, `transition`, `lyric`, `centered`, `synopsis`,
  `note`, `page_break`, `cut_text`, `comic_page`, `comic_panel`, and `section_0` to `section_255`.
- **Text** may hold `\n`, a line break inside the paragraph, and tabs. It holds no other control characters, no U+2028, U+2029,
  U+FEFF, U+200B, U+2060, U+202A to U+202E, U+FDD0 or U+FDD1.

## `packs`: the edits of closed sessions, and very large ones

`data` holds the edits from `first_id` to `last_id` in their order, all of one session. `first_ms` and `last_ms` are the earliest and
the latest time among them. A record is either in `records` or in one pack. A long session is in several packs, and one of them can end
between two records of the same edit.

A record of more than 8 MB (8 × 2^20 bytes) is a pack of its own from the start, also while its session is open. SQLite takes no value of more than
a billion bytes, and something that is replaced everywhere in a script of 500 MB is more than that as JSON. Packed, that is reached with
some 10 GB of text in one edit, or in one full copy. SQLite would refuse such a row, and Écrit would say that nothing is kept.

Inside is one JSON object in each line. Every zstd frame holds up to 100 whole lines, so that damage to one frame costs only those:

```json
{"id": 1, "format": 1, "session": "…", "seq": 0, "at_ms": 1798123456789, "part": "…", "base": 0, "origin": "typing", "step": ["…", 0], "edit": {…}}
```

The fields are the columns of `records`. `step` holds `step_session` and `step`, or is `null`. `rest` comes after `seq` and is left out when
it is 0. `open` comes after `step` and is left out when it is `NULL`.

## `points`: where the whole project is known

A point is a place between two edits, never between two records of the same edit. The project as it was there is the row itself together
with the last copy of each document up to there. Points are made whenever the project is opened and something was written since the last one,
after 10,000 edits (see above), and after every edit that changes several parts.

| Column | Meaning |
|---|---|
| `after_id` | The number of the last record before it. 0 for the beginning |
| `at_ms` | When it was made |
| `open` | The draft that was open |
| `starts` | 1 where the history begins anew: at the first point, after erasing, and where edits were lost. Edits with lower numbers do not lead to such a point, and all documents have a copy with the same `after_id`. Otherwise it is 0 |
| `data` | The project itself and the list of its documents, packed |

The list has every document, also those that were not changed for years:

```json
{"format": 1, "part": "…", "version": 12, "fields": [{"name": "…", "text": "…"}], "documents": [{"part": "…", "version": 1234}, {"part": "…", "type": "plan", "version": 7}]}
```

`part`, `version` and `fields` are of the project itself. `fields` is left out if there are none. A plan document has `"type": "plan"`. Without
`type` it is a draft.

## `copies`: full documents

| Column | Meaning |
|---|---|
| `part` | The document |
| `after_id` | The point at which it was made. There is a row in `points` with the same number |
| `version` | Its version, which is the `base` of its next edit |
| `at_ms` | When it was made |
| `data` | The document, packed |

A document only gets a copy at a point if it has changed since its last one. So the list of a point can name a version whose copy was made
much earlier, and that copy has the same `version`.

`data` is packed JSON:

```json
{"format": 1, "part": "…", "version": 1234, "paragraphs": [{"id": "…", "kind": "scene_heading", "text": "INT. LIGHTHOUSE - NIGHT"}, …]}
```

If there are fields, `fields` comes before `paragraphs`: a list of `{"name", "text"}` in their order. A plan document has
`"type": "plan"` after `part`. Without `type` it is a draft.

## `files`: script files on the disk

Every script file that Écrit has written, read or combined, so that a file can be recognized later.

| Column | Meaning |
|---|---|
| `id` | From 1, in the order in which it happened |
| `part` | The draft the file belongs to |
| `sha256`, `size` | Of the whole file. The hash is a blob of 32 bytes |
| `at_ms` | When it happened. A finished save keeps the time when it was started |
| `state` | `started`: Écrit was about to write it. `finished`: it was written. `read`: it was found on the disk and opened. `combined`: it was found and its changes were taken in |
| `after_id` | The number of the last edit that is in the file |
| `saves` | JSON: an object with the save counts of other computers. So far always `{}` |
| `data` | `NULL` when the script in the file is that draft exactly as it was after that edit. Otherwise a full copy, packed as in `copies` |
| `frame` | What surrounds the script in the file, packed. `NULL` when it is the same as in the last row before it that is of the same draft |

The frame is JSON:

```json
{"format": 1, "top": "Title: Saltwater\n\n", "end": "\n", "line_ending": "\n"}
```

`top` is all text before the first paragraph: a byte order mark, the title page and blank lines. `end` is all text after the last one:
line endings, and settings that other programs put there. `line_ending` is the one used most in the file: `"\n"`, `"\r\n"` or `"\r"`.

After erasing, rows with an `after_id` up to the chosen point have no `data` any more, and the edit they name is gone. Only that the file
was known is left. The `frame` is gone in all rows but the newest of each draft, because a title page can hold erased words too.
