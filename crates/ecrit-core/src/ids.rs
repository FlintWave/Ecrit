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
    let digits: &[u8; 32] = text.as_bytes().try_into().map_err(|_| BadId)?;
    // Several come with every letter that is typed. This takes a fraction of the time of `from_str_radix`.
    digits.iter().try_fold(0, |number, digit| {
        let value = match digit {
            b'0'..=b'9' => digit - b'0',
            b'a'..=b'f' => digit - b'a' + 10,
            _ => return Err(BadId),
        };
        Ok(number << 4 | u128::from(value))
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_has_one_text_form() {
        let ids = [0, 1, 0xf << 124, u128::MAX, 0x0123_4567_89ab_cdef << 60];
        for id in ids.map(PartId::from_u128) {
            assert_eq!(id.to_string().parse(), Ok(id));
        }
        let good = "0123456789abcdef0123456789abcdef";
        assert_eq!(good.parse::<ParaId>().unwrap().to_string(), good);
        for bad in ["A", "+", " ", "g", "/", ":", "`", "é", ""] {
            assert_eq!((good[..31].to_owned() + bad).parse::<ParaId>(), Err(BadId));
            assert_eq!((bad.to_owned() + &good[1..]).parse::<ParaId>(), Err(BadId));
        }
        assert_eq!((good.to_owned() + "0").parse::<ParaId>(), Err(BadId));
    }
}
