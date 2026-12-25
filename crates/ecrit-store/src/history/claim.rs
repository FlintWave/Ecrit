// SPDX-License-Identifier: GPL-3.0-or-later
//! Only one keeper in this process has the history in a folder. Between two processes the lock of SQLite decides,
//! but on Linux and macOS a process loses its locks on a file as soon as it closes that file anywhere. A keeper that
//! ends still holds the files after its database is closed. So the next one waits until it has let go of them, or
//! its lock would be gone without anybody noticing.

use std::io;
use std::path::{Path, PathBuf, absolute};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::Fault;

/// So long a keeper waits for one that is just ending.
const A_MOMENT: Duration = Duration::from_secs(1);

static CLAIMED: Mutex<Vec<Place>> = Mutex::new(vec![]);
static LET_GO: Condvar = Condvar::new();

/// The history in a folder belongs to whoever has this.
#[derive(Debug)]
pub(super) struct Claim(Place);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    path: PathBuf,
    /// A process that was forked off has a copy of the list, and none of the keepers.
    process: u32,
}

fn claimed() -> MutexGuard<'static, Vec<Place>> {
    CLAIMED.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Claim {
    /// The folder need not be there yet. [`Fault::InUse`] if another keeper has it, and is not done with it soon.
    pub fn of(folder: &Path) -> Result<Self, Fault> {
        let place = Place::of(folder)?;
        let until = Instant::now() + A_MOMENT;
        loop {
            // The disk may take its time, so it is not asked while others wait for the list.
            let known = claimed().clone();
            let is_taken = known.iter().any(|known| known.is(&place));
            let mut claimed = claimed();
            if *claimed != known {
                continue;
            }
            if !is_taken {
                claimed.push(place.clone());
                return Ok(Self(place));
            }
            let left = until.checked_duration_since(Instant::now());
            let left = left.ok_or(Fault::InUse)?;
            drop(LET_GO.wait_timeout(claimed, left));
        }
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        claimed().retain(|known| *known != self.0);
        LET_GO.notify_all();
    }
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

    #[test]
    fn a_folder_that_is_not_there_yet_has_one_owner_too() {
        let above = std::env::temp_dir().join(format!("ecrit-claim-{}", std::process::id()));
        let folder = above.join("a/history");
        let own = Claim::of(&folder).unwrap();
        // Another folder is no reason to wait.
        let other = Claim::of(&above.join("b/history")).unwrap();
        assert_eq!(Claim::of(&folder).err(), Some(Fault::InUse));
        // It is made after that, and gets an ID.
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(Claim::of(&folder).err(), Some(Fault::InUse));
        drop(own);
        let again = Claim::of(&folder).unwrap();
        // Somebody deletes it. What is saved from it goes there again.
        std::fs::remove_dir_all(&above).unwrap();
        assert_eq!(Claim::of(&folder).err(), Some(Fault::InUse));
        drop((again, other));
        assert!(Claim::of(&folder).is_ok());
    }

    #[test]
    fn whoever_waits_gets_it_when_it_is_let_go() {
        let folder = std::env::temp_dir().join("ecrit-claim-waits");
        let own = Claim::of(&folder).unwrap();
        std::thread::scope(|scope| {
            let waits = scope.spawn(|| Claim::of(&folder).map(drop));
            std::thread::sleep(Duration::from_millis(10));
            drop(own);
            assert_eq!(waits.join().unwrap(), Ok(()));
        });
    }
}
