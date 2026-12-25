// SPDX-License-Identifier: GPL-3.0-or-later
//! Takes in what changed elsewhere.
//!
//! A script file changes behind the app's back: in another program, through a cloud folder, on the
//! writer's other computer. A file has no paragraph IDs, so [`match_paras`] first finds out which
//! paragraph is which.
#![allow(dead_code)]

mod likeness;
mod matching;
mod script;

use std::borrow::Borrow;
use std::sync::atomic::{AtomicBool, Ordering};

pub use matching::Matches;

use crate::paragraph::Paragraph;

/// The work was stopped from outside, and there is no result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stopped;

/// Asked now and then whether to go on.
#[derive(Clone, Copy, Debug)]
struct Stop<'a>(&'a AtomicBool);

impl Stop<'_> {
    fn check(self) -> Result<(), Stopped> {
        if self.0.load(Ordering::Relaxed) {
            Err(Stopped)
        } else {
            Ok(())
        }
    }
}

/// Finds out which paragraphs of a script are which paragraphs of an older one, by their words and where
/// they stand. When in doubt a paragraph is taken for a new one.
///
/// Setting `stop` to true ends the work soon after.
pub fn match_paras(
    old: &[impl Borrow<Paragraph>],
    new: &[impl Borrow<Paragraph>],
    stop: &AtomicBool,
) -> Result<Matches, Stopped> {
    let old: Vec<&Paragraph> = old.iter().map(Borrow::borrow).collect();
    let new: Vec<&Paragraph> = new.iter().map(Borrow::borrow).collect();
    matching::find(&old, &new, &[], false, Stop(stop))
}
