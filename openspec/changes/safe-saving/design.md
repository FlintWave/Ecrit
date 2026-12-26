# Design

Rules: "Saving", "On opening" and "Changes made outside Écrit" in section 5 of the design in `first-working-version`. Measured faults of
disks and methods: S2 to S8 of `openspec/research/2026-12-23-safe-to-use-gate.md` and its reviewer's list. How a file is replaced on the
three systems, with sources: `openspec/research/2026-12-26-replacing-a-file.md`.

## Parts

| Part | Does |
|---|---|
| `ecrit-core`, `fountain/again.rs` | Reading a file again with the IDs that are already known |
| `ecrit-store/src/files/place.rs` | A folder that was opened once, and files in it, without following links |
| `.../files/names.rs` | What the files beside a script are called, and what that says about them |
| `.../files/system/` | What Linux, macOS and Windows each do in their own way |
| `.../files/swap.rs` | Writing a whole file so that the old or the new one is there at every moment |
| `.../script.rs` | One open script: session, history, file, and what to do in which order |
| `ecrit-py`, `ecrit/app/live.py` | Opening, saving now, closing and how things stand, on the live project. Saves are jobs that have to finish, and outside changes come in as edits like any other |

## Decisions

### D1. The order of a save
1. Freeze the script, write it with `fountain::write`.
2. Read the file on the disk and compare its hash with the last known one. If it differs, take the change in first (D6).
3. Refuse a file that may not be written (its own permission, not only the folder's).
4. Record in the history: a save has started, with size and hash. Flush the history.
5. Look once more whether the file is still the one from point 2. Write a new file beside it, give it the permissions, owner and attributes
   of the old one, flush it, swap it in, flush the new file again and then the folder. Read the script by its name and compare: some
   systems say that they have swapped and have not.
6. Look at the file that was swapped out. If it is not the one from point 2, another program saved in that instant: keep it and take
   it in. It is removed only after both flushes have worked. After a flush that failed, nothing old is removed.
7. Record that the save finished. Only now the state is "Saved", if nothing was typed since.
If nothing changed since the last save, nothing is written.

### D2. Where swapping does not work
On FAT and exFAT, on folders where a swap fails, for a file with several hard links, and for one whose owner, permissions or attributes a new
file cannot get: a complete spare with the new script is written and flushed beside the script, then the script is written in place and
flushed, then the spare is removed. Its name does not end in `.fountain`. A folder that a Flatpak user picked is a FUSE folder over an
ordinary disk, and swapping works there.
- **FAT is recognized, not tried.** Linux does swap on FAT, and a power cut then destroys the script. Behind the portal FAT is told by the length
  of name that it allows, and by the permissions of a new file, which do not hold there.
- **What is longer than before is written first,** behind the old end. A full disk shows there, before anything old is overwritten. After an
  error the old script is written back.
- **The spare is not renamed** on its way, because FAT can keep both names for one file. Its name says how long it has to be, with a
  checksum, so a spare that was cut off is told from a whole one without the history.
- **A single file that a Flatpak user picked** is replaced by a plain rename. A swap works there once, but the portal loses sight of the other
  file and leaves one more on the disk with every save. Nothing can be looked at afterwards, so the look before is all there is. On FAT it is
  written in place, and after a power cut the portal does not show the spare any more. The words are in the history then.
- **A folder that takes no new files** gives an error, and the script is not touched. The words are in the history.

### D3. Names and links
The script that the writer picked may be a link. It is followed once and the file behind it is saved. Nothing else is ever written
through a link. On Linux and macOS every name is looked up in the folder that was opened. Windows has only paths, so the folder is held
open there in a way that nobody can rename or remove it.
Temporary files are called `.~Name.fountain.….tmp`: cloud programs leave out names that start or end like that. Each belongs to one script and is
in one of two states. It was being written, and then the script had not been touched yet and nobody needs it. Or it is whole: the new script before
the swap, and after it what stood there. They are removed at the next opening if they are ours and older than the last finished save.

### D4. When
Two seconds after the last edit, at the latest 30 seconds after the first unsaved one, on losing focus, on Ctrl+S and on closing. One
save at a time. An edit that comes while one runs starts the next one.
All of it runs on threads of the store. The page only hands over edits.

### D5. Opening
The table "On opening" in the design decides: the file is the last finished save, a save that was started, a damaged piece of one, or
something else. A damaged piece is recognized by the recorded size and hash, before anything is taken for an outside change. It is set
aside, never deleted. After a crash the newer edits from the history are in the script, with the number of words recovered.
The file is read with the IDs from the history. Closing, opening and saving without an edit writes the same bytes.
IDs alone are not enough for that. Two speeches in a row are one in the file, and an empty paragraph is a blank line, so each paragraph of
the script also has to know in which bytes it stands. Two ways, because the same file can mean two things:
- `read_again`: the hash says that this file was written from this script. Whatever the file says about a paragraph, the script knows better.
  The words of the script are laid over the lines of the file, and while nobody edits, the file is written as it is, also if a newer
  version of the program would choose another spelling.
- `read_changed`: another program changed the file, and that has been taken into the script. The paragraphs are found by their words
  (`match_paras`). What the script has and the file has not is still to be written, also if it is only another kind or some spaces.
A file without a history gets a new one. A file that cannot be read is not opened, and nothing is written.

### D6. Changes from outside
The app looks when it opens, when its window gets the focus, every three seconds, and before each save. Which version to compare with:
rules 1, 3 and 4 of "Which version to compare with" in `openspec/research/2026-12-24-outside-changes.md`. Rule 2 comes with
`project-folder`. The history knows every file that was written, read or combined, by hash.
While a composition is running, the change waits. Where the app has to ask, saving stops, typing and the history go on, and the state
says that a question is open.

**A file that is still being written is not a change yet.** Many programs empty a script and write it anew, and on a slow disk or in a cloud
folder that can take a while. Whoever reads it in between finds a piece, and everything that is missing would look deleted. So a file that differs
is taken in only when it has stayed the same for a while, in size, time and content, and a save waits for that too. How long is settled in 2.4 from
what other programs do. If what stays is empty, or a known version that breaks off, the app asks.

### D7. Closing
The script is saved, then the history is flushed. If the script cannot be saved but the history can, closing is possible and says where
the words are. If neither works, the app does not close by itself: it offers to save a copy elsewhere. When the computer shuts down, it asks
the system for time and does the same. A copy goes to a name that nothing has yet. It is written and flushed beside that and then gets the name, so
it is never there in part, and it takes the place of nothing.

### D8. How things stand
`Saved`, `Saving`, `Unsaved` for a moment, `NotSaved` with a reason in plain words, `Question`, and whether the history is kept. The page
never waits for any of it. A disk that does not answer for a second is a reason.

### D9. Files of any size
There is no size that would not be written or could not be opened again (D13 of `project-backbone`). The first plan refused more than 32 MB.

### D10. A folder that is moved while its script is open
On Linux and macOS an open folder stays the same one wherever it goes, so without a look at its path the script would be saved into the trash
and nobody would know. With each look of D6 it is compared whether the path still leads to this folder.
- **It has another place:** saving goes on there, because the script belongs to its folder. The window and the small file of the history
  (`place.json`) take over the new path.
- **It is in the trash, or gone:** saving stops, typing and the history go on, and the state says where the script was and what can be done.
- **Something else is at the old path:** that is another folder, and nothing is written into it.
- **Only the script is gone from its folder,** or has another name: saving stops, and the state says so and offers to put it back. That is never done
  without asking, because the writer may have renamed or deleted it on purpose.

On Windows nobody can move or rename the folder while the script is open. Windows says itself that the folder is in use.

## Risks

- **An error in the order of steps shows only in a power cut.** The harness from the history work cuts the power during real saves, on
  ext4, btrfs and FAT, with a drive that loses what was not flushed. The old way of saving has to fail in the same run.
- **Windows and macOS** are only tested by CI, without power cuts. Microsoft promises nothing about `ReplaceFileW` and power cuts, and does not
  say whether a folder that is flushed keeps its names. The swap can also fail half way: the script's name is then missing and the old script
  stands under the name of the one that was swapped out. It is put back at once, or at the next opening.
- **FAT after a power cut.** The script is whole, or its spare is. But what was being written can be broken in the tables of FAT, and as soon as
  that file is looked at or removed, Linux lets nobody write to the disk until it is repaired. The state "not saved" has to say that.
- **In place there is a gap.** Another program that saves between the last look and the writing is overwritten on Linux and macOS. That is
  about as long as the script takes to be written once. Windows keeps others out for that time.
- **A program that holds the old file open** and writes into it after the look at what was swapped out writes into a file that is gone.
- **Reading a file again is not perfect.** Long random runs find about one case in some hundred thousand in which the next save spells a line
  differently from before, always in files that are hardly text. No words were lost in any of them (1.4).
- **Other programs hold the file open** (Windows virus scanners). A swap that is refused is tried again for some seconds.
