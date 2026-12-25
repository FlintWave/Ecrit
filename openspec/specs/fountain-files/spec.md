# fountain-files Specification

## Purpose

Open any Fountain script and save it so that nothing the writer did not touch has changed.

## Requirements

### Requirement: Untouched text is returned byte for byte
Opening a Fountain file and saving it without an edit SHALL give the same bytes.

#### Scenario: Odd but valid files
- **WHEN** a script has a byte order mark, Windows line endings, no final newline, tabs, trailing spaces or emoji
- **THEN** opening and saving it gives the same bytes

#### Scenario: One changed line
- **WHEN** the writer changes one speech in a feature-length script
- **THEN** only the bytes of that speech change

#### Scenario: Undone edit
- **WHEN** the writer edits a script and undoes everything
- **THEN** saving gives the bytes that were opened

### Requirement: What is saved can be opened again
Every saved script SHALL come back with the same words in the same order, and each paragraph with its own kind wherever Fountain
can express it.

#### Scenario: Action that looks like something else
- **WHEN** an action paragraph reads "INT. NOTHING" or "CUT TO:"
- **THEN** it is still action after saving and opening

#### Scenario: A speech without a name
- **WHEN** a script holds a speech with no character name above it
- **THEN** its words are in the saved file, and the app is told that they were stored as action

### Requirement: No line is lost on opening
Every visible character of a file SHALL be in the title page or in a paragraph after opening it.

#### Scenario: Fade in
- **WHEN** a script starts with "FADE IN:" or "PANEL 1: Wide on the harbour."
- **THEN** that line is in the script and not taken for a title page

#### Scenario: Unclosed marks
- **WHEN** a note or cut text is opened and never closed
- **THEN** all the text after it is still there

### Requirement: Unreadable files are refused in plain words
A file that is not UTF-8 text SHALL be refused with the place of the first fault, and nothing SHALL be guessed.

#### Scenario: An old Windows file
- **WHEN** a script saved in an old Windows encoding is opened
- **THEN** the app says that it cannot read it, and the file is untouched

### Requirement: Pasted scripts keep their shape
Pasted text with the shape of a script SHALL arrive as headings, action, names and speeches, in one undo step.

#### Scenario: A scene from another program
- **WHEN** the writer pastes a heading, a line of action and a speech with its name
- **THEN** each has its kind, and one undo removes them all

#### Scenario: A few words
- **WHEN** the writer pastes words without a line break into a speech
- **THEN** they join the speech as words

#### Scenario: Lines that only look like a script
- **WHEN** the writer pastes a list in capitals, lines of a poem or a mail with quoted lines
- **THEN** they go in as words and lines, and no character is taken for a mark
