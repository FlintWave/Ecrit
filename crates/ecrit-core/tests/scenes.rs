// SPDX-License-Identifier: GPL-3.0-or-later
//! Which paragraphs make a scene, a page or a panel, and moving one whole.
mod common;

use common::*;
use ecrit_core::scenes::{To, scene_of};
use ecrit_core::undo::Labels;
use ecrit_core::{
    Command, Document, Origin, ParaId, ParaKind, Paragraph, Refusal, Selection, Session,
};

use ParaKind::{Action, ComicPage, ComicPanel, SceneHeading, Section};

/// Each paragraph gets its place in the list as its ID, from 1. The text says what it is.
fn script(kinds: &[ParaKind]) -> Session {
    let paras = kinds.iter().enumerate();
    let paras = paras.map(|(n, kind)| para(n as u128 + 1, *kind, &format!("{}", n + 1)));
    Session::of(Document::new(DRAFT, paras.collect()))
}

fn numbers(session: &Session) -> Vec<u128> {
    let paras = session.document().paragraphs().iter();
    paras.map(|para| para.text.parse().unwrap()).collect()
}

fn moves(session: &mut Session, scene: u128, to: To) -> Result<Vec<u128>, Refusal> {
    let here = Selection::cursor(place(1, 0)).within(DRAFT);
    session.move_scene(here, id(scene), to, 0)?;
    for (para, number) in session.document().paragraphs().iter().zip(numbers(session)) {
        assert_eq!(para.id, id(number));
    }
    Ok(numbers(session))
}

/// Moves it in a new copy of the script.
fn moved(kinds: &[ParaKind], scene: u128, to: To) -> Result<Vec<u128>, Refusal> {
    moves(&mut script(kinds), scene, to)
}

/// A first line, a scene of two paragraphs, one of three, a new act, and a scene of one.
const FILM: [ParaKind; 8] = [
    Action,
    SceneHeading,
    Action,
    SceneHeading,
    Action,
    Action,
    Section(1),
    SceneHeading,
];

/// Two pages with two panels each. The second page has a line of its own before its panels.
const COMIC: [ParaKind; 8] = [
    ComicPage, ComicPanel, Action, ComicPanel, ComicPage, Action, ComicPanel, ComicPanel,
];

#[test]
fn a_scene_goes_past_its_neighbor_with_everything_up_to_the_next_heading() {
    assert_eq!(moved(&FILM, 4, To::Up), Ok(vec![1, 4, 5, 6, 2, 3, 7, 8]));
    assert_eq!(moved(&FILM, 2, To::Down), Ok(vec![1, 4, 5, 6, 2, 3, 7, 8]));
}

#[test]
fn a_heading_of_an_act_ends_a_scene_and_stays_where_it_is() {
    assert_eq!(moved(&FILM, 4, To::Down), Ok(vec![1, 2, 3, 7, 8, 4, 5, 6]));
    assert_eq!(moved(&FILM, 8, To::Up), Ok(vec![1, 2, 3, 8, 4, 5, 6, 7]));
}

#[test]
fn a_scene_can_be_dropped_above_or_below_any_other() {
    // Above a scene is after the heading of its act, and below the last of an act is before the next.
    let last = To::Above(id(8));
    assert_eq!(moved(&FILM, 2, last), Ok(vec![1, 4, 5, 6, 7, 2, 3, 8]));
    let end_of_act = To::Below(id(4));
    assert_eq!(
        moved(&FILM, 2, end_of_act),
        Ok(vec![1, 4, 5, 6, 2, 3, 7, 8])
    );
    assert_eq!(
        moved(&FILM, 8, To::Above(id(2))),
        Ok(vec![1, 8, 2, 3, 4, 5, 6, 7])
    );
    assert_eq!(
        moved(&FILM, 2, To::Below(id(8))),
        Ok(vec![1, 4, 5, 6, 7, 8, 2, 3])
    );
}

#[test]
fn there_is_nothing_to_do_at_either_end_or_beside_itself() {
    for (scene, to) in [
        (2, To::Up),
        (8, To::Down),
        (2, To::Above(id(2))),
        (2, To::Below(id(2))),
        (2, To::Above(id(4))),
        (4, To::Below(id(2))),
        // The heading of an act is in between, and nobody sees it in a list of scenes.
        (8, To::Below(id(4))),
        (4, To::Above(id(8))),
    ] {
        assert_eq!(
            moved(&FILM, scene, to),
            Err(Refusal::Nothing),
            "{scene} {to:?}"
        );
    }
}

#[test]
fn only_what_starts_a_scene_can_be_moved_as_one() {
    for other in [1, 3, 7] {
        assert_eq!(moved(&FILM, other, To::Up), Err(Refusal::NoScene));
        assert_eq!(moved(&FILM, 2, To::Above(id(other))), Err(Refusal::NoScene));
        assert_eq!(moved(&FILM, 2, To::Below(id(other))), Err(Refusal::NoScene));
    }
    assert_eq!(moved(&FILM, 99, To::Up), Err(Refusal::UnknownParagraph));
    let nowhere = To::Below(id(99));
    assert_eq!(moved(&FILM, 2, nowhere), Err(Refusal::UnknownParagraph));
}

#[test]
fn a_comic_page_takes_its_panels_with_it() {
    let swapped = vec![5, 6, 7, 8, 1, 2, 3, 4];
    assert_eq!(moved(&COMIC, 5, To::Up), Ok(swapped.clone()));
    assert_eq!(moved(&COMIC, 1, To::Down), Ok(swapped.clone()));
    // Dropped between two panels, it goes below the page that they are on.
    assert_eq!(moved(&COMIC, 1, To::Above(id(8))), Ok(swapped.clone()));
    assert_eq!(moved(&COMIC, 1, To::Below(id(7))), Ok(swapped));
    assert_eq!(moved(&COMIC, 5, To::Above(id(4))), Err(Refusal::Nothing));
    assert_eq!(moved(&COMIC, 5, To::Below(id(7))), Err(Refusal::Nothing));
}

#[test]
fn a_panel_goes_from_page_to_page_but_never_off_all_of_them() {
    assert_eq!(moved(&COMIC, 2, To::Down), Ok(vec![1, 4, 2, 3, 5, 6, 7, 8]));
    // Onto the next page, below what the page says before its first panel, and back.
    assert_eq!(moved(&COMIC, 4, To::Down), Ok(vec![1, 2, 3, 5, 6, 4, 7, 8]));
    assert_eq!(moved(&COMIC, 7, To::Up), Ok(vec![1, 2, 3, 4, 7, 5, 6, 8]));
    assert_eq!(
        moved(&COMIC, 8, To::Below(id(1))),
        Ok(vec![1, 8, 2, 3, 4, 5, 6, 7])
    );
    assert_eq!(moved(&COMIC, 2, To::Up), Err(Refusal::Nothing));
    assert_eq!(moved(&COMIC, 8, To::Above(id(1))), Err(Refusal::Nothing));
    // Panels that are on no page keep moving among themselves.
    let loose = [ComicPanel, ComicPanel, ComicPage];
    assert_eq!(moved(&loose, 2, To::Up), Ok(vec![2, 1, 3]));
    assert_eq!(moved(&loose, 3, To::Up), Err(Refusal::Nothing));
}

#[test]
fn one_undo_puts_a_scene_back_and_names_it() {
    let mut session = script(&FILM);
    let before = numbers(&session);
    let here = cursor(5, 1).within(DRAFT);
    let done = session.move_scene(here, id(4), To::Up, 0).unwrap();
    let after = numbers(&session);
    assert_eq!(done.selection, Some(here));
    assert_eq!(session.records().last().unwrap().origin, Origin::StoryMap);
    let undo = Some("Move Scene");
    assert_eq!(session.labels(), Labels { undo, redo: None });
    let undone = session.undo(1).unwrap();
    assert_eq!(undone.selection, Some(here));
    assert_eq!(undone.label.as_deref(), undo);
    assert_eq!(numbers(&session), before);
    session.redo(2).unwrap();
    assert_eq!(numbers(&session), after);
}

#[test]
fn every_paragraph_knows_its_scene() {
    let of = |kinds: &[ParaKind]| {
        let session = script(kinds);
        let ids = (1..=kinds.len() as u128).map(id);
        let scenes = ids.map(|para| scene_of(session.document(), para).unwrap());
        let number = |scene: ParaId| (1..100).find(|n| id(*n) == scene).unwrap();
        scenes
            .map(|scene| scene.map_or(0, number))
            .collect::<Vec<u128>>()
    };
    assert_eq!(of(&FILM), [0, 2, 2, 4, 4, 4, 0, 8]);
    assert_eq!(of(&COMIC), [1, 2, 2, 4, 5, 5, 7, 8]);
    assert_eq!(
        of(&[Section(3), Action, SceneHeading, Section(0), Action]),
        [0, 0, 3, 0, 0]
    );
    let nobody = scene_of(script(&FILM).document(), id(99));
    assert_eq!(nobody, Err(Refusal::UnknownParagraph));
}

#[test]
fn every_kind_of_paragraph_starts_a_scene_or_does_not() {
    let starts: Vec<_> = ["scene_heading", "comic_page", "comic_panel"]
        .map(|name| ParaKind::from_name(name).unwrap())
        .to_vec();
    let others = "action character dialogue parenthetical transition lyric centered section_0 section_7 synopsis note \
        page_break cut_text";
    for name in others.split_whitespace() {
        assert!(!ParaKind::from_name(name).unwrap().starts_scene(), "{name}");
    }
    assert!(starts.iter().all(|kind| kind.starts_scene()));
}

/// The headings that a scene can be moved past, worked out in the slowest and plainest way: the script as
/// pages or scenes that hold panels.
fn rows(paras: &[Paragraph]) -> Vec<(ParaId, usize)> {
    let rows = paras.iter().filter_map(|para| match para.kind {
        SceneHeading | ComicPage => Some((para.id, 0)),
        ComicPanel => Some((para.id, 1)),
        _ => None,
    });
    rows.collect()
}

/// Whatever is moved wherever: the scene stays whole, nothing else changes places, the scene has moved past
/// another one, and undo gives back the script.
#[test]
fn random_moves_keep_scenes_whole_and_everything_else_in_order() {
    let mut random = Random(0x5ce7e);
    let kinds = [
        Action,
        Action,
        SceneHeading,
        ComicPage,
        ComicPanel,
        Section(1),
    ];
    let (mut done, mut refused) = (0, 0);
    for _ in 0..20_000 {
        let size = 1 + random.below(40);
        let kinds: Vec<ParaKind> = (0..size).map(|_| kinds[random.below(6)]).collect();
        let mut session = script(&kinds);
        let before = plain(session.document().paragraphs());
        let heads = rows(&before);
        if heads.is_empty() {
            continue;
        }
        let (scene, depth) = heads[random.below(heads.len())];
        let beside = heads[random.below(heads.len())].0;
        let to = match random.below(4) {
            0 => To::Up,
            1 => To::Down,
            2 => To::Above(beside),
            _ => To::Below(beside),
        };
        let here = Selection::cursor(place(1, 0)).within(DRAFT);
        if let Err(refusal) = session.move_scene(here, scene, to, 0) {
            assert_eq!(refusal, Refusal::Nothing);
            assert_eq!(plain(session.document().paragraphs()), before);
            refused += 1;
            continue;
        }
        done += 1;
        let after = plain(session.document().paragraphs());
        let start = before.iter().position(|para| para.id == scene).unwrap();
        let ends = |para: &&Paragraph| match para.kind {
            Section(_) | SceneHeading | ComicPage => true,
            ComicPanel => depth == 1,
            _ => false,
        };
        let length = 1 + before[start + 1..]
            .iter()
            .take_while(|para| !ends(para))
            .count();
        let block = &before[start..start + length];
        let now = after.iter().position(|para| para.id == scene).unwrap();
        assert_eq!(&after[now..now + length], block);
        let without = |paras: &[Paragraph]| {
            let others = paras.iter().filter(|para| !block.contains(para));
            others.cloned().collect::<Vec<_>>()
        };
        assert_eq!(without(&after), without(&before));
        assert_ne!(rows(&after), rows(&before));
        session.undo(1).unwrap();
        assert_eq!(plain(session.document().paragraphs()), before);
    }
    assert!(done > 5_000 && refused > 2_000, "{done} {refused}");
}

#[test]
fn a_stored_move_of_paragraphs_is_still_called_that() {
    let mut session = script(&FILM);
    let here = cursor(1, 0).within(DRAFT);
    session.move_paras(here, &[id(2), id(3)], None, 0).unwrap();
    assert_eq!(session.labels().undo, Some("Move Paragraphs"));
    let commands = vec![Command::InsertText {
        part: DRAFT,
        at: place(1, 0),
        text: "a".into(),
    }];
    session
        .run(commands, Origin::StoryMap, 1, here, here)
        .unwrap();
    assert_eq!(session.labels().undo, Some("Insert"));
}
