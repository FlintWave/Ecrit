#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# run.sh FOLDER [CUTS [SEED]]: cuts the power while the history is written, on ext4 and on btrfs, and does the same with two
# controls in which edits have to be missing.
#
# Everything happens in a virtual machine with the kernel of this computer and disks that are files in FOLDER, so it needs no
# rights and changes nothing here. It takes QEMU with KVM, gcc, cpio, dmsetup and the tools for both filesystems, and about
# 5 GB in FOLDER while it runs. The kernel has to have dm-log-writes as a module.
set -euo pipefail
folder=$(realpath "$1") cuts=${2:-300} seed=${3:-$((RANDOM * 32768 + RANDOM))}
cd "$(dirname "$0")/../.."
work=$folder/power-cuts
mkdir -p "$work/root"/{bin,proc,sys,dev,tmp,written,cut}
trap 'rm -rf "$work"' EXIT

cargo build --release --offline --locked --package ecrit-store --example power-cuts
built=$(cargo metadata --format-version 1 --offline --locked --no-deps | sed 's/.*"target_directory":"\([^"]*\)".*/\1/')
cp "$built/release/examples/power-cuts" "$work/root/bin/cuts"
gcc -shared -fPIC -O1 -o "$work/root/no_flush.so" tests/power/no_flush.c
modules=/lib/modules/$(uname -r)
cp "$modules/kernel/drivers/md/dm-log-writes.ko" "$work/root/"

# The tools, with the libraries that they need, where they look for them.
for tool in bash mount umount insmod tee dmsetup btrfs mkfs.btrfs mkfs.ext4 e2fsck; do
  cp -L "$(command -v "$tool")" "$work/root/bin/"
done
for program in "$work"/root/bin/*; do
  ldd "$program" | grep -o '/[^ ]*' | while read -r library; do
    [ -e "$work/root$library" ] || install -D "$library" "$work/root$library"
  done
done

cat > "$work/root/init" <<'INIT'
#!/bin/bash
export PATH=/bin
mount -t proc proc /proc
mount -t sysfs sys /sys
mount -t devtmpfs dev /dev
mount -t tmpfs tmp /tmp
insmod /dm-log-writes.ko
read -r line < /proc/cmdline
read -r cuts seed <<< "${line#* -- }"
for filesystem in ext4 btrfs; do
  cuts "$filesystem" honest "$cuts" "$seed"
  # Without a flush the system writes when it likes. That is after seconds, and all the writing here takes no longer.
  usual=$(< /proc/sys/vm/dirty_writeback_centisecs)
  echo 5 | tee /proc/sys/vm/dirty_writeback_centisecs > /proc/sys/vm/dirty_expire_centisecs
  LD_PRELOAD=/no_flush.so cuts "$filesystem" no-flush $((cuts / 3)) "$seed"
  echo "$usual" > /proc/sys/vm/dirty_writeback_centisecs
  cuts "$filesystem" disk-lies $((cuts / 3)) "$seed"
done
echo o > /proc/sysrq-trigger
while :; do read -r -t 10 < /dev/zero || true; done
INIT
chmod +x "$work/root/init"
(cd "$work/root" && find . | cpio --quiet -o -H newc) > "$work/init.cpio"

disks=()
for disk in written:256M log:4G again:256M changes:256M; do
  file=$work/${disk%:*}.img
  truncate -s "${disk#*:}" "$file"
  disks+=(-drive "file=$file,if=none,id=${disk%:*},format=raw,cache=unsafe")
  disks+=(-device "virtio-blk-pci,drive=${disk%:*},discard=off")
done
echo "$cuts cuts, seed $seed"
qemu-system-x86_64 -enable-kvm -cpu host -smp 4 -m 1500M -nographic -no-reboot -nic none "${disks[@]}" \
  -kernel "$modules/vmlinuz" -initrd "$work/init.cpio" \
  -append "console=ttyS0 quiet loglevel=3 panic=-1 -- $cuts $seed" < /dev/null | tee "$folder/power-cuts.txt"
[ "$(grep -c '^RESULT' "$folder/power-cuts.txt")" -eq 6 ] || { echo "Not everything has run."; exit 1; }
