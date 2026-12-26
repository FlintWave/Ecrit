# Tasks

Each task starts from failing tests. High risk: built by Opus, attacked by another Opus agent.

- [x] 1.1 The test tools first: the generator with known answers from the research, as a test helper, and the ten hard cases as tests.
- [x] 1.2 Likeness and matching (D4), with scores: at most 0.1 wrong in 1,000 over all kinds of edits, 2 for a new draft, and wrong headings on their own.
- [x] 1.3 Splits, joins, renamed characters, and IDs for new paragraphs (D5).
- [x] 2.1 Combining with a shared version (D1 to D4). 1,000 random triples in each build (10,000 would take minutes in a debug build) and 100,000 by hand: no word lost, the same result with the sides swapped, nothing new when combined again.
- [x] 2.2 Combining without a shared version, and with an older or wrong one.
- [x] 2.3 Three computers that pass files around in any order end with one script.
- [x] 2.4 The title page (D7), comics and scripts in other languages.
- [x] 3.1 The commands, one step, and bringing them up to date while the writer types (D6).
- [x] 3.2 Through Fountain: versions are written and read with the real writer and reader before they are combined.
- [x] 3.3 Time and memory (D8), also in a debug build, and stopping.
- [x] 3.4 The findings: for every hard case, the ones a writer would need to be told, and none for what did not change.
- [x] 4.1 An Opus agent that did not write it tries to lose or double a word, or to swap two scenes. Findings fixed.
- [x] 4.1.1 Open from 4.1: a short line that one side joined to the paragraph above, while the other wrote the same words there and kept the line, stood once instead of twice (`comics_with_ids`, seed 10000310). It stays now, with a finding (D1).
- [ ] 4.2 CI is green on three systems, and this change is archived.
