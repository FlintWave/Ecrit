# Research: taking in changes made outside Écrit

Trial of 2026-12-24 for step 3, with throwaway Rust prototypes and a copy of the core. Numbers are measured unless a source
is named.

## Conclusions

**It works, with matching and combining code of our own and five changes to the design.** The prototype is about 3,300
lines of Rust.

1. **Matching.** Find runs of equal paragraphs that stand only once, then pair what lies between them. That made 0.07
   wrong matches per 1,000 paragraphs. The move detection of `similar`, which the design names, made 1.39.
2. **Combining.** In 240,000 random triples the result never depended on which side came first, and the core's commands gave
   exactly that script and undid it in one step. With IDs known, no words were lost. By text alone, 36 scripts
   lost something, nearly always a heading that stood twice.
3. **"Either computer gets the same result" is not true as designed.** Each computer knows its own side by ID and the other
   only by its text. If it uses what it knows, the two results differ in 13% of small collisions and in 55% of whole
   scripts. Both sides need the same information.
4. **Never compare with the last save.** When the file came from an older save, that would have removed words written here in
   497 of 500 runs, 316 words on average.

## How others do it

| Who | What they do | What goes wrong |
|---|---|---|
| `similar` 3.3.0 (12 Dec 2026) | `EditScript` finds moves, splits and joins, after [BDiff](https://arxiv.org/html/2510.21094v1) (Oct 2025) | The paper: 82% of moved blocks right, trouble with "multiple similar code blocks" |
| [GumTree](https://core.ac.uk/download/49605104.pdf) (2014) | Matches equal subtrees, then parents that share enough | Finds little once most lines change. No crate of that name |
| [diff3](https://www.cis.upenn.edu/~sanjeev/papers/fsttcs07_diff3.pdf) (2007) | Aligns both versions with the old one | Shown not to be idempotent. Edits far apart can clash when lines repeat |
| [git `ort`](https://git-scm.com/docs/merge-strategies) (2.50) | Histogram diff, renames of files | "only the heads and the merge base are considered". No moves inside a file |
| [Obsidian](https://obsidian.md/help/sync/troubleshoot) | diff-match-patch, or a conflict file since 1.9.7 | "may sometimes create duplicate text". Users [report](https://forum.obsidian.md/t/obsidian-sync-incorrectly-duplicates-sections-of-files/94732) it (2025) |
| [Joplin](https://joplinapp.org/help/apps/conflict), [Dropbox](https://help.dropbox.com/organize/conflicted-copy) | Keep a second copy | All the work is left to the user |
| Word | [Compare](https://learn.microsoft.com/en-us/answers/questions/5854440/comparison-tool-incorrectly-recognizes-moves-as-ad) can mark moves | A user reports many moves shown as cut and added |
| Beat (commit 239a783) | diff-match-patch, to show versions | I found no code that combines |

Highland's makers [rebuilt their syncing](https://blog.quoteunquoteapps.com/one-year-of-writing-with-highland-pro/) (21 Apr
2026) without saying how two versions are treated. I found no rules published by Standard Notes, and Pandoc has no compare.

## Matching

3,600 edited files with 5.7 million paragraphs, each written to Fountain and read back. The six scripts were new to the test, but four are later
drafts of scripts I tuned on. Wrong / missed per 1,000 paragraphs:

| Edits per file | Line diff + gaps | `EditScript` | `EditScript` + our rules | Scene tree (GumTree) | **Unique runs + gaps** |
|---|---|---|---|---|---|
| 8 lines, a word or two each | 0.01 / 0.6 | 0 / 0.2 | 0 / 0.5 | 0 / 0.8 | **0 / 1.2** |
| 8 lines replaced by others | 0.01 / 4.9 | 0.01 / 4.5 | 0.01 / 6.8 | 0 / 5.1 | **0 / 7.3** |
| 8 scenes moved | 1.56 / 86 | 1.43 / 2.1 | 0.01 / 0.2 | 0 / 0 | **0.01 / 0.4** |
| 8 scenes moved and edited | 1.61 / 82 | 2.11 / 5.6 | 0.06 / 2.1 | 1.54 / 3.0 | **0.03 / 2.9** |
| 8 swaps of scenes with one heading | 6.70 / 51 | 7.30 / 2.0 | 1.03 / 0.3 | 0 / 0 | **0 / 0.2** |
| 1 character renamed | 0.03 / 43 | 0 / 37 | 0 / 0.1 | 0 / 55 | **0 / 0.1** |
| 8 splits; 8 joins | 0.03 / 1.3 | 0.02 / 0.6 | 0.01 / 0.2 | 0.04 / 2.2 | **0.02 / 0.2** |
| Another program's layout | 0 / 15 | 0.51 / 2.4 | 0.03 / 0.3 | 0 / 17 | **0 / 0.1** |
| An evening's work, 43 edits | 0.68 / 22 | 0.70 / 2.8 | 0.05 / 2.8 | 0.34 / 5.6 | **0.03 / 4.5** |
| A new draft, 600 edits | 13.8 / 269 | 17.2 / 143 | 2.91 / 56 | 3.02 / 229 | **1.45 / 71** |
| **All 20 kinds** | 1.18 / 30 | 1.39 / 8.9 | 0.18 / 3.0 | 0.24 / 19 | **0.07 / 3.9** |
| Wrong headings, of 320,920 | 1,555 | 1,694 | 214 | 116 | **82** |

The library plus our rules needs the same rules, saves about 110 lines, and gets 2.6 times as many wrong. We still use
`similar` for its histogram diff in very large gaps.

**Published drafts,** five pairs from [their author's site](https://johnaugust.com/library), read on this computer only. No right
answer exists. I judged 70 random matches whose words had changed: 69 looked right, one heading was doubtful. Of the later
draft's words 58 to 92% were recognized, between two episodes of one series 21 to 24%, between unrelated scripts under 1%.

## Combining

| 120,000 random triples each, 1 to 8 edits a side | IDs known on both sides | Text only |
|---|---|---|
| Scripts that lost words | 0 | 36: 23 a repeated heading, 4 a transition, 4 a name, 5 others |
| Some words twice, and nothing said about it | 0.4%, 20 scripts | 1.7%, 134 scripts |
| Swapped sides give another script; an unchanged side changes something | 0; 0 | 0; 0 |
| The core or its undo differs | 0 | 0 |
| A line under another speaker; under a neighboring heading | 0; 0.8% | 62; not checked |
| Combined again after the app forgot the first time: a note is added | 2.8% | 2.5% |

- I went through every flagged loss. A name that one side replaced everywhere does not count as lost.
- **Whole scripts,** 750 triples: no words lost.
- **Three computers** passing files in any order, 10,000 runs: always one script in the end.
- **Typed meanwhile,** 9,872 runs: no word lost, and the words of the paragraph being typed in never changed.
- **git `merge-file`** put conflict marks into 1,905 of 3,000 small triples and 350 of 400 whole scripts. What it did merge was good: no
  words lost, 6 scripts with doubled words, 37 with a line under another name or run into the next. Ours had something to look at in 712 and 152.

| Median time, desktop busy with other work | 4,200 paragraphs | 21,000 |
|---|---|---|
| Evening's work: match both sides, combine, plan | 18 + 3 + 2 ms | 101 + 13 + 13 ms |
| Another script entirely; all lines shuffled | 52; 52 ms | 413; 700 ms |
| The core applies it: evening's work; new draft | 0.5; 11 ms | 2; 341 ms |
| Brought up to date with typing: evening's work; new draft | 4; 10 ms | 22; 136 ms |
| Memory on top | 4 to 8 MB | 21 to 37 MB |

## Hard cases

Output of the prototype from text alone. Names and lines share a row here. The messages are my proposal.

| Case, and what the writer sees | Shared version | Here | On disk | Combined |
|---|---|---|---|---|
| **1. One line changed on both sides.** "One line has two versions. The other is in the note below it." | INT. KITCHEN<br>ANNA: He said he would be here by noon. | INT. KITCHEN<br>ANNA: He said he would be here by noon, and he is not. | INT. KITCHEN<br>ANNA: He swore he would be here by noon. | INT. KITCHEN<br>ANNA: He said he would be here by noon, and he is not.<br>[[Other version: He swore he would be here by noon.]] |
| **2. One line written anew on both sides.** "Both versions have a new line in Kitchen. They stand one after the other." | INT. KITCHEN<br>ANNA: He said he would be here by noon. | INT. KITCHEN<br>ANNA: Three hours I have been standing here. | INT. KITCHEN<br>ANNA: Noon, my foot. | INT. KITCHEN<br>ANNA: Three hours I have been standing here.<br>ANNA: Noon, my foot. |
| **3. Scene cut on disk, changed here.** "Harbor was removed in the other version. It stays, because you changed it." | INT. KITCHEN<br>ANNA: He said he would be here by noon.<br>EXT. HARBOR<br>BEN: I can't go back there after what she said. | INT. KITCHEN<br>ANNA: He said he would be here by noon.<br>EXT. HARBOR<br>BEN: I can't go back there after last night. | INT. KITCHEN<br>ANNA: He said he would be here by noon. | INT. KITCHEN<br>ANNA: He said he would be here by noon.<br>EXT. HARBOR<br>BEN: I can't go back there after last night. |
| **4. Scene moved to two places.** "Cellar was moved in both versions. It stands at the end now." | INT. HALL<br>The clock has stopped.<br>INT. CELLAR<br>Something drips.<br>INT. ATTIC<br>Boxes of old letters. | INT. CELLAR<br>Something drips.<br>INT. HALL<br>The clock has stopped.<br>INT. ATTIC<br>Boxes of old letters. | INT. HALL<br>The clock has stopped.<br>INT. ATTIC<br>Boxes of old letters.<br>INT. CELLAR<br>Something drips. | INT. HALL<br>The clock has stopped.<br>INT. ATTIC<br>Boxes of old letters.<br>INT. CELLAR<br>Something drips. |
| **5. New name on disk, writing here.** "Anna is now called Clara. One new line still says Anna." | INT. KITCHEN<br>ANNA: He said noon.<br>BEN: Noon where?<br>ANNA: Very funny. | INT. KITCHEN<br>ANNA: He said noon.<br>BEN: Noon where?<br>ANNA: Very funny, Ben.<br>Anna laughs. | INT. KITCHEN<br>CLARA: He said noon.<br>BEN: Noon where?<br>CLARA: Very funny. | INT. KITCHEN<br>CLARA: He said noon.<br>BEN: Noon where?<br>CLARA: Very funny, Ben.<br>Anna laughs. |
| **6. Paragraph split on disk, word changed here.** "One paragraph was split." | INT. HALL<br>The lights go out. Somewhere below, a door slams. | INT. HALL<br>The lights go out. Somewhere above, a door slams. | INT. HALL<br>The lights go out.<br>Somewhere below, a door slams. | INT. HALL<br>The lights go out.<br>Somewhere above, a door slams. |
| **7. One of two equal lines gone.** "One line was removed." | INT. OFFICE<br>BEN: Yes.<br>ANNA: All of it?<br>BEN: Yes.<br>ANNA: Would you do it again? | as shared | INT. OFFICE<br>ANNA: All of it?<br>BEN: Yes.<br>ANNA: Would you do it again? | INT. OFFICE<br>ANNA: All of it?<br>BEN: Yes.<br>ANNA: Would you do it again? |
| **8. Scene copied, the upper one changed.** "One scene was added." | INT. BAR<br>Ben counts his coins twice. | as shared | INT. BAR<br>Ben gives up and goes home.<br>INT. BAR<br>Ben counts his coins twice. | INT. BAR<br>Ben gives up and goes home.<br>INT. BAR<br>Ben counts his coins twice. |
| **9. No shared version.** "No shared version was found, so nothing was removed. Three places are marked." | unknown | INT. BAR<br>Ben counts his coins twice.<br>A phone rings. | INT. BAR<br>Ben counts his coins again.<br>The jukebox starts. | INT. BAR<br>Ben counts his coins again.<br>[[Other version: Ben counts his coins twice.]]<br>The jukebox starts.<br>A phone rings. |
| **10. File from the laptop, which never saw today's line.** "One line was changed." | INT. KITCHEN<br>ANNA: He said he would be here by noon. | INT. KITCHEN<br>ANNA: He said he would be here by noon.<br>BEN: I wrote this today. | INT. KITCHEN<br>ANNA: He said he would be here by one. | INT. KITCHEN<br>ANNA: He said he would be here by one.<br>BEN: I wrote this today. |

**No right answer.** In 2, 7 and 8 the file does not say which line is which. The words are right either way, but notes and
history may hang on the other "Yes" or the other copy, or stay with a line that is gone. Asking would not help, so the app does not. In 4 it has to choose one place.

**It asks** when the file is an older version ("Keep today's script" or "Go back to Tuesday's"), when less than 40% of
the words are recognized ("This looks like another script"), and when the file holds git's conflict marks.

## For the plan

**Which version to compare with,** in this order:

1. The file is in the history. The last version, or one already combined: nothing to do. Any other: an older version, ask.
2. `data/` describes it. Compare the counts below. If one contains the other, take the newer. If not, combine from the newest version
   both contain.
3. Nothing describes it. Take the version in the history that has the most paragraphs in common with it and the fewest that it lacks. In 500 runs
   with 60 saves that was the right one 454 times, and the combined words were the same in 491.
4. No history: keep everything, equal lines once, and mark the rest.

**What `data/` records.** One small file per computer, `data/computers/<random number>.json`, which only that computer writes, so
a cloud service never has two versions of it. For each draft:

- the SHA-256 of the script as last saved, and of the ten saves before;
- **counts:** the number of the newest save it contains from each computer, such as `{"a1": 412, "b7": 96}`. They always tell older, newer and
  parted versions. A list of recent saves is too short after a day offline;
- the paragraph IDs in order, and which paragraphs are marked.

A computer that lost its history takes a new number. The history keeps every version written or read, with hash, counts and IDs.

**Rules for matching,** in this order:

1. Compare words without capitals, punctuation, emphasis and line breaks. Use IDs only if `data/` describes both sides, otherwise text for both.
2. Runs of equal paragraphs that stand once on each side, the heaviest first. Out of order a run needs about six uncommon words, or a heading with a
   line under it.
3. Between matched neighbors, the best pairing in order, with 40% of the words shared, or 60% in short lines.
4. A line that moved and changed needs six words, 60% shared, and a clear lead over the next candidate.
5. Two neighbors that make up one old paragraph are a split, the reverse is a join. The first keeps the ID.
6. A name goes with its speech and a heading with its scene. Other lines under four words need a matched neighbor or the same scene.
7. A word replaced throughout is a new name and counts as the same word. Then match again.
8. IDs for new paragraphs come from the file's hash and their position, so every computer gives the same ones.

**Rules for combining:**

1. The longer script goes first, then the alphabet decides. "First" never means "here".
2. Changed on one side: take that. Quotes, dashes and line breaks alone give way to changed words.
3. Changed on both: the first stands, and the other goes into a **Fountain note** after the speech or line. A note does not print, makes no empty
   scene, and survives in any program.
4. A new name goes into the other side's version of the same line, not into its new lines.
5. A split or join is applied to the other side's words. If it does not fit it is dropped, because it holds no words.
6. Removed on one side, changed on the other: it stays, with its speech if the name was removed, and with its scene if all of that was. A
   move or a new name alone is no change.
7. A moved or new paragraph stands behind the one it followed. New lines stay in their scene, and new scenes go between scenes.
8. The same new lines on both sides stand once.
9. No line stands under a name it had on neither side. If it would, its own name is repeated above it.

It runs on snapshots in the background. If the script has changed by then, the same rules join the result with the live script, by ID, with the
snapshot as the old version and the live words standing. That repeats until nothing changed meanwhile. Then the commands run as one `OutsideFile`
step, but not while an input method is composing.

**What the design should change:**

1. The rules above in place of "uses the `similar` library".
2. One file per computer with counts in `data/`, in place of "the recent saves it came from".
3. "Both versions are kept and shown" means a note in the script file.
4. "Either computer gets the same result" needs matching rule 1.
5. "Combining twice adds nothing" needs the hash of every combined file in the history.

**Limits.** A line replaced by quite another one is a new line to us. By text alone, one of two equal headings can go, a line that one side wrote
again in the same words can go if the other side removed it, and in one run a joined line ended up with another speaker. A new draft of 21,000 paragraphs holds up
typing for about half a second. With three computers, one may never have seen the shared version (3% of runs), and then uses the nearest it has.

**Tests to keep:** the generator with known answers, at most 0.1 wrong per 1,000 overall and 2 for a new draft; 10,000 triples in each build and
100,000 at night with every check above; three computers; typing meanwhile; the hard cases; a script of one line repeated; time at 4,200.

**Not tested:** the app's own Fountain reader, real cloud services, comics, title pages, plan documents, a laptop, macOS, Windows.

Prototypes: `2026-12-24-match-trial.tar.gz` beside the earlier ones, without the scripts.
