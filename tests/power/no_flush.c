/* SPDX-License-Identifier: GPL-3.0-or-later */
/* For the control of `run.sh`: a program that is started with this believes that it has flushed. */
int fsync(int file) { (void)file; return 0; }
int fdatasync(int file) { (void)file; return 0; }
int sync_file_range(int file, long from, long count, unsigned flags) {
    (void)file; (void)from; (void)count; (void)flags;
    return 0;
}
