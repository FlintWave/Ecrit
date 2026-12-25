# app-backbone

## ADDED Requirements

### Requirement: One live project
The core MUST hold all drafts with their title pages, all plan documents and the facts about the project itself, and it MUST be the only place where they can be
changed.

#### Scenario: The title page is edited
- **WHEN** the writer changes the title and undoes it
- **THEN** the title is as before, and a script file written then has the same bytes as the file that was opened

### Requirement: One undo for everything in reach
Undo MUST take back the latest step that touches the open draft, the plan or the project itself, and MUST leave steps in other drafts alone.

#### Scenario: Script, then plan, then script
- **WHEN** the writer types in the script, then in a plan document, then moves a scene, and presses Undo three times
- **THEN** the scene goes back, then the words in the plan go, then the words in the script

#### Scenario: A step that reaches into another draft
- **WHEN** the latest step in reach also changed a draft that is not open
- **THEN** nothing changes, and the app is told which draft it is

#### Scenario: After a restart
- **WHEN** the program is closed or killed and started again
- **THEN** Undo and Redo go through the same steps, in the same order, as they would have before

### Requirement: Every part hears every change
Every part of the app MUST get every change of the project in the same order, whichever part asked for it, and the page MUST NOT wait for any other part.

#### Scenario: A scene is moved in the list
- **WHEN** the writer moves a scene in the scene list
- **THEN** every page that shows the draft shows the scene in its new place, and Undo on the page takes it back

#### Scenario: A listener fails
- **WHEN** one listener stops with a mistake
- **THEN** all others still get this change and the following ones, and the writer is told

### Requirement: Slow work never holds up typing
Work that takes longer than a moment MUST run in the background on a frozen view, and a result for the screen MUST NOT be shown once the script has moved on.

#### Scenario: A slow job
- **WHEN** a job takes half a second while the writer types
- **THEN** no key takes longer than 16 ms from press to screen, and only the result for the newest script is shown

### Requirement: One table of commands
Every menu entry, button and shortcut of the app MUST come from one table, with the same name for screen readers.

#### Scenario: Looking for doubles
- **WHEN** the tests go through the table
- **THEN** no two commands share a key, none uses an F key, and each one does something in the running program

### Requirement: The program brings everything back
The program MUST show the script, the plan, the title and the undo steps as they were when it is started again after closing or a crash.

#### Scenario: Killed
- **WHEN** the program is killed one second after the last key
- **THEN** the next start shows every word that was typed

#### Scenario: The file was changed by another program
- **WHEN** the script file is not the one that the history knows
- **THEN** nothing is opened, changed or combined, and a message says why

### Requirement: Trouble is told
A mistake in any part of the app MUST be shown to the writer in plain words and written to a log that holds no words from scripts.

#### Scenario: A mistake behind a button
- **WHEN** the code behind a button fails
- **THEN** the message row says so, typing goes on, and the log names the place in the code

### Requirement: Closing keeps the words
The program MUST NOT close by itself while words exist only in memory.

#### Scenario: The disk is full
- **WHEN** the writer closes the window and the history cannot be written
- **THEN** the window stays open and says why
