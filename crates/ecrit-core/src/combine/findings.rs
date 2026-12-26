// SPDX-License-Identifier: GPL-3.0-or-later
//! What a person may have to know about two versions that were combined. Nothing is said about what did not
//! change, about blank lines, and about the numbers of comic pages, which only say where a page stands.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::likeness::is_blank;
use super::merging::{Merging, Out, Told};
use super::order::{Order, moved_lines};
use super::script::{BLOCK, level_of};
use super::texts::{plain, say_the_same, tokens};
use crate::ids::ParaId;
use crate::paragraph::{ParaKind, Paragraph};

/// Which of the two versions something comes from, in the order they were given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum By {
    One,
    Other,
    Both,
}

/// One thing that happened. Paragraphs that stand together are named together, so a scene is one finding
/// that starts with its heading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finding {
    /// Other words, or another kind of paragraph.
    Changed {
        para: ParaId,
        by: By,
    },
    Added {
        paras: Vec<ParaId>,
        by: By,
    },
    Removed {
        paras: Vec<ParaId>,
        by: By,
    },
    Moved {
        paras: Vec<ParaId>,
        by: By,
    },
    /// A paragraph was cut, and these are the later pieces.
    Split {
        para: ParaId,
        pieces: Vec<ParaId>,
        by: By,
    },
    /// The words of these paragraphs stand at the end of the first one now.
    Joined {
        para: ParaId,
        gone: Vec<ParaId>,
        by: By,
    },
    /// A word was replaced throughout. `still` are the paragraphs that have the old one, such as new lines
    /// of somebody who did not know yet.
    Renamed {
        from: String,
        to: String,
        by: By,
        still: Vec<ParaId>,
    },
    /// Both changed it in different ways. One version stands, and the other is in the note.
    TwoVersions {
        stands: ParaId,
        note: ParaId,
    },
    /// Both made another kind of paragraph of it. One of the kinds stands.
    TwoKinds {
        para: ParaId,
    },
    /// Both moved it, to different places. It stands in one of them.
    TwoPlaces {
        para: ParaId,
    },
    /// Both have something new at one place. It stands one after the other.
    BothAdded {
        first: ParaId,
        second: ParaId,
    },
    /// One version removed it. It stays, because the other one changed something in it.
    Kept {
        paras: Vec<ParaId>,
        removed_by: By,
    },
    /// One version cut or joined it, and the other changed its words so that this did not fit any more. The
    /// words stand.
    NotCut {
        para: ParaId,
        by: By,
    },
    /// A key of the title page is another one. If both changed it, one version stands, and the other is in
    /// the note at the top of the script.
    TitlePage {
        key: String,
        by: By,
        note: Option<ParaId>,
    },
    /// Without a shared version, nobody knows whether this was added here or removed there. It stays.
    Unknown {
        paras: Vec<ParaId>,
        by: By,
    },
}

impl Finding {
    /// Calls the paragraphs by other IDs.
    pub(super) fn rename_paras(&mut self, id: impl Fn(ParaId) -> ParaId) {
        let (single, several): (Vec<&mut ParaId>, Option<&mut Vec<ParaId>>) = match self {
            Self::Changed { para, .. }
            | Self::TwoKinds { para }
            | Self::TwoPlaces { para }
            | Self::NotCut { para, .. } => (vec![para], None),
            Self::Added { paras, .. }
            | Self::Removed { paras, .. }
            | Self::Moved { paras, .. }
            | Self::Kept { paras, .. }
            | Self::Unknown { paras, .. } => (vec![], Some(paras)),
            Self::Split { para, pieces, .. } => (vec![para], Some(pieces)),
            Self::Joined { para, gone, .. } => (vec![para], Some(gone)),
            Self::Renamed { still, .. } => (vec![], Some(still)),
            Self::TwoVersions { stands, note } => (vec![stands, note], None),
            Self::TitlePage { note, .. } => (note.iter_mut().collect(), None),
            Self::BothAdded { first, second } => (vec![first, second], None),
        };
        for para in single.into_iter().chain(several.into_iter().flatten()) {
            *para = id(*para);
        }
    }
}

/// Findings about single lines that are told together when the lines are neighbors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Added,
    Removed,
    Moved,
    Kept,
    Unknown,
}

struct Finder<'a> {
    merging: &'a Merging<'a>,
    order: &'a Order,
    script: &'a [Out],
    /// Which side is the version that was given first.
    one: usize,
    /// Each line's place in the order of all lines.
    place: Vec<usize>,
    /// Whether a line was cut from others or joined to them.
    is_part: Vec<bool>,
    /// What was noted about each line while combining.
    told: HashMap<usize, Vec<Told>>,
    found: Vec<(usize, Finding)>,
}

pub(super) fn find(
    merging: &Merging<'_>,
    order: &Order,
    script: &[Out],
    has_shared: bool,
    one: usize,
) -> Vec<Finding> {
    let mut place = vec![0; merging.lines.all.len()];
    for (at, line) in order.row.iter().enumerate() {
        place[*line] = at;
    }
    let mut told: HashMap<usize, Vec<Told>> = HashMap::new();
    for (line, what) in &merging.told {
        told.entry(*line).or_default().push(*what);
    }
    let mut finder = Finder {
        told,
        merging,
        order,
        script,
        one,
        place,
        is_part: vec![false; merging.lines.all.len()],
        found: vec![],
    };
    finder.find_new_names();
    finder.find_shapes();
    finder.find_changes();
    finder.find_parts(has_shared);
    finder.find_both_added(has_shared);
    // A stable order, whichever version was given first.
    finder.found.sort_by_key(|(place, _)| *place);
    finder.found.into_iter().map(|(_, found)| found).collect()
}

impl Finder<'_> {
    fn by(&self, side: usize) -> By {
        if side == self.one { By::One } else { By::Other }
    }

    /// Who did something that each side did or did not do.
    fn by_whom(&self, did: [bool; 2]) -> Option<By> {
        match did {
            [true, true] => Some(By::Both),
            [true, false] => Some(self.by(0)),
            [false, true] => Some(self.by(1)),
            [false, false] => None,
        }
    }

    fn id(&self, line: usize) -> ParaId {
        self.merging.id(line)
    }

    fn tell(&mut self, line: usize, finding: Finding) {
        self.found.push((self.place[line], finding));
    }

    fn was_told(&self, line: usize, told: impl Fn(&Told) -> bool) -> bool {
        self.told.get(&line).is_some_and(|all| all.iter().any(told))
    }

    fn find_new_names(&mut self) {
        // "ANNA" and "Anna" are one name, and the one in small letters is easier to read.
        let mut names: BTreeMap<[String; 2], ([String; 2], [bool; 2])> = BTreeMap::new();
        for (side, renamed) in self.merging.names.iter().enumerate() {
            for (old, new) in renamed.iter() {
                let key = [old.to_lowercase(), new.to_lowercase()];
                let words = [old.to_owned(), new.to_owned()];
                let known = names.entry(key).or_insert((words.clone(), [false; 2]));
                known.1[side] = true;
                if old.chars().any(char::is_lowercase) {
                    known.0 = words;
                }
            }
        }
        for ([old, _], ([from, to], did)) in names {
            let has_old_name = |para: &&Out| {
                para.para.kind != ParaKind::Note
                    && tokens(&para.para.text)
                        .iter()
                        .any(|word| word.to_lowercase() == old)
            };
            let still = self.script.iter().filter(has_old_name);
            let still = still.map(|out| out.para.id).collect();
            if let Some(by) = self.by_whom(did) {
                self.found.push((
                    0,
                    Finding::Renamed {
                        from,
                        to,
                        by,
                        still,
                    },
                ));
            }
        }
    }

    /// What was cut or joined.
    fn find_shapes(&mut self) {
        let merging = self.merging;
        let lines = merging.lines;
        for group in lines.groups().into_iter().filter(|group| group.len() > 1) {
            group.iter().for_each(|line| self.is_part[*line] = true);
            let is_old = |line: &&usize| lines.all[**line].old.is_some();
            let stands = |line: &&usize| self.merging.stands[**line].is_some();
            let Some(first) = group.iter().find(stands).copied() else {
                continue;
            };
            let pieces: Vec<usize> = group
                .iter()
                .filter(stands)
                .filter(|line| !is_old(line))
                .copied()
                .collect();
            let gone: Vec<usize> = group
                .iter()
                .filter(is_old)
                .filter(|line| !stands(line))
                .copied()
                .collect();
            let ids = |lines: &[usize]| lines.iter().map(|line| merging.id(*line)).collect();
            let para = self.id(first);
            let has = |line: &usize| [0, 1].map(|side| lines.all[*line].at[side].is_some());
            if let Some(by) = pieces.first().and_then(|piece| self.by_whom(has(piece))) {
                let pieces = ids(&pieces);
                self.tell(first, Finding::Split { para, pieces, by });
            }
            let joined = gone
                .first()
                .map(|line| [0, 1].map(|side| lines.is_joined[side][*line]));
            if let Some(by) = joined.and_then(|did| self.by_whom(did)) {
                let gone = ids(&gone);
                self.tell(first, Finding::Joined { para, gone, by });
            }
        }
    }

    /// What says something else now, or stands twice.
    fn find_changes(&mut self) {
        let notes = self.notes();
        for (line, told) in self.merging.told.clone() {
            let para = self.id(line);
            match told {
                Told::TwoVersions => {
                    if let Some(note) = notes.get(&line) {
                        let note = *note;
                        self.tell(line, Finding::TwoVersions { stands: para, note });
                    }
                }
                Told::TwoKinds => self.tell(line, Finding::TwoKinds { para }),
                Told::NotCut(side) => {
                    let by = self.by(side);
                    self.tell(line, Finding::NotCut { para, by });
                }
                Told::Kept(_) | Told::OtherWords(_) => {}
            }
        }
        for line in 0..self.merging.old.len() {
            let is_told = |told: &Told| matches!(told, Told::TwoVersions | Told::TwoKinds);
            if self.merging.stands[line].is_none() || self.was_told(line, is_told) {
                continue;
            }
            // Of what was cut or joined, a part has other words anyway. And what stands is not what a side made
            // of it if that did not fit.
            let did = [0, 1].map(|side| {
                if self.was_told(line, |told| *told == Told::NotCut(side)) {
                    false
                } else if self.is_part[line] {
                    self.was_told(line, |told| *told == Told::OtherWords(side))
                } else {
                    self.is_changed(side, line)
                }
            });
            if let Some(by) = self.by_whom(did) {
                let para = self.id(line);
                self.tell(line, Finding::Changed { para, by });
            }
        }
    }

    /// The note below each line of which there are two versions.
    fn notes(&self) -> HashMap<usize, ParaId> {
        let mut notes = HashMap::new();
        let mut waiting = vec![];
        let two_versions = self.merging.told.iter();
        let two_versions = two_versions.filter(|(_, told)| *told == Told::TwoVersions);
        let two_versions: HashSet<usize> = two_versions.map(|(line, _)| *line).collect();
        for out in self.script {
            match out.line {
                Some(line) if two_versions.contains(&line) => waiting.push(line),
                None if out.para.kind == ParaKind::Note && !waiting.is_empty() => {
                    notes.insert(waiting.remove(0), out.para.id);
                }
                _ => {}
            }
        }
        notes
    }

    fn is_changed(&self, side: usize, line: usize) -> bool {
        let (Some(old), Some(new)) = (self.merging.old_para(line), self.merging.para(side, line))
        else {
            return false;
        };
        let has_only_new_name = self.merging.names[side].are_all_that_changed(&old.text, &new.text);
        let is_only_number =
            || say_the_same(old.kind, &old.text, &new.text) && plain(&old.text) != plain(&new.text);
        old.kind != new.kind
            || old.text != new.text
                && !has_only_new_name
                && !self
                    .merging
                    .is_only_laid_out(side, line, &old.text, &new.text)
                && !is_only_number()
    }

    /// What came, went, moved or stayed, each with its neighbors.
    fn find_parts(&mut self, has_shared: bool) {
        let two_places = self.two_places();
        for line in &two_places {
            let para = self.id(*line);
            self.tell(*line, Finding::TwoPlaces { para });
        }
        let moved = [0, 1].map(|side| {
            // What the line that stands in two places passed on its way has not moved. Its scene has.
            let is_other = |line: &&usize| {
                let is_under =
                    |heading: &usize| heading == *line || self.is_in_scene(*heading, **line);
                !two_places.iter().any(is_under)
            };
            let order = self.merging.lines.of[side].iter().filter(is_other);
            let order: Vec<usize> = order.copied().collect();
            moved_lines(self.merging.old, &order, self.merging.lines.all.len())
        });
        let mut parts: Vec<(Kind, By, Vec<usize>)> = vec![];
        let mut above = None;
        for line in self
            .order
            .row
            .iter()
            .copied()
            .filter(|line| !self.is_blank(*line))
        {
            // Neighbors belong together. A scene is a part of its own.
            let is_heading = self
                .any_para(line)
                .is_some_and(|para| level_of(para) < BLOCK);
            for (kind, by) in self.kinds_of(line, has_shared, &moved) {
                let follows = |last: usize| match kind {
                    // What is gone stood together if nothing but blank lines was between.
                    Kind::Removed => {
                        last < line && (last + 1..line).all(|line| self.is_blank(line))
                    }
                    _ => above == Some(last),
                };
                let mut last = parts.iter_mut().rev().take(6);
                let goes_on = last.find(|(other, whose, lines)| {
                    *other == kind
                        && *whose == by
                        && lines.last().is_some_and(|last| follows(*last))
                });
                match goes_on.filter(|_| !is_heading) {
                    Some((_, _, lines)) => lines.push(line),
                    None => parts.push((kind, by, vec![line])),
                }
            }
            if self.merging.stands[line].is_some() {
                above = Some(line);
            }
        }
        for (kind, by, lines) in parts {
            let paras = lines.iter().map(|line| self.id(*line)).collect();
            let finding = match kind {
                Kind::Added => Finding::Added { paras, by },
                Kind::Removed => Finding::Removed { paras, by },
                Kind::Moved => Finding::Moved { paras, by },
                Kind::Kept => Finding::Kept {
                    paras,
                    removed_by: by,
                },
                Kind::Unknown => Finding::Unknown { paras, by },
            };
            self.tell(lines[0], finding);
        }
    }

    fn any_para(&self, line: usize) -> Option<&Paragraph> {
        let sides = [0, 1]
            .into_iter()
            .find_map(|side| self.merging.para(side, line));
        sides.or(self.merging.old_para(line))
    }

    fn is_blank(&self, line: usize) -> bool {
        let para = self.any_para(line);
        para.is_none_or(is_blank)
    }

    fn kinds_of(&self, line: usize, has_shared: bool, moved: &[Vec<bool>; 2]) -> Vec<(Kind, By)> {
        let merging = self.merging;
        let at = merging.lines.all[line].at;
        let stands = merging.stands[line].is_some();

        let mut kinds = vec![];
        if merging.lines.all[line].old.is_none() {
            let by = self.by_whom(at.map(|at| at.is_some()));
            match by {
                Some(by) if stands && has_shared && !self.is_part[line] => {
                    kinds.push((Kind::Added, by))
                }
                Some(by) if stands && by != By::Both && !has_shared => {
                    kinds.push((Kind::Unknown, by));
                }
                _ => {}
            }
            return kinds;
        }
        let is_gone = [0, 1].map(|side| at[side].is_none() && !merging.lines.is_joined[side][line]);
        if let Some(by) = self.by_whom(is_gone) {
            kinds.push(if stands {
                (Kind::Kept, by)
            } else {
                (Kind::Removed, by)
            });
        }
        let did_move = [0, 1].map(|side| moved[side][line]);
        if stands && let Some(by) = self.by_whom(did_move) {
            kinds.push((Kind::Moved, by));
        }
        kinds
    }

    /// Headings and lines that both sides moved, each to another place. A side moved something if both of
    /// its neighbors are others now.
    fn two_places(&self) -> Vec<usize> {
        let mut found = vec![];
        for is_heading in [true, false] {
            let is_level = |line: &usize| {
                let para = self.merging.old.get(*line);
                para.is_some_and(|para| (level_of(para) < BLOCK) == is_heading && !is_blank(para))
                    && self.merging.lines.all[*line].at.iter().all(Option::is_some)
            };
            let neighbors = |order: &[usize]| {
                let order: Vec<usize> = order.iter().copied().filter(is_level).collect();
                let mut neighbors = HashMap::new();
                for (n, line) in order.iter().enumerate() {
                    let above = n.checked_sub(1).map(|above| order[above]);
                    neighbors.insert(*line, [above, order.get(n + 1).copied()]);
                }
                neighbors
            };
            let all: Vec<usize> = (0..self.merging.old.len()).collect();
            let before = neighbors(&all);
            let now = [0, 1].map(|side| neighbors(&self.merging.lines.of[side]));
            for line in all.iter().filter(|line| is_level(line)) {
                let was = before[line];
                let on = [0, 1].map(|side| now[side][line]);
                let is_moved = on.map(|on| on[0] != was[0] && on[1] != was[1]);
                if is_moved == [true, true]
                    && on[0] != on[1]
                    && self.order.moved.iter().any(|moved| moved[*line])
                {
                    found.push(*line);
                }
            }
        }
        // The lines of a scene go with its heading.
        let headings: Vec<usize> = found
            .iter()
            .copied()
            .filter(|line| level_of(&self.merging.old[*line]) < BLOCK)
            .collect();
        found.retain(|line| {
            headings.contains(line)
                || !headings
                    .iter()
                    .any(|heading| self.is_in_scene(*heading, *line))
        });
        found
    }

    fn is_in_scene(&self, heading: usize, line: usize) -> bool {
        let old = &self.merging.old;
        heading < line
            && line < old.len()
            && level_of(&old[heading]) < BLOCK
            && old[heading + 1..=line]
                .iter()
                .all(|para| level_of(para) >= BLOCK)
    }

    /// New lines of both sides that came to stand next to each other.
    fn find_both_added(&mut self, has_shared: bool) {
        if !has_shared {
            return;
        }
        let new_on = |line: Option<usize>| {
            let at = self.merging.lines.all[line?];
            match (at.old, at.at) {
                (None, [Some(_), None]) => Some(0),
                (None, [None, Some(_)]) => Some(1),
                _ => None,
            }
        };
        let shown = self.script.iter().filter(|out| !is_blank(&out.para));
        let shown: Vec<&Out> = shown.collect();
        let mut starts: Vec<usize> = vec![];
        let mut found = vec![];
        for (n, out) in shown.iter().enumerate() {
            let is_new = new_on(out.line);
            let was_new = n.checked_sub(1).and_then(|above| new_on(shown[above].line));
            if is_new.is_none() || was_new.is_none() {
                starts = vec![n];
            } else if is_new != was_new {
                // Two scenes, or a scene below a new line, are simply where they belong.
                let is_heading = |n: &usize| level_of(&shown[*n].para) < BLOCK;
                let first = starts
                    .last()
                    .filter(|first| !is_heading(first) && !is_heading(&n));
                if let (Some(first), Some(line)) = (first, out.line) {
                    let first = shown[*first].para.id;
                    found.push((
                        line,
                        Finding::BothAdded {
                            first,
                            second: out.para.id,
                        },
                    ));
                }
                starts.push(n);
            }
        }
        for (line, finding) in found {
            self.tell(line, finding);
        }
    }
}
