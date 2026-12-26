// SPDX-License-Identifier: GPL-3.0-or-later
//! Cuts the power while the history is written, and looks at what is there afterwards. This runs inside a virtual
//! machine that `run.sh` starts, because it needs disks of its own and has to be root for them.
//!
//! Someone writes in a project on a disk whose every write is logged by `dm-log-writes`. Whenever the history says that
//! more is flushed, a mark with the number of the last edit goes into the log. Afterwards the disk is built again as it
//! was at some moment: with everything before a flush, and with some of what was written after it. Everything up to the
//! last mark has to be there then.

#[path = "../../crates/ecrit-store/tests/common/mod.rs"]
mod common;

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use common::core::{Random, Writer};
use common::desk::{Bell, Desk, Does, LONG, opens, quick};
use common::{before_all, does_something, undo_all, without_own};
use ecrit_store::history::folder::Folder;
use ecrit_store::history::format::Stored;
use ecrit_store::history::keeper::{Keeping, Pace};
use ecrit_store::history::open::History;

// The disks of the machine, in the order in which `run.sh` gives them.
const WRITTEN: &str = "/dev/vda";
const LOG: &str = "/dev/vdb";
/// The one that is built again.
const AGAIN: &str = "/dev/vdc";
/// Room for what is changed on that while it is looked at.
const CHANGES: &str = "/dev/vdd";
/// The disk that `dmsetup` has made last. There is never more than one of these at a time.
const MADE: &str = "/dev/dm-0";
const SECTOR: u64 = 512;
const EDITS: usize = 4_000;

/// What the two controls make worse. With them edits have to be missing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Honest,
    /// The program is started with a library in which flushing does nothing.
    NoFlush,
    /// The disk has said that something is flushed, and it was not.
    DiskLies,
}

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let [filesystem, kind, cuts, seed] = &words[..] else {
        panic!("cuts FILESYSTEM honest|no-flush|disk-lies CUTS SEED");
    };
    let kind = match kind.as_str() {
        "honest" => Kind::Honest,
        "no-flush" => Kind::NoFlush,
        "disk-lies" => Kind::DiskLies,
        other => panic!("{other}"),
    };
    // Only this program is to be without flushes, and not the ones that it starts. No other thread is there yet.
    unsafe { std::env::remove_var("LD_PRELOAD") };
    let (cuts, seed) = (cuts.parse().unwrap(), seed.parse().unwrap());
    let desk = records(filesystem, seed);
    let mut log = Log::read();
    println!(
        "{} writes, {} flushes, {} marks",
        log.writes(),
        log.flushes.len(),
        log.marks.len()
    );
    let result = looks(&desk, &mut log, filesystem, kind, cuts, seed);
    println!("RESULT {filesystem} {}: {result}", words[1]);
}

/// Runs a program and gives whether it was content.
fn tries(program: &str, words: &[&str]) -> bool {
    let output = Command::new(program).args(words).output().unwrap();
    output.status.success()
}

#[track_caller]
fn runs(program: &str, words: &[&str]) {
    let output = Command::new(program).args(words).output().unwrap();
    assert!(output.status.success(), "{program} {words:?}: {output:?}");
}

fn dmsetup(words: &[&str]) {
    runs(
        "dmsetup",
        &[&["--noudevsync", "--noudevrules"], words].concat(),
    );
}

/// How many sectors a disk has.
fn size(disk: &str) -> u64 {
    File::open(disk).unwrap().seek(SeekFrom::End(0)).unwrap() / SECTOR
}

/// Every write is on the disk when it returns, also where flushing does nothing.
fn writes_to(disk: &str) -> File {
    #[cfg(target_os = "linux")]
    const O_SYNC: i32 = 0o4_010_000;
    let mut options = OpenOptions::new();
    options.write(true);
    #[cfg(target_os = "linux")]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, O_SYNC);
    options.open(disk).unwrap()
}

// Writing

/// Someone writes, closes the project and opens it again, and at times the disk refuses something, so that a new file is
/// begun. The pace is that of the tests, with many flushes, packs and copies.
fn records(filesystem: &str, seed: u64) -> Desk {
    match filesystem {
        "ext4" => runs("mkfs.ext4", &["-q", "-F", "-E", "nodiscard", WRITTEN]),
        "btrfs" => runs("mkfs.btrfs", &["-q", "-f", "-K", WRITTEN]),
        other => panic!("{other}"),
    }
    copies(WRITTEN, AGAIN);
    let table = format!("0 {} log-writes {WRITTEN} {LOG}", size(WRITTEN));
    dmsetup(&["create", "logged", "--table", &table]);
    runs("mount", &["-t", filesystem, MADE, "/written"]);
    // SAFETY: no other thread is there yet.
    unsafe { std::env::set_var("ECRIT_TEST_DISK", "/written") };

    let pace = Pace {
        copy_every: 300,
        pack: 50,
        ..quick()
    };
    let mut desk = Desk::of_film("cuts", seed, pace);
    let mut marked = 0;
    let mut mark = |flushed: u64| {
        if flushed > marked {
            marked = flushed;
            dmsetup(&["message", "logged", "0", &format!("mark {flushed}")]);
        }
    };
    let (mut opened, mut refused) = (0, 0);
    while desk.handed.len() < EDITS {
        let edits = 1 + desk.random.below(12);
        desk.writes(edits);
        mark(desk.standing().flushed);
        match desk.random.below(100) {
            0..20 => mark(desk.flush().unwrap()),
            20..23 => {
                desk.reopens(pace);
                opened += 1;
            }
            23 => {
                desk.disk
                    .in_use(Does::RefusesOnce(std::io::ErrorKind::Other));
                desk.writes(1);
                desk.until("it is noticed", |now| {
                    now.last_trouble.is_some() || now.troubles > 0
                });
                desk.until_kept();
                refused += 1;
            }
            24..60 => std::thread::sleep(Duration::from_millis(desk.random.below(4) as u64)),
            _ => {}
        }
        mark(desk.standing().flushed);
    }
    assert_eq!(desk.standing().keeping, Keeping::Kept);
    desk.keeper.close(LONG).unwrap();
    mark(desk.handed.len() as u64);
    println!(
        "{} edits, opened {opened} times, a new file {refused} times",
        desk.handed.len()
    );
    runs("umount", &["/written"]);
    dmsetup(&["remove", "logged"]);
    desk
}

fn copies(from: &str, to: &str) {
    let (mut from, mut to) = (File::open(from).unwrap(), writes_to(to));
    let mut piece = vec![0; 1 << 20];
    loop {
        let read = from.read(&mut piece).unwrap();
        if read == 0 {
            return;
        }
        to.write_all(&piece[..read]).unwrap();
    }
}

// The log, as `drivers/md/dm-log-writes.c` in the kernel writes it

const FLUSH: u64 = 1;
const FUA: u64 = 2;
const DISCARD: u64 = 4;
const MARK: u64 = 8;

struct Entry {
    flags: u64,
    /// Where it was written, and how much.
    to: u64,
    sectors: u64,
    /// Where in the log the data stands.
    from: u64,
}

struct Log {
    file: File,
    entries: Vec<Entry>,
    /// The places of all flushes, and of all marks with the number of the last edit that was flushed by then.
    flushes: Vec<usize>,
    marks: Vec<(usize, u64)>,
}

impl Log {
    fn read() -> Self {
        let mut file = File::open(LOG).unwrap();
        let number = |bytes: &[u8], n: usize| {
            u64::from_le_bytes(bytes[8 * n..8 * n + 8].try_into().unwrap())
        };
        let mut head = [0; SECTOR as usize];
        file.read_exact(&mut head).unwrap();
        assert_eq!(number(&head, 0), 0x006a_7366_7773_6872, "not a log");
        assert_eq!(number(&head, 1), 1, "another version");
        let count = number(&head, 2);
        assert_eq!(head[24..28], (SECTOR as u32).to_le_bytes(), "other sectors");
        let mut log = Self {
            file,
            entries: vec![],
            flushes: vec![],
            marks: vec![],
        };
        let mut at = 1;
        for n in 0..count as usize {
            log.file.seek(SeekFrom::Start(at * SECTOR)).unwrap();
            log.file.read_exact(&mut head).unwrap();
            let [to, sectors, flags, length] = [0, 1, 2, 3].map(|field| number(&head, field));
            let entry = Entry {
                flags,
                to,
                sectors,
                from: at + 1,
            };
            at += 1;
            if flags & MARK != 0 {
                let text = String::from_utf8_lossy(&head[32..32 + length as usize]).into_owned();
                // There is one more at the end, which the kernel makes.
                if let Ok(flushed) = text.trim_end_matches('\0').parse() {
                    log.marks.push((n, flushed));
                }
            } else if flags & DISCARD == 0 {
                at += sectors;
            }
            if flags & FLUSH != 0 {
                log.flushes.push(n);
            }
            log.entries.push(entry);
        }
        log
    }

    fn writes(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.sectors > 0)
            .count()
    }

    /// Writes some sectors of an entry to where they belong.
    fn puts(&mut self, disk: &mut File, n: usize, sectors: Range<u64>) {
        let entry = &self.entries[n];
        assert_eq!(entry.flags & DISCARD, 0, "nobody gives sectors back here");
        let mut data = vec![0; ((sectors.end - sectors.start) * SECTOR) as usize];
        if data.is_empty() {
            return;
        }
        self.file
            .seek(SeekFrom::Start((entry.from + sectors.start) * SECTOR))
            .unwrap();
        self.file.read_exact(&mut data).unwrap();
        disk.seek(SeekFrom::Start((entry.to + sectors.start) * SECTOR))
            .unwrap();
        disk.write_all(&data).unwrap();
    }
}

// The cuts

/// One moment. Everything before `whole` is on the disk, and of the rest up to `end` only a part.
struct Cut {
    whole: usize,
    end: usize,
    /// The last edit that somebody was told is flushed.
    flushed: u64,
}

fn cuts(log: &Log, kind: Kind, count: usize, random: &mut Random) -> Vec<Cut> {
    let first = log.marks[0].0;
    let after = |place: usize| {
        let next = log.flushes.partition_point(|flush| *flush <= place);
        let whole = next.checked_sub(1).map_or(0, |last| log.flushes[last] + 1);
        let end = log.flushes.get(next).copied().unwrap_or(log.entries.len());
        let told = log.marks.partition_point(|(mark, _)| *mark < end);
        let flushed = told.checked_sub(1).map_or(0, |last| log.marks[last].1);
        // A disk that lies may not have written any of the last few hundred.
        let whole = if kind == Kind::DiskLies {
            whole.saturating_sub(300)
        } else {
            whole
        };
        Cut {
            whole,
            end,
            flushed,
        }
    };
    // Half of them right after somebody was told, and half anywhere.
    let mut cuts: Vec<Cut> = (0..count)
        .map(|n| match n % 2 {
            0 => after(random.pick(&log.marks).0),
            _ => after(first + random.below(log.entries.len() - first)),
        })
        .collect();
    cuts.sort_by_key(|cut| cut.whole);
    cuts
}

fn looks(
    desk: &Desk,
    log: &mut Log,
    filesystem: &str,
    kind: Kind,
    count: usize,
    seed: u64,
) -> String {
    let mut random = Random(!seed);
    let cuts = cuts(log, kind, count, &mut random);
    let (mut built, mut disk) = (0, writes_to(AGAIN));
    let (mut bad, mut broken, mut mended, mut later) = (0, 0, 0, 0);
    let sizes = format!("0 {} snapshot {AGAIN} {CHANGES} N 8", size(AGAIN));
    for (n, cut) in cuts.iter().enumerate() {
        for entry in built..cut.whole {
            let sectors = 0..log.entries[entry].sectors;
            log.puts(&mut disk, entry, sectors);
        }
        built = built.max(cut.whole);
        // What changes from now on goes to another disk, and is forgotten after this cut.
        writes_to(CHANGES).write_all(&[0; 1 << 16]).unwrap();
        dmsetup(&["create", "cut", "--table", &sizes]);
        let how = random.below(4);
        tears(log, cut, kind, how, &mut random);
        let is_mounted = mounts(filesystem);
        let mut problems = match is_mounted {
            true => problems(desk, cut.flushed, &mut later),
            false => vec![],
        };
        if !is_mounted {
            broken += 1;
            println!("cut {n}: the filesystem is broken, with part {how} of what came last");
            if filesystem == "ext4" {
                let _ = tries("e2fsck", &["-fy", MADE]);
            }
            if mounts(filesystem) {
                mended += 1;
                problems = self::problems(desk, cut.flushed, &mut later);
            }
        }
        if !problems.is_empty() {
            bad += 1;
            if bad <= 5 {
                let Cut {
                    whole,
                    end,
                    flushed,
                } = cut;
                println!("cut {n}, {whole} to {end}, part {how}, {flushed} flushed: {problems:?}");
            }
        }
        let _ = tries("umount", &["/cut"]);
        dmsetup(&["remove", "cut"]);
    }
    format!(
        "{count} cuts, {bad} bad, {broken} with a broken filesystem, {mended} of them mended, {later} edits more than told"
    )
}

/// Of what was written after the last flush any part can be there.
fn tears(log: &mut Log, cut: &Cut, kind: Kind, how: usize, random: &mut Random) {
    let mut disk = writes_to(MADE);
    for n in cut.whole..cut.end {
        let entry = &log.entries[n];
        let sectors = entry.sectors;
        // Such a write is on the disk as soon as it is done, if the disk tells no lies.
        let is_there = entry.flags & FUA != 0 && kind != Kind::DiskLies;
        match how {
            _ if is_there => log.puts(&mut disk, n, 0..sectors),
            0 => {}
            1 if random.one_in(2) => log.puts(&mut disk, n, 0..sectors),
            2 => {
                for sector in (0..sectors)
                    .filter(|_| random.one_in(2))
                    .collect::<Vec<_>>()
                {
                    log.puts(&mut disk, n, sector..sector + 1);
                }
            }
            3 if !random.one_in(10) => log.puts(&mut disk, n, 0..sectors),
            _ => {}
        }
    }
}

fn mounts(filesystem: &str) -> bool {
    if filesystem == "btrfs" {
        // Otherwise it knows the same filesystem from the disk before, which was newer.
        let _ = tries("btrfs", &["device", "scan", "--forget"]);
    }
    tries("mount", &["-t", filesystem, MADE, "/cut"])
}

/// What is wrong with the history on the disk that was built again.
fn problems(desk: &Desk, flushed: u64, later: &mut u64) -> Vec<String> {
    let path = desk.scratch.path().join("projects/salt");
    let path = Path::new("/cut").join(path.strip_prefix("/written").unwrap());
    let folder = Folder::new(&path);
    let opened = match History::open(&folder) {
        Ok(Some(opened)) => opened,
        other => return vec![format!("no history: {:?}", other.map(|_| ()))],
    };
    let (history, findings) = opened;
    let mut problems = vec![];
    if findings != Default::default() {
        problems.push(format!("it tells {findings:?}"));
    }
    let rows = history.database().all_rows().unwrap();
    let last = rows.last().map_or(0, |row| row.id);
    if last < flushed || rows.len() as u64 != last {
        problems.push(format!("{} edits up to {last}", rows.len()));
        return problems;
    }
    *later += last - flushed;
    for (row, (number, record)) in rows.iter().zip(&desk.handed) {
        let read = Stored::from_row(row).unwrap();
        let is_same = read.record.commands == record.commands && read.record.step == record.step;
        if row.id != *number || !is_same {
            problems.push(format!("edit {number} is another one"));
        }
    }
    // The last edit may be there in part. Then it is as if it had never been made.
    let handed = desk.handed[..last as usize].iter();
    let whole = handed.rev().find(|(_, record)| record.rest == 0);
    let whole = whole.map_or(0, |(number, _)| *number);
    let is = history.recall(None, 10).unwrap().unwrap();
    let was = desk.before(whole + 1);
    if is.is_older() || is.past.project() != &was {
        problems.push(format!("the project is not as it was after edit {whole}"));
    }
    let commands = desk.handed[..whole as usize].iter();
    let commands = commands.flat_map(|(_, record)| &record.commands);
    if without_own(undo_all(&history).project()) != without_own(&before_all(&desk.first, commands))
    {
        problems.push("undo does not reach the start".to_owned());
    }
    drop(history);
    problems.extend(goes_on(&folder, whole));
    problems
}

/// Somebody opens the project again, writes some more, and closes it.
fn goes_on(folder: &Folder, whole: u64) -> Option<String> {
    let bell = Arc::new(Bell::default());
    let keeper = opens(folder, quick(), &bell).unwrap();
    let resumed = keeper.resume(None, LONG).unwrap().unwrap();
    let (mut writer, mut random) = (Writer::of(resumed.session), Random(whole));
    while writer.session.records().len() < 20 {
        does_something(&mut writer, &mut random);
    }
    for record in writer.session.records() {
        resumed.kept.hand_over(record).unwrap();
    }
    let flushed = keeper.flush(LONG).unwrap();
    let standing = keeper.standing();
    keeper.close(LONG).unwrap();
    let (history, findings) = History::open(folder).unwrap().unwrap();
    let is = history.recall(None, 10).unwrap().unwrap();
    let is_same = is.past.project() == writer.session.project();
    let is_well = findings == Default::default() && standing.troubles == 0 && is_same;
    (!is_well)
        .then(|| format!("nobody can go on: {flushed}, {standing:?}, {findings:?}, {is_same}"))
}
