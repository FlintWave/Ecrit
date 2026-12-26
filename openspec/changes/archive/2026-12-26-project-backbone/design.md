# Design

Rules: sections 3, 4 and "History" in section 5 of the design in `first-working-version`. Sources:
`openspec/research/2026-12-25-connecting-the-parts.md`.

## How one edit travels

```
key, button, menu, scene list …
        │  a request
        ▼
   Live project  ──►  core: applied whole, or refused with a reason
        │                 └──►  history: handed over in microseconds, written by its own thread
        ├──►  every page that shows this part: drawn in the same call
        └──►  after a page is painted: the notices, to everyone else, in order
                          ├──►  light listeners: scene list, labels of Undo and Redo
                          └──►  jobs: a snapshot in, a result out, dropped if it is too old
```

## Decisions

### D1. A project is a list of parts
A **part** has a permanent ID, a type, paragraphs and fields. `DraftId` becomes `PartId`.

| Type | Paragraphs | Fields |
|---|---|---|
| `draft` | The script | Its title page, in the order of the page, and its name |
| `plan` | A plan document | `Title`, `Place`, and `Deleted` once it is deleted |
| `project`, exactly one | None | What belongs to the whole project: its name, the main draft, later the color key |

Every command, notice, snapshot and rule about text that exists today works for the paragraphs of any part. Scene colors, summaries and
ideas need nothing new, because the design keeps them as text: a note in the heading, a synopsis, a line in the plan document "Ideas".
A field is a name and one or more lines of text.

New commands:

| Command | Does |
|---|---|
| `set_field` | Sets, adds or removes a field of a part. A new one names the field it stands after |
| `add_part` | Adds a part with its paragraphs and fields, and says which part it was copied from |

Removing, combining and naming versions come with the steps that use them. Each part counts its own versions, so typing in the plan does not make the
page numbers of a draft too old.

Settled while building:

- The project part is the `Project` itself, so there is exactly one and it has no paragraphs. A `Document` is a draft or a plan document and
  has at least one. No other check is needed for either.
- The order of parts is always the project itself, then the documents by ID.
- A field's text is one string with a line feed between its lines. It is set whole, and each time is an undo step of its own.
- `set_field` says whether it sets, adds or removes, so that the way back is exact, with the place of the field. A neighbor that is not there is refused.
- A name is one line without a colon and without blank space at its ends. No two fields of a part have the same name, and capitals from A to Z make no
  difference, because the keys of a title page do not tell them apart.
- Names that start with a colon, such as `:name`, are Écrit's own. No title page can have them, and they are never written to the file.
  They stand below all other fields, and neither sort can name one of the other as its neighbor.
- A part that is added has version 1. It may only be a copy of a document that is in the project, and it keeps the IDs of the paragraphs it was copied with.
  Adding has no way back.

Settled with task 3.6, in `plan.rs` of the core, so that a phone version finds the same:

- **The title of a part is its field `Title`,** also if the file writes that key in other letters. For a draft it is the one of the title page. An empty title
  keeps its line there for the next one, unless nothing else is on the title page.
- **A new plan document** is made with two edits. The first adds the part with `Deleted` on it, which is no step. The second takes `Deleted` away, and that is the step
  "New Document". So undo of it brings back the state before without taking away the part, and whoever is killed in between has a deleted document and not a stray one.
- **Deleting is a field.** `Deleted` says that a plan document is not shown. Its words stay in the history, one undo brings it back with all of them, and nothing else has
  to know of it. These names have no colon, because fields with a colon are never undone.
- **`Place`** is a number that gives the order of the documents. A new one comes last.
- Letters typed in the same title within two seconds are one step, as on the page. Letters on the page and in a title are never in the same step.

### D2. The title page is live
`fountain::read` gives the title page as fields, and `fountain::write` writes it from them. While no field has changed, the bytes of the file
stay as they were. This ends the state that the title page can neither be edited nor undone.

Settled while building:

- When a field changes, only that one is written anew. The others keep their bytes, also when they have moved.
- A key that comes twice in a file is one field with the lines of both. While it is unchanged, each piece stays where it was.
- Fountain would lose blank space at the ends of a line, an empty line, and a title page whose first key it does not know. A word joiner (U+2060), which
  nobody sees, holds them. The reader takes it out again.
- The fields belong to the draft and not to the source of the file. Whoever starts a session with the paragraphs of a file hands over its fields too, or the
  title page counts as removed.

Settled between the two readers (task 4.4). `tests/second_reader.py` was written apart from the Fountain reader, and the two differed on random texts. D3, D13, D14
and D15 of `fountain-file` decide most kinds, and the syntax page those of headings and centered text. What they leave open, or say too narrowly, is this:

- **Characters that nobody sees** count for nothing when a line is judged (D14), and so do U+000B, U+0085, U+2028 and U+2029. A line with nothing else is blank.
  In the text these four are line breaks. In front of the first word they go with the indent, except in action.
- **A mark of a note or of cut text is two characters side by side.** With any character in between that nobody sees, not only a word joiner, it is none, as in
  other programs. So the words stay in sight.
- **Lines that would hide words together stay apart** (D15): the paragraph has a `[[` or `/*` without an end, and the next line has a `]]` or `*/`. Not only joiners
  make this possible, as D15 says. Cut text with a blank line in it does too.
- **Headings.** The syntax page asks for a dot or a space behind `INT`, and for nothing behind that. So `INT ` is a heading.
- **Names.** The capital letter that a name needs stands in front of its first bracket. Brackets may stand in brackets. One that is never closed is part of the
  name, so what is behind it has to be in capitals too: `BOB (V.O.` is a name, and `MARTHA (60s, tall` above a second line is action.
- **Capitals.** A line is in capitals when no letter of it is a small one. What Unicode calls alphabetic or numeric is a letter or number.
- **Centered text.** Blank space between the words and the marks belongs to the marks, and there is none at the ends of the text. `> x < [[n]]` is `x [[n]]`.
- **Sections** have at most 255 marks. Any further ones are words.
- **Title page.** A key is judged and named without what nobody sees and without blank space in front of its colon, so `Title : x` has the key `Title`. A colon
  with nothing in front of it is no key, and its line goes on with the value above.
- **The settings of Beat** (D13) are hidden when nothing stands beside them but blank space, stars and Beat's own sentence. They end with the last `END_BEAT`,
  as Beat reads them. With other words, or a character in between that nobody sees, it is ordinary cut text. What is blank behind them belongs to the end of the
  file, even where it would hold a speech.
- **A byte order mark** is one of the characters that are counted when a file is refused as not being text.

### D3. One order of undo steps, and what is in reach
Undo is asked with the draft that is open. In reach are that draft, all plan parts and the project part.

- **Undo** takes the latest step that touches something in reach. If it also touches another draft, nothing happens and the refusal names that
  draft, so that the app can offer to go there.
- **Redo** takes the step undone last that touches something in reach, with the same exception.
- **A new edit sets aside** every undone step that touches something in reach, or the parts it changes. With each of them go the undone
  steps that were made after it in any part it touches, and so on, because they build on it. Example: a scene made from an idea is undone, and before that
  a line typed in the scene. When the plan is changed then, both are set aside. Set aside means kept and findable, as today.
- Typing joins the step before only in the same part.
- Adding a part is not a step. It is recorded without one.
- The label of a step that changes only fields says what it did: Change Title, Rename Document, New Document, Delete Document, Change Title Page.

Every record names the draft that was open, so that the same steps come back after a restart.

What is there to build on: `Project::apply_all` applies commands of several parts whole or not at all and gives the way back. Every command names its part, also
in the way back, so a `Step` can hold several parts as it is.

**Écrit's own fields are no steps.** The app design keeps making, renaming and removing drafts and choosing the main one out of undo, because each is reversed
from the draft menu. So a change to a field whose name starts with a colon is recorded without a step, as adding a part is. It sets nothing aside, and it
never stands in the way of a step: whatever was renamed in between, every step in reach still goes back and forth exactly. The neighbor that a field of the
title page is put after is therefore never one of Écrit's own.

**No edit is refused for its size** (D13). At first there was a limit on the work of one edit, the same where it is made and where it is read back. It is gone.

Settled while building:

- **The latest step** is the one that was done last, and doing it again with Redo counts. So Undo right after Redo takes back what Redo brought.
- **A step changes one draft at most.** One that changed two could be undone from neither, so it is refused when it is made. What is no step may change any
  number of drafts, but it cannot be in one edit with something that is a step.
- **A selection says which document it is in**, because the writer may stand in a plan document. Undo and redo give it back when that document is in reach
  and the place exists. Otherwise the cursor stays where it is.
- **Steps are kept in lanes:** one for all plan documents and the project itself, one for each draft. A step that changes both kinds is in two. So undo
  looks at the end of two lists, however much was written in other drafts.
- **After a part was added or one of Écrit's own fields was changed,** the next letter starts a new step.
- **When the past is erased** up to some point, a step that was undone and has lost an edit cannot be redone. It is set aside with what builds on it.

### D4. An edit of several parts
Each part gets a record of its own with the same step. All of them are applied or none, and they are written to the history in one
transaction, so that a crash never leaves an idea in both places or in neither. Each record says how many of the same edit are still to come. `Past` does
nothing with them until the last one is there, and says how many are waiting. If the last one never comes, the file is damaged, and D5 says what becomes of the others.

### D5. The history of a project
**On the disk** (`FORMAT.md` has the exact SQL and JSON):

- `draft` becomes `part` in every table. The project itself is a part like the others, so `part` is never empty in `records` and `copies`.
- `records` gets `rest`, how many records of the same edit are still to come, and `open`, the draft that was open. `open` is `NULL` when it is the part of
  the record, as for nearly every letter. Both take one byte each then.
- The JSON of an edit says where the selections are only when that is not the part of the record (`before_in`, `after_in`). Every record of an edit of several
  parts lists all of them (`parts`, in the order of the records). So one that is left alone by damage says itself that it is not whole, and what the others changed.
- `add_part` is a command like the others, with `type`, `fields`, `paragraphs` and `copied_from`.
- **A point** is a place between two edits where the whole project is known. It is a row in the new table `points`: the project part itself (its fields and
  version), the open draft, and a list of all documents with the version of each. The documents are in `copies`, one row for each, with the version in a column.
  A document that has not changed since its last copy gets none: the list says which version is meant, and the last copy up to the point has it. A copy is
  only ever made at a point, in the same transaction.
- So a list and a copy that do not belong together are noticed, also when a row has vanished without a sign.
- `starts` says that the edits before a point do not lead to it. It belongs to the point and no longer to each copy. Such a point has copies of all documents.
- A point is due at every opening, unless nothing was written since the last one, and after 10,000 edits or as much work, whatever parts they are of. What it costs
  is the documents that changed and some 20 to 30 bytes for each of the others. Drafts that are not open need no copies of their own any more. If nothing was
  written since the last one, only the draft that is open is written into that. So it is known which one was open last, unless a draft was opened later in the same
  sitting and nothing was written after that.
- The records of an edit of several parts are handed over one after another. The keeper holds them until the last is there, writes them in one transaction, and
  never lets go of a part of them. Packs may divide an edit, because nothing is lost by that. Records come in the order of their `seq`, and one that is left out is
  noticed. A record that is refused changes nothing, so the right one can still follow. While only a part of an edit is there, flushing and closing say so.
- `meta.project` is the ID of the project part. It is written with the first point of a session, so a history is opened without knowing the project.

**One project, one session.** A keeper has at most one open session, and that holds the whole project. `begin` is for a history that has no project yet, or none
of which anything can be read. `resume` goes on with the draft that was open last, or with another that the caller names.

**Reading back:**

1. The last point of which everything can be read: the row, and the copy of every document in the list. Then every edit after it, in order, into one `Past`.
   When all of them fit, that is the project, and this is what always happens unless something is damaged. If a later point had to be passed over because a copy is
   missing, nobody has compared what that one lists, also when the copy is known to be lost. So the other way is taken then, which does.
2. Older steps come from the point before, up to the one that is known. A document that has the same version at both is taken from what is known, so only those are
   unpacked that changed in between. If something there cannot be read, the point before that is taken, with a longer way to go.
3. At opening it goes back as far as undo needs, but not further than 32 MB or 8 GB of work. The open draft may have been written in long ago. What is left comes in
   the background, and the session says `NotYet` until it is there.

**Reading back what is damaged** is another way, in `salvage.rs`, and is only taken when the first one does not come through. It starts from the last point of which
everything can be read, or from nothing, and goes over all that can be read after it in order:

- An edit that is damaged, missing or does not fit ends the part that it changes. Later edits of a part that has ended are not applied. All other parts go on.
- **An edit of several parts** is applied in each part whose record can be read and fits, also when the record of another part is missing or that part has ended.
  So a damaged line of a plan document does not cost what was written in the draft afterwards. If such an edit was applied in only some of its parts, every part
  from which it took text is named too, because those words may have arrived nowhere. (First it was written here that a missing record ends all parts of
  the edit. A review found that this cost a draft up to 10,000 edits, and that a paragraph that was moved could be gone from both parts with only one of them named.)
- **So that this hardly ever happens,** the project is noted as a point right after each edit that changes several parts, in the same transaction. What was moved is
  then in the copies of both parts, and two things have to be damaged before it is missing. Such edits are rare: typing never makes one. The same holds
  for a file that is begun from memory after trouble: it has a point after each of them too.
- **Who is named** when an edit reached only some of its parts: every part that does not have it, and every part that has it and from which it took text that no other
  part got from it. A part has it when its record was applied, or when a later point or copy says what the part was. If the record of a part is gone and the part comes
  back from a copy, nobody knows what the edit took from it, so it is named too. All of that is over with the next point of which everything can be read.
- A point that can be read says exactly what the project was. A document that is not at the version it lists comes back from its copy. If there is none that can be
  read, the document stays as it is, and is named.
- At a point that `starts` only the copies count that were made there. A document from before it can have the same version and other words. So a document whose copy
  is missing there is named as older, even though it may be the same. For the same reason a copy counts for a later point only if it was made at the last point
  that `starts` or after it. That holds for reading a history that is whole as well as for one that is damaged.
- If the point that `starts` cannot be read itself, its number is enough to say so. All documents without a copy there are named, because nothing says what they were.
  The same is so when a copy without its point has other words than the edits led to, and no edit is missing that would explain it.
- What a point that can be read does not list was not there. It is neither missing nor older, and a draft that was open before is not the open one any more.
- What is found is written in the same transaction as the point that makes it permanent. Otherwise nobody would hear of it if the app is killed between the two.
- What nobody can understand while repairing, such as a point of a later format, is passed over and stays in the old file. A repair that fails at the same place
  again does not begin another file: it stops, keeps all files, and says so.
- **How that is told apart from trouble with the disk:** damage, a later format, a panic and a misuse come again whenever the same is tried once more. A full disk
  or one that refuses does not, and is tried again more and more rarely, for as long as it takes. The first failure of the first kind begins a new file as always,
  because the new file itself may be what is wrong. At the second one the edits that were to come next are left out: those that are not here count as lost, each
  time twice as many, and every old file stays for good. So it always ends.
- **Numbers that somebody has made up** never stop the reading. A query for a number that no row can have finds nothing. A line in `flushed` that is more than 2^40
  ahead counts as damaged. When the highest number is used up, everything is read, the next edit is refused, and the program says that nothing is kept.
- The same goes for the second copy: one that cannot be made because of what is in the file begins a new file once, and after that waits longer and longer.
- **A note about a lost copy says which document it was of,** or that nobody knows it, and a note about a lost point says whether the history began anew there. Before,
  it was only a number. So when the copy of one document was known to be gone, nobody heard of it when that of another one from the same point went later. A copy
  that is older than one known to be gone does not count: the project would come back with old words, and nothing would say so.
- **A file that names another project than ours in `meta.project` is another's,** whatever its number is. If that row cannot be read, the last point that can be read
  says the ID. One thing comes before the ID: a file that has an edit of ours, with the same session and time, is ours. A session has a random ID, so that cannot happen
  by accident, while the ID of a project whose file could not be read at all is made up anew. Nothing is taken from a file of another project, it gets a name
  that says so, and it is never replaced by our second copy.
- A copy whose point cannot be read counts for its own document. One that is known to be gone itself still says that there was such a document. The index
  of the copies says that too when a row is damaged, so a document of which nothing else is left is named as missing.
- **The work does not grow with the number of documents times the number of copies.** Only the documents that a copy brings are put in place, and it is no longer
  noted where undo could begin once that alone has taken as much work as reading may take.
- What comes of it is the project with every part as late as it can be had, and two lists: parts that are older than they were, and parts of which nothing is left.
  Both are told to whoever resumes, and stay in `found` until the app has shown them.
- The undo steps are those since the last place where a copy had to step in. An edit that goes back to a step that is missing is applied without being one, and the
  steps begin behind it. However often that happens and however large the project is, it costs as much as what was put right. All steps since the last such place
  stay in memory. Where nothing is missing, only the last 10,000 or so do, and older ones are read again in the background when undo comes near them. That is only
  done if they can be read again for sure.
- If no draft can be read, an empty one with the same ID takes its place, and is named like the others. Otherwise the plan documents could not be opened.
- After a gap in the edits undo ends behind it in all drafts, because nobody knows which of them the missing edits changed. If there is no point that can be read,
  the project itself is named as older, because its fields are not known.
- The next session begins with a point that `starts`.
- How far the history went is in the file `flushed`. Without that the last full copy says it: there were edits up to there once.
- Lost edits are told by number. Their parts are named when a later edit or a point shows that something is missing in them.

**Taking over** old files brings points and copies like edits, the newest first. Afterwards it is looked for every point behind a gap whether the edits lead to it.
The last one comes first, and it goes on in the background, in portions of a tenth of a second. Each of those points can get a copy of everything, so there is a bound
for files that someone has made to do harm. It grows with the size of the file, and no file that Écrit has written comes near it (FORMAT.md, "Bounds"). What is left of
an edit of several parts counts as lost with what is missing, and stays in the file, also at the very end of the history. A row that has vanished without a sign is noted at the
point that lists it.

**A database and its `-wal` file never get different names.** A file that had trouble is set aside in two steps, its `-wal` file first. When the disk refuses the second
step, the first is taken back. If that is refused as well, the next attempt first finishes taking it back. Before, it chose a new name for the database alone, and all
that was only in the `-wal` file counted as lost. It was still in the folder, but Écrit never put the two together again. On Linux and macOS the files are kept open and
written once more, so nobody noticed. On Windows no file can be kept open like that, and there the test that lets the disk do whatever it likes found edits 1 to 36
missing (run 51891187787). That test runs both ways on every system now.

**Erasing** makes a point with copies of all documents at the chosen edit, or at the end of that edit when it has several records. All later points and copies come
over as they are. A draft can be left out altogether only while no session is open, and stays if anything later names it, also as the one that was open. One draft
always stays, and the answer names each draft that did, and why: something later needs it, or there would be none.

- What a record says of the end of its edit is only believed as far as the records after it are of the same edit. One record with a made-up end would take edits with
  it that nobody chose. Whether the edit is whole comes out when the project is read. Erasing is never refused for what an edit says of itself: a history in
  which somebody has made up half an edit could not be erased then, however often it is tried.
- When something is known to be lost before the chosen edit, all of it up to there is looked through first. New damage behind an old loss would otherwise be erased
  together with the only files that may still have what was lost.
- The first point of the new file is written at the end, because only then it is clear which drafts stay.
- Before the old files go, erasing looks whether what stays belongs together: every full copy has its point, and every point has the copies that it lists. The app looks
  for that by itself, but only when nothing was written for three seconds, and whoever erases sooner would take the damage along into the new file. The next opening
  would find it there, when the second copy is gone, which may have been the only file that still had what is missing. So erasing is refused, the file is
  repaired, and it can be tried again, as with every other damage. For 1,330 points with 45 documents each this takes 0.05 seconds. Linux CI found it (run 51898325303): with
  few cores somebody erases before the app has looked, and with many after it, so `hostile.rs` erases every file in both orders now.
- Edits that are lost are passed over in one go. A damaged file can say that nine thousand million million of them are lost, and in portions that would never end.

**Looked at and left as it is:**

- If neither the row with the project ID nor any point can be read, the project gets a new ID. Nothing in the file says the old one then, and the project itself is
  named as older. What is taken over from old files does not depend on it.
- After erasing, the newest frame of each draft stays although it may have words in it that were erased. Without it Écrit could not tell what another program has
  changed in the script file. That file has the same words until it is saved again, and erasing once more after that removes them here too.

**What the test with the hostile files showed** (`crates/ecrit-store/tests/hostile.rs`), once each file is opened by a process of its own that also goes on writing, undoes and
erases:

- The test itself held up to 147 MB of what it had measured, and the store at most about 120 MB. The two are apart now, and the limit of 200 MB is the same.
- A split told whoever shows the script the whole text of the new paragraph. 1,000 splits of a paragraph with a million letters took 1 GB that way. It tells the ID and
  the kind now. Whoever listens has the text already.
- A table of notes that goes round in circles is given up after 50,000 steps of SQLite for each note. In a real file it has some twenty rows.
- Each case is tried in up to six ways: a script or a film, with a second copy or without one, and with everything old erased or not. Cases where everything that is
  wrong stands behind what was there before are tried in three of them, because nothing in the others is read in another way.
- The core and the store are built with a little optimization for tests (`profile.dev` in `Cargo.toml`). All assertions and checks for overflow stay.

**The rest:**

- Stretches fit together when the versions of all parts are the same at the seam. The open draft may have been added after the point a stretch starts from, so
  `Past` starts with any draft and is told at the end which one is open.
- The core gets a few small things for this: the versions of all parts can be asked for, a project takes in an edit that was read back without its selection and its
  step, a project gives its documents away without copying them, and `Past` lets go of the records of an edit that never ended.
- **Format 1 becomes final with the first version that a writer gets** (step 7), and not with the merge. Until then no history of real work exists.
  `FORMAT.md` says so at its top.

### D5a. The project in Python
`ecrit._core.Project` holds the core's session of the whole project. `Session` showed one draft and is gone.

- `Project(paras, fields)` is a new project with one draft. `keep(history)` has a history keep it from its first edit on. The two are apart because the program
  writes down which file the draft came from in between, so a project in a history always has that row (D10). `Project.resume(history)` goes on with the draft that
  was open last, or with one that is named.
- **Reading:** `parts()` lists every part with its kind and version. `snapshot(part)` takes microseconds, however large the part is, and any thread may use it. It has
  the paragraphs, the fields, the kind and the version. `write_fountain` and `count_words` work on one and let go of Python's lock. So the project itself has
  nothing for reading paragraphs or fields: there is one way.
- **Edits name the part first,** because a paragraph has the same ID in a draft and in its copy. Where the writer stands when a field is changed or a part is added
  can be in another document, so these take a spot, which is a document with two places in it.
- **An outcome** lists the changes for each part: its version before, its version after, and its notices. A part that was added goes from version 0 to 1 with one
  notice that holds its snapshot. The selection is a spot or nothing.
- **`run`** makes one edit of several commands for any parts. Commands are tuples like the notices, with the part behind the name. A place in a command counts from
  the script as it is once the commands before it are done, like the notices.
- **Refusals** have a word each. For an undo that would also change another draft, `other_draft`, the exception has the ID of that draft.
- **After a panic** every part reads as the last good edit left it.
- **What the history found** has the names that the store uses: lost edits, files and copies, parts that are older than they were (which can also mean that something
  written last in them has arrived nowhere), parts that are gone, damage, a file that is still being erased, and what the store could not finish.
- **A mistake of Écrit's own** while keeping is put right in a new file like trouble with the disk. So the standing of a history names the first one for as long as the
  app runs. The app shows it, and a test that starts the program fails on it.
- **A word** is a stretch without blank space that has a letter or a digit in it. Each Chinese or Japanese character counts as one, because nothing stands between
  them. In a draft, notes, cut text, synopses, sections and page breaks do not count, nor does a note or cut text inside a paragraph. In a plan document everything
  counts.

### D6. The live project in Python
`ecrit/app/live.py` has the only object that holds the core's project. Everyone asks it for changes, and nobody else can.

A page or a list knows `LivePart`, which is one part of the live project with the edits, places, notices and refusals of that part.

- It is used on the thread of the window only. A call from any other thread is refused.
- The page keeps its methods and gets a live part in place of the session. Two pages on the same part show the same, whoever typed.
- **Listeners** get batches: the part, the versions before and after, and the notices. A batch is delivered once the page has been painted, through
  the event loop. Several edits before that arrive as several batches in order. Who starts to listen gets a snapshot first and nothing older.
- **A listener on the window's thread holds up the next key while it works.** So it may take 2 ms for a batch in a script of 120 pages. The live project
  measures each and logs the name of one that takes over 8 ms, and a test fails on it. Whatever needs longer is a job. A listener that
  fails is logged, reported (D9) and removed. The others go on.

Settled while building 3.2:

- **Who hears what, and when.** Whoever asks for an edit gets the answer for its own part. All other pages on a changed part draw it in the same call, so two pages
  never differ, not even for one picture. Listeners hear of it at the next turn of the event loop after a page was painted, or after 50 ms if nothing is painted, as
  when the change is out of view. Everything that has gathered by then comes in one call, one batch for each edit.
- **Undo and redo reach every part they change.** The page that asked may show none of it. Its cursor stays, and the notices go to those who show or hear that part.
- **Before an edit every page gives the core what only it has,** such as a change that something else made in Qt's document. Otherwise the next edit would count from
  places that are not true for the core any more.
- **What a page does when others change its script:**
  - The cursor and both ends of a selection stay at their words. Words that are put in right at the cursor go behind it, and words at the edge of a selection stay out
    of it. So nothing that somebody else wrote is typed over.
  - If the paragraph with the cursor goes, the cursor goes to the start of the next one, or to the end of the last one.
  - If a scene moves, the cursor goes with its words. A selection that other words came to lie in is given up.
  - The line with the cursor stays where it is on the screen. If it is not in view, the line at the top stays.
  - A composition goes on. It ends only if its paragraph is gone, or if the selection it takes the place of was changed.
  - An undo that waits for older steps to be read is forgotten, because it would now take back something else.
- **`other_draft` is no mistake of the page.** Nothing is drawn again, and the message row says that the step can be undone while that draft is open.
- **Which paragraphs make a scene is decided in the core** (`scenes.rs`), and so is where a scene can go. A scene reaches to the next heading of its own rank or a
  higher one. The ranks are the section, then the scene heading and the page of a comic, then the panel. A section ends a scene, is no row in the list, and never
  moves along. A page takes its panels with it and is never put between those of another page. A move that leaves the order of the scenes as it is, is refused.
- **A scene is moved by one command for its paragraphs,** which keep their IDs. The step is called "Move Scene". The stored origin `story_map` says that it did not
  come from the page, so the format stays as it is. The place that undo goes back to is that of the cursor on the page.
- **The list follows the notices.** It has the ID of every paragraph and the text of the headings, and asks for a text only when a heading was changed. It
  uses Qt's calls for rows that come, go and move, so the chosen row stays the same scene.
- **A change of thousands of paragraphs** (measured for 3.4). Replacing a word in 4,169 paragraphs of a film of 120 pages, and undoing it, takes 53 ms until the page shows
  it. In ten times as much, with every third paragraph changed, it took 1.6 s, because the page went over the whole script for each. It looks around the last
  place first now, and takes 0.4 s. `test_a_word_replaced_everywhere` holds the film to 100 ms.

How others do it: Qt's models tell their views of rows that are put in, taken out or moved before and after it happens, and the places that a view remembers stay right
([QAbstractItemModel](https://doc.qt.io/qt-6/qabstractitemmodel.html)). CodeMirror shows one document in two views by passing changes from one to the other, with the
history in one place ([split view](https://codemirror.net/examples/split/)). It takes places through a change and asks to which side of new words a place belongs
([reference](https://codemirror.net/docs/ref/#state.ChangeDesc.mapPos)).

### D7. Jobs
`ecrit/app/jobs.py`, on a Qt thread pool of its own with two threads.

- A job has a name, a snapshot, a function and a receiver. The result arrives on the thread of the window with the version it belongs to.
- **For the screen:** a result for an older version is dropped. While one runs, only the newest request of the same name waits.
- **To be finished,** such as saves and exports later: never dropped, and closing waits for it. Nothing in the program needs this yet, so it is not built.
  `safe-saving` uses it first and builds it with its task 3.1.
- The function comes from the core and lets go of Python's lock. A test holds every job to that, because work in Python would slow down typing.
- A job that fails is reported (D9). Its receiver hears of it and shows no old number as if it were new.
- The first real job is the word count.

Settled while building 3.3:

- **A result is shown only if the part has the version that was counted.** The version is looked up when the result arrives, because an edit can come before anybody has
  asked for a new job. A result is dropped too if a newer request of the same name waits.
- **A mistake in a job for an older version** goes to the log and to nobody else, because a job for the newer version follows.
- **The word count is a listener.** For each batch it takes a snapshot and asks for a job. Below the page it says "4,210 words". The number from before may stand for half
  a second after a change. If there is no new one by then, it says "Counting words…". A change during that time does not make the old number younger. In a script of 120
  pages counting takes well under a millisecond, so nobody sees these words there. They are for a slow computer and a very long text.
- **If counting fails,** the place of the number says "The words could not be counted." and the message row says that the script is not affected. The next change has them
  counted again. The message comes once for as long as the window is open.
- **The end:** once the window may go, nothing starts any more and no result reaches anybody. The program ends when the last job has ended, because its thread uses Python.

### D8. The command table
`ecrit/app/commands.py`: one row for each command, with a permanent name, its label, its menu, its keys, when it is available, and what it does.

- The window builds its menu, buttons and keys from the table. The label of Undo names the step ("Undo Move Scene").
- The page still handles keys itself while it has the keyboard, because that is tested with input methods. It reads undo, redo, cut, copy and paste
  from the table and keeps only the keys that write or move the cursor.
- Tests: no two commands share a key, no command uses an F key, every button and menu entry of the window is in the table, and each command changes
  something in the running program. A command that is not available says why.

**Built (3.4),** the table in `ecrit/app/commands.py`, and the menus, buttons and keys that are made from it in `ecrit/ui/controls.py`.

- **Five menus:** File, Edit, Line, Scene, View. Line has every kind of line, with a mark at the one the cursor is in, and the first six on Ctrl+1 to Ctrl+6 in the
  order of Final Draft: scene heading, action, character, parenthetical, dialogue, transition. The menu of a right click is the menu Edit.
- **What does nothing right now is grey and says why** in the entry itself, as "Cut (nothing is selected)". A hint that comes with the mouse would not be there for
  somebody without one. The grey has a contrast of more than 4.5 to 1, because there is something to read.
- **An entry is off only while its menu is open.** Qt passes on no keys for one that is off, and what did nothing a moment ago may do something now. The command looks
  again itself when its keys are pressed. So nothing has to be kept up to date while somebody types.
- **Whose key it is.** Qt asks whoever has the keyboard before it looks for a command. The page keeps the keys that write, erase or move the cursor there, on every
  system, and undo, redo, cut, copy and paste, with the keys from the table.
- **Cut, Copy, Paste, Delete and Select All** act on whatever has words and had the keyboard last: the page, or a message, or the line below the page.
- **Keys.** Each is Qt's usual key of the system where there is one. Qt lists F keys among them for Undo, Copy and Close on some systems, and these are left out. No key
  with a letter on it stands with Alt, because Ctrl and Alt together are AltGr on Windows and Alt alone writes letters on a Mac
  ([Raymond Chen](https://devblogs.microsoft.com/oldnewthing/20040329-00/?p=40003), [Qt Creator list](https://lists.qt-project.org/pipermail/qt-creator/2018-March/007160.html)).
  Alt+Up and Alt+Down move a scene, with Shift the lines, as in Word. On a Mac, Alt with an arrow moves the cursor, so there it is Command and Option for scenes, and
  Control and Command for lines, as in Notes. The list of scenes has Ctrl+L. Ctrl+G stays free, because it finds the next match on two systems.
- **On a Mac** Qt moves entries to other menus by what they are called ([Qt for macOS](https://doc.qt.io/qt-6/macos-issues.html)), so every entry says that it stays. Quit comes from Qt
  there.
- **A button in a message** has its row in the table too, without a menu: OK, Copy Everything, Close Anyway.
- **Not done:** in the style that Qt uses on Linux, the arrows skip an entry that is off, so a screen reader does not come by the reason there.

### D9. Starting, settings, trouble, closing
- **Start:** arguments, the check that the core is there, the log, settings, fonts, the project, the window. One function in `ecrit/app/start.py`, in this order.
- **Settings:** one JSON file in the settings folder of the system, replaced whole. Unknown entries are kept. If it cannot be read it is set aside, and
  the app starts with the usual settings. In use now: text size and window size.
- **Trouble:** a mistake anywhere in the app, also in a slot of Qt or in a job, goes to a log file and into the message row. PySide only prints such mistakes
  and goes on, which nobody would see. The log holds no words from scripts and stays on this computer.
- **Closing:** end a composition, take no more edits, finish what has to be finished, close the history, write the settings. If the words are not safe, the
  window stays open and says why.

**Closing, built with 3.1,** in `ecrit/app/start.py`.

- **The first attempt to close is made while the window is being asked,** and may take a second. A computer that is shutting down gets its answer at once then. As long
  as the disk does not answer, up to ten attempts follow, and the window is painted and hears the writer between two of them. All other trouble ends closing at once.
- **When closing fails** the page takes edits again. The message says what is wrong and has two buttons, Copy Everything and Close Anyway. Without a history the window
  closes by itself only if nothing was typed.
- **A history can take nothing more after closing has failed,** if its files went away in that very moment, and it does not say so. So the first edit after that is
  checked. If it was not taken, the page is held and the writer is told to copy everything.
- **What the history found is acknowledged when its message has been painted.** The same words are not told twice, but what comes to light later is told, also if it
  reads the same.
- **Trouble with keeping** is a message for as long as it lasts. When it is over, a message says so. It says that nothing was lost only when that is known (4.3): after some trouble a
  new file is begun at once, and the older one is read later, piece by piece. `Standing.is_reading_older` says so as long as that is not done. The message is changed when it is
  done, and also if a loss comes to light later, so that no two messages say the opposite of each other. If the writer has taken the message away, it does not come back for that.
  "Nothing is missing", in the messages about damage, follows the same rule.
- **A mistake of Écrit's own** while keeping gets a message of its own, once. The driver of `tests/program/` looks for one in every answer, so each test there fails
  on it.
- **All sentences for writers** about files and keeping are in `ecrit/app/sentences.py`.

**With jobs (3.3)** closing goes on like this: once the history is closed and the window may go, the jobs are closed (D7), the window goes, and the program waits for the
job that still runs. If the window stays open because something is not safe, counting goes on.

**Settings (3.5),** in `ecrit/app/settings.py`.

- **Where:** `settings.json` in the settings folder of the system, and with `--data-folder` in that folder, next to the histories and the log.
- **Before it is written it is read again,** and only what was changed in this window is replaced. So two windows do not take each other's settings back.
- **An entry that makes no sense** counts as if it were missing, and stays until the writer changes that very setting. A file that makes no sense is renamed to
  `settings-unreadable.json`, and a message says where it is. A file that the computer refuses to read is left alone and never replaced.
- **They are written when the window closes,** once the words are safe. After a crash those from the time before count. If they cannot be written, the log says so and the
  window closes.
- **Text size:** 100, 125, 150, 175 and 200 percent, for everything in the window and on the page. The line with the cursor stays where it is on the screen. At 120 pages
  this takes less than 0.2 s.
- **The window** gets its size and place back from Qt, which moves it to where a screen is
  ([Qt](https://doc.qt.io/qt-6/restoring-geometry.html)). If the screen is of quite another size, Qt declines. It did in a trial
  that went from 1920 to 2560 pixels. So the size is kept beside it, and fitted to the screen. On Wayland no program can place its own window, so there only the size comes back.

**Mistakes (3.5),** in `ecrit/app/trouble.py` and `ecrit/ui/guard.py`.

- **One rule:** whatever is logged as an error is also told to the writer. A place that tells it in better words, such as "Écrit made a mistake while counting the
  words", says so in the log message.
- **Slots, timers and threads:** PySide hands such mistakes to `sys.excepthook`, and Python those of threads to `threading.excepthook`
  ([PYSIDE-2900](https://bugreports.qt.io/browse/PYSIDE-2900), [fman](https://fman.io/blog/pyqt-excepthook)). Both lead to the log and the message row.
- **Methods that Qt calls,** such as `keyPressEvent`, are different. PySide keeps the mistake until Python is asked for something again, and raises it there
  ([pytest-qt](https://pytest-qt.readthedocs.io/en/latest/virtual_methods.html)). In a trial with the real window it went on through handlers that had done nothing wrong, and three of six
  trials ended in a crash. So every class with such methods is marked `@guarded`: the mistake is caught in the method itself, and Qt gets an answer that does no
  harm. A test looks through all classes for one without it.
- **The log has fixed words, numbers and lines of code.** Of a mistake it has the type and the lines that it went through. The text of a mistake is left out, because Python,
  Qt and the core quote what they could not deal with. All other text is left out too, unless the code marks it as Écrit's own. Standard error gets the same, since many
  systems keep it. A panic in the core says only where it was, for the same reason.
- **What repeats itself** is told once, and written the first, tenth, hundredth time and so on.
- **The file** is `ecrit.log` in the folder for the state of programs ([Qt](https://doc.qt.io/qt-6/qstandardpaths.html)). It is 500 KB at most, with one older file beside it, and
  only this account can read it. Python's own `RotatingFileHandler` does that.
- **If the app cannot start** because of a mistake, a dialog says so. If closing makes one, the window stays and offers Copy Everything and Close Anyway.
- **Messages have at most 40 percent of the height of the window** and can be scrolled, with the newest in view. At 200 percent their words were cut off before. Whether there is a
  scroll bar follows from the room alone (4.3). Left to Qt, one that was there for a moment could stay: it made the words need another line, and for that line it was needed.
- **Not done:** a crash of the whole process leaves nothing in the log. If a file of the app is missing, the check at the start says so only in the terminal.

### D10. Which history belongs to a file
Until `project-folder`, a project is one script file. Its history is in the app's data folder, in a folder with a random name and a small file that
holds the place of the script. The hash of the file, which the history knows, decides:

| The file | What happens |
|---|---|
| Has no history | A new project with this script as its draft |
| Is as it was when last read | Goes on where the history ends |
| Is different | Is not opened. The message says that another program changed it and that this version cannot combine the two yet. `safe-saving` replaces this row |

If the history cannot be opened, the script is still opened from the file, and the message row says that nothing is being kept.

- **The folder** is `org.flintwave.Ecrit/histories` in the data folder of the account, for this account only. `--data-folder` names another one instead of
  `org.flintwave.Ecrit`. The small file is `place.json`: where the script is, and the hash of what was in it when it was last read. If somebody deletes the folder while the
  script is open, the history makes it again by itself and the program writes the small file again, or nobody would find the history.
- **The same file under another name** (a link, or other capitals on some systems) has the same history.
- **A script that was moved or renamed** keeps its history: nothing is at the old place, and the words are the same. The writer is told, if there are changes. If something
  is still at the old place, this one is a copy and begins its own history. If several scripts with the same words are gone, none is guessed. Neither is one if nobody can say
  of all of them whether they are gone, because one is on a drive that does not answer. An empty script is never taken for one that was moved.
- **More is never guessed, but nothing is hidden (4.3).** A message names the script of every other history with changes of the writer that may belong to this one. When a
  script gets a new history, these are the ones whose script is gone, or had the same words when it was last read. At any opening, it is one that was reached under the name
  that is opened now, such as a link that leads to another draft since. Without changes there is no message. What cannot be read may have had changes, so it is named too.
  - The small file also has the other names under which a script was opened or where it was before, and which histories the writer has been told of.
  - The message comes at every opening until the writer has pressed OK, and then never again for the same ones. In Kate a notice that comes back although somebody has
    answered it was reported as a fault ([1](https://bugs.kde.org/show_bug.cgi?id=514797), [2](https://bugs.kde.org/show_bug.cgi?id=515346)).
  - It has one form for one script and for a hundred: what is the matter, what to do, and then the scripts, each in a line of its own. So the beginning and the buttons are
    in view, and the list can be scrolled. Vim tells the same way which file its notes are about ([Vim](https://vimhelp.org/usr_11.txt.html)), and Emacs lists the files of
    a session that was interrupted ([Emacs](https://www.gnu.org/software/emacs/manual/html_node/emacs/Recover.html)).
- **Copy Kept Changes** is a button of every message that speaks of changes which are not on the page, also when the script is gone or another program has changed it. It copies each
  of the scripts as the writer has left it, with its title and plan documents. If there are several, the place of each stands before it. Without this button, there was nothing to be
  done as long as Écrit cannot save: moving the file back helps only if it still has the old words. A message says what cannot be copied, because it is damaged or open in another
  window, and where some of it may be missing. It also says to paste it before Écrit is closed, because on some desktops what was copied goes away with the program
  ([ArchWiki](https://wiki.archlinux.org/title/Clipboard)).
- **Whether a script is gone, or is this one under another name,** is asked of the places that the histories know, and one of them may be on a drive that hangs. So nobody asks
  while something waits: each place is asked about once in an opening, all at the same time and in the background, before the folder with the histories is locked. The opening waits
  for the answers for one second at most, and not again for a place that has not answered. A script without an answer counts as another one that is still there. So it is not named,
  unless it had the same words or the same name. It is asked again at the next opening, and named if it turns out to be the same file. That also goes for a
  history that another window has only just begun, and which does not show yet whether there are changes.
- **A new history counts as new** until an opening has found nothing that the writer does not know yet. So a message that was not answered, or an answer that did not come in
  time, costs nothing.
- **Two programs** that open a new script at the same moment share one folder, because one makes it under a lock. The second one is told that the script is open
  already and keeps nothing.
- **A mistake of Écrit's own with a history** is like any other trouble with it: the script opens from the file, and the message says that nothing is being kept. If the words
  themselves lead to the mistake, a dialog says that the script cannot be opened. A panic of the core counts as such a mistake.
- **Without any change of the writer** the last row of the table does not hold, because there is nothing to combine. A new history begins beside the old one, which stays.
- **If nothing of a history can be read,** its files are set aside, a new one begins with the script from the file, and the message says that the earlier changes cannot
  be read.
- **A script file is read whole,** whatever its size.

### D11. The plain window
The page in the middle. On the left the scenes of the open draft and the plan documents. Above it the title of the script. Below it the word count and how
the history stands. A menu from the table. The parts that are shown twice, such as a heading on the page and in the list, are the point of it.
`--typing-test` opens the same window with a sample and keeps nothing.

**Built so far (3.1):** the page, the message row above it, and one line below it on how the history stands. Escape goes from the page to the first message, or to the
line if there is none, and back. Tab goes on from there. Whatever has the keyboard has a frame. A message never takes the keyboard from somebody who writes.

**The list of scenes (3.2):**

- **Where the keyboard goes.** Escape goes from the page to the first message. If there is none it goes to the list, and without a list to the line below the page. Escape
  goes back to the page from everywhere. Tab goes round through the messages, the list, its two buttons, the line and the word count, and passes the page by, because
  Tab is for writing there.
- **In the list** the arrows choose a scene and Enter goes to it on the page. A click does that too, and the page keeps the keyboard. Undo and Redo do the same as on the
  page.
- **Moving.** Alt+Up and Alt+Down move the chosen scene past the next one, and the keyboard stays with it. A screen reader hears the new place, as "INT. HUT - DAY, now 3
  of 12". The scene can be dragged too, and the buttons Move Up and Move Down do it without dragging (WCAG 2.5.7). The example of the W3C for
  [lists that can be rearranged](https://www.w3.org/WAI/ARIA/apg/patterns/listbox/examples/listbox-rearrangeable/) uses the same keys.
- **The scene with the cursor** is tinted as a whole row, bold, has a line all around it and the mark ">". A screen reader hears "the cursor is here". The row that
  has the keyboard has a frame of two pixels.
- **The page comes first.** The list is shown only if the page has its whole width beside it.
- **Without room beside the page** the list must still be within reach. The command "Scenes" in the menu View shows the list in place of the page, and choosing a scene,
  or Escape, brings the page back. With room, the same command goes to the list. That matters most for writers with large text, because at 200% there is no room even
  in a window of 1600 pixels. Undo brings the page back too, unless all it did was to move scenes, which the list shows.
- **A heading reads the same in the list as on the page,** so in capitals. What is stored, and what a screen reader hears, stays as it was typed.
- **A row is as high as what stands in it.** Bold letters are wider, and the scene with the cursor is bold. Until 3.4 the height was that of the bold letters and the
  others were broken into lines of their own, which could be fewer. Now the lines end at the same words for both, so nothing moves when the cursor comes and goes.
- **Without scenes** the list says "When the script has scene headings, they are listed here." An empty heading is in it as "Heading without a name".
- Scenes have no numbers in the list, because a script can bring numbers of its own.

**The title (3.6):**

- It stands above the page with "Script title" in front of it, or "Document title" for a plan document. Without a title the field says "No title yet. Write it here."
- Every letter goes to the core at once, as on the page, so nothing waits in the field to be confirmed and nothing is lost when the program is killed. It is one of the
  pages of D4, and shows only the title.
- Enter and Escape go to the page, Shift+Enter begins another line, Tab goes on. With more than three lines it can be scrolled.
- Undo there is that of the whole project, and the menu Edit works there too.
- **The bar of the window** says the title and the file: "Low Water (Low Water.fountain)". Without a title it says only the file. The marks for bold and italics at the ends
  of a title are left out.

**The plan documents (3.6):**

- **One page shows either the script or a plan document.** The list "Documents" stands below the scenes. Its first row is always "Script". The one on the page is marked as
  the scene with the cursor is. Enter or a click opens one, with the cursor and the lines where the writer had left them.
- **New** makes one at once, opens it and puts the keyboard into its title. Nobody is asked anything. Without a title it is called "Document without a title".
- **Delete** deletes the one on the page and shows the script. It does not ask, because undo brings the document back as it was, also after a restart, and the menu Edit
  says "Undo Delete Document".
- The scenes stay beside a plan document. Choosing one goes to the script. They can be moved meanwhile, and then the page stays as it is.
- The rows get a quarter of the height of the window at most. Without room beside the page, "Documents" in the menu View shows both lists in place of the page.
- **Undo and Redo show what they changed.** If that is in a part that is not on the page, that part comes to the page, at the place of the change. If the step took away the
  document on the page, the writer is back where they were when they made it, with the keyboard on the page, so that the next letter is not in another title. A step that
  only brought or took away a document which is not on the page changes the list alone.
- **Copy Everything** copies the script and all plan documents, each with its title.
- **If the core has failed** while words stand on the page or in the title that it did not take, no other part takes their place.
- **"Something may be missing"** names the script or the document by its title.

### D12. One test through everything
`tests/program/` starts `python -m ecrit FILE` in a process of its own, offscreen, with folders of its own for data and settings. The test puts a driver
beside it that presses real keys. The app has no code for tests. It types in the script and in a plan document, changes the title, moves a scene in the list,
undoes across them, and looks at every place that shows the same thing. Then the program is closed, or killed, and started again.
Every later step makes this test longer.

- **The driver** is a `sitecustomize.py` in a folder that only the tests put on Python's path, so Python loads it before the program. It hears commands on standard
  input, presses keys and clicks through Qt's test tools, and answers with what the window shows. It waits for events and never for a time.
- **A disk that is full or hangs** comes from the build of the core with test features, which the driver puts in place of the normal one.
- **Every part hears every change:** `test_the_list_follows_the_page_and_the_page_follows_the_list` types in a heading and reads it in the list, moves a scene in the
  list and reads it on the page, undoes and redoes that, closes the program, starts it again and undoes once more. It waits until the list has heard of an edit,
  because it hears of it after the page was painted.
- **Undo goes across all parts:** `test_undo_goes_across_script_plan_and_title_also_after_a_restart` types in the script, its title and a plan document, makes, names and
  deletes that document, and closes or kills the program. Then it undoes everything, one step at a time, and compares the page, the title and the list with what was
  to be seen before each step. It ends the program again and redoes everything. A scene with a color in its heading is moved on the way. The project also has a
  second draft, a copy with words and steps of its own. The program cannot make one before step 10, so the test puts it in the history while the program is not
  running. After each end it is read from there, and its version, paragraphs, IDs and fields have to be what they were. In a script this short the program never
  writes the whole project down once more, which it does after 10,000 edits. That a second draft is in it then is tested in `keeper_parts.rs`.
- **Slow work holds up nothing:** `test_slow_counting_delays_no_key_and_shows_nothing_old` has the driver make every count take half a second, types quickly, and looks at
  the slowest key and at every number that was to be seen. Then it closes the program while a count runs, and starts it again. The exact limit of 16 ms is held by
  `test_a_job_that_takes_half_a_second_holds_up_no_key` in `tests/page/test_speed.py`, on a release build with 120 pages.
- **No key takes too long with everything connected:** `test_no_key_takes_too_long_with_everything_connected` types in the script, a heading, its title, three plan
  documents and their titles, in the running program with 120 pages. The time goes from before the press until the letter is painted, with all else that is done in
  that turn, without the time in which other programs had all the processors. `tests/page/test_speed.py` has the same window for every kind of key.
  **One thing takes longer:** going from a plan document to a script of 120 pages takes about 50 ms, because the page has one document of Qt and draws all paragraphs
  of the script anew. That happens at a click, and at an undo or redo that reaches the script while a plan document is on the page. It is measured like opening a script and not
  like a key, with a limit of its own: 100 ms at 120 pages, held by `test_going_back_to_the_script` (decided in 4.1). Below 100 ms it feels immediate
  ([Nielsen](https://www.nngroup.com/articles/response-times-3-important-limits/)), and a second way for the page to follow the project would be a risk for the words without
  anybody seeing the gain.
- **The tests hold on every system (4.3).** They take the keys of a command from the table in `commands.py`. They depend on no font: what is said about the height or place
  of words is worked out from the font in use. On a Mac the driver opens a menu with the mouse, because there are no underlined letters.
- **The window keeps the keyboard while a menu is open (4.3).** In the tests the driver sees to that, as a window system does. Qt's `offscreen` platform gives the keyboard to
  every window that appears, also to a menu, and never back
  ([offscreen](https://github.com/qt/qtbase/blob/6.11/src/plugins/platforms/offscreen/qoffscreenwindow.cpp)). While a menu is open, Qt ignores that on Linux and Windows, but
  not on macOS ([QApplication](https://github.com/qt/qtbase/blob/6.11/src/widgets/kernel/qapplication.cpp), `notifyActiveWindowChange`), so on GitHub's Mac nobody had the
  keyboard after a menu. Leaving out the same step on Linux made the same seven tests fail.
  - **A writer's Mac is not like that.** There Qt uses `cocoa`, which never says that a menu has the keyboard
    ([cocoa](https://github.com/qt/qtbase/blob/6.11/src/plugins/platforms/cocoa/qcocoawindow.mm), `windowDidBecomeKey`), and the menus of the menu bar belong to the system. It
    was tried on GitHub's Macs with macOS 15, with the menus of the system, keys and clicks from System Events, and a mouse. After Escape in File, Edit and View, and after Undo and
    Select All in Edit, the page had the keyboard and the next letter arrived. Command-Z worked too, also after a menu. On three machines, Undo and Escape followed 0.1 to 1
    second after the menu had opened. Écrit made no mistake in any of this. For comparison, a bare window of Qt did Undo and Escape, and TextEdit did Undo, without a mistake too.
  - **The driver is not for `cocoa`,** and does not start there. It calls `processEvents` after each command, and on a Mac that takes events which a menu of the system
    waits for ([event dispatcher](https://github.com/qt/qtbase/blob/6.12/src/plugins/platforms/cocoa/qcocoaeventdispatcher.mm)). In 2 of 30 tries with the driver, Undo in the
    menu was held up for more than six seconds, until the next key came. The program itself never calls it.
  - **The program does not fetch the keyboard back by itself.** On Wayland a menu does get it, and Qt gives it back
    ([wayland](https://github.com/qt/qtbase/blob/6.11/src/plugins/platforms/wayland/qwaylanddisplay.cpp)). Somebody who goes to another program while a menu is open would have
    the keyboard taken away from that program.
- **A test that fails is quick about it and says why.** Waiting ends as soon as the window has shown the same for 20 seconds. A program that does not answer writes down where
  each of its threads is, and so does pytest with a test that takes too long
  ([pytest](https://docs.pytest.org/en/stable/how-to/failures.html)).
- **A kill at any moment costs nothing that was called safe:** `tests/program/test_kills.py`, 32 times in CI, by hand with `ECRIT_KILLS=500`.

### D13. No limit that a writer can reach
Decided by the owner on 2026-12-25: Écrit does not limit how large anything is that a writer makes. Three such limits were built in and go away:

| Limit until now | What happens in its place |
|---|---|
| A script file of more than 32 MB is refused | A file of any size is opened. Whether it is text is looked at piece by piece from the start, so a film that was picked by mistake is still refused at once, for what it is and not for its size |
| One edit that goes over the script more than 2,000 times, and over 64 GB in all, is refused | Écrit never refuses a change of its own for its size: replacing everywhere, combining two versions, a paste. Finding the place is cheap enough now, whatever the order of the changes is (see below) |
| When 200,000 edits wait for a disk that hangs, the oldest are dropped from undo | They wait for as long as it takes. Memory is the only end of that: a million edits that are steps of their own take 800 MB in the session, and 48 MB more for waiting. They are written in 4 to 6 s when the disk is back |

After damage, undo in a very large project could end earlier than it had to, because looking for more was too much work for one go. Three things did that. To put
something right cost a copy of the whole project each time, and after 150 times in a project of 130,000 paragraphs nothing was noted any more: now it costs as much
as what was put right. While something was missing, steps were forgotten after 10,000 edits that nobody could read again: now only such are forgotten that can be. And
after a repair only the last 12 or so points of such a project were looked at: now all are, in the background.

**How an edit of any size works** (`crates/ecrit-core/src/large.rs`). The limit was there because every new paragraph was compared with all others, every one that came
or went moved all rows below it, and every change in a long paragraph moved the text behind it. With 100,000 paragraphs, a new line behind each took up to 20 s.

- Between two edits a document stays a plain list, because that is what typing, reading and snapshots are quickest with. A letter costs what it did: 350 ns.
- An edit that has looked at or moved as many rows as going over the script 64 times has the rows in blocks of some 256 from then on, with an index that tells
  the block of each ID. A paragraph of more than 16 KB that one edit has changed 32 times is in pieces of 8 to 16 KB from then on. Fields work like the rows. At the
  end of the edit all of it is a plain list again. To change over costs about as much as those 64 times, so nothing has to guess in advance.
- So the work of an edit grows with its own size and that of the script, and not with one times the other, in whatever order the changes come. That holds for
  making it, undoing it and reading it back, and for a file from a stranger as well. Therefore there is no limit on either side.
- **Measured** with 100,000 paragraphs: a new line behind each takes 0.05 to 0.1 s down, up or in any order. 100,000 words replaced in one paragraph of 3.5 MB take
  0.1 to 0.3 s. `crates/ecrit-core/tests/size.rs` counts the work, and `src/large_tests.rs` compares random edits with the same commands one by one.
- Looked at first: a gap buffer is the quickest while changes are close together and slow when they are not, and ropes and piece tables are even throughout
  ([Crowley](https://cs.unm.edu/~crowley/papers/sds.pdf), [a comparison of 2023](https://coredumped.dev/2023/08/09/text-showdown-gap-buffers-vs-ropes/)).
  A rope for everything would have made typing, snapshots and every reader slower or more complicated, for something that one edit in many thousands needs.
- A split tells whoever shows the script the ID and kind of the new paragraph, and no longer its text.

**How a script file of any size is read.** The core looks at every piece while it comes from the disk (`fountain::Look`), so a film is refused at its first megabyte. The
beginning is judged for control characters too, once 16 MB of it are there: a disk image can be nothing but zeros, and those are UTF-8. A script of 100 MB with
1.7 million paragraphs, in a release build and without the page: read in 1.8 s, a word replaced in 420,000 places in 0.3 s, opened again in 3.3 s, undone in 0.4 s, with
1.7 GB of memory (`crates/ecrit-store/tests/size.rs`). What is left as an end is the memory of the computer: a text file larger than that cannot be opened. The page is
slower than all this. With 10 MB, Qt takes 2 s to lay it out and 70 ms for a letter, which is no matter of the store.

**What stays are bounds for files that are damaged or made to do harm.** A few bytes can say that they unpack to a gigabyte, and without a bound such a file would
take all memory of the computer. These bounds grow with the size of the file, and Écrit writes everything so that it is within them, however large. A test makes
sure of that with sizes far beyond any real script. If a bound ever stands in the way of something that Écrit made itself, that is a mistake in the bound.
FORMAT.md, "Bounds", says of each why nobody gets there, and these tests show it:

| Bound | Test |
|---|---|
| 16 MB, or 16 times its size, out of one packed value | `megabytes_of_the_same_letter_come_back`, `a_large_edit_is_no_problem` |
| 32 times its size, for all that is read together | `however_much_there_is_all_of_it_is_read_back`, `no_pack_is_smaller_than_what_is_in_it_allows` |
| 100 points and 100,000 documents to look for a good point | `a_project_with_very_many_documents_is_read_like_any_other`, `where_nothing_is_missing_older_steps_are_read_again` |
| The work of finding out whether edits lead to a point | `undo_goes_through_every_place_that_the_edits_lead_to` |
| The steps of SQLite for one query | `looking_at_every_row_takes_far_fewer_steps_than_allowed` |
| A gigabyte in one value, which is SQLite's own | `an_edit_that_is_too_large_for_sqlite_is_written_all_the_same` |
| None: one edit, one file, edits that wait | `a_script_beyond_any_real_one`, `a_disk_that_is_away_for_hours`, `crates/ecrit-core/tests/size.rs` |

## Risks

- **Undo with parts is easy to get subtly wrong.** A slow, simple model of D3 runs beside the real one: a million random edits, undos, redos, restarts and
  changes of the open draft, without a difference.
- **The history has just been repaired and is changed again.** Its tests, the model test, the hostile files and the flipped bytes all run again, and a second
  agent attacks it again.
- **Typing gets slower through one more layer.** The limits of step 1 stay, measured with the list, the word count and the history running.
- **Too much at once.** Five jobs, each for a fresh agent, each ending with the program running.
