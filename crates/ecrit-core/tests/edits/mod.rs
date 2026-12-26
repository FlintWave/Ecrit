// SPDX-License-Identifier: GPL-3.0-or-later
//! Edits a script the way people and other programs do, and remembers which paragraph is which. So the
//! right answer is known when two versions are compared. Each test program uses only some of this.
//!
//! The tests take scripts from `tests/scripts` and scripts they make up themselves. `ECRIT_SCRIPTS` is a
//! folder with real ones, which may not be published.
#![allow(dead_code)]

pub mod check;
pub mod made;
pub mod many;
pub mod traced;
pub mod triples;

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use ecrit_core::fountain::read;
use ecrit_core::{ParaId, ParaKind, Paragraph};

use crate::common::Random;

pub type Script = Vec<Paragraph>;

pub fn number(name: &str, usual: u64) -> u64 {
    std::env::var(name).map_or(usual, |text| text.parse().unwrap())
}

impl Random {
    pub fn id(&mut self) -> ParaId {
        ParaId::from_u128(u128::from(self.next()) << 64 | u128::from(self.next()))
    }

    pub fn between(&mut self, least: usize, most: usize) -> usize {
        least + self.below(most - least + 1)
    }

    /// Whether something happens that happens this many times in a hundred.
    pub fn percent(&mut self, often: usize) -> bool {
        self.below(100) < often
    }
}

/// A script with new IDs that do not depend on anything but `random`.
pub fn script(shape: &[(ParaKind, String)], random: &mut Random) -> Script {
    let paras = shape.iter().map(|(kind, text)| Paragraph {
        id: random.id(),
        kind: *kind,
        text: text.clone(),
    });
    paras.collect()
}

pub fn shape_of_file(file: &str) -> Vec<(ParaKind, String)> {
    let paras = read(file.as_bytes()).unwrap().paras.into_iter();
    paras.map(|para| (para.kind, para.text)).collect()
}

/// Real scripts, on the computer of somebody who has them. Each with its name.
pub fn real_scripts() -> Vec<(String, Vec<(ParaKind, String)>)> {
    let Ok(folder) = std::env::var("ECRIT_SCRIPTS") else {
        return vec![];
    };
    let files = std::fs::read_dir(folder).unwrap();
    let mut paths: Vec<_> = files.map(|file| file.unwrap().path()).collect();
    paths.sort();
    let scripts = paths.into_iter().map(|path| {
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        (name, shape_of_file(&std::fs::read_to_string(path).unwrap()))
    });
    scripts.collect()
}

pub fn is_spoken(kind: ParaKind) -> bool {
    matches!(kind, ParaKind::Dialogue | ParaKind::Parenthetical)
}

/// Whether a scene or the page of a comic starts here.
pub fn starts_scene(kind: ParaKind) -> bool {
    matches!(kind, ParaKind::SceneHeading | ParaKind::ComicPage)
}

/// The end of the speech or the single paragraph that starts here.
pub fn block_end(script: &[Paragraph], start: usize) -> usize {
    let mut end = start + 1;
    if script[start].kind == ParaKind::Character {
        while end < script.len() && is_spoken(script[end].kind) {
            end += 1;
        }
    }
    end
}

/// Speeches and single paragraphs.
pub fn blocks(script: &[Paragraph]) -> Vec<Range<usize>> {
    let mut blocks = vec![];
    let mut start = 0;
    while start < script.len() {
        let end = block_end(script, start);
        blocks.push(start..end);
        start = end;
    }
    blocks
}

pub fn scenes(script: &[Paragraph]) -> Vec<Range<usize>> {
    let is_heading = |n: &usize| starts_scene(script[*n].kind);
    let headings: Vec<usize> = (0..script.len()).filter(is_heading).collect();
    let ends = headings.iter().skip(1).copied().chain([script.len()]);
    headings
        .iter()
        .copied()
        .zip(ends)
        .map(|(start, end)| start..end)
        .collect()
}

/// Where new lines and scenes come from.
pub struct Material {
    speeches: Vec<Vec<(ParaKind, String)>>,
    actions: Vec<String>,
    scenes: Vec<Vec<(ParaKind, String)>>,
    words: Vec<String>,
}

impl Material {
    pub fn new(shape: &[(ParaKind, String)]) -> Self {
        let paras = script(shape, &mut Random(1));
        let part = |range: Range<usize>| shape[range].to_vec();
        let mut speeches = vec![];
        let mut actions = vec![];
        for block in blocks(&paras) {
            let first = &paras[block.start];
            if first.kind == ParaKind::Character && block.len() > 1 {
                speeches.push(part(block));
            } else if first.kind == ParaKind::Action && !first.text.is_empty() {
                actions.push(first.text.clone());
            }
        }
        let scenes = scenes(&paras).into_iter().filter(|scene| scene.len() < 40);
        let words = actions.iter().flat_map(|text| text.split_whitespace());
        Self {
            words: words.map(str::to_owned).collect(),
            scenes: scenes.map(part).collect(),
            speeches,
            actions,
        }
    }
}

/// What somebody may do to a script.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Edit {
    Touch,
    Retype,
    Replace,
    MoveScene,
    MoveLines,
    MovePartOfScene,
    Rename,
    Split,
    Join,
    RemoveScene,
    RemoveLines,
    AddLines,
    AddScene,
    ChangeKind,
    LayOutAnew,
    CopyScene,
    SwapScenesWithOneHeading,
    MoveAndEditScene,
    Mark,
}

impl Edit {
    pub const ALL: [Self; 19] = [
        Self::Touch,
        Self::Retype,
        Self::Replace,
        Self::MoveScene,
        Self::MoveLines,
        Self::MovePartOfScene,
        Self::Rename,
        Self::Split,
        Self::Join,
        Self::RemoveScene,
        Self::RemoveLines,
        Self::AddLines,
        Self::AddScene,
        Self::ChangeKind,
        Self::LayOutAnew,
        Self::CopyScene,
        Self::SwapScenesWithOneHeading,
        Self::MoveAndEditScene,
        Self::Mark,
    ];

    /// What people do most, as it is used for random versions.
    pub const USUAL: [Self; 18] = [
        Self::Touch,
        Self::Touch,
        Self::Retype,
        Self::Replace,
        Self::MoveScene,
        Self::MoveLines,
        Self::MovePartOfScene,
        Self::Split,
        Self::Join,
        Self::RemoveLines,
        Self::RemoveLines,
        Self::RemoveScene,
        Self::AddLines,
        Self::AddLines,
        Self::AddScene,
        Self::ChangeKind,
        Self::Rename,
        Self::Mark,
    ];
}

/// Which paragraphs were cut from one another, joined or copied.
#[derive(Clone, Debug, Default)]
pub struct Kinship {
    belongs_to: HashMap<ParaId, ParaId>,
    /// Both ways round. Two people may join one line to two others.
    links: HashMap<ParaId, Vec<ParaId>>,
}

impl Kinship {
    pub fn note(&mut self, para: ParaId, belongs_to: ParaId) {
        self.belongs_to.insert(para, belongs_to);
        self.links.entry(para).or_default().push(belongs_to);
        self.links.entry(belongs_to).or_default().push(para);
    }

    pub fn of(&self, para: ParaId) -> Option<ParaId> {
        self.belongs_to.get(&para).copied()
    }

    /// One paragraph that stands for all that have to do with each other.
    pub fn root(&self, para: ParaId) -> ParaId {
        let mut kin = vec![para];
        let mut done = 0;
        while let Some(next) = kin.get(done) {
            let links = self.links.get(next).into_iter().flatten();
            let new: Vec<ParaId> = links.filter(|link| !kin.contains(link)).copied().collect();
            kin.extend(new);
            done += 1;
        }
        kin.into_iter().min().unwrap_or(para)
    }
}

const SHORT: [&str; 14] = [
    "Yes.",
    "No.",
    "What?",
    "Okay.",
    "Thank you.",
    "I know.",
    "Why?",
    "Come on.",
    "Right.",
    "Hello?",
    "Sorry.",
    "Wait.",
    "I don't know.",
    "Please.",
];
const PLACES: [&str; 6] = ["HOUSE", "KITCHEN", "CAR", "STREET", "OFFICE", "BAR"];

/// Names that no script has. A character that was renamed can be told by them.
const NEW_NAMES: [[&str; 5]; 2] = [
    ["MAR", "TOB", "LEN", "ODE", "KIR"],
    ["CUS", "IAS", "NART", "TTE", "STEN"],
];

/// Whether a word has a new name in it. The old name may have been a part of a longer word: if a baker gets
/// another name, so does his bakery.
pub fn is_new_name(word: &str) -> bool {
    let word = word.to_uppercase();
    let starts = NEW_NAMES[0].iter();
    let mut ends = starts.filter_map(|start| word.split_once(start));
    ends.any(|(_, rest)| NEW_NAMES[1].iter().any(|end| rest.starts_with(end)))
}

/// Somebody at work on a script.
pub struct Editor<'a> {
    pub script: Script,
    pub kinship: Kinship,
    pub material: &'a Material,
    pub random: Random,
}

impl<'a> Editor<'a> {
    pub fn new(script: &[Paragraph], material: &'a Material, random: Random) -> Self {
        Self {
            script: script.to_vec(),
            kinship: Kinship::default(),
            material,
            random,
        }
    }

    /// Does one of the usual things a number of times.
    pub fn edit(&mut self, times: usize) {
        for _ in 0..times {
            let edit = *self.random.pick(&Edit::USUAL);
            self.apply(edit);
        }
    }

    /// Applies an edit where the script has a place for it.
    pub fn apply(&mut self, edit: Edit) {
        if self.script.len() < 4 {
            return;
        }
        let done = match edit {
            Edit::Touch | Edit::Retype | Edit::Replace => self.change_words(edit),
            Edit::MoveScene | Edit::MoveAndEditScene | Edit::RemoveScene | Edit::CopyScene => {
                self.take_scene(edit)
            }
            Edit::SwapScenesWithOneHeading => self.swap_scenes_with_one_heading(),
            Edit::MovePartOfScene => self.move_part_of_scene(),
            Edit::Rename => self.rename(),
            Edit::Split => self.split(),
            Edit::Join => self.join(),
            Edit::RemoveLines | Edit::MoveLines => self.take_lines(edit),
            Edit::AddLines => self.add_lines(),
            Edit::AddScene => self.add_scene(),
            Edit::ChangeKind => self.change_kind(),
            Edit::LayOutAnew => self.lay_out_anew(),
            Edit::Mark => self.mark(),
        };
        // There may be no place for it, which is fine.
        let _ = done;
    }

    fn para(&mut self, kind: ParaKind, text: &str) -> Paragraph {
        let text = text.to_owned();
        let id = self.random.id();
        Paragraph { id, kind, text }
    }

    /// A line that somebody would work on.
    fn some_line(&mut self) -> Option<usize> {
        (0..40)
            .map(|_| self.random.below(self.script.len()))
            .find(|n| {
                let para = &self.script[*n];
                matches!(para.kind, ParaKind::Action | ParaKind::Dialogue) && !para.text.is_empty()
            })
    }

    fn change_words(&mut self, edit: Edit) -> Option<()> {
        let line = self.some_line()?;
        let count = self.script[line].text.split(' ').count();
        let changes = match edit {
            Edit::Touch => self.random.between(1, 2),
            Edit::Retype => (count * self.random.between(25, 54) / 100).max(1),
            _ => {
                let is_action = self.script[line].kind == ParaKind::Action;
                self.script[line].text = if is_action {
                    self.random.pick(&self.material.actions).clone()
                } else {
                    let speech = self.random.pick(&self.material.speeches);
                    speech.last()?.1.clone()
                };
                return Some(());
            }
        };
        let text = self.script[line].text.clone();
        let mut words: Vec<&str> = text.split(' ').collect();
        for _ in 0..changes {
            let at = self.random.below(words.len());
            let word = self.random.pick(&self.material.words);
            match self.random.below(4) {
                0 => words.insert(at, word),
                1 if words.len() > 2 => {
                    words.remove(at);
                }
                _ => words[at] = word,
            }
        }
        self.script[line].text = words.join(" ");
        Some(())
    }

    fn take_scene(&mut self, edit: Edit) -> Option<()> {
        let scenes_before = scenes(&self.script);
        if scenes_before.len() < 3 {
            return None;
        }
        let which = self.random.below(scenes_before.len());
        let range = scenes_before[which].clone();
        let mut scene: Script = if edit == Edit::CopyScene {
            self.script[range].to_vec()
        } else {
            self.script.drain(range).collect()
        };
        if edit == Edit::RemoveScene {
            return Some(());
        }
        if edit == Edit::CopyScene {
            for para in &mut scene {
                let copy = self.random.id();
                self.kinship.note(copy, para.id);
                para.id = copy;
            }
        }
        if edit == Edit::MoveAndEditScene {
            let rest = scene.split_off(1);
            let count = (rest.len() / 4).max(1);
            let whole = std::mem::replace(&mut self.script, rest);
            for _ in 0..count {
                let usual = [
                    Edit::Touch,
                    Edit::Touch,
                    Edit::Retype,
                    Edit::AddLines,
                    Edit::RemoveLines,
                ];
                let edit = *self.random.pick(&usual);
                self.apply(edit);
            }
            scene.append(&mut std::mem::replace(&mut self.script, whole));
        }
        // It goes in front of another scene, or to the end. A copy goes somewhere below.
        let scenes = scenes(&self.script);
        let to = if edit == Edit::CopyScene {
            self.random.between(which + 1, scenes.len())
        } else {
            let to = self.random.below(scenes.len() + 1);
            if to == which {
                (to + 1) % (scenes.len() + 1)
            } else {
                to
            }
        };
        let at = scenes
            .get(to)
            .map_or(self.script.len(), |scene| scene.start);
        self.script.splice(at..at, scene);
        Some(())
    }

    fn swap_scenes_with_one_heading(&mut self) -> Option<()> {
        let mut by_heading: BTreeMap<&str, Vec<Range<usize>>> = BTreeMap::new();
        for scene in scenes(&self.script) {
            let heading = &self.script[scene.start].text;
            by_heading.entry(heading).or_default().push(scene);
        }
        let several: Vec<_> = by_heading
            .into_values()
            .filter(|all| all.len() > 1)
            .collect();
        if several.is_empty() {
            return None;
        }
        let scenes = self.random.pick(&several);
        let first = self.random.below(scenes.len() - 1);
        let (one, other) = (scenes[first].clone(), scenes[first + 1].clone());
        self.script = [
            &self.script[..one.start],
            &self.script[other.clone()],
            &self.script[one.end..other.start],
            &self.script[one.clone()],
            &self.script[other.end..],
        ]
        .concat();
        Some(())
    }

    fn move_part_of_scene(&mut self) -> Option<()> {
        let all = scenes(&self.script);
        if all.len() < 3 {
            return None;
        }
        let scene = self.random.pick(&all).clone();
        let blocks = blocks(&self.script).into_iter();
        let inside: Vec<_> = blocks
            .filter(|block| scene.contains(&block.start))
            .skip(1)
            .collect();
        if inside.len() < 3 {
            return None;
        }
        let first = self.random.between(1, inside.len() - 1);
        let part: Script = self.script.drain(inside[first].start..scene.end).collect();
        let to = self.random.pick(&scenes(&self.script)).end;
        self.script.splice(to..to, part);
        Some(())
    }

    fn names(&self) -> Vec<String> {
        let names = self
            .script
            .iter()
            .filter(|para| para.kind == ParaKind::Character);
        names.map(|para| para.text.clone()).collect()
    }

    fn rename(&mut self) -> Option<()> {
        let names = self.names();
        if names.is_empty() {
            return None;
        }
        let old = self
            .random
            .pick(&names)
            .split('(')
            .next()?
            .trim()
            .to_owned();
        let has_capitals = old.to_lowercase() != old;
        let is_heading = old.split(' ').any(check::is_page_or_panel);
        if old.chars().count() < 2 || !has_capitals || is_heading {
            return None;
        }
        let new = NEW_NAMES.map(|parts| *self.random.pick(&parts)).concat();
        let in_text = |name: &str| {
            let mut letters = name.chars();
            let first = letters.next().into_iter().flat_map(char::to_uppercase);
            first
                .chain(letters.flat_map(char::to_lowercase))
                .collect::<String>()
        };
        for para in &mut self.script {
            para.text = para.text.replace(&old, &new);
            if old.chars().count() > 2 {
                para.text = para.text.replace(&in_text(&old), &in_text(&new));
            }
        }
        Some(())
    }

    fn split(&mut self) -> Option<()> {
        let line = self.some_line()?;
        let text = self.script[line].text.clone();
        let spaces: Vec<usize> = text.match_indices(' ').map(|(at, _)| at).collect();
        if spaces.len() < 6 || text.contains('\n') {
            return None;
        }
        let ends = spaces.iter().copied();
        let ends: Vec<usize> = ends
            .filter(|at| text[..*at].ends_with(['.', '?', '!']))
            .collect();
        let at = if ends.is_empty() {
            spaces[self.random.between(2, spaces.len() - 3)]
        } else {
            *self.random.pick(&ends)
        };
        let kind = self.script[line].kind;
        let rest = self.para(kind, &text[at + 1..]);
        self.kinship.note(rest.id, self.script[line].id);
        let mut pieces = vec![rest];
        if kind == ParaKind::Dialogue {
            // In a file a speech can only be cut by something that comes between.
            let mut above = self.script[..line].iter().rev();
            let name = above.find(|para| para.kind == ParaKind::Character)?.clone();
            let again = self.para(ParaKind::Character, &name.text);
            self.kinship.note(again.id, name.id);
            let action = self.random.pick(&self.material.actions).clone();
            let between = self.para(ParaKind::Action, &action);
            pieces.splice(0..0, [between, again]);
        }
        self.script[line].text.truncate(at);
        self.script.splice(line + 1..line + 1, pieces);
        Some(())
    }

    fn join(&mut self) -> Option<()> {
        let blocks = blocks(&self.script);
        let pairs = blocks
            .windows(2)
            .map(|pair| (pair[0].clone(), pair[1].clone()));
        let can_join = |(one, other): &(Range<usize>, Range<usize>)| {
            let (first, second) = (&self.script[one.clone()], &self.script[other.clone()]);
            let are_actions =
                first[0].kind == ParaKind::Action && second[0].kind == ParaKind::Action;
            let are_speeches = first[0].kind == ParaKind::Character
                && first
                    .last()
                    .is_some_and(|para| para.kind == ParaKind::Dialogue)
                && second.len() == 2
                && second[1].kind == ParaKind::Dialogue;
            let have_words = first.iter().chain(second).all(|para| !para.text.is_empty());
            have_words && (are_actions || are_speeches)
        };
        let pairs: Vec<_> = pairs.filter(can_join).collect();
        if pairs.is_empty() {
            return None;
        }
        let (one, other) = self.random.pick(&pairs).clone();
        let gone: Script = self.script.drain(other).collect();
        let kept = &mut self.script[one.end - 1];
        kept.text = format!("{} {}", kept.text, gone.last()?.text);
        let (first, last) = (self.script[one.start].id, self.script[one.end - 1].id);
        self.kinship.note(gone.last()?.id, last);
        if gone.len() > 1 {
            self.kinship.note(gone[0].id, first);
        }
        Some(())
    }

    fn take_lines(&mut self, edit: Edit) -> Option<()> {
        let all = blocks(&self.script);
        let first = self.random.below(all.len());
        let last = (first + self.random.below(4)).min(all.len() - 1);
        let range = all[first].start..all[last].end;
        let has_heading = |para: &Paragraph| starts_scene(para.kind);
        if self.script[range.clone()].iter().any(has_heading) || range.len() == self.script.len() {
            return None;
        }
        let lines: Script = self.script.drain(range).collect();
        if edit == Edit::RemoveLines {
            return Some(());
        }
        let left = blocks(&self.script);
        let to = if self.random.percent(60) {
            let from = if self.random.one_in(2) { 9 } else { 0 };
            (first + self.random.between(1, 8))
                .saturating_sub(from)
                .min(left.len() - 1)
        } else {
            self.random.below(left.len())
        };
        let to = left[to].end;
        self.script.splice(to..to, lines);
        Some(())
    }

    fn add_lines(&mut self) -> Option<()> {
        let to = self.random.pick(&blocks(&self.script)).end;
        let names = self.names();
        let mut lines = vec![];
        for _ in 0..self.random.between(1, 4) {
            if self.random.percent(35) || names.is_empty() {
                let text = self.random.pick(&self.material.actions).clone();
                lines.push(self.para(ParaKind::Action, &text));
                continue;
            }
            let name = self.random.pick(&names).clone();
            lines.push(self.para(ParaKind::Character, &name));
            if self.random.percent(30) {
                let text = *self.random.pick(&SHORT);
                lines.push(self.para(ParaKind::Dialogue, text));
            } else {
                for (kind, text) in &self.random.pick(&self.material.speeches)[1..] {
                    lines.push(self.para(*kind, text));
                }
            }
        }
        self.script.splice(to..to, lines);
        Some(())
    }

    fn add_scene(&mut self) -> Option<()> {
        let all = scenes(&self.script);
        if all.is_empty() {
            return None;
        }
        let to = self.random.pick(&all).end;
        // More often than not it plays where another one does.
        let heading = if self.random.percent(60) {
            self.script[self.random.pick(&all).start].text.clone()
        } else {
            format!("INT. {} - DAY", self.random.pick(&PLACES))
        };
        let shape = self.random.pick(&self.material.scenes);
        let mut scene = script(shape, &mut self.random);
        if scene[0].kind == ParaKind::SceneHeading {
            scene[0].text = heading;
        }
        self.script.splice(to..to, scene);
        Some(())
    }

    fn change_kind(&mut self) -> Option<()> {
        let line = (0..40)
            .map(|_| self.random.below(self.script.len()))
            .find(|n| {
                let para = &self.script[*n];
                let kinds = [
                    ParaKind::Action,
                    ParaKind::SceneHeading,
                    ParaKind::Centered,
                    ParaKind::Transition,
                ];
                kinds.contains(&para.kind) && !para.text.is_empty() && !para.text.contains('\n')
            })?;
        self.script[line].kind = match self.script[line].kind {
            ParaKind::Action => *self.random.pick(&[
                ParaKind::Centered,
                ParaKind::Note,
                ParaKind::Synopsis,
                ParaKind::Transition,
                ParaKind::Section(2),
                ParaKind::Lyric,
                ParaKind::SceneHeading,
            ]),
            _ => ParaKind::Action,
        };
        Some(())
    }

    /// Colors or numbers a scene, or puts a note into a line.
    fn mark(&mut self) -> Option<()> {
        let all = scenes(&self.script);
        let is_heading = !all.is_empty() && self.random.one_in(2);
        let line = if is_heading {
            self.random.pick(&all).start
        } else {
            self.some_line()?
        };
        let mark = if is_heading {
            *self.random.pick(&["[[COLOR RED]]", "[[blue]]", "#12A#"])
        } else {
            *self.random.pick(&["[[check this]]", "/* or not */"])
        };
        let text = &mut self.script[line].text;
        *text = format!("{} {mark}", text.trim_end());
        Some(())
    }

    /// What another program does to a whole file: quotes, dashes, spaces, line breaks and blank lines.
    pub fn lay_out_anew(&mut self) -> Option<()> {
        let random = &mut self.random;
        let (quotes, dashes, spaces) = (random.percent(60), random.percent(50), random.percent(60));
        let (wraps, capitals, continued) =
            (random.percent(40), random.percent(50), random.percent(50));
        let blank_lines = random.below(3);
        let mut last_name = String::new();
        for para in &mut self.script {
            let mut text = std::mem::take(&mut para.text);
            if quotes {
                text = if text.contains(['’', '“', '”']) {
                    text.replace('’', "'").replace(['“', '”'], "\"")
                } else {
                    text.replace('\'', "’")
                };
            }
            if dashes {
                text = if text.contains('—') {
                    text.replace('—', " -- ")
                } else {
                    text.replace(" -- ", "—")
                };
            }
            if spaces {
                let lines = text.split('\n');
                let lines = lines.map(|line| line.split(' ').filter(|word| !word.is_empty()));
                let lines: Vec<_> = lines
                    .map(|words| words.collect::<Vec<_>>().join(" "))
                    .collect();
                text = lines.join("\n");
            }
            match para.kind {
                ParaKind::SceneHeading => {
                    if capitals && !text.contains("[[") {
                        text = text.to_uppercase();
                    }
                    last_name.clear();
                }
                ParaKind::Character => {
                    let name = text.clone();
                    if continued && name == last_name && !name.contains('(') {
                        text += " (CONT'D)";
                    }
                    last_name = name;
                }
                ParaKind::Action if wraps => text = wrapped(&text, 60),
                ParaKind::Dialogue if wraps => text = wrapped(&text, 35),
                _ => {}
            }
            para.text = text;
        }
        let is_blank = |para: &Paragraph| para.text.is_empty() && para.kind != ParaKind::PageBreak;
        if blank_lines == 0 {
            self.script.retain(|para| !is_blank(para));
        }
        if blank_lines == 1 {
            let mut spaced = vec![];
            for para in std::mem::take(&mut self.script) {
                if !is_spoken(para.kind) && self.random.one_in(2) {
                    spaced.push(self.para(ParaKind::Action, ""));
                }
                spaced.push(para);
            }
            self.script = spaced;
        }
        Some(())
    }
}

/// Breaks lines so that none is longer than this, if its words allow.
fn wrapped(text: &str, width: usize) -> String {
    let mut lines = String::new();
    let mut length = 0;
    for word in text.split_inclusive(' ') {
        let count = word.trim_end().chars().count();
        if length > 0 && length + count > width && !lines.ends_with('\n') {
            lines.truncate(lines.trim_end_matches(' ').len());
            lines.push('\n');
            length = 0;
        }
        lines.push_str(word);
        length += word.chars().count();
    }
    lines
}
