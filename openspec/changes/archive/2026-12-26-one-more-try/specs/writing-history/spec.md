## ADDED Requirements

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
