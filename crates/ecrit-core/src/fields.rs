// SPDX-License-Identifier: GPL-3.0-or-later
//! What is known about a part besides its paragraphs, such as the title page of a draft.

use std::collections::HashSet;
use std::sync::Arc;

use crate::command::{Command, Refusal};
use crate::document::ROW;
use crate::ids::PartId;
use crate::notice::Notice;
use crate::text::is_clean;

/// A name and one or more lines of text, with `\n` between them.
///
/// A name that starts with a colon is one of Écrit's own, such as the name of a draft. No title page can
/// have such a key, so the two never meet.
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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fields(Arc<Vec<Field>>);

/// What happens to a field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldChange {
    /// One that is there gets another text.
    Set(String),
    /// A new one comes after the one named `after`, or first when it is `None`.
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
    pub fn new(fields: Vec<Field>) -> Result<Self, Refusal> {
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

    /// Changes one field of a part, or refuses to and changes nothing. Gives what changed, and the command
    /// that takes it back exactly. Both spell the names as the part does.
    pub(crate) fn set(
        &mut self,
        part: PartId,
        name: &str,
        change: &FieldChange,
    ) -> Result<(Notice, Command), Refusal> {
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
                if self.0[row].text == *text {
                    return Err(Refusal::Nothing);
                }
                let field = &mut Arc::make_mut(&mut self.0)[row];
                let old = std::mem::replace(&mut field.text, text.clone());
                Ok((field.name.clone(), change.clone(), FieldChange::Set(old)))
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
                if !is_clean(text) {
                    return Err(Refusal::BadText);
                }
                let field = Field {
                    name: name.to_owned(),
                    text: text.clone(),
                };
                let done = FieldChange::Add {
                    text: text.clone(),
                    after: above.map(|row| self.0[row].name.clone()),
                };
                Arc::make_mut(&mut self.0).insert(above.map_or(0, |row| row + 1), field);
                Ok((name.to_owned(), done, FieldChange::Remove))
            }
            FieldChange::Remove => {
                let row = self.row(name)?;
                let above = row.checked_sub(1).map(|above| self.0[above].name.clone());
                let Field { name, text } = Arc::make_mut(&mut self.0).remove(row);
                let back = FieldChange::Add { text, after: above };
                Ok((name, FieldChange::Remove, back))
            }
        }
    }
}
