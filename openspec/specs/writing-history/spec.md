# writing-history Specification

## Purpose

Keep every edit, so that nothing that was typed is ever lost and everything can be undone.

## Requirements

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

#### Scenario: No room for the old file
- **WHEN** a deleted file cannot be written once more because the disk is full
- **THEN** new edits are on the disk all the same, nothing in the old file is called safe, and it is written as soon as there is room

#### Scenario: Killed while files are saved
- **WHEN** the app is killed at any step of writing deleted files once more
- **THEN** the next opening finds every edit

#### Scenario: A deleted file that cannot be read any more
- **WHEN** a file was deleted while it was open, and reading it fails before it could be written once more
- **THEN** flushing and closing say so, until the app has shown what is lost

#### Scenario: Files of another history
- **WHEN** files of another history, or of a copy in which someone went on writing, come into the folder at any moment while the app is open
- **THEN** no edit of one is mixed into the other, the files of both stay, and it is told

#### Scenario: Opened again at once
- **WHEN** a project is opened again in the same process while the keeper before is still ending
- **THEN** it waits or is refused, and no other process can get in between

#### Scenario: Left alone on a full disk
- **WHEN** the app lets go of a history without closing it, and there is no room for its last edits
- **THEN** they are written as soon as there is room, for as long as the program runs

#### Scenario: Killed during a repair
- **WHEN** the app is killed between any two steps of a repair
- **THEN** the next opening finishes the repair, every edit is there or named as lost, and what was found before is still told

#### Scenario: Told until it was shown
- **WHEN** something was found and the app ends before it has said that it has shown it
- **THEN** every later opening tells it again

#### Scenario: A file that could not be read whole
- **WHEN** something in an old file or in the second copy could not be read, or an edit is missing
- **THEN** that file stays in the folder through all later repairs, until the writer erases the history

#### Scenario: A disk that is away for hours
- **WHEN** nothing can be written while the writer makes any number of edits
- **THEN** all of them stay in memory and can be undone, and all are written as soon as the disk is back

#### Scenario: A deleted file that nobody can read any more
- **WHEN** somebody has deleted a file of the history, and it cannot be written once more because reading it fails
- **THEN** everyone who flushes or closes hears it, until the app has shown which edits are gone

### Requirement: Erased means gone
After erasing, no file of the history SHALL contain a word that was only in the erased part.

#### Scenario: A deleted sentence
- **WHEN** a sentence was written and deleted last month and everything before today is erased
- **THEN** it is found in no file of the history, also not inside packed data

#### Scenario: Erasing that was interrupted
- **WHEN** the app was killed while it was erasing, and an opening has finished that
- **THEN** it is said once, also when a file is left that cannot be removed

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

### Requirement: A script that was just closed can be opened again
Opening a history SHALL wait for a keeper that is only closing it, in this process or in another one, and SHALL NOT wait for one in
which somebody may still write. It SHALL end in either case. Closing SHALL let go of the history soon after its time is over, whatever is
left to do.

#### Scenario: Closed and opened again on a slow disk
- **WHEN** the writer closes a script while the disk is slow and opens it again at once
- **THEN** it opens with everything that was kept, and goes on being kept

#### Scenario: The time for closing is over
- **WHEN** closing has not packed the edits, made the second copy or brought everything into one file when its time is over
- **THEN** it begins none of that any more, says what is left, and the next opening finds every edit

#### Scenario: Open in another window
- **WHEN** a script is opened that is open in another window in which the writer can type
- **THEN** it is told at once that it is open there

#### Scenario: Closing does not end
- **WHEN** a history is opened that is being closed, and the disk does not answer for longer than opening waits
- **THEN** it is told that closing is not done yet and what the writer can do, and not that the script is open in another window

#### Scenario: Closed although not everything was kept
- **WHEN** the writer has chosen Close Anyway and opens the script again while the program before is still ending
- **THEN** it opens as soon as that has ended, with everything that had reached the disk

### Requirement: An answer is never older than the question
Whoever asks for every edit to be put on the disk, or for the history to be closed, resumed or erased, SHALL only be told that the disk refuses if it
has refused an attempt that began after they asked. One such attempt SHALL be enough for the answer to a flush. Nobody SHALL wait longer than they
said.

#### Scenario: The disk has just come back
- **WHEN** a flush or closing is asked for while an attempt is ending that the disk has refused before, and the disk works again
- **THEN** another attempt follows at once, and the answer is that every edit is on the disk

#### Scenario: The disk still refuses
- **WHEN** a flush is asked for in the same way, and the disk refuses the new attempt too
- **THEN** the answer says so after that one attempt

#### Scenario: An attempt that does not end
- **WHEN** the attempt from before does not end in the time that whoever asks has given
- **THEN** they are answered when that time is over, with the reason why nothing is kept at the moment
