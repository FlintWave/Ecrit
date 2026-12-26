// SPDX-License-Identifier: GPL-3.0-or-later
//! What came to light about a history. The file remembers it until the app has shown it to the writer, so an
//! app that is killed in between tells it the next time.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ecrit_core::PartId;
use serde::{Deserialize, Serialize};

use super::Fault;
use super::database::{Database, about, damaged};
use super::numbers::Numbers;

/// Something in the file is damaged, and this is all that is known about it.
pub(super) const SPOILED: &str = "Something in it is not what was written.";

/// There are different edits under the same number in two files, so one of them is of another history.
pub(super) const OTHERS: &str = "Another history was in the folder. All files were kept.";

/// What was wrong is told in so many letters at most. The file may come from someone else.
const LETTERS: usize = 500;

/// What was found on opening, and since, that the writer or the app may have to know. All of it but the last
/// two is told at every opening until [`Keeper::acknowledge`](super::keeper::Keeper::acknowledge).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Findings {
    /// The file was damaged. It was set aside, and all that could be read was taken over.
    pub damaged: Option<String>,
    /// Edits that were in the history once and are gone.
    pub lost: Numbers,
    /// The rows about script files that are gone.
    pub lost_files: Numbers,
    /// The points and full copies that are gone.
    pub lost_copies: LostCopies,
    /// The parts of the project that are older than they were in the end, because edits in them are lost, and those
    /// of which nothing is left. The project went on without what is missing.
    pub older: BTreeSet<PartId>,
    pub missing: BTreeSet<PartId>,
    /// The note of how far everything was flushed is missing or damaged. So nobody knows whether something
    /// is missing at the end.
    pub is_mark_lost: bool,
    /// Erasing had been interrupted.
    pub erasing: Option<Erasing>,
    /// Files that should have been removed and could not be. It is tried again at every opening.
    pub left: Vec<PathBuf>,
    /// Not all could be taken over from the file that was set aside, for this reason. It is tried again at
    /// the next opening, and by [`History::take_over_some`](super::open::History::take_over_some).
    pub unfinished: Option<Fault>,
}

/// The points and full copies of documents that are gone, by the edits after which they were. The project can still be read
/// if there is an earlier point and the edits since. If not, nothing leads to it any more.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LostCopies {
    pub points: Numbers,
    /// Those of them where the history began anew. Every document had a copy there.
    pub starts: Numbers,
    /// The copies of each document. If nobody knows when one was made, it is the point that lists it.
    pub copies: BTreeMap<PartId, Numbers>,
    /// Copies of which nobody knows the document.
    pub unknown: Numbers,
}

impl LostCopies {
    /// Adds the copy of a document that was made after an edit.
    pub(super) fn add_copy(&mut self, part: Option<PartId>, after: u64) {
        let copies = match part {
            Some(part) => self.copies.entry(part).or_default(),
            None => &mut self.unknown,
        };
        copies.add(after, after);
    }

    pub fn add_all(&mut self, others: &Self) {
        self.points.add_all(&others.points);
        self.starts.add_all(&others.starts);
        self.unknown.add_all(&others.unknown);
        for (part, copies) in &others.copies {
            self.copies.entry(*part).or_default().add_all(copies);
        }
    }

    /// The same with a change of each list. Of a document that has none left, nothing stays.
    fn each(&self, change: impl Fn(Option<PartId>, &Numbers) -> Numbers) -> Self {
        let copies = self.copies.iter();
        let copies = copies.map(|(part, copies)| (*part, change(Some(*part), copies)));
        Self {
            points: change(None, &self.points),
            starts: change(None, &self.starts),
            copies: copies.filter(|(_, copies)| !copies.is_empty()).collect(),
            unknown: change(None, &self.unknown),
        }
    }

    /// Those that are in here and not in the others.
    pub fn without(&self, others: &Self) -> Self {
        let left = self.each(|part, copies| {
            let known = part.and_then(|part| others.copies.get(&part));
            known.map_or_else(|| copies.clone(), |known| copies.without(known))
        });
        Self {
            points: self.points.without(&others.points),
            starts: self.starts.without(&others.starts),
            unknown: self.unknown.without(&others.unknown),
            ..left
        }
    }

    /// Those that were made after a later edit than this one.
    pub(super) fn after(&self, number: u64) -> Self {
        self.each(|_, copies| copies.after(number))
    }

    /// Whether a copy of a document is gone, or may be, that was made after one of these edits.
    pub(super) fn may_hold(&self, part: PartId, first: u64, last: u64) -> bool {
        let copies = self.copies.get(&part);
        copies.is_some_and(|copies| copies.holds_any(first, last))
            || self.unknown.holds_any(first, last)
    }

    /// Whether anything is gone that was made after one of these edits.
    pub fn holds_any(&self, first: u64, last: u64) -> bool {
        let copies = self.copies.values();
        let mut all = copies.chain([&self.points, &self.unknown]);
        all.any(|numbers| numbers.holds_any(first, last))
    }

    pub fn is_empty(&self) -> bool {
        self.count() == 0 && self.starts.is_empty()
    }

    pub fn count(&self) -> u64 {
        let copies: u64 = self.copies.values().map(Numbers::count).sum();
        self.points.count() + copies + self.unknown.count()
    }

    pub(super) fn to_text(&self) -> String {
        // There is nothing in it that could not be written.
        serde_json::to_string(&WrittenCopies::of(self)).unwrap_or_default()
    }

    pub(super) fn from_text(text: &str) -> Option<Self> {
        // A list would do as well for the reader of JSON.
        let text = text.starts_with('{').then_some(text)?;
        serde_json::from_str::<WrittenCopies>(text).ok()?.read()
    }
}

/// Lost copies as they stand in the file. What is not there is not known to be lost.
#[derive(Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct WrittenCopies {
    #[serde(skip_serializing_if = "String::is_empty")]
    points: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    starts: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    copies: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    unknown: String,
}

impl WrittenCopies {
    fn of(lost: &LostCopies) -> Self {
        let copies = lost.copies.iter();
        Self {
            points: lost.points.to_string(),
            starts: lost.starts.to_string(),
            copies: copies
                .map(|(part, copies)| (part.to_string(), copies.to_string()))
                .collect(),
            unknown: lost.unknown.to_string(),
        }
    }

    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn read(self) -> Option<LostCopies> {
        let copies = self.copies.into_iter();
        let copies = copies.map(|(part, copies)| Some((part.parse().ok()?, copies.parse().ok()?)));
        Some(LostCopies {
            points: self.points.parse().ok()?,
            starts: self.starts.parse().ok()?,
            copies: copies.collect::<Option<_>>()?,
            unknown: self.unknown.parse().ok()?,
        })
    }
}

/// What became of erasing that was interrupted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Erasing {
    /// It has been finished now, as far as the files could be removed.
    Finished,
    /// Nothing was erased, and nothing has changed.
    NotDone,
}

/// Findings as they stand in the file. What is not there was not found.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Written {
    #[serde(skip_serializing_if = "Option::is_none")]
    damaged: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    lost: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    lost_files: String,
    #[serde(skip_serializing_if = "WrittenCopies::is_empty")]
    lost_copies: WrittenCopies,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    older: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    missing: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    is_end_unknown: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    erasing: Option<Erasing>,
}

impl Findings {
    /// Adds what came to light later. The same thing found twice is one.
    pub(super) fn add(&mut self, later: Self) {
        // It says nothing beside a text that says what is wrong.
        let is_less =
            |one: &str, than: &str| one == SPOILED && than != OTHERS || than.contains(one);
        self.damaged = match (self.damaged.take(), later.damaged) {
            (Some(known), Some(new)) if is_less(&new, &known) => Some(known),
            (Some(known), Some(new)) if is_less(&known, &new) => Some(new),
            (Some(known), Some(new)) => Some(format!("{known} {new}")),
            (known, new) => known.or(new),
        };
        self.lost.add_all(&later.lost);
        self.lost_files.add_all(&later.lost_files);
        self.lost_copies.add_all(&later.lost_copies);
        self.older.extend(later.older);
        self.missing.extend(later.missing);
        self.is_mark_lost |= later.is_mark_lost;
        self.erasing = later.erasing.or(self.erasing);
        self.left.extend(later.left);
        self.left.sort_unstable();
        self.left.dedup();
    }

    /// With what was found when the same history had to be repaired after that.
    pub(super) fn and(mut self, later: Self) -> Self {
        self.unfinished = later.unfinished.clone();
        self.add(later);
        self
    }

    /// What is left to tell when so much has been shown. What was found in between is.
    pub(super) fn without(self, shown: &Self) -> Self {
        Self {
            damaged: self
                .damaged
                .filter(|now| Some(now) != shown.damaged.as_ref()),
            lost: self.lost.without(&shown.lost),
            lost_files: self.lost_files.without(&shown.lost_files),
            lost_copies: self.lost_copies.without(&shown.lost_copies),
            older: &self.older - &shown.older,
            missing: &self.missing - &shown.missing,
            is_mark_lost: self.is_mark_lost && !shown.is_mark_lost,
            erasing: self.erasing.filter(|now| Some(*now) != shown.erasing),
            left: (self.left.into_iter())
                .filter(|path| !shown.left.contains(path))
                .collect(),
            // That is over when everything has come over, and not when it was shown.
            unfinished: self.unfinished,
        }
    }

    /// Whether anything is missing that was in the history once.
    pub(super) fn is_missing_something(&self) -> bool {
        !(self.lost.is_empty() && self.lost_files.is_empty() && self.lost_copies.is_empty())
    }

    /// Whether there is nothing in the others that a file which has these would not tell.
    pub(super) fn is_all_of(&self, others: &Self) -> bool {
        self.to_text() == others.to_text()
    }

    fn to_text(&self) -> String {
        let damaged = self.damaged.as_deref();
        let written = Written {
            damaged: damaged.map(|what| what.chars().take(LETTERS).collect()),
            lost: self.lost.to_string(),
            lost_files: self.lost_files.to_string(),
            lost_copies: WrittenCopies::of(&self.lost_copies),
            older: self.older.iter().map(PartId::to_string).collect(),
            missing: self.missing.iter().map(PartId::to_string).collect(),
            is_end_unknown: self.is_mark_lost,
            erasing: self.erasing,
        };
        // There is nothing in it that could not be written.
        serde_json::to_string(&written).unwrap_or_default()
    }

    fn from_text(text: &str) -> Option<Self> {
        // A list would do as well for the reader of JSON.
        let text = text.starts_with('{').then_some(text)?;
        let written: Written = serde_json::from_str(text).ok()?;
        let damaged = written.damaged;
        let parts = |parts: Vec<String>| {
            let parts = parts.iter().map(|part| part.parse().ok());
            parts.collect::<Option<BTreeSet<PartId>>>()
        };
        Some(Self {
            damaged: damaged.map(|what| what.chars().take(LETTERS).collect()),
            lost: written.lost.parse().ok()?,
            lost_files: written.lost_files.parse().ok()?,
            lost_copies: written.lost_copies.read()?,
            older: parts(written.older)?,
            missing: parts(written.missing)?,
            is_mark_lost: written.is_end_unknown,
            erasing: written.erasing,
            ..Self::default()
        })
    }
}

impl Database {
    /// What the app has not shown yet.
    pub fn found(&self) -> Result<Findings, Fault> {
        let found = self.meta(about::FOUND)?;
        let found = found.map(|text| Findings::from_text(&text));
        let found = found.map(|found| found.ok_or_else(|| damaged("The findings are damaged.")));
        Ok(found.transpose()?.unwrap_or_default())
    }

    /// Takes the place of what the app has not shown yet.
    pub fn set_found(&mut self, found: &Findings) -> Result<(), Fault> {
        let text = found.to_text();
        if text == Findings::default().to_text() {
            return self.remove_meta(about::FOUND);
        }
        self.set_meta(about::FOUND, &text)
    }

    pub(super) fn add_found(&mut self, new: &Findings) -> Result<(), Fault> {
        let known = self.found()?;
        let mut all = known.clone();
        all.add(new.clone());
        if all == known {
            return Ok(());
        }
        self.set_found(&all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(damaged: &str, lost: &str) -> Findings {
        Findings {
            damaged: Some(damaged.to_owned()),
            lost: lost.parse().unwrap(),
            ..Findings::default()
        }
    }

    #[test]
    fn what_is_written_comes_back() {
        let all = Findings {
            lost_files: "4-4".parse().unwrap(),
            lost_copies: LostCopies {
                points: "0-0 7-7".parse().unwrap(),
                starts: "0-0".parse().unwrap(),
                copies: [(PartId::from_u128(3), "0-0 7-7".parse().unwrap())].into(),
                unknown: "9-9".parse().unwrap(),
            },
            older: [PartId::from_u128(3), PartId::from_u128(5)].into(),
            missing: [PartId::from_u128(4)].into(),
            is_mark_lost: true,
            erasing: Some(Erasing::NotDone),
            ..found("A row is damaged.", "12-15 700-700")
        };
        for findings in [Findings::default(), found("A", "1-1"), all.clone()] {
            assert_eq!(Findings::from_text(&findings.to_text()), Some(findings));
        }
        let described = include_str!("../../FORMAT.md");
        assert!(described.contains(&format!("`{}`", all.to_text())));
        let wrong_part = r#"{"older":["draft"]}"#;
        for wrong in [
            "",
            "[]",
            r#"{"lost":"5-1"}"#,
            r#"{"lost_copies":"5-5"}"#,
            r#"{"lost_copies":{"copies":{"draft":"5-5"}}}"#,
            r#"{"erasing":"maybe"}"#,
            wrong_part,
        ] {
            assert_eq!(Findings::from_text(wrong), None, "{wrong}");
        }
        let long = found(&"é".repeat(LETTERS + 1), "");
        let read = Findings::from_text(&long.to_text()).unwrap();
        assert_eq!(read.damaged, Some("é".repeat(LETTERS)));
    }

    #[test]
    fn a_lost_copy_is_of_one_document() {
        let [one, two] = [1, 2].map(PartId::from_u128);
        let mut lost = LostCopies::default();
        assert!(lost.is_empty() && !lost.holds_any(0, u64::MAX));
        lost.add_copy(Some(one), 5);
        lost.points.add(8, 8);
        assert!(lost.may_hold(one, 5, 5) && !lost.may_hold(one, 6, 9));
        assert!(!lost.may_hold(two, 0, 9));
        assert!(lost.holds_any(8, 8) && lost.holds_any(5, 5) && !lost.holds_any(6, 7));
        let known = lost.clone();
        lost.add_copy(None, 6);
        assert!(lost.may_hold(two, 6, 6) && lost.may_hold(one, 6, 9));
        lost.add_copy(Some(two), 5);
        assert_eq!((lost.count(), known.count()), (4, 2));
        let new = lost.without(&known);
        assert_eq!(new.copies.keys().collect::<Vec<_>>(), [&two]);
        assert!(new.points.is_empty() && new.unknown.holds(6));
        assert_eq!(known.without(&lost), LostCopies::default());
        let later = lost.after(5);
        assert!(later.copies.is_empty() && later.unknown.holds(6) && later.points.holds(8));
        let mut all = known.clone();
        all.add_all(&new);
        assert_eq!(all, lost);
        assert_eq!(LostCopies::from_text(&all.to_text()), Some(all));
    }

    /// Something can come to light between showing the findings and saying so.
    #[test]
    fn only_what_was_shown_is_not_told_again() {
        let shown = found("One.", "1-5");
        let mut now = shown.clone();
        assert_eq!(now.clone().without(&shown), Findings::default());
        now.add(found("One.", "4-9"));
        assert_eq!(now.damaged.as_deref(), Some("One."));
        now.add(found(SPOILED, ""));
        assert_eq!(now.damaged.as_deref(), Some("One."));
        now.add(found("Two.", "20-20"));
        assert_eq!(now.damaged.as_deref(), Some("One. Two."));
        let rest = now.without(&shown);
        assert_eq!(rest, found("One. Two.", "6-9 20-20"));

        let [one, two] = [1, 2].map(PartId::from_u128);
        let mut now = Findings {
            older: [one].into(),
            ..Findings::default()
        };
        let shown = now.clone();
        now.add(Findings {
            older: [two].into(),
            missing: [one].into(),
            ..Findings::default()
        });
        let rest = now.without(&shown);
        assert_eq!((rest.older, rest.missing), ([two].into(), [one].into()));
    }
}
