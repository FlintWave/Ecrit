# script-document Specification

## Purpose

Hold one live copy of the script that every part of the app works from.

## Requirements

### Requirement: Commands are the only way to change the script
The core SHALL change a script only by applying named commands, and SHALL apply a group of commands completely or not at all.

#### Scenario: One command in a group is refused
- **WHEN** a group of three commands contains one that names an unknown paragraph
- **THEN** nothing changes, the version stays the same, and the caller gets the reason

### Requirement: Permanent paragraph identity
Every paragraph SHALL have a random 128-bit ID that survives editing, moving and undo, and commands SHALL name paragraphs by ID.

#### Scenario: Undo a deletion
- **WHEN** a paragraph is deleted and the deletion is undone
- **THEN** the paragraph returns with the same ID, type and text in the same place

### Requirement: Exact notices
The core SHALL report every change as numbered notices, and applying the notices to a copy of the earlier script SHALL give the later script.

#### Scenario: A copy follows along
- **WHEN** ten thousand random commands are applied and a copy is updated only from the notices
- **THEN** the copy equals the script after every command

### Requirement: Structural edits stay recognizable
Splitting, joining, moving and changing type SHALL be recorded as those commands, never as deleted and retyped text.

#### Scenario: Enter in the middle of a paragraph
- **WHEN** the writer presses Enter in the middle of a paragraph
- **THEN** the record holds one split naming both paragraphs and no deleted text

### Requirement: Frozen snapshots
The core SHALL provide snapshots that never change and can be read from another thread while typing continues.

#### Scenario: Slow reader
- **WHEN** a thread holds a snapshot while a thousand edits are made
- **THEN** the snapshot still shows the script as it was
