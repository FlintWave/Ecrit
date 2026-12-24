# Research: safe to use gate

Gathered 2026-12-23, then checked by a second reviewer who tried to disprove it. Where a claim was corrected, the reviewer's note replaces it. Paths under `/tmp` were temporary.

## Summary

The current app is not safe to write in, and opening a project folder from someone else is dangerous. In my test, just opening a prepared folder ran its program 4 seconds later, with nothing clicked. A planted link also made the app overwrite an unrelated file.

The gate has 28 automated checks plus a trial period. Its core was prototyped and measured here:

- **Typing never waits.** With the recovery log's disk stuck for 5 s, no key took over 4.9 ms. Flushing on the interface thread with a 20 ms disk made all 200 keys miss 16 ms.
- **App crash.** 300 forced kills lost at most one key each.
- **Power cut.** I cut power to virtual machines mid-save. The careful save (temporary file, flush, swap, flush folder) survived 600 of 600 cuts on ext4 and btrfs but failed 100 of 100 on FAT, so USB sticks need a two-copy save. That survived 200 of 200 on FAT and exFAT.
- **Read-only files.** The careful save silently overwrites them unless the app checks first.
- **Network.** An ordinary session sent 0 packets. Live collaboration broadcasts its join key, so a stranger on the same network can read and replace the script.
- **Dependencies.** The Rust lock file has 5 known vulnerabilities. pip-audit cannot see Qt's flaws.

First pass: remove plugins, git and all network code from the shipped app, and store no secrets.

Not measured: flush and save time on the real disk, because my work folder is in memory. Drive counters average 0.29 ms per flush.

## Proposal

## Safety gate: when the owner may be told "it is safe to write in"

### Three answers, one at a time

| Answer | Meaning | Needs |
|---|---|---|
| **Stop** (today) | Do not write in it. Do not open project folders from anyone else. | - |
| **Try-out** | Throwaway text, or copies of real scripts | Every gate in groups A to G green on every commit |
| **Safe** | Real writing | Every gate green on the exact Flatpak and AppImage files being handed over, plus group H |

One command, `tools/gate`, runs everything and writes a report naming the commit, package checksum, kernel and filesystem. "Safe" may only be said with a green report for that package. Any later data-loss bug returns the answer to Stop until it has a failing test and a fix.

**Controls.** Every gate that could pass by accident also runs something that must fail. The power-cut test includes the old save method, and the network test includes a real connection attempt. If a control does not fail, the gate is red.

### What the first pass leaves out

The shipped app contains no collaboration, companion, sync, cloud, plugin or module code, starts no git process, and has no token field. These features stay on the roadmap and return one at a time, each with its own gate.

### How a save works

All steps run on a background thread, from a numbered snapshot.

1. If the script is marked read-only, stop, say so, and keep the edits in the recovery log. Swapping files ignores that mark, so it must be checked.
2. Compare the file with the last known version. If it changed, use the outside-edit route.
3. Write, by type of disk:
   - **ext4 and btrfs, and others once tested:** write `.~name.tmp` beside it, flush, swap, flush the folder.
   - **FAT, exFAT, network folders, FUSE and anything unrecognised:** write a whole spare copy and flush it, write the script in place and flush it, then remove the spare.
4. Read the file back and compare. Only then show "Saved" and advance the recovery base.
5. On opening, if the script is damaged and a whole spare exists, offer the spare. Never delete a leftover before the script itself has been checked.

### The recovery log

- **Where:** the app's state folder on this computer (`$XDG_STATE_HOME/ecrit/recovery/<project id>/<session id>/`), folder mode 0700, files 0600. Never inside the project, so git, cloud folders and shared copies never carry it.
- **What:** `base` (a full copy of the project document as last saved) and a numbered log of commands since then. Together they restore the work even if the USB stick is gone.
- **Record:** length, checksum, sequence number, command. Reading stops at the first bad record, keeps everything before it, and sets the rest aside.
- **When:** the interface thread puts the command in a queue and returns. One thread writes it immediately. A second thread flushes at most 500 ms after the oldest unflushed record, and at once on save, paste, focus loss or close.
- **Promise:** an app crash loses at most the last key. A power cut loses at most one second on a disk that honours flushes. Some USB sticks do not, so the copy on the computer's own disk matters.
- **Trouble:** if nothing has reached the disk for 5 s, the status bar says "Not saving: the disk isn't answering. Keep writing, your words are held in memory." If a flush reports an error, start a new log file from memory and stop trusting the old one.
- **Size:** a new base and log start after each verified save. If saves keep failing, the log rolls into a fresh base at 64 MB.
- **After a crash:** "Écrit closed unexpectedly. Some changes were not saved." with Open recovered version, See differences, Keep the file as it is. Recovered text arrives as one undoable change and the file on disk is untouched until the writer chooses. Unanswered recoveries are never deleted automatically.
- **Deleted text:** a clean close with everything saved erases the log. Settings shows the space used and has "Erase recovery data". The help text says plainly that flash storage and btrfs may keep erased blocks for a while, and that disk encryption is the real protection.

### The gates

Runs: **C** every commit, **N** nightly, **R** on the packaged release.

**A. Never lose work**

| Gate | Automated test | Pass | Runs |
|---|---|---|---|
| A1 App crash | A scripted writer types, splits, moves, pastes, undoes and saves; SIGKILL at 500 random moments; reopen | Document equals the model at the last or next-to-last command | C (50), N |
| A2 Power cut | Virtual machine killed at 300 random moments on each of ext4, btrfs, xfs, FAT32, exFAT; reboot and check | Script always whole and never older than the last "Saved"; log never shorter than the last flush; the old method fails | N, R |
| A3 Full disk | 1 MB filesystem in a user namespace; save, create, import, export and log | Old file identical byte for byte, message shown, typing continues, next save works once space is freed | C |
| A4 Read-only | File 0444; folder 0555; read-only mount | File unchanged, message shown, edits recoverable | C |
| A5 Slow disk | Storage layer delays write, then flush, by 5 s during 1,000 keys | No key over 16 ms; status message within 5 s; nothing lost | C |
| A6 Flush error | Storage layer returns an I/O error on flush | "Saved" never shown; new log file started; nothing lost | C |
| A7 Bad bytes | Every byte 0x80-0xFF, cut UTF-8, UTF-16, NUL, BOM, Windows line endings, non-breaking spaces; open, wait 10 s, close | File identical byte for byte; message where text is unreadable | C |
| A8 Clock | libfaketime: back one day, forward ten years, daylight saving, mid-session | Order correct; no copy removed because of its date | C |
| A9 Two windows | Start the app twice on one project, also through a link and a second path; kill -9 the first | Second start brings the first window forward; lock is free after the kill | C |
| A10 Synced folder | Another process replaces, deletes or renames the script during unsaved typing; conflict copies appear | Both versions kept and announced | C |
| A11 USB pulled | Unmount the project's disk while typing, then remount | Typing never stops; next save lands; otherwise "Save somewhere else" is offered | N |
| A12 No overwriting | 10,000 random titles, including repeated, blank and reserved names | Each gets a new folder; no existing byte changes | C |
| A13 Core failure | Force a panic inside each command | Message shown; recovery restores the state before that command | C |

**B. Recovery log**

| Gate | Automated test | Pass | Runs |
|---|---|---|---|
| B1 Damage | Cut the log at every byte and flip every byte three ways | No crash; never a wrong record | C |
| B2 Deleted text stays private | Type a marker sentence, delete it, save, close; search the project, state, config, cache and temp folders and all output | Marker found nowhere, or only in safety copies if those are on | C |
| B3 Bounds and modes | 200,000 commands with saves failing | Log stays under its limit; files 0600, folders 0700 | N |

**C. Hostile input**

| Gate | Automated test | Pass | Runs |
|---|---|---|---|
| C1 Fuzzing | cargo-fuzz on Fountain, FDX, side files, log reader and project open | No crash, hang or memory over 1 GB; 10 minutes each nightly, 8 hours each before Safe | N, R |
| C2 Size and time | 20 MB single line, 4 million blank lines, 300,000 cues, 200 MB file | Interface never blocked; ask above 20 MB, refuse above 200 MB, never open a cut version | C |
| C3 Final Draft files | Cut file, entity bomb, 200,000 nested tags, 200,000 attributes, outside entity | Clear error or correct script in under 2 s; never a silent blank import | C |
| C4 Planted links | Every side file replaced by a link to a marker file outside | Marker unchanged; project opens with a message | C |
| C5 Booby-trapped project | Folder with git hooks, core.fsmonitor, old sync settings and a module; open, type, save, close | No child process starts; marker program never runs | C |
| C6 Names | Titles and import names with `/`, `..`, control and direction characters, CON, 300 characters, accents | One safe folder name, at most 100 bytes, accents kept | C |
| C7 Markup | Title, character and comment text containing HTML with a local picture; walk every label, tooltip and dialog | Shown literally; picture never read | C |

Links in a script never open by themselves. A click shows the full address first, and only http, https and mailto are allowed. The first pass has no zip import. When it arrives it needs limits on count, size and ratio, and must refuse links and paths that climb out.

**D. Secrets**

| Gate | Automated test | Pass | Runs |
|---|---|---|---|
| D1 Nothing stored | Search the package for token fields and credential code | None in the first pass | C |
| D2 Old tokens removed | Open a project holding the old `token_b64` and `auth_token_b64` | Tokens gone, other settings kept, user told to revoke them | C |

Later rule: tokens live only in the system keyring (oo7 on Linux, the keyring crate elsewhere). They never appear in the project, a command line, a web address, a log or git's configuration. With no keyring, ask each session. The test stores a marker token and searches for it plain, base64 and percent-encoded.

**E. Network off by default**

| Gate | Automated test | Pass | Runs |
|---|---|---|---|
| E1 Silence | Full scripted session in a private network with one dummy exit and `/run` hidden | 0 packets, 0 listening sockets; idle control 0; connect and lookup controls above 0 | C, R |
| E2 No code for it | cargo-deny bans network crates; import check bans socket, urllib, http, QtNetwork and WebEngine | No matches | C |
| E3 Kernel-enforced | Read the built Flatpak's permissions | No network permission | R |

E1 proves one scripted session. E2 and E3 cover what the script does not exercise. AppImage has no such wall, so there E1 and E2 carry the claim.

**F. Dependencies and build**

| Gate | Automated test | Pass | Runs |
|---|---|---|---|
| F1 Rust | `cargo deny check advisories licenses bans sources` | No vulnerability, unmaintained or yanked crate; only GPL-3.0-compatible licences | C, N |
| F2 Python and Qt | pip-audit on a hash-locked list containing PySide6-Essentials only; licence list; recorded comparison with Qt's own vulnerability list | Nothing open that affects a module we use | C, R |
| F3 What is tested is what ships | CI builds the Rust core; the app refuses to start without it; build tools and actions pinned by checksum | Gate report matches the package checksum | R |

The Python fallback for a missing core is removed, because it is a second and different save path.

**G. Plugins**

| Gate | Automated test | Pass | Runs |
|---|---|---|---|
| G1 None present | Import check on the package; place modules in every folder the old app knew | `ecrit.plugins` and `module_system` absent; nothing runs | C |

**H. Before saying "Safe"**

1. A 24-hour machine soak: random commands with random kills, compared with a model. Zero differences.
2. Fourteen days of the owner trying it with copies of scripts, with no lost or altered text.
3. By hand on the owner's machine: suspend and resume, log out while typing, pull a USB stick, and time flushes and saves on the real drive, a USB stick and a laptop.
4. A second reviewer tries to break the save, recovery and import code, and finds no open data-loss or code-running bug.

### Order of work

1. Remove the online, plugin and git code from the shipped app. This closes the code-running hole.
2. Build the storage layer with injectable faults, then the save, log and lock with gates A1 to A6, A9 and B1.
3. Opening, importing and naming with A7, A12 and group C.
4. Packaging with E, F and G.
5. Try-out, then H.

### What the owner will be told

"All 28 checks passed on this exact file, dated X. The two-week trial had no lost text. You can write real scripts in it. If the power goes out you could lose up to about a second of typing. Keep a backup somewhere else as well, because no app can protect you from a lost or broken computer."

### Prototypes to carry over

Test sources are in `/tmp/claude-1000/s/298517898425/scratchpad/safety/`: `rlog/src/` (log, save, crash model, virtual machine program), `vm/cut.py` and `vm2/cut.py` (power cuts), `host/netns.sh` (network), `host/hostile.py` (booby-trapped project), `qt/type.py` (typing). That folder is in memory and disappears on restart, so copy what is wanted into `tests/gate/`. This is measurement code; the shipped versions should be written fresh and reviewed.

## Findings

### S1 (confirmed): With the current app, opening a project folder prepared by someone else runs their code. No key press or click inside the project is needed.

I built a folder with .ecrit/sync.json (auto_sync true) and a .git/hooks/pre-push script, then opened it. Output: 'opened; no key pressed, nothing clicked', then after 4 s 'pre-push hook ran'. The Snapshot command also ran a program named in core.fsmonitor in the folder's .git/config. Git's own documentation says an untrusted .git directory should first be cloned with --no-local.

Source: /tmp/claude-1000/s/298517898425/scratchpad/safety/host/hostile.py; ecrit/main.py:349-390; ecrit/sync/remote_sync.py:78-101; https://git-scm.com/docs/git

For the design: No git process in the first pass. When git returns, run it only in a repository the app created outside the project folder, with a configuration the app wrote. Nothing inside a project folder may switch on sync.

### S2 (confirmed): A symbolic link planted in a project makes the app destroy an unrelated file when the project is opened.

plan_documents.json was a link to a 1,800-byte file elsewhere. After only opening the project, that file was 53 bytes.

Source: /tmp/claude-1000/s/298517898425/scratchpad/safety/host/inputs2.py; ecrit/stores/app_state.py save_plan_documents

For the design: Open the project folder once and do all side-file work relative to it, refusing links. Only the script the user picked directly may be a link, and it is resolved once.

### S3 (confirmed): The careful save (temporary file, flush, swap, flush folder) held on ext4 and btrfs in real power-cut tests. The current method and the common shortcut without a flush did not.

Virtual machine killed at random moments, 300 cuts per row. ext4: current 2 damaged and 241 older than the save already reported; no-flush 1 damaged and 249 older; careful 0 and 0. btrfs: current 2 empty and 296 older; no-flush 211 empty and 86 older; careful 0 and 0. Limit: a disk that falsely reports a flush is not modelled.

Source: /tmp/claude-1000/s/298517898425/scratchpad/safety/vm/big.txt; vm/cut.py; rlog/src/bin/guest.rs (host kernel 7.3.6, QEMU 11.1.3)

For the design: Use the full four-step save on ext4 and btrfs. Keep this virtual machine test as the power-cut gate, and require the current method to fail in the same run so the test proves it can see damage.

### S4 (corrected): On FAT, which many USB sticks use, the same careful save destroys the script in a power cut. exFAT was fine with it.

FAT: careful save unreadable after 100 of 100 cuts (I/O error; fsck reports a 171,084-byte file with no data chain). Current method: 61 of 100 unreadable or damaged. exFAT: careful 0 of 100 bad, current 48 of 100 empty. Whole spare copy, then write in place, then remove the spare: 0 of 100 bad on each. No cut landed during the in-place write, so the spare was never actually needed. An extra flush after the swap also gave 0 of 100 but left stale temporary names in 96 of 100 boots, which I could not reproduce or explain.

Source: /tmp/claude-1000/s/298517898425/scratchpad/safety/vm2/fat.txt and fat2.txt

For the design: Choose the save method by filesystem type. Use the two-copy method on FAT, exFAT, network folders, FUSE and anything unrecognised. Always keep a full copy on the computer's own disk as well.

Reviewer: FAT failure reproduced: 100 of 100, and 44 of 44 with default kernel timers and 300 ms between saves. Cause: vfat_rename moves the name but only marks the file's own entry dirty (vfat_sync_ipos in fs/fat/namei_vfat.c), so a folder flush does not write it. Flushing the script itself after the swap does. That extra flush gave 0 bad in 100 cuts on a fast drive and 0 in 60 with default timers, but 1 unreadable script in 120 at 1.5 MB/s. I saw no stale names on the fast drive but 91 of 120 on the slow one. The two-copy save is therefore still the safer choice on FAT. The spare had never been exercised, so I aimed cuts at the in-place write: it was used in 142 of 218 FAT cuts at 600 KB/s and 48 of 100 on exFAT, with 0 bad. Two limits: the prototype file carries a length and checksum header that a plain Fountain file does not have, and exFAT passed the ordinary careful save in both tests, so the evidence does not show that it needs the two-copy method.

### S5 (confirmed): A save that swaps files ignores the read-only mark on the script.

With script.fountain set to mode 0444 in a writable folder, the prototype save succeeded and replaced the contents. A read-only folder (0555) and a read-only mount were both refused and the file stayed intact.

Source: /tmp/claude-1000/s/298517898425/scratchpad/safety/target/release/bench ro

For the design: Check the target's own permission before saving, show a message, and keep the edits in the recovery log. The read-only rule in the backbone document would fail without this.

### S6 (confirmed): A recovery log on a background thread does not slow typing, even when the disk hangs.

PySide6 6.12.1 QPlainTextEdit, 164,790 characters, offscreen, 1,000 keys. Press to painted, median / p99 / max ms: no log 0.83 / 1.57 / 3.01; log 0.76 / 1.52 / 2.11; flush stuck 5 s 0.98 / 2.45 / 4.90; write stuck 5 s 0.59 / 1.84 / 2.89. Flushing on the interface thread with a 20 ms disk: median 20.6, 200 of 200 keys over 16 ms. Handing a record to the writer thread took at most 6.8 us at p99. Offscreen painting only; machine load average was 12.

Source: /tmp/claude-1000/s/298517898425/scratchpad/safety/qt/type.py; rlog/src/bin/bench.rs typing

For the design: The interface thread only hands a record to a queue. All disk work happens on Rust threads that never hold Python's lock.

### S7 (corrected): Writing and flushing need separate threads, or a stuck flush also delays crash protection.

With one thread and a 5 s flush, records waited up to 5.0 s before reaching the file. With a second thread that only flushes, the worst wait was 1.5 ms.

Source: /tmp/claude-1000/s/298517898425/scratchpad/safety/rlog/src/bin/two.rs

For the design: One thread writes each command at once, which protects against an app crash. Another flushes at most every 500 ms, which protects against a power cut.

Reviewer: The 1.5 ms figure comes from a sleep placed before the flush, which holds no kernel lock. In a virtual machine with a really stalled drive, flush stalls are harmless: worst write() 0.1 ms on ext4 and btrfs during a 4 s flush. When the drive's data writes stall (2 s each), write() to the same file blocked for 2.0 s on btrfs and 3.5 s on ext4 despite the second thread. During that time records exist only in the app's memory, so a crash loses seconds of typing. Two threads help but do not remove the gap. Typing itself is unaffected.

### S8 (corrected): The log prototype survives forced kills, cut-off files and damaged bytes.

300 SIGKILLs over 59,079 keys: 7 keys lost in total, at most 1 per kill. 16,809 cut points and 16,808 bytes each damaged three ways: 0 wrong records accepted. Across 2,800 virtual power cuts, no record reported as flushed was missing.

Source: bench kill; bench torn; vm/big.txt, vm2/fat.txt, vm2/fat2.txt (log_short column)

For the design: A plain append-only file with a length, checksum and sequence number per record is enough.

Reviewer: Kill test rerun: 300 kills, 59,199 keys, 2 lost, at most 1 per kill. Damage test rerun: 16,809 cut points, 0 wrong records. Two limits. Every kill lands 20 to 80 ms after start, before the first 500 ms flush, and no save is running, so kills during a flush or save were not covered. The claim that no flushed record was missing did not hold on FAT with my cache-losing drive: 4 cases in 762 cuts, cause not established and possibly my harness. I saw none on ext4, btrfs or exFAT. This matters little if the log stays on the computer's own disk.

### S9 (confirmed): SQLite would also work as the log but writes about 90 times more data per key.

SQLite WAL with one commit per key: 4,247 bytes and about 4 us per key on a RAM disk. Append log: 46 bytes per key. SQLite documents that WAL commits survive an application crash at any sync setting.

Source: /tmp/claude-1000/s/298517898425/scratchpad/safety/w/sq.py; https://www.sqlite.org/pragma.html

For the design: Use the small append log. It is easy to erase and to test exhaustively. SQLite is the fallback if the log format ever needs queries.

### S10 (confirmed): The processor cost of an atomic save is negligible. The real disk cost was not measured.

My folder is on tmpfs, where a flush costs nothing. There, 200 saves including the check for outside changes took: 167 KiB script median 0.28 ms, p99 0.90, max 4.2; 837 KiB median 0.88, p99 3.9, max 6.8. The kernel's own counters for the home drive show 1,191,303 flushes averaging 0.286 ms since boot, and 0.196 ms over a 45 s sample. That is the device flush only, not the full btrfs fsync.

Source: bench save; /sys/block/nvme0n1/stat fields 16-17; https://docs.kernel.org/admin-guide/iostats.html

For the design: Run 'bench inline <folder>' and 'bench save <folder>' in a folder on the real drive, on a USB stick and on a laptop before fixing the numbers. The design does not depend on them, because saving never runs on the interface thread.

### S11 (corrected): The current app keeps secrets and full scripts in several unprotected places.

<project>/.ecrit/sync.json holds the git token in base64 with file mode 0644. A push puts the token in a git command line and in .git/config. <project>/.ecrit/cloud.json has the same scheme for cloud tokens. <project>/.ecrit/autosaves holds up to 50 full copies including deleted text, and .ecrit/shares holds HTML copies. Phone sync writes whole-script .ecrit-sync files into the folder above the project, and I found no code that removes them. ~/.ecrit/companion/devices.json lists device names and IP addresses.

Source: ecrit/sync/remote_sync.py:104-138,186-216,449-471; ecrit/sync/cloud_export.py:46-54,256-265; ecrit/screenplay/autosave.py; ecrit/export/share_review.py:404-420; ecrit/companion/sync_bundle.py:46-78; host/inputs2.py

For the design: The first pass has no secret at all and no token field. Opening an old project removes stored tokens and tells the user to revoke them, because Snapshot may already have committed them.

Reviewer: Confirmed by code or rerun: base64 token at mode 0644, push URL containing the token, cloud.json with the same scheme, 50 autosave copies, .ecrit/shares, .ecrit-sync files written above the project with no removal code in the companion package, and 'git add -A' in snapshots.py:41,51. Correction: devices.json has an ip_address field, but the only call that pairs a device (companion.py:156) passes just a name and ID, so the interface never stores an IP address. Missed: cloud_export.py also accepts a plain 'auth_token' field.

### S12 (confirmed): For later online features, oo7 is the best fit for secrets on Linux, and the keyring crate covers macOS and Windows.

oo7 0.7.3 (2026-11-21, MIT) picks its storage by whether the app is sandboxed: an encrypted file keyed through the Secret portal inside Flatpak, the Secret Service outside. This machine's Secret Service is provided by oo7-daemon. keyring 4.2.0 (2026-08-29) has Apple, Windows and Secret Service stores, and I saw no portal store in its manifest. OSV lists no advisories for either.

Source: https://github.com/linux-credentials/oo7; https://docs.rs/crate/keyring/4.2.0; https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Secret.html; busctl --user list

For the design: One small secrets interface with a store per system. If no keyring exists, ask each session and hold the token in memory. Never fall back to a file.

### S13 (confirmed): The current app is quiet by default, but its sharing features are not safe to switch on.

Ordinary session (create, type, visit all five stages, close): 0 packets, 0 listening sockets. Hosting a collaboration session opens a TCP port on all interfaces and broadcasts user name, project title and session ID every 3 s. That ID is the only key needed to join. A test stranger used it to receive the full script and to replace the host's text. One malformed greeting killed the listener thread. Phone transfer serves the script over plain HTTP on all interfaces, protected by a token.

Source: /tmp/claude-1000/s/298517898425/scratchpad/safety/host/netns.sh, session.py, collab.py; ecrit/collab/lan.py:83-107; ecrit/collab/p2p.py:79-102,205-231; ecrit/companion/device_sync.py:47-73,151-167

For the design: Leave the collab, companion and sync packages out of the shipped first pass. Collaboration returns as a new design with encryption and approval of each person who joins.

### S14 (confirmed): Silence on the network can be proven without root, but an isolated network alone gives a false pass.

In a private network whose only exit is a dummy card, a connection attempt counted 1 packet and a Qt request 2. A name lookup counted 0 yet succeeded, because the host's resolver was reached through a Unix socket under /run. After hiding /run and pointing the resolver at the dummy card, the lookup counted 2 and 12 idle seconds counted 0.

Source: /tmp/claude-1000/s/298517898425/scratchpad/safety/host/netns.sh

For the design: The network gate hides /run and always runs the three controls (idle, connect, lookup) beside the app. Flatpak gives apps no network by default, so leave --share=network out of the first-pass manifest (https://docs.flatpak.org/en/latest/sandbox-permissions.html).

### S15 (confirmed): The current Rust dependencies have known vulnerabilities, and neither workflow file builds the Rust core.

cargo-deny on src-tauri/Cargo.lock: pyo3 0.24.2 (RUSTSEC-2026-0176, -0177), serde_json 1.0.151 (RUSTSEC-2026-0649, -0650, -0659), chrono unmaintained (RUSTSEC-2026-0543, which suggests jiff or time), 4 yanked crates. All third-party crate licences passed; the project's own crate declares none. No cargo or maturin step appears in ci.yml or release.yml. Release also downloads appimagetool's 'continuous' build without a checksum and pins actions by tag only.

Source: /tmp/claude-1000/s/298517898425/scratchpad/safety/deps; https://rustsec.org; .github/workflows/ci.yml, release.yml

For the design: Start the new core on current pyo3 and serde_json, replace chrono with jiff, build the core in CI, and run the gate on the packaged files people will actually receive.

### S16 (confirmed): pip-audit reporting 'no known vulnerabilities' says nothing about Qt.

pip-audit found nothing for PySide6 6.12.1. OSV returns 0 records for PySide6 at any version, including 6.5.0, although CVE-2023-34410 affects Qt 6.3.x through 6.5.x before 6.5.2. Qt's own list carries many 2026 entries. The full PySide6 install also ships 279 MB of WebEngine (Chromium); the code only imports QtCore, QtGui, QtWidgets, QtSvg and QtPrintSupport, all in PySide6-Essentials (251 MB).

Source: https://api.osv.dev/v1/query; https://nvd.nist.gov/vuln/detail/CVE-2023-34410; https://wiki.qt.io/List_of_known_vulnerabilities_in_Qt_products; pyside6 6.12.1 RECORD files

For the design: Depend on PySide6-Essentials only. Add a recorded check of Qt's own list to every release.

### S17 (confirmed): The Final Draft importer fails silently or freezes on bad files. A current Rust XML reader handles the same inputs.

Current importer: a file cut in half returns empty text with no error; tags nested 40,000 deep took 5.0 s and 200,000 deep did not finish in about 115 s; a small entity file expanded to 5 MB. quick-xml 0.43.0 read 200,000 nested tags in 6 ms and 200,000 attributes in 9 ms, left custom entities unexpanded, and let me detect the cut file by its open tags. Versions before 0.41.0 have RUSTSEC-2026-0194 and -0195.

Source: /tmp/claude-1000/s/298517898425/scratchpad/safety/w/one.py; safety/xml/src/main.rs; https://rustsec.org/advisories/RUSTSEC-2026-0194

For the design: Write the importer in Rust on quick-xml 0.43 or later with a plain loop, limits on size and depth, and an error for unclosed tags. The existing Fountain parser was fast on hostile text (20 MB line in 0.03 s).

### S18 (confirmed): Current autosave copies depend on the wall clock and can delete the newest work.

Two copies in the same second left only the second. With 50 copies present and the clock set back a day, clean-up deleted the copy just made.

Source: /tmp/claude-1000/s/298517898425/scratchpad/safety/host/inputs2.py; ecrit/screenplay/autosave.py:39-90,130-155

For the design: Order and retire copies by an ever-increasing number. Dates are for display only.

### S19 (confirmed): Two windows on one project silently lose one window's work.

Two processes opened one project, each typed a line and saved: the first window's line was gone. I found no lock in the code. An flock-based lock refused a second process and was released at once when the holder was killed with -9.

Source: /tmp/claude-1000/s/298517898425/scratchpad/safety/host/lock.py; w/fl.py; https://doc.rust-lang.org/std/fs/struct.File.html

For the design: Hold a system lock in the computer's runtime folder, keyed to the project folder. A second open brings the first window forward. Locks do not reach other computers, so synced folders rely on the compare-before-save check.

### S20 (confirmed): The plugin systems run code with full access to the user's account, and nothing in the app depends on them.

Choosing a modules folder in Settings immediately runs every module's Python. The manifest's entry point may lead outside the module folder. Loaded modules are not remembered after a restart, and the marketplace is hidden from the interface. Python's documentation says audit hooks are not suitable for a sandbox. Obsidian says it cannot reliably restrict its plugins. Zed governs its extensions with granted capabilities.

Source: ecrit/screenplay/module_system.py:85-113; ecrit/ui/overlays/settings.py:414-422; ecrit/plugins/marketplace.py; https://docs.python.org/3/library/sys.html; https://obsidian.md/help/plugin-security; https://github.com/zed-industries/zed/blob/main/docs/src/extensions/capabilities.md

For the design: Remove both from the first pass. Later plugins run outside the app process, receive numbered snapshots and return commands, and ask for each permission.

### S21 (confirmed): Text supplied by a project is treated as markup in labels.

A QLabel given <img src=...> as its text loaded the local picture (width 300). Only one label in the code sets a text format, and that one is set to rich text.

Source: /tmp/claude-1000/s/298517898425/scratchpad/safety/host/inputs2.py; ecrit/ui/components/title_bar.py:219

For the design: All user text goes through one helper that forces plain text and escapes tooltips. A test walks every label with a hostile title.

### S22 (confirmed): Sync tools have naming habits the app should respect.

Dropbox says it cannot sync temporary files, which often start with ~$ or .~ . Syncthing renames the losing copy to <filename>.sync-conflict-<date>-<time>-<modifiedBy>.<ext>.

Source: https://help.dropbox.com/sync/files-not-syncing; https://docs.syncthing.net/users/syncing.html

For the design: Start temporary names with .~ and warn when conflict copies appear beside a script. Dropbox skipping the app's own temporary files was not tested.

## Questions for the owner

- Should Écrit keep dated safety copies of your whole script on this computer after you close it normally? Keeping them (I suggest 30 days, with an Erase button) means you can get back a scene you deleted last week, but it also means deleted scenes stay on your disk for that long. The alternative is to erase everything except the saved script each time you close.

## Problems found in the proposals (packaging, safety)

- Scope note: I received only one track (safety). I checked it for contradictions against the undo, git and packaging research already saved in openspec/research.
- Breaks the owner's undo wish. The proposal erases the recovery log on a clean close and starts a new log after every verified save. The owner asked for generous or unlimited undo, and the saved undo research keeps that same log forever ('kept instead of thrown away. There is no second system'). Gate B2 (a deleted sentence is found nowhere after closing) would fail any version of unlimited undo. Settle one log, one location and one lifetime before building either.
- The owner question reopens that choice without saying so. '30 days of safety copies or erase everything' does not mention that he already asked for permanent undo, or that the undo research asks a different question about the same data. He should get one combined question.
- Log location conflicts with the undo research. Safety puts it in the computer's state folder and never in the project. Undo puts it inside the project so history travels with it. The backbone only says that git and sharing must not send it.
- The gate count is wrong. The tables hold 32 gates (A13, B3, C7, D2, E3, F3, G1), not 28. Groups A to E alone make 28. The sentence prepared for the owner, 'All 28 checks passed', would be false.
- The Try-out level cannot be reached as written. It requires every gate in A to G green on every commit, but A2, A11, B3 and C1 run nightly or at release, and E3 and F3 run only on the package.
- Safe depends on the owner using it first. He said it will not run until he is told it is safe. Group H requires 14 days of his own trial before that can be said. The Try-out stage needs his explicit agreement in plain words.
- Damage to a plain script cannot be recognised as described. Step 5 offers the spare 'if the script is damaged', but Fountain has no length or checksum. The prototype only knew because it wrote a checksum header into the file. I cut a sample script in half and the current parser accepted it without an error. Store the expected length and hash of both script and spare on the computer's own disk.
- A half-written script can be mistaken for an outside edit. Step 2 treats any changed file as an edit from another program. After a cut during an in-place write, the missing half would arrive as a large deletion. The spare and hash check must run before the outside-edit comparison.
- The two-copy save is chosen too widely. It covers FUSE, and any folder a Flatpak user picks through the system chooser arrives as FUSE, whatever disk is underneath. Those users would lose the swap method, although the packaging research says flush and swap work there. In-place writing also lets sync tools and other programs see a cut file on every save. Limit it to FAT and to folders where the swap fails, and test the portal folder directly.
- The lock does not cover the two packages being shipped. I checked a Flatpak here: its runtime folder is private to the app, and a file written there was not visible on the host. A Flatpak and an AppImage copy can therefore open the same project together. The same folder can also have two paths, real and portal, so a lock keyed to the path can miss. A9 tests neither case.
- Recovery data is also split by package. Inside the Flatpak the state folder is ~/.var/app/<id>/.local/state, while an AppImage would use ~/.local/state. Work recovered in one is invisible in the other, and removing the Flatpak with its data deletes it.
- The power-cut gate A2 is weaker than its name. In the original harness, killing the virtual machine passes even when every drive flush is thrown away. Use a virtual drive that drops unflushed writes, and add a control where flushes are ignored and the gate must go red. A2 should also aim cuts at the in-place write and run on slow storage.
- The slow-disk gate A5 has the same blind spot. A delay in the app's own storage layer does not hold the kernel's locks. With a really stalled drive, writes to the log blocked for 2 to 3.5 s. Run A5 against a stalled block device.
- The promise 'an app crash loses at most the last key' is false while a disk is stalled, because records wait in memory. The status message appears only after 5 s, so a writer could lose about that much with no warning. State the exception.
- The one-second power-cut promise has no gate. A2 compares only with the last reported flush, and no flush has been timed on a real drive, USB stick or laptop. Add a gate for time from key to flushed, or soften the sentence for the owner.
- Reading the file back does not check the disk. Straight after a write, the system normally answers from memory. It catches a wrong write by the app but not a bad drive, so it should not be the reason 'Saved' appears. The successful flush is.
- Only the script file is protected. Outline, plan notes, comments, IDs and node positions are the writer's work too, but A1 to A4 speak of the script and the save steps never mention side files. A crash between script and side files is not tested.
- No gate covers the likeliest quiet loss: open a real Fountain file, change one word, save, and check that nothing else changed. A7 tests only open and close without edits. Fountain round trip, exact undo, accent and input-method typing, and Final Draft imports keeping '&' and curly quotes all need gates.
- D2 misses stored tokens. cloud_export.py also reads a plain 'auth_token' field, and a crash during a push can leave the token in .git/config. The gate looks only for the two base64 fields. It also rewrites files in a project the user merely opened, which needs a rule for read-only folders.
- F2 and F3 assume the app brings its own Qt. The packaging research recommends the shared KDE runtime with its own PySide build. That Qt updates separately on the user's machine, so a report tied to the package checksum does not cover the Qt actually running. Either ship the PySide6-Essentials wheel in the Flatpak or record the runtime version as part of the result.
- 'Git excluded from the first pass' conflicts with the git research, which puts a hidden version store in the first pass through the git2 library. E2's ban on network crates may also reject git2, depending on its features. The undo reviewer's option (permanent log now, git only when remotes arrive) agrees with the safety track and should be chosen openly.
- Overbuilt for 'few features first'. Five fuzz targets at 8 hours each, a 24-hour soak, five filesystems, 10,000 random titles and a no-network proof on every commit are a lot before one format works. Suggested start: A1, A2 on btrfs, ext4 and FAT, A3, A4, A5, A7, A9, A10, B1, C3, C4, C5, E1 and a round-trip gate. Add the rest before calling it Safe.
- The custom log format is not justified under the owner's rule to use existing tools first. SQLite passed the same crash need, and its extra writing is trivial at typing speed. No existing log library is named or compared. Either choose SQLite or give a better reason, such as sharing one format with the undo history.
- The replace-by-swap save has more side effects than the read-only mark. A swap gives the script a new file identity, so hard links break, and the prototype copies only permission bits. Decide what happens to ownership, extended attributes and hard links, and test it.
- Accessibility is missing. 'Not saving', 'Saved', the read-only notice and the recovery dialog are the most important messages in the app, yet nothing says they are announced to screen readers, shown in text as well as colour, or readable at 200% size. Add that to the gate.
- The warning about received projects reaches the owner only as a table row. Until the rebuild lands, the current app runs code from a prepared folder, so 'do not open project folders from anyone else' should be told to him plainly now.
