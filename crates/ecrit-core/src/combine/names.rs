// SPDX-License-Identifier: GPL-3.0-or-later
//! Finds words that one version replaced throughout, as when a character gets another name.

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};

use super::texts::{plain, tokens};
use crate::paragraph::{ParaKind, Paragraph};

/// A word that was replaced only once may have been changed by hand.
const LEAST_REPLACED: usize = 2;
/// Longer paragraphs are not searched for names word by word.
const MOST_PAIRS: usize = 250_000;

/// The new word for each old one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct NewNames(BTreeMap<String, String>);

impl NewNames {
    /// `pairs` are the paragraphs that are the same one in both versions, the old one first, and `old` is
    /// the whole old version.
    pub fn find<'a>(
        old: &'a [Paragraph],
        pairs: impl Iterator<Item = (&'a Paragraph, &'a Paragraph)> + Clone,
    ) -> Self {
        let mut replaced: BTreeMap<(&str, &str), usize> = BTreeMap::new();
        for (old, new) in pairs.clone().filter(|(old, new)| old.text != new.text) {
            for (old, new) in replaced_words(&tokens(&old.text), &tokens(&new.text)) {
                *replaced.entry((old, new)).or_default() += 1;
            }
        }
        replaced.retain(|(old, new), _| may_be_name(old) && may_be_name(new));
        // "ANNA" over her speeches and "Anna" in the text are one name.
        let mut in_any_letters: HashMap<[String; 2], usize> = HashMap::new();
        let small = |old: &str, new: &str| [old.to_lowercase(), new.to_lowercase()];
        for ((old, new), times) in &replaced {
            *in_any_letters.entry(small(old, new)).or_default() += times;
        }
        replaced.retain(|(old, new), _| in_any_letters[&small(old, new)] >= LEAST_REPLACED);
        if replaced.is_empty() {
            return Self::default();
        }
        // New lines say nothing: they may come from somebody who still used the old name.
        let in_old = count_words(old);
        let still_there = count_words(pairs.clone().map(|(old, _)| old));
        let in_new = count_words(pairs.map(|(_, new)| new));
        let count = |words: &HashMap<&str, usize>, word| words.get(word).copied().unwrap_or(0);
        let mut replaced: Vec<_> = replaced.into_iter().collect();
        replaced.sort_unstable_by_key(|(words, times)| (Reverse(*times), *words));
        let mut names = Self::default();
        for ((old, new), times) in replaced {
            // The old word is gone nearly everywhere, and the new one was not there before.
            let was = count(&still_there, old);
            let is_everywhere = times * 2 >= was && count(&in_new, old) * 5 <= was;
            if is_everywhere && count(&in_old, new) == 0 && !names.0.contains_key(old) {
                names.0.insert(old.to_owned(), new.to_owned());
            }
        }
        names
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The old and the new names, in the order of the alphabet.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(old, new)| (old.as_str(), new.as_str()))
    }

    pub fn get(&self, old: &str) -> Option<&str> {
        self.0.get(old).map(String::as_str)
    }

    /// The text with the new names in it.
    pub fn put_into<'a>(&self, text: &'a str) -> Cow<'a, str> {
        if self.is_empty() {
            return Cow::Borrowed(text);
        }
        let words = tokens(text).into_iter();
        Cow::Owned(words.map(|word| self.get(word).unwrap_or(word)).collect())
    }

    /// Whether a text is the old one with new names and nothing else.
    pub fn are_all_that_changed(&self, old: &str, new: &str) -> bool {
        !self.is_empty() && old != new && plain(&self.put_into(old)) == plain(new)
    }
}

impl FromIterator<(String, String)> for NewNames {
    fn from_iter<T: IntoIterator<Item = (String, String)>>(names: T) -> Self {
        Self(names.into_iter().collect())
    }
}

/// The words that stand where another one stood, between words that are still the same.
fn replaced_words<'a>(old: &[&'a str], new: &[&'a str]) -> Vec<(&'a str, &'a str)> {
    if old.len().saturating_mul(new.len()) > MOST_PAIRS {
        return vec![];
    }
    // How many words the rests from two places on have in common.
    let width = new.len() + 1;
    let mut common = vec![0_u16; width * (old.len() + 1)];
    for a in (0..old.len()).rev() {
        for b in (0..new.len()).rev() {
            common[a * width + b] = if old[a] == new[b] {
                common[(a + 1) * width + b + 1] + 1
            } else {
                common[(a + 1) * width + b].max(common[a * width + b + 1])
            };
        }
    }
    let mut replaced = vec![];
    let (mut a, mut b) = (0, 0);
    let (mut gone, mut come) = (vec![], vec![]);
    loop {
        let is_end = a == old.len() || b == new.len();
        if is_end || old[a] == new[b] {
            if is_end {
                gone.extend(&old[a..]);
                come.extend(&new[b..]);
            }
            if gone.len() == come.len() {
                replaced.extend(gone.drain(..).zip(come.drain(..)));
            }
            (gone, come) = (vec![], vec![]);
            if is_end {
                return replaced;
            }
            (a, b) = (a + 1, b + 1);
        } else if common[(a + 1) * width + b] >= common[a * width + b + 1] {
            gone.push(old[a]);
            a += 1;
        } else {
            come.push(new[b]);
            b += 1;
        }
    }
}

/// In writings that have no capitals every word may be a name.
fn may_be_name(word: &str) -> bool {
    word.chars().nth(1).is_some()
        && word.chars().all(char::is_alphanumeric)
        && word.chars().any(char::is_alphabetic)
        && !word.starts_with(char::is_lowercase)
}

/// Notes are left out. One may hold the old name because two versions were combined before.
fn count_words<'a>(paras: impl IntoIterator<Item = &'a Paragraph>) -> HashMap<&'a str, usize> {
    let mut count = HashMap::new();
    let shown = paras.into_iter().filter(|para| para.kind != ParaKind::Note);
    for word in shown.flat_map(|para| tokens(&para.text)) {
        *count.entry(word).or_default() += 1;
    }
    count
}
