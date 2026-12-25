// SPDX-License-Identifier: GPL-3.0-or-later
//! Turns the live script into the combined one with as few commands as possible. A paragraph that nothing
//! changed gets none, so that its cursor, its notes and its history stay.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;

use super::likeness::is_blank;
use super::new_ids::{Taken, made_for};
use super::order::{Row, moved_lines};
use super::texts::change;
use super::{Combined, Finding, How, Stop, combine_paras};
use crate::command::{Command, Refusal};
use crate::ids::{DraftId, ParaId};
use crate::paragraph::{ParaKind, Paragraph, Place};
use crate::snapshot::Snapshot;
use crate::text::length;

/// How to take a combined script into the live one.
#[derive(Clone, Debug, Default)]
pub struct Changes {
    /// To be run as one edit with the origin [`OutsideFile`](crate::Origin::OutsideFile). There are none if
    /// the live script is as it should be.
    pub commands: Vec<Command>,
    /// Those of the combined script, with the IDs that the paragraphs have in the live one, and those of
    /// joining it with what was typed since.
    pub findings: Vec<Finding>,
}

/// Works out how the live script becomes the combined one. The live script has to be the one that was given
/// to [`combine`](super::combine()) as `one`, as it is now: what was typed since stands, and is joined with
/// the combined script by the same rules. A change that both made to one paragraph ends up in a note, and
/// the typed words stand.
///
/// The commands fit the script of this snapshot only. If somebody types before they are run, they have to be
/// worked out again.
pub fn commands(live: &Snapshot, combined: &Combined) -> Result<Changes, Refusal> {
    let live_paras: Vec<Paragraph> = live
        .paragraphs()
        .iter()
        .map(|para| para.as_ref().clone())
        .collect();
    let (wanted, ids) = with_ids_of_one(combined, &live_paras);
    let mut findings = combined.findings.clone();
    for finding in &mut findings {
        finding.rename_paras(|id| ids.get(&id).copied().unwrap_or(id));
    }
    let is_empty = |paras: &[Paragraph]| paras.iter().all(is_blank);
    let mut target =
        if live_paras == combined.one || is_empty(&live_paras) && is_empty(&combined.one) {
            wanted
        } else {
            let how = How {
                ids_are_known: true,
                has_shared: true,
                first_stands: true,
            };
            let mut sides = [live_paras.clone(), wanted];
            let never = AtomicBool::new(false);
            let joined = combine_paras(&combined.one, &mut sides, how, Stop(&never));
            let joined = joined.map_err(|_| Refusal::Nothing)?;
            let two_versions = |finding: &Finding| matches!(finding, Finding::TwoVersions { .. });
            findings.extend(joined.findings.into_iter().filter(two_versions));
            joined.paras
        };
    if target.is_empty() {
        target.push(Paragraph {
            id: made_for(ParaId::from_u128(0), "empty"),
            kind: ParaKind::Action,
            text: String::new(),
        });
    }
    let mut plan = Plan::new(live.draft(), live_paras, target);
    plan.split_what_was_cut();
    plan.join_what_was_joined();
    plan.remove_what_is_gone();
    plan.move_the_others();
    plan.insert_what_is_new();
    plan.change_words();
    Ok(Changes {
        commands: plan.commands,
        findings,
    })
}

impl Changes {
    /// Where a place in the live script is after the commands, such as the cursor. It stays with its words. If
    /// its paragraph is gone, it is at the end of the nearest one above that is left, or else at the start.
    pub fn place_after(&self, live: &Snapshot, at: Place) -> Place {
        let paras = live.paragraphs();
        let mut lengths: HashMap<ParaId, usize> = paras
            .iter()
            .map(|para| (para.id, length(&para.text)))
            .collect();
        let mut gone: HashSet<ParaId> = HashSet::new();
        let mut now = at;
        for command in &self.commands {
            match command {
                Command::InsertText { at, text, .. } => {
                    let count = length(text);
                    if now.para == at.para && at.at < now.at {
                        now.at += count;
                    }
                    *lengths.entry(at.para).or_default() += count;
                }
                Command::DeleteText {
                    para, start, end, ..
                } => {
                    if now.para == *para {
                        now.at -= now.at.min(*end) - now.at.min(*start);
                    }
                    let length = lengths.entry(*para).or_default();
                    *length = length.saturating_sub(end - start);
                }
                Command::Split { at, new_id, .. } => {
                    if now.para == at.para && now.at > at.at {
                        now = Place {
                            para: *new_id,
                            at: now.at - at.at,
                        };
                    }
                    let whole = lengths.insert(at.para, at.at).unwrap_or(at.at);
                    lengths.insert(*new_id, whole.saturating_sub(at.at));
                }
                Command::Join { first, second, .. } => {
                    let added = lengths.remove(second).unwrap_or(0);
                    let before = lengths.entry(*first).or_default();
                    if now.para == *second {
                        now = Place {
                            para: *first,
                            at: *before + now.at,
                        };
                    }
                    *before += added;
                    gone.insert(*second);
                }
                Command::DeleteParas { ids, .. } => gone.extend(ids),
                Command::InsertParas { paras, .. } => {
                    lengths.extend(paras.iter().map(|para| (para.id, length(&para.text))));
                }
                Command::ChangeKind { .. } | Command::MoveParas { .. } => {}
            }
        }
        if !gone.contains(&now.para) {
            return now;
        }
        let row = paras.iter().position(|para| para.id == now.para);
        let above = paras[..row.unwrap_or(0)].iter().rev();
        let left = above.map(|para| para.id).find(|id| !gone.contains(id));
        if let Some(para) = left {
            return Place {
                para,
                at: lengths.get(&para).copied().unwrap_or(0),
            };
        }
        let new = self.commands.iter().find_map(|command| match command {
            Command::InsertParas {
                after: None, paras, ..
            } => Some(paras[0].id),
            _ => None,
        });
        let first = paras
            .iter()
            .map(|para| para.id)
            .find(|id| !gone.contains(id));
        Place {
            para: new.or(first).unwrap_or(now.para),
            at: 0,
        }
    }
}

/// The combined paragraphs with the IDs that they have in the version that was given first, and which ID
/// became which.
fn with_ids_of_one(
    combined: &Combined,
    live: &[Paragraph],
) -> (Vec<Paragraph>, HashMap<ParaId, ParaId>) {
    let known = combined.ids_in_one.iter().copied().flatten();
    let on_page = live.iter().chain(&combined.one).map(|para| para.id);
    let mut taken: Taken = known.chain(on_page).collect();
    let mut ids: HashMap<ParaId, ParaId> = combined.other_ids.clone();
    let paras = combined.paras.iter().zip(&combined.ids_in_one);
    let paras = paras.map(|(para, id)| {
        let id = id.unwrap_or_else(|| taken.give(para.id));
        ids.insert(para.id, id);
        Paragraph { id, ..para.clone() }
    });
    (paras.collect(), ids)
}

struct Plan {
    draft: DraftId,
    /// The live script as it is after the commands so far, but not yet in its new order.
    now: Vec<Paragraph>,
    target: Vec<Paragraph>,
    /// Where each paragraph stands in the target.
    wanted: HashMap<ParaId, usize>,
    commands: Vec<Command>,
}

impl Plan {
    fn new(draft: DraftId, now: Vec<Paragraph>, target: Vec<Paragraph>) -> Self {
        let rows = target.iter().enumerate();
        Self {
            draft,
            wanted: rows.map(|(row, para)| (para.id, row)).collect(),
            now,
            target,
            commands: vec![],
        }
    }

    /// Splits a paragraph that was cut in two, so that a place in the second half stays in its words.
    fn split_what_was_cut(&mut self) {
        let known: HashSet<ParaId> = self.now.iter().map(|para| para.id).collect();
        let draft = self.draft;
        let mut now = Vec::with_capacity(self.now.len());
        for mut para in std::mem::take(&mut self.now) {
            let row = self.wanted.get(&para.id).copied();
            let cut = row.and_then(|row| {
                let first = &self.target[row].text;
                let rest = para.text.strip_prefix(first.as_str())?;
                let second = rest.trim_start();
                let mut below = self.target[row + 1..].iter().take(4);
                let new = below.find(|new| new.text == second && !known.contains(&new.id))?;
                let has_both = !first.is_empty() && !second.is_empty();
                has_both.then(|| (length(first), length(rest) - length(second), new.clone()))
            });
            let Some((at, gap, new)) = cut else {
                now.push(para);
                continue;
            };
            if gap > 0 {
                self.commands.push(Command::DeleteText {
                    draft,
                    para: para.id,
                    start: at,
                    end: at + gap,
                });
            }
            self.commands.push(Command::Split {
                draft,
                at: Place { para: para.id, at },
                new_id: new.id,
                new_kind: new.kind,
            });
            para.text = para.text.chars().take(at).collect();
            now.extend([para, new]);
        }
        self.now = now;
    }

    /// Joins a paragraph to the one above, where that has the words of both now.
    fn join_what_was_joined(&mut self) {
        let draft = self.draft;
        let mut row = 0;
        while row + 1 < self.now.len() {
            let (first, second) = (&self.now[row], &self.now[row + 1]);
            let gap = self.wanted.get(&first.id).and_then(|target| {
                let both = self.target[*target]
                    .text
                    .strip_prefix(first.text.as_str())?;
                let gap = both.strip_suffix(second.text.as_str())?;
                let is_gone = !self.wanted.contains_key(&second.id);
                let have_words = !first.text.is_empty() && !second.text.is_empty();
                let is_joined = is_gone && have_words && gap.trim().is_empty();
                is_joined.then(|| gap.to_owned())
            });
            let Some(gap) = gap else {
                row += 1;
                continue;
            };
            let second = self.now.remove(row + 1);
            let first = &mut self.now[row];
            if !gap.is_empty() {
                self.commands.push(Command::InsertText {
                    draft,
                    at: Place {
                        para: first.id,
                        at: length(&first.text),
                    },
                    text: gap.clone(),
                });
            }
            self.commands.push(Command::Join {
                draft,
                first: first.id,
                second: second.id,
            });
            first.text += &(gap + &second.text);
        }
    }

    /// The script is never without a paragraph. If nothing of it stays, what is new goes in first.
    fn remove_what_is_gone(&mut self) {
        let stays = |para: &Paragraph| self.wanted.contains_key(&para.id);
        if !self.now.iter().any(stays) {
            self.commands.push(Command::InsertParas {
                draft: self.draft,
                after: None,
                paras: self.target.clone(),
            });
        }
        let parts = self.now.chunk_by(|one, other| stays(one) == stays(other));
        for part in parts.filter(|part| !stays(&part[0])) {
            self.commands.push(Command::DeleteParas {
                draft: self.draft,
                ids: part.iter().map(|para| para.id).collect(),
            });
        }
        let is_all_new = !self.now.iter().any(stays);
        let wanted = &self.wanted;
        self.now.retain(|para| wanted.contains_key(&para.id));
        if is_all_new {
            self.now.clone_from(&self.target);
        }
    }

    fn move_the_others(&mut self) {
        // From here on a paragraph is its place among those that stay, in the order of the target.
        let known: HashSet<ParaId> = self.now.iter().map(|para| para.id).collect();
        let staying = self.target.iter().filter(|para| known.contains(&para.id));
        let staying: Vec<Paragraph> = staying.cloned().collect();
        let places: HashMap<ParaId, usize> = staying
            .iter()
            .enumerate()
            .map(|(place, para)| (para.id, place))
            .collect();
        let now: Vec<usize> = self.now.iter().map(|para| places[&para.id]).collect();
        let moved = moved_lines(&staying, &now, staying.len());
        let mut row = Row::new(staying.len(), &now);
        let mut first = 0;
        while first < staying.len() {
            let mut last = first;
            if moved[first] {
                while moved.get(last + 1) == Some(&true) && row.above(last + 1) == last {
                    last += 1;
                }
                let above = first.checked_sub(1);
                let to = above.unwrap_or(staying.len());
                if row.above(first) != to {
                    row.take_out(first, last);
                    row.put(first, last, to);
                    self.commands.push(Command::MoveParas {
                        draft: self.draft,
                        ids: staying[first..=last].iter().map(|para| para.id).collect(),
                        after: above.map(|above| staying[above].id),
                    });
                }
            }
            first = last + 1;
        }
    }

    fn insert_what_is_new(&mut self) {
        let known: HashSet<ParaId> = self.now.iter().map(|para| para.id).collect();
        let is_known = |para: &Paragraph| known.contains(&para.id);
        let mut above = None;
        for part in self
            .target
            .chunk_by(|one, other| is_known(one) == is_known(other))
        {
            if !is_known(&part[0]) {
                self.commands.push(Command::InsertParas {
                    draft: self.draft,
                    after: above,
                    paras: part.to_vec(),
                });
            }
            above = part.last().map(|para| para.id);
        }
    }

    fn change_words(&mut self) {
        let draft = self.draft;
        let now: HashMap<ParaId, &Paragraph> =
            self.now.iter().map(|para| (para.id, para)).collect();
        for new in &self.target {
            let Some(old) = now.get(&new.id) else {
                continue;
            };
            if old.kind != new.kind {
                self.commands.push(Command::ChangeKind {
                    draft,
                    para: new.id,
                    kind: new.kind,
                });
            }
            let (gone, text) = change(&old.text, &new.text);
            let start = length(&old.text[..gone.start]);
            if !gone.is_empty() {
                self.commands.push(Command::DeleteText {
                    draft,
                    para: new.id,
                    start,
                    end: start + length(&old.text[gone]),
                });
            }
            if !text.is_empty() {
                self.commands.push(Command::InsertText {
                    draft,
                    at: Place {
                        para: new.id,
                        at: start,
                    },
                    text: text.to_owned(),
                });
            }
        }
    }
}
