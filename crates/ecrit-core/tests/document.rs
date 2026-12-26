// SPDX-License-Identifier: GPL-3.0-or-later
mod common;

use common::*;
use ecrit_core::ParaKind::*;
use ecrit_core::{Command, Document, Notice, ParaKind, Paragraph, PartId, Refusal, Snapshot};

fn small() -> Document {
    Document::new(DRAFT, small_script())
}

/// Applies `command` to the small script and checks everything a command promises: the notices, the
/// reverse, one new version, a copy that follows along, and an exact return.
fn check(command: Command, expected: Vec<Paragraph>, notices: Vec<Notice>, reverse: Vec<Command>) {
    let mut document = small();
    let mut mirror = Mirror(plain(document.paragraphs()), vec![]);

    let (told, back) = document.apply(&command).unwrap();
    assert_eq!(plain(document.paragraphs()), expected);
    assert_eq!(told, notices);
    assert_eq!(back, reverse);
    assert_eq!(document.version(), 1);
    mirror.follow(&told);
    assert_eq!(mirror.0, expected);

    let (told, forward) = document.apply_all(&back).unwrap();
    assert_eq!(document, small());
    assert_eq!(forward, vec![command]);
    mirror.follow(&told);
    assert_eq!(mirror.0, small_script());
}

fn refuse(command: Command, expected: Refusal) {
    let mut document = small();
    assert_eq!(document.apply(&command), Err(expected), "{command:?}");
    assert_eq!(document, small());
    assert_eq!(document.version(), 0);
}

fn insert_text(number: u128, at: usize, text: &str) -> Command {
    Command::InsertText {
        part: DRAFT,
        at: place(number, at),
        text: text.to_owned(),
    }
}

fn delete_text(number: u128, start: usize, end: usize) -> Command {
    Command::DeleteText {
        part: DRAFT,
        para: id(number),
        start,
        end,
    }
}

fn split(number: u128, at: usize, new: u128, new_kind: ParaKind) -> Command {
    Command::Split {
        part: DRAFT,
        at: place(number, at),
        new_id: id(new),
        new_kind,
    }
}

fn join(first: u128, second: u128) -> Command {
    Command::Join {
        part: DRAFT,
        first: id(first),
        second: id(second),
    }
}

fn change_kind(number: u128, kind: ParaKind) -> Command {
    Command::ChangeKind {
        part: DRAFT,
        para: id(number),
        kind,
    }
}

fn insert_paras(after: Option<u128>, paras: Vec<Paragraph>) -> Command {
    Command::InsertParas {
        part: DRAFT,
        after: after.map(id),
        paras,
    }
}

fn delete_paras(ids: &[u128]) -> Command {
    Command::DeleteParas {
        part: DRAFT,
        ids: ids.iter().map(|&n| id(n)).collect(),
    }
}

fn move_paras(ids: &[u128], after: Option<u128>) -> Command {
    Command::MoveParas {
        part: DRAFT,
        ids: ids.iter().map(|&n| id(n)).collect(),
        after: after.map(id),
    }
}

/// The small script with its paragraphs in another order.
fn order(numbers: [usize; 4]) -> Vec<Paragraph> {
    numbers
        .iter()
        .map(|n| small_script()[n - 1].clone())
        .collect()
}

#[test]
fn an_empty_document_gets_one_empty_action() {
    let document = Document::new(DRAFT, vec![]);
    let paras = plain(document.paragraphs());
    assert_eq!(paras.len(), 1);
    assert_eq!((paras[0].kind, paras[0].text.as_str()), (Action, ""));
}

#[test]
fn a_repeated_id_gets_a_new_one_and_keeps_its_words() {
    let paras = vec![
        para(1, Action, "one"),
        para(1, Dialogue, "two"),
        para(2, Action, "three"),
        para(1, Lyric, "four"),
    ];
    let document = Document::new(DRAFT, paras.clone());
    let kept = plain(document.paragraphs());
    assert_eq!(kept[0], paras[0]);
    assert_eq!(kept[2], paras[2]);
    for row in [1, 3] {
        assert_eq!(kept[row].kind, paras[row].kind);
        assert_eq!(kept[row].text, paras[row].text);
        assert_ne!(kept[row].id, id(1));
    }
    assert_ne!(kept[1].id, kept[3].id);
}

#[test]
fn insert_text_counts_code_points() {
    let mut expected = small_script();
    expected[2].text = "a😀e\u{301}ñ🎬🇨🇦z".to_owned();
    check(
        insert_text(3, 4, "ñ🎬"),
        expected,
        vec![Notice::TextInserted {
            para: id(3),
            at: 4,
            wide_before: 1,
            text: "ñ🎬".to_owned(),
        }],
        vec![delete_text(3, 4, 6)],
    );
}

#[test]
fn insert_text_at_both_ends() {
    for (at, text) in [(0, ">Rain."), (5, "Rain.>")] {
        let mut expected = small_script();
        expected[3].text = text.to_owned();
        check(
            insert_text(4, at, ">"),
            expected,
            vec![Notice::TextInserted {
                para: id(4),
                at,
                wide_before: 0,
                text: ">".to_owned(),
            }],
            vec![delete_text(4, at, at + 1)],
        );
    }
}

#[test]
fn delete_text_counts_code_points() {
    let mut expected = small_script();
    expected[2].text = "a🇨🇦z".to_owned();
    check(
        delete_text(3, 1, 4),
        expected,
        vec![Notice::TextDeleted {
            para: id(3),
            start: 1,
            end: 4,
            wide_before: 0,
            wide_inside: 1,
        }],
        vec![insert_text(3, 1, "😀e\u{301}")],
    );
}

#[test]
fn split_in_the_middle_and_at_both_ends() {
    for (at, head, tail) in [(2, "Ra", "in."), (0, "", "Rain."), (5, "Rain.", "")] {
        let mut expected = small_script();
        expected[3].text = head.to_owned();
        expected.push(para(9, Note, tail));
        check(
            split(4, at, 9, Note),
            expected,
            vec![Notice::Split {
                para: id(4),
                at,
                wide_before: 0,
                new: id(9),
                kind: Note,
            }],
            vec![join(4, 9)],
        );
    }
}

#[test]
fn join_keeps_the_first_id_and_kind_and_comes_back_exactly() {
    let mut expected = small_script();
    expected[1].text = "MARAa😀e\u{301}🇨🇦z".to_owned();
    expected.remove(2);
    check(
        join(2, 3),
        expected,
        vec![Notice::Joined {
            first: id(2),
            at: 4,
            wide_before: 0,
            second: id(3),
        }],
        vec![split(2, 4, 3, Dialogue)],
    );
}

#[test]
fn change_kind_leaves_the_text_alone() {
    for kind in [Section(3), PageBreak, CutText] {
        let mut expected = small_script();
        expected[3].kind = kind;
        check(
            change_kind(4, kind),
            expected,
            vec![Notice::KindChanged { para: id(4), kind }],
            vec![change_kind(4, Action)],
        );
    }
}

#[test]
fn insert_paras_first_in_the_middle_and_last() {
    let new = vec![para(8, PageBreak, ""), para(9, Synopsis, "It rains.")];
    for (after, row) in [(None, 0), (Some(2), 2), (Some(4), 4)] {
        let mut expected = small_script();
        expected.splice(row..row, new.clone());
        check(
            insert_paras(after, new.clone()),
            expected,
            vec![Notice::ParasInserted {
                after: after.map(id),
                paras: new.clone(),
            }],
            vec![delete_paras(&[8, 9])],
        );
    }
}

#[test]
fn delete_paras_first_in_the_middle_and_last() {
    for (ids, after) in [([1, 2], None), ([2, 3], Some(1)), ([3, 4], Some(2))] {
        let gone: Vec<Paragraph> = small_script()
            .into_iter()
            .filter(|p| ids.contains(&p.id.as_u128()))
            .collect();
        let mut expected = small_script();
        expected.retain(|p| !gone.contains(p));
        check(
            delete_paras(&ids),
            expected,
            vec![Notice::ParasDeleted {
                ids: ids.map(id).to_vec(),
            }],
            vec![insert_paras(after, gone)],
        );
    }
}

#[test]
fn move_paras_up_and_down() {
    /// The paragraphs to move, where to, the new order, and where to for the way back.
    type Move<'a> = (&'a [u128], Option<u128>, [usize; 4], Option<u128>);
    let cases: [Move; 7] = [
        (&[1], Some(2), [2, 1, 3, 4], None),
        (&[1, 2], Some(4), [3, 4, 1, 2], None),
        (&[1, 2], Some(3), [3, 1, 2, 4], None),
        (&[2, 3], None, [2, 3, 1, 4], Some(1)),
        (&[3, 4], Some(1), [1, 3, 4, 2], Some(2)),
        (&[4], None, [4, 1, 2, 3], Some(3)),
        (&[2, 3, 4], None, [2, 3, 4, 1], Some(1)),
    ];
    for (ids, after, expected, back) in cases {
        check(
            move_paras(ids, after),
            order(expected),
            vec![Notice::ParasMoved {
                ids: ids.iter().map(|&n| id(n)).collect(),
                after: after.map(id),
            }],
            vec![move_paras(ids, back)],
        );
    }
}

#[test]
fn moving_to_the_same_place_or_into_itself_changes_nothing() {
    let cases: [(&[u128], Option<u128>); 7] = [
        (&[1], None),
        (&[1, 2], None),
        (&[2, 3], Some(1)),
        (&[2, 3], Some(2)),
        (&[2, 3], Some(3)),
        (&[1, 2, 3, 4], None),
        (&[1, 2, 3, 4], Some(4)),
    ];
    for (ids, after) in cases {
        refuse(move_paras(ids, after), Refusal::Nothing);
    }
}

#[test]
fn every_command_refuses_another_draft() {
    let draft = PartId::from_u128(0xbad);
    let commands = [
        Command::InsertText {
            part: draft,
            at: place(4, 0),
            text: "x".to_owned(),
        },
        Command::DeleteText {
            part: draft,
            para: id(4),
            start: 0,
            end: 1,
        },
        Command::Split {
            part: draft,
            at: place(4, 0),
            new_id: id(9),
            new_kind: Action,
        },
        Command::Join {
            part: draft,
            first: id(1),
            second: id(2),
        },
        Command::ChangeKind {
            part: draft,
            para: id(4),
            kind: Note,
        },
        Command::InsertParas {
            part: draft,
            after: None,
            paras: vec![para(9, Action, "")],
        },
        Command::DeleteParas {
            part: draft,
            ids: vec![id(1)],
        },
        Command::MoveParas {
            part: draft,
            ids: vec![id(1)],
            after: Some(id(2)),
        },
    ];
    for command in commands {
        refuse(command, Refusal::UnknownPart);
    }
}

#[test]
fn unknown_paragraphs_are_refused_wherever_they_are_named() {
    for command in [
        insert_text(9, 0, "x"),
        delete_text(9, 0, 1),
        split(9, 0, 8, Action),
        join(9, 1),
        join(1, 9),
        change_kind(9, Note),
        insert_paras(Some(9), vec![para(8, Action, "")]),
        delete_paras(&[9]),
        delete_paras(&[1, 9]),
        delete_paras(&[4, 9]),
        move_paras(&[9], None),
        move_paras(&[1, 9], None),
        move_paras(&[1], Some(9)),
    ] {
        refuse(command, Refusal::UnknownParagraph);
    }
}

#[test]
fn places_outside_the_text_are_refused() {
    for command in [
        insert_text(3, 8, "x"),
        insert_text(3, usize::MAX, "x"),
        delete_text(3, 0, 8),
        delete_text(3, 8, 9),
        delete_text(3, 2, 1),
        delete_text(3, 9, 9),
        split(3, 8, 9, Action),
    ] {
        refuse(command, Refusal::OutOfRange);
    }
}

#[test]
fn ids_already_in_use_are_refused() {
    refuse(split(4, 0, 1, Action), Refusal::DuplicateId);
    refuse(split(4, 0, 4, Action), Refusal::DuplicateId);
    refuse(
        insert_paras(None, vec![para(9, Action, ""), para(3, Action, "")]),
        Refusal::DuplicateId,
    );
    refuse(
        insert_paras(None, vec![para(9, Action, "a"), para(9, Action, "b")]),
        Refusal::DuplicateId,
    );
}

#[test]
fn only_a_paragraph_and_the_next_one_can_join() {
    refuse(join(1, 3), Refusal::NotNeighbors);
    refuse(join(2, 1), Refusal::NotNeighbors);
    refuse(join(2, 2), Refusal::NotNeighbors);
    refuse(join(4, 1), Refusal::NotNeighbors);
}

#[test]
fn paragraphs_that_are_not_one_run_in_order_are_refused() {
    for ids in [&[1, 3][..], &[2, 1], &[1, 1], &[1, 2, 2], &[4, 1]] {
        refuse(delete_paras(ids), Refusal::NotTogether);
        refuse(move_paras(ids, Some(4)), Refusal::NotTogether);
    }
}

#[test]
fn deleting_every_paragraph_is_refused() {
    refuse(delete_paras(&[1, 2, 3, 4]), Refusal::WouldEmpty);
}

#[test]
fn commands_that_would_change_nothing_are_refused() {
    for command in [
        insert_text(4, 0, ""),
        delete_text(4, 2, 2),
        change_kind(4, Action),
        insert_paras(None, vec![]),
        delete_paras(&[]),
        move_paras(&[], None),
    ] {
        refuse(command, Refusal::Nothing);
    }
}

#[test]
fn a_group_is_applied_in_order_and_its_reverse_undoes_it() {
    let mut document = small();
    let group = [
        split(4, 2, 9, Action),
        insert_text(9, 0, "g"),
        move_paras(&[9], None),
        join(9, 1),
    ];
    let mut mirror = Mirror(small_script(), vec![]);
    let (notices, reverse) = document.apply_all(&group).unwrap();
    assert_eq!(notices.len(), 4);
    assert_eq!(document.version(), 4);
    assert_eq!(
        plain(document.paragraphs())[0],
        para(9, Action, "gin.INT. LIGHTHOUSE - NIGHT")
    );
    mirror.follow(&notices);
    assert_eq!(mirror.0, plain(document.paragraphs()));

    let (_, forward) = document.apply_all(&reverse).unwrap();
    assert_eq!(document, small());
    assert_eq!(forward, group);
}

#[test]
fn a_group_with_one_bad_command_changes_nothing() {
    let mut document = small();
    let before = document.snapshot();
    let group = [
        split(4, 2, 9, Action),
        delete_paras(&[1, 2]),
        insert_text(77, 0, "x"),
    ];
    assert_eq!(document.apply_all(&group), Err(Refusal::UnknownParagraph));
    assert_eq!(document.paragraphs(), before.paragraphs());
    assert_eq!(document.version(), before.version());
    assert_eq!(document, small());
}

#[test]
fn every_kind_of_command_is_rolled_back() {
    let group = [
        insert_text(3, 2, "né"),
        delete_text(1, 0, 5),
        split(3, 3, 9, Note),
        join(1, 2),
        change_kind(4, CutText),
        insert_paras(
            Some(9),
            vec![para(10, ComicPage, "PAGE 1"), para(11, ComicPanel, "")],
        ),
        delete_paras(&[9, 10]),
        move_paras(&[11, 4], None),
        delete_paras(&[1, 1]),
    ];
    for length in 1..group.len() {
        let mut document = small();
        let mut commands = group[..length].to_vec();
        document.clone().apply_all(&commands).unwrap();
        commands.push(group[8].clone());
        assert_eq!(document.apply_all(&commands), Err(Refusal::NotTogether));
        assert_eq!(document, small());
        assert_eq!(document.version(), 0);
    }
}

#[test]
fn letters_that_count_twice_in_utf_16_are_counted() {
    let mut document = small();
    let wide = |document: &mut Document, command| match &document.apply(&command).unwrap().0[0] {
        Notice::TextInserted { wide_before, .. }
        | Notice::Split { wide_before, .. }
        | Notice::Joined { wide_before, .. } => (*wide_before, 0),
        Notice::TextDeleted {
            wide_before,
            wide_inside,
            ..
        } => (*wide_before, *wide_inside),
        other => panic!("{other:?}"),
    };
    // The text is a😀é🇨🇦z, where the accent is a letter of its own and the flag is two.
    assert_eq!(wide(&mut document, insert_text(3, 7, "x")), (3, 0));
    assert_eq!(wide(&mut document, insert_text(3, 1, "x")), (0, 0));
    assert_eq!(wide(&mut document, delete_text(3, 3, 7)), (1, 2));
    assert_eq!(wide(&mut document, split(3, 3, 9, Action)), (1, 0));
    assert_eq!(wide(&mut document, join(3, 9)), (1, 0));
}

/// What the page would show as something else: the ends of paragraphs, and signs nobody can see.
const NOT_CLEAN: [&str; 15] = [
    "a\rb",
    "a\r\nb",
    "a\u{2029}b",
    "a\u{c}b",
    "a\u{85}b",
    "a\u{2028}b",
    "a\u{b}b",
    "a\0b",
    "a\u{fdd0}b",
    "a\u{fdd1}b",
    "a\u{feff}b",
    "a\u{200b}b",
    "a\u{2060}b",
    "a\u{202a}b",
    "a\u{202e}b",
];

#[test]
fn text_that_is_not_clean_is_refused() {
    for text in NOT_CLEAN {
        refuse(insert_text(4, 0, text), Refusal::BadText);
        let paras = vec![para(8, Action, "fine"), para(9, Action, text)];
        refuse(insert_paras(None, paras), Refusal::BadText);
    }
    for text in [
        "a\nb", "a\tb", "e\u{301}", "\u{200c}", "\u{200d}", "\u{fdd2}",
    ] {
        small().apply(&insert_text(4, 0, text)).unwrap();
    }
}

#[test]
fn a_new_document_cleans_its_text_and_loses_no_words() {
    for text in NOT_CLEAN {
        let paras = vec![para(1, Lyric, text), para(2, Action, "next")];
        let document = Document::new(DRAFT, paras);
        let paras = plain(document.paragraphs());
        assert_eq!((paras[0].id, paras[0].kind), (id(1), Lyric));
        assert_eq!(paras.last(), Some(&para(2, Action, "next")));
        match text {
            "a\u{2028}b" | "a\u{b}b" => assert_eq!(paras[0].text, "a\nb"),
            "a\r\nb" | "a\rb" | "a\u{2029}b" | "a\u{c}b" | "a\u{85}b" => {
                assert_eq!((paras.len(), paras[0].text.as_str()), (3, "a"), "{text:?}");
                assert_eq!((paras[1].kind, paras[1].text.as_str()), (Lyric, "b"));
            }
            _ => assert_eq!(paras[0].text, "ab", "{text:?}"),
        }
    }
    let soft = vec![para(1, Dialogue, "one\ntwo\tthree")];
    let document = Document::new(DRAFT, soft.clone());
    assert_eq!(plain(document.paragraphs()), soft);
    // A line break inside the paragraph stays one while the rest is cleaned.
    let document = Document::new(DRAFT, vec![para(1, Dialogue, "one\ntwo\r\nthree\0")]);
    let paras = plain(document.paragraphs());
    assert_eq!(paras[0], para(1, Dialogue, "one\ntwo"));
    assert_eq!((paras.len(), paras[1].text.as_str()), (2, "three"));
}

#[test]
fn an_empty_group_changes_nothing() {
    let mut document = small();
    assert_eq!(document.apply_all(&[]), Ok((vec![], vec![])));
    assert_eq!(document.version(), 0);
}

#[test]
fn a_snapshot_is_unchanged_after_a_thousand_edits() {
    let mut document = small();
    let snapshot = document.snapshot();
    for n in 0..1_000_u128 {
        let edit = match n % 4 {
            0 => insert_text(3, 1, "x"),
            1 => split(4, 1, 100 + n, Action),
            2 => join(4, 99 + n),
            _ => move_paras(&[1], if n % 8 == 3 { Some(4) } else { None }),
        };
        document.apply(&edit).unwrap();
    }
    assert_eq!(snapshot.version(), 0);
    assert_eq!(plain(snapshot.paragraphs()), small_script());
    assert_eq!(document.version(), 1_000);
    assert_eq!(document.snapshot().version(), 1_000);
}

#[test]
fn a_document_made_from_a_snapshot_carries_on_from_it() {
    let mut document = small();
    document.apply(&insert_text(4, 0, "x")).unwrap();
    let mut copy = Document::from_snapshot(&document.snapshot());
    assert_eq!(copy, document);
    assert_eq!(copy.version(), 1);
    copy.apply(&insert_text(4, 0, "y")).unwrap();
    assert_ne!(copy, document);
}

#[test]
fn a_snapshot_can_be_read_from_another_thread() {
    fn send_and_sync<T: Send + Sync + 'static>() {}
    send_and_sync::<Snapshot>();
    send_and_sync::<Document>();

    let mut document = small();
    let snapshot = document.snapshot();
    let reader = std::thread::spawn(move || {
        (0..200).all(|_| plain(snapshot.paragraphs()) == small_script())
    });
    for _ in 0..1_000 {
        document.apply(&insert_text(4, 0, "x")).unwrap();
    }
    assert!(reader.join().unwrap());
}

/// The document remembers where it was last. Whatever happens to the paragraph since, no place may be off by a
/// letter, or words are torn apart.
#[test]
fn places_in_long_paragraphs_stay_right_whatever_happens_to_them() {
    let mut random = Random(7);
    for _ in 0..20 {
        let paras = (1..4).map(|n| {
            let text: String = (0..1_500).map(|_| *random.pick(&PIECES)).collect();
            para(n, Action, &text)
        });
        let paras: Vec<Paragraph> = paras.collect();
        let mut document = Document::new(DRAFT, paras.clone());
        let mut mirror = Mirror(paras, vec![]);
        let mut back: Vec<Command> = vec![];
        for _ in 0..200 {
            let op = Op::random(&mut random);
            let command = match back.pop().filter(|_| random.one_in(3)) {
                Some(command) => command,
                None => op.command(&document),
            };
            if let Ok((notices, reverse)) = document.apply(&command) {
                mirror.follow(&notices);
                assert_eq!(mirror, Mirror::of(&document), "{command:?}");
                back.extend(reverse);
            }
            let _ = document.check(op.place(&document, op.a, op.c));
        }
    }
}

/// The same ID can come back with other words, in edits that somebody else has made.
#[test]
fn a_paragraph_that_comes_back_with_other_words_is_a_new_one() {
    let other = "ééé😀é";
    let comes_back = || insert_paras(Some(1), vec![para(2, Action, other)]);
    for goes in [delete_paras(&[2]), join(1, 2)] {
        let paras = vec![para(1, Action, "aaaa"), para(2, Action, "aaaaaaaa")];
        let mut document = Document::new(DRAFT, paras);
        // The place that is remembered is in the paragraph that goes.
        document.check(place(2, 7)).unwrap();
        document.apply_all(&[goes.clone(), comes_back()]).unwrap();
        assert!(document.check(place(2, 6)).is_err(), "{goes:?}");
        document.apply(&insert_text(2, 4, "x")).unwrap();
        assert_eq!(document.paragraphs()[1].text, "ééé😀xé");
    }
}

/// In a paragraph as long as a novel, every letter would otherwise take as long as all of it.
#[test]
fn the_next_letter_costs_as_much_as_the_way_to_it() {
    let text = "été ".repeat(250_000);
    let mut document = Document::new(DRAFT, vec![para(1, Action, &text)]);
    let end = 1_000_000;
    document.apply(&insert_text(1, end, "a")).unwrap();
    let begun = document.work();
    assert!(begun >= 1_500_000, "{begun}");
    for n in 1..=1_000 {
        document.check(place(1, end + n)).unwrap();
        document.apply(&insert_text(1, end + n, "a")).unwrap();
    }
    let typed = document.work() - begun;
    assert!((1_000..50_000).contains(&typed), "{typed}");
    // What lies on the way counts, and so does what has to be moved.
    document.apply(&insert_text(1, end - 1_000, "a")).unwrap();
    let back = document.work() - begun - typed;
    assert!((3_000..10_000).contains(&back), "{back}");
    document.apply(&insert_text(1, 0, "a")).unwrap();
    assert!(document.work() - begun - typed - back >= 1_500_000);
}

#[test]
fn a_refusal_explains_itself_in_plain_words() {
    for refusal in [
        Refusal::UnknownPart,
        Refusal::UnknownParagraph,
        Refusal::OutOfRange,
        Refusal::DuplicateId,
        Refusal::NotNeighbors,
        Refusal::NotTogether,
        Refusal::WouldEmpty,
        Refusal::Nothing,
        Refusal::BadText,
        Refusal::UnknownField,
        Refusal::DuplicatePart,
        Refusal::DuplicateField,
        Refusal::BadName,
        Refusal::NoParagraphs,
        Refusal::WrongNeighbor,
        Refusal::NoDraft,
        Refusal::NoPlan,
        Refusal::NoScene,
        Refusal::OtherDraft(DRAFT),
        Refusal::TwoDrafts,
        Refusal::NotAlone,
    ] {
        let words = refusal.to_string();
        assert!(words.ends_with('.') && words.contains(' '), "{words:?}");
    }
}
