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

#### Scenario: A novel in one paragraph
- **WHEN** the writer pastes five million letters without a blank line and types 3,000 more anywhere in them
- **THEN** all of them are there when the script is opened again, within about two seconds, and nothing is called damaged

### Requirement: Trouble is told, never hidden
A history that is damaged, incomplete, deleted or cannot be written SHALL be reported, and keeping SHALL start again from a full
copy as soon as possible.

#### Scenario: One changed byte
- **WHEN** a single byte in the history has changed on the disk
- **THEN** opening it finds that, keeps everything else, and says so

#### Scenario: A file that ends too early
- **WHEN** the end of the history file is missing
- **THEN** what can still be read before that end comes back, and every other edit is told as lost

#### Scenario: Deleted while open
- **WHEN** the database file is deleted while the app is open
- **THEN** the app is told within a few seconds, and a new history holds the whole script and every edit that was in memory

#### Scenario: Deleted before closing
- **WHEN** files of the history are deleted or replaced at any moment before the app has closed it, noticed or not
- **THEN** the next opening finds every edit, or closing says that they could not be saved and why

#### Scenario: Killed during a repair
- **WHEN** the app is killed between any two steps of a repair
- **THEN** the next opening finishes the repair, every edit is there or named as lost, and what was found before is still told

#### Scenario: Told until it was shown
- **WHEN** something was found and the app ends before it has said that it has shown it
- **THEN** every later opening tells it again

#### Scenario: A file that could not be read whole
- **WHEN** something in an old file or in the second copy could not be read, or an edit is missing
- **THEN** that file stays in the folder through all later repairs, until the writer erases the history

#### Scenario: Edits that had to make room
- **WHEN** too many edits waited for the disk and some of them are gone
- **THEN** everyone who flushes or closes hears it, until the app has shown which ones

### Requirement: Erased means gone
After erasing, no file of the history SHALL contain a word that was only in the erased part.

#### Scenario: A deleted sentence
- **WHEN** a sentence was written and deleted last month and everything before today is erased
- **THEN** it is found in no file of the history, also not inside packed data

#### Scenario: Something that stays cannot be read
- **WHEN** an edit or a full copy that is not to be erased cannot be read while erasing
- **THEN** no file is removed, the caller is told, and the history is repaired

### Requirement: A history from someone else does no harm
Opening a history SHALL take a bounded amount of memory and time whatever is in its files, run nothing that is in them, and touch
nothing outside of its folder.

#### Scenario: Any byte is changed
- **WHEN** any single byte of the database, its `-wal`, the mark or the second copy is changed, or any of them ends early
- **THEN** the history opens, says what is lost, and holds no edit and no script that was never written

#### Scenario: A file that was made to do harm
- **WHEN** the files hold triggers, pages that lead in circles, numbers beyond all bounds, or a few bytes that unpack to gigabytes
- **THEN** the history opens or is refused with the reason within seconds, in less than 200 MB of memory
