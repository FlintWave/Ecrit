# page-editing Specification

## Purpose

Make typing on the page feel immediate while the core holds the script.

## Requirements

### Requirement: The page always matches the core
The page SHALL send every edit to the core and draw the core's answer, for typing, erasing, pasting, dropping, input methods, undo and redo.

#### Scenario: Random editing
- **WHEN** ten thousand random edits are made on the page, with paste, drag, emoji, accents and input methods
- **THEN** the page's text, paragraph types and paragraph IDs equal the core's after every edit

#### Scenario: A change the core did not make
- **WHEN** something changes the page's text without the core
- **THEN** the page sends that change to the core as an edit, redraws itself from the answer, and no words are lost

### Requirement: No waiting
A key press SHALL appear on the page within 16 milliseconds in a 120-page script.

#### Scenario: Typing in the middle of a long script
- **WHEN** 500 letters are typed in the middle of a 4,200-paragraph script
- **THEN** no letter takes longer than 16 milliseconds from press to paint

### Requirement: Unfinished input stays out of the script
Text an input method is still composing SHALL be shown on the page and SHALL NOT reach the core until it is finished.

#### Scenario: Cancelled composition
- **WHEN** the writer starts composing a character and presses Escape
- **THEN** the core never saw it and undo has nothing new

### Requirement: Plain text arrives as plain text
Pasted and dropped text SHALL lose its fonts and colors, and every kind of line ending SHALL become a new paragraph.

#### Scenario: Paste from a web page
- **WHEN** the writer pastes styled text with Windows line endings
- **THEN** each line becomes a paragraph with no leftover styling or stray characters
