// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing a script so that after every single step the old or the new one is there as a whole.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};
use std::sync::PoisonError;
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use super::Step;
use super::place::{Left, Place};
use super::system::{self, Access, Dir};

/// So much is written at once.
const PIECE: usize = 1 << 16;
/// How long a virus scanner may hold on to a file.
const PATIENCE: Duration = Duration::from_secs(3);

/// The new script is on the disk for good.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// What was there in the instant of the swap, if that was not what had been expected. Another program has saved it, and it
    /// is nowhere else.
    pub other: Option<Left>,
}

/// Why a script was not saved. It is still there as it was, or as another program has saved it, or it is whole in
/// something that is left beside it.
#[derive(Debug)]
pub enum NotSaved {
    /// There is no script of that name any more.
    Gone,
    /// Another program has saved it since it was read. There may be more of that in what is left beside it.
    Changed,
    /// The script may not be written.
    ReadOnly,
    /// Another program has it and lets nobody else in.
    InUse,
    Disk(io::Error),
}

impl fmt::Display for NotSaved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gone => f.write_str("The script was deleted or moved."),
            Self::Changed => f.write_str("Another program has changed the script."),
            Self::ReadOnly => f.write_str("The script may not be written."),
            Self::InUse => f.write_str("Another program has the script open."),
            Self::Disk(error) => write!(f, "The disk refused something. {error}"),
        }
    }
}

impl std::error::Error for NotSaved {}

impl From<io::Error> for NotSaved {
    fn from(error: io::Error) -> Self {
        match system::is_held(&error) {
            true => Self::InUse,
            false => Self::Disk(error),
        }
    }
}

/// The new script in a file beside the old one.
struct Beside {
    name: OsString,
    /// Not open any more where it was tried to swap it.
    file: Option<File>,
    way: Way,
}

/// How the new script gets where the old one is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Both names change at once, and what was there can be looked at afterwards.
    Swap,
    /// The name goes over to the new file, and what had it is gone.
    PutOver,
    /// The script is written over, and the file beside it is the spare for that time.
    InPlace,
}

impl Place {
    /// Writes the script. `old` is what was read from it, and if anything else is there now, nothing is written.
    pub fn save(&self, new: &[u8], old: &[u8]) -> Result<Saved, NotSaved> {
        let _alone = self.saving.lock().unwrap_or_else(PoisonError::into_inner);
        let script = self.expect(old, Access::Write)?;
        let beside = self.write_beside(new, &script)?;
        drop(script);
        match beside.way {
            Way::Swap => self.swap_in(beside, new, old),
            Way::PutOver => self.put_over(beside, new, old),
            Way::InPlace => self.write_in_place(beside, new, old),
        }
    }

    /// The script, if it may be written and if this is what is in it.
    fn expect(&self, content: &[u8], access: Access) -> Result<File, NotSaved> {
        let script = patiently(system::is_busy, || self.dir.file(&self.name, access));
        let script = script.map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => NotSaved::Gone,
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
                NotSaved::ReadOnly
            }
            _ => error.into(),
        })?;
        if script.metadata()?.permissions().readonly() {
            // An administrator could write it, but whoever has set this mark did not want that.
            return Err(NotSaved::ReadOnly);
        }
        match self.read_all(&self.name, &script)? == content {
            true => Ok(script),
            false => Err(NotSaved::Changed),
        }
    }

    fn write_beside(&self, new: &[u8], script: &File) -> io::Result<Beside> {
        let name = self.names.new_with(new)?;
        self.about_to(|| Step::Create(self.path_of(&name)))?;
        let (file, can_swap) = self.dir.create(&name, script)?;
        let is_alike = self.fill(&name, &file, new, script);
        let names = system::count_names(script, &self.path());
        let way = match is_alike {
            // Under its other names the script would stay as it was.
            Ok(true) if can_swap && names.is_ok_and(|names| names == 1) => {
                match system::is_only_file(&file, &name) {
                    true => Way::PutOver,
                    false => Way::Swap,
                }
            }
            _ => Way::InPlace,
        };
        let file = Some(file);
        let beside = Beside { name, file, way };
        match is_alike {
            Ok(_) => Ok(beside),
            Err(error) => {
                self.give_up(beside);
                Err(error)
            }
        }
    }

    fn fill(&self, name: &OsStr, file: &File, new: &[u8], script: &File) -> io::Result<bool> {
        self.write(name, file, new, 0)?;
        let is_alike = self
            .about_to(|| Step::MakeAlike(self.path_of(name)))
            .and_then(|()| system::make_alike(file, script));
        self.flush(name, file)?;
        // What cannot be looked at may be missing.
        Ok(is_alike.unwrap_or(false))
    }

    fn swap_in(&self, mut beside: Beside, new: &[u8], old: &[u8]) -> Result<Saved, NotSaved> {
        // Windows moves no file that is open.
        beside.file = None;
        let out = match self
            .names
            .whole()
            .and_then(|out| self.call_whole(&mut beside, out))
        {
            Ok(out) => out,
            Err(error) => {
                self.give_up(beside);
                return Err(error.into());
            }
        };
        let swapped = patiently(system::is_busy, || {
            self.about_to(|| Step::Swap(self.path_of(&out)))?;
            self.dir.swap(&beside.name, &self.name, &out)
        });
        match swapped {
            Ok(()) => {}
            Err(error) if system::is_held(&error) => {
                self.give_up(beside);
                return Err(NotSaved::InUse);
            }
            // Nothing has changed, and there is another way.
            Err(_) => return self.write_in_place(beside, new, old),
        }
        self.settle(new)?;
        let was = self.dir.file(&out, Access::Read);
        let is_gone = |error: &io::Error| error.kind() == io::ErrorKind::NotFound;
        if was.as_ref().is_err_and(is_gone) {
            return Ok(Saved { other: None });
        }
        let read = |was: &File| self.read_all(&out, was).is_ok_and(|was| was == old);
        if was.as_ref().is_ok_and(read) {
            drop(was);
            // If this does not work, the file is found at the next opening.
            let _ = self.remove(&out);
            return Ok(Saved { other: None });
        }
        let modified = was.and_then(|was| was.metadata()?.modified());
        let other = Left {
            name: out,
            is_whole: true,
            modified: modified.unwrap_or_else(|_| SystemTime::now()),
        };
        Ok(Saved { other: Some(other) })
    }

    /// Where the two files trade their names, the new one has the name for what is whole before that, and the old one
    /// gets it.
    fn call_whole(&self, beside: &mut Beside, out: OsString) -> io::Result<OsString> {
        if Dir::TRADES {
            self.about_to(|| Step::Rename(self.path_of(&beside.name), self.path_of(&out)))?;
            self.dir.rename_to_free(&beside.name, &out)?;
            beside.name.clone_from(&out);
        }
        Ok(out)
    }

    /// For a single file that the writer of a Flatpak has picked. The portal would lose sight of what was swapped out, and
    /// that would stay on the disk with every save. So there is only the look before.
    fn put_over(&self, beside: Beside, new: &[u8], old: &[u8]) -> Result<Saved, NotSaved> {
        if let Err(error) = self.expect(old, Access::Write) {
            self.give_up(beside);
            return Err(error);
        }
        let put = self
            .about_to(|| Step::Rename(self.path_of(&beside.name), self.path()))
            .and_then(|()| self.dir.rename(&beside.name, &self.name));
        if put.is_err() {
            return self.write_in_place(beside, new, old);
        }
        self.settle(new)?;
        Ok(Saved { other: None })
    }

    /// The new script has the name that counts. Makes that last.
    fn settle(&self, new: &[u8]) -> Result<(), NotSaved> {
        // Some systems say that they have done it and have not.
        let script = self.expect(new, Access::Write)?;
        self.flush(&self.name, &script)?;
        Ok(self.flush_names()?)
    }

    /// Writes over the script, while the file beside it is whole.
    fn write_in_place(&self, spare: Beside, new: &[u8], old: &[u8]) -> Result<Saved, NotSaved> {
        let script = match self.flush_names() {
            Ok(()) => self.expect(old, Access::Alone),
            Err(error) => Err(error.into()),
        };
        let script = match script {
            Ok(script) => script,
            Err(error) => {
                self.give_up(spare);
                return Err(error);
            }
        };
        if let Err(error) = self.write_over(&script, new, old.len()) {
            if self.take_back(&script, old).is_ok() {
                self.give_up(spare);
            }
            return Err(error.into());
        }
        // From here on the spare stays whenever something goes wrong. Nobody knows what is on the disk then.
        self.flush(&self.name, &script)?;
        drop(script);
        self.expect(new, Access::Read)?;
        self.give_up(spare);
        Ok(Saved { other: None })
    }

    fn write_over(&self, script: &File, new: &[u8], old_size: usize) -> io::Result<()> {
        // First what goes behind the old end. A full disk refuses that, and nothing is lost yet.
        let both = new.len().min(old_size);
        self.write(&self.name, script, &new[both..], both)?;
        self.write(&self.name, script, &new[..both], 0)?;
        match new.len() < old_size {
            true => self.cut(script, new.len()),
            false => Ok(()),
        }
    }

    fn take_back(&self, script: &File, old: &[u8]) -> io::Result<()> {
        if !self.read_all(&self.name, script)?.starts_with(old) {
            self.write(&self.name, script, old, 0)?;
        }
        self.cut(script, old.len())?;
        self.flush(&self.name, script)
    }

    fn write(&self, name: &OsStr, mut file: &File, content: &[u8], at: usize) -> io::Result<()> {
        file.seek(SeekFrom::Start(at as u64))?;
        for piece in content.chunks(PIECE) {
            self.about_to(|| Step::Write(self.path_of(name)))?;
            file.write_all(piece)?;
        }
        Ok(())
    }

    fn cut(&self, script: &File, size: usize) -> io::Result<()> {
        self.about_to(|| Step::Cut(self.path()))?;
        script.set_len(size as u64)
    }

    fn flush(&self, name: &OsStr, file: &File) -> io::Result<()> {
        self.about_to(|| Step::Flush(self.path_of(name)))?;
        system::flush(file)
    }

    /// Nobody needs this file any more. If it cannot be removed, it is found at the next opening.
    fn give_up(&self, beside: Beside) {
        let _ = match beside.file {
            Some(file) => self.remove_for_good(&beside.name, file),
            None => self.remove(&beside.name),
        };
    }
}

/// Tries something again for a while when another program is in the way.
pub(super) fn patiently<T>(
    is_busy: impl Fn(&io::Error) -> bool,
    mut act: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    let began = Instant::now();
    let mut pause = Duration::from_millis(10);
    loop {
        match act() {
            Err(error) if is_busy(&error) && began.elapsed() < PATIENCE => sleep(pause),
            done => return done,
        }
        pause = (pause * 2).min(Duration::from_millis(200));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_busy_is_tried_again_for_some_seconds() {
        let is_busy = |error: &io::Error| error.kind() == io::ErrorKind::ResourceBusy;
        let refuse = |kind: io::ErrorKind| io::Result::<u32>::Err(kind.into());
        let mut tries = 0;
        let done = patiently(is_busy, || {
            tries += 1;
            match tries {
                5 => Ok(tries),
                _ => refuse(io::ErrorKind::ResourceBusy),
            }
        });
        assert_eq!(done.unwrap(), 5);

        let mut tries = 0;
        let done = patiently(is_busy, || {
            tries += 1;
            refuse(io::ErrorKind::NotFound)
        });
        assert_eq!(
            (done.unwrap_err().kind(), tries),
            (io::ErrorKind::NotFound, 1)
        );

        let began = Instant::now();
        let done = patiently(is_busy, || refuse(io::ErrorKind::ResourceBusy));
        assert_eq!(done.unwrap_err().kind(), io::ErrorKind::ResourceBusy);
        assert!(began.elapsed() >= PATIENCE);
    }
}
