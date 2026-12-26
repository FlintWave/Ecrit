#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Runs the tests of a full disk on a small file system that only this process sees, and the one of a script that may not
# be written as an administrator, who can write everything. Linux only. CI runs it, and it works by hand too.
set -e
disk="$(mktemp -d)"
unshare --user --map-root-user --mount sh -c '
    mount -t tmpfs -o size=1536k small "$1"
    ECRIT_SMALL_DISK="$1" cargo test -p ecrit-store --offline --test trouble full_disk
    ECRIT_SMALL_DISK="$1" ECRIT_TEST_DISK="$1" cargo test -p ecrit-store --offline --test files_swap -- full_disk may_not_be_written
' sh "$disk"
rmdir "$disk"
