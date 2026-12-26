// SPDX-License-Identifier: GPL-3.0-or-later
//! Only one keeper in this process has the history in a folder. Between two processes the lock of SQLite decides,
//! but on Linux and macOS a process loses its locks on a file as soon as it closes that file anywhere. A keeper that
//! ends still holds the files after its database is closed. So the next one waits until it has let go of them, or
//! its lock would be gone without anybody noticing.
//!
//! Whoever finds a history taken wants to know one thing more: whether somebody may still write in it, or whether it is
//! only being closed. [`Sign`] says that, to this process and to others.

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf, absolute};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::Fault;
use super::folder::Folder;

/// So long a keeper waits for one that is not being closed. It may be just before that.
const A_MOMENT: Duration = Duration::from_secs(1);

/// Whoever looks at a sign holds it for a moment. So often it is tried again to put one up.
const TRIES: usize = 100;

static CLAIMED: Mutex<Vec<Known>> = Mutex::new(vec![]);
static LET_GO: Condvar = Condvar::new();
static NEXT: AtomicU64 = AtomicU64::new(0);

/// The history in a folder belongs to whoever has this. The number is never given twice.
#[derive(Debug)]
pub(super) struct Claim(u64);

#[derive(Debug)]
struct Known {
    number: u64,
    place: Place,
    is_closing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    path: PathBuf,
    /// A process that was forked off has a copy of the list, and none of the keepers.
    process: u32,
}

fn claimed() -> MutexGuard<'static, Vec<Known>> {
    CLAIMED.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Claim {
    /// The folder need not be there yet. [`Fault::InUse`] if another keeper has it, and [`Fault::StillClosing`] if that
    /// is only closing it and is not done after so long.
    pub fn of(folder: &Path, closing: Duration) -> Result<Self, Fault> {
        let place = Place::of(folder)?;
        let began = Instant::now();
        loop {
            // The disk may take its time, so it is not asked while others wait for the list.
            let known = |known: &Known| (known.number, known.place.clone());
            let known: Vec<_> = claimed().iter().map(known).collect();
            let taken = known.iter().position(|(_, known)| known.is(&place));
            let mut claimed = claimed();
            let numbers = claimed.iter().map(|known| known.number);
            if !numbers.eq(known.iter().map(|(number, _)| *number)) {
                continue;
            }
            let Some(taken) = taken else {
                let number = NEXT.fetch_add(1, Ordering::Relaxed);
                claimed.push(Known {
                    number,
                    place,
                    is_closing: false,
                });
                return Ok(Self(number));
            };
            let (most, why_not) = match claimed[taken].is_closing {
                true => (closing, Fault::StillClosing),
                false => (A_MOMENT, Fault::InUse),
            };
            let left = (began + most).checked_duration_since(Instant::now());
            drop(LET_GO.wait_timeout(claimed, left.ok_or(why_not)?));
        }
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        claimed().retain(|known| known.number != self.0);
        LET_GO.notify_all();
    }
}

/// Says that somebody may write in a history, from when it is opened until it is closed or left. It decides only how long
/// others wait and what they are told. Who may write is decided by the claim and by the lock of SQLite.
#[derive(Debug)]
pub(super) struct Sign {
    number: u64,
    /// For other processes: a shared lock on a file of its own. The system lets go of it when the process is killed.
    lock: Mutex<Option<File>>,
}

impl Sign {
    /// The folder has to be there. If the disk or the system refuses the lock, other processes are not told, and take
    /// a history that is being closed for one that is open.
    pub fn put_up(folder: &Folder, claim: &Claim) -> Self {
        Self {
            number: claim.0,
            lock: Mutex::new(shared_lock(&folder.sign())),
        }
    }

    /// Nobody writes any more. The disk is not asked for anything, so nobody has to wait for it.
    pub fn take_down(&self) {
        let known = |known: &&mut Known| known.number == self.number;
        if let Some(known) = claimed().iter_mut().find(known) {
            known.is_closing = true;
        }
        LET_GO.notify_all();
        let mut lock = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        // Not by closing the file alone: a process that was forked off has it too.
        if let Some(file) = lock.take() {
            let _ = file.unlock();
        }
    }

    /// Whether another process has one up. `None` if nobody can say.
    pub fn is_up(folder: &Folder) -> Option<bool> {
        let mut file = OpenOptions::new();
        let file = file.read(true).write(true).open(folder.sign()).ok()?;
        match file.try_lock() {
            Ok(()) => Some(false),
            Err(TryLockError::WouldBlock) => Some(true),
            Err(TryLockError::Error(_)) => None,
        }
    }
}

fn shared_lock(path: &Path) -> Option<File> {
    let mut file = OpenOptions::new();
    let file = file.read(true).write(true).create(true).truncate(false);
    let file = file.open(path).ok()?;
    for _ in 0..TRIES {
        match file.try_lock_shared() {
            Ok(()) => return Some(file),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(1)),
            Err(TryLockError::Error(_)) => return None,
        }
    }
    None
}

impl Place {
    fn of(folder: &Path) -> io::Result<Self> {
        let path = absolute(folder)?;
        // Up to the part that is not there yet.
        let known = path.ancestors().find_map(|above| {
            let rest = path.strip_prefix(above).ok()?;
            Some(above.canonicalize().ok()?.join(rest))
        });
        Ok(Self {
            path: known.unwrap_or(path),
            process: std::process::id(),
        })
    }

    /// Whether both lead to the same folder now. Two paths can do that.
    fn is(&self, other: &Self) -> bool {
        let is_same = || id_of(&self.path).is_some_and(|id| id_of(&other.path) == Some(id));
        self.process == other.process && (self.path == other.path || is_same())
    }
}

#[cfg(unix)]
fn id_of(folder: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let found = std::fs::metadata(folder).ok()?;
    Some((found.dev(), found.ino()))
}

/// Its files cannot be deleted while they are open, and its locks end with the file that has them.
#[cfg(not(unix))]
fn id_of(_: &Path) -> Option<(u64, u64)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nobody waits so long in here.
    const LONG: Duration = Duration::from_secs(60);

    #[test]
    fn a_folder_that_is_not_there_yet_has_one_owner_too() {
        let above = std::env::temp_dir().join(format!("ecrit-claim-{}", std::process::id()));
        let folder = above.join("a/history");
        let own = Claim::of(&folder, LONG).unwrap();
        // Another folder is no reason to wait.
        let other = Claim::of(&above.join("b/history"), LONG).unwrap();
        assert_eq!(Claim::of(&folder, LONG).err(), Some(Fault::InUse));
        // It is made after that, and gets an ID.
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(Claim::of(&folder, LONG).err(), Some(Fault::InUse));
        drop(own);
        let again = Claim::of(&folder, LONG).unwrap();
        // Somebody deletes it. What is saved from it goes there again.
        std::fs::remove_dir_all(&above).unwrap();
        assert_eq!(Claim::of(&folder, LONG).err(), Some(Fault::InUse));
        drop((again, other));
        assert!(Claim::of(&folder, LONG).is_ok());
    }

    #[test]
    fn whoever_waits_gets_it_when_it_is_let_go() {
        let folder = std::env::temp_dir().join("ecrit-claim-waits");
        let own = Claim::of(&folder, LONG).unwrap();
        std::thread::scope(|scope| {
            let waits = scope.spawn(|| Claim::of(&folder, LONG).map(drop));
            std::thread::sleep(Duration::from_millis(10));
            drop(own);
            assert_eq!(waits.join().unwrap(), Ok(()));
        });
    }
}
