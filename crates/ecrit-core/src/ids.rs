// SPDX-License-Identifier: GPL-3.0-or-later
//! Random 128-bit names for paragraphs, parts and sessions.

use std::fmt;
use std::str::FromStr;

/// Text that is not 32 lowercase hexadecimal characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadId;

impl fmt::Display for BadId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("An ID must be 32 lowercase hexadecimal characters.")
    }
}

impl std::error::Error for BadId {}

fn random_number() -> u128 {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).expect("the operating system must supply random numbers");
    u128::from_le_bytes(bytes)
}

/// Each ID has exactly one text form, so capitals, signs and spaces are refused.
fn parse(text: &str) -> Result<u128, BadId> {
    let well_formed =
        text.len() == 32 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if !well_formed {
        return Err(BadId);
    }
    u128::from_str_radix(text, 16).map_err(|_| BadId)
}

macro_rules! id_type {
    ($(#[$about:meta])* $name:ident) => {
        $(#[$about])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(u128);

        impl $name {
            pub fn random() -> Self {
                Self(random_number())
            }

            pub const fn from_u128(number: u128) -> Self {
                Self(number)
            }

            pub const fn as_u128(self) -> u128 {
                self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{:032x}", self.0)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($name), "({:032x})"), self.0)
            }
        }

        impl FromStr for $name {
            type Err = BadId;

            fn from_str(text: &str) -> Result<Self, BadId> {
                parse(text).map(Self)
            }
        }
    };
}

id_type!(
    /// Names one paragraph for as long as the project exists.
    ParaId
);
id_type!(
    /// Names one part of a project, such as a draft of the script.
    PartId
);
id_type!(
    /// Names one run of the app on one project.
    SessionId
);
