// SPDX-License-Identifier: GPL-3.0-or-later
//! Combines two title pages key by key, by the rules for paragraphs. A title page has no place for notes, so
//! the other version of a key stands in one at the top of the script.

use std::cmp::Ordering;

use super::findings::{By, Finding};
use super::likeness::{OTHER_VERSION, is_other_version};
use super::new_ids::{Taken, made_for};
use super::texts::{plain, squeezed};
use super::{Combination, Version};
use crate::fountain::{TitleBlock, TitlePage, title_blocks, title_page_of};
use crate::ids::ParaId;
use crate::paragraph::{ParaKind, Paragraph};

#[derive(Debug, Default)]
pub(super) struct Titles {
    pub title_page: TitlePage,
    /// The keys that changed, and what the other version says if there are two.
    changes: Vec<(String, By, Option<String>)>,
}

/// A key and which of several equal ones it is.
type Key = (String, usize);

struct Page(Vec<(Key, TitleBlock)>);

impl Page {
    fn new(page: &TitlePage) -> Self {
        let mut keys: Vec<Key> = vec![];
        let blocks = title_blocks(page).into_iter().map(|block| {
            let name = plain(&block.key).to_lowercase();
            let count = keys.iter().filter(|(other, _)| *other == name).count();
            keys.push((name.clone(), count));
            ((name, count), block)
        });
        Self(blocks.collect())
    }

    fn get(&self, key: &Key) -> Option<&TitleBlock> {
        let mut blocks = self.0.iter();
        blocks
            .find(|(other, _)| other == key)
            .map(|(_, block)| block)
    }
}

pub(super) fn combine(shared: Option<&TitlePage>, versions: [&Version; 2]) -> Titles {
    let pages = versions.map(|version| &version.title_page);
    // Which page goes first follows from its words alone.
    let [one, other] = pages;
    let order = other.text.len().cmp(&one.text.len());
    let is_swapped = order.then_with(|| one.text.cmp(&other.text)) == Ordering::Greater;
    let by = |side: usize| {
        if (side == 1) == is_swapped {
            By::One
        } else {
            By::Other
        }
    };
    let pages = if is_swapped { [other, one] } else { pages };
    let old = shared.map(Page::new);
    let sides = pages.map(Page::new);

    let mut blocks = vec![];
    let mut changes = vec![];
    for (key, _) in keys_in_order(&sides) {
        let was = old.as_ref().and_then(|old| old.get(&key));
        let now = [0, 1].map(|side| sides[side].get(&key));
        let says = |block: Option<&TitleBlock>| block.map(|block| plain(&block.values.join("\n")));
        let is_changed = now.map(|now| says(now) != says(was));
        let name = now[0].or(now[1]).map_or("", |block| &block.key).to_owned();
        let mut add = |side: usize| blocks.extend(now[side].map(|block| block.text.clone()));
        match is_changed {
            [false, false] => add(0),
            // Without a shared version a key that only one side has was not removed on the other.
            _ if says(now[0]) == says(now[1]) => {
                add(0);
                changes.push((name, By::Both, None));
            }
            [true, false] if old.is_some() || now[0].is_some() => {
                add(0);
                changes.push((name, by(0), None));
            }
            [false, true] if old.is_some() || now[1].is_some() => {
                add(1);
                changes.push((name, by(1), None));
            }
            _ => match now {
                [Some(_), Some(other)] => {
                    add(0);
                    let text = other.text.trim().to_owned();
                    changes.push((name, By::Both, Some(text)));
                }
                // Removed on one side and changed on the other. It stays.
                [first, _] => add(usize::from(first.is_none())),
            },
        }
    }
    let text = blocks.join("\n");
    let same = pages
        .into_iter()
        .find(|page| plain_page(page) == plain(&text));
    let title_page = same.cloned().unwrap_or_else(|| title_page_of(&text));
    if title_blocks(&title_page).len() == blocks.len() {
        return Titles {
            title_page,
            changes,
        };
    }
    // Its first key would not be taken for that of a title page any more. Then one of the two stands.
    let other = pages[1].text.trim();
    let is_other = !other.is_empty() && plain_page(pages[0]) != plain_page(pages[1]);
    Titles {
        title_page: pages[0].clone(),
        changes: is_other
            .then(|| (String::new(), By::Both, Some(other.to_owned())))
            .into_iter()
            .collect(),
    }
}

fn plain_page(page: &TitlePage) -> String {
    plain(&page.text)
}

/// The keys of the first side, and those of the second behind the ones that they follow there.
fn keys_in_order(sides: &[Page; 2]) -> Vec<(Key, usize)> {
    let mut keys: Vec<(Key, usize)> = sides[0].0.iter().map(|(key, _)| (key.clone(), 0)).collect();
    let mut above = 0;
    for (key, _) in &sides[1].0 {
        match keys.iter().position(|(other, _)| other == key) {
            Some(place) => above = place + 1,
            None => {
                keys.insert(above, (key.clone(), 1));
                above += 1;
            }
        }
    }
    keys
}

/// Puts the other versions of keys at the top of the script, and what changed among the findings.
pub(super) fn add_notes(
    titles: &Titles,
    combination: &mut Combination,
    sides: &[Vec<Paragraph>; 2],
) {
    let paras = combination.paras.iter().chain(sides.iter().flatten());
    let mut taken: Taken = paras.map(|para| para.id).collect();
    let mut findings = vec![];
    let mut notes = vec![];
    for (key, by, other) in &titles.changes {
        let note = other.as_ref().map(|text| {
            let text = OTHER_VERSION.to_owned() + text;
            let is_it = |para: &&Paragraph| {
                is_other_version(para) && squeezed(&para.text) == squeezed(&text)
            };
            if let Some(note) = combination.paras.iter().find(is_it) {
                return note.id;
            }
            let id = taken.give(made_for(ParaId::from_u128(0), &text));
            let kind = ParaKind::Note;
            notes.push(Paragraph { id, kind, text });
            id
        });
        let (key, by) = (key.clone(), *by);
        findings.push(Finding::TitlePage { key, by, note });
    }
    let count = notes.len();
    combination.paras.splice(0..0, notes);
    combination.rows_in_one.splice(0..0, vec![None; count]);
    combination.findings.splice(0..0, findings);
}
