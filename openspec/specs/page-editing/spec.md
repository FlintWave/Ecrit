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

### Requirement: The page has the width of a script page
Text SHALL stand in a column of 61 letters in the middle of the window, and dialogue SHALL be 35 letters wide, whatever the
size of the window or the text.

#### Scenario: A wide window
- **WHEN** the window is much wider than the column
- **THEN** both sides have the same empty space, and dialogue breaks after at most 35 letters

#### Scenario: A narrow window
- **WHEN** the window is too narrow for 61 letters
- **THEN** every word can be read without scrolling sideways

#### Scenario: A computer without a fixed-width font
- **WHEN** the system has no font whose letters are all equally wide
- **THEN** the column and the dialogue are as wide as on any other computer

#### Scenario: Clicking beside the column
- **WHEN** the writer clicks in the empty space beside a line
- **THEN** the cursor goes to the nearest end of that line

### Requirement: Every key works on every keyboard
Écrit SHALL NOT use F keys for anything. Escape SHALL leave the page and return to it.

#### Scenario: Leaving the page
- **WHEN** the writer presses Escape on the page, and then Escape again
- **THEN** the keyboard goes to the controls, and then back to the same place on the page

#### Scenario: Something is open
- **WHEN** a list is open or an input method is composing, and the writer presses Escape
- **THEN** only that closes
