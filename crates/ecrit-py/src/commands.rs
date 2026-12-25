// SPDX-License-Identifier: GPL-3.0-or-later
//! The commands of an edit that Python puts together itself. Each is a tuple with the name of the command, the part,
//! and what the command needs.

use std::collections::BTreeMap;

use ecrit_core::{
    Command, Document, FieldChange, ParaId, ParaKind, Paragraph, PartId, Place, Project, Refusal,
    Spot,
};
use pyo3::prelude::*;
use pyo3::pybacked::PyBackedStr;
use pyo3::types::{PyString, PyTuple};

use crate::convert::{Id, Kind, Part, Refused, WidePlace, WideSpot, text_in};
use crate::project::{GivenPara, paras_in};

type Text<'py> = Bound<'py, PyString>;

/// A command with places as Python counts them.
pub struct Given {
    part: PartId,
    what: What,
}

enum What {
    InsertText {
        at: WidePlace,
        text: String,
    },
    DeleteText {
        para: ParaId,
        start: usize,
        end: usize,
    },
    Split {
        at: WidePlace,
        new_id: ParaId,
        new_kind: ParaKind,
    },
    Join {
        first: ParaId,
        second: ParaId,
    },
    ChangeKind {
        para: ParaId,
        kind: ParaKind,
    },
    InsertParas {
        after: Option<ParaId>,
        paras: Vec<Paragraph>,
    },
    DeleteParas {
        ids: Vec<ParaId>,
    },
    MoveParas {
        ids: Vec<ParaId>,
        after: Option<ParaId>,
    },
    SetField {
        name: String,
        change: FieldChange,
    },
}

/// A line break inside a paragraph as the core has it.
fn lines_in(text: &Text<'_>) -> PyResult<String> {
    Ok(text_in(text)?.replace('\u{2028}', "\n"))
}

fn name_in(name: &Text<'_>) -> PyResult<String> {
    Ok(text_in(name)?.to_owned())
}

fn ids_in(ids: Vec<Id>) -> Vec<ParaId> {
    ids.into_iter().map(|id| id.0).collect()
}

impl FromPyObject<'_, '_> for Given {
    type Error = PyErr;

    fn extract(value: Borrowed<'_, '_, PyAny>) -> PyResult<Self> {
        let all = value.cast::<PyTuple>()?;
        let (name, part) = (all.get_item(0)?, all.get_item(1)?);
        let (name, Part(part)): (PyBackedStr, Part) = (name.extract()?, part.extract()?);
        let rest = all.get_slice(2, all.len());
        let what = match &*name {
            "insert_text" => {
                let (Id(para), at, text): (Id, usize, Text<'_>) = rest.extract()?;
                What::InsertText {
                    at: WidePlace { para, at },
                    text: lines_in(&text)?,
                }
            }
            "delete_text" => {
                let (Id(para), start, end) = rest.extract()?;
                What::DeleteText { para, start, end }
            }
            "split" => {
                let (Id(para), at, new_id, Kind(new_kind)): (Id, usize, Option<Id>, Kind) =
                    rest.extract()?;
                What::Split {
                    at: WidePlace { para, at },
                    new_id: new_id.map_or_else(ParaId::random, |id| id.0),
                    new_kind,
                }
            }
            "join" => {
                let (Id(first), Id(second)) = rest.extract()?;
                What::Join { first, second }
            }
            "change_kind" => {
                let (Id(para), Kind(kind)) = rest.extract()?;
                What::ChangeKind { para, kind }
            }
            "insert_paras" => {
                let (after, paras): (Option<Id>, Vec<GivenPara<'_>>) = rest.extract()?;
                let mut paras = paras_in(&paras)?;
                for para in &mut paras {
                    para.text = para.text.replace('\u{2028}', "\n");
                }
                What::InsertParas {
                    after: after.map(|id| id.0),
                    paras,
                }
            }
            "delete_paras" => {
                let (ids,) = rest.extract()?;
                What::DeleteParas { ids: ids_in(ids) }
            }
            "move_paras" => {
                let (ids, after): (Vec<Id>, Option<Id>) = rest.extract()?;
                What::MoveParas {
                    ids: ids_in(ids),
                    after: after.map(|id| id.0),
                }
            }
            "set_field" => {
                let (name, text): (Text<'_>, Text<'_>) = rest.extract()?;
                What::SetField {
                    name: name_in(&name)?,
                    change: FieldChange::Set(lines_in(&text)?),
                }
            }
            "add_field" => {
                let (after, name, text): (Option<Text<'_>>, Text<'_>, Text<'_>) = rest.extract()?;
                What::SetField {
                    name: name_in(&name)?,
                    change: FieldChange::Add {
                        text: lines_in(&text)?,
                        after: after.as_ref().map(name_in).transpose()?,
                    },
                }
            }
            "remove_field" => {
                let (name,): (Text<'_>,) = rest.extract()?;
                What::SetField {
                    name: name_in(&name)?,
                    change: FieldChange::Remove,
                }
            }
            _ => return Err(Refused::UnknownCommand.raise(value.py())),
        };
        Ok(Self { part, what })
    }
}

impl Given {
    /// The command as the core wants it, for a document as it is just before.
    fn command(self, document: Option<&Document>) -> Result<Command, Refused> {
        let part = self.part;
        let place = |at: WidePlace| -> Result<Place, Refused> {
            at.find(document.ok_or(Refusal::NoParagraphs)?)
        };
        Ok(match self.what {
            What::InsertText { at, text } => Command::InsertText {
                part,
                at: place(at)?,
                text,
            },
            What::DeleteText { para, start, end } => Command::DeleteText {
                part,
                para,
                start: place(WidePlace { para, at: start })?.at,
                end: place(WidePlace { para, at: end })?.at,
            },
            What::Split {
                at,
                new_id,
                new_kind,
            } => Command::Split {
                part,
                at: place(at)?,
                new_id,
                new_kind,
            },
            What::Join { first, second } => Command::Join {
                part,
                first,
                second,
            },
            What::ChangeKind { para, kind } => Command::ChangeKind { part, para, kind },
            What::InsertParas { after, paras } => Command::InsertParas { part, after, paras },
            What::DeleteParas { ids } => Command::DeleteParas { part, ids },
            What::MoveParas { ids, after } => Command::MoveParas { part, ids, after },
            What::SetField { name, change } => Command::SetField { part, name, change },
        })
    }
}

/// Turns the places of an edit into those of the core. A place counts from the script as the commands before it leave
/// it, so they are carried out on a copy. The answer has the selection after the edit too.
pub fn convert(
    project: &Project,
    given: Vec<Given>,
    after: WideSpot,
) -> Result<(Vec<Command>, Spot), Refused> {
    let mut copies: BTreeMap<PartId, Document> = BTreeMap::new();
    let mut commands = Vec::with_capacity(given.len());
    for own in given {
        let part = own.part;
        if part != project.part() && !copies.contains_key(&part) {
            let document = project.document(part).ok_or(Refusal::UnknownPart)?;
            copies.insert(part, document.clone());
        }
        let command = own.command(copies.get(&part))?;
        if let Some(copy) = copies.get_mut(&part) {
            copy.apply(&command)?;
        }
        commands.push(command);
    }
    let document = copies.get(&after.part).or(project.document(after.part));
    let after = after.find_in(document.ok_or(Refusal::UnknownPart)?)?;
    Ok((commands, after))
}
