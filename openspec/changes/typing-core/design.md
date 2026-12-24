# Design: typing-core

## Decisions

### D1. The core is told first
The page never edits its own text. It works out what the writer asked for, sends a command, and draws the
answer. The other way round (let Qt edit, then copy the change to Rust) is less code, but the core could not
refuse anything, and one missed case would leave two different scripts. A guard watches Qt's `contentsChange` for any
change that did not come from the core. In tests that is an error. In a release the change is sent to the core as an
ordinary edit and the page is redrawn from the core's answer, so words that arrive by an unexpected route, such as an
accessibility tool, are kept.

### D2. One entry point for ranges
Typing over a selection, pasting, dropping and committing an input method are all "replace this range with
this text". The core's `replace_range` turns that into named commands (delete, join, insert, split), applied together
as one undo step or not at all.

### D3. Offsets
The core counts Unicode code points. Qt counts UTF-16. The binding converts in both directions, so Python only
ever sees Qt's numbers. A line break inside a paragraph is `\n` in the core and U+2028 in Qt.

### D4. Time comes from outside
Undo steps depend on pauses, so callers pass `now_ms`. The core has no clock, which keeps tests exact.

### D5. Notices carry IDs
Every notice names paragraphs by ID. The page keeps a plain list of IDs, one per Qt block, in step with them.

### D6. Undo is recorded, not rewound
Undoing applies the reverse commands and moves a pointer. The log stays a straight line in time, which step 3
stores. Undone steps are kept when someone types afterwards, marked as set aside.

### D7. Drafts from the start
Every command names a draft, though this step has only one, so step 10 does not change the command format.

### D8. Whole lines keep what they are
A scene is its heading's ID, so ordinary editing must not move that ID onto something else.
- Erasing whole lines, from the start of one paragraph to the start of a later one, deletes those paragraphs. The
  paragraph after them keeps its ID, kind and text.
- Enter at the start of a paragraph with text puts a new empty paragraph above it. The words keep their ID.
- Joining an empty paragraph with the one after it removes the empty one.

### D9. Dragging text is one step
`move_range` moves a selection to another place. Whole paragraphs are moved as `MoveParas` and keep their IDs. Part of a
paragraph is taken out and put in as one group. Dropping a selection inside itself is refused with `Nothing`.

### D10. Only clean text gets in
Vertical tab becomes a line break inside the paragraph. Form feed, U+0085 and U+2029 start a new paragraph, like any line
ending. Other control characters except tab are dropped. This happens in `replace_range` and `Session::new`. A raw command
that still carries such characters is refused with `BadText`, so the page and the core cannot drift apart.

### D11. Records know their step
Each record carries the number of the undo step it belongs to, so undo works the same after reopening (step 3).

### D12. One record per edit
A record holds one whole edit: its commands, the step it belongs to, and the selection before and after. A history that
is cut off can then only lose whole edits. A step is named by its session and number, so later sessions never clash.
Step 3 adds the time of day when it stores a record.

### D13. A failed core still has the words
The binding keeps the last good script and brings it up to date from the notices of each finished edit. If the core
panics halfway, reading returns that script.

### D14. What a screenwriter expects
- **A deleted scene is gone.** Erasing or replacing several paragraphs, starting with the whole of the first, never leaves
  that paragraph's ID behind. The empty line that remains is a new Action. Text typed over them is a new paragraph
  of the first one's kind. Retyping inside one paragraph keeps its ID.
- **Backspace then Enter gives the line back.** If Enter comes at the exact spot where the previous edit joined two
  paragraphs, the second one returns with its own ID and kind.
- **Cut and paste keeps a scene whole.** `insert_paras` takes paragraphs with kinds and IDs. An ID already in the script is
  replaced by a new one, so a copy is a new scene and a moved scene is the same scene. It takes a range, like `replace`,
  so pasting over a selection is one undo step. Words left at either end of the range keep their own paragraph and ID.
  An ID that only the replaced range held counts as free, so pasting a scene over itself changes nothing about it.
- **A line break inside a paragraph survives copying.** Inside Écrit, copied words keep their Shift+Enter breaks. Other
  programs get ordinary line endings.
- **A word is a word.** One paragraph's words, selected without the line break and dropped among other words, are moved as
  words. Dropped between paragraphs, they move as a paragraph. A heading whose words were dragged away stays, empty.
- **A drop right beside the selection does nothing** when the selection is whole paragraphs or spans several. Part of one
  paragraph dropped at the edge of the next is a real move, and its words join that paragraph.
- **Pasted lines do not all become headings.** After a scene heading, transition, section, synopsis, comic page or panel the
  next pasted lines are Action. After a character or parenthetical they are Dialogue. After a page break they are Action.
  Other kinds repeat. Lines pasted at the start of a paragraph with words go above it. If that paragraph's kind is not
  one that repeats, they are Action, so pasting in front of a heading makes no new scene.

### D15. Left for later steps
One script is shown by one page. A second page on the same session is not supported until something needs it. Whether the
words parted from the middle of a heading stay a heading is settled with the Enter table in step 7.

From the co-writer trial, for step 3: `Record.step` becomes optional, because an edit from outside belongs to no undo step.
Drawing such an edit must not scroll the page or move the writer's line, which `apply` does today.

A page break can still hold typed text. Step 2, `fountain-file`, decides how one is typed around and written. It also
reads pasted plain text as Fountain, so that headings and names in it are recognised. Until then the rules in D14 decide.

## Interfaces

The names below were refined while building. `crates/ecrit-core` is the exact version. Additions: `replace_range_from`
takes the real selection so undo can restore it, `move_range`, `Record.step`, `Refusal::BadText`, and `labels()` for menus.

```rust
// ecrit-core
pub struct ParaId(u128);          pub struct DraftId(u128);
pub enum ParaKind { SceneHeading, Action, Character, Dialogue, Parenthetical, Transition, Lyric, Centered,
                    Section(u8), Synopsis, Note, PageBreak, CutText, ComicPage, ComicPanel }
pub struct Paragraph { pub id: ParaId, pub kind: ParaKind, pub text: String }
pub struct Place { pub para: ParaId, pub at: usize }                      // code points
pub enum Command {
    InsertText { draft: DraftId, at: Place, text: String },
    DeleteText { draft: DraftId, para: ParaId, start: usize, end: usize },
    Split      { draft: DraftId, at: Place, new_id: ParaId, new_kind: ParaKind },
    Join       { draft: DraftId, first: ParaId, second: ParaId },         // keeps the first one's ID and kind
    ChangeKind { draft: DraftId, para: ParaId, kind: ParaKind },
    InsertParas{ draft: DraftId, after: Option<ParaId>, paras: Vec<Paragraph> },
    DeleteParas{ draft: DraftId, ids: Vec<ParaId> },
    MoveParas  { draft: DraftId, ids: Vec<ParaId>, after: Option<ParaId> },
}
pub enum Origin { Typing, Paste, Drop, InputMethod, Menu, StoryMap, OutsideFile, Restore, Dictation, CoWriter, Undo, Redo }
pub struct Record { pub format: u16, pub session: u128, pub seq: u64, pub base: u64, pub origin: Origin,
                    pub now_ms: u64, pub step: u64, pub command: Command }
pub enum Notice {
    TextInserted { para, at, text }, TextDeleted { para, start, end }, Split { para, at, new: Paragraph },
    Joined { first, at, second }, KindChanged { para, kind }, ParasInserted { after, paras },
    ParasDeleted { ids }, ParasMoved { ids, after } }
pub struct Selection { pub anchor: Place, pub cursor: Place }
pub struct Outcome { pub version: u64, pub notices: Vec<Notice>, pub selection: Selection, pub label: Option<String> }
pub enum Refusal { UnknownDraft, UnknownParagraph, OutOfRange, DuplicateId, NotNeighbors, NotTogether, WouldEmpty, Nothing, BadText }

impl Session {
    pub fn new(paras: Vec<Paragraph>) -> Session;                 // an empty list becomes one empty Action
    pub fn run(&mut self, commands: Vec<Command>, origin: Origin, now_ms: u64, before: Selection, after: Selection) -> Result<Outcome, Refusal>;
    pub fn replace_range(&mut self, start: Place, end: Place, text: &str, origin: Origin, now_ms: u64) -> Result<Outcome, Refusal>;
    pub fn undo(&mut self, now_ms: u64) -> Result<Outcome, Refusal>;
    pub fn redo(&mut self, now_ms: u64) -> Result<Outcome, Refusal>;
    pub fn end_step(&mut self);                                   // the cursor moved
    pub fn snapshot(&self) -> Snapshot;                           // cheap, immutable, Send + Sync
    pub fn records(&self) -> &[Record];
}
```

`run` applies every command or none. Python sees `ecrit._core.Session` with the same methods in snake_case, IDs as
32-character hex strings, kinds as strings such as `"scene_heading"`, places as `(id, utf16_offset)`, notices as tuples
whose first item is the name, and `CoreRefusal(ValueError)` with the reason in plain words.

## Risks

- **Input methods** replace text before the cursor and show unfinished text. Only the finished part may reach the
  core. Offscreen tests send the events by hand. Real ones are tried in a virtual machine.
- **PySide and Qt edits hidden in menus or gestures.** The guard in D1 finds them.
- **Speed on the laptop** is unknown until it is measured there.
