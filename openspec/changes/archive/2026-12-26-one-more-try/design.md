# Design

## What was found

`State::failures` counted how often it could not be begun again. `flush_until` noted that number when somebody asked, and took any higher number for the
answer. But the thread that writes counts a refusal only when it is done with the attempt: what is left of the new file is removed first, and
it is looked whether the old files are still there. That takes some time, and how much depends on the system. Whoever asked in between was given the refusal from before.

Tests with a disk that holds an attempt just there, before the repair:

| Asked while the refused attempt was still ending, and the disk worked again | Answer |
|---|---|
| `flush`, `erase`, `resume`, `close` | "other error", 20 times of 20 |
| `close` after Close Anyway | the same |

There is a second way to the same fault. While a file is young, a flush of it or a write into it that is refused counts at once. If that had begun before the question, it
was taken for the answer too, 20 times of 20. The same goes for a mistake in the thread that flushes.

In the run of CI it must have been a refusal from before the question too. "other error" comes only from the disk of the tests, and that had
stopped refusing before the flush was asked for. The log does not say on which of these ways it came. The run itself was not repeated.

All places that look at how often something failed:

| Where | What it is for | The same fault |
|---|---|---|
| `Keeper::flush_until` | `flush` and `erase`, and the first part of `resume` and `close` | yes |
| `Keeper::close`, its second part | the files were deleted while it was being closed, or the history was left before | yes |
| `Keeper::wait_for_file` | after damage was found, and when a question to the file was given back | not found. It counted only from when the old file had been given up or the question given back, and by then an older refusal has been counted. Nothing tested that, so there is a test now. It follows the same rule as the others |
| `Rest::failures` in `writer.rs` | how long the thread rests between attempts | no, nobody is answered with it |
| `Held::failures` in `held.rs` | how often a deleted file could not be read | no, as before |

## How others do it

- PostgreSQL has the same question when somebody asks for a checkpoint while one is going on. It counts how many have been *started*, notes that number
  with the request, and waits "until ckpt_started changes. Now you know a checkpoint has begun since you started this algorithm" [1]. Only then it
  waits for the end of it. Failures are only counted there, so one from before still counts: "If ckpt_failed is different from the originally saved value, assume request
  failed". That is what happened here.
- Linux: `synchronize_rcu` must not count a period that is already going on. `rcu_seq_snap` returns "the earliest value of the grace-period sequence number that will indicate that a full
  grace period has elapsed since the current time" [2]. A number is given at the start, and the question notes which one would be enough.
- Linux, errors of files: `errseq_t` lets anybody "tell whether it has changed since a previous point where it was sampled" [3]. That says when an error was
  *recorded*, as our counter did, and not when the work began that led to it.

1. https://github.com/postgres/postgres/blob/master/src/backend/postmaster/checkpointer.c, comment on `CheckpointerShmemStruct` and `RequestCheckpoint`
2. https://github.com/torvalds/linux/blob/master/kernel/rcu/rcu.h, `rcu_seq_snap`
3. https://docs.kernel.org/core-api/errseq.html

## Decisions

### D1. A refusal knows when its attempt began
There is a number already, `asked`, that goes up whenever the disk is asked for something. Now it goes up whenever one of the two threads begins
something, under the lock that also says what that is. A refusal is noted with the number of what was refused. Whoever asks notes the number of that moment, and only a refusal
with a higher one began later. Numbers and not times, because two things can happen at the same time of a clock.

There are two threads, but it is always the one that writes that takes note. The one that flushes hands over its fault together with the number of the flush. Damage that somebody finds while
reading counts for the attempt in which the damaged file was begun. So it is an answer for those who asked before that, and for nobody else.

### D2. One more attempt, at once
If there is trouble and nothing was begun again since the question, whoever waits asks for an attempt as soon as they see that. While the old one is still going on, the request
stays, and the thread takes it when it is done. If a new one has begun already, nothing more is asked for. Otherwise each flush would
cost two attempts.

A new file can also be given up for something that is older than the question, for example because the thread that flushes was still busy with the
file before and makes a mistake there. Then the attempt that began it does not count any more, and whoever waits asks for another. The first version
of this repair left that out, and they waited until their time was over.

`resume` can still take two while the disk refuses, as before: one because it asks for a flush, and one when the question to the file comes back.
A project that is being opened gets a second chance that way, so this stays.

### D3. The limit
Nobody can end what the disk is busy with. So whoever waits does so for the old attempt and the new one together, and their own limit holds for both. When that is over, the answer is as before why nothing is kept at
the moment. That may be a refusal from before. The other choice would be "The disk does not answer". It would hide from the
writer that the disk is full, whenever that is slow as well.
