# Research: can SQLite hold the writing history?

Gathered 2026-12-24 by experiment, for step 3 (`project-and-history`). Rust with `rusqlite` 0.44.0 and
its built-in SQLite 3.55.0, on Linux 7.3.6. The records were made up in the shape of the core's
`Record`, one commit per key.

## Conclusions

**Yes, SQLite holds.** 3,300 forced kills and more than 7,000 virtual power cuts with a real flush lost
no acknowledged record from a mounted disk, and the same tests failed loudly when the flush was left
out. Settings: write-ahead mode, `synchronous=NORMAL`, **`locking_mode=EXCLUSIVE`**, and a second thread
that calls `fdatasync` on the `-wal` file at most every 500 ms.

What the design should change or add:

1. **Use exclusive locking.** In the default mode a full btrfs disk killed the process with SIGBUS in 2 of
   3 cases, because SQLite maps its `-shm` file into memory. Exclusive mode has no `-shm` file. The
   price: no other program, the `sqlite3` command included, can read the history while the app runs.
2. **Put a checksum on every row.** One changed byte of text passed both `quick_check` and
   `integrity_check`. SQLite does not checksum its pages.
3. **Remember the last flushed record number outside the database.** A missing or cut `-wal` opens with
   no error, only with fewer records.
4. **Watch for the file being moved or deleted.** 1,000 writes to a deleted database all "succeeded".
5. **Qualify "an app crash loses at most the last key".** With the drive stalled (2 s per write), a
   commit waited up to 2 s even with the flush on its own thread, and 8 to 10 s with the flush on the
   writer's thread. Keys typed meanwhile are only in memory.
6. **A flush done as a commit must change a value.** Writing the same value again writes nothing and
   flushes nothing (7 µs against 265 µs), and reports success.

## 1. Current facts

All pages read 2026-12-24.

- SQLite 3.55.0 (2026-12-07) is newest and is what `libsqlite3-sys` 0.41.0 builds in
  ([changes](https://www.sqlite.org/changes.html)).
- `NORMAL` in write-ahead mode: durable across an app crash, never corrupt, but the last commits may
  roll back after a power cut. `FULL` syncs the WAL at each commit and is durable
  ([pragma](https://www.sqlite.org/pragma.html#pragma_synchronous)).
- `fullfsync` and `checkpoint_fullfsync` select macOS `F_FULLFSYNC`; both are off by default. Rust's
  `File::sync_data` already uses `F_FULLFSYNC` on Apple systems (Rust 1.99.0, `sys/fs/unix.rs`).
- **WAL-reset bug:** rare corruption with two connections writing or checkpointing at once, in 3.7.0 to
  3.51.2, fixed in 3.51.3 ([wal](https://www.sqlite.org/wal.html#walresetbug)). A search found no
  report of a WAL bug in 3.55.0, which is only 17 days old.
- `quick_check` skips the matching of indexes to tables and runs in O(N)
  ([pragma](https://www.sqlite.org/pragma.html#pragma_quick_check)).
- `VACUUM INTO` leaves no deleted content in its output, but an interrupted output may be corrupt
  ([vacuum](https://www.sqlite.org/lang_vacuum.html)).
- `.recover` salvages what it can ([recovery](https://www.sqlite.org/recovery.html)). It needs
  `sqlite_dbpage`, which the Homebrew `sqlite3` here and `rusqlite`'s build lack.
- A drive that reports a flush it has not done defeats all of this
  ([howtocorrupt](https://www.sqlite.org/howtocorrupt.html)).

## 2. Flushing twice a second

All three ways put the last commit on the disk:

| Flush | Writer waits for it | Typing 30 s: flush per second, sent to disk | Verdict |
|---|---|---|---|
| `fdatasync` on the `-wal` from another thread | No | 61 ms, 72 KB | **Chosen** |
| One small `FULL` commit | Yes | 24 ms, 78 KB | Works, but holds the writer |
| Passive checkpoint | Yes | 49 ms, 98 KB | More work, no gain |

These are waiting times on a loaded machine (load average 20 to 60), so differences between the rows
are noise.

**Proof.** The virtual drive logged every write and flush, and the writer added a mark to that log after
each flush returned. The disk was then rebuilt as of the last flush before the mark, with everything
later thrown away, and the marked record had to be there. All such cuts passed (up to 150 per run).

## 3. App crash

The writer was killed with SIGKILL at random moments, at 10 records a second and unthrottled.

| Flush and locking | Kills | Failed to open or check | Acknowledged records lost |
|---|---|---|---|
| WAL `fdatasync`, normal | 1,000 | 0 | 0 |
| `FULL` commit, normal | 1,000 | 0 | 0 |
| Checkpoint, normal | 300 | 0 | 0 |
| WAL `fdatasync`, exclusive | 1,000 | 0 | 0 |
| Control: 10 records held in one transaction | 200 | 0 | 34 runs, up to 9 |
| Control: `journal_mode=OFF` | stopped at first damage | `quick_check` failed on kill 5 | - |

A queue of records waiting in the app was not modelled.

A kill between a session's last record and its packing left that session unpacked for good in the test
program. Pack every closed, unpacked session on opening.

**With the real program** (2026-12-25, `tests/program/test_kills.py`). The program itself is killed while it writes in the
script, the title and plan documents, while it starts and while it closes. Whatever `History.standing()` had called
committed has to be there on the next start, each edit as a whole, with undo back to the file.

| Run | Kills | Edits | Problems |
|---|---|---|---|
| By hand | 520 | 305,038 | **0** |
| Each time in CI | 32 | about 19,000 | 0 |
| Control: edits are called safe before they are, on a slow disk | until found | | found |
| Control: the last third of the `-wal` is cut off | until found | | found |
| Control: rows are deleted from `records` | until found | | found |

In 12 of the 520 the newest edit was in the file, but the program had been killed before it could say what that edit was.
There the number was checked and the content was not.

## 4. Power cut

**Method.** QEMU, with `dm-log-writes` inside the guest
([kernel doc](https://docs.kernel.org/admin-guide/device-mapper/log-writes.html)). Each cut rebuilds the
disk from the log: everything before one flush is kept, and of the writes after it either none, a random
half, a random half of their 512-byte sectors, or about 90%. It then mounts, checks, opens, writes one
more record and checks the second copy. It does not model a drive that lies about flushes, damaged
sectors, or real hardware.

Each run: 300 random cuts, plus the cuts right after acknowledged flushes.

| Run | ext4, bad of 300 | btrfs, bad of 300 |
|---|---|---|
| WAL `fdatasync`, checkpoint every 200 pages | 0 | 0 |
| WAL `fdatasync`, checkpoint every 1,000 (four runs on ext4) | 2 of 1,200 (see below) | 0 |
| `FULL` commit, every 200 and every 1,000 | 0, 0 | 0, 0 |
| Checkpoint as the flush | 0 | 0 |
| Exclusive mode: `fdatasync`, `FULL` commit | 0, 0 | 0, 0 |
| **Control:** no flush, but marks claim one | 85 | 115 |
| **Control:** `synchronous=OFF` | 180 | 251 |
| **Control:** the drive throws flushes away | 247 | 257 |

The two ext4 failures were the filesystem refusing to mount after a torn sector. In the one examined,
the ext4 superblock checksum was wrong; after `e2fsck` all 9,000 records were there. This needs a drive
that tears a 4 KB write, and it is not SQLite's doing. The second copy does not help, being on the same
disk.

**With the real history** (2026-12-25, `tests/power/run.sh`). The same method with the code of `ecrit-store`: 4,008 edits
in script, title and plan, 19 times closed and opened, 4 times a new file after trouble. At each of about 250 moments a
mark in the log says which edit `History.standing()` called flushed. After each cut the history is opened by the real code,
has to have all of these, each edit as a whole, has to tell nothing that is not so, and has to undo everything.

| Run | ext4 | btrfs |
|---|---|---|
| **As it is** | **0 bad of 300** | **0 bad of 300** |
| Control: `fsync` and `fdatasync` do nothing | 99 bad of 100 | 100 bad of 100 |
| Control: the drive throws flushes away | 99 bad of 100 | 95 bad of 100, 48 of them did not mount |

Seed 976365968. In the 300 cuts, 1,255 and 1,123 edits more than promised were there. No filesystem was broken without a
control. The first control is a coarse one: without any flush almost nothing reaches the disk in so short a time, and most
cuts find no history at all.

## 5. Trouble

| Case | What the app sees | What can still be read |
|---|---|---|
| Disk full, normal locking, btrfs | **SIGBUS, process dies** | All acknowledged records, after space is freed |
| Disk full, exclusive (both), or normal on ext4 | "database or disk is full"; writes resume on the same connection once there is room | Everything acknowledged |
| Flush on a full disk | A `FULL` commit can fail; `fdatasync` succeeded | - |
| Failed flush, `FULL` commit | "disk I/O error" | All 400 records once the disk returned (one run on each filesystem; not a guarantee) |
| Failed flush, `fdatasync` | EIO, then the filesystem turned read-only | The 200 acknowledged; the 200 written after were gone |
| File made read-only while open | Nothing: writes continue | All |
| Opened read-only | "attempt to write a readonly database" | All. In exclusive mode, a read-only folder with a leftover `-wal` would not open |
| Page zeroed or garbled | `quick_check` reports it | 2,988 of 3,000 by scanning from both ends or by `.recover` |
| One byte of text changed | Both checks say ok; the row checksum catches it | The other 2,999 |
| First page garbled | "file is not a database" | Nothing; use the second copy |
| `-wal` missing or cut to 100 bytes | **No error** | 1,000 of 1,600 |
| `-wal` cut in half or garbled | **No error** | 1,505 to 1,507 of 1,600 |
| `-shm` damaged | Nothing | All |
| All files deleted while open | **No error for 1,000 writes** | Only through the open connection |
| Second process, normal mode | "database is locked" after the wait; a same-numbered row is refused | All |
| Second process, exclusive | Cannot open | - |
| One read held open, 20,000 records | WAL grew to 96 MB, truncated after it closed | All |

## 6. Speed and size

| Measure | Result |
|---|---|
| One commit, `NORMAL` | 8 µs median, 17 µs p99, 10 ms worst |
| One commit, `FULL` | 195 µs median on this SSD |
| One flush (`fdatasync`, 5 records) | 0.2 ms median, 1 ms p99; 4 ms median and 0.3 s worst while typing under load |
| A year, 1.5 million records, all as rows | 533 MB |
| The same, closed sessions packed | **53 MB**: 21 bytes a record, plus 20 MB for 150 full copies |
| Packing a session of 3,000 | 3 ms |
| Open and find the newest record, cold | 1 to 20 ms |
| Read the newest full copy | 1 ms |
| Read and unpack 10,000 records since it | 9 ms (applying them in the core not measured) |
| `quick_check`, cold | 0.24 s packed, 6 s unpacked (76 s once, under heavy load) |
| `VACUUM INTO`, packed | 43 ms (backup API 65 ms) |

Measure sizes again with the core's records; made-up typing may compress differently.

**With the real core** (2026-12-25, `tests/year_of_writing.py`, release build): 1,500,041 edits in 299 sessions, letter by
letter, in a script that stays at about 120 pages, its title and 12 plan documents, with splits, pastes, cuts and undo.

| Measure | Result |
|---|---|
| Size | **99.5 MB**, and 97.9 MB for the second copy |
| Of that, the edits | 24 MB, 16 bytes for each |
| Of that, 706 full copies of a part | 72 MB |
| Writing all of it | 69 s; the process had 129 MB at most |
| Closing | 1.4 s at most |
| Open, from the disk | 144 ms, and 28 MB of memory |
| Open, when the system still has the files in memory | 60 ms |
| First undo | 0.07 ms |
| The real program, until somebody can write | 340 ms; 220 ms where nobody has written yet |
| Its memory | 127 MB at most; 102 MB where nobody has written yet |
| Its slowest key of 25 | 6 ms; 4 ms where nobody has written yet |
| Undo of the whole year, back to the file | 60,438 steps in 7 s, and all of them again |

It is almost twice the 53 MB from above because of the full copies. There are more of them, because each session leaves two
or three. Undoing the whole year takes **1.75 GB** of memory, about 1.2 KB for each edit, because everything that was undone or can be
undone is held. Nobody presses undo 60,000 times, but a session is that expensive for as long as it is open: 10,000 edits
are about 12 MB.

## 7. Erase

A sentence was placed in rows, a long overflowing row, a packed session, a full copy and the second
copy, then searched for in every file, inside compressed blocks too.

| Steps | Still found in |
|---|---|
| `DELETE` alone, any setting | database, WAL, second copy |
| `secure_delete=OFF` or `FAST`, then checkpoint `TRUNCATE` | database, second copy |
| the same, then `VACUUM`, then `TRUNCATE` | second copy |
| `secure_delete=ON`, `DELETE`, `TRUNCATE` | second copy only |
| then the second copy made again | **nowhere** |
| `DELETE`, `VACUUM INTO` a new file, remove the old database, WAL and copy | **nowhere** |

Twenty files with random inserts, updates and deletes kept the sentence in 0 of 20 with
`secure_delete=ON` and 20 of 20 with it off. No program can erase the disk's freed blocks, backups or
snapshots. Not tested: splitting a pack at the chosen date, or a power cut during erase.

## For the plan

**Open**, in this order, on the one writer connection:

1. `PRAGMA locking_mode=EXCLUSIVE` (first, before anything reads the file)
2. `journal_mode=WAL`, `synchronous=NORMAL`, `fullfsync=ON`, `checkpoint_fullfsync=ON`,
   `secure_delete=ON`; leave `wal_autocheckpoint` at 1,000
3. If `user_version` is 0, create everything in one transaction and set it; flush the folder
4. Read the newest record number. If it is below the number remembered outside, say so
5. Read the newest copy, apply later records, verifying each row's checksum
6. Pack closed sessions; run `quick_check` when the writer is first idle

**Schema** (tested in this shape, apart from `format`):

```sql
CREATE TABLE meta(key TEXT PRIMARY KEY, value);
CREATE TABLE records(id INTEGER PRIMARY KEY, format INTEGER NOT NULL,
  session TEXT NOT NULL, seq INTEGER NOT NULL, at_ms INTEGER NOT NULL, base INTEGER NOT NULL,
  origin TEXT NOT NULL, step_session TEXT NOT NULL, step INTEGER NOT NULL,
  edit TEXT NOT NULL,       -- JSON: before, after, commands
  crc INTEGER NOT NULL);    -- over the whole row
CREATE TABLE packs(first_id INTEGER PRIMARY KEY, last_id INTEGER NOT NULL, session TEXT NOT NULL,
  first_ms INTEGER NOT NULL, last_ms INTEGER NOT NULL,
  data BLOB NOT NULL);      -- zstd with checksum, one JSON record per line
CREATE TABLE copies(after_id INTEGER PRIMARY KEY, at_ms INTEGER NOT NULL,
  data BLOB NOT NULL);      -- zstd with checksum
```

Readable later with `sqlite3` (`writefile`) and `zstd -d`.

**Flush:** the flusher keeps one handle on the `-wal`, opened after the first commit. At most every 500 ms,
and at once on save, paste, focus loss and close: read the last committed number, `sync_data()`, then
publish that number as flushed. After any flush or write error, stop using the file: set it aside and
start a new one from a full copy and the records still in memory.

**Second copy**, at session close: `VACUUM INTO` a temporary name, flush it, rename, flush the folder.

**Damage:** `quick_check` or a checksum fails: set the file aside, take rows from it and the second copy,
start a new file, tell the writer. Read packs one by one and rows from both ends.

**Erase:** finish a save; delete and add the full copy for the chosen date in one transaction;
`VACUUM INTO` a new numbered file; flush, rename, flush the folder; only then remove the old database,
its WAL, the second copy and set-aside files; make a new second copy. Opening takes the highest complete
number, so a new database never meets an old WAL.

**While running:** check now and then that the path still leads to the open file.

**Tests to keep**, each with its control:

| Test | Control that must fail |
|---|---|
| Kill at 500 random moments | Records held in a transaction; `journal_mode=OFF` |
| Power cut with `dm-log-writes`, ext4 and btrfs | No flush; `synchronous=OFF`; flushes thrown away |
| Disk full on btrfs and ext4, each case in its own process | Normal locking must die on btrfs |
| Failed flush; stalled drive | Flush on the writer thread must block longer |
| Damaged page, changed byte, missing WAL, deleted file, second process | Undamaged file passes |
| Erase, searching inside compressed blocks | `secure_delete=OFF` must be found |

**Not tested:** macOS, Windows, xfs, real hardware, a Flatpak data folder, real core records.
