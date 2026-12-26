# One more try before the answer

## Why

In CI on Windows a test let the disk refuse everything for a while, let it work again, and asked for a flush. The answer was the refusal from
before. The history was still busy with an attempt that the disk had refused earlier, and took note of that only after the
flush had been asked for. So the old refusal looked like the answer.

The same goes for closing. A writer who closes the window at such a moment is told that the disk refuses, although it works again, and
is offered to close the window without keeping everything.

## What changes

- Whoever asks for a flush, or closes, resumes or erases a history, is answered by an attempt that began after that.
- If an older one is still going on, another follows it at once, and not only when it would be time for the next.
- As before, one new attempt is enough for the answer to a flush while the disk refuses, and nobody waits longer than they said.

## Impact

The keeper of the store: `keeper.rs`, `waiting.rs`, `writer.rs` and `flushing.rs`. Neither the files on the disk nor the binding nor
the window change.
