## ADDED Requirements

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
