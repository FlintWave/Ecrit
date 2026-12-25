// SPDX-License-Identifier: GPL-3.0-or-later
//! Helpers shared by the tests of the store. The random writer comes from the tests of the core.
#![allow(dead_code)]

#[path = "../../../ecrit-core/tests/common/mod.rs"]
pub mod core;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// A folder of its own for one test, which is gone afterwards.
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let base = std::env::var_os("ECRIT_TEST_DISK").map(PathBuf::from);
        let base = base.unwrap_or_else(std::env::temp_dir);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = base.join(format!("ecrit-{name}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// How many times more than usual, for long series by hand.
pub fn times() -> u64 {
    let times = std::env::var("ECRIT_TIMES").ok();
    times.and_then(|times| times.parse().ok()).unwrap_or(1)
}
