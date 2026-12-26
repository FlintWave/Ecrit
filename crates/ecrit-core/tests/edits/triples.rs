// SPDX-License-Identifier: GPL-3.0-or-later
//! Random triples: a piece of a script, and two versions of it that somebody went on working on.

use ecrit_core::combine::{Combined, Version, combine};
use ecrit_core::{Command, Origin, ParaKind, Paragraph, Place, Selection, Session};
use std::sync::atomic::AtomicBool;

use super::made::{made_comic, made_script};
use super::{
    Edit, Editor, Kinship, Material, Script, is_spoken, number, real_scripts, script, starts_scene,
};
use crate::common::Random;

/// As many edits for each page as in a short piece.
pub fn for_length(edits: usize) -> usize {
    edits * usize::try_from(number("ECRIT_LENGTH", 90).div_ceil(90)).unwrap()
}

/// Scripts to take pieces from, and new lines for three different people.
pub struct Library {
    pub scripts: Vec<Vec<(ParaKind, String)>>,
    pub materials: [Material; 3],
}

impl Library {
    /// The real scripts if there are any, and otherwise made up ones. With "comics" in place of a folder they
    /// are comics.
    pub fn new() -> Self {
        if std::env::var("ECRIT_SCRIPTS").is_ok_and(|folder| folder == "comics") {
            return Self::of_comics();
        }
        let real = real_scripts();
        let find = |name: &str| {
            let script = real.iter().find(|(other, _)| other == name);
            script.map(|(_, script)| script.clone())
        };
        let scripts = [
            "bigfish",
            "Go-Spec",
            "Charlie-white",
            "frankenweenie-dec2010",
            "birthday",
            "ops_iraq_pilot",
        ];
        let others = ["ops_venezuela_pilot", "mostly-genius", "gumshoe"];
        let found: Option<Vec<_>> = scripts.iter().map(|name| find(name)).collect();
        let new: Option<Vec<_>> = others.iter().map(|name| find(name)).collect();
        let (scripts, new) = found.zip(new).unwrap_or_else(|| {
            let mut random = Random(41);
            let mut made = |scenes| made_script(scenes, &mut random);
            (
                (0..3).map(|_| made(30)).collect(),
                (0..3).map(|_| made(25)).collect(),
            )
        });
        let materials: Vec<Material> = new.iter().map(|shape| Material::new(shape)).collect();
        let Ok(materials) = materials.try_into() else {
            panic!("three people")
        };
        Self { scripts, materials }
    }

    pub fn of_comics() -> Self {
        let mut random = Random(43);
        let mut made = |pages| made_comic(pages, &mut random);
        Self {
            scripts: (0..3).map(|_| made(20)).collect(),
            materials: [(); 3].map(|()| Material::new(&made(20))),
        }
    }

    /// A few scenes, small enough that two people often meet in them. With `ECRIT_LENGTH` up to that many
    /// paragraphs.
    pub fn piece(&self, random: &mut Random, least: usize) -> Script {
        let from = random.pick(&self.scripts);
        let most = usize::try_from(number("ECRIT_LENGTH", 90)).unwrap();
        let least = least.max(most / 2 - 45);
        let length = random.between(least, most).min(from.len() - 2);
        let start = random.below(from.len() - length);
        let is_heading = |row: &usize| starts_scene(from[*row].0);
        let start = (start..from.len() - length).find(is_heading).unwrap_or(0);
        let mut end = start + length;
        while from.get(end).is_some_and(|(kind, _)| is_spoken(*kind)) {
            end += 1;
        }
        if from[end - 1].0 == ParaKind::Character {
            end -= 1;
        }
        script(&from[start..end], random)
    }
}

pub struct Triple {
    pub shared: Script,
    pub sides: [Script; 2],
    pub kinship: Kinship,
}

impl Triple {
    pub fn random(library: &Library, seed: u64) -> Self {
        Self::with_edits(library, seed, 1, 8)
    }

    pub fn with_edits(library: &Library, seed: u64, least: usize, most: usize) -> Self {
        let mut random = Random(seed.wrapping_mul(0x2545_f491_4f6c_dd1d) ^ 0x9e37);
        let shared = library.piece(&mut random, 12);
        let mut kinship = Kinship::default();
        let mut work_on =
            |start: &[Paragraph], person: usize, random: &mut Random, times: usize| {
                let mut editor =
                    Editor::new(start, &library.materials[person], Random(random.next()));
                editor.kinship = std::mem::take(&mut kinship);
                editor.edit(times);
                kinship = std::mem::take(&mut editor.kinship);
                let lays_out = random.percent(8);
                if lays_out {
                    editor.kinship = std::mem::take(&mut kinship);
                    editor.apply(Edit::LayOutAnew);
                    kinship = std::mem::take(&mut editor.kinship);
                }
                editor.script
            };
        let [least, most] = [least, most].map(for_length);
        let times = random.between(least, most);
        let one = work_on(&shared, 0, &mut random, times);
        // Now and then both did something the same.
        let (start, times) = if random.percent(10) {
            (one.clone(), random.between(1, 3))
        } else {
            (shared.clone(), random.between(least, most))
        };
        let other = work_on(&start, 1, &mut random, times);
        Self {
            shared,
            sides: [one, other],
            kinship,
        }
    }
}

pub fn version(paras: &[Paragraph], ids_are_known: bool) -> Version {
    Version {
        paras: paras.to_vec(),
        ids_are_known,
        ..Version::default()
    }
}

pub fn combined(
    shared: Option<&[Paragraph]>,
    one: &[Paragraph],
    other: &[Paragraph],
    ids_are_known: bool,
) -> Combined {
    let shared = shared.map(|shared| version(shared, ids_are_known));
    let [one, other] = [one, other].map(|paras| version(paras, ids_are_known));
    combine(shared.as_ref(), &one, &other, &AtomicBool::new(false)).unwrap()
}

/// Runs commands as the app would, with the cursor at the start.
pub fn run(session: &mut Session, commands: Vec<Command>) -> bool {
    let start = |session: &Session| {
        let para = session.document().paragraphs()[0].id;
        Selection::cursor(Place { para, at: 0 })
    };
    let before = start(session);
    let mut document = session.document().clone();
    if document.apply_all(&commands).is_err() {
        return false;
    }
    let para = document.paragraphs()[0].id;
    let after = Selection::cursor(Place { para, at: 0 });
    let [before, after] = [before, after].map(|at| at.within(session.draft()));
    session
        .run(commands, Origin::OutsideFile, 0, before, after)
        .is_ok()
}
