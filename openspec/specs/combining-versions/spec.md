# combining-versions Specification

## Purpose

Take in what changed elsewhere, without losing or doubling a word.

## Requirements

### Requirement: No word is lost
The combined script SHALL hold every word that either version has and that neither removed on purpose.

#### Scenario: The same line changed on both sides
- **WHEN** both versions changed the same speech in different ways
- **THEN** one stands, and the other is in a note directly below it

#### Scenario: Removed on one side, changed on the other
- **WHEN** one version removed a scene in which the other changed a line
- **THEN** the scene stays, with the change

#### Scenario: Joined on one side, written twice on the other
- **WHEN** one version joined a line to another paragraph, and the other wrote the same words into that paragraph and kept the line
- **THEN** the line stays where the second version has it, the words stand in the paragraph too, and a finding says so

#### Scenario: Nothing shared is known
- **WHEN** no shared version is known
- **THEN** nothing is removed, equal lines stand once, and what is on only one side is marked

### Requirement: The same result everywhere
The result SHALL NOT depend on which version is called first, or on the computer it is made on.

#### Scenario: Two computers
- **WHEN** two computers each combine the same two versions
- **THEN** both have the same script with the same paragraph IDs

#### Scenario: Once more
- **WHEN** the result is combined with one of the two versions again, and that version is known to be in it
- **THEN** nothing changes

#### Scenario: Once more, and nobody remembers
- **WHEN** the result is combined with one of the two versions again, and only the old shared version is known
- **THEN** no word is lost

### Requirement: Paragraphs keep their identity
A paragraph that was moved, edited, split or joined elsewhere SHALL keep its ID, and SHALL NOT get that of another one when in doubt.

#### Scenario: A scene moved and edited
- **WHEN** a scene was moved in another program and some of its words were changed
- **THEN** its heading and lines have the IDs they had

#### Scenario: A renamed character
- **WHEN** a character has a new name throughout the file
- **THEN** all names and speeches have the IDs they had

### Requirement: Any size
Combining SHALL NOT refuse a script or leave out a part of it because of its size.

#### Scenario: A very large script
- **WHEN** both versions have 100,000 paragraphs, and all of them stand in another order in one
- **THEN** every paragraph is in the combined script

### Requirement: One step
Taking in a changed file SHALL be one step for undo, and SHALL leave alone what the writer typed in the meantime.

#### Scenario: Typing goes on
- **WHEN** the writer types while two versions are being combined
- **THEN** every typed word is in the script, and one undo takes back only the change from outside
