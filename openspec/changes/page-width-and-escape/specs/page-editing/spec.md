## ADDED Requirements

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
