# Open a script again at once

## Why

On a slow Windows machine a test closed a long history and opened it again in the next line. It was told "Another program has this
history open." No other program had. The same steps on a disk that was slowed show how that happens: closing gives back control when its time
is over and is still at work behind that, and opening waits only one second for it. The log of that run does not say whether it was this on
Windows too.

A writer can meet the same. On a disk that writes 100 KB a second, whoever closed the window of a script with a long history and opened the
script again at once was told in two of three tries that it is "already open in another window of Écrit". That was wrong, there was
no such window. The new window showed the script as it is in the file, without the changes that Écrit had kept, and kept nothing from then on.

## What changes

- When the time for closing is over, closing begins nothing more. The rest is left to the next opening, which was able to do it all along.
- Opening tells a history in which somebody may still write from one that is only being closed. The first is refused as quickly as
  before. For the second it waits, but not for ever.
- If closing does not end in time, that is what the window says, and what the writer can do.
- That goes for the same process and for another one, and after Close Anyway too.

## Impact

`claim.rs`, `keeper.rs` and `writer.rs` in the store, the binding, `opening.py`'s sentences, `histories.py` and Close Anyway. The
folder of a history gets one more file, `open`, with nothing in it. No table changes.
