# undo-history Specification

## Purpose

Let the writer take back anything, in steps that make sense to a person.

## Requirements

### Requirement: Unlimited undo and redo
The core SHALL undo every change back to the start of the session and redo every change forward again, exactly.

#### Scenario: There and back
- **WHEN** ten thousand random edits are all undone and then all redone
- **THEN** the script equals the starting script after undoing and the final script after redoing, including IDs and types

### Requirement: Sensible steps
Typing SHALL join into one step until a pause of 2 seconds, a cursor move, a finished sentence followed by a space, a new paragraph or 200 changes. Every other action SHALL be one step of its own.

#### Scenario: Fixing a typo
- **WHEN** the writer types a word, erases two letters and types them again without pausing
- **THEN** one undo removes the whole word

#### Scenario: Replacing a selection with pasted lines
- **WHEN** the writer selects across three paragraphs and pastes five lines
- **THEN** one undo restores the three paragraphs exactly

### Requirement: Nothing undone is thrown away
When the writer undoes and then types, redo SHALL be unavailable and the undone changes SHALL remain in the record.

#### Scenario: Typing after undo
- **WHEN** the writer undoes four steps and types a letter
- **THEN** redo reports that there is nothing to redo and the record still contains the four steps

### Requirement: Undo returns to the place
Undo and redo SHALL return the selection as it was and a label naming the step.

#### Scenario: Undo a move
- **WHEN** the writer moves a scene and presses undo
- **THEN** the label is "Move Paragraphs" and the cursor is where it was before the move
