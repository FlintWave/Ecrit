# writing-history

## Purpose

Keep every edit, so that nothing that was typed is ever lost and everything can be undone.

## ADDED Requirements

### Requirement: Edits survive a crash
Every edit SHALL be in the history as soon as the disk accepts it, and an app that is killed SHALL lose at most the last one.

#### Scenario: Killed while typing
- **WHEN** the app is killed at a random moment, 500 times
- **THEN** each time the history opens, passes its check, and lacks at most the last edit

### Requirement: Edits survive a power cut
Edits SHALL be flushed to the disk at least every half second, and at once when asked.

#### Scenario: Flush on request
- **WHEN** a flush was asked for and reported as done
- **THEN** every edit made before it is there after a power cut

### Requirement: Typing never waits for the history
Handing over an edit SHALL take no longer when the disk is slow, full or gone.

#### Scenario: A disk that hangs
- **WHEN** the disk stops answering for five seconds while the writer types
- **THEN** no key press waits for it, the app is told within about a second, and all edits are in the history afterwards

### Requirement: Undo after reopening
Undo and redo SHALL work after closing and reopening exactly as if the app had stayed open, without a limit.

#### Scenario: Back to last week
- **WHEN** the writer opens a script that was written over many sessions and undoes again and again
- **THEN** every step comes back with its name and its selection, up to the first edit ever made

### Requirement: Trouble is told, never hidden
A history that is damaged, incomplete, deleted or cannot be written SHALL be reported, and keeping SHALL start again from a full
copy as soon as possible.

#### Scenario: One changed byte
- **WHEN** a single byte in the history has changed on the disk
- **THEN** opening it finds that, keeps everything else, and says so

#### Scenario: Deleted while open
- **WHEN** the database file is deleted while the app is open
- **THEN** the app is told within a few seconds, and a new history holds the whole script and every edit that was in memory

### Requirement: Erased means gone
After erasing, no file of the history SHALL contain a word that was only in the erased part.

#### Scenario: A deleted sentence
- **WHEN** a sentence was written and deleted last month and everything before today is erased
- **THEN** it is found in no file of the history, also not inside packed data
