// SPDX-License-Identifier: GPL-3.0-or-later
mod common;

use common::model::Model;
use common::*;
use ecrit_core::{Command, Document, Fields, PartId, Project, Refusal};
use proptest::collection::vec;
use proptest::prelude::*;

fn ops(most: usize) -> impl Strategy<Value = Vec<Op>> {
    let number = 0..1_usize << 16;
    let op = (
        number.clone(),
        number.clone(),
        number.clone(),
        number,
        any::<u128>(),
    );
    vec(
        op.prop_map(|(what, a, b, c, id)| Op { what, a, b, c, id }),
        1..=most,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn notices_reverses_and_replay_agree_with_the_document(ops in ops(200)) {
        let mut document = Document::new(DRAFT, small_script());
        let first = document.snapshot();
        let mut mirror = Mirror(small_script(), vec![]);
        let mut applied: Vec<Command> = vec![];
        let mut reverses: Vec<Vec<Command>> = vec![];

        for op in &ops {
            let command = op.command(&document);
            let before = document.clone();
            match document.apply(&command) {
                Err(_) => {
                    prop_assert_eq!(&document, &before);
                    prop_assert_eq!(document.version(), before.version());
                }
                Ok((notices, reverse)) => {
                    prop_assert_eq!(notices.len(), 1);
                    prop_assert_eq!(document.version(), before.version() + 1);
                    mirror.follow(&notices);
                    prop_assert_eq!(&mirror, &Mirror::of(&document));

                    let mut back = document.clone();
                    let mut mirror_back = mirror.clone();
                    let (notices, forward) = back.apply_all(&reverse).unwrap();
                    prop_assert_eq!(&back, &before);
                    prop_assert_eq!(&forward, std::slice::from_ref(&command));
                    mirror_back.follow(&notices);
                    prop_assert_eq!(&mirror_back, &Mirror::of(&before));

                    applied.push(command);
                    reverses.push(reverse);
                }
            }
            assert_sound(&document);
        }

        let mut replayed = Document::from_snapshot(&first);
        replayed.apply_all(&applied).unwrap();
        prop_assert_eq!(&replayed, &document);
        prop_assert_eq!(replayed.version(), document.version());

        let reverse: Vec<Command> = reverses.into_iter().rev().flatten().collect();
        replayed.apply_all(&reverse).unwrap();
        prop_assert_eq!(&replayed, &Document::new(DRAFT, small_script()));
    }

    #[test]
    fn a_group_is_applied_whole_or_not_at_all(groups in vec(ops(8), 1..=20)) {
        let mut document = Document::new(DRAFT, small_script());
        for ops in &groups {
            // Aim each command at the script the earlier ones will leave behind.
            let before = document.clone();
            let mut trial = document.clone();
            let mut commands = vec![];
            let mut refused: Option<Refusal> = None;
            for op in ops {
                let command = op.command(&trial);
                if refused.is_none() {
                    refused = trial.apply(&command).err();
                }
                commands.push(command);
            }
            match document.apply_all(&commands) {
                Ok((notices, reverse)) => {
                    prop_assert_eq!(refused, None);
                    prop_assert_eq!(&document, &trial);
                    let mut mirror = Mirror::of(&before);
                    mirror.follow(&notices);
                    prop_assert_eq!(&mirror, &Mirror::of(&document));
                    trial.apply_all(&reverse).unwrap();
                    prop_assert_eq!(&trial, &before);
                }
                Err(refusal) => {
                    prop_assert_eq!(refused, Some(refusal));
                    prop_assert_eq!(&document, &before);
                    prop_assert_eq!(document.version(), before.version());
                }
            }
            assert_sound(&document);
        }
    }

    /// Commands for all parts of a project, which come one at a time, against the slow model.
    #[test]
    fn a_project_does_what_the_simplest_one_does(ops in ops(200)) {
        let mut project = Project::new(PROJECT, Fields::default());
        let mut model = Model::new(PROJECT);
        let mut mirror = ProjectMirror(vec![(PROJECT, Mirror(vec![], vec![]))]);
        let mut done: Vec<(Vec<Command>, Project)> = vec![];
        for op in &ops {
            let command = op.project_command(&project);
            let before = project.clone();
            let result = project.apply(&command);
            let expected = model.apply(&command);
            prop_assert_eq!(result.as_ref().map(drop).map_err(|refusal| *refusal), expected);
            model.assert_is(&project);
            let Ok((notices, reverse)) = result else { continue };
            prop_assert_eq!(notices.len(), 1);
            mirror.follow(&notices);
            mirror.assert_is(&project);
            project.documents().for_each(assert_sound);

            let is_new = matches!(command, Command::AddPart { .. });
            prop_assert_eq!(reverse.len(), usize::from(!is_new));
            if is_new {
                done.clear();
                continue;
            }
            let mut back = project.clone();
            let (_, forward) = back.apply_all(&reverse).unwrap();
            prop_assert_eq!(&back, &before);
            prop_assert_eq!(&forward, &[command]);
            done.push((reverse, before));
        }
        for (reverse, before) in done.iter().rev() {
            project.apply_all(reverse).unwrap();
            prop_assert_eq!(&project, before);
        }
    }

    #[test]
    fn a_group_for_several_parts_is_applied_whole_or_not_at_all(groups in vec(ops(6), 1..=30)) {
        let mut project = Project::new(PROJECT, Fields::default());
        let mut model = Model::new(PROJECT);
        for n in 1..=3 {
            let document = Document::new(PartId::from_u128(n), small_script());
            let from = (n > 1).then_some(PartId::from_u128(1));
            let command = add_part(&document, from);
            project.apply(&command).unwrap();
            model.apply(&command).unwrap();
        }
        for ops in &groups {
            let before = project.clone();
            let mut trial = project.clone();
            let mut commands = vec![];
            for op in ops {
                let command = op.project_command(&trial);
                let _ = trial.apply(&command);
                commands.push(command);
            }
            let result = project.apply_all(&commands);
            let expected = model.apply_all(&commands);
            prop_assert_eq!(result.as_ref().map(drop).map_err(|refusal| *refusal), expected);
            model.assert_is(&project);
            let Ok((notices, reverse)) = result else {
                prop_assert_eq!(&project, &before);
                continue;
            };
            prop_assert_eq!(notices.len(), commands.len());
            let mut mirror = ProjectMirror::of(&before);
            mirror.follow(&notices);
            mirror.assert_is(&project);
            // The parts that were added stay, and everything else is as before.
            let mut back = project.clone();
            back.apply_all(&reverse).unwrap();
            for document in before.documents() {
                prop_assert_eq!(back.document(document.part()), Some(document));
            }
            prop_assert_eq!(back.fields(), before.fields());
        }
    }
}
