// SPDX-License-Identifier: GPL-3.0-or-later
//! What the files beside a script are called: `.~Name.fountain.1a2b3c4d.5e6f7a8b.whole.tmp`.
//!
//! Dropbox and Nextcloud leave out names that start like that, and OneDrive those that end like that. They never end in
//! `.fountain`, so nobody takes one for a draft.

use std::ffi::{OsStr, OsString};
use std::io;

const START: &str = ".~";
const NEW: &str = "new";
const WHOLE: &str = "whole";
const END: &str = "tmp";
/// So much of the name of the script is kept, for people who see the file. With the rest that fits everywhere: some
/// encrypted folders allow 143 bytes.
const SHOWN: usize = 72;

/// The names that belong to one script.
pub struct Names {
    shown: String,
    /// Tells the files of one script from those of another. The start of the name is only for people: some systems spell
    /// it differently from how it was given.
    sum: u32,
}

/// What a name says about its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// It is written under this name, and may be only a piece. When it is whole it has this size and this checksum.
    New(u64, u32),
    /// It was whole when it got this name.
    Whole,
}

impl Names {
    pub fn of(script: &OsStr) -> Self {
        let mut shown = String::new();
        for letter in script.to_string_lossy().chars() {
            if shown.len() + letter.len_utf8() > SHOWN {
                break;
            }
            shown.push(letter);
        }
        Self {
            shown,
            sum: crc32fast::hash(script.as_encoded_bytes()),
        }
    }

    /// A name for a file that is going to have this content.
    pub fn new_with(&self, content: &[u8]) -> io::Result<OsString> {
        let sum = crc32fast::hash(content);
        self.name(&format!("{}-{sum:08x}.{NEW}", content.len()))
    }

    pub fn whole(&self) -> io::Result<OsString> {
        self.name(WHOLE)
    }

    fn name(&self, what: &str) -> io::Result<OsString> {
        let mut random = [0; 4];
        getrandom::fill(&mut random).map_err(|error| io::Error::other(error.to_string()))?;
        let random = u32::from_le_bytes(random);
        let Self { shown, sum } = self;
        Ok(format!("{START}{shown}.{sum:08x}.{random:08x}.{what}.{END}").into())
    }

    /// Nothing if the file does not belong to this script.
    pub fn kind_of(&self, name: &OsStr) -> Option<Kind> {
        let name = name.to_str()?.strip_prefix(START)?;
        let mut parts = name.rsplit('.');
        let mut next = || parts.next();
        let is_ours = next()? == END;
        let kind = match next()? {
            WHOLE => Kind::Whole,
            NEW => {
                let (size, sum) = next()?.split_once('-')?;
                Kind::New(size.parse().ok()?, number_in(sum)?)
            }
            _ => return None,
        };
        number_in(next()?)?;
        (is_ours && number_in(next()?)? == self.sum).then_some(kind)
    }
}

impl Kind {
    /// Whether a file with this name and this content is whole.
    pub fn fits(self, content: &[u8]) -> bool {
        match self {
            Self::Whole => true,
            Self::New(size, sum) => size == content.len() as u64 && sum == crc32fast::hash(content),
        }
    }
}

fn number_in(text: &str) -> Option<u32> {
    let number = u32::from_str_radix(text, 16).ok()?;
    (format!("{number:08x}") == text).then_some(number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_says_whose_it_is_and_whether_the_file_is_whole() {
        let long = "é".repeat(127) + "x";
        for script in [
            "Salt.fountain",
            ".",
            "a.b.new.tmp",
            long.as_str(),
            "\u{202e}\n",
        ] {
            let names = Names::of(script.as_ref());
            let whole = names.whole().unwrap();
            assert_eq!(names.kind_of(&whole), Some(Kind::Whole));
            let new = names.new_with(b"INT. SEA").unwrap();
            let kind = names.kind_of(&new).unwrap();
            assert!(kind.fits(b"INT. SEA"));
            assert!(!kind.fits(b"INT. SE") && !kind.fits(b"INT. SEE") && !kind.fits(b""));
            for name in [whole, new] {
                let name = name.to_str().unwrap();
                assert!(name.len() <= 143 && name.starts_with(".~") && name.ends_with(".tmp"));
                let other = Names::of(format!("{script}.fountain").as_ref());
                assert_eq!(other.kind_of(name.as_ref()), None);
                for spoiled in [&name[1..], &name[..name.len() - 1], &format!("{name}.tmp")] {
                    assert_eq!(names.kind_of(spoiled.as_ref()), None, "{spoiled:?}");
                }
            }
            assert_eq!(names.kind_of(script.as_ref()), None);
        }
        let names = Names::of("Salt.fountain".as_ref());
        assert_ne!(names.whole().unwrap(), names.whole().unwrap());
        // Four bytes with the checksum of none.
        let nothing = names.kind_of(&names.new_with(b"").unwrap()).unwrap();
        assert!(nothing.fits(b"") && !nothing.fits(b"\x9d\x0a\xd9\x6d"));
    }
}
