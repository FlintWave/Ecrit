// SPDX-License-Identifier: GPL-3.0-or-later
mod common;

use common::*;
use ecrit_core::{Command, Document, Refusal};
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
        let mut mirror = Mirror(small_script());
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
                    prop_assert_eq!(&mirror.0, &plain(document.paragraphs()));

                    let mut back = document.clone();
                    let mut mirror_back = mirror.clone();
                    let (notices, forward) = back.apply_all(&reverse).unwrap();
                    prop_assert_eq!(&back, &before);
                    prop_assert_eq!(&forward, std::slice::from_ref(&command));
                    mirror_back.follow(&notices);
                    prop_assert_eq!(&mirror_back.0, &plain(before.paragraphs()));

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
        prop_assert_eq!(plain(replayed.paragraphs()), small_script());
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
                    let mut mirror = Mirror(plain(before.paragraphs()));
                    mirror.follow(&notices);
                    prop_assert_eq!(&mirror.0, &plain(document.paragraphs()));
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
}
