# Design

Rules, scores and hard cases: `openspec/research/2026-12-24-outside-changes.md`. The prototype that was measured there is in the
owner's prototype folder (`2026-12-24-match-trial.tar.gz`). It is the model for behavior, not code to copy without reading.

## Parts

| File | Does |
|---|---|
| `crates/ecrit-core/src/combine/mod.rs` | The public face, and which version goes first |
| `.../combine/likeness.rs` | How alike two paragraphs are, by their words |
| `.../combine/matching.rs` | Which paragraph is which |
| `.../combine/lines.rs` | One list of everything that is in any version |
| `.../combine/moved.rs` | Words that a side has in another paragraph than before |
| `.../combine/merging.rs` | What each line says in the end |
| `.../combine/order.rs` | Where each line stands |
| `.../combine/plan.rs` | The commands that turn the live script into the result, and following the cursor through them |
| `.../combine/findings.rs` | What a person has to know |
| `.../combine/title.rs`, `names.rs`, `new_ids.rs`, `script.rs`, `texts.rs` | Title pages, new names, IDs, scenes and speeches, single texts |

```rust
pub fn match_paras(old: &[..], new: &[..], stop: &AtomicBool) -> Result<Matches, Stopped>;
pub fn combine(shared: Option<&Version>, one: &Version, other: &Version, stop: &AtomicBool) -> Result<Combined, Stopped>;
pub fn commands(live: &Snapshot, combined: &Combined) -> Result<Changes, Refusal>;   // `one` was the live script

pub struct Version { pub paras: Vec<Paragraph>, pub fields: Fields, pub ids_are_known: bool, pub live: LiveScript }
impl Version { of_script(&Snapshot, &Source), of_file(&Opened), goes_before(&Version) }
pub struct Combined { pub paras: Vec<Paragraph>, pub fields: Fields, pub findings: Vec<Finding>, .. }
pub struct Changes { pub commands: Vec<Command>, pub findings: Vec<Finding> }        // place_after(live, place)
```

**How it differs from the first sketch**

- `commands` needs no snapshot from the start: `Combined` remembers the version that was given as `one`.
- `Version::of_script` gives the live script as its file will be read. A file cannot say everything (a speech without a name comes back
  as action), and without this such things would look like changes from outside. Its IDs are the ones to record beside a saved file. It also
  carries the script itself where the two differ, and `commands` translates the result back, so that this difference is never a change.
- The library `similar` is not used. It would have helped only in gaps of more than 250,000 pairs. Those are cut into pieces, and only
  equal paragraphs are paired in them, which took about 20 lines. Two scripts of 21,000 paragraphs with nothing in common take 0.2 seconds.
- The order is not worked out from anchors, as in the prototype. The second version is woven into the first in a single row, so nothing
  can end up twice or in a circle.
- By words alone nobody can tell a line that was moved from one that was taken out and written again elsewhere. If the other side
  removed it, a single line in other surroundings stays (D1). A scene or several lines that moved together go, as with known IDs.
- If one side has all that is new on the other, and putting the words together gives exactly that side, it is the result as it is.
  So combining again changes nothing in nearly all cases, also when the app has forgotten that it did so before.

## What the app has to do

**Before.** Find the newest version that both contain. Give the live script as `Version::of_script`, and record the IDs of exactly
that version beside every file it writes: they are those of the paragraphs that somebody else reads there. Ask the person first when
the file is an older version, when `Matches::recognized` is under 40, or when it holds git's conflict marks.

**After.** Work out `commands` for the script as it is now. If it changed before they are run, work them out again. Run them as one edit
with the origin `OutsideFile`, with `place_after` for the cursor, and not while an input method is composing.

- The title page is among the commands, as `set_field`. So one undo brings back the script and the title page. The live draft has to have been
  started with the fields of its file (`Opened::draft`), or its title page counts as removed.
- It has to remember every version that it combined (`safe-saving`), and take the newest of them for the shared one. Then combining once more
  changes nothing. With the old shared version it adds a note or moves a line in about 1% of heavily edited scripts with known IDs, and in 3
  to 4% by words alone. Ten times more with the old one loses nothing either. With known IDs hardly anything is added each time (3 of 20,000
  scripts), by words alone a short line in another place is (1 to 2%), because both people may have written it.
- Running the commands takes longer the more places change: 1 to 30 ms for a film (4,200 paragraphs), but 6 seconds for 100,000 paragraphs that
  are all in another order. Time and size are under D8.
- After combining by words alone, a paragraph that is new on this computer keeps its own ID here and has the common one elsewhere, until
  the IDs of the saved file are exchanged.
- When both computers have combined the same two and still differ, `goes_before` tells which script to take.

## Decisions

### D1. Words are never lost
Every word that either side has and that neither side removed on purpose is in the result. Where a rule cannot decide, both are
kept. A wrong match is worse than a missed one.

The long runs of task 4.1 showed that this takes more than deciding line by line:

- **Equal lines are counted.** A script has "CUT TO:" or "Yes." many times, and one of them says nothing about which it was. So the result
  has as many as the changes of both sides add up to. One that was joined to another line, cut in two or has a new name in it counts, too.
- **Words that a side put into another paragraph stand once.** If the other side changed the paragraph that they came from, both paragraphs
  are decided together: the version of the side that moved them stands, and the other goes into a note. Four words in a row are known
  again anywhere. Two are enough within 24 paragraphs, if they were at an end of the one and are at an end of the other, and a single one
  only directly beside. Fewer would find "in the" everywhere. A name over a speech is never taken for moved words.
- **Words that both have in another paragraph are counted, too, if one side kept the line that they were in.** One side joins a line to the
  paragraph above it, and the other writes the same words there and keeps the line. Both paragraphs say the same and stand once, so the line would
  go though one side has the words twice. If fewer stand than the changes of both add up to, the line stays as the side has it that kept it. A
  paragraph and its other version in the note below count as one place. A finding says that the line stays: `Kept` if the other side has nothing
  of it any more, otherwise `NotCut`, or a note with the other version. The scripts do not tell a line that was joined from one that was taken
  out while the same words were written elsewhere, so a line too many may stand. A single word that is not directly beside the paragraph goes as
  before, and `Removed` or `Changed` tells of it.
- **A line that somebody took out and put back in the same words is still that line,** also with known IDs, because another program gives
  it a new one. But one of fewer than four words under another name is not: somebody else says "Yes." there.
- **A new scene number alone is no change.** Programs number all scenes by themselves, and "(CONT'D)" behind a name as well, and that must not bring
  back what the other side took out. So if one side makes `#4#` of `#2#` and the other removes the heading, it goes, and `Removed` tells of it.
- **If one side changed nothing, the result is the other side as it is.** No rule is asked.
- **Of equal headings, what stands under them tells which is which.** A new scene is not the old one because it has the same heading. With known
  IDs that is so even if it stands at the same place.

Words can stand twice where both sides put them somewhere else: each joined the same line to a different paragraph, or one took out "I don't
know." and wrote it again elsewhere. This happens to about 3 of 10,000 heavily edited scripts with known IDs. A finding names at least one of the
paragraphs each time, but none says that the words stand twice.

By words alone, the rule about numbers can take a new heading for the old one. One person copies `INT. HUT #4#` above a new scene and makes a plain
line of `INT. HUT #2#` below it, and the other removes that heading. The copy counts as the old heading with another number, and goes. The text of the
scene stays, and `Removed` stands at the place. The long runs show this once in 20,000 heavily edited scripts (real scripts, seed 10000517), never with
known IDs.

By words alone there is something that no program can know. One person takes out "CUT TO:", and the other takes it out too, writes a new passage and ends
it with "CUT TO:". The three files are the same as if the second person had left the line alone and written around it, so it goes. This
happens to 3 to 10 of 100,000 heavily edited scripts, only with short lines, and never with known IDs. The tests count it apart from losses that
the files show. Those are zero. To keep such a line always would mean that nobody can take out a short line any more.

### D2. No side is "here"
The order of the two versions never changes the result. Which one goes first is decided by their words alone. If the IDs of only one
side are known, they are not used for either.

### D3. The other version of a line goes into a note
A Fountain note directly below: "Other version: ...". It does not print. A note that an earlier combining made is recognized, so that
combining again adds none. Every line has its own note, even if two lines have the same other version. Marks such as `/*` and `[[` are
taken over whole or not at all, and never as letters inside another word.

### D4. The order of the rules
As in "For the plan" of the research note: eight rules for matching, nine for combining. Each has a name in the code and a test of
its own, and the numbers in them (40%, 60%, six words) stand in one place with the reason.

### D5. New paragraphs get the same ID everywhere
Their IDs come from a hash of the file and their position, so that two computers that take in the same file agree. An ID that is
already in the script is never given twice. The hash is FNV-1a with 128 bits, and what goes into it is written down in `new_ids.rs`. A live
script keeps the IDs that it has, so a paragraph that is new on this computer has the common ID only in the combined version.

### D6. One step, on the live script
`combine` runs on frozen versions in the background. `commands` then compares with the live script: what the writer typed meanwhile
stands. It is repeated until nothing changed in between. The commands are one edit with the origin `OutsideFile`.
A paragraph that nothing changed gets no command, so its cursor, notes and history stay. The words in which the cursor stands are followed
into the paragraph that they are joined to or cut into.

### D7. Titles, comics and plan documents
The title page is combined field by field by the same principle (project-backbone, D2). The other version of a field goes into a note at the
top of the script. A field that moved or has other capitals in its name is removed and added again, because no command does that. Écrit's own fields, whose
names start with a colon, are in no file: they are left out of every version, and no command and no finding names one.
A field that one side removed and the other emptied is gone. If both sides put the fields into another order, the one that comes first in the
alphabet is taken. It must not depend on how long the pages are, because the result is longer than either.
Comic scripts use the same rules, with a page or panel as the scene.
Automatic comic numbers are left out of the comparison (step 9 adds them). So all pages and all panels without a title have the same heading, and with
known IDs only the ID and the lines under it tell which one it is. By words alone, an empty panel that one side took out cannot be told from one that
the other put in: the heading goes in 1 of 1,000 comics, and no words with it.

### D9. A file that another program laid out anew
If at least 8 lines and 10% of a file differ only in quotes, dashes, line breaks, capitals of headings, "(CONT'D)" or blank lines, and
nothing says that it comes from the app, those differences are left out. Fewer are taken as changes that somebody made on purpose.

### D8. Time and size
Nothing takes more than about linear time and memory for real scripts, and a script of one line repeated 20,000 times, or two scripts
with nothing in common, stays under a second. It can be stopped from outside.

There is no limit on size: neither `combine` nor `commands` ever refuses or leaves out anything because a script is large. 150,000 paragraphs (about
35 films) take 2 seconds. What can refuse today is `Session::run`, which has a limit on the work of one edit (`Refusal::TooMuch`). It
goes away with D13 of `project-backbone`. Only thousands of separate places in one very large script reach it, because every command moves the rows
behind it. Nothing has changed then.

| The other side | Paragraphs | Commands | Work | Today |
|---|---|---|---|---|
| wrote something else, laid out anew, emptied, an evening | 42,000 | up to 2,400 | under 0.1 G | goes |
| put all lines into another order | 100,000 | 55,000 | 37 G | goes, in 6 s |
| the same | 150,000 | 77,000 | 77 G | refused |
| wrote a new line behind every line | 42,000 | 45,000 | 38 G | goes, in 3 s |
| the same | from about 54,000 | | over 64 G | refused |
| took out every second line | 100,000 | 64,000 | 72 G | refused |
| changed each line with the next one | 100,000 | 79,000 | 73 G | refused |

## Risks

- **Rules tuned on six scripts.** Scores are checked on scripts that were not used for tuning, among them comics and scripts in
  other languages.
- **A wrong heading takes a whole scene along.** Headings are scored on their own.
