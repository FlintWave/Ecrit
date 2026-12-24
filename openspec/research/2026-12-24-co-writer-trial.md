# Research: can live co-writing be attached later?

Trial of 2026-12-24 for task 5.2 of `typing-core`. The code is on `trial/co-writer` and is thrown away.

We build the script as our own Rust document and assume that Loro can be put beside it later without rebuilding the core or the page. That held in the real stack, and no stored format has to change now. Speed and undo failed their criteria and are real work for the co-writing stage.

## What was built

The commands of each record are written into a Loro document beside the script. A co-writer's updates come back as ordinary commands with origin `CoWriter`, and `ScriptPage.apply` draws them. The simulated co-writer types, erases, splits, joins, moves scenes, deletes, pastes and changes line types, while a writer works on the page through real key and input method events, with paste and emoji. Each session had 4,200 paragraphs, 16,000 keys a side and about 20 updates under way in each direction.

The core gained about 135 lines and `script_page.py` was not touched. Versions: Loro 1.21.2, PyO3 0.30.1, PySide6 6.12.1, Python 3.15.2. Release build, Qt offscreen, on a Ryzen 9 9950X shared with other work.

## Results

| Criterion | Result | Measured |
|---|---|---|
| 1. No key over 16 ms | **Failed** | 57.5 ms at worst, for a key pressed just as an update starts |
| 2. All copies identical | **Passed** | Text, types and IDs equal in page, script, Loro and both of the co-writer's copies after every run |
| 3. The cursor never jumps | **Failed once** | 1 jump in 62,000 updates with a rule for splits and joins; 15 and 4 in two sessions without it |
| 4. Undo takes back only one's own work | **Failed** | Today's core right in 0 of 12 runs, Loro's undo manager in 9 of 12 |

**Speed.** The delay is Loro's import, which gets slower the longer both people type without either pausing for a full round trip. With no pause at all, 216 of 7,672 keys pressed at the worst moment took over 16 ms. With a pause every 1,000 keys the worst was 14.2 ms, or 17.9 while the machine was busier. Without the time spent in Loro and the core, the same keys stayed under 11 ms, so Loro has to run off the interface thread. Keys with no update arriving took 9.6 ms at worst in the final runs, though two reached 16.0 and 16.5 on the busier machine.

**Cursor.** Loro reports a split as deleted text and a new paragraph, so the cursor stays behind when the co-writer splits or joins the writer's paragraph. The rule notes in Loro where a split came from, and the script then gets a real `Split`. It failed once, on a split it could not recognize.

The page adds two problems. `apply` always scrolls to the cursor, so the writer's line moved on the screen in 16 of 24 updates, and one distant letter pulled back a page that was scrolled away for reading. A few lines in a subclass cured both. Unfinished input method text also disappears if the co-writer splits or deletes that paragraph, so updates should wait until it is finished.

**Undo.** Today Ctrl+Z removes the co-writer's edit when that is the newest. Leaving those edits off the stack is not enough, because stored positions go stale: undoing "MINE" after "Then " was typed earlier in the line gave "Then Anna opens the MINE slowly." Loro's undo was right whenever both only typed letters, but undoing an Enter deleted the words the co-writer had typed below it. The core would have to:

1. log the co-writer's records without making undo steps of them;
2. find a step's records by step number, because they no longer stand next to each other;
3. adjust the positions in waiting undo commands after each co-writer's edit, and spare the co-writer's words when an undo removes text or paragraphs around them.

Undoing splits, joins, moves and type changes by paragraph ID already worked in small examples. Point 3 was not built, so it is unproven.

## When two people edit the same place

"List" is one Loro text per paragraph. "Flat" is one text for the whole script, and "flat with order" adds a list that gives the order of the paragraphs.

| A does | B does, unseen | Result |
|---|---|---|
| Enter before "the door" in "Anna opens the door slowly." | types " and quietly" at the end | List: "Anna opens and quietly / the door slowly." Right with the rule and in both flat layouts |
| the same Enter | the same Enter | List, even with the rule: "the door slowly." twice. Flat: an extra empty line |
| joins "The dog barks." to the line above | types in it | List: B's words are lost. Right with the rule and in both flat layouts |
| deletes "The dog barks." | types in it | List: B's words vanish silently, though Loro still holds them. Flat: they land at the end of the line above |
| moves a scene | types in it | Right, except in flat, where the words stay at the old place |
| moves a scene | adds a line in it | Every layout: the new line stays behind, in the scene before |
| moves a scene up | moves it down | One copy, in B's place. Flat: the scene appears twice |
| replaces "slowly" with "fast" | with "hard" | Every layout: "fasthard" |

The split problem can therefore be solved without losing scene moves, by the rule or by flat text with an order list. Both flat layouts also ended with equal copies on the page in runs of 1,500 keys. My translation for them was crude and slow, with 5 cursor jumps each, so their speed and cursor are not judged here.

## What has to change now

Nothing in commands, records, notices, IDs or the undo log. In Rust-only runs, replaying 127,752 records, 57,483 of them the other side's, rebuilt every script exactly.

The trial relied on random IDs that return after undo or cut and paste, on commands that name IDs, on splits, joins and moves recorded as themselves, and on one ordered log with an origin on every record. Those should stay.

`Record.step` is required, but a co-writer's edit belongs to no undo step. A later record format can settle that, since no older log will contain such an edit. Making the field optional before step 3 would be tidier and is not necessary.

## What can wait

- The undo changes, and a core function that applies outside commands and moves the selection along.
- Loro on its own thread. Its commands must then be adjusted for letters typed meanwhile, and `Record.base` says which version an edit was made to.
- Rules for deleted lines, double splits and new lines in a moved scene, with a way to offer lost words back.
- The scrolling in `apply`, which is needed sooner if changes from an outside file are drawn while someone writes.

## Not tested

A laptop, a visible window, a real input method, a real network, more than two people, reopening a shared script, one undo across outline and page, Loro on its own thread, and the undo described above.
