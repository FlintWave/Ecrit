# Research: git as storage

Gathered 2026-12-23, then checked by a second reviewer who tried to disprove it. Where a claim was corrected, the reviewer's note replaces it. Paths under `/tmp` were temporary.

## Answer

Making git the whole file, save and undo system is a bad idea. Keeping git hidden as the store for saved versions and drafts is a good one. Build design (b).

Speed is not the problem. Committing every keystroke took 0.6 ms. The problems are elsewhere:

- Git keeps whole-file states. It has no cursor, no single action to undo, and no idea of a scene.
- By default the git libraries I tested do not force a save onto the disk, so a power cut can lose the newest version and block later saves.
- Git's own merge gave conflict marks, or silently put a scene in the script twice.
- Git's own manual says never to sync a repository through a cloud service. Many Mac users' Documents folders do exactly that.

So the live document and its recovery log handle typing, crash recovery and unlimited undo. Every few minutes a background task saves a version into a hidden git store kept outside the project folder. The app compares and combines versions itself, by paragraph.

One simulated year came to 15 to 31 MB. Writers never see git words and never install git. Use the git2 library. jj-lib is unstable, and it needs git installed to send or get.

If you ever drop git remotes, a plain SQLite store does the same job at about the same size.

## Proposal

RECOMMENDATION: design (b), with limits. Git is the archive and never the document.

THE FOUR DESIGNS
- (a) Git is everything: reject. See G1 to G5 and G8.
- (b) Git holds versions and drafts, the live document and log do the rest: choose.
- (c) jj-lib: reject as a dependency, borrow its habits (G12).
- (d) Own store: the fallback. It measured as well as git and is simpler, but needs a converter for git remotes and is not a standard format.

WHO DOES WHAT
1. Live document (Rust): typing, cursor, one undo stack.
2. Recovery log: every change as it happens. Gives crash recovery and undo that lasts between sessions. Keep it all by default. A size limit can be a setting for people short of disk space.
3. Plain files in the project folder: script, outline, plan, IDs, pictures. What the writer sees, copies and backs up.
4. Version store: a hidden git store holding automatic versions, named versions and drafts.

WHERE THE STORE LIVES
- Mac: ~/Library/Application Support/<app>/versions/<project-id>/
- Linux: ~/.local/share/<app>/versions/<project-id>/
- The project folder holds only a small file with the project ID.
- Folder renamed or moved: same ID, so the store updates its known path.
- Folder duplicated: two live folders share an ID, so the second gets a new ID and its own copy of the history, silently.
- Project opened on another computer or from a USB stick: history starts there with a first version. The Versions window says 'Earlier versions are on the computer where they were made.'
- 'Export Project with History...' writes one file for moving everything.
- Deleting a project in the app asks whether to delete its versions too.

WHEN A VERSION IS SAVED (all automatic)
- Every 5 minutes if something changed, and on closing.
- When a file changed outside the app, including through iCloud.
- Before any restore, combine, replace or import.
- When the writer chooses Save a Version, with an optional name.

THE MENU
File
- Save a Version... (Cmd-S or Ctrl-S; name optional)
- Browse Versions...
- Drafts: Start a New Draft... / the list of drafts, with the current one ticked / Compare with Main Script... / Make This the Main Script...
Words never shown: commit, branch, merge, repository, conflict, push, pull.
Drafts start only from the main script, never from another draft.

COMPARE PAGE
- One summary line: 'Scene 12 moved, 1 paragraph added, 2 changed, 1 cut.'
- Two columns: main script and draft, lined up by scene.
- Main script unchanged since the draft began: one button, 'Make This the Main Script'. No questions.
- Both changed: two buttons, 'Combine Both' and 'Use This Draft Instead'. Combine shows the result before anything changes.
- Either choice saves a version first, and one undo reverses it.

COMBINING RULES (by paragraph ID)
- Moved on one side, edited on the other: move it and keep the edits.
- Different words changed in one paragraph: keep both changes.
- Same words changed two ways: show both and ask.
- Cut on one side, edited on the other: keep the text and ask.
- Moved to two places: keep one copy at the main script's place and ask.
- IDs that do not match the text: re-match first, as the backbone rules already require.
Git's merge is never used on project files.

INSIDE THE STORE
- Library: git2, with libgit2 built in. No system git, no install prompt.
- One line of versions per draft. Use generated reference names, with titles stored as data, because Mac disks usually ignore upper and lower case.
- Turn disk flushing on for the whole store through libgit2's own option. I found no wrapper for it in git2, so call it through libgit2-sys.
- Pack every 180 versions in the background. Never build one large pack.
- One writer at a time. A leftover lock from a dead process is cleared by the app.
- Keep a small append-only list of version IDs beside the store. If the newest version is damaged, open the newest readable one and carry on.
- If the store cannot be repaired, set it aside, start a new one and say so. Writing never stops.
- Pictures are recorded by name, size and fingerprint only.
- Author is a neutral label. The writer's name and email are added only when they send work somewhere.
- Interface: save, list, read, start draft, set main, export. Nothing outside the store knows git exists, so (d) could replace it.

SENDING, IN A LATER PASS
- Default: send only the current version, as one entry with no history.
- Sending full history is a separate, plainly worded choice: 'This includes text you deleted.'

FIX IN THE EXISTING CODE
- Creating a project runs system git, which can raise Apple's installer on a Mac without developer tools.
- Remote sync briefly writes the access token into the repository's settings while pushing. A crash at that moment would leave it there.

TESTS TO PASS
1. A Mac with no developer tools creates, saves and restores with no system prompt.
2. No git store exists anywhere in the project folder.
3. Force-quit during a save and during packing: the script is intact and every earlier version opens.
4. Empty the newest version file, empty the draft pointer, leave a lock file: each time the app opens, saves a new version and reports what was lost.
5. Two copies of one project edited apart: both keep their history and neither affects the other.
6. 9,000 versions: under 50 MB, every one readable, and no key slower than 16 ms during saving or packing on a laptop.
7. The seven merge cases plus 2,000 random trials: no lost paragraph, no duplicate and the same result whichever side goes first.
8. Sending the current version: the remote contains none of the deleted text.

ORDER
First pass: store, automatic versions, Browse Versions, restore, one-file export. Second: drafts, compare, combine. Third: remotes.

WHAT WOULD MAKE 'GIT IS EVERYTHING' WIN
All of these would have to be true:
1. Projects are never kept in iCloud, Dropbox or OneDrive.
2. Undo only ever means going back to a whole earlier project, with no cursor and no single-action undo.
3. Git's libraries flush every save to disk at typing speed on ordinary laptops.
4. Git can follow a moved scene, so its own merge gives the right script.
5. Everyone is content for deleted text to travel with the project.
6. It gives the writer something (b) does not. I found nothing that does.
Points 1, 2 and 4 are false today. Point 3 is untested and the default behaviour goes against it.

## Findings

### G1 (confirmed): Git's own manual warns against keeping a repository in a cloud-synced folder.

Quote: 'It is important not to use a cloud syncing service to sync any portion of a Git repository, since this can cause corruption, such as missing objects, changed or added files, broken refs'. It adds that this can lead to objects being pruned by git gc, 'causing data loss'.

Source: https://git-scm.com/docs/gitfaq (read 2026-12-23)

For the design: The version store must not live inside the project folder. This alone rules out the usual .git-in-the-folder layout for Mac users.

### G2 (confirmed): Mac users can easily have Documents and Desktop inside iCloud Drive, and iCloud has broken git folders in practice.

Apple describes a Desktop & Documents Folders switch that stores both in iCloud Drive (page dated 14 September 2026). A developer using a notes app with git in iCloud reports 'fatal: bad object refs/heads/main 2', but also says the setup worked 'more or less without hassle' for six or seven months. An Obsidian Git user reported iCloud 'always messes up the objects in .git'. A March 2026 paper lists the ways it fails (lock files synced, 'main 2' copies, torn packs); it is a single-author argument paper whose observed failures are its author's own incidents. OneDrive users report the same kind of breakage. How many Mac users have the switch on is unconfirmed.

Source: https://support.apple.com/en-us/109344 ; https://dev.to/architchandra/a-side-effect-of-storing-a-git-repository-in-icloud-drive-7ed ; https://github.com/Vinzent03/obsidian-git/issues/414 (2023-01-05) ; https://arxiv.org/html/2602.19433v3 ; https://techcommunity.microsoft.com/discussions/onedriveforbusiness/onedrive-is-corrupting-my-git-repositories/3898283

For the design: Keep only plain files in the project folder: script, outline, plan, IDs, pictures. Those survive a sync clash as two readable files.

### G3 (confirmed): When two computers write to one synced git folder, one computer's versions vanish without a message, and clean-up then fails.

My simulation, not real iCloud: from 10 shared versions, Mac A added 3 and Mac B added 5. I merged the folders the way a sync service would, leaving a 'main 2' file. libgit2 then reported 13 readable versions and no error, so B's 5 were invisible. System git gc stopped with 'fatal: bad object refs/heads/main 2'.

Source: Scratch test 'breakage', git 2.56.1 and git2 0.22.0

For the design: A damaged store can look healthy. Keep the store local to each computer and let each one record what arrives through the synced plain files.

### G4 (corrected): By default the git libraries do not force saved versions onto the disk, and a bad last write blocks further saves.

Counting flush calls over 100 saves: gix 0, git2 0, jj-lib 512, SQLite 109. gix 0.91 has no flush code that I could find. git2 with core.fsyncObjectFiles on made 1,064. When I emptied the newest version's file, history opened from the branch was unreadable and the next save failed with 'current tip is not the first parent'. An empty branch file and a leftover lock file each blocked saving too. Git's config page says its default 'risks losing recent work in the event of an unclean system shutdown'.

Source: Scratch flush counter with a control, and 'breakage' test; https://git-scm.com/docs/git-config

For the design: Git cannot be the crash-recovery layer. The recovery log does that. The store needs flushing turned on, a health check at opening, and a repair path.

Reviewer: Flush counts reproduced exactly (gix 0, git2 0, jj 512, SQLite 109, git2 with the setting on 1,064), and so did the save failures. But 'git cannot be the crash-recovery layer' does not follow from a default: one setting gives about 10 flushes per save. The proposed fix is also incomplete on Macs. libgit2 calls plain fsync (src/util/unix/posix.h) and has no F_FULLFSYNC code that I could find. Apple's fsync manual says plain fsync may leave data in the drive's cache and offers F_FULLFSYNC for stronger guarantees (https://keith.github.io/xcode-man-pages/fsync.2.html).

### G5 (confirmed): A commit per keystroke is fast but wasteful, and it is still not a good undo.

20,000 keystroke commits: median 0.64 ms, 1.76 GB in 60,019 files before packing, 10 MB after a 7.4 s git gc. The same keys as a plain-text command log came to 2.2 MB, or 0.11 MB compressed (synthetic single letters, so real text will compress less). No disk flush is included in the 0.64 ms.

Source: Scratch test 'keys', in-memory disk, desktop CPU

For the design: Unlimited undo comes from keeping the command log, which also knows the cursor and which action was taken. No encryption or git trick is needed.

### G6 (confirmed): Saving a version every five minutes for a year is cheap, provided the app packs old versions in small batches by date.

9,000 saves of a 146 KB public feature script plus IDs, outline and plan. Heavy rewriting: gix 1,610 MB loose and 218 MB after git gc; git2 1,133 MB loose and 210 MB as one big pack. Packing every 180 saves instead gave 31 MB, with all 9,000 versions read back. Lighter, growing script: 15 MB in small packs. Median save: gix 1.2 ms, git2 2.4 ms, jj-lib 1.4 ms, SQLite 0.9 ms. Each small pack took 0.14 to 0.6 s.

Source: Scratch test 'year'; gix 0.91.0, git2 0.22.0, jj-lib 0.48.0, rusqlite 0.44.0

For the design: Pack in the background about every 180 versions and never rebuild one big pack. Libraries do not do this alone. History can be kept in full, so no thinning is needed.

### G7 (confirmed): A plain SQLite store matches git on size and is simpler, so git's real benefits are remotes and a standard format.

The same 9,000 versions as compressed differences in one SQLite file: 24 MB heavy, 15.5 MB light. The worst-placed old version opened in 1.1 ms, checked by hash.

Source: Scratch test 'year sqlite'

For the design: Hide the store behind a small interface. If git remotes are dropped from the plan, option (d) becomes the better choice.

### G8 (corrected): Git's merge fails the owner's main case, and paragraph-aware merging over git's stored versions passes it.

One side moved a 20-paragraph scene, the other edited inside it: git reported conflicts in both the script and the ID file; ours gave exactly the expected script. Both sides moved the same scene: git reported no conflict and left the scene in twice (1,880 paragraphs instead of 1,860). Two words changed in one paragraph: git conflicted, ours combined them. In 2,000 random trials git conflicted in 1,011 and was right in 989. Ours was right in 2,000 one way round and 1,999 the other; I did not investigate the one miss. My first version failed the mirrored case until I fixed it. Our merge took 2.9 ms including reading from git.

Source: Scratch test 'merge', using similar 3.3.0 for word-level merging

For the design: Never call git's merge on a script. Use paragraph IDs, and ask the writer only about real clashes.

Reviewer: The seven cases and the random trial reproduce. The headline is lopsided. (1) Git's 1,011 conflicts in 2,000 come from the test design, which puts half the edits inside the moved scene. Git was never silently wrong in that trial. (2) The prototype has the same fault it blames on git: when both sides split a paragraph at the same place, it kept the second half twice and asked nothing. Git merged that script text correctly. (3) In my harder trial (1 to 8 ordinary edits per side within 40 paragraphs, 2,000 runs), 339 results depended on which side went first, and 67 lost typed words in runs that did raise at least one question. No words vanished in a run with no question. (4) Git accepts custom merge rules, so this argues against its default text merge, not against git.

### G9 (confirmed): Pushing history hands over deleted text, the author's name and email, and the time of every version.

I saved a line, deleted it and pushed. The other copy's log showed the deleted line and three author and date records. Sending a single new version with no history left zero copies of the deleted line in the remote. With no name configured, git refused to save.

Source: Scratch test 'priv', git 2.56.1

For the design: 'Send' should share only the current version by default. The app supplies a neutral author and never reads the computer's git settings.

### G10 (confirmed): Calling the system's git on a Mac can bring up an installer window.

Apple: running a command from the tools package 'such as git' from the command line prompts you to download it. SaltStack had to add a check for this git stub on macOS. This project already does it: creating a project runs 'git init' as a system command, and snapshots and remote sync also call system git.

Source: https://developer.apple.com/documentation/xcode/installing-the-command-line-tools.md ; https://github.com/saltstack/salt/issues/58575 ; ecrit/stores/app_state.py line 192 ; ecrit/ui/overlays/snapshots.py ; ecrit/sync/remote_sync.py

For the design: Use a built-in library and remove every system git call. This is a present defect for the target audience, not a future one.

### G11 (confirmed): git2 is the only one of the three libraries that can both send to a remote and pack well without git installed.

gix lists push and delta compression as not done, and commit merging as unfinished. jj-lib starts the git program for fetch and push and wants git 2.42 or newer. git2 0.22.0 came out on 2026-12-20 on libgit2 2.0.0, which is three days old; the older 1.9 line had an update on 2026-12-16. My tests used 2.0.0.

Source: https://github.com/GitoxideLabs/gitoxide (README and crate-status.md) ; jj-lib 0.48.0 src/git_subprocess.rs ; https://crates.io/api/v1/crates/git2 ; https://crates.io/api/v1/crates/libgit2-sys

For the design: Use git2. Start on the 1.9 line and move to 2.x after some fix releases.

### G12 (confirmed): jj-lib has the right ideas but is the wrong dependency.

Its FAQ says 'jj-lib is not a stable API'. It had 13 releases in 2026. It adds about 280 crates against 5 for git2. Its docs say its lock-free design tolerates synced folders better, but that with the git backend 'repository corruption is possible'. A year in jj used 92,737 files before clean-up.

Source: https://docs.jj-vcs.dev/latest/FAQ/ ; https://docs.jj-vcs.dev/latest/technical/concurrency/ ; https://crates.io/api/v1/crates/jj-lib ; scratch test 'year jj'

For the design: Borrow its habits: automatic saving, and every restore or combine is itself undoable. Do not depend on it.

### G13 (confirmed): The nearest competitor already ships built-in git for screenwriters.

OpenDraft (MIT, Mac, Windows and Linux) lists 'Git (per-project, built-in)' and uses dulwich, a Python git library. Writers use File > Check In with a message, then compare and restore. Its pages do not mention branches. I read its pages and requirements file and did not run it. I found no independent user reports.

Source: https://github.com/Proteus-Technologies-Private-Limited/OpenDraft ; https://proteus-technologies-private-limited.github.io/OpenDraft/faq.html

For the design: Hidden git for scripts is not new. The openings are automatic versions, drafts that combine by scene, and no 'check in' wording.

### G14 (corrected): Hidden git for non-programmers has a mixed record, and the reasons for closures are rarely about git itself.

Abstract, git-style branching for designers, closed on 31 January 2026 and deleted customer data after 30 April; no reason was given. SparkleShare's author stopped in 2024 over time and ageing tools, then got funding in August 2026 to rebuild it. Penflip is listed as offline since at least August 2020, cause unknown (search extract only). Flashbake for writers dates from 2009 and its GitHub copy is archived. Obsidian Git is active, but shows staging, commits and conflict buttons and calls its mobile version 'highly unstable'. Authorial sells server-side git to novelists. GitBook now presents git as an optional sync beside its own editor (search extract).

Source: https://forum.sketch.com/t/abstract-will-officially-sunset/5901 (archived copy) ; https://github.com/hbons/SparkleShare/issues/2006 ; https://planetpeanut.studio/post/2026/08/10/sparkleshare-nlnet-funding ; https://alternativeto.net/software/penflip/about/ ; https://github.com/cmdln/flashbake ; https://github.com/Vinzent03/obsidian-git ; https://authorial-www-site.pages.dev/safety

For the design: Keep everything on the writer's machine in a standard format, so no closure can take the history away.

Reviewer: Abstract's dates are confirmed, but from a customer email quoted on an archived forum page. The live link now redirects to Discord. The SparkleShare and NLnet facts are confirmed. Flashbake is archived, but its repository was pushed to on 26 November 2026. The Penflip page returned 403 and I did not check the GitBook claim, so both are unverified. The headline that closures are 'rarely about git' is unsupported: Abstract gave no reason and Penflip's cause is unknown, which leaves one known case.

### G15 (corrected): Beginners struggle with branches and merge conflicts even inside a creative tool.

Endless Access, teaching game design: 'The biggest pain point, all across the board, was Git... it was even harder to solve merge conflicts.' They replaced it with Backstitch, which is built on Automerge rather than git.

Source: https://access.endlessstudios.com/blog/nobody-is-here-to-do-version-control-how-real-time-collaboration-in-godot-is-changing-the-game-design-classroom ; https://www.inkandswitch.com/project/backstitch/

For the design: Use writers' words, allow drafts only from the main script, and never show conflict marks.

Reviewer: The quote is real (Endless, 14 July 2026), but it names git and merge conflicts, not branches. The cited Ink & Switch page never mentions Automerge. The Endless article says only that Ink & Switch makes Automerge. Learners there were also handling game scene files, which break in ways plain script text does not.

### G16 (confirmed): Mac users already know versions that live outside the document.

Apple's guide: many apps save versions automatically, about hourly or more often, through File > Revert To > Browse All Versions, with Restore and Restore a Copy. Obsidian keeps recovery snapshots outside the vault 'to account for vault-related data loss', every 5 minutes, and they stay on one device.

Source: https://support.apple.com/guide/mac-help/mh40710/mac ; https://github.com/obsidianmd/obsidian-help (File recovery page)

For the design: Follow Apple's menu wording and placement. History staying on one computer has precedent, but the app must say so.

### G17 (confirmed): Large pictures do not belong in the version store.

An 8 MB picture took 81 ms with git2 and 54 ms with gix. Twenty took 160 MB, a full second copy beside the originals. Every replaced picture would stay for ever.

Source: Scratch test 'breakage', random data standing in for compressed photos

For the design: Versions record each picture's name, size and fingerprint, not its contents.

### G18 (corrected): Renaming a project folder is harmless to git, but USB sticks add problems.

A renamed repository with spaces and an accent still read normally. Mac '._' files breaking git's pack index on non-Mac disks is reported on Stack Overflow; I saw that only in a search extract and did not test it. I found no direct source on Time Machine and git, so that is unconfirmed.

Source: Scratch test; Stack Overflow question 10707690 (search extract)

For the design: Another reason to keep the store on the computer's own disk. Offer a single-file export for moving history.

Reviewer: Renaming to a name with spaces and an accent works. The Stack Overflow question is milder than stated: it reports error messages about '._pack' files but adds that 'everything seems to work' and that the repository does not seem corrupted. It is evidence of noise, not breakage.

### G19 (confirmed): All three libraries can be used in a GPL-3.0 program.

gix is MIT or Apache-2.0. jj-lib is Apache-2.0, which the Apache Foundation says can be included in GPLv3 projects. libgit2 is GPL version 2 with an exception giving 'unlimited permission to link the compiled version of this library into combinations with other programs'. This is my reading, not legal advice.

Source: https://crates.io ; https://www.apache.org/licenses/GPL-compatibility.html ; https://raw.githubusercontent.com/libgit2/libgit2/main/COPYING

For the design: Licences do not decide this. Ship libgit2's licence text with the app.

### G20 (confirmed): These timings are not laptop or real-disk timings.

Everything ran on an in-memory disk on a 32-thread desktop, with invented edits to one public script. Flushing, slow disks, macOS, real iCloud, Time Machine and USB sticks were not tested. Test programs remain in /tmp/claude-1000/s/298517898425/scratchpad/git-track/bench until the scratch folder is cleared.

Source: This session

For the design: All version work must run off the interface thread, and a test on a real Mac laptop should come before this is called finished.

## Questions for the owner

- Should a project's history stay on the computer where it was made, with a one-file export for moving it? I recommend yes, because keeping it in the project folder exposes it to iCloud damage. The cost is that a writer with two Macs has a separate history on each, although the script itself still syncs.
- Are git remotes such as GitHub, GitLab and Codeberg still a firm part of the plan for non-technical writers? If yes, git earns its place as the hidden store. If not, a plain SQLite store is simpler and about the same size.
- When a picture on a moodboard is deleted or replaced, must older versions be able to bring it back? I assumed no. Saying yes means keeping a full extra copy of every removed picture.

## Reviewer's case against (git, undo)

THE CASE THAT GIT SHOULD BE EVERYTHING

The git track defeats a weak version of the idea: a repository inside the synced folder, one commit per letter, default settings and git's own text merge. A serious version avoids all four.

1. Location. Git can keep its store outside the project folder. I tested this, and only the script was left in the folder. The iCloud findings (G1 to G3) then apply equally to the track's own design (b), so they do not favour it. Its first condition for git winning, that projects are never kept in iCloud, is therefore wrong.
2. Undo. Save one commit per undo step, with the cursor position and action name in the commit message. The real typing trace gives about 1,000 steps a day. A commit took about 0.6 ms on a memory disk, and 20,000 commits packed to 10 MB.
3. Durability. One setting makes git2 flush each save.
4. Merging. Git accepts custom merge rules. I tested one, and the app's paragraph merge could run there. So 'git cannot follow a moved scene' is not a fatal condition.
5. Longevity. One documented format that ordinary tools can read outlives a home-made log format. It also fits the owner's rule to use existing tools before writing code, while the undo track proposes a new file format, compression scheme and snapshot system.
6. Precedent. OpenDraft already ships built-in git for screenwriters.

WHY I STILL WOULD NOT CHOOSE IT

Any editor needs a live document in memory. Work inside the current undo step still needs a crash log. Loose commits run to roughly 90 MB a day before packing at that rate. Erasing one passage means rewriting history. After all that, the writer sees nothing extra. The owner's idea was reasonable, though, and 'bad idea' should be softened to 'more machinery for the same result'.

THE STRONGER CASE, AGAINST THE GIT TRACK'S DESIGN (b)

Git may not be needed at all in the first releases. The undo log already keeps every state for the life of the project and can reopen any of them in under a millisecond. A named version is a bookmark in that log. The git store would keep a second, coarser copy of the same past, with its own flushing, packing, locks, repair and erasing. The two tracks together propose two histories, and the undo track itself says 'There is no second system.'

Drafts could be ordinary Fountain files in a Drafts folder inside the project. They would sync, open in any editor and survive the app. They also match what writers already do: the project's own notes say 9 of 13 playwrights in one study kept 'draft n+1' files. Git would then appear only when the writer connects a remote, as a way of sending.

THE CASE AGAINST THE UNDO VERDICT

Keeping every deletion for ever inside a folder people zip, email and share is a privacy risk that the app's own Share command cannot control. Writers in the earlier research wanted private drafting. Several parts also go beyond 'as minimal as possible': set-aside entries, range erasing, a slider, deleted-text search and line history. A capped history with a few named versions would be easier to explain. I still think unlimited undo is right, because the size evidence is strong and the owner asked for it. The default for what sits in the shared folder deserves a harder look.

WHAT I WOULD TELL THE OWNER

Use one permanent change log for undo, crash recovery and versions. Keep drafts as visible script files. Bring in hidden git only for remotes.

## Problems found in the proposals

- The two proposals contradict each other on where history lives. Git: outside the project folder, on one computer. Undo: inside the project folder, travelling with it. Both cannot be the default, and each asks the owner a separate question about it. Merge them into one decision.
- Two stores hold the same past. The undo log keeps every state for ever and calls named versions bookmarks in the log. The git store saves whole versions every five minutes. Choose one system of record for versions.
- Drafts can be stranded on one Mac. In the git design they live only in the hidden local store, so a draft started on a laptop never appears on the desktop Mac, and copying or backing up the project folder silently leaves it behind. This breaks the project's local-first test that copying the folder brings the complete script and history, and the rule that the script on disk is plain Fountain in the project folder.
- Neither proposal says what script.fountain contains while the writer is working in a draft. If it holds the draft, a second Mac or another program sees the draft as the main script. If it holds the main script, the work in progress is not on disk as a readable file.
- Undo across drafts is undefined. The undo design has one list and one straight line in time per project. It does not say whether switching drafts is an undo step, whether each draft has its own history, or what Command-Z does just after a switch.
- Erase History would not erase. It rewrites only the log files in the project folder, while the git store elsewhere still holds the deleted text. The undo track's own test checks only files in the project, so it would pass. Removing one passage from git also means rewriting every later version.
- Menus and words clash: 'Save a Version...' and 'Browse Versions...' in one proposal, 'Name This Version...' and 'Show History' in the other. Writers need one pair of names.
- Command-S opens a naming step in the git proposal ('Save a Version...', name optional), while the undo proposal promises no save prompts. Many Mac writers press Command-S out of habit. It should save silently, with naming as a separate menu item.
- Automatic versions every five minutes, never thinned, would put thousands of entries in Browse Versions. The undo track's finding U16 says never to list autosaves.
- The combining prototype silently doubles text. When both sides split a paragraph at the same place, it keeps the second half twice and asks nothing. It also fails the proposal's own test 7: in 339 of 2,000 harder trials the result depended on which side went first. Add a rule for double splits and joins, state that the main script's order wins ties, and widen the tests before relying on it.
- Combining may be more than the owner asked for. He wants to compare and bring back the version the writer has chosen. 'Use This Draft' with the old version kept does that with no questions. 'Combine Both' could wait until people ask for it.
- Writers often realise late that they have started a different version. Neither proposal lets them turn the current session's changes into a draft afterwards. The project's own research (C11, Patchwork) found this useful.
- The tree of drafts has been dropped without comment. The existing version-history proposal draws drafts as nodes on the same canvas as the story outline. The git proposal offers a submenu list, and the undo proposal mentions a 'draft map' without describing it. Say whether the picture is deferred or abandoned.
- Hidden stores can be deleted by accident. Removing the app's data, resetting it, or using a cleaner tool on a Mac could take every version and draft with it. The proposal covers deleting a project but not deleting the app.
- The Linux path is wrong for the chosen package. The packaging research picks Flatpak first, and a Flatpak has its own data folder. Ask the system for the data location instead of fixing ~/.local/share. The AppImage and the Flatpak could otherwise each have a separate history on one machine.
- Opening a lone script file is not covered. Double-clicking a Fountain file in the Flatpak grants only that file, so a history folder or project ID file beside it is invisible. A script opened from Downloads has no project folder on any system. Decide where its undo history goes.
- Copy, move and same project are hard to tell apart by an ID file alone. If the original is on an unplugged drive, a duplicate looks like a moved project and the two would share one history. If an ID is then changed inside a synced folder, the other Mac may lose its link to its versions.
- iCloud can remove older files from the Mac to save space. Apple says it keeps only recently opened files on the Mac when space is needed. A project opened offline could then have missing history files or a missing script. Neither proposal covers this, and it touches the rule that being offline never stops writing.
- The flush fix is incomplete on Macs. libgit2 uses plain fsync, which Apple's manual says may not survive a power cut. The recovery log must use the stronger Mac flush, and its cost needs measuring on a real Mac.
- The session pause may not work. The first Command-Z does nothing and the next one continues, so someone holding the key or tapping quickly goes straight through. Apple warns that people repeat undo when they think nothing happened. Require a fresh key press after a short gap, or show the boundary without swallowing a press.
- Raw folder sharing leaks deleted text. With history inside the project folder, zipping it or sharing it through iCloud or Dropbox hands over every deleted line. The app's own Share command leaves history out but cannot control Finder. If history stays in the folder, writers need a plain warning and an obvious 'copy without history'.
- The picture rules conflict. Git track: versions record only a name and fingerprint, so a deleted picture cannot return. Undo track: pictures stay while any point in history uses them. Undoing a picture deletion must work, so the undo rule should win.
- The token warning is understated. The git track says the access token is written briefly while pushing. The code also stores it permanently, only base64-encoded, in .ecrit/sync.json inside the project folder. The snapshot code runs 'git add -A' there, and I found no exclusion rule, so from reading the code the token could be committed and pushed. I did not run it. It breaks the backbone rule on credentials and should be fixed first.
- The first undo pass is too large for a 'simplest possible' product. A smaller one would be: the permanent log, undo across the project and after reopening, a list of days with preview and Bring Back, named versions, and Erase All History. Set-aside entries, range erasing, the slider and line history can follow.
- Accessibility is missing from the compare page. Two script columns side by side will not fit at 200% text size, and changes must be marked by words or symbols as well as colour. It needs a single-column reading order, keyboard movement between changes and screen-reader labels. The history slider needs the same care.
- The home-made formats need justifying under the owner's rule to use existing tools first. SQLite inside the project folder is ruled out by the Flatpak lock problem, which is a fair reason, but the undo proposal should say so and name the alternatives it rejected.
- The main speed promises are unproven for this audience. No test ran on a Mac, a laptop or a real disk, and none covered outline, plan, notes or the node graph. The 16 ms tests should be a gate before either design is called settled.
