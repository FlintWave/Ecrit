// SPDX-License-Identifier: GPL-3.0-or-later
//! Combines two title pages field by field, by the rules for paragraphs. A title page has no place for
//! notes, so the other version of a field stands in one at the top of the script.
//!
//! Écrit's own fields are in no file. They are neither combined nor changed, and nothing is said of them.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use super::findings::{By, Finding};
use super::likeness::{OTHER_VERSION, is_other_version};
use super::new_ids::{Taken, made_for};
use super::order::out_of_order;
use super::texts::{plain, squeezed};
use crate::command::Command;
use crate::fields::{Field, FieldChange, Fields};
use crate::ids::{ParaId, PartId};
use crate::paragraph::{ParaKind, Paragraph};

/// A version of the title page.
#[derive(Clone, Copy)]
pub(super) struct TitleOf<'a> {
    pub fields: &'a Fields,
    /// The script below it, whose notes tell what was combined before.
    pub paras: &'a [Paragraph],
}

#[derive(Debug, Default)]
pub(super) struct Titles {
    /// The combined title page.
    pub fields: Fields,
    /// The fields that changed, and what the note says if there are two versions.
    changes: Vec<(String, By, Option<String>)>,
}

/// The fields of one version by their names, in which capitals make no difference.
struct Page<'a> {
    fields: Vec<&'a Field>,
    rows: HashMap<String, usize>,
}

impl<'a> Page<'a> {
    fn new(fields: &'a Fields) -> Self {
        let fields: Vec<&Field> = shown(fields).collect();
        let rows = fields.iter().enumerate();
        Self {
            rows: rows.map(|(row, field)| (name_of(field), row)).collect(),
            fields,
        }
    }

    fn row(&self, name: &str) -> Option<usize> {
        self.rows.get(name).copied()
    }

    fn get(&self, name: &str) -> Option<&'a Field> {
        self.row(name).map(|row| self.fields[row])
    }

    fn size(&self) -> usize {
        let sizes = self.fields.iter();
        sizes
            .map(|field| field.name.len() + field.text.len())
            .sum::<usize>()
    }

    /// Whether the fields that are on all three pages have another order here.
    fn is_reordered(&self, old: &Self, other: &Self) -> bool {
        let names = self.fields.iter().map(|field| name_of(field));
        let names = names.filter(|name| other.row(name).is_some());
        !names.filter_map(|name| old.row(&name)).is_sorted()
    }
}

/// All but Écrit's own.
fn shown(fields: &Fields) -> impl Iterator<Item = &Field> {
    fields.as_slice().iter().filter(|field| !field.is_own())
}

fn name_of(field: &Field) -> String {
    field.name.to_ascii_lowercase()
}

/// What the note says that keeps a field.
fn note_of(field: &Field) -> String {
    let is_long = field.text.contains('\n');
    let apart = if is_long { '\n' } else { ' ' };
    format!("{OTHER_VERSION}{}:{apart}{}", field.name, field.text)
}

/// The notes with other versions that a script has and the shared one does not.
fn new_notes(paras: &[Paragraph], old: &[Paragraph]) -> HashSet<String> {
    let notes = |paras: &[Paragraph]| -> HashSet<String> {
        let notes = paras.iter().filter(|para| is_other_version(para));
        notes.map(|note| squeezed(&note.text)).collect()
    };
    let old = notes(old);
    let mut new = notes(paras);
    new.retain(|note| !old.contains(note));
    new
}

/// `first_stands` is for the live script, which has what was typed last. Otherwise the words of the two title
/// pages alone decide which goes first.
pub(super) fn combine(
    shared: Option<TitleOf<'_>>,
    versions: [TitleOf<'_>; 2],
    first_stands: bool,
) -> Titles {
    let mut sides = versions.map(|version| Page::new(version.fields));
    let mut notes = versions.map(|version| {
        let old = shared.map_or(&[][..], |shared| shared.paras);
        new_notes(version.paras, old)
    });
    let is_swapped = !first_stands && {
        let [one, other] = &sides;
        let order = other.size().cmp(&one.size());
        let words = |page: &Page<'_>| {
            let fields = page.fields.iter();
            let words = fields.map(|field| (field.name.clone(), field.text.clone()));
            words.collect::<Vec<_>>()
        };
        order.then_with(|| words(one).cmp(&words(other))) == Ordering::Greater
    };
    if is_swapped {
        sides.swap(0, 1);
        notes.swap(0, 1);
    }
    let by = |side: usize| {
        if (side == 1) == is_swapped {
            By::One
        } else {
            By::Other
        }
    };
    let old = shared.map(|shared| Page::new(shared.fields));

    let mut fields = vec![];
    let mut changes = vec![];
    for name in names_in_order(old.as_ref(), &sides, first_stands) {
        let was = old.as_ref().and_then(|old| old.get(&name));
        let now = [0, 1].map(|side| sides[side].get(&name));
        let says = |field: Option<&Field>| field.map(|field| plain(&field.text));
        let is_changed = now.map(|now| says(now) != says(was));
        // The side whose words stand, if any do, who changed something, and what goes into a note.
        let (side, by, note) = match (now, is_changed) {
            (_, [false, false]) => (0, None, None),
            _ if says(now[0]) == says(now[1]) => (0, Some(By::Both), None),
            (_, [true, false]) => (0, Some(by(0)), None),
            (_, [false, true]) => (1, Some(by(1)), None),
            // Both wrote something else.
            ([Some(first), Some(second)], _) if !is_empty(first) && !is_empty(second) => {
                // If one side has the version of the other in a note, its own was chosen before.
                let is_noted = |side: usize, field: &Field| {
                    !first_stands && notes[side].contains(&squeezed(&note_of(field)))
                };
                let side = usize::from(is_noted(1, first) && !is_noted(0, second));
                let other = if side == 0 { second } else { first };
                (side, Some(By::Both), Some(note_of(other)))
            }
            // Removed or emptied on one side and changed on the other. It stays, unless nothing is left of it on
            // either.
            _ => {
                let has_words = |field: &Option<&Field>| !field.is_none_or(is_empty);
                let stays = now.iter().position(has_words);
                let side = stays.or_else(|| now.iter().position(Option::is_none));
                let side = side.unwrap_or(0);
                (side, Some(by(side)), None)
            }
        };
        let spelled = now[0].or(now[1]).map_or(&name, |field| &field.name);
        if let Some(by) = by {
            changes.push((spelled.clone(), by, note));
        }
        let Some(field) = now[side] else { continue };
        // Somebody may have changed nothing but quotes and spaces, or the capitals of the name.
        let spelled = || [side, 1 - side].into_iter().filter_map(|side| now[side]);
        let name = spelled().find(|field| was.is_none_or(|was| was.name != field.name));
        let mut same = spelled().filter(|other| says(Some(other)) == says(Some(field)));
        let text = same.find(|field| was.is_none_or(|was| was.text != field.text));
        fields.push(Field {
            name: name.unwrap_or(field).name.clone(),
            text: text.unwrap_or(field).text.clone(),
        });
    }
    let fields = Fields::new(fields);
    Titles {
        fields: fields.expect("all of them were fields before, and each name is here once"),
        changes,
    }
}

fn is_empty(field: &Field) -> bool {
    field.text.trim().is_empty()
}

/// The names of the first side, and those of the second behind the ones that they follow there. If only the
/// second has put them in another order, it is the other way round. If both have, their names decide, so that
/// it is the same order when the result is combined with one of them again.
fn names_in_order(
    old: Option<&Page<'_>>,
    sides: &[Page<'_>; 2],
    first_stands: bool,
) -> Vec<String> {
    let is_reordered =
        [0, 1].map(|side| old.is_some_and(|old| sides[side].is_reordered(old, &sides[1 - side])));
    let names_on_both = |side: usize| {
        let names = sides[side].fields.iter().map(|field| name_of(field));
        names.filter(move |name| sides[1 - side].row(name).is_some())
    };
    let is_second = match is_reordered {
        [true, true] => !first_stands && names_on_both(1).lt(names_on_both(0)),
        [_, is_second] => is_second,
    };
    let first = usize::from(is_second);
    let (first, second) = (&sides[first], &sides[1 - first]);
    // What is new behind each name of the first side, and in front of all.
    let mut new = vec![vec![]; first.fields.len() + 1];
    let mut above = 0;
    for field in &second.fields {
        let name = name_of(field);
        match first.row(&name) {
            Some(row) => above = row + 1,
            None => new[above].push(name),
        }
    }
    let mut new = new.into_iter();
    let mut names = new.next().unwrap_or_default();
    for (field, new) in first.fields.iter().zip(new) {
        names.push(name_of(field));
        names.extend(new);
    }
    names
}

impl Titles {
    /// Puts the other versions of fields at the top of the script, in front of `paras`, and gives them and what
    /// changed. A note that is there already is not put in again.
    pub fn notes(&self, paras: &[Paragraph], taken: &mut Taken) -> (Vec<Paragraph>, Vec<Finding>) {
        let mut findings = vec![];
        let mut notes: Vec<Paragraph> = vec![];
        for (key, by, other) in &self.changes {
            let note = other.as_ref().map(|text| {
                let is_it = |para: &&Paragraph| {
                    is_other_version(para) && squeezed(&para.text) == squeezed(text)
                };
                if let Some(note) = paras.iter().find(is_it) {
                    return note.id;
                }
                let id = taken.give(made_for(ParaId::from_u128(0), text));
                let (kind, text) = (ParaKind::Note, text.clone());
                notes.push(Paragraph { id, kind, text });
                id
            });
            let (key, by) = (key.clone(), *by);
            findings.push(Finding::TitlePage { key, by, note });
        }
        (notes, findings)
    }
}

/// Whether two title pages are the same.
pub(super) fn are_same(one: &Fields, other: &Fields) -> bool {
    shown(one).eq(shown(other))
}

/// The commands that make one title page of another. Écrit's own fields stay as they are.
pub(super) fn changes(part: PartId, now: &Fields, wanted: &Fields) -> Vec<Command> {
    let command = |name: &str, change: FieldChange| Command::SetField {
        part,
        name: name.to_owned(),
        change,
    };
    let wanted: Vec<&Field> = shown(wanted).collect();
    let row_of: HashMap<&str, usize> = wanted
        .iter()
        .enumerate()
        .map(|(row, field)| (field.name.as_str(), row))
        .collect();
    // A field cannot be moved or called something else. It goes, and comes again.
    let known: Vec<&Field> = shown(now)
        .filter(|field| row_of.contains_key(field.name.as_str()))
        .collect();
    let rows: Vec<usize> = known
        .iter()
        .map(|field| row_of[field.name.as_str()])
        .collect();
    let moved = out_of_order(&rows, wanted.len(), |_| 1);
    let stays = |field: &Field| {
        let row = row_of.get(field.name.as_str());
        row.is_some_and(|row| !moved[*row])
    };
    let gone = shown(now).filter(|field| !stays(field));
    let mut commands: Vec<Command> = gone
        .map(|field| command(&field.name, FieldChange::Remove))
        .collect();
    let staying: HashMap<&str, &str> = known
        .into_iter()
        .filter(|field| stays(field))
        .map(|field| (field.name.as_str(), field.text.as_str()))
        .collect();
    let mut after = None;
    for field in wanted {
        let text = field.text.clone();
        match staying.get(field.name.as_str()) {
            Some(now) if *now == text => {}
            Some(_) => commands.push(command(&field.name, FieldChange::Set(text))),
            None => {
                let after = after.clone();
                commands.push(command(&field.name, FieldChange::Add { text, after }));
            }
        }
        after = Some(field.name.clone());
    }
    commands
}
