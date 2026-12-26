# Research: replacing a file on Linux, macOS and Windows

Gathered 2026-12-25 and 26 for `safe-saving`, from manuals, the sources of the systems and an experiment with power cuts. It goes on from S2 to S8 of
`2026-12-23-safe-to-use-gate.md`.

## Conclusions

1. **A swap of two names** exists on all three systems, and what was there can be looked at afterwards. Linux: `renameat2` with `RENAME_EXCHANGE`. macOS:
   `renameatx_np` with `RENAME_SWAP`. Windows: `ReplaceFileW` with a name for the old file.
2. **Trying is not enough to find out where it is safe.** Linux swaps on FAT, and a power cut then costs the script. On macOS there is a report of a driver that says it
   has swapped, and the other file is gone. So the kind of disk is asked, and the script is read by its name after the swap.
3. **The new file is flushed twice,** before and after the swap, and the folder after that. On FAT the second flush is what makes a new name last.
4. **On FAT a power cut can stop the whole disk.** What was being written is then broken in the tables of FAT, and Linux allows no more writing until the disk is
   repaired. The script could be read as a whole in every such case.
5. **A single file that a Flatpak user has picked** must not be swapped, only renamed over.
6. **Windows promises little.** `ReplaceFileW` can stop half way, and Microsoft says nothing about power cuts.

## Linux

- `RENAME_EXCHANGE` is atomic. A file system that has none answers `EINVAL`
  ([renameat2](https://man7.org/linux/man-pages/man2/renameat2.2.html)).
- Which have it, from the source of the kernel (as it was on 2026-12-25): ext4, btrfs, xfs, tmpfs and vfat
  ([namei_vfat.c](https://github.com/torvalds/linux/blob/master/fs/fat/namei_vfat.c)) do. exFAT, NTFS (`ntfs3`) and SMB only know `RENAME_NOREPLACE`, and NFS knows
  neither. FUSE hands the request on.
- A swap on FAT cannot be told from a good one by its answer. The kind of the file system tells (`fstatfs`, `0x4d44`, and `0x2011bab0` for exFAT). Behind FUSE
  that number is the one of FUSE, but the length of a name is handed on: FAT and exFAT say 255 letters of 6 bytes, 1530. All others say 255 or less. On such a disk
  a new file with the mode `0600` also comes out with another one.
- A new file has to get back the owner, the group, the mode, the extended attributes and the access list (which is one of them). Where that does not
  work, [vim](https://vimhelp.org/options.txt.html#%27backupcopy%27) (`backupcopy=auto`) and
  [GLib](https://gitlab.gnome.org/GNOME/glib/-/blob/main/gio/glocalfileoutputstream.c) write in place. So does Écrit, after a spare.
- **Flatpak.** The portal ([document-portal-fuse.c](https://github.com/flatpak/xdg-desktop-portal/blob/main/document-portal/document-portal-fuse.c)) hands on swaps, attributes and
  flushes in a folder that was picked. Where only one file was picked, every other file beside it gets the name `.xdp-NAME-XXXXXX` on the disk, and the portal
  forgets which one was swapped out. One more stays there with every save. A plain rename over the script works. The attribute
  `user.document-portal.host-path` tells the two apart. This was read in the source, not tried.

## macOS

- `RENAME_SWAP` is atomic, and needs a file system that says it can do that. APFS can. Apple's manual names `ENOTSUP` for the others (`man 2 rename`).
- The writer of a driver that runs outside the kernel (FSKit) [reported](https://developer.apple.com/forums/thread/842736) that a swap there is answered with
  success, and the target is gone. Which of the usual disks this is true for is not known, so nothing but APFS is trusted.
- `fclonefileat` makes a copy with all attributes. With `CLONE_ACL` the access list comes along (`man 2 clonefile`). What the list has from the folder is taken from there
  anew, so nothing doubles ([kern_authorization.c](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/kern_authorization.c)). Only APFS can do it, which makes
  it the test for a safe swap as well.
- `fsync` does not empty the memory of the drive, `F_FULLFSYNC` does (`man 2 fsync`, `man 2 fcntl`). `File::sync_all` in Rust uses the second. Folders on other computers may
  not know it. Go then [falls back](https://github.com/golang/go/issues/64215) to `fsync`, and so do we.

## Windows

- [`ReplaceFileW`](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-replacefilew) gives the new file the access list, the creation time, the
  streams and the attributes of the old one, which gets a name of its own. It may fail with 1175 and 1176, and nothing has changed. With 1177 the old file has its
  new name already, and the script's name is free.
- Virus scanners and search programs open a new file at once, and a rename is refused for that time. Git for Windows tries again after 0, 1, 10, 20 and 40 ms
  ([mingw.c](https://github.com/git-for-windows/git/blob/main/compat/mingw.c)), SQLite ten times over about 1.4 seconds
  ([os_win.c](https://github.com/sqlite/sqlite/blob/master/src/os_win.c)). A save is worth 3 seconds, because it runs in the background.
- There are no names inside an open folder. But a folder cannot be [renamed](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-fsa/87f86c9b-6c2a-4803-84b7-131a74a434fa)
  while [anything below it](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-fsa/133840e4-778e-44ca-9b41-da2323615075) is open, and not removed while somebody has it open and does
  not allow that.
- `FlushFileBuffers` takes a folder that was opened for writing, as [Lucene.NET](https://apache.googlesource.com/lucenenet/+/master/src/Lucene.Net/Support/IO/WindowsFsyncSupport.cs) does it.
  Microsoft's [text](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-flushfilebuffers) does not say what that does to the names. We ask for it and rely on nothing.

## Cloud programs

They leave out some names, so that a file which exists for a moment is not sent: [Nextcloud](https://github.com/nextcloud/desktop/blob/master/sync-exclude.lst) `*.~*`, `~$*` and
others, [OneDrive](https://support.microsoft.com/en-us/office/64883a5d-228e-48f5-b3d2-eb39e07630fa) those that end in `.tmp`. Dropbox leaves out those that start with `.~` or `~$`, by what
[users](https://forum.rclone.org/t/upload-failed-path-disallowed-name-on-microsoft-office-files/12431) quote from its help, which does not list them any more. Syncthing leaves out nothing by
itself. `.~Name.fountain.….tmp` is left out by the first three. This was read, not tried.

## Libraries

- [`rustix`](https://github.com/bytecodealliance/rustix) 1.1.7 (Apache-2.0 or MIT) has every call for Linux and macOS that is needed here without `unsafe` in our code.
- [`winsafe`](https://github.com/rodrigocfd/winsafe) 0.0.29 (MIT) has `ReplaceFile`, `MoveFileEx` and what a disk says of itself, the same way.
- `tempfile`, `atomic-write-file`, `atomicwrites` and `atomic-file-install` put a new file over the old one. None of them swaps, looks at what was there, or
  goes another way on FAT. `cap-std` opens files inside a folder but has no swap. `exacl` needs a C library for access lists, which are attributes on Linux and part of the copy
  on macOS.

## Power cuts

A virtual machine (Linux 7.3.6) with a disk of 320 MB whose every write is logged by `dm-log-writes`, as for the history. The disk is built again as it was at a random moment: with all
that was flushed, and with any part of what came after. Half of the moments are right after a save that was reported. Then somebody opens the script, puts it right from the spare if it is
damaged, removes what is left and saves three times. "Bad" is a script that is nowhere whole, that is older than the last save that was reported, or with which nobody can go on.

500 cuts in each row, 150 saves of scripts from 10 bytes to 300 KB, on 2026-12-26:

| Disk | How | Bad | Put right from the spare | Disk had to be repaired first |
|---|---|---|---|---|
| ext4 | swap | 0 | 0 | 0 |
| ext4 | in place, because of a second name | 0 | 48 | 0 |
| btrfs | swap | 0 | 0 | 0 |
| btrfs | in place | 0 | 0 | 0 |
| xfs | swap | 0 | 0 | 0 |
| xfs | in place | 0 | 51 | 1 that could not be opened, and nothing was tried to repair it |
| FAT | in place | 0 | 54 | 76 |
| exFAT | in place | 0 | 23 | 3 |
| FAT | plain swap, flushed before it and the folder after it | 498 | - | 0 |
| FAT | the same, and the file flushed again after the swap | 0 | - | 0 |
| FAT | plain rename over the script, with both flushes | 8 | - | 1 |
| exFAT | plain rename over the script, with both flushes | 0 | - | 0 |
| ext4, swap | with a library in which flushing does nothing | 474 | | |
| ext4, in place | the same | 476 | | |
| btrfs, swap | the same | 495 | | |
| FAT, in place | the same | 500 | | |
| ext4, swap | a disk that lies about flushing | 500 | | |
| FAT, in place | the same | 361 | | |

- The last six rows and the plain swap on FAT show that the trial sees damage.
- With the second flush a swap on FAT was never bad here. S4 found 1 in 120 with it on a slow stick, so it stays with writing in place.
- Where the disk had to be repaired (`fsck`), the script or its spare could be read before that and after it. Without a repair Linux let nobody write.
- The tests of the store passed on ext4, btrfs, xfs and tmpfs in the same machine, as administrator. On FAT and exFAT all passed that need no links, attributes or
  permissions, which those do not have, and that do not ask for the steps of a swap. Every other one failed for one of these reasons.

**Not tested:** a power cut on macOS and Windows, real sticks and drives, a stick that is pulled out, NFS and SMB, a real portal, cloud programs. macOS was only
compiled here, and shows itself first in the CI. The Windows tests ran in Wine 11. Two of them fail there: Wine lets a folder be moved while one in it is open, and gives the new file its
own creation time.
