#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Runs the test of a full disk on a small file system that only this process sees. Linux only, by hand.
set -e
disk="$(mktemp -d)"
unshare --user --map-root-user --mount sh -c '
    mount -t tmpfs -o size=1536k small "$1"
    ECRIT_SMALL_DISK="$1" cargo test -p ecrit-store --offline --test trouble full_disk
' sh "$disk"
rmdir "$disk"
