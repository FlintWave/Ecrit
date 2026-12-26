// SPDX-License-Identifier: GPL-3.0-or-later
//! What is known about a part besides its paragraphs, such as the title page of a draft.

use std::collections::HashSet;
use std::sync::Arc;

use crate::command::{Command, Refusal};
use crate::document::ROW;
use crate::ids::PartId;
use crate::large::{BLOCK, List, Named};
use crate::notice::Notice;
use crate::text::is_clean;

/// A name and one or more lines of text, with `\n` between them.
///
/// A name that starts with a colon is one of Écrit's own, such as the name of a draft. No title page can
/// have such a key, so the two never meet. A change to one is no step of undo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub text: String,
}

impl Field {
    /// Whether it is one of Écrit's own, which no script file shows.
    pub fn is_own(&self) -> bool {
        is_own(&self.name)
    }

    pub(crate) fn is_called(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }
}

/// The fields of a part, in order. No two have the same name, whether in capitals or not, because the keys
/// of a title page do not tell them apart. Every name could be a key there, and the text follows the rules
/// for the text of a paragraph.
///
/// Écrit's own stand after all others, and neither kind has a neighbor of the other. So whatever happens to
/// one kind, a change to the other can still be taken back exactly.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fields(Arc<Vec<Field>>);

/// What happens to a field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldChange {
    /// One that is there gets another text.
    Set(String),
    /// A new one comes after the one named `after`, or first of its kind when it is `None`. In a notice it is
    /// the one it now stands after, of whichever kind.
    Add {
        text: String,
        after: Option<String>,
    },
    Remove,
}

pub(crate) fn is_own(name: &str) -> bool {
    name.starts_with(':')
}

/// One line that a title page can have as a key, or that is one of Écrit's own names.
fn is_name(name: &str) -> bool {
    let name = name.strip_prefix(':').unwrap_or(name);
    let is_blank = |letter| matches!(letter, ' ' | '\t');
    !name.is_empty()
        && !name.starts_with(is_blank)
        && !name.ends_with(is_blank)
        && !name.contains([':', '\n'])
        && is_clean(name)
}

impl Fields {
    /// Refuses names and texts that no field can have, and a name that comes twice.
    pub fn new(mut fields: Vec<Field>) -> Result<Self, Refusal> {
        let mut seen = HashSet::with_capacity(fields.len());
        for field in &fields {
            if !is_name(&field.name) {
                return Err(Refusal::BadName);
            }
            if !is_clean(&field.text) {
                return Err(Refusal::BadText);
            }
            if !seen.insert(field.name.to_ascii_lowercase()) {
                return Err(Refusal::DuplicateField);
            }
        }
        fields.sort_by_key(Field::is_own);
        Ok(Self(Arc::new(fields)))
    }

    pub fn as_slice(&self) -> &[Field] {
        &self.0
    }

    /// The text of a field, if there is one of this name.
    pub fn get(&self, name: &str) -> Option<&str> {
        let row = self.row(name).ok()?;
        Some(&self.0[row].text)
    }

    /// How many bytes one goes through to change one of them.
    pub(crate) fn size(&self) -> usize {
        let fields = self.0.iter();
        fields
            .map(|field| ROW + field.name.len() + field.text.len())
            .sum()
    }

    fn row(&self, name: &str) -> Result<usize, Refusal> {
        let row = self.0.iter().position(|field| field.is_called(name));
        row.ok_or(Refusal::UnknownField)
    }
}

impl Named for Field {
    type Name = String;

    fn name(&self) -> String {
        self.name.to_ascii_lowercase()
    }

    fn is_called(&self, name: &String) -> bool {
        self.is_called(name)
    }
}

/// The fields of a part that can change.
#[derive(Debug, Default)]
pub(crate) struct LiveFields {
    fields: Fields,
    /// All of them, once an edit has gone over them very often. `fields` is out of date then.
    many: Option<List<Field>>,
    /// How often this edit has changed one.
    changes: usize,
}

/// After so many changes in one edit, making a [`List`] of the fields has taken no longer than the changes did.
const CHANGES: usize = if cfg!(test) { 2 } else { 64 };

impl From<Fields> for LiveFields {
    fn from(fields: Fields) -> Self {
        Self {
            fields,
            ..Self::default()
        }
    }
}

impl LiveFields {
    /// Between two edits.
    pub fn as_fields(&self) -> &Fields {
        debug_assert!(self.many.is_none(), "an edit is under way");
        &self.fields
    }

    /// Ends an edit.
    pub fn settle(&mut self) {
        if std::mem::take(&mut self.changes) > CHANGES
            && let Some(many) = self.many.take()
        {
            self.fields = Fields(Arc::new(many.into_items()));
        }
    }

    /// How many bytes one goes through to change one of them.
    pub fn size(&self) -> usize {
        let many = self.many.as_ref();
        many.map_or_else(|| self.fields.size(), |_| BLOCK * ROW)
    }

    fn len(&self) -> usize {
        self.many
            .as_ref()
            .map_or(self.fields.0.len(), |many| many.len())
    }

    fn get(&self, row: usize) -> &Field {
        self.many
            .as_ref()
            .map_or_else(|| &self.fields.0[row], |many| many.get(row))
    }

    fn row(&mut self, name: &str) -> Result<usize, Refusal> {
        let Some(many) = &mut self.many else {
            return self.fields.row(name);
        };
        let row = many.row_of(&name.to_ascii_lowercase());
        row.ok_or(Refusal::UnknownField)
    }

    /// The row where Écrit's own begin.
    fn first_own(&self) -> usize {
        let (mut from, mut to) = (0, self.len());
        while from < to {
            let row = usize::midpoint(from, to);
            if self.get(row).is_own() {
                to = row;
            } else {
                from = row + 1;
            }
        }
        from
    }

    fn set_text(&mut self, row: usize, text: String) -> String {
        let field = match &mut self.many {
            Some(many) => many.get_mut(row),
            None => &mut Arc::make_mut(&mut self.fields.0)[row],
        };
        std::mem::replace(&mut field.text, text)
    }

    fn insert(&mut self, row: usize, field: Field) {
        match &mut self.many {
            Some(many) => many.insert(row, vec![field]),
            None => Arc::make_mut(&mut self.fields.0).insert(row, field),
        }
    }

    fn remove(&mut self, row: usize) -> Field {
        match &mut self.many {
            Some(many) => many.remove(row, 1).remove(0),
            None => Arc::make_mut(&mut self.fields.0).remove(row),
        }
    }

    /// Changes one field of a part, or refuses to and changes nothing. Gives what changed, and the command
    /// that takes it back exactly. Both spell the names as the part does.
    pub fn set(
        &mut self,
        part: PartId,
        name: &str,
        change: &FieldChange,
    ) -> Result<(Notice, Command), Refusal> {
        self.changes += 1;
        if self.changes > CHANGES && self.many.is_none() {
            let fields = std::mem::take(&mut self.fields.0);
            self.many = Some(List::new(Arc::unwrap_or_clone(fields)));
        }
        let (name, done, back) = self.change(name, change)?;
        let notice = Notice::FieldSet {
            name: name.clone(),
            change: done,
        };
        let reverse = Command::SetField {
            part,
            name,
            change: back,
        };
        Ok((notice, reverse))
    }

    /// Gives the name, what was done, and what takes it back.
    fn change(
        &mut self,
        name: &str,
        change: &FieldChange,
    ) -> Result<(String, FieldChange, FieldChange), Refusal> {
        match change {
            FieldChange::Set(text) => {
                let row = self.row(name)?;
                if !is_clean(text) {
                    return Err(Refusal::BadText);
                }
                if self.get(row).text == *text {
                    return Err(Refusal::Nothing);
                }
                let old = self.set_text(row, text.clone());
                let name = self.get(row).name.clone();
                Ok((name, change.clone(), FieldChange::Set(old)))
            }
            FieldChange::Add { text, after } => {
                if !is_name(name) {
                    return Err(Refusal::BadName);
                }
                if self.row(name).is_ok() {
                    return Err(Refusal::DuplicateField);
                }
                let above = after.as_deref().map(|above| self.row(above));
                let above = above.transpose()?;
                if above.is_some_and(|above| self.get(above).is_own() != is_own(name)) {
                    return Err(Refusal::WrongNeighbor);
                }
                if !is_clean(text) {
                    return Err(Refusal::BadText);
                }
                let field = Field {
                    name: name.to_owned(),
                    text: text.clone(),
                };
                let first = if field.is_own() { self.first_own() } else { 0 };
                let row = above.map_or(first, |above| above + 1);
                let above = row.checked_sub(1).map(|above| self.get(above).name.clone());
                let done = FieldChange::Add {
                    text: text.clone(),
                    after: above,
                };
                self.insert(row, field);
                Ok((name.to_owned(), done, FieldChange::Remove))
            }
            FieldChange::Remove => {
                let row = self.row(name)?;
                let above = row.checked_sub(1).map(|above| self.get(above));
                let above = above.filter(|above| above.is_own() == self.get(row).is_own());
                let above = above.map(|above| above.name.clone());
                let Field { name, text } = self.remove(row);
                let back = FieldChange::Add { text, after: above };
                Ok((name, FieldChange::Remove, back))
            }
        }
    }
}
