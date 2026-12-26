// SPDX-License-Identifier: GPL-3.0-or-later
//! A project written in the simplest way there is, to compare the real one with. It is slow, keeps nothing
//! in mind to go faster, and uses none of the core's own code.

use ecrit_core::{
    Command, DocumentKind, FieldChange, ParaId, ParaKind, Paragraph, PartId, Place, Project,
    Refusal,
};

/// A paragraph with its text as letters.
type Para = (ParaId, ParaKind, Vec<char>);

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub id: PartId,
    /// Nothing for the project itself.
    pub kind: Option<DocumentKind>,
    pub version: u64,
    pub fields: Vec<(String, String)>,
    pub paras: Vec<Para>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Model(pub Vec<Part>);

fn is_text(text: &str) -> bool {
    let bad = |letter: char| {
        letter.is_control() && letter != '\n' && letter != '\t'
            || "\u{2028}\u{2029}\u{fdd0}\u{fdd1}\u{feff}\u{200b}\u{2060}".contains(letter)
            || ('\u{202a}'..='\u{202e}').contains(&letter)
    };
    !text.chars().any(bad)
}

fn is_name(name: &str) -> bool {
    let letters: Vec<char> = name.chars().collect();
    let letters = if letters.first() == Some(&':') {
        &letters[1..]
    } else {
        &letters[..]
    };
    let blanks = [' ', '\t'];
    let ends = [letters.first(), letters.last()];
    ends.iter()
        .all(|end| end.is_some_and(|end| !blanks.contains(end)))
        && !letters.contains(&':')
        && !letters.contains(&'\n')
        && is_text(name)
}

fn letters(para: &Paragraph) -> Para {
    (para.id, para.kind, para.text.chars().collect())
}

impl Part {
    fn row(&self, id: ParaId) -> Result<usize, Refusal> {
        let row = self.paras.iter().position(|para| para.0 == id);
        row.ok_or(Refusal::UnknownParagraph)
    }

    fn below(&self, after: Option<ParaId>) -> Result<usize, Refusal> {
        after.map_or(Ok(0), |id| Ok(self.row(id)? + 1))
    }

    fn place(&self, place: Place) -> Result<usize, Refusal> {
        let row = self.row(place.para)?;
        if place.at > self.paras[row].2.len() {
            return Err(Refusal::OutOfRange);
        }
        Ok(row)
    }

    /// Takes out neighbors. Refuses if they are none.
    fn take(&mut self, ids: &[ParaId]) -> Result<Vec<Para>, Refusal> {
        let start = self.row(*ids.first().ok_or(Refusal::Nothing)?)?;
        for id in ids {
            self.row(*id)?;
        }
        let run: Vec<ParaId> = self.paras[start..].iter().map(|para| para.0).collect();
        if !run.starts_with(ids) {
            return Err(Refusal::NotTogether);
        }
        Ok(self.paras.drain(start..start + ids.len()).collect())
    }

    fn field(&self, name: &str) -> Option<usize> {
        let name = name.to_ascii_lowercase();
        let named = |field: &(String, String)| field.0.to_ascii_lowercase() == name;
        self.fields.iter().position(named)
    }

    fn set_field(&mut self, name: &str, change: &FieldChange) -> Result<(), Refusal> {
        let row = self.field(name);
        if let FieldChange::Add { text, after } = change {
            if !is_name(name) {
                return Err(Refusal::BadName);
            }
            if row.is_some() {
                return Err(Refusal::DuplicateField);
            }
            // Écrit's own stand below all others.
            let is_own = |name: &str| name.starts_with(':');
            let others = self.fields.iter().filter(|field| !is_own(&field.0));
            let row = match after {
                Some(after) => {
                    let row = self.field(after).ok_or(Refusal::UnknownField)?;
                    if is_own(&self.fields[row].0) != is_own(name) {
                        return Err(Refusal::WrongNeighbor);
                    }
                    row + 1
                }
                None if is_own(name) => others.count(),
                None => 0,
            };
            if !is_text(text) {
                return Err(Refusal::BadText);
            }
            self.fields.insert(row, (name.to_owned(), text.clone()));
            return Ok(());
        }
        let row = row.ok_or(Refusal::UnknownField)?;
        let FieldChange::Set(text) = change else {
            self.fields.remove(row);
            return Ok(());
        };
        if !is_text(text) {
            return Err(Refusal::BadText);
        }
        if self.fields[row].1 == *text {
            return Err(Refusal::Nothing);
        }
        self.fields[row].1.clone_from(text);
        Ok(())
    }

    /// May leave the part half changed when it refuses.
    fn change(&mut self, command: &Command) -> Result<(), Refusal> {
        if let Command::SetField { name, change, .. } = command {
            return self.set_field(name, change);
        }
        if self.kind.is_none() {
            return Err(Refusal::NoParagraphs);
        }
        match command {
            Command::InsertText { at, text, .. } => {
                let row = self.place(*at)?;
                if text.is_empty() {
                    return Err(Refusal::Nothing);
                }
                if !is_text(text) {
                    return Err(Refusal::BadText);
                }
                let tail = self.paras[row].2.split_off(at.at);
                self.paras[row].2.extend(text.chars().chain(tail));
            }
            Command::DeleteText {
                para, start, end, ..
            } => {
                let row = self.row(*para)?;
                let text = &mut self.paras[row].2;
                if start > end || *end > text.len() {
                    return Err(Refusal::OutOfRange);
                }
                if start == end {
                    return Err(Refusal::Nothing);
                }
                text.drain(start..end);
            }
            Command::Split {
                at,
                new_id,
                new_kind,
                ..
            } => {
                let row = self.place(*at)?;
                if self.row(*new_id).is_ok() {
                    return Err(Refusal::DuplicateId);
                }
                let tail = self.paras[row].2.split_off(at.at);
                self.paras.insert(row + 1, (*new_id, *new_kind, tail));
            }
            Command::Join { first, second, .. } => {
                let (row, below) = (self.row(*first)?, self.row(*second)?);
                if below != row + 1 {
                    return Err(Refusal::NotNeighbors);
                }
                let gone = self.paras.remove(below);
                self.paras[row].2.extend(gone.2);
            }
            Command::ChangeKind { para, kind, .. } => {
                let row = self.row(*para)?;
                if self.paras[row].1 == *kind {
                    return Err(Refusal::Nothing);
                }
                self.paras[row].1 = *kind;
            }
            Command::InsertParas { after, paras, .. } => {
                let row = self.below(*after)?;
                if paras.is_empty() {
                    return Err(Refusal::Nothing);
                }
                self.insert(row, paras)?;
            }
            Command::DeleteParas { ids, .. } => {
                self.take(ids)?;
                if self.paras.is_empty() {
                    return Err(Refusal::WouldEmpty);
                }
            }
            Command::MoveParas { ids, after, .. } => {
                let before = self.paras.clone();
                let to = self.below(*after);
                let moved = self.take(ids)?;
                to?;
                if after.is_some_and(|after| ids.contains(&after)) {
                    return Err(Refusal::Nothing);
                }
                let row = self.below(*after)?;
                self.paras.splice(row..row, moved);
                if self.paras == before {
                    return Err(Refusal::Nothing);
                }
            }
            Command::SetField { .. } | Command::AddPart { .. } => unreachable!("done before"),
        }
        Ok(())
    }

    fn insert(&mut self, row: usize, paras: &[Paragraph]) -> Result<(), Refusal> {
        if !paras.iter().all(|para| is_text(&para.text)) {
            return Err(Refusal::BadText);
        }
        for para in paras.iter().rev() {
            if self.row(para.id).is_ok() {
                return Err(Refusal::DuplicateId);
            }
            self.paras.insert(row, letters(para));
        }
        Ok(())
    }
}

impl Model {
    pub fn new(project: PartId) -> Self {
        Self(vec![Part {
            id: project,
            kind: None,
            version: 0,
            fields: vec![],
            paras: vec![],
        }])
    }

    fn part(&mut self, id: PartId) -> Result<&mut Part, Refusal> {
        let part = self.0.iter_mut().find(|part| part.id == id);
        part.ok_or(Refusal::UnknownPart)
    }

    pub fn apply(&mut self, command: &Command) -> Result<(), Refusal> {
        let before = self.clone();
        let result = self.change(command);
        if result.is_err() {
            *self = before;
        }
        result
    }

    /// Applies all of them, or none.
    pub fn apply_all(&mut self, commands: &[Command]) -> Result<(), Refusal> {
        let before = self.clone();
        let result = commands.iter().try_for_each(|command| self.change(command));
        if result.is_err() {
            *self = before;
        }
        result
    }

    fn change(&mut self, command: &Command) -> Result<(), Refusal> {
        let Command::AddPart {
            part: id,
            kind,
            fields,
            paras,
            copied_from,
        } = command
        else {
            let part = self.part(command.part())?;
            part.change(command)?;
            part.version += 1;
            return Ok(());
        };
        if self.part(*id).is_ok() {
            return Err(Refusal::DuplicatePart);
        }
        if let Some(from) = copied_from
            && self.part(*from)?.kind.is_none()
        {
            return Err(Refusal::UnknownPart);
        }
        let fields = fields.as_slice().iter();
        let mut part = Part {
            id: *id,
            kind: Some(*kind),
            version: 1,
            fields: fields
                .map(|own| (own.name.clone(), own.text.clone()))
                .collect(),
            paras: vec![],
        };
        if paras.is_empty() {
            return Err(Refusal::WouldEmpty);
        }
        part.insert(0, paras)?;
        self.0.push(part);
        Ok(())
    }

    /// The same as the project, part by part, in the order that parts have.
    #[track_caller]
    pub fn assert_is(&self, project: &Project) {
        let pairs = |fields: &ecrit_core::Fields| -> Vec<(String, String)> {
            let fields = fields.as_slice().iter();
            fields
                .map(|own| (own.name.clone(), own.text.clone()))
                .collect()
        };
        let mut parts = vec![Part {
            id: project.part(),
            kind: None,
            version: project.version(),
            fields: pairs(project.fields()),
            paras: vec![],
        }];
        parts.extend(project.documents().map(|own| Part {
            id: own.part(),
            kind: Some(own.kind()),
            version: own.version(),
            fields: pairs(own.fields()),
            paras: own.paragraphs().iter().map(|para| letters(para)).collect(),
        }));
        let mut ours = self.0.clone();
        ours.sort_by_key(|part| (part.kind.is_some(), part.id));
        assert_eq!(ours, parts);
    }
}
