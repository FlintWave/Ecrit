# saving-scripts

## Purpose

Keep the script on the disk whole and up to date without the writer thinking about it.

## ADDED Requirements

### Requirement: The file is whole at every moment
At every moment, also after a crash, a power cut or a full disk, the script file or its spare SHALL be a complete script, never older than
the last save that was reported.

#### Scenario: Power cut during a save
- **WHEN** the power fails at a random moment during saving on ext4, btrfs or FAT
- **THEN** the script opens and holds everything up to the last reported flush

#### Scenario: Full disk
- **WHEN** the disk is full
- **THEN** the old file is untouched, typing goes on, and the app says that the script is not saved

### Requirement: Saving by itself
Edits SHALL be saved without being asked, and "Saved" SHALL appear only when the disk has confirmed it.

#### Scenario: A pause
- **WHEN** the writer stops typing for a few seconds
- **THEN** the file on the disk is the script

### Requirement: Nothing typed is lost after a crash
Opening a script after a crash SHALL give the script with everything that the history holds, and SHALL say how much was recovered.

#### Scenario: Killed before the first save
- **WHEN** the app is killed one second after the writer typed a sentence
- **THEN** the sentence is there after opening, and the app says that words were recovered

### Requirement: Other programs' work is respected
A file that changed since the last save SHALL be taken in before anything is written over it.

#### Scenario: Both sides wrote
- **WHEN** another program saves a new line while there are unsaved words here
- **THEN** both are in the script and in the file

#### Scenario: In the same instant
- **WHEN** another program saves between the check and the swap
- **THEN** its version is found and taken in

### Requirement: Untouched files stay untouched
Opening and closing a script without an edit SHALL NOT change the file, its time or its name.

#### Scenario: Only looking
- **WHEN** a script is opened, scrolled and closed
- **THEN** the file has the same bytes and the same time as before
