// SPDX-License-Identifier: GPL-3.0-or-later
//! Looks for words in every file of a history.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;

use super::{left_behind, names};

/// The words of a list that are in any file of a folder, with the names of the files. It looks at the
/// bytes, into everything that is packed, and at all that SQLite finds.
pub fn found(folder: &Path, words: &[String]) -> BTreeSet<(String, String)> {
    let mut found = BTreeSet::new();
    let copy = left_behind(folder);
    for name in names(folder) {
        let bytes = std::fs::read(folder.join(&name)).unwrap();
        let mut texts = unpacked(&bytes);
        texts.push(bytes);
        if name.ends_with(".db") {
            texts.extend(values(&copy.path().join(&name)));
        }
        let texts: Vec<_> = texts
            .iter()
            .map(|text| String::from_utf8_lossy(text))
            .collect();
        for word in words {
            if texts.iter().any(|text| text.contains(word)) {
                found.insert((name.clone(), word.clone()));
            }
        }
    }
    found
}

/// Everything that is packed somewhere in some bytes, as far as it can be read.
fn unpacked(bytes: &[u8]) -> Vec<Vec<u8>> {
    let start = [0x28, 0xb5, 0x2f, 0xfd];
    let starts = (0..bytes.len()).filter(|at| bytes[*at..].starts_with(&start));
    let unpack = |at: usize| {
        let mut out = vec![];
        let mut decoder = zstd::Decoder::new(&bytes[at..]).unwrap();
        let mut buffer = [0; 512];
        while let Ok(count @ 1..) = decoder.read(&mut buffer) {
            out.extend_from_slice(&buffer[..count]);
        }
        out
    };
    starts.map(unpack).collect()
}

/// Every value in every table, and what is packed in it.
fn values(path: &Path) -> Vec<Vec<u8>> {
    let conn = rusqlite::Connection::open(path).unwrap();
    let mut values = vec![];
    for table in [
        "meta", "sessions", "records", "packs", "points", "copies", "files",
    ] {
        let mut query = conn.prepare(&format!("SELECT * FROM {table}")).unwrap();
        let count = query.column_count();
        let mut rows = query.query([]).unwrap();
        while let Some(row) = rows.next().unwrap() {
            for n in 0..count {
                if let rusqlite::types::Value::Blob(blob) = row.get(n).unwrap() {
                    values.extend(unpacked(&blob));
                } else if let rusqlite::types::Value::Text(text) = row.get(n).unwrap() {
                    values.push(text.into_bytes());
                }
            }
        }
    }
    values
}
