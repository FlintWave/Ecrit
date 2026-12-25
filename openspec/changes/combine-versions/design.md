# Design

Rules, scores and hard cases: `openspec/research/2026-12-24-outside-changes.md`. The prototype that was measured there is in the
owner's prototype folder (`2026-12-24-match-trial.tar.gz`). It is the model for behavior, not code to copy without reading.

## Parts

| File | Does |
|---|---|
| `crates/ecrit-core/src/combine/mod.rs` | The public face |
| `.../combine/likeness.rs` | How alike two paragraphs are, by their words |
| `.../combine/matching.rs` | Which paragraph is which |
| `.../combine/merging.rs` | One script from two versions and the one they share |
| `.../combine/plan.rs` | The commands that turn the live script into the result, and bringing them up to date |

```rust
pub fn match_paras(old: &[Arc<Paragraph>], new: &[Paragraph]) -> Matches;       // the new ones have no known IDs
pub fn combine(shared: Option<&Version>, one: &Version, other: &Version) -> Combined;
pub fn commands(live: &Snapshot, combined: &Combined, start: &Snapshot) -> Result<Vec<Command>, Refusal>;

pub struct Version { pub paras: Vec<Paragraph>, pub ids_are_known: bool }
pub struct Combined { pub paras: Vec<Paragraph>, pub findings: Vec<Finding> }
pub enum Finding { Changed(..), Added(..), Removed(..), Moved(..), Renamed { from, to, .. }, TwoVersions { stands, note },
                   Kept { why, .. }, Unknown(..) }
pub struct Matches { pub pairs: .., pub splits: .., pub joins: .., pub recognized_words: f32 }
```

## Decisions

### D1. Words are never lost
Every word that either side has and that neither side removed on purpose is in the result. Where a rule cannot decide, both are
kept. A wrong match is worse than a missed one.

### D2. No side is "here"
The order of the two versions never changes the result. Which one goes first is decided by their words alone. If the IDs of only one
side are known, they are not used for either.

### D3. The other version of a line goes into a note
A Fountain note directly below: "Other version: ...". It does not print. A note that an earlier combining made is recognized, so that
combining again adds none.

### D4. The order of the rules
As in "For the plan" of the research note: eight rules for matching, nine for combining. Each has a name in the code and a test of
its own, and the numbers in them (40%, 60%, six words) stand in one place with the reason.

### D5. New paragraphs get the same ID everywhere
Their IDs come from a hash of the file and their position, so that two computers that take in the same file agree. An ID that is
already in the script is never given twice.

### D6. One step, on the live script
`combine` runs on frozen versions in the background. `commands` then compares with the live script: what the writer typed meanwhile
stands. It is repeated until nothing changed in between. The commands are one edit with the origin `OutsideFile`.
A paragraph that nothing changed gets no command, so its cursor, notes and history stay.

### D7. Titles, comics and plan documents
The title page is combined key by key by the same principle. Comic scripts use the same rules, with a page or panel as the scene.
Automatic comic numbers are left out of the comparison (step 9 adds them).

### D8. Limits
Nothing takes more than about linear time and memory for real scripts, and a script of one line repeated 20,000 times, or two scripts
with nothing in common, stays under a second. It can be stopped from outside.

## Risks

- **Rules tuned on six scripts.** Scores are checked on scripts that were not used for tuning, among them comics and scripts in
  other languages.
- **A wrong heading takes a whole scene along.** Headings are scored on their own.
