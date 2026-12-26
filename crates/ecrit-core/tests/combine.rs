// SPDX-License-Identifier: GPL-3.0-or-later
//! Taking in a changed file, from the bytes on disk to the live script and back. The ten hard cases are
//! those of `openspec/research/2026-12-24-outside-changes.md`.
mod common;
mod edits;

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;

use common::{field, plain};
use ecrit_core::combine::{Combined, Finding, Version, combine, commands};
use ecrit_core::fountain::{read, write};
use ecrit_core::{
    Document, Field, FieldChange, Fields, Origin, ParaId, ParaKind, Paragraph, PartId, Place,
    Selection, Session,
};
use edits::triples::run;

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
    let mut session = Session::of(opened.draft(PartId::random()));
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
    let draft = session.draft();
    let place = |para: &Paragraph| {
        let at = Selection::cursor(Place {
            para: para.id,
            at: 0,
        });
        at.within(draft)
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

// ---- What the real reader gives

#[test]
fn a_number_a_color_and_a_note_go_with_the_other_sides_words() {
    check(
        Some("INT. HALL - DAY\nA clock ticks fast in here.\nINT. CELLAR - DAY\nSomething drips."),
        "INT. HALL - DAY #12A#\nA clock ticks fast in here. [[too loud?]]\nINT. CELLAR - DAY [[COLOR RED]]
        Something drips.",
        "INT. HALL - NIGHT\nA clock ticks too fast in here.\nINT. CELLAR - DAY #13#\nSomething drips.",
        "INT. HALL - NIGHT #12A#\nA clock ticks too fast in here. [[too loud?]]
        INT. CELLAR - DAY [[COLOR RED]] #13#\nSomething drips.",
        &[
            "Both changed INT. HALL - NIGHT",
            "Both changed A clock ticks too",
            "Both changed INT. CELLAR - DAY",
        ],
    );
}

#[test]
fn a_scene_keeps_its_identity_when_it_is_only_numbered_and_moved() {
    let old = file_version("INT. HALL\nA clock ticks.\nINT. CELLAR\nSomething drips loudly.");
    let new = file_version(
        "INT. CELLAR #2# [[COLOR RED]]\nSomething drips loudly.\nINT. HALL #1#\nA clock ticks.",
    );
    let old = Version {
        ids_are_known: true,
        ..old
    };
    let combined = go(Some(&old), &old, &new);
    let ids = |paras: &[Paragraph]| paras.iter().map(|para| para.id).collect::<Vec<_>>();
    let was = ids(&old.paras);
    assert_eq!(ids(&combined.paras), [was[2], was[3], was[0], was[1]]);
}

#[test]
fn the_other_version_survives_the_file_whatever_is_in_it() {
    let odd = [
        "He said [[check this]] noon, more or less.",
        "He said ]] noon ]]] and /* that */ was [[it.",
        "Before noon\n  \nand after BEAT: noon END_BEAT he said nothing.",
        "~Noon~ > he said <, *noon* and _noon_ and @noon #1#.",
        "窓の外は雨、と彼は言った。",
    ];
    for odd in odd {
        let shared = "INT. KITCHEN\nHe said he would be here by noon.";
        let here = "INT. KITCHEN\nHe said he would certainly be here long before noon, and is not.";
        let version = |text: &str| Version {
            paras: vec![
                Paragraph {
                    id: ParaId::from_u128(1),
                    kind: ParaKind::SceneHeading,
                    text: "INT. KITCHEN".to_owned(),
                },
                Paragraph {
                    id: ParaId::from_u128(2),
                    kind: ParaKind::Action,
                    text: text.to_owned(),
                },
            ],
            ids_are_known: true,
            ..Version::default()
        };
        let line = |text: &str| text.lines().nth(1).unwrap().to_owned();
        let versions = [line(shared), line(here), odd.to_owned()].map(|text| version(&text));
        let [shared, one, other] = &versions;
        let combined = go(Some(shared), one, other);
        assert_eq!(combined.paras.len(), 3, "{odd}");
        let note = &combined.paras[2];
        assert_eq!(note.kind, ParaKind::Note);
        assert!(note.text.starts_with("Other version: "));
        let session = Session::new(combined.paras.clone());
        let written = write(&session.snapshot(), &Default::default());
        assert_eq!(written.stored_differently, [], "{odd}");
        let back = read(&written.file).unwrap();
        assert_eq!(back.paras.len(), 3, "{odd}");
        // Next time it is known, and there is no second one.
        let again = Version {
            paras: back.paras,
            ..Version::default()
        };
        for side in [one, other] {
            let again = go(Some(shared), &again, side);
            assert_eq!(again.paras.len(), 3, "{odd}: {}", short(&again.paras));
        }
    }
}

#[test]
fn a_new_kind_and_new_words_go_together() {
    let para = |number: u128, kind: ParaKind, text: &str| Paragraph {
        id: ParaId::from_u128(number),
        kind,
        text: text.to_owned(),
    };
    let version = |kind: ParaKind, text: &str| Version {
        paras: vec![
            para(1, ParaKind::SceneHeading, "INT. HALL"),
            para(2, kind, text),
            para(3, ParaKind::Action, "Nobody moves."),
        ],
        ids_are_known: true,
        ..Version::default()
    };
    let old = version(ParaKind::Action, "The end of the first part.");
    let centered = version(ParaKind::Centered, "The end of the first part.");
    let changed = version(ParaKind::Action, "The end of the second part.");
    let section = version(ParaKind::Section(2), "The end of the first part.");
    let gone = Version {
        paras: vec![old.paras[0].clone(), old.paras[2].clone()],
        ..old.clone()
    };
    let says = |one: &Version, other: &Version| {
        let combined = go(Some(&old), one, other);
        assert_eq!(combined.paras, go(Some(&old), other, one).paras);
        let findings = told(&combined, &[&old]);
        (combined.paras[1].clone(), findings)
    };
    let (line, findings) = says(&centered, &changed);
    assert_eq!(
        line,
        para(2, ParaKind::Centered, "The end of the second part.")
    );
    assert_eq!(findings, ["Both changed The end of the"]);
    // Two kinds: one of them stands, and that is told. No words are at stake.
    let (line, findings) = says(&centered, &section);
    assert!([ParaKind::Centered, ParaKind::Section(2)].contains(&line.kind));
    assert_eq!(findings, ["two kinds: The end of the"]);
    // A new kind is a change, so what the other side removed stays.
    let (line, findings) = says(&centered, &gone);
    assert_eq!(line.kind, ParaKind::Centered);
    let kept = "Other removed, but kept: The end of the";
    assert_eq!(findings, ["One changed The end of the", kept]);
}

#[test]
fn a_note_on_one_side_does_not_hide_what_is_said_on_the_other() {
    let version = |text: &str| Version::of_file(&read(text.as_bytes()).unwrap());
    let shared = "RONNA\nPin me.\n\nShe leans down to let Claire pin the holly in a crown around her hair.\n";
    // One made a speech of the action, and the other a note.
    let one = version(&shared.replace("me.\n\n", "me.\n"));
    let note = shared.replace("She", "[[She").replace("hair.", "hair.]]");
    let other =
        version(&(note + "\nClaire laughs, and so does everybody else around the table.\n"));
    let combined = go(Some(&version(shared)), &one, &other).paras;
    let kinds: Vec<_> = combined.iter().map(|para| para.kind).collect();
    let wanted = [ParaKind::Character, ParaKind::Dialogue, ParaKind::Action];
    assert_eq!(kinds, wanted);
    assert!(combined[1].text.starts_with("Pin me.\nShe leans down"));
}

#[test]
fn a_file_that_was_only_laid_out_anew_changes_nothing() {
    let sample = include_str!("../../../tests/scripts/screenplay.fountain");
    let opened = read(sample.as_bytes()).unwrap();
    let session = Session::of(opened.draft(PartId::random()));
    let live = Version::of_script(&session.snapshot(), &opened.source);
    assert_eq!(live.paras, opened.paras);
    let curly = |text: &str| {
        text.replace('\'', "’")
            .replace("--", "—")
            .replace("...", "…")
    };
    let wrapped = |text: &str| {
        let lines = text.lines().map(|line| {
            let place = line
                .char_indices()
                .filter(|(at, c)| *at > 40 && *c == ' ')
                .map(|(at, _)| at);
            let is_plain = line.chars().any(char::is_lowercase) && !line.contains("[[");
            match place
                .clone()
                .next()
                .filter(|_| is_plain && !line.starts_with(['.', '#', '=', '!', '>', '~']))
            {
                Some(at) => format!("{}\n{}", &line[..at], &line[at + 1..]),
                None => line.to_owned(),
            }
        });
        lines.collect::<Vec<_>>().join("\n")
    };
    let windows = |text: &str| text.replace('\n', "\r\n");
    let spaced = |text: &str| text.replace("\n\n", "\n\n\n\n");
    type Way<'a> = &'a dyn Fn(&str) -> String;
    let ways: [(&str, Way); 4] = [
        ("quotes", &curly),
        ("lines", &wrapped),
        ("endings", &windows),
        ("blank lines", &spaced),
    ];
    for (name, way) in ways {
        let file = way(sample);
        assert_ne!(file, sample, "{name}");
        let disk = Version::of_file(&read(file.as_bytes()).unwrap());
        let combined = go(Some(&live), &live, &disk);
        let changes = commands(&session.snapshot(), &combined).unwrap();
        assert_eq!(changes.commands, [], "{name}");
        assert_eq!(changes.findings, [], "{name}");
    }
}

#[test]
fn a_dash_changed_on_purpose_is_a_change() {
    check(
        Some("INT. HALL\nThe clock -- broken -- ticks.\nNobody hears it."),
        "INT. HALL\nThe clock -- broken -- ticks.\nNobody hears it.",
        "INT. HALL\nThe clock — broken — ticks.\nNobody hears it.",
        "INT. HALL\nThe clock — broken — ticks.\nNobody hears it.",
        &["Other changed The clock — broken"],
    );
}

#[test]
fn the_numbers_of_comic_pages_are_no_changes() {
    let page = |number: usize, line: &str| format!(".PAGE {number}\n.PANEL 1\n{line}");
    let shared = [
        page(1, "The lamp turns over the water."),
        page(2, "Mara counts the seconds between flashes."),
        page(3, "Nobody has been up here for years."),
    ];
    // A page went in front of all others, so all of them have new numbers.
    let disk = [
        page(1, "A gull lands on the railing."),
        page(2, "The lamp turns over the water."),
        page(3, "Mara counts the seconds between flashes."),
        page(4, "Nobody has been up here for years."),
    ];
    let here = [
        page(1, "The lamp turns over the water."),
        page(2, "Mara counts the seconds between two flashes."),
        page(3, "Nobody has been up here for years."),
    ];
    let wanted = disk
        .join("\n")
        .replace("between", "between two")
        .replace(".PA", "PA");
    check(
        Some(&shared.join("\n")),
        &here.join("\n"),
        &disk.join("\n"),
        &wanted,
        &[
            "Other added PAGE 1",
            "Other added PANEL 1 | A gull lands on",
            "One changed Mara counts the seconds",
        ],
    );
}

#[test]
fn a_comic_page_moves_with_its_panels() {
    let page = |number: usize, lines: [&str; 2]| {
        format!(
            ".PAGE {number}\n.PANEL 1\n{}\n.PANEL 2\n{}",
            lines[0], lines[1]
        )
    };
    let lamp = [
        "The lamp turns over the dark water.",
        "A ship answers with its horn.",
    ];
    let mara = [
        "Mara counts the seconds aloud.",
        "She writes them down in a book.",
    ];
    let shared = [page(1, lamp), page(2, mara)].join("\n");
    let disk = [page(1, mara), page(2, lamp)].join("\n");
    let here = shared.replace("aloud", "under her breath");
    let wanted = disk
        .replace("aloud", "under her breath")
        .replace(".PA", "PA");
    let old = Version {
        ids_are_known: true,
        ..file_version(&shared)
    };
    let combined = go(Some(&old), &file_version(&here), &file_version(&disk));
    assert_eq!(short(&combined.paras), wanted);
    let ids: Vec<ParaId> = old.paras.iter().map(|para| para.id).collect();
    let now: Vec<ParaId> = combined.paras.iter().map(|para| para.id).collect();
    assert_eq!(now, [&ids[5..], &ids[..5]].concat());
}

#[test]
fn writing_without_capitals_or_spaces() {
    // The sample has a scene in each of many languages.
    let sample = include_str!("../../../tests/scripts/languages.fountain");
    let read_text = |text: &str| Version::of_file(&read(text.as_bytes()).unwrap());
    let shared = Version {
        ids_are_known: true,
        ..read_text(sample)
    };
    let scenes: Vec<&str> = sample.split("\n# ").collect();
    assert!(scenes.len() > 8);
    // On disk the scenes stand the other way round, and here every scene has a new line at its end.
    let turned: Vec<&str> = scenes[..1]
        .iter()
        .chain(scenes[1..].iter().rev())
        .copied()
        .collect();
    let disk = turned.join("\n\n# ");
    let combined = go(Some(&shared), &shared, &read_text(&disk));
    let ids = |paras: &[Paragraph]| {
        let shown = paras.iter().filter(|para| !para.text.is_empty());
        let mut ids: Vec<ParaId> = shown.map(|para| para.id).collect();
        ids.sort_unstable();
        ids
    };
    assert_eq!(
        ids(&combined.paras),
        ids(&shared.paras),
        "every paragraph is known again"
    );

    check(
        Some("INT. 居間 - 夜\n窓の外は雨。誰も話さない。\n猫が鳴く。"),
        "INT. 居間 - 夜\n窓の外は大雨。誰も話さない。\n猫が鳴く。",
        "INT. 居間 - 夜\n窓の外は雨。誰も笑わない。\n猫が鳴く。",
        "INT. 居間 - 夜\n窓の外は大雨。誰も話さない。\n[[Other version: 窓の外は雨。誰も笑わない。]]\n猫が鳴く。",
        &["two versions: 窓の外は大雨。誰も話さない。, Other version: 窓の外は雨。誰も笑わない。"],
    );
}

// ---- The rules for combining, each by itself

#[test]
fn words_that_only_one_side_changed_are_taken() {
    check(
        Some("INT. HALL\nThe clock ticks.\nBEN: You are late again."),
        "INT. HALL\nThe old clock ticks.\nBEN: You are late again.",
        "INT. HALL\nThe clock ticks.\nBEN: You are never late.",
        "INT. HALL\nThe old clock ticks.\nBEN: You are never late.",
        &[
            "One changed The old clock ticks.",
            "Other changed You are never late.",
        ],
    );
}

#[test]
fn a_new_name_goes_into_the_other_sides_words() {
    check(
        Some(
            "INT. HALL\nANNA: Is he here yet?\nAnna looks at the clock.\nANNA: He never is, you know.",
        ),
        "INT. HALL\nANNA: Is he here yet?\nAnna looks at the broken clock.\nANNA: He never is, you know.",
        "INT. HALL\nCLARA: Is he here yet?\nClara looks at the clock.\nCLARA: He never is, you know.",
        "INT. HALL\nCLARA: Is he here yet?\nClara looks at the broken clock.\nCLARA: He never is, you know.",
        &[
            "Other renamed Anna to Clara, still in: ",
            "One changed Clara looks at the",
        ],
    );
}

#[test]
fn a_character_with_two_new_names_gets_one_note() {
    check(
        Some("INT. HALL\nANNA: Is he here yet?\nANNA: He never is, you know.\nANNA: Never ever."),
        "INT. HALL\nCLARA: Is he here yet?\nCLARA: He never is, you know.\nCLARA: Never ever.",
        "INT. HALL\nDORA: Is he here yet?\nDORA: He never is, you know.\nDORA: Never ever.",
        "INT. HALL\nCLARA: Is he here yet?\n[[Other version: DORA for CLARA]]
        CLARA: He never is, you know.\nCLARA: Never ever.",
        &["Both renamed ANNA to CLARA, still in: "],
    );
}

#[test]
fn a_join_is_done_with_the_other_sides_words() {
    check(
        Some("INT. HALL\nThe lights go out.\nSomewhere below, a door slams."),
        "INT. HALL\nThe lights go out. Somewhere below, a door slams.",
        "INT. HALL\nThe lights go out.\nSomewhere above, a door slams.",
        "INT. HALL\nThe lights go out. Somewhere above, a door slams.",
        &[
            "One joined The lights go out. + Somewhere below, a door",
            "Other changed The lights go out.",
        ],
    );
}

#[test]
fn a_cut_across_changed_words_is_left_out() {
    check(
        Some("INT. HALL\nThe lights go out all over the house and a door slams."),
        "INT. HALL\nThe lights go out all over\nthe house and a door slams.",
        "INT. HALL\nThe lights go out everywhere in this house and a door slams.",
        "INT. HALL\nThe lights go out everywhere in this house and a door slams.",
        &[
            "One not cut: The lights go out",
            "Other changed The lights go out",
        ],
    );
}

#[test]
fn a_line_that_stays_keeps_its_name_and_its_speech() {
    check(
        Some("INT. HALL\nANNA: Is he here yet, or do we have to wait?\nThe clock ticks."),
        "INT. HALL\nANNA: Is he here yet, or do we all have to wait?\nThe clock ticks.",
        "INT. HALL\nThe clock ticks.",
        "INT. HALL\nANNA: Is he here yet, or do we all have to wait?\nThe clock ticks.",
        &[
            "Other removed, but kept: ANNA | Is he here yet,",
            "One changed Is he here yet,",
        ],
    );
}

#[test]
fn a_line_that_may_have_been_written_anew_elsewhere_stays() {
    let shared = "INT. HALL\nThe clock above the door ticks loudly tonight.\nBen waits.\nINT. BAR\nA phone rings.\nNobody answers.";
    let here = "INT. HALL\nBen waits.\nINT. BAR\nA phone rings.\nThe clock above the door ticks loudly tonight.\nNobody answers.";
    let disk = "INT. HALL\nBen waits.\nINT. BAR\nA phone rings.\nNobody answers.";
    // Nobody can tell whether the writer moved the line, or took it out and wrote it again.
    check(
        Some(shared),
        here,
        disk,
        here,
        &[
            "Other removed, but kept: The clock above the",
            "One moved The clock above the",
        ],
    );
    // The IDs would tell that it was moved. A scene that was moved as a whole is known by all its lines.
    let old = [
        (1, "INT. HALL"),
        (2, "The clock ticks."),
        (3, "Rain."),
        (4, "Ben waits."),
    ];
    let moved = known(&[old[0], old[2], old[3], old[1]]);
    let removed = known(&[old[0], old[2], old[3]]);
    let combined = go(Some(&known(&old)), &moved, &removed);
    assert_eq!(short(&combined.paras), short(&removed.paras));
    let kitchen = "INT. KITCHEN\nThe kettle boils over.\nINT. HALL\nBen waits for the bus.";
    let moved = "INT. HALL\nBen waits for the bus.\nINT. KITCHEN\nThe kettle boils over.";
    let removed = "INT. HALL\nBen waits for the bus.";
    check(
        Some(kitchen),
        moved,
        removed,
        removed,
        &["Other removed INT. KITCHEN | The kettle boils over."],
    );
}

#[test]
fn new_lines_stay_in_their_scene_when_the_other_side_adds_a_scene() {
    check(
        Some("INT. HALL\nThe clock ticks.\nINT. CELLAR\nSomething drips."),
        "INT. HALL\nThe clock ticks.\nA door opens slowly.\nINT. CELLAR\nSomething drips.",
        "INT. HALL\nThe clock ticks.\nEXT. GARDEN\nRain falls on the roses.\nINT. CELLAR\nSomething drips.",
        "INT. HALL\nThe clock ticks.\nA door opens slowly.\nEXT. GARDEN\nRain falls on the roses.
        INT. CELLAR\nSomething drips.",
        &[
            "One added A door opens slowly.",
            "Other added EXT. GARDEN | Rain falls on the",
        ],
    );
}

#[test]
fn a_scene_that_was_moved_takes_new_lines_along() {
    let hall = "INT. HALL\nThe clock ticks in the dark.";
    let cellar = "INT. CELLAR\nSomething drips on the stairs.";
    let attic = "INT. ATTIC\nBoxes of old letters everywhere.";
    let new = "Somebody coughs.";
    check(
        Some(&[hall, cellar, attic].join("\n")),
        &[hall, new, cellar, attic].join("\n"),
        &[cellar, attic, hall].join("\n"),
        &[cellar, attic, hall, new].join("\n"),
        &[
            "Other moved INT. HALL | The clock ticks in",
            "One added Somebody coughs.",
        ],
    );
}

#[test]
fn the_same_new_line_on_both_sides_stands_once() {
    check(
        Some("INT. HALL\nThe clock ticks."),
        "INT. HALL\nThe clock ticks.\nA door opens slowly.\nBEN: Hello?",
        "INT. HALL\nThe clock ticks.\nA door opens slowly.",
        "INT. HALL\nThe clock ticks.\nA door opens slowly.\nBEN: Hello?",
        &["Both added A door opens slowly.", "One added BEN | Hello?"],
    );
}

#[test]
fn nobody_says_the_words_of_another() {
    // Here Anna's name was taken out, and on the disk she got a new line.
    check(
        Some(
            "INT. HALL\nBEN: Where were you all night?\nThe clock ticks.\nANNA: Out with my sister, as always.",
        ),
        "INT. HALL\nBEN: Where were you all night?\nThe clock ticks.",
        "INT. HALL\nBEN: Where were you all night?\nThe clock ticks.\nANNA: Out with my sister and Tom, as always.",
        "INT. HALL\nBEN: Where were you all night?\nThe clock ticks.\nANNA: Out with my sister and Tom, as always.",
        &[
            "One removed, but kept: ANNA | Out with my sister",
            "Other changed Out with my sister",
        ],
    );
}

// ---- The title page

fn with_title(title: &str, script: &str) -> Version {
    let script = file(script);
    let text = if title.is_empty() {
        script
    } else {
        format!("{title}\n\n{script}")
    };
    Version::of_file(&read(text.as_bytes()).unwrap())
}

/// A title page as it stands in a file.
fn page_of(fields: &Fields) -> String {
    let lines = fields.as_slice().iter().map(|field| {
        let is_long = field.text.contains('\n');
        let apart = if is_long { "\n\t" } else { " " };
        format!("{}:{apart}{}", field.name, field.text.replace('\n', "\n\t"))
    });
    lines.collect::<Vec<_>>().join("\n")
}

const UNDER_TITLES: &str = "INT. HALL\nThe clock ticks.";

/// Combines three title pages over one script, and takes the result into the live script. Gives the page, what
/// is above the first scene, and what is told.
#[track_caller]
fn titles(shared: Option<&str>, one: &str, other: &str) -> (String, String, Vec<String>) {
    let live = with_title(one, UNDER_TITLES);
    let shared = shared.map(|title| with_title(title, UNDER_TITLES));
    let other = with_title(other, UNDER_TITLES);
    let combined = go(shared.as_ref(), &live, &other);
    let swapped = go(shared.as_ref(), &other, &live);
    assert_eq!(swapped.fields, combined.fields);
    assert_eq!(swapped.paras, combined.paras);
    let above = short(&combined.paras).replace(UNDER_TITLES, "");
    // The page can be read again, and combining it again changes nothing.
    let page = page_of(&combined.fields);
    if !page.is_empty() {
        assert_eq!(with_title(&page, UNDER_TITLES).fields, combined.fields);
    }
    let result = Version {
        paras: combined.paras.clone(),
        fields: combined.fields.clone(),
        ids_are_known: false,
        ..Version::default()
    };
    for side in [&live, &other] {
        let again = go(shared.as_ref(), &result, side);
        assert_eq!(again.fields, combined.fields);
        assert_eq!(short(&again.paras), short(&combined.paras));
    }
    take_in_titles(one, &combined, |_| {});
    (page, above, told(&combined, &[&live]))
}

/// Takes a combined version into a live script that has two fields of our own, in one step that can be undone.
/// `types` is what the writer did meanwhile. Gives the script and its file after that.
#[track_caller]
fn take_in_titles(
    one: &str,
    combined: &Combined,
    types: impl Fn(&mut Session),
) -> (Document, String) {
    let text = format!("{one}\n\n{}", file(UNDER_TITLES));
    let opened = read(text.trim_start().as_bytes()).unwrap();
    let own = [(":name", "Second draft"), (":color", "blue")];
    let own = own.map(|(name, text)| field(name, text));
    let all = [opened.fields.as_slice(), &own].concat();
    let draft = opened.draft(PartId::random());
    let mut session = Session::of(draft.with_fields(Fields::new(all).unwrap()));
    types(&mut session);
    let start = session.snapshot();
    let changes = commands(&start, combined).unwrap();
    if !changes.commands.is_empty() {
        assert!(run(&mut session, changes.commands));
        let own = |fields: &Fields| -> Vec<Field> {
            let fields = fields.as_slice().iter().filter(|field| field.is_own());
            fields.cloned().collect()
        };
        assert_eq!(own(session.document().fields()), own(start.fields()));
        // Nothing is left to do, and one step back everything is as it was.
        let again = commands(
            &session.snapshot(),
            &go(None, &version_of(&session), &version_of(&session)),
        );
        assert_eq!(again.unwrap().commands, []);
        session.undo(1).unwrap();
        assert_eq!(session.snapshot().fields(), start.fields());
        assert_eq!(session.snapshot().paragraphs(), start.paragraphs());
        session.redo(2).unwrap();
    }
    let file = write(&session.snapshot(), &opened.source).file;
    let file = String::from_utf8(file).unwrap();
    let shown = session.document().fields().as_slice().iter();
    let shown: Vec<_> = shown.filter(|field| !field.is_own()).cloned().collect();
    assert_eq!(read(file.as_bytes()).unwrap().fields.as_slice(), shown);
    (Document::from_snapshot(&session.snapshot()), file)
}

fn version_of(session: &Session) -> Version {
    Version::of_script(&session.snapshot(), &Default::default())
}

#[test]
fn a_title_page_is_combined_field_by_field() {
    let (page, above, findings) = titles(
        Some("Title: The Lamp\nAuthor: Ines Varga\nDraft date: 1 May"),
        "Title: The Lamp\nAuthor: Ines Varga\nDraft date: 2 June",
        "Title: The Last Lamp\nAuthor: Ines Varga\nDraft date: 1 May\nContact:\n\tines@example.org\n\tLisbon",
    );
    let wanted = "Title: The Last Lamp\nAuthor: Ines Varga\nDraft date: 2 June\nContact:\n\tines@example.org\n\tLisbon";
    assert_eq!((page.as_str(), above.as_str()), (wanted, ""));
    let mut findings = findings;
    findings.sort_unstable();
    let wanted = [
        "One title Draft date false",
        "Other title Contact false",
        "Other title Title false",
    ];
    assert_eq!(findings, wanted);
}

#[test]
fn two_versions_of_a_title_leave_a_note_at_the_top() {
    let (page, above, findings) = titles(
        Some("Title: The Lamp\nAuthor: Ines Varga"),
        "Title: The Broken Lamp\nAuthor: Ines Varga",
        "Title: The Last Lamp\nAuthor: Ines Varga",
    );
    assert_eq!(page, "Title: The Broken Lamp\nAuthor: Ines Varga");
    assert_eq!(above, "[[Other version: Title: The Last Lamp]]\n");
    assert_eq!(findings, ["Both title Title true"]);
}

#[test]
fn what_was_chosen_for_a_title_stays_chosen() {
    // The page that is longer goes first. Afterwards it is another one, because it lost its last field.
    let (page, above, _) = titles(
        Some("Title: The Lamp\nContact: somewhere in a street in Lisbon"),
        "Title: The Broken Lamp\nContact: somewhere in a street in Lisbon",
        "Title: The Very Last Lamp",
    );
    assert_eq!(page, "Title: The Broken Lamp");
    assert_eq!(above, "[[Other version: Title: The Very Last Lamp]]\n");
}

#[test]
fn title_pages_that_come_and_go() {
    let page = "Title: The Lamp\nAuthor: Ines Varga";
    let gone = |shared: Option<&str>, one: &str, other: &str| {
        let (page, above, _) = titles(shared, one, other);
        assert_eq!(above, "");
        page
    };
    assert_eq!(gone(Some(""), page, ""), page);
    assert_eq!(gone(Some(page), page, ""), "");
    // Nobody knows whether it was taken out or put in, so it stays.
    assert_eq!(gone(None, page, ""), page);
    // What one side removed or emptied and the other changed stays.
    let changed = "Title: The Lamp\nAuthor: Tom Varga";
    assert_eq!(gone(Some(page), changed, "Title: The Lamp"), changed);
    let emptied = "Title: The Lamp\nAuthor:";
    assert_eq!(gone(Some(page), emptied, changed), changed);
    // If the other side removed it, nobody wants it any more.
    assert_eq!(
        gone(Some(page), emptied, "Title: The Lamp"),
        "Title: The Lamp"
    );
    let long = "Title: The Lamp that nobody lit";
    assert_eq!(gone(Some(page), emptied, long), long);
    // Other quotes, capitals and spaces are taken from the side that changed them.
    for (old, new) in [
        ("Title: Ines' Lamp", "Title: Ines’ Lamp"),
        ("title: The Lamp", "Title: The Lamp"),
    ] {
        assert_eq!(gone(Some(old), new, old), new);
        assert_eq!(gone(Some(old), old, new), new);
    }
    // Without a key that is known at its top it would not be a title page.
    let odd = "Title: The Lamp\nMood: dark";
    let combined = go(
        Some(&with_title(odd, UNDER_TITLES)),
        &with_title("Title: The Lamp\nMood: darker", UNDER_TITLES),
        &with_title(
            &odd.replace("Title: The Lamp\n", "Author: Tom\n"),
            UNDER_TITLES,
        ),
    );
    assert_eq!(page_of(&combined.fields), "Author: Tom\nMood: darker");
    let only_mood = Fields::new(vec![field("Mood", "darker")]).unwrap();
    let combined = Version {
        fields: only_mood,
        ..with_title("", UNDER_TITLES)
    };
    let combined = go(
        Some(&with_title(odd, UNDER_TITLES)),
        &with_title(odd, UNDER_TITLES),
        &combined,
    );
    let (document, file) = take_in_titles(odd, &combined, |_| {});
    assert_eq!(document.fields().get("Mood"), Some("darker"));
    assert_eq!(document.fields().get("Title"), None);
    assert!(file.contains("Mood: darker"), "{file}");
}

#[test]
fn fields_that_changed_places_stay_there() {
    let page = "Title: The Lamp\nCredit: by\nAuthor: Ines\nContact: Lisbon";
    let moved = "Title: The Lamp\nContact: Lisbon\nCredit: by\nAuthor: Ines";
    let changed = page.replace("Ines", "Ines Varga of Lisbon");
    let wanted = "Title: The Lamp\nContact: Lisbon\nCredit: by\nAuthor: Ines Varga of Lisbon";
    for (one, other) in [(moved, changed.as_str()), (&changed, moved)] {
        let (page, above, _) = titles(Some(page), one, other);
        assert_eq!((page.as_str(), above.as_str()), (wanted, ""));
    }
    // A new one stands behind the one that it followed.
    let new = page.replace("Author", "Source: a dream\nAuthor");
    let (page, _, _) = titles(Some(page), moved, &new);
    let wanted = "Title: The Lamp\nContact: Lisbon\nCredit: by\nSource: a dream\nAuthor: Ines";
    assert_eq!(page, wanted);
}

/// The order does not depend on how much either side says, because the result says more than both.
#[test]
fn if_both_changed_the_order_of_the_fields_it_stays_the_same_one() {
    let old = "Title: The Lamp\nCredit: by\nAuthor: Ines\nContact: Lisbon";
    let short = "Title: The Lamp\nContact: Lisbon\nCredit: by\nAuthor: Ines";
    let long = "Title: The Lamp\nAuthor: Ines Varga of Lisbon\nCredit: by\nContact: Lisbon";
    let (page, above, _) = titles(Some(old), short, long);
    let wanted = "Title: The Lamp\nAuthor: Ines Varga of Lisbon\nCredit: by\nContact: Lisbon";
    assert_eq!((page.as_str(), above.as_str()), (wanted, ""));
    let short = "Title: The Lamp\nAuthor: Ines\nCredit: by\nContact: Lisbon";
    let long = "Title: The Lamp\nContact: Porto, near the river\nCredit: by\nAuthor: Ines";
    let (page, above, _) = titles(Some(old), short, long);
    let wanted = "Title: The Lamp\nAuthor: Ines\nCredit: by\nContact: Porto, near the river";
    assert_eq!((page.as_str(), above.as_str()), (wanted, ""));
}

#[test]
fn a_title_that_is_typed_meanwhile_stands() {
    let page = "Title: The Lamp\nAuthor: Ines\nContact: Lisbon";
    let shared = with_title(page, UNDER_TITLES);
    let disk = page.replace("The Lamp", "The Last Lamp") + "\nDraft date: 2 June";
    let combined = go(Some(&shared), &shared, &with_title(&disk, UNDER_TITLES));
    let sets = |name: &'static str, change: FieldChange| {
        move |session: &mut Session| {
            let para = session.document().paragraphs()[0].id;
            let at = Selection::cursor(Place { para, at: 0 }).within(session.draft());
            let draft = session.draft();
            session
                .set_field(at, draft, name, change.clone(), 0)
                .unwrap();
        }
    };
    let above = |document: &Document| document.paragraphs()[0].text.clone();
    // Another field.
    let types = sets("Author", FieldChange::Set("Ines Varga".to_owned()));
    let (now, _) = take_in_titles(page, &combined, types);
    assert_eq!(now.fields().get("Author"), Some("Ines Varga"));
    assert_eq!(now.fields().get("Title"), Some("The Last Lamp"));
    assert_eq!(now.fields().get("Draft date"), Some("2 June"));
    assert_eq!(above(&now), "INT. HALL");
    // The same one. What was typed stands, and the other version is in a note.
    let types = sets("Title", FieldChange::Set("Lamps".to_owned()));
    let (now, _) = take_in_titles(page, &combined, types);
    assert_eq!(now.fields().get("Title"), Some("Lamps"));
    assert_eq!(above(&now), "Other version: Title: The Last Lamp");
    // One that was taken out here and changed there comes back.
    let (now, _) = take_in_titles(page, &combined, sets("Title", FieldChange::Remove));
    assert_eq!(now.fields().get("Title"), Some("The Last Lamp"));
    let (now, _) = take_in_titles(page, &combined, sets("Contact", FieldChange::Remove));
    assert_eq!(now.fields().get("Contact"), None);
    // One of our own is nothing to the title page.
    let (now, _) = take_in_titles(
        page,
        &combined,
        sets(":name", FieldChange::Set("Third".to_owned())),
    );
    assert_eq!(now.fields().get("Title"), Some("The Last Lamp"));
}

#[test]
fn fields_of_our_own_are_never_combined() {
    let own =
        |name: &str| Fields::new(vec![field("Title", "The Lamp"), field(":name", name)]).unwrap();
    let version = |fields: Fields| Version {
        fields,
        ..with_title("", UNDER_TITLES)
    };
    for shared in [
        None,
        Some(version(own("First"))),
        Some(version(Fields::default())),
    ] {
        let combined = go(
            shared.as_ref(),
            &version(own("Second")),
            &version(own("Third")),
        );
        assert_eq!(page_of(&combined.fields), "Title: The Lamp");
        assert_eq!(short(&combined.paras), UNDER_TITLES);
        let about_own = |finding: &String| finding.contains(":name");
        assert!(
            !told(&combined, &[&version(own("Second"))])
                .iter()
                .any(about_own)
        );
    }
}

#[test]
fn a_file_gets_the_combined_title_page_and_nothing_else_changes() {
    for (ending, mark) in [("\n", ""), ("\r\n", "\u{feff}")] {
        let sample = "Title: The Lamp\nAuthor: Ines Varga\n\n\nINT. HALL\n\n  The clock   ticks.\n";
        let sample = mark.to_owned() + &sample.replace('\n', ending);
        let changed = sample.replace("The Lamp", "The Last Lamp");
        let opened = read(sample.as_bytes()).unwrap();
        let mut session = Session::of(opened.draft(PartId::random()));
        let live = Version::of_script(&session.snapshot(), &opened.source);
        let disk = Version::of_file(&read(changed.as_bytes()).unwrap());
        let combined = go(Some(&live), &live, &disk);
        let changes = commands(&session.snapshot(), &combined).unwrap();
        assert_eq!(changes.commands.len(), 1);
        assert!(run(&mut session, changes.commands));
        let written = write(&session.snapshot(), &opened.source);
        assert_eq!(String::from_utf8(written.file).unwrap(), changed);
    }
}

// ---- IDs, and the script as it is saved

#[test]
fn two_computers_give_new_paragraphs_the_same_ids() {
    let shared = file_version("INT. HALL\nThe clock ticks.");
    let shared = Version {
        ids_are_known: true,
        ..shared
    };
    let one = file("INT. HALL\nThe clock ticks.\nA door opens slowly.");
    let other = file("INT. HALL\nThe clock ticks loudly.\nINT. CELLAR\nSomething drips.");
    // On each computer one of the two is the live script, with IDs that only this computer knows.
    let known = |text: &str| Version {
        ids_are_known: true,
        ..Version::of_file(&read(text.as_bytes()).unwrap())
    };
    let unknown = |text: &str| Version::of_file(&read(text.as_bytes()).unwrap());
    let here = go(Some(&shared), &known(&one), &unknown(&other));
    let there = go(Some(&shared), &known(&other), &unknown(&one));
    assert_eq!(here.paras, there.paras);
    assert_eq!(here.paras.len(), 5);
    // Worked out by a few lines of Python from the rule in `new_ids.rs`. They may never change.
    let ids: Vec<String> = here.paras.iter().map(|para| para.id.to_string()).collect();
    let worked_out = [
        "b63bbef7efb8d01768b55bfa5e774612",
        "17ab2e06f508cf74e5f691a362772515",
        "d431ff9a5d08cf6fa4b53e229ef33134",
    ];
    assert_eq!(ids[2..], worked_out);
}

#[test]
fn versions_that_say_the_same_with_other_ids_have_an_order_too() {
    let version = |number: u128| {
        let mut version = file_version("INT. HALL\nThe clock on the wall ticks loudly.");
        version.ids_are_known = true;
        version.paras[0].id = ParaId::from_u128(1);
        version.paras[1].id = ParaId::from_u128(number);
        version
    };
    let mut shared = version(2);
    shared.paras.pop();
    let (one, other) = (version(2), version(3));
    let combined = go(Some(&shared), &one, &other);
    assert_eq!(combined.paras, go(Some(&shared), &other, &one).paras);
    assert_eq!(combined.paras.len(), 2);
    assert!(one.goes_before(&other) != other.goes_before(&one));
}

#[test]
fn ids_from_outside_that_come_twice_do_no_harm() {
    let mut damaged = file_version("INT. HALL\nThe clock ticks.\nBEN: Yes, I heard it.");
    damaged.ids_are_known = true;
    let id = damaged.paras[0].id;
    damaged.paras.iter_mut().for_each(|para| para.id = id);
    let combined = go(Some(&damaged), &damaged, &damaged);
    let mut ids: Vec<ParaId> = combined.paras.iter().map(|para| para.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 4);
}

#[test]
fn a_script_is_compared_as_its_file_will_be_read() {
    let para = |number: u128, kind: ParaKind, text: &str| Paragraph {
        id: ParaId::from_u128(number),
        kind,
        text: text.to_owned(),
    };
    // A file cannot say that these are what they are.
    let script = vec![
        para(1, ParaKind::ComicPage, "PAGE 1"),
        para(2, ParaKind::Dialogue, "Nobody says this."),
        para(3, ParaKind::Character, "MARA"),
        para(4, ParaKind::Dialogue, "Nine."),
        para(5, ParaKind::Dialogue, "Always nine."),
        para(6, ParaKind::Transition, "CUT TO:\nFADE IN:"),
    ];
    let session = Session::new(script);
    let source = Default::default();
    let live = Version::of_script(&session.snapshot(), &source);
    let file = write(&session.snapshot(), &source).file;
    let on_disk = Version::of_file(&read(&file).unwrap());
    let shape = |paras: &[Paragraph]| {
        let shape = paras.iter().map(|para| (para.kind, para.text.clone()));
        shape.collect::<Vec<_>>()
    };
    assert_eq!(shape(&live.paras), shape(&on_disk.paras));
    let numbers: Vec<u128> = live.paras.iter().map(|para| para.id.as_u128()).collect();
    assert_eq!(numbers[..5], [1, 2, 3, 4, 6]);
    assert_eq!(
        Version::of_script(&session.snapshot(), &source).paras,
        live.paras
    );
    // So a file that nobody has touched changes nothing in the script.
    let combined = go(Some(&live), &live, &on_disk);
    let changes = commands(&session.snapshot(), &combined).unwrap();
    assert_eq!((changes.commands, changes.findings), (vec![], vec![]));
}

#[test]
fn cut_text_in_the_second_paragraph_of_a_speech_is_not_lost() {
    let script = [
        (ParaKind::Character, "BAXTER"),
        (ParaKind::Dialogue, "Whatever you say"),
        (
            ParaKind::Dialogue,
            "pal. Just will me your car.\n/* or not */",
        ),
    ];
    let script = script
        .iter()
        .zip(1..)
        .map(|((kind, text), number)| Paragraph {
            id: ParaId::from_u128(number),
            kind: *kind,
            text: (*text).to_owned(),
        });
    // In the file the first two lines are one speech, and the cut text stands by itself.
    let session = Session::new(script.collect());
    let live = Version::of_script(&session.snapshot(), &Default::default());
    assert_eq!(live.paras.len(), 3);
    let disk = "BAXTER\nWhatever you say pal. Just will me your car!\n/* or not */\n";
    let disk = Version::of_file(&read(disk.as_bytes()).unwrap());
    let combined = go(Some(&live), &live, &disk);
    let changes = commands(&session.snapshot(), &combined).unwrap();
    let mut document = session.document().clone();
    document.apply_all(&changes.commands).unwrap();
    let now = plain(document.paragraphs());
    let texts: Vec<&str> = now.iter().map(|para| para.text.as_str()).collect();
    let wanted = [
        "BAXTER",
        "Whatever you say pal. Just will me your car!",
        " or not ",
    ];
    assert_eq!(texts, wanted);
    assert_eq!(now[2].kind, ParaKind::CutText);
}

/// A speech with an empty line of action in it is one speech in its file.
#[test]
fn an_empty_line_in_a_speech_gets_none_of_its_words() {
    let name = (ParaKind::Character, "SHROUD");
    let empty = (ParaKind::Action, "");
    let mobster = (ParaKind::Dialogue, "A small mobster.");
    let last = (ParaKind::Action, "He nods.");
    let below = [name, mobster, empty, last];
    let above = [name, empty, mobster, last];
    for (script, now) in [
        (below, "A small mobster. [[check this]]"),
        (above, "A tall mobster."),
    ] {
        let script = script.into_iter().zip(1..);
        let script = script.map(|((kind, text), number)| Paragraph {
            id: ParaId::from_u128(number),
            kind,
            text: text.to_owned(),
        });
        let session = Session::new(script.collect());
        let live = Version::of_script(&session.snapshot(), &Default::default());
        let disk = format!("SHROUD\n{now}\n\nHe nods.\n");
        let disk = Version::of_file(&read(disk.as_bytes()).unwrap());
        let combined = go(Some(&live), &live, &disk);
        let changes = commands(&session.snapshot(), &combined).unwrap();
        let mut document = session.document().clone();
        document.apply_all(&changes.commands).unwrap();
        let paras = plain(document.paragraphs());
        let said = paras.iter().filter(|para| !para.text.is_empty());
        let said: Vec<_> = said.map(|para| (para.kind, para.text.as_str())).collect();
        assert_eq!(said, [name, (ParaKind::Dialogue, now), last]);
    }
}

#[test]
fn action_that_somebody_made_a_speech_is_one() {
    let version = |paras: &[(u128, ParaKind, &str)]| Version {
        paras: paras
            .iter()
            .map(|(number, kind, text)| Paragraph {
                id: ParaId::from_u128(*number),
                kind: *kind,
                text: (*text).to_owned(),
            })
            .collect(),
        ids_are_known: true,
        ..Version::default()
    };
    // The file cannot say that this is a comic page, so the script is not what its file says.
    let page = (1, ParaKind::ComicPage, "PAGE 1");
    let (name, speech) = (
        (2, ParaKind::Character, "CHARLIE"),
        (3, ParaKind::Dialogue, "Up?"),
    );
    let paras = [page, (4, ParaKind::Action, "And out."), name, speech];
    let session = Session::new(version(&paras).paras);
    let live = Version::of_script(&session.snapshot(), &Default::default());
    let page = (1, ParaKind::SceneHeading, "PAGE 1");
    let disk = version(&[page, name, speech, (4, ParaKind::Dialogue, "And out.")]);
    let changes = commands(&session.snapshot(), &go(Some(&live), &live, &disk)).unwrap();
    let mut document = session.document().clone();
    document.apply_all(&changes.commands).unwrap();
    let kinds: Vec<_> = document.paragraphs().iter().map(|para| para.kind).collect();
    let speech = [ParaKind::Character, ParaKind::Dialogue, ParaKind::Dialogue];
    assert_eq!(kinds, [&[ParaKind::ComicPage][..], &speech].concat());
}

#[test]
fn what_programs_do_by_themselves_brings_nothing_back() {
    // Another program has numbered every scene and marked who goes on speaking. Here a scene and a speech
    // were taken out meanwhile.
    check(
        Some(
            "INT. HALL\nANNA: Is he here yet?\nThe clock on the wall ticks.\nANNA: He never is, you know.
            INT. CELLAR\nSomething drips on the stairs.\nINT. ATTIC\nBoxes of old letters.",
        ),
        "INT. HALL\nANNA: Is he here yet?\nThe clock on the wall ticks.\nINT. ATTIC\nBoxes of old letters.",
        "INT. HALL #1#\nANNA: Is he here yet?\nThe clock on the wall ticks.
        ANNA (CONT'D): He never is, you know.\nINT. CELLAR #2#\nSomething drips on the stairs.
        INT. ATTIC #3#\nBoxes of old letters.",
        "INT. HALL #1#\nANNA: Is he here yet?\nThe clock on the wall ticks.
        INT. ATTIC #3#\nBoxes of old letters.",
        &[
            "Other changed INT. HALL #1#",
            "One removed ANNA | He never is, you",
            "One removed INT. CELLAR | Something drips on the",
            "Other changed INT. ATTIC #3#",
        ],
    );
    // A note is something that somebody thought about, so the scene stays.
    let shared =
        "INT. HALL\nThe clock on the wall ticks.\nINT. CELLAR\nSomething drips on the stairs.";
    let here = shared.replace("CELLAR", "CELLAR [[keep this one!]]");
    let kept = "Other removed, but kept: INT. CELLAR [[keep this | Something drips on the";
    let changed = "One changed INT. CELLAR [[keep this";
    let disk = "INT. HALL\nThe clock on the wall ticks.";
    check(Some(shared), &here, disk, &here, &[changed, kept]);
}

/// A script with IDs that the app knows: every line is a paragraph, and its number is its ID.
fn known(lines: &[(u128, &str)]) -> Version {
    let paras = lines.iter().map(|(number, text)| Paragraph {
        id: ParaId::from_u128(*number),
        kind: match *text {
            text if text.starts_with("INT.") => ParaKind::SceneHeading,
            text if text.ends_with("TO:") => ParaKind::Transition,
            _ => ParaKind::Action,
        },
        text: (*text).to_owned(),
    });
    Version {
        paras: paras.collect(),
        ids_are_known: true,
        ..Version::default()
    }
}

#[test]
fn a_speech_that_was_joined_to_its_name_is_not_dropped_with_it() {
    let script = |lines: &[(u128, ParaKind, &str)]| Version {
        paras: lines
            .iter()
            .map(|(number, kind, text)| Paragraph {
                id: ParaId::from_u128(*number),
                kind: *kind,
                text: (*text).to_owned(),
            })
            .collect(),
        ids_are_known: true,
        ..Version::default()
    };
    let hall = (1, ParaKind::SceneHeading, "INT. HALL");
    let name = (2, ParaKind::Character, "VICTOR");
    let speech = (3, ParaKind::Dialogue, "You can't get rid of Sparky.");
    let beat = (4, ParaKind::Parenthetical, "(leaves)");
    let old = script(&[hall, name, speech, beat]);
    // Backspace at the start of the speech. The other side removed what was still said under the name.
    let joined = (
        2,
        ParaKind::Character,
        "VICTOR You can't get rid of Sparky.",
    );
    let one = script(&[hall, joined, beat]);
    let other = script(&[hall, name, speech]);
    let combined = go(Some(&old), &one, &other);
    let wanted = "INT. HALL\nVICTOR You can't get rid of Sparky.";
    assert_eq!(short(&combined.paras).replace(": ", ""), wanted);

    // Where the name is needed once more, it comes without the speech.
    let cat = (5, ParaKind::Dialogue, "Or of the cat.");
    let rain = (6, ParaKind::Action, "Rain.");
    let old = script(&[hall, name, speech, cat]);
    let one = script(&[hall, joined, cat]);
    let other = script(&[hall, name, speech, rain, name, cat]);
    let combined = go(Some(&old), &one, &other);
    let wanted = "INT. HALL\nVICTOR You can't get rid of Sparky.\nRain.\nVICTOR: Or of the cat.";
    assert_eq!(short(&combined.paras), wanted);
}

#[test]
fn a_join_is_known_even_if_the_first_line_was_written_anew() {
    let hall = (1, "INT. HALL");
    let old = known(&[
        hall,
        (2, "The lights go out."),
        (3, "Somewhere below, a door slams."),
    ]);
    let one = "All at once it is dark in here. Somewhere below, a door slams.";
    let one = known(&[hall, (2, one)]);
    let other = known(&[
        hall,
        (2, "The lights go out."),
        (3, "Somewhere above, a door slams."),
    ]);
    // Otherwise the door would slam twice.
    let wanted = "INT. HALL\nAll at once it is dark in here. Somewhere below, a door slams.
        [[Other version: Somewhere above, a door slams.]]";
    let wanted = wanted.replace("        ", "");
    assert_eq!(short(&go(Some(&old), &one, &other).paras), wanted);
}

#[test]
fn one_of_two_equal_lines_was_joined_and_nobody_knows_which() {
    let long = "Not until we figure out how it works.";
    let old = known(&[
        (1, "INT. HALL"),
        (2, long),
        (3, "Promise."),
        (4, "Promise."),
    ]);
    // The fourth line was joined to the second, and the third removed. The other side has only the fourth.
    let joined = format!("{long} Promise.");
    let one = known(&[(1, "INT. HALL"), (2, &joined)]);
    let other = known(&[(1, "INT. HALL"), (4, "Promise.")]);
    let combined = go(Some(&old), &one, &other);
    assert_eq!(short(&combined.paras), "INT. HALL\nPromise.");
}

#[test]
fn a_few_words_that_both_added_are_not_one_addition() {
    let old = known(&[
        (1, "INT. HALL"),
        (2, "Down the hall on the right, and pull the door."),
    ]);
    let (hall, down) = (old.paras[0].text.as_str(), old.paras[1].text.as_str());
    let longer = format!("{down} I know.");
    let one = known(&[(1, hall), (2, &longer)]);
    let other = known(&[(1, hall), (2, down), (3, "A phone rings."), (4, "I know.")]);
    let combined = go(Some(&old), &one, &other);
    let wanted = format!("{hall}\n{longer}\nA phone rings.\nI know.");
    assert_eq!(short(&combined.paras), wanted);
}

#[test]
fn a_line_that_both_added_goes_along_when_one_moves_the_scene() {
    let hall = [(1, "INT. HALL"), (2, "The clock ticks in the dark.")];
    let cellar = [(3, "INT. CELLAR"), (4, "Something drips on the stairs.")];
    let attic = [(5, "INT. ATTIC"), (6, "Boxes of old letters everywhere.")];
    let new = [(7, "A door opens slowly."), (8, "Somebody coughs.")];
    let old = known(&[hall, cellar, attic].concat());
    let changed = [
        (5, "INT. ATTIC"),
        (6, "Boxes of old love letters everywhere."),
    ];
    let one = known(&[&hall[..], &new, &cellar, &changed].concat());
    let other = known(&[&cellar[..], &attic, &hall, &new].concat());
    let wanted = known(&[&cellar[..], &changed, &hall, &new].concat());
    assert_eq!(go(Some(&old), &one, &other).paras, wanted.paras);
}

#[test]
fn what_both_sides_have_once_is_there_once() {
    let hall = [(1, "INT. HALL"), (2, "The clock ticks in the dark.")];
    let cellar = [(4, "INT. CELLAR"), (5, "Something drips on the stairs.")];
    let attic = [(7, "INT. ATTIC"), (8, "Boxes of old letters everywhere.")];
    let old = known(
        &[
            &hall[..],
            &[(3, "CUT TO:")],
            &cellar,
            &[(6, "CUT TO:")],
            &attic,
        ]
        .concat(),
    );
    let one = known(&[&hall[..], &cellar, &[(6, "CUT TO:")], &attic].concat());
    let other = known(&[&hall[..], &[(3, "CUT TO:")], &cellar, &attic].concat());
    let count = |one: &Version, other: &Version| {
        let paras = go(Some(&old), one, other).paras.into_iter();
        paras.filter(|para| para.text == "CUT TO:").count()
    };
    // With IDs it is certain that each side removed one of the two.
    assert_eq!(count(&one, &other), 0);
    // Without them it is not, and both sides still have one.
    let unknown = |version: &Version| Version {
        ids_are_known: false,
        ..version.clone()
    };
    assert_eq!(count(&unknown(&one), &unknown(&other)), 1);
}

#[test]
fn a_note_does_not_part_a_speech() {
    let speech = |first: &str| {
        let text = format!(
            "INT. HALL\n\nANNA\n{first}\n(beat)\nHe never is, you know.\n\nThe clock ticks.\n"
        );
        Version::of_file(&read(text.as_bytes()).unwrap())
    };
    let old = speech("He said he would be here by noon.");
    let one = speech("He said he would be here by noon, and he is not.");
    let other = speech("He swore he would be here by noon.");
    let combined = go(Some(&old), &one, &other).paras;
    let kinds: Vec<ParaKind> = combined.iter().map(|para| para.kind).collect();
    let wanted = [
        ParaKind::SceneHeading,
        ParaKind::Character,
        ParaKind::Dialogue,
        ParaKind::Parenthetical,
        ParaKind::Dialogue,
        ParaKind::Note,
        ParaKind::Action,
    ];
    assert_eq!(kinds, wanted);
}

#[test]
fn what_is_typed_now_is_not_taken_for_the_other_version_in_a_note() {
    let hall = (1, "INT. HALL");
    let old = known(&[hall, (2, "He said he would be here by noon.")]);
    let one = known(&[
        hall,
        (2, "He said he would be here by noon, and he is not."),
    ]);
    let other = known(&[hall, (2, "He swore he would be here by noon.")]);
    let combined = go(Some(&old), &one, &other);
    assert_eq!(combined.paras.len(), 3);
    // Meanwhile the writer types the very words that the note has.
    let mut live = one.paras.clone();
    live.extend(known(&[(9, "He swore he would be here by noon.")]).paras);
    let session = Session::new(live);
    let changes = commands(&session.snapshot(), &combined).unwrap();
    let mut document = session.document().clone();
    document.apply_all(&changes.commands).unwrap();
    let now = plain(document.paragraphs());
    assert!(
        now.iter().any(|para| para.id == ParaId::from_u128(9)),
        "{}",
        short(&now)
    );
    assert_eq!(now.len(), 4);
}

#[test]
fn the_cursor_stays_with_its_words() {
    let hall = (1, "INT. HALL");
    let start = [
        hall,
        (2, "Café 😀 noir. The clock ticks. A door slams."),
        (3, "Rain."),
        (4, "Ben waits."),
    ];
    let old = known(&start);
    let session = Session::new(old.paras.clone());
    let live = session.snapshot();
    // Takes in a version from the disk, and gives the words around the cursor that stood before `words`.
    let after = |disk: &[(u128, &str)], para: u128, words: &str| {
        let combined = go(Some(&old), &old, &known(disk));
        let changes = commands(&live, &combined).unwrap();
        let text = &old
            .paras
            .iter()
            .find(|p| p.id.as_u128() == para)
            .unwrap()
            .text;
        let before = &text[..text.find(words).unwrap()];
        let at = Place {
            para: ParaId::from_u128(para),
            at: before.chars().count(),
        };
        let place = changes.place_after(&live, at);
        let mut document = session.document().clone();
        document.apply_all(&changes.commands).unwrap();
        assert_eq!(
            short(&plain(document.paragraphs())),
            short(&known(disk).paras)
        );
        document.check(place).unwrap();
        let row = document.row(place.para).unwrap();
        let text = &document.paragraphs()[row].text;
        let (before, after): (Vec<_>, Vec<_>) =
            text.chars().enumerate().partition(|(n, _)| *n < place.at);
        let text =
            |letters: Vec<(usize, char)>| letters.into_iter().map(|(_, c)| c).collect::<String>();
        format!("{}|{}", text(before), text(after))
    };
    let with = |second: &'static str| [hall, (2, second), start[2], start[3]];
    // Words in front of it came, went or changed, behind letters of all sizes.
    let longer = with("Café 😀 au lait. The clock ticks. A door slams.");
    assert_eq!(
        after(&longer, 2, "clock"),
        "Café 😀 au lait. The |clock ticks. A door slams."
    );
    let shorter = with("Café 😀. The clock ticks. A door slams.");
    assert_eq!(
        after(&shorter, 2, "clock"),
        "Café 😀. The |clock ticks. A door slams."
    );
    // The words behind it changed.
    let later = with("Café 😀 noir. The clock ticks. A window slams.");
    assert_eq!(
        after(&later, 2, "clock"),
        "Café 😀 noir. The |clock ticks. A window slams."
    );
    // Its paragraph was cut, joined to the one above, moved, or taken out.
    let cut = [
        hall,
        (2, "Café 😀 noir."),
        (9, "The clock ticks. A door slams."),
        start[2],
        start[3],
    ];
    assert_eq!(after(&cut, 2, "clock"), "The |clock ticks. A door slams.");
    let joined = [hall, start[1], (3, "Rain. Ben waits.")];
    assert_eq!(after(&joined, 4, "waits"), "Rain. Ben |waits.");
    // The same when other words changed with it.
    let cut_and_changed = [
        hall,
        (2, "A bar."),
        (9, "The clock ticks. A window slams."),
        start[2],
        start[3],
    ];
    assert_eq!(
        after(&cut_and_changed, 2, "ticks"),
        "The clock |ticks. A window slams."
    );
    let joined_and_changed = [hall, (2, "Dark. The clock ticks. A door slams. Rain.")];
    assert_eq!(
        after(&joined_and_changed, 2, "slams"),
        "Dark. The clock ticks. A door |slams. Rain."
    );
    let moved = [hall, start[3], start[1], start[2]];
    assert_eq!(after(&moved, 4, "waits"), "Ben |waits.");
    let gone = [hall, start[1], start[3]];
    assert_eq!(
        after(&gone, 3, "."),
        "Café 😀 noir. The clock ticks. A door slams.|"
    );
    let all_new = [(20, "INT. BAR"), (21, "Nobody is here.")];
    assert_eq!(after(&all_new, 3, "."), "|INT. BAR");
}

#[test]
fn a_new_scene_keeps_its_heading_when_the_other_side_has_the_same_words_as_action() {
    let hall = [(1, "INT. HALL"), (2, "The clock ticks in the dark.")];
    let old = known(&hall);
    let new = [
        (3, "INT. BY THE DOOR - NIGHT"),
        (4, "Two children run up the stairs."),
    ];
    let one = known(&[&hall[..], &new].concat());
    let mut other = known(&[
        hall[0],
        hall[1],
        (5, "INT. BY THE DOOR - NIGHT"),
        (6, "A glass breaks somewhere, and nobody dares to look."),
    ]);
    other.paras[2].kind = ParaKind::Action;
    for ids_are_known in [true, false] {
        let [old, one, other] = [&old, &one, &other].map(|version| Version {
            ids_are_known,
            ..version.clone()
        });
        let combined = go(Some(&old), &one, &other).paras;
        let headings = combined
            .iter()
            .filter(|para| para.kind == ParaKind::SceneHeading);
        assert_eq!(headings.count(), 2, "{}", short(&combined));
        let row = |text: &str| combined.iter().position(|para| para.text == text).unwrap();
        assert_eq!(
            row("Two children run up the stairs."),
            row_of_heading(&combined) + 1
        );
        assert_eq!(combined.len(), 6);
    }
}

/// Where the last heading of a script is.
fn row_of_heading(paras: &[Paragraph]) -> usize {
    let is_heading = |para: &Paragraph| para.kind == ParaKind::SceneHeading;
    paras.iter().rposition(is_heading).unwrap()
}

#[test]
fn a_speech_of_several_paragraphs_goes_and_moves_as_a_whole() {
    // Enter in a speech makes another paragraph. In the file these are lines of one.
    let para = |number: u128, kind: ParaKind, text: &str| Paragraph {
        id: ParaId::from_u128(number),
        kind,
        text: text.to_owned(),
    };
    let script = vec![
        para(1, ParaKind::SceneHeading, "INT. HALL"),
        para(2, ParaKind::Character, "ANNA"),
        para(3, ParaKind::Dialogue, "Is he here yet?"),
        para(4, ParaKind::Dialogue, "No."),
        para(5, ParaKind::Dialogue, "He never is, you know."),
        para(6, ParaKind::Action, "The clock on the wall ticks."),
        para(7, ParaKind::Character, "BEN"),
        para(8, ParaKind::Dialogue, "Late again, as always."),
    ];
    let after = |change: &dyn Fn(&str) -> String| {
        let mut session = Session::new(script.clone());
        let source = Default::default();
        let live = Version::of_script(&session.snapshot(), &source);
        let file = String::from_utf8(write(&session.snapshot(), &source).file).unwrap();
        let disk = Version::of_file(&read(change(&file).as_bytes()).unwrap());
        let changes = commands(&session.snapshot(), &go(Some(&live), &live, &disk)).unwrap();
        let start = Selection::cursor(Place {
            para: ParaId::from_u128(1),
            at: 0,
        });
        let start = start.within(session.draft());
        let origin = Origin::OutsideFile;
        session
            .run(changes.commands, origin, 0, start, start)
            .unwrap();
        let now = plain(session.document().paragraphs());
        now.iter().map(|para| para.id.as_u128()).collect::<Vec<_>>()
    };
    let speech = "ANNA\nIs he here yet?\nNo.\nHe never is, you know.\n\n";
    let removed = after(&|file| file.replace(speech, ""));
    assert_eq!(removed, [1, 6, 7, 8]);
    let moved = after(&|file| file.replace(speech, "") + "\n" + speech);
    assert_eq!(moved, [1, 6, 7, 8, 2, 3, 4, 5]);
    // A change in the middle one stays in the middle one.
    let changed = after(&|file| file.replace("No.", "Not yet."));
    assert_eq!(changed, [1, 2, 3, 4, 5, 6, 7, 8]);
}

#[test]
fn a_heading_that_was_put_elsewhere_in_its_scene_has_not_taken_the_scene_along() {
    // On the disk the heading stands two lines further down. So two lines went to the scene above it, and
    // what is new here stays in the scene that it was written in.
    let bar = [(1, "INT. BAR"), (2, "A glass breaks on the floor.")];
    let lines = [
        (4, "The clock ticks in the dark."),
        (5, "Somebody coughs in the corner."),
    ];
    let hall = (3, "INT. HALL");
    let rest = (6, "Rain falls on the roof.");
    let old = known(&[&bar[..], &[hall], &lines, &[rest]].concat());
    let disk = known(&[&bar[..], &lines, &[hall, rest]].concat());
    let here = known(
        &[
            &bar[..],
            &[hall, lines[0], (7, "A door opens slowly."), lines[1], rest],
        ]
        .concat(),
    );
    let combined = go(Some(&old), &here, &disk);
    let wanted = [&bar[..], &lines, &[hall, (7, "A door opens slowly."), rest]].concat();
    assert_eq!(combined.paras, known(&wanted).paras);
    let moved = combined.findings.iter().find_map(|finding| match finding {
        Finding::Moved { paras, .. } => Some(paras.clone()),
        _ => None,
    });
    let ids = [4, 5].map(ParaId::from_u128);
    assert_eq!(moved.as_deref(), Some(&ids[..]));
}

#[test]
fn a_part_of_a_word_is_another_word() {
    // Without a shared version one side may have all of the other. This one only seems to.
    let one = file_version("INT. HALL\nShe goes down the stairs careful");
    let other =
        file_version("INT. HALL\nShe goes down the stairs carefully. [[slowly?]]\nA door slams.");
    let combined = short(&go(None, &one, &other).paras);
    assert!(combined.contains("the stairs careful]]"), "{combined}");
    assert!(combined.contains("the stairs carefully."), "{combined}");
    // Here it really has all of it, cut in two and with a note.
    let one = file_version("INT. HALL\nThe lights go out. Below, a door slams.");
    let other = file_version("INT. HALL\nThe lights go out.\nBelow, a door slams. [[loud]]\nRain.");
    let combined = go(None, &one, &other).paras;
    assert_eq!(short(&combined), short(&other.paras));
}

/// How often a text stands in the combined script, whichever side is the first.
#[track_caller]
fn times(old: &Version, one: &Version, other: &Version, text: &str) -> usize {
    let paras = go(Some(old), one, other).paras;
    assert_eq!(go(Some(old), other, one).paras, paras, "swapped");
    paras
        .iter()
        .map(|para| para.text.matches(text).count())
        .sum()
}

fn without_ids(version: &Version) -> Version {
    Version {
        ids_are_known: false,
        ..version.clone()
    }
}

#[test]
fn two_lines_with_the_same_other_version_have_a_note_each() {
    let script = |line: &str| {
        let lines = [
            (1, "INT. HALL"),
            (2, line),
            (3, "A phone rings."),
            (4, line),
        ];
        known(&lines)
    };
    let old = script("He said he would be here by noon.");
    let one = script("He said he would be here by noon, and he is not.");
    let other = script("He swore he would be here by noon.");
    let combined = go(Some(&old), &one, &other);
    let note = "[[Other version: He swore he would be here by noon.]]";
    let line = "He said he would be here by noon, and he is not.";
    let wanted = format!("INT. HALL\n{line}\n{note}\nA phone rings.\n{line}\n{note}");
    assert_eq!(short(&combined.paras), wanted);
    // Once more it brings no more of them.
    let again = go(Some(&old), &combined_version(&combined), &other);
    assert_eq!(short(&again.paras), wanted);
}

fn combined_version(combined: &Combined) -> Version {
    Version {
        paras: combined.paras.clone(),
        ids_are_known: true,
        ..Version::default()
    }
}

#[test]
fn a_copy_stays_when_the_other_side_puts_the_line_elsewhere() {
    let line = "The clock ticks in the dark.";
    let (hall, door) = ((1, "INT. HALL"), (3, "Somewhere below, a door slams."));
    let old = known(&[hall, (2, line), door]);
    // Cut out and put in again, the line has another ID.
    let moved = known(&[hall, door, (8, line)]);
    let copied = known(&[hall, (2, line), (9, line), door]);
    assert_eq!(times(&old, &moved, &copied, line), 2);
    // If both added one there is one more.
    let also_copied = known(&[hall, (2, line), door, (8, line)]);
    assert_eq!(times(&old, &also_copied, &copied, line), 2);
}

#[test]
fn a_few_words_that_moved_along_are_not_those_that_the_other_side_added() {
    let clock = (
        1,
        "The clock ticks in the dark, and nobody has wound it for years.",
    );
    let room = (3, "INT. ROOM - LATER");
    let hospital = (5, "INT. HOSPITAL - MORNING");
    let beds = (6, "Every drawer is open, and all the beds are empty.");
    let old = known(&[clock, (2, "CUT TO:"), room, (4, "CUT TO:"), hospital, beds]);
    let one = [
        clock,
        (2, "CUT TO:"),
        (7, "CUT TO:"),
        room,
        (4, "CUT TO:"),
        hospital,
        beds,
    ];
    let boy = (8, "A boy waits.");
    let other = known(&[
        room,
        (4, "CUT TO:"),
        boy,
        clock,
        (2, "CUT TO:"),
        hospital,
        beds,
    ]);
    assert_eq!(times(&old, &known(&one), &other, "CUT TO:"), 3);
    let [old, one, other] = [&old, &known(&one), &other].map(without_ids);
    assert_eq!(times(&old, &one, &other, "CUT TO:"), 3);
}

#[test]
fn equal_lines_are_counted_even_if_one_was_joined_to_another() {
    // One side joined the second question to the answer. By words it may as well have been the first.
    let old = known(&[
        (1, "INT. HALL"),
        (2, "What?"),
        (3, "What?"),
        (4, "I don't know."),
    ]);
    let one = known(&[(1, "INT. HALL"), (3, "What? I don't know.")]);
    let other = [
        (1, "INT. HALL"),
        (2, "What?"),
        (5, "Nothing."),
        (4, "I don't know."),
    ];
    let [old, one, other] = [&old, &one, &known(&other)].map(without_ids);
    assert!(times(&old, &one, &other, "What?") >= 1);
}

#[test]
fn a_heading_that_moved_stays_when_the_other_side_gives_it_a_number() {
    let snow = (
        2,
        "His snow drops one by one, and the wall is wet under the coat.",
    );
    let (first, last) = ((1, "INT. KITCHEN - MORNING"), (3, "INT. KITCHEN - MORNING"));
    let old = known(&[first, snow, last]);
    let one = known(&[last, snow]);
    let other = known(&[snow, (3, "INT. KITCHEN - MORNING #12A#")]);
    let [old, one, other] = [&old, &one, &other].map(without_ids);
    assert_eq!(times(&old, &one, &other, "INT. KITCHEN"), 1);
}

#[test]
fn a_line_that_became_a_name_is_not_put_over_other_lines_with_its_new_words() {
    let script = |lines: &[(u128, ParaKind, &str)]| Version {
        paras: lines
            .iter()
            .map(|(number, kind, text)| Paragraph {
                id: ParaId::from_u128(*number),
                kind: *kind,
                text: (*text).to_owned(),
            })
            .collect(),
        ids_are_known: true,
        ..Version::default()
    };
    let hat = (1, ParaKind::Action, "Victor takes off his hat.");
    let no = (3, ParaKind::Dialogue, "No, it was not.");
    let old = script(&[hat, (2, ParaKind::Dialogue, "Victor?"), no]);
    let one = script(&[hat, (2, ParaKind::Character, "Victor?"), no]);
    let sorry = "I'm sorry! You should not have asked me to do it!";
    let other = script(&[(2, ParaKind::Dialogue, sorry), hat, no]);
    assert_eq!(times(&old, &one, &other, sorry), 1);
}

/// The name and the words that stand under it are from one side, whichever goes first.
#[test]
fn the_words_of_the_side_that_gave_them_to_somebody_else_stand() {
    let hall = "INT. HALL\nThe jackets lie on the stairs.";
    let old = format!("{hall}\nODILE: Nobody carries all of these jackets at once.");
    let given = format!("{hall}\nJUN: Nobody ever carries all of those jackets.");
    let own = format!("{hall}\nODILE: Nobody carries three of these wet jackets at once.");
    let wanted =
        format!("{given}\n[[Other version: Nobody carries three of these wet jackets at once.]]");
    let two = "two versions: Nobody ever carries all, Other version: Nobody carries";
    let renamed = |by: &str| format!("{by} changed JUN");
    check(Some(&old), &given, &own, &wanted, &[&renamed("One"), two]);
    check(Some(&old), &own, &given, &wanted, &[&renamed("Other"), two]);
}

/// "Nothing." is said many times. If all else in a scene is new, that is, too, whoever says it.
#[test]
fn a_short_line_in_a_new_scene_does_not_go_with_the_old_one() {
    let depot = "INT. DEPOT\nThe glove lies where it always lies.";
    let boat = "INT. BOAT\nODILE: The wet floor lifts again under the lamps.\nJUN: Nothing.";
    let tower = "INT. TOWER\nMARA: Who has been up here without telling me?\nJUN: Nothing.";
    check(
        Some(&format!("{boat}\n{depot}")),
        depot,
        &format!("{tower}\n{depot}"),
        &format!("{tower}\n{depot}"),
        &[
            "Other added INT. TOWER | MARA | Who has been up | JUN | Nothing.",
            "Both removed INT. BOAT | ODILE | The wet floor lifts | JUN | Nothing.",
        ],
    );
}

#[test]
fn a_single_word_was_not_put_there_from_somewhere_else() {
    let engine = "The engine lifts her out of the tide.";
    let line = "INT. HARBOR\nMARA: Somebody broke the window behind the stairs.";
    check(
        Some(&format!("{line}\n{engine}\nTOM: Nothing.")),
        &format!("{line} Nothing.\n{engine}\nTOM: From where?"),
        &format!("{line}\n{engine}\nTOM: Fences."),
        &format!("{line} Nothing.\n{engine}\nTOM: From where?\nTOM: Fences."),
        &[
            "One changed Somebody broke the window",
            "One added TOM | From where?",
            "Both removed TOM | Nothing.",
            "Other added TOM | Fences.",
            "both added: TOM, TOM",
        ],
    );
}

/// One made a heading action and put it at the top, the other wrote its words once more.
#[test]
fn a_heading_that_became_action_is_no_line_that_was_added() {
    let hall = "EXT. OLD FISHING HARBOR - DUSK #1#";
    let above = "[[Keep this under ten pages. The harbor has to feel small.]]";
    let old = file_version(&format!("{above}\n{hall}"));
    let one = file_version(&format!("!{hall}\n{above}"));
    let other = file_version(&format!("{above}\n{hall}\n!{hall}"));
    // The heading stays over the line that the other one wrote under it.
    let wanted = format!(
        "{hall}\n[[Keep this under ten pages. The harbor has to feel small.]]\n{hall}\n{hall}"
    );
    for (one, other) in [(&one, &other), (&other, &one)] {
        assert_eq!(short(&go(Some(&old), one, other).paras), wanted);
    }
}

/// One wrote two new scenes under the heading of a scene that both took out.
#[test]
fn a_new_scene_keeps_its_heading_when_an_old_one_of_the_same_name_is_gone() {
    let first = (1, "The clock on the wall of the station ticks loudly.");
    let old = known(&[
        first,
        (2, "INT. BOAT"),
        (3, "Somebody left the lamp on when they went ashore."),
    ]);
    let one = known(&[
        first,
        (11, "INT. BOAT"),
        (12, "Nobody has mended the nets since the storm in March."),
        (13, "INT. BOAT"),
        (14, "Two gulls fight over the head of a herring."),
    ]);
    let other = known(&[
        first,
        (2, "The train is an hour late, and nobody says why."),
    ]);
    assert_eq!(times(&old, &one, &other, "INT. BOAT"), 2);
}

/// One took out a scene and wrote another one in its place, under the same heading. The other only gave the old
/// one a new heading. With known IDs these are two scenes. By words alone the new one is the old one, written anew.
#[test]
fn a_scene_written_anew_is_another_one_if_its_id_is() {
    let baker = (3, "INT. BAKERY");
    let reads = (4, "The baker reads the newspaper at the long table.");
    let old = known(&[
        (1, "INT. SHOP"),
        (2, "A man in a good suit looks at the bread in the window."),
        baker,
        reads,
    ]);
    let mut other = old.clone();
    other.paras[0].text = "INT. STATION".to_owned();
    let one = known(&[
        (11, "INT. SHOP"),
        (12, "Two children count their coins and leave again."),
        baker,
        reads,
    ]);
    for (heading, by_words) in [("INT. SHOP", 0), ("INT. STATION", 1)] {
        assert_eq!(times(&old, &one, &other, heading), 1, "{heading}");
        let [old, one, other] = [&old, &one, &other].map(without_ids);
        assert_eq!(times(&old, &one, &other, heading), by_words, "{heading}");
    }
}

/// Each side took out one of two equal lines. One gave Tobias a new name, and forgot "Tobias's".
#[test]
fn equal_lines_are_counted_even_if_a_new_name_was_forgotten_in_one() {
    let twice = "The telephone rings in Tobias's coat, and nobody answers.";
    let above = "(to Tobias)\nWhat indeed. Tobias looks at the painting on the wall.";
    let below = "Tobias pulls the curtain and dust falls on the painting.";
    let end = "# Tobias Visits the Gallery\nINT. CAR";
    let old = format!("{above}\n{twice}\n{twice}\n{below}\n{end}");
    let one = format!("{above}\n{below}\n{end}").replace("Tobias", "Marcus");
    let one = one.replace("the wall.\n", &format!("the wall.\n{twice}\n"));
    let other = format!("{above}\n{twice}\n{below}");
    let [old, one, other] = [&old, &one, &other].map(|script| file_version(script));
    assert_eq!(times(&old, &one, &other, "The telephone rings"), 1);
}

/// The shared version is not the newest one that both contain. Since then somebody has put a speech in another
/// place, where it got a new ID, which both know. One has written another "Great." in it.
#[test]
fn an_id_that_both_know_tells_which_of_two_equal_lines_is_the_old_one() {
    let baker = (4, "BAKER");
    let old = known(&[
        (1, "They need me here, all of them."),
        (2, "VELVEL"),
        (3, "Great."),
        baker,
    ]);
    let speech = [
        baker,
        (11, "They need me here, all of them."),
        (12, "VELVEL"),
    ];
    let one = known(&[&speech[..], &[(13, "Great.")]].concat());
    let other = known(&[&speech[..], &[(14, "Great."), (13, "Great.")]].concat());
    assert_eq!(times(&old, &one, &other, "Great."), 2);
}

/// One has the line twice, and the other has cut it in two. All its words are common ones in this script, so the
/// pieces are only found again beside the copy, and the old line seems to be gone.
#[test]
fn a_copied_line_is_there_twice_if_the_other_side_cut_it() {
    let (begins, ends) = ("Desk heavy that", "her road kettle under her newspaper.");
    let line = format!("{begins} {ends}");
    let rest = |rows: std::ops::Range<usize>| -> String {
        let line = |row| format!("Line {row}: her newspaper under the kettle on the road.\n");
        rows.map(line).collect()
    };
    let old = file_version(&format!("{}{line}\n{}", rest(0..2), rest(2..16)));
    let one = file_version(&format!("{}{line}\n{line}\n{}", rest(0..1), rest(1..16)));
    let other = file_version(&format!("{}{begins}\n{ends}\n{}", rest(0..1), rest(1..16)));
    assert_eq!(times(&old, &one, &other, ends), 2);
}

/// Equal lines are counted, and the count must not find any that are not there. Two persons became one, and the
/// new name was forgotten in one line.
#[test]
fn counting_equal_lines_finds_none_that_is_not_there() {
    let version = |lines: &[(u128, ParaKind, &str)]| Version {
        paras: lines
            .iter()
            .map(|(number, kind, text)| Paragraph {
                id: ParaId::from_u128(*number),
                kind: *kind,
                text: (*text).to_owned(),
            })
            .collect(),
        ..Version::default()
    };
    let (name, action, how) = (
        ParaKind::Character,
        ParaKind::Action,
        ParaKind::Parenthetical,
    );
    let old = version(&[
        (1, name, "ANNA"),
        (
            2,
            action,
            "Karl can carry the lamp. Nobody but Anna sees the dog.",
        ),
        (
            3,
            action,
            "Anna waits for the last train, and Karl waits as well.",
        ),
        (4, how, "(to Karl)"),
    ]);
    let one = version(&[
        (1, name, "ODETTE"),
        (4, how, "(to Odette)"),
        (5, how, "(to Anna)"),
        (
            2,
            action,
            "Odette can carry the lamp. Nobody but Odette sees the dog.",
        ),
        (
            3,
            action,
            "Odette waits for the last train, and Odette waits as well.",
        ),
    ]);
    assert_eq!(short(&go(Some(&old), &one, &old).paras), short(&one.paras));
    let (mut other, mut wanted) = (old.clone(), one);
    let bells = version(&[(6, action, "Far away, the bells ring for midnight.")]).paras;
    other.paras.extend(bells.clone());
    assert_eq!(times(&old, &wanted, &other, "(to Odette)"), 1);
    let result = go(Some(&old), &wanted, &other);
    wanted.paras.extend(bells);
    assert_eq!(short(&result.paras), short(&wanted.paras));
}

/// "PANEL 1" is the heading of every page, so with known IDs a new one is never taken for one that is gone.
#[test]
fn a_new_page_of_a_comic_is_not_the_one_that_was_taken_out() {
    let page = |start: u128, number: u128, what: &str, sound: &str| {
        let lines = [
            (ParaKind::ComicPage, format!("PAGE {number}")),
            (ParaKind::ComicPanel, "PANEL 1".to_owned()),
            (ParaKind::Action, what.to_owned()),
            (ParaKind::Character, "SFX".to_owned()),
            (ParaKind::Dialogue, sound.to_owned()),
        ];
        let lines = (start..).zip(lines);
        lines.map(|(id, (kind, text))| Paragraph {
            id: ParaId::from_u128(id),
            kind,
            text,
        })
    };
    let version = |pages: Vec<Paragraph>| Version {
        paras: pages,
        ids_are_known: true,
        ..Version::default()
    };
    let lamp = "The lamp swings over the empty stairs.";
    let old = version(page(1, 1, lamp, "BOOM").collect());
    let one = version(page(1, 1, lamp, "Drip.").collect());
    let door = "Somebody opens the door without a sound.";
    let other = version(page(11, 1, door, "BOOM").collect());
    for text in ["Drip.", "BOOM"] {
        assert_eq!(times(&old, &one, &other, text), 1, "{text}");
    }
    let both = go(Some(&old), &one, &other).paras;
    for side in [&one, &other] {
        assert_eq!(go(Some(&old), &version(both.clone()), side).paras, both);
    }
}
