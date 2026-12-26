# Design

## What was found

A debug build does what the failing test does: 23,000 edits, close with the usual limit of 10 s, open again at once. The disk is a real
one whose writing was slowed for the test alone.

| The disk writes | Closing returned after | What it said was left | Opening | The folder was free |
|---|---|---|---|---|
| as fast as it can | 0.14 s | nothing | at once | at once |
| 1 MB/s | 10.0 s | `pack`, `second_copy`, `close_file` | refused after 1.0 s, "Another program has this history open." | 5.9 s after closing had returned |
| 300 KB/s | 10.0 s | the same | the same | 17.3 s after |
| 100 KB/s | not at all: "The disk does not answer." | | | |

The log of the failing run does not show how long closing took or what it said was left. That it was the same there is the best explanation, and
not proven.

So `Keeper::close` gives back control when its time is over, and the thread that writes goes on: it ends what it has begun, and then puts
the whole `-wal` file into the database and flushes that. The folder is taken until then, and `Claim::of` waits for one second.

SQLite can refuse in the same words, but not here. In one process the next keeper gets the folder only after all files are closed, and
Windows lets go of locks before `CloseHandle` is done [4].

Between two processes there is only SQLite's lock, and opening waited 100 ms for it. The real program, with 23,000 edits
and a disk that writes 100 KB/s, closed and started again at once: in two of three tries the second window said that the script
is already open in another window, showed the file without the kept changes, and kept nothing. The first process ended 0.4 s and 2.0 s after its
window. A process cannot end while the system is still flushing for one of its threads.

With the repair, on the same disk:

| What | The disk writes | Result |
|---|---|---|
| The steps of the test | 1 MB/s | Closing returned after 10.0 s with the same three things left. Opening waited 6.0 s and had the history |
| The real program, seven times | 100 KB/s | The second window had every kept change and went on keeping, each time. In two of the seven it came after 2.3 s, because it had waited for the first process. Otherwise it took 0.3 to 0.4 s |
| The real program, once | 300 KB/s | The same, after 0.3 s |
| The real program with Close Anyway asked for, twice | 100 KB/s | The same, after 0.3 s. The window closed by itself before the button came |

This was on Linux. On macOS only the tests run, in CI. On Windows the steps of the test were repeated for 40 minutes on each of six
of GitHub's machines, three with the repair and three without, while other programs wrote to the same disk:

| Other programs that write | Without the repair | With it |
|---|---|---|
| none | 1,770 times, never refused | 1,827 times, never refused |
| 2 | 921 times, never refused | 1,078 times, never refused |
| 6 | 657 times, refused once: closing had returned after 10.0 s with the same three things left, and the history was free 3.8 s later | 779 times, never refused. Once closing ran out of time in the same way, and opening waited 6.2 s |

So the cause is the same on Windows. That SQLite or Windows refuses a lock after everything is closed was never seen.

## How others do it

- SQLite says that a program can meet `SQLITE_BUSY` while the last connection is closing and cleans up, and that programs should be prepared
  for it [1]. With exclusive locking everybody else gets it all the time [1]. The busy timeout is only a number of milliseconds
  to try for [2]. It does not know why the file is locked.
- Microsoft: locks that a process leaves behind are released by the system, but the time that takes "depends upon available
  system resources", and it recommends to unlock explicitly [3].
- Firefox has the same problem and says so in its source: "If you close Firefox and very quickly reopen it, the old Firefox may still be
  closing down." It tries for five seconds, every 100 ms, before it says that Firefox is already running [5].

1. https://www.sqlite.org/wal.html, sections 8 and 9
2. https://www.sqlite.org/c3ref/busy_timeout.html
3. https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-lockfileex, remarks
4. https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-unlockfileex, remarks
5. https://github.com/mozilla-firefox/firefox/blob/main/toolkit/xre/nsAppRunner.cpp, `LockProfile`

## Decisions

### D1. When the time is over, closing begins nothing more
Packing and the second copy ended with the limit already. Bringing the `-wal` file into the database did not. Now it is left too, and
`close_file` is among what is left. Nothing is lost by that: every edit is flushed before closing begins with any of this, and
the next opening reads the `-wal` file, as it does after a crash. What the disk is busy with at that moment still has to end. Nobody can take
that back.

This is for a disk that stalls. On one that is only slow it changed nothing that could be measured: the time went into one write of packing
that had begun before, with the automatic checkpoint that SQLite adds to it after every 1,000 pages. To turn that off while closing was tried and
taken back. Then all 8 MB were left for one flush at the end, and the folder was free 16.3 s after closing at 1 MB/s, and not 5.8 s. So on a slow disk it
is the waiting (D3) that helps.

### D2. A sign says whether somebody may still write
Waiting longer for everybody would be simpler, and Firefox does that. But a script that really is open in another window is opened a second time by
every double click, and there would be nothing to see for seconds. So the two are told apart.

The folder gets an empty file `open`. A keeper holds a shared lock on it from opening on, and lets go of it when the app closes the
history or leaves it (D4), before `close` returns and without touching the disk. Whoever finds the database locked tries for an exclusive lock on
`open`:

- It is refused: somebody may still write. The answer is `in_use`, as before.
- It is given, and let go of again: the history is only being closed. Opening tries again until it gets the database.
- There is no such file, or the system has no locks: nobody can say. The answer is `in_use`, as before.

The lock on `open` decides nothing but the words and the waiting. Who may write is decided by SQLite's lock alone, as before, and
in one process by the claim on the folder. If the system loses the lock on `open`, somebody waits in vain and nothing else happens. A killed
program leaves no lock behind, so the file need not be removed, and it never is: a lock on a file with a removed name would say nothing.

A lock on `flushed` instead would not do. Windows keeps others from writing what is locked, and the thread that flushes writes there.

### D3. Opening waits ten seconds at the most
That is as long as the window tries to close before it says that the disk does not answer. A disk that has to start turning needs
most of it. In the same process a keeper waits as long, and one second for one that is not closing, as before. After that the answer is a
reason of its own, `still_closing`, and the window says that Écrit is still busy closing the script, and to open it again in a little while.
Whoever only looks whether there are changes in another history waits one second, and then nobody can say, as when it is open.
Copy Kept Changes waits one second too, because the window is in use meanwhile.

### D4. Close Anyway leaves the history
It ends the window although not everything is on the disk, so the history was never closed, and the sign would stay until the process has ended. Now
the app calls `leave`. That is what happens when nobody has the keeper any more: it goes on trying as long as the process is there.

### D5. The test that found it
`long_ago` in `tests/test_history_binding.py` needs a history that is completely closed, because one test takes its second copy away. It now
says so and gives closing a minute. That does not hide the fault: tests of their own open a history that is still being closed, in the same process, in
another one, and with the whole program.
