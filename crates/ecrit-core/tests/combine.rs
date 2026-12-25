// SPDX-License-Identifier: GPL-3.0-or-later
//! Taking in a changed file, from the bytes on disk to the live script and back. The ten hard cases are
//! those of `openspec/research/2026-12-24-outside-changes.md`.
mod common;

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;

use common::plain;
use ecrit_core::combine::{Combined, Finding, Version, combine, commands};
use ecrit_core::fountain::{read, write};
use ecrit_core::{Origin, ParaId, ParaKind, Paragraph, Place, Selection, Session};

/// Writes a script the short way: a name and its line in one row, and no blank lines between rows.
fn file(short: &str) -> String {
    let rows = short.trim().lines().map(str::trim);
    let rows = rows.map(|row| {
        let speech = row.split_once(": ");
        let is_name = |name: &str| !name.contains("[[") && name.to_uppercase() == name;
        let speech = speech.filter(|(name, _)| is_name(name));
        speech.map_or(row.to_owned(), |(name, line)| format!("{name}\n{line}"))
    });
    rows.collect::<Vec<_>>().join("\n\n") + "\n"
}

fn file_version(short: &str) -> Version {
    Version::of_file(&read(file(short).as_bytes()).unwrap())
}

fn go(shared: Option<&Version>, one: &Version, other: &Version) -> Combined {
    combine(shared, one, other, &AtomicBool::new(false)).unwrap()
}

/// The short way back.
fn short(paras: &[Paragraph]) -> String {
    let mut rows: Vec<String> = vec![];
    for para in paras {
        match para.kind {
            ParaKind::Note => rows.push(format!("[[{}]]", para.text)),
            ParaKind::Dialogue => {
                let name = rows.pop().unwrap_or_default();
                rows.push(format!("{name}: {}", para.text));
            }
            _ => rows.push(para.text.clone()),
        }
    }
    rows.join("\n")
}

/// What the findings say, with the first words of each paragraph in place of its ID.
fn told(combined: &Combined, versions: &[&Version]) -> Vec<String> {
    let mut words: HashMap<ParaId, String> = HashMap::new();
    let all = versions.iter().flat_map(|version| &version.paras);
    for para in all.chain(&combined.paras) {
        let first: Vec<&str> = para.text.split(' ').take(4).collect();
        words.insert(para.id, first.join(" "));
    }
    let one = |id: &ParaId| words.get(id).cloned().unwrap_or_else(|| "?".to_owned());
    let all = |ids: &[ParaId]| ids.iter().map(one).collect::<Vec<_>>().join(" | ");
    let findings = combined.findings.iter().map(|finding| match finding {
        Finding::Changed { para, by } => format!("{by:?} changed {}", one(para)),
        Finding::Added { paras, by } => format!("{by:?} added {}", all(paras)),
        Finding::Removed { paras, by } => format!("{by:?} removed {}", all(paras)),
        Finding::Moved { paras, by } => format!("{by:?} moved {}", all(paras)),
        Finding::Split { para, pieces, by } => {
            format!("{by:?} split {} / {}", one(para), all(pieces))
        }
        Finding::Joined { para, gone, by } => {
            format!("{by:?} joined {} + {}", one(para), all(gone))
        }
        Finding::Renamed {
            from,
            to,
            by,
            still,
        } => format!("{by:?} renamed {from} to {to}, still in: {}", all(still)),
        Finding::TwoVersions { stands, note } => {
            format!("two versions: {}, {}", one(stands), one(note))
        }
        Finding::TwoKinds { para } => format!("two kinds: {}", one(para)),
        Finding::TwoPlaces { para } => format!("two places: {}", one(para)),
        Finding::BothAdded { first, second } => {
            format!("both added: {}, {}", one(first), one(second))
        }
        Finding::Kept { paras, removed_by } => {
            format!("{removed_by:?} removed, but kept: {}", all(paras))
        }
        Finding::NotCut { para, by } => format!("{by:?} not cut: {}", one(para)),
        Finding::TitlePage { key, by, note } => format!("{by:?} title {key} {}", note.is_some()),
        Finding::Unknown { paras, by } => format!("only on {by:?}: {}", all(paras)),
    });
    findings.collect()
}

/// Goes the whole way: the live script and the file on disk are read, combined both ways round, taken into
/// the session in one step, written, and read again.
#[track_caller]
fn check(shared: Option<&str>, here: &str, disk: &str, wanted: &str, findings: &[&str]) {
    let shared = shared.map(|shared| Version {
        ids_are_known: true,
        ..file_version(shared)
    });
    let opened = read(file(here).as_bytes()).unwrap();
    let mut session = Session::new(opened.paras.clone());
    let start = plain(session.document().paragraphs());
    let one = Version::of_script(&session.snapshot(), &opened.source);
    assert_eq!(
        one.paras, start,
        "a script that was just read comes back as it is"
    );
    let other = file_version(disk);
    let combined = go(shared.as_ref(), &one, &other);
    let wanted: Vec<&str> = wanted.trim().lines().map(str::trim).collect();
    let wanted = wanted.join("\n");
    assert_eq!(short(&combined.paras), wanted);

    let swapped = go(shared.as_ref(), &other, &one);
    assert_eq!(swapped.paras, combined.paras);
    let hashed = Version {
        ids_are_known: false,
        ..one.clone()
    };
    let hashed = go(None, &hashed, &hashed).paras;
    let hashed_other = go(None, &other, &other).paras;
    let [hashed, hashed_other] = [hashed, hashed_other].map(|paras| Version {
        paras,
        ..Version::default()
    });
    let mut versions = vec![&hashed, &hashed_other];
    versions.extend(&shared);
    assert_eq!(told(&combined, &versions), findings);
    assert_eq!(swapped.findings.len(), combined.findings.len());

    let changes = commands(&session.snapshot(), &combined).unwrap();
    let place = |para: &Paragraph| {
        Selection::cursor(Place {
            para: para.id,
            at: 0,
        })
    };
    let has_changes = !changes.commands.is_empty();
    if has_changes {
        let mut after = session.document().clone();
        after.apply_all(&changes.commands).unwrap();
        let after = place(&after.paragraphs()[0]);
        let origin = Origin::OutsideFile;
        session
            .run(changes.commands, origin, 0, place(&start[0]), after)
            .unwrap();
    }
    assert_eq!(short(&plain(session.document().paragraphs())), wanted);
    let written = write(&session.snapshot(), &opened.source);
    assert_eq!(short(&read(&written.file).unwrap().paras), wanted);

    // Once more, with either version, and with each of them as the one that is shared.
    let result = Version {
        paras: combined.paras.clone(),
        ..other.clone()
    };
    for side in [&one, &other] {
        let again = go(shared.as_ref(), &result, side);
        assert_eq!(short(&again.paras), wanted, "again");
        let newer = go(Some(side), &result, side);
        assert_eq!(short(&newer.paras), wanted, "with it as the shared one");
    }
    if has_changes {
        session.undo(1).unwrap();
        assert_eq!(plain(session.document().paragraphs()), start);
    }
}

#[test]
fn hard_1_one_line_changed_on_both_sides() {
    check(
        Some("INT. KITCHEN\nANNA: He said he would be here by noon."),
        "INT. KITCHEN\nANNA: He said he would be here by noon, and he is not.",
        "INT. KITCHEN\nANNA: He swore he would be here by noon.",
        "INT. KITCHEN\nANNA: He said he would be here by noon, and he is not.
        [[Other version: He swore he would be here by noon.]]",
        &["two versions: He said he would, Other version: He swore"],
    );
}

#[test]
fn hard_2_one_line_written_anew_on_both_sides() {
    check(
        Some("INT. KITCHEN\nANNA: He said he would be here by noon."),
        "INT. KITCHEN\nANNA: Three hours I have been standing here.",
        "INT. KITCHEN\nANNA: Noon, my foot.",
        "INT. KITCHEN\nANNA: Three hours I have been standing here.\nANNA: Noon, my foot.",
        &[
            "One added ANNA | Three hours I have",
            "Both removed ANNA | He said he would",
            "Other added ANNA | Noon, my foot.",
            "both added: ANNA, ANNA",
        ],
    );
}

#[test]
fn hard_3_a_scene_cut_on_disk_and_changed_here() {
    let kitchen = "INT. KITCHEN\nANNA: He said he would be here by noon.";
    let harbor = "EXT. HARBOR\nBEN: I can't go back there after";
    let here = format!("{kitchen}\n{harbor} last night.");
    check(
        Some(&format!("{kitchen}\n{harbor} what she said.")),
        &here,
        kitchen,
        &here,
        &[
            "Other removed, but kept: EXT. HARBOR | BEN | I can't go back",
            "One changed I can't go back",
        ],
    );
}

#[test]
fn hard_4_a_scene_moved_to_two_places() {
    let hall = "INT. HALL\nThe clock has stopped.";
    let cellar = "INT. CELLAR\nSomething drips.";
    let attic = "INT. ATTIC\nBoxes of old letters.";
    let at_the_end = [hall, attic, cellar].join("\n");
    check(
        Some(&[hall, cellar, attic].join("\n")),
        &[cellar, hall, attic].join("\n"),
        &at_the_end,
        &at_the_end,
        &["two places: INT. CELLAR"],
    );
}

#[test]
fn hard_5_a_new_name_on_disk_and_writing_here() {
    check(
        Some("INT. KITCHEN\nANNA: He said noon.\nBEN: Noon where?\nANNA: Very funny."),
        "INT. KITCHEN\nANNA: He said noon.\nBEN: Noon where?\nANNA: Very funny, Ben.\nAnna laughs.",
        "INT. KITCHEN\nCLARA: He said noon.\nBEN: Noon where?\nCLARA: Very funny.",
        "INT. KITCHEN\nCLARA: He said noon.\nBEN: Noon where?\nCLARA: Very funny, Ben.
        Anna laughs.",
        &[
            "Other renamed ANNA to CLARA, still in: Anna laughs.",
            "One changed Very funny, Ben.",
            "One added Anna laughs.",
        ],
    );
}

#[test]
fn hard_6_a_paragraph_split_on_disk_and_a_word_changed_here() {
    check(
        Some("INT. HALL\nThe lights go out. Somewhere below, a door slams."),
        "INT. HALL\nThe lights go out. Somewhere above, a door slams.",
        "INT. HALL\nThe lights go out.\nSomewhere below, a door slams.",
        "INT. HALL\nThe lights go out.\nSomewhere above, a door slams.",
        &[
            "Other split The lights go out. / Somewhere above, a door",
            "One changed The lights go out.",
        ],
    );
}

#[test]
fn hard_7_one_of_two_equal_lines_is_gone() {
    let disk = "INT. OFFICE\nANNA: All of it?\nBEN: Yes.\nANNA: Would you do it again?";
    let shared = disk.replace("OFFICE\n", "OFFICE\nBEN: Yes.\n");
    let removed = "Other removed BEN | Yes.";
    check(Some(&shared), &shared, disk, disk, &[removed]);
}

#[test]
fn hard_8_a_scene_copied_and_the_upper_one_changed() {
    let shared = "INT. BAR\nBen counts his coins twice.";
    let disk = "INT. BAR\nBen gives up and goes home.\nINT. BAR\nBen counts his coins twice.";
    let added = "Other added INT. BAR | Ben gives up and";
    check(Some(shared), shared, disk, disk, &[added]);
}

#[test]
fn hard_9_no_shared_version() {
    check(
        None,
        "INT. BAR\nBen counts his coins twice.\nA phone rings.",
        "INT. BAR\nBen counts his coins again.\nThe jukebox starts.",
        "INT. BAR\nBen counts his coins again.
        [[Other version: Ben counts his coins twice.]]
        The jukebox starts.\nA phone rings.",
        &[
            "two versions: Ben counts his coins, Other version: Ben counts",
            "only on Other: The jukebox starts.",
            "only on One: A phone rings.",
        ],
    );
}

#[test]
fn hard_10_a_file_from_the_laptop_which_never_saw_todays_line() {
    check(
        Some("INT. KITCHEN\nANNA: He said he would be here by noon."),
        "INT. KITCHEN\nANNA: He said he would be here by noon.\nBEN: I wrote this today.",
        "INT. KITCHEN\nANNA: He said he would be here by one.",
        "INT. KITCHEN\nANNA: He said he would be here by one.\nBEN: I wrote this today.",
        &[
            "Other changed He said he would",
            "One added BEN | I wrote this today.",
        ],
    );
}
