// SPDX-License-Identifier: GPL-3.0-or-later
//! Turns the live script into the combined one with as few commands as possible. A paragraph that nothing
//! changed gets none, so that its cursor, its notes and its history stay.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;

use super::likeness::{is_blank, is_spoken};
use super::new_ids::{Taken, made_for};
use super::order::{Row, moved_lines};
use super::texts::{change, cut_alike};
use super::title::{self, TitleOf};
use super::{Combined, Finding, How, LiveScript, Stop, combine_paras};
use crate::command::{Command, Refusal};
use crate::fountain::Reshaped;
use crate::ids::{ParaId, PartId};
use crate::paragraph::{ParaKind, Paragraph, Place};
use crate::snapshot::Snapshot;
use crate::text::length;

/// So many equal letters around a place are no accident.
const ENOUGH_LETTERS: usize = 12;
/// More of them say nothing new.
const MOST_LETTERS: usize = 60;
/// How far away a paragraph may stand that was joined to another one.
const MOST_BETWEEN: usize = 24;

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
/// the typed words stand. So it is with the fields of the title page.
///
/// The commands fit the script of this snapshot only. If somebody types before they are run, they have to be
/// worked out again.
pub fn commands(live: &Snapshot, combined: &Combined) -> Result<Changes, Refusal> {
    let live_paras: Vec<Paragraph> = live
        .paragraphs()
        .iter()
        .map(|para| para.as_ref().clone())
        .collect();
    let on_page = live_paras.iter().chain(&combined.one).map(|para| para.id);
    let (wanted, ids) = with_ids_of_one(
        combined
            .paras
            .iter()
            .zip(combined.ids_in_one.iter().copied()),
        combined.other_ids.clone(),
        on_page,
    );
    let mut findings = combined.findings.clone();
    rename_paras(&mut findings, &ids);
    let wanted = in_terms_of_script(combined, wanted);
    let start = if combined.live.paras.is_empty() {
        &combined.one
    } else {
        &combined.live.paras
    };
    let is_empty = |paras: &[Paragraph]| paras.iter().all(is_blank);
    let mut target = if live_paras == *start || is_empty(&live_paras) && is_empty(start) {
        wanted
    } else {
        let how = How {
            ids_are_known: true,
            has_shared: true,
            first_stands: true,
        };
        let mut sides = [live_paras.clone(), wanted];
        let never = AtomicBool::new(false);
        let joined = combine_paras(start, &mut sides, how, Stop(&never));
        let joined = joined.map_err(|_| Refusal::Nothing)?;
        let two_versions = |finding: &Finding| matches!(finding, Finding::TwoVersions { .. });
        findings.extend(joined.findings.into_iter().filter(two_versions));
        // What was cut out and put in again since has another ID now, and the cursor may stand in it.
        let id = |row: &usize| live_paras[*row].id;
        let ids_in_live = joined.rows_in_one.iter().map(|row| row.as_ref().map(id));
        let gone = joined.gone_rows_in_one.iter();
        let (paras, ids) = with_ids_of_one(
            joined.paras.iter().zip(ids_in_live),
            gone.map(|(para, row)| (*para, id(row))).collect(),
            live_paras.iter().map(|para| para.id),
        );
        rename_paras(&mut findings, &ids);
        paras
    };
    if target.is_empty() {
        target.push(Paragraph {
            id: made_for(ParaId::from_u128(0), "empty"),
            kind: ParaKind::Action,
            text: String::new(),
        });
    }
    // The title page of the live script may have been changed since, too.
    let mut fields = combined.fields.clone();
    if !title::are_same(live.fields(), &combined.fields_of_one) {
        let page = |fields, paras| TitleOf { fields, paras };
        let titles = title::combine(
            Some(page(&combined.fields_of_one, start)),
            [page(live.fields(), &live_paras), page(&fields, &target)],
            true,
        );
        let ids = live_paras.iter().chain(&target).map(|para| para.id);
        let (notes, changed) = titles.notes(&target, &mut ids.collect());
        target.splice(0..0, notes);
        let two_versions =
            |finding: &Finding| matches!(finding, Finding::TitlePage { note: Some(_), .. });
        findings.extend(changed.into_iter().filter(two_versions));
        fields = titles.fields;
    }
    let mut plan = Plan::new(live.part(), live_paras, target);
    plan.split_what_was_cut();
    plan.join_what_was_joined();
    plan.remove_what_is_gone();
    plan.move_the_others();
    plan.insert_what_is_new();
    plan.change_words();
    let titles = title::changes(live.part(), live.fields(), &fields);
    plan.commands.extend(titles);
    Ok(Changes {
        commands: plan.commands,
        findings,
    })
}

impl Changes {
    /// Where a place in the live script is after the commands, such as the cursor. It stays with its words. If
    /// they are gone with their paragraph, it is at the end of the nearest one above that is left, or else at
    /// the start.
    pub fn place_after(&self, live: &Snapshot, at: Place) -> Place {
        let paras = live.paragraphs();
        let mut lengths: HashMap<ParaId, usize> = paras
            .iter()
            .map(|para| (para.id, length(&para.text)))
            .collect();
        let mut gone: HashSet<ParaId> = HashSet::new();
        let mut now = at;
        // Whether the letter in front of it was taken out.
        let mut is_apart = false;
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
                        is_apart |= (start + 1..=*end).contains(&now.at);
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
                Command::ChangeKind { .. }
                | Command::MoveParas { .. }
                | Command::SetField { .. }
                | Command::AddPart { .. } => {}
            }
        }
        let is_gone = gone.contains(&now.para);
        if is_apart || is_gone {
            let para = paras.iter().find(|para| para.id == at.para);
            let found = para.and_then(|para| self.place_of_words(para, at.at));
            if let Some(place) = found {
                return place;
            }
        }
        if !is_gone {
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

    /// Words that were cut off or joined to others while some of them changed are taken out in one place and
    /// put in at another. Finds the place among those with most of the same letters around it.
    fn place_of_words(&self, para: &Paragraph, at: usize) -> Option<Place> {
        let letters: Vec<char> = para.text.chars().collect();
        let (before, after) = letters.split_at(at.min(letters.len()));
        let last_word = before.iter().rev();
        let last_word = last_word
            .take_while(|letter| !letter.is_whitespace())
            .count();
        let mut best: Option<(usize, Place)> = None;
        let mut look_in = |para: ParaId, start: usize, text: &str, is_near: bool| {
            let text: Vec<char> = text.chars().collect();
            for at in 1..=text.len() {
                let (above, below) = text.split_at(at);
                let same = |pair: &(&char, &char)| pair.0 == pair.1;
                let above = above.iter().rev().zip(before.iter().rev());
                let above = above.take(MOST_LETTERS).take_while(same).count();
                let below = below.iter().zip(after).take(MOST_LETTERS).take_while(same);
                let count = above + below.count();
                let is_enough = count >= ENOUGH_LETTERS || is_near && above > last_word.max(1);
                if above > 0 && is_enough && best.is_none_or(|(most, _)| count > most) {
                    let at = start + at;
                    best = Some((count, Place { para, at }));
                }
            }
        };
        for command in &self.commands {
            match command {
                Command::InsertText { at, text, .. } => {
                    look_in(at.para, at.at, text, at.para == para.id);
                }
                Command::InsertParas { paras, after, .. } => {
                    for (n, new) in paras.iter().enumerate() {
                        look_in(new.id, 0, &new.text, n == 0 && *after == Some(para.id));
                    }
                }
                _ => {}
            }
        }
        best.map(|(_, place)| place)
    }
}

fn rename_paras(findings: &mut [Finding], ids: &HashMap<ParaId, ParaId>) {
    for finding in findings {
        finding.rename_paras(|id| ids.get(&id).copied().unwrap_or(id));
    }
}

/// Combined paragraphs with the IDs that they have in the version that was given first, and which ID became
/// which. `ids` has those of paragraphs that are gone. No other paragraph gets one that is on the page.
fn with_ids_of_one<'a>(
    combined: impl Iterator<Item = (&'a Paragraph, Option<ParaId>)> + Clone,
    mut ids: HashMap<ParaId, ParaId>,
    on_page: impl Iterator<Item = ParaId>,
) -> (Vec<Paragraph>, HashMap<ParaId, ParaId>) {
    let known = combined.clone().filter_map(|(_, id)| id);
    let mut taken: Taken = known.chain(on_page).collect();
    let paras = combined.map(|(para, id)| {
        let id = id.unwrap_or_else(|| taken.give(para.id));
        ids.insert(para.id, id);
        Paragraph { id, ..para.clone() }
    });
    (paras.collect(), ids)
}

/// The live script may hold what a file cannot say: a kind that is stored as another one, or several
/// paragraphs of a speech, which the file joins. What the combined version left as it was in the file is left
/// as it was in the script, so that nothing of this looks like a change.
fn in_terms_of_script(combined: &Combined, wanted: Vec<Paragraph>) -> Vec<Paragraph> {
    let live = &combined.live;
    // Words from outside take the place of an empty script.
    if live.paras.iter().all(is_blank) {
        return wanted;
    }
    let by_id = |paras: &'_ [Paragraph]| -> HashMap<ParaId, usize> {
        let rows = paras.iter().zip(0..);
        rows.map(|(para, row)| (para.id, row)).collect()
    };
    let (in_file, in_script) = (by_id(&combined.one), by_id(&live.paras));
    let was = |para: &Paragraph| in_file.get(&para.id).map(|row| &combined.one[*row]);
    let start = |id: &ParaId| in_script.get(id).map(|row| &live.paras[*row]);
    let reshaped = live.reshaped.iter().map(|part| (part.in_file[0], part));
    let reshaped: HashMap<ParaId, &Reshaped> = reshaped.collect();
    // Of what the file cut, nothing can be said about single pieces.
    let cut = live.reshaped.iter().filter(|part| part.in_file.len() > 1);
    let pieces: HashSet<&ParaId> = cut.flat_map(|part| &part.in_file).collect();
    let kinds: HashMap<ParaId, ParaKind> = wanted.iter().map(|para| (para.id, para.kind)).collect();
    let mut script = Vec::with_capacity(wanted.len());
    let mut wanted = std::collections::VecDeque::from(wanted);
    while let Some(mut para) = wanted.pop_front() {
        let part = reshaped.get(&para.id);
        if let Some(part) = part {
            let below = wanted.iter().take(part.in_file.len() - 1);
            let is_as_it_was = |para: &Paragraph| was(para) == Some(para);
            if below.clone().map(|para| &para.id).eq(&part.in_file[1..])
                && is_as_it_was(&para)
                && below.clone().all(is_as_it_was)
            {
                wanted.drain(..part.in_file.len() - 1);
                script.extend(part.in_script.iter().filter_map(start).cloned());
                continue;
            }
        }
        let known = was(&para).zip(start(&para.id));
        let Some((was, first)) = known.filter(|_| !pieces.contains(&para.id)) else {
            script.push(para);
            continue;
        };
        let has_same_kind = para.kind == was.kind;
        let kind = |start: &Paragraph| if has_same_kind { start.kind } else { para.kind };
        let starts = part.map(|part| part.in_script.iter().filter_map(start).collect());
        let starts: Vec<&Paragraph> = starts.unwrap_or_else(|| vec![first]);
        let texts: Vec<&str> = starts.iter().map(|start| start.text.as_str()).collect();
        let texts = if para.text == was.text {
            Some(texts.into_iter().map(str::to_owned).collect())
        } else if starts.len() == 1 {
            Some(vec![para.text.clone()])
        } else {
            cut_alike(&was.text, &para.text, &texts)
        };
        if let Some(texts) = texts {
            script.extend(starts.iter().zip(texts).map(|(start, text)| Paragraph {
                id: start.id,
                kind: kind(start),
                text,
            }));
        } else {
            let with_words = starts.iter().find(|start| !is_blank(start));
            para.kind = kind(with_words.unwrap_or(&first));
            script.push(para);
        }
    }
    let mut script = with_what_the_file_left_out(&combined.one, live, script);
    // A speech without a name is action in the file. If one from outside stands right above it now, it would
    // become a part of that.
    let was_in_speech = lines_in_speeches(&live.paras);
    let is_in_speech = lines_in_speeches(&script);
    for para in &mut script {
        let in_file = kinds.get(&para.id).filter(|kind| !is_spoken(**kind));
        let is_new_there = is_in_speech.contains(&para.id) && !was_in_speech.contains(&para.id);
        if let Some(kind) = in_file.filter(|_| is_new_there) {
            para.kind = *kind;
        }
    }
    script
}

/// What is said under a name. Notes and blank lines do not end a speech.
fn lines_in_speeches(paras: &[Paragraph]) -> HashSet<ParaId> {
    let mut is_open = false;
    let lines = paras.iter().filter(|para| {
        match para.kind {
            ParaKind::Character => is_open = true,
            ParaKind::Note | ParaKind::CutText | ParaKind::Lyric => {}
            kind if is_spoken(kind) => {}
            _ => is_open &= is_blank(para),
        }
        is_open && is_spoken(para.kind)
    });
    lines.map(|para| para.id).collect()
}

/// Blank lines at either end of a script are not in its file. They stay behind what they followed.
fn with_what_the_file_left_out(
    in_file: &[Paragraph],
    live: &LiveScript,
    script: Vec<Paragraph>,
) -> Vec<Paragraph> {
    let known: HashSet<ParaId> = in_file
        .iter()
        .map(|para| para.id)
        .chain(live.reshaped.iter().flat_map(|part| part.in_script.clone()))
        .collect();
    let there: HashSet<ParaId> = script.iter().map(|para| para.id).collect();
    let mut left_out: HashMap<Option<ParaId>, Vec<Paragraph>> = HashMap::new();
    let mut above = None;
    for para in &live.paras {
        if !known.contains(&para.id) {
            left_out.entry(above).or_default().push(para.clone());
        } else if there.contains(&para.id) {
            above = Some(para.id);
        }
    }
    let mut whole = left_out.remove(&None).unwrap_or_default();
    for para in script {
        let id = para.id;
        whole.push(para);
        whole.extend(left_out.remove(&Some(id)).unwrap_or_default());
    }
    whole
}

struct Plan {
    part: PartId,
    /// The live script as it is after the commands so far, but not yet in its new order.
    now: Vec<Paragraph>,
    target: Vec<Paragraph>,
    /// Where each paragraph stands in the target.
    wanted: HashMap<ParaId, usize>,
    commands: Vec<Command>,
}

impl Plan {
    fn new(part: PartId, now: Vec<Paragraph>, target: Vec<Paragraph>) -> Self {
        let rows = target.iter().enumerate();
        Self {
            part,
            wanted: rows.map(|(row, para)| (para.id, row)).collect(),
            now,
            target,
            commands: vec![],
        }
    }

    /// Splits a paragraph that was cut in two, so that a place in the second half stays in its words.
    fn split_what_was_cut(&mut self) {
        let known: HashSet<ParaId> = self.now.iter().map(|para| para.id).collect();
        let part = self.part;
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
                    part,
                    para: para.id,
                    start: at,
                    end: at + gap,
                });
            }
            self.commands.push(Command::Split {
                part,
                at: Place { para: para.id, at },
                new_id: new.id,
                new_kind: new.kind,
            });
            para.text = para.text.chars().take(at).collect();
            now.extend([para, new]);
        }
        self.now = now;
    }

    /// Joins two paragraphs where the first one has the words of both now. If something stands between them,
    /// such as the name over the second one, that one is moved first.
    fn join_what_was_joined(&mut self) {
        let part = self.part;
        let mut row = 0;
        while row < self.now.len() {
            let Some((second, gap)) = self.joined_to(row) else {
                row += 1;
                continue;
            };
            let is_below = second == row + 1;
            row -= usize::from(second < row);
            let second = self.now.remove(second);
            let first = &mut self.now[row];
            if !is_below {
                self.commands.push(Command::MoveParas {
                    part,
                    ids: vec![second.id],
                    after: Some(first.id),
                });
            }
            if !gap.is_empty() {
                self.commands.push(Command::InsertText {
                    part,
                    at: Place {
                        para: first.id,
                        at: length(&first.text),
                    },
                    text: gap.clone(),
                });
            }
            self.commands.push(Command::Join {
                part,
                first: first.id,
                second: second.id,
            });
            first.text += &(gap + &second.text);
        }
    }

    /// The nearest paragraph whose words were joined to those of this one, and what is between them now.
    fn joined_to(&self, row: usize) -> Option<(usize, String)> {
        let first = &self.now[row];
        let whole = &self.target[*self.wanted.get(&first.id)?].text;
        let added = whole.strip_prefix(first.text.as_str())?;
        if first.text.is_empty() || added.is_empty() {
            return None;
        }
        let spaces = added.len() - added.trim_start().len();
        let below = row + 1..self.now.len().min(row + 1 + MOST_BETWEEN);
        let above = row.saturating_sub(MOST_BETWEEN)..row;
        let mut gone = below
            .chain(above.rev())
            .map(|row| (row, &self.now[row]))
            .filter(|(_, para)| !self.wanted.contains_key(&para.id));
        gone.find_map(|(row, second)| {
            let starts = |gap: &usize| {
                let rest = added
                    .get(*gap..)
                    .and_then(|rest| rest.strip_prefix(&second.text));
                rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
            };
            let gap = (0..=spaces).filter(|_| !is_blank(second)).find(starts)?;
            Some((row, added[..gap].to_owned()))
        })
    }

    /// The script is never without a paragraph. If nothing of it stays, what is new goes in first.
    fn remove_what_is_gone(&mut self) {
        let stays = |para: &Paragraph| self.wanted.contains_key(&para.id);
        if !self.now.iter().any(stays) {
            self.commands.push(Command::InsertParas {
                part: self.part,
                after: None,
                paras: self.target.clone(),
            });
        }
        let parts = self.now.chunk_by(|one, other| stays(one) == stays(other));
        for part in parts.filter(|part| !stays(&part[0])) {
            self.commands.push(Command::DeleteParas {
                part: self.part,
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
                        part: self.part,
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
                    part: self.part,
                    after: above,
                    paras: part.to_vec(),
                });
            }
            above = part.last().map(|para| para.id);
        }
    }

    fn change_words(&mut self) {
        let part = self.part;
        let now: HashMap<ParaId, &Paragraph> =
            self.now.iter().map(|para| (para.id, para)).collect();
        for new in &self.target {
            let Some(old) = now.get(&new.id) else {
                continue;
            };
            if old.kind != new.kind {
                self.commands.push(Command::ChangeKind {
                    part,
                    para: new.id,
                    kind: new.kind,
                });
            }
            let (gone, text) = change(&old.text, &new.text);
            let start = length(&old.text[..gone.start]);
            if !gone.is_empty() {
                self.commands.push(Command::DeleteText {
                    part,
                    para: new.id,
                    start,
                    end: start + length(&old.text[gone]),
                });
            }
            if !text.is_empty() {
                self.commands.push(Command::InsertText {
                    part,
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
