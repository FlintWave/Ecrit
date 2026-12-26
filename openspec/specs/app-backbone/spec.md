# app-backbone Specification

## Purpose

Connect the parts of the program, so that each of them works on the same project, hears of every change and never holds up the writer.

## Requirements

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

### Requirement: The history keeps the whole project
The history MUST give back every draft, every plan document and the project's own fields as they were, and MUST NOT lose anything in one part because another
cannot be read.

#### Scenario: One draft is damaged
- **WHEN** a draft cannot be read any more, or only an older version of it
- **THEN** all other parts come back as they were, that one is named, and what is written next is kept

#### Scenario: Half an edit
- **WHEN** an edit changed several parts, and what it did to one of them is missing after a crash or damage
- **THEN** every other part has what was written in it, before and afterwards, and the edit is told like other lost edits
- **AND** every part from which that edit took text is named, unless the words are in another part

#### Scenario: Many drafts
- **WHEN** the writer types in one of 30 drafts
- **THEN** that takes no more room on the disk than in a project of one draft, but for a line for each document at every opening

#### Scenario: A draft from long ago
- **WHEN** a draft is opened in which nothing was written for years
- **THEN** it is there as fast as any other, and Undo goes on in it to its first edit

#### Scenario: Erasing
- **WHEN** everything before some point is erased
- **THEN** every part is there as it was at that point, and nothing that was only in the edits before it is in any file

### Requirement: No size is too large
Écrit MUST NOT refuse, shorten or drop anything a writer made because of its size or number.

#### Scenario: A script beyond any real one
- **WHEN** a script file of 100 MB is opened, everything in it that matches is replaced in one go, and the project is closed and opened again
- **THEN** all of it is there, and one Undo takes the replacement back

#### Scenario: The disk hangs for hours
- **WHEN** the writer makes a million edits while nothing can be written
- **THEN** every one of them is kept and can be undone, and all of them are written when the disk is back

#### Scenario: A film picked by mistake
- **WHEN** a very large file that is not text is opened
- **THEN** it is refused at once, because it is not text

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
- **WHEN** the script file is not the one that the history knows, and the writer has changed the script in Écrit
- **THEN** nothing is opened, changed or combined, and a message says why

#### Scenario: The file was changed by another program and never here
- **WHEN** the script file is not the one that the history knows, and nothing was ever changed in Écrit
- **THEN** the script opens as it is in the file, and a new history begins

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
