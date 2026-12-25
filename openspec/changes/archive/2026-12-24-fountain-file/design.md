# Design

Rules and sources: `openspec/research/2026-12-23-screenplay-layout-and-editing.md` section 5,
`openspec/research/2026-12-24-fountain-files.md`, and section 6 of the design in `first-working-version`.

## Parts

| File | Does |
|---|---|
| `crates/ecrit-core/src/fountain/mod.rs` | The public face: `read`, `write`, `Opened`, `Written` |
| `.../fountain/read.rs` | Turns what the parser found into paragraphs, blank lines and a title page |
| `.../fountain/write.rs` | Writes paragraphs, and checks the result by reading it |
| `.../fountain/spell.rs` | Spells one paragraph, plainly or with its mark |
| `.../fountain/source.rs` | Remembers the bytes each paragraph came from |
| `.../fountain/rustwell/` | The parser files of `rustwell`, its license, and a README listing every change we made |

The core still has no disk code. Bytes come in and go out.

```rust
pub fn read(file: &[u8]) -> Result<Opened, Unreadable>;
pub struct Opened { pub paras: Vec<Paragraph>, pub source: Source, pub title_page: TitlePage }
pub enum Unreadable { NotUtf8 { at: usize }, TooLarge }

pub fn write(paras: &Snapshot, source: &Source) -> Written;
pub struct Written { pub file: Vec<u8>, pub source: Source, pub stored_differently: Vec<(ParaId, ParaKind, ParaKind)> }
```

`Source` is what was read: the title page's bytes, line ending, byte order mark, the ends of the file, and
for each paragraph its kind, its text, its bytes and the blank space in front of it. An empty `Source` is a new script.

## Decisions

### D1. The document does not know about files
Paragraphs stay as they are: ID, kind, text. The bytes live beside the document, in `Source`, by paragraph ID. A paragraph
is untouched when its kind and text are the same as in `Source`. So undo makes a paragraph untouched again by itself, and
no command or record changes.

### D2. Marks inside the text stay, force marks do not
Bold, italic, underline, escapes, notes and cut text inside a paragraph, scene numbers (`#12A#`), the `^` of dual dialogue and
colors (`[[COLOR RED]]`) are part of the text. The marks that only say what a line is (`.` `!` `@` `>` `<` `~` `#` `=` and the
brackets around a note or cut text that is a paragraph of its own) are not. A parenthetical keeps its brackets in the text.
Later steps draw scene numbers, dual dialogue and colors from the text.

### D3. Blank lines
One blank line between paragraphs is ordinary spacing. Each further one is an empty Action paragraph, so the writer sees
it, can remove it, and it counts on the page. Three exceptions are kept in the file and not shown: blank lines at the start
and at the end of the script, and one extra blank line before a scene heading, which many writers use as its spacing.
An empty paragraph of any kind is written as a blank line and comes back as an empty Action.
A line with nothing but spaces or tabs is blank, except that two or more spaces, and nothing else, hold a blank line inside a
speech or a note. A line with a tab in it holds nothing.
The specification says extra blank lines print. Most programs drop them, so step 5 says so where it compares page counts.

### D4. What is untouched is copied
The writer goes through the paragraphs in order. An untouched paragraph is copied from its bytes. The space in front of it is
copied too if the paragraph before it is the same as in the file. Otherwise it gets ordinary spacing. A moved scene keeps
its bytes.
"The file" is always the one that was opened. A mark that was in it stays. A mark that Écrit added goes away again in the
first save that can do without it, so saving every few seconds leaves no `@BOB` behind. That means an edit can also change the
marks of the paragraph above it.

### D5. A changed paragraph is written plainly, then with a force mark if it needs one
Plain means the simplest spelling of its kind, with the line ending most used in the file. Lines inside a paragraph stay lines,
and a blank line inside a speech is held with two spaces. Words are never trimmed, and tabs and accents stay as typed.

### D6. The file is read again before it counts
Reading a whole feature film takes about a millisecond, so nothing cleverer than reading all of it is needed. If a paragraph
does not come back with its kind and words, it gets its force mark, and if that is not enough, so does the neighbor that
misled the reader, even if it was untouched. This ends after a fixed number of rounds.

### D7. Words come before kinds
Some things cannot be said in Fountain: a speech with no name above it, words on a page break, a blank line inside an action
paragraph. Then the words are written as Action, after the page break, or as two paragraphs, and `stored_differently` names
the paragraph. `write` never fails and never leaves out a word. Step 7 tells the writer. The document itself keeps the kind,
and so does the history.

What is hidden stays hidden: a note and cut text are never stored as anything else, because their words would be printed. Nor
do words that can be seen ever end up in a note.

### D8. Title page
The block at the top is a title page only if its first line starts with a known key: Title, Credit, Author, Authors, Source,
Draft, Draft date, Date, Contact, Copyright, Notes, Revision, Format, Fmt, Issue. Unknown keys further down are kept. It is
held as its bytes and as a list of keys and values for later steps. Nothing edits it yet. Blank lines and a byte order mark in
front of it change nothing.

### D9. The parser is `rustwell`, corrected
We take its scanner and parser. It gets a view of the file without the byte order mark and with LF line endings, and its
positions are mapped back to the file. That cures three faults: files with old Mac endings were read as one title page, a
stray `[[` in a Windows file swallowed paragraphs, and a mark at the start hid the first heading. Corrected in the parser:
- `EXT/INT` headings, a heading followed directly by text, a space after `CUT TO:`, and the title page rule;
- a name needs at least one capital letter, so two lines of Japanese action are not a name and a speech;
- a note or cut text that is never closed, and a note with a blank line in it, is ordinary text.

Each correction has a test and a line in the README. What the parser knows about bold and italic is not needed here.

### D10. Text that is not UTF-8 is not guessed at
`read` refuses it, says where, and names UTF-16 or an old Windows encoding if it looks like one. Converting old files belongs to import (step 6), where the writer can look at the result. A
byte order mark, Windows and old Mac line endings, and mixed ones are all read and kept.

### D11. Control characters
The document cannot hold them (D10 of `typing-core`). An untouched paragraph keeps them in its bytes. Once the paragraph is
edited they are gone, like in pasting.

### D12. Pasted text is read as Fountain when it has a shape
If pasted plain text has several lines and reading it finds a blank line between paragraphs or a scene heading, a name with a
speech, or a transition, its paragraphs go in as they were read, in one step. Otherwise the rules of `typing-core` hold: a
word stays a word, and lines take the kind that follows. A title page in pasted text is put in as Action, so no word is lost.

Lists, letters and notes can look like Fountain, so each sign is narrower than the reader is, and when in doubt the text goes
in as before. The whole rule is at the top of `crates/ecrit-core/src/fountain/paste.rs`. In short: a heading that starts with
`INT`, `EXT`, `EST` or `I/E` in capitals; a name of at most 40 letters that does not end like a sentence or a label (`: ! ? , ;`),
with a speech that is not all capitals; a transition ending in `TO:` with a word before it. A blank line alone counts only
where Action would follow anyway, when every paragraph is Action and no character was taken for a mark.

### D13. Hidden blocks of other programs stay where they are
Beat keeps its settings in cut text at the end of the file (`BEAT:` to `END_BEAT`). Such a block belongs to the end of the file:
it is kept, it is not shown, and paragraphs added at the end of the script go in front of it. Other cut text at the end is
an ordinary paragraph.

### D14. Where the syntax page leaves it open
- **What counts as a blank line before.** The start of the script, and a section, synopsis, page break, or a note or cut text on
  lines of its own. So a heading directly under `# Act One` is a heading. After action, a speech, a lyric or a transition a
  real blank line is needed. Lines directly under a scene heading are action, even in capitals.
- **Names.** A line of capitals is a name only with text on the line below. A name forced with `@` is a name even alone, so
  that a name typed without its speech comes back as one. Behind the brackets of a name in capitals only more brackets, `^`,
  notes and cut text may follow. `JOHN (30s) walks in.` is action.
- **Headings** forced with `.` and page breaks need a blank line before, `@` does not. `===` directly under text is text.
- **In a speech** only a parenthetical on a line of its own and a lyric are special. A note or cut text on lines of its own does
  not end the speech.
- **Notes and cut text** are not nested. After a mark that is never closed the search goes on behind it. Alone on their lines they
  are a paragraph whose text is exactly what is inside. Several on one line are action. They do not count when a line's kind
  is judged, so `INT. HOUSE [[check]]` is a heading.
- **Indents.** Spaces and tabs in front of a line do not change its kind. In action they are part of the text, elsewhere not.
  Spaces after `#`, `=`, `@`, `~` and `>` belong to the mark.
- **Page breaks and synopses.** A page break holds nothing but `=`. Any other line that starts with `=` is a synopsis, so
  `=== x` is one with the text `== x`, and `=== [[later]]` is one too.
- **Transitions.** A space behind the colon makes a line action, also when a note follows, as in `CUT TO: [[x]]`.
- **Title page.** Keys start in the first column, in any case. A line without a key continues the value above. The first blank
  line ends the page.
- **Consecutive lines** of action, of a lyric or of centered text are one paragraph.
- **Characters that the document cannot hold** are ignored when a line's kind is judged. A form feed does not end a paragraph.
- **UTF-16 without a byte order mark** can pass for UTF-8 full of control characters. A file is refused as not being text when
  more than one character in ten is a control character other than a tab or a line ending.

### D15. Found while building
- **A `/*` or `[[` that is meant as text** swallows everything up to the next end mark, and the settings of Beat always have one.
  No force mark helps. Where an end follows, the file gets a word joiner (U+2060) between the two characters. Nobody can
  see it, a program that looks for the mark does not find it, and reading drops it. Without an end nothing is added.
- **A note with `]]` in it, or cut text with `*/`,** gets the same joiner in those marks, and in the last one if its text ends in
  half a mark. It comes back exactly.
- **Marks in two paragraphs that join.** `a [[` and `b ]]` in two speeches of one name would be one paragraph on opening, and its
  text would hold a note that is none in the file. The reader keeps such lines apart. Only joiners make this possible, so
  files without them are read as before. A joiner that somebody else put into a mark within one line is lost when that
  paragraph is edited, and the words become a note. Écrit writes no such line.
- **An empty paragraph between two parts of a speech** is written as a blank line held with two spaces, and comes back as a blank
  line of the speech. An ordinary one would leave the second part without a name. An empty name does end the speech.
- **Two speeches in a row** come back as one with a line break. `stored_differently` names the second one, with the same kind
  twice. It does the same for a paragraph that comes back as several, and for one with spaces in front of a spoken or sung
  line, which Fountain cannot keep.
- **A line break in a heading, name, transition, section or synopsis** makes a paragraph of the same kind for each line. A blank
  line at either end of one is not kept and not named, because no word changes.
- **The second blank line above a heading** goes where the heading goes.
- **`Source` stays the same** however often the script is written. So a script in which everything was undone is the opened file
  again, also when it was saved in between.
- **Control characters** are left out of a file that would have too few words among them to be opened again (D14).
- **Interfaces:** `Unreadable::NotUtf8` also has the line and what the file looks like, and `Unreadable::NotText` is new.
  `TitlePage` has the text and the entries. `Source::written` gives a paragraph as it stood in the opened file. Files over
  32 MB are refused. That is more than a hundred feature films.

## Risks

- **The reader and the writer agree on a mistake.** The tests therefore also compare with a second reader written apart
  from ours, and with what other Fountain programs make of the files.
- **Quadratic time on odd files.** Tests with a 5 MB file, 100,000 blank lines and 100,000 unclosed notes.
- **Copyrighted sample scripts.** Only scripts we wrote or that are openly licensed go into the repository. Others are
  checked on this computer with `--check-script`.
