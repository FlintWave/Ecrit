// SPDX-License-Identifier: GPL-3.0-or-later
//! What the writer makes of a script. `writes` and `edit` check every promise of `write` each time: see
//! `assert_written`.
mod common;
mod fountain;

use ecrit_core::ParaKind::{self, *};
use ecrit_core::fountain::{Source, read, write};
use ecrit_core::{Command, Origin, ParaId, Paragraph, Place, Selection, Session};
use fountain::*;

/// A script that is open in the app.
struct Desk {
    session: Session,
    source: Source,
}

impl Desk {
    fn open(file: &str) -> Self {
        let opened = open(file);
        Self {
            session: desk(&opened),
            source: opened.source,
        }
    }

    fn id(&self, row: usize) -> ParaId {
        self.session.document().paragraphs()[row].id
    }

    fn run(&mut self, command: Command) {
        let at = Selection::cursor(Place {
            para: self.id(0),
            at: 0,
        });
        let (origin, draft) = (Origin::Menu, self.session.draft());
        let count = self.session.document().paragraphs().len();
        // The selection has to exist before and after, so the paragraph it is in may not go.
        let after = match &command {
            Command::DeleteParas { ids, .. } if ids.contains(&self.id(0)) => {
                let row = (0..count)
                    .find(|row| !ids.contains(&self.id(*row)))
                    .unwrap();
                Selection::cursor(Place {
                    para: self.id(row),
                    at: 0,
                })
            }
            _ => at,
        };
        self.session
            .run(
                vec![command],
                origin,
                0,
                at.within(draft),
                after.within(draft),
            )
            .unwrap();
    }

    fn change_text(&mut self, row: usize, text: &str) {
        let (draft, para) = (self.session.draft(), self.id(row));
        let old = &self.session.document().paragraphs()[row].text;
        let end = old.chars().count();
        let at = Place { para, at: 0 };
        if !text.is_empty() {
            self.run(Command::InsertText {
                part: draft,
                at,
                text: text.to_owned(),
            });
        }
        if end > 0 {
            let start = text.chars().count();
            self.run(Command::DeleteText {
                part: draft,
                para,
                start,
                end: start + end,
            });
        }
    }

    fn change_kind(&mut self, row: usize, kind: ParaKind) {
        let (draft, para) = (self.session.draft(), self.id(row));
        self.run(Command::ChangeKind {
            part: draft,
            para,
            kind,
        });
    }

    fn delete(&mut self, row: usize) {
        let (draft, ids) = (self.session.draft(), vec![self.id(row)]);
        self.run(Command::DeleteParas { part: draft, ids });
    }

    fn insert(&mut self, row: usize, paras: &[(ParaKind, &str)]) {
        let draft = self.session.draft();
        let after = row.checked_sub(1).map(|above| self.id(above));
        let paras = paras.iter().map(|(kind, text)| Paragraph {
            id: ParaId::random(),
            kind: *kind,
            text: (*text).to_owned(),
        });
        let paras = paras.collect();
        self.run(Command::InsertParas {
            part: draft,
            after,
            paras,
        });
    }

    fn move_to(&mut self, rows: std::ops::Range<usize>, to: usize) {
        let draft = self.session.draft();
        let ids = rows.map(|row| self.id(row)).collect();
        let after = to.checked_sub(1).map(|above| self.id(above));
        self.run(Command::MoveParas {
            part: draft,
            ids,
            after,
        });
    }

    fn saves(&mut self) -> String {
        let written = assert_written(&self.session.snapshot(), &self.source);
        self.source = written.source;
        String::from_utf8(written.file).unwrap()
    }
}

/// Opens a file, edits it and gives what is saved. Undoing it all has to give the file again, also when
/// it was saved in between.
#[track_caller]
fn edit(file: &str, change: impl Fn(&mut Desk)) -> String {
    let mut desk = Desk::open(file);
    change(&mut desk);
    let saved = desk.saves();
    while desk.session.undo(0).is_ok() {}
    assert_same_bytes(desk.saves().as_bytes(), file.as_bytes());
    saved
}

// Untouched text.

#[test]
fn one_edit_changes_the_bytes_of_one_paragraph() {
    for (name, file) in sample_scripts() {
        let opened = open(&file);
        let places = assert_nothing_missing(&file, &opened);
        let count = opened.paras.len();
        // Every paragraph of a short script, and some of a long one.
        for row in (0..count).step_by(count / 60 + 1) {
            let para = &opened.paras[row];
            if para.text.trim().is_empty() {
                continue;
            }
            let mut desk = Desk {
                session: desk(&opened),
                source: opened.source.clone(),
            };
            let middle = para.text.chars().count().div_ceil(2);
            let at = Place {
                para: para.id,
                at: middle,
            };
            let draft = desk.session.draft();
            desk.run(Command::InsertText {
                part: draft,
                at,
                text: "x y".to_owned(),
            });
            let saved = write(&desk.session.snapshot(), &desk.source).file;
            let place = &places[row];
            let (before, after) = (&file[..place.start], &file[place.end..]);
            let is_same_around = saved.starts_with(before.as_bytes())
                && saved.ends_with(after.as_bytes())
                && saved.len() >= before.len() + after.len();
            assert!(is_same_around, "{para:?} in {name}");
            let changed = &saved[before.len()..saved.len() - after.len()];
            let changed = String::from_utf8_lossy(changed);
            assert!(changed.contains("x y"), "{changed:?}");
        }
    }
}

#[test]
fn an_edit_that_is_undone_leaves_no_trace() {
    let file = "Title: x\r\n\r\n\r\n  .POV  \r\n\r\n\t\tBOB\r\n\tHi.\r\n\x20\x20\r\n\tHo.\r\n \r\n\r\nA\0.";
    let saved = edit(file, |desk| {
        for row in 0..5 {
            desk.change_text(row, "Something else");
        }
    });
    assert!(saved.starts_with("Title: x\r\n\r\n\r\n"));
    assert_eq!(edit(file, |desk| desk.delete(1)).matches("BOB").count(), 0);
    edit(file, |desk| desk.move_to(1..3, 0));
}

#[test]
fn a_moved_scene_keeps_its_bytes() {
    let file = "INT. A\n\nOne.\n\n\n\tINT. B \n\n   Two.  \n\nBOB  \n\tHi.\n\n\nINT. C\n\nThree.\n";
    let saved = edit(file, |desk| desk.move_to(2..6, 0));
    assert_eq!(
        saved,
        "\tINT. B \n\n   Two.  \n\nBOB  \n\tHi.\n\nINT. A\n\nOne.\n\n\nINT. C\n\nThree.\n"
    );
    // A second blank line above a heading goes where the heading goes.
    let saved = edit(file, |desk| desk.move_to(0..2, 6));
    assert!(saved.starts_with("\tINT. B \n\n"), "{saved:?}");
    assert!(
        saved.ends_with("\tHi.\n\nINT. A\n\nOne.\n\n\nINT. C\n\nThree.\n"),
        "{saved:?}"
    );
}

#[test]
fn a_scene_that_was_cut_and_pasted_counts_as_untouched() {
    let file = "INT. A\n\n  One.\n\n\t\tBOB\n\tHi.\n";
    let mut desk = Desk::open(file);
    let cut = desk.session.document().paragraphs()[2..].to_vec();
    desk.delete(3);
    desk.delete(2);
    assert_eq!(desk.saves(), "INT. A\n\n  One.\n");
    let draft = desk.session.draft();
    let after = Some(desk.id(1));
    let paras = cut.iter().map(|para| para.as_ref().clone()).collect();
    desk.run(Command::InsertParas {
        part: draft,
        after,
        paras,
    });
    assert_eq!(desk.saves(), file);
}

#[test]
fn blank_space_that_belongs_to_nobody() {
    // In front of the first paragraph, and behind the last.
    let file = "\n\nOne.\n \n\n\nTwo.\n\n\n";
    assert_eq!(
        edit(file, |desk| desk.insert(0, &[(Action, "New.")])),
        "\n\nNew.\n\nOne.\n \n\n\nTwo.\n\n\n"
    );
    assert_eq!(
        edit(file, |desk| desk.insert(4, &[(Action, "New.")])),
        "\n\nOne.\n \n\n\nTwo.\n\nNew.\n\n\n"
    );
    // Two of the blank lines are empty paragraphs, and go one at a time.
    assert_eq!(
        edit(file, |desk| desk.delete(1)),
        "\n\nOne.\n\n\nTwo.\n\n\n"
    );
    assert_eq!(edit(file, |desk| desk.delete(3)), "\n\nOne.\n \n\n\n\n\n");
    assert_eq!(edit(file, |desk| desk.delete(0)), "\n\n\n\nTwo.\n\n\n");
    // A file without a final line ending stays without one.
    assert_eq!(
        edit("One.", |desk| desk.insert(1, &[(Action, "Two.")])),
        "One.\n\nTwo."
    );
    assert_eq!(edit("One.\r\n\r\nTwo.", |desk| desk.delete(1)), "One.");
    // Spaces that hold nothing outside a speech would hold a new one together.
    let file = "One.\n   \nTwo.\n   \n";
    assert_eq!(
        edit(file, |desk| desk
            .insert(1, &[(Character, "BOB"), (Dialogue, "Hi.")])),
        "One.\n\nBOB\nHi.\n\nTwo.\n   \n"
    );
    assert_eq!(
        edit(file, |desk| {
            desk.change_kind(0, Character);
            desk.change_kind(1, Dialogue);
        }),
        "@One.\nTwo.\n\n   \n"
    );
}

#[test]
fn space_that_would_mean_something_else_now() {
    // Three spaces hold nothing between two paragraphs of action. Below a speech they would.
    assert_eq!(
        edit("One.\n   \nTwo.", |desk| {
            desk.change_kind(0, Dialogue);
            desk.insert(0, &[(Character, "BOB")]);
        }),
        "BOB\nOne.\n\nTwo."
    );
    // Only the paragraph that looks like a name gets a mark, and not the one it would have talked over.
    assert_eq!(
        edit("One.\n   \nTwo.", |desk| desk
            .change_text(0, "ONE\nand more")),
        "!ONE\nand more\n   \nTwo."
    );
    assert_eq!(
        edit("So.\n~la\n[[x]]\n# Act", |desk| desk.change_text(0, "SO")),
        "!SO\n~la\n[[x]]\n# Act"
    );
    // An old Mac line ending and a Unix one stay two when the spaces between them go.
    assert_eq!(
        edit("One.\n\r \nTwo.", |desk| desk.change_kind(1, Note)),
        "One.\n\r\r\nTwo."
    );
    // A blank line that was held in a speech stays in it, whatever comes below, and is an ordinary one
    // when the name is gone.
    let file = "BOB\n~la\n  \n\nTwo.";
    assert_eq!(
        edit(file, |desk| desk.insert(3, &[(Centered, "x")])),
        "BOB\n~la\n  \n\n> x <\n\nTwo."
    );
    assert_eq!(edit(file, |desk| desk.delete(0)), "~la\n\n  \nTwo.");
    // A blank line loses the spaces that held it when it is not in a speech any more.
    let mut desk = Desk::open("");
    desk.insert(0, &[(Character, "BOB")]);
    desk.insert(2, &[(Dialogue, "Hi.")]);
    assert_eq!(desk.saves(), "@BOB\n  \nHi.\n");
    desk.delete(2);
    assert_eq!(desk.saves(), "@BOB\n\n\n");
    desk.delete(0);
    assert_eq!(desk.saves(), "");
    // A lyric that became part of a speech does not take the line below it along.
    assert_eq!(
        edit("So.\n~la\n> Fade.", |desk| desk.change_kind(0, Character)),
        "@So.\n~la\n\n> Fade."
    );
    // A page break that got words does not touch what stood right below it.
    assert_eq!(
        edit("===\nINT. X", |desk| desk.change_text(0, "Words")),
        "===\n\nWords\n\nINT. X"
    );
}

#[test]
fn files_without_a_paragraph() {
    let typed = |file: &str| {
        let mut desk = Desk::open(file);
        assert_eq!(desk.saves(), file);
        desk.change_text(0, "Hi.");
        desk.saves()
    };
    assert_eq!(typed(""), "Hi.\n");
    assert_eq!(typed("\r\n"), "\r\nHi.\r\n");
    assert_eq!(typed("\n   "), "\n   \nHi.\n");
    assert_eq!(typed("\u{feff}"), "\u{feff}Hi.\n");
    assert_eq!(typed("Title: x"), "Title: x\n\nHi.\n");
    assert_eq!(typed("Title: x\n"), "Title: x\n\nHi.\n");
    assert_eq!(typed("Title: x\n\n"), "Title: x\n\nHi.\n");
    assert_eq!(typed("Title: x\n\n  "), "Title: x\n\n  \nHi.\n");
    let block = "/* BEAT: {} END_BEAT */";
    assert_eq!(typed(block), format!("Hi.\n\n{block}"));
    assert_eq!(
        typed(&format!("Title: x\n\n{block}\n")),
        format!("Title: x\n\nHi.\n\n{block}\n")
    );
}

#[test]
fn new_paragraphs_go_in_front_of_the_hidden_block_of_beat() {
    let block =
        "/* If you're seeing this, you can remove the following stuff - BEAT: {} END_BEAT */";
    let file = format!("One.\n\n{block}\n");
    assert_eq!(
        edit(&file, |desk| desk.insert(1, &[(Action, "Two.")])),
        format!("One.\n\nTwo.\n\n{block}\n")
    );
    assert_eq!(
        edit(&file, |desk| desk.change_text(0, "")),
        format!("\n\n{block}\n")
    );
    // What looks like the block, but was written as cut text, stays cut text.
    let inside = &block[2..block.len() - 2];
    let saved = writes(&[(Action, "One."), (CutText, inside)]);
    assert_eq!(
        opens(&saved),
        [(Action, "One.".to_owned()), (CutText, inside.to_owned())]
    );
    let file = format!("One.\n\n{block}\n\nTwo.");
    edit(&file, |desk| desk.delete(2));
}

#[test]
fn new_lines_end_like_most_lines_of_the_file() {
    let new = [
        (Character, "BOB"),
        (Dialogue, "Hi.\n\nHo."),
        (CutText, "a\n\nb"),
    ];
    let insert = |file: &str| edit(file, |desk| desk.insert(1, &new));
    assert_eq!(
        insert("A.\r\n\r\nB.\r\n"),
        "A.\r\n\r\nBOB\r\nHi.\r\n  \r\nHo.\r\n\r\n/*a\r\n\r\nb*/\r\n\r\nB.\r\n"
    );
    assert_eq!(
        insert("A.\r\rB."),
        "A.\r\rBOB\rHi.\r  \rHo.\r\r/*a\r\rb*/\r\rB."
    );
    assert_eq!(
        insert("A.\r\n\r\n\nB.\n\n"),
        "A.\n\nBOB\nHi.\n  \nHo.\n\n/*a\n\nb*/\n\n\nB.\n\n"
    );
}

// Marks, and neighbors that need one.

#[test]
fn plain_where_that_is_enough_and_marked_where_it_is_not() {
    let rows: [(ParaKind, &str, &str); 58] = [
        (SceneHeading, "INT. HOUSE", "INT. HOUSE"),
        (SceneHeading, "HOUSE", ".HOUSE"),
        (SceneHeading, "int", ".int"),
        (SceneHeading, "  EXT. SEA", "EXT. SEA"),
        (SceneHeading, "[[x]] HOUSE", "[[x]] .HOUSE"),
        (Action, "He leaves.", "He leaves."),
        (Action, "INT. NOTHING", "!INT. NOTHING"),
        (Action, "CUT TO:", "!CUT TO:"),
        (Action, "CUT TO: ", "CUT TO: "),
        (Action, "BOB", "BOB"),
        (Action, "BOB\nleaves", "!BOB\nleaves"),
        (Action, "=x", "!=x"),
        (Action, "===", "!==="),
        (Action, "#5", "!#5"),
        (Action, "~", "!~"),
        (Action, "> x", "!> x"),
        (Action, "@", "!@"),
        (Action, "!", "!!"),
        (Action, ".x", "!.x"),
        (Action, "...", "..."),
        (Action, "[[x]]", "![[x]]"),
        (Action, "/* x */", "!/* x */"),
        (Action, "[[x]] /* y */", "[[x]] /* y */"),
        (Action, "  x\n\ty ", "  x\n\ty "),
        (Action, "a\n~b\nc", "!a\n!~b\nc"),
        (Action, "a\n[[b]]", "!a\n![[b]]"),
        (Action, "a [[b\nc]] d", "a [[b\nc]] d"),
        (Action, "a [[b\n\nc]] d", "a [[b\n  \nc]] d"),
        (Action, "a /* b\n\nc */ d", "a /* b\n\nc */ d"),
        (Action, "\na\n", "!\na\n!"),
        (Action, "Title: x", "!Title: x"),
        (Character, "McCLANE", "@McCLANE"),
        (Character, "BOB", "@BOB"),
        (Character, "23", "@23"),
        (Character, "@x", "@@x"),
        (Character, "[[x]]", "@[[x]]"),
        (Transition, "CUT TO:", "CUT TO:"),
        (Transition, "CUT TO: ", "> CUT TO: "),
        (Transition, "Fade.", "> Fade."),
        (Transition, "> x", "> > x"),
        (Lyric, "a\n\n~b", "~a\n~\n~~b"),
        (Lyric, "[[x]]", "~[[x]]"),
        (Centered, "THE END", "> THE END <"),
        (Centered, "a\n\n<b>", "> a <\n> <\n> <b> <"),
        (Section(1), "Act", "# Act"),
        (Section(3), "#1", "### #1"),
        (Synopsis, "x", "= x"),
        (Synopsis, "==", "= =="),
        (Note, "x", "[[x]]"),
        (Note, " x ", "[[ x ]]"),
        (Note, "\na\n\nb\n", "[[\na\n  \nb\n]]"),
        (Note, "a /* b", "[[a /* b]]"),
        (Note, "[a", "[[[a]]"),
        (CutText, "a\n\nb", "/*a\n\nb*/"),
        (CutText, "[[ a", "/*[[ a*/"),
        (CutText, "/ a *", "/*/ a **/"),
        (PageBreak, "", "==="),
        (PageBreak, "  ", "==="),
    ];
    for (kind, text, wanted) in rows {
        assert_eq!(writes(&[(kind, text)]), format!("{wanted}\n"), "{kind:?}");
        assert_eq!(differs(&[(kind, text)]), [], "{kind:?} {text:?}");
        let between = [(Action, "One."), (kind, text), (Action, "Two.")];
        assert_eq!(differs(&between), [], "{kind:?} {text:?}");
        if text != "Title: x" {
            assert_eq!(writes(&between), format!("One.\n\n{wanted}\n\nTwo.\n"));
        }
    }
}

#[test]
fn speeches() {
    let speech = [
        (Character, "BOB"),
        (Parenthetical, "(low)"),
        (Dialogue, "Hi.\n\nHo."),
        (Lyric, "La\nla"),
        (Note, "x"),
        (Dialogue, "INT. X"),
        (CutText, "y\n\nz"),
        (Dialogue, "Bye.\n"),
        (Action, "He leaves."),
    ];
    let wanted =
        "BOB\n(low)\nHi.\n  \nHo.\n~La\n~la\n[[x]]\nINT. X\n/*y\n\nz*/\nBye.\n  \n\nHe leaves.\n";
    assert_eq!(writes(&speech), wanted);
    assert_eq!(differs(&speech), []);
    // A note below the last line of a speech is not part of it.
    assert_eq!(
        writes(&[
            (Character, "BOB"),
            (Dialogue, "Hi."),
            (Note, "x"),
            (Action, "He leaves.")
        ]),
        "BOB\nHi.\n\n[[x]]\n\nHe leaves.\n"
    );
    assert_eq!(
        writes(&[(Character, "BOB"), (Lyric, "La"), (Lyric, "la")]),
        "BOB\n~La\n\n~la\n"
    );
    assert_eq!(
        writes(&[(Character, "BOB"), (Note, "x"), (Dialogue, "Hi.")]),
        "BOB\n[[x]]\nHi.\n"
    );
    // Blank lines inside a speech are held.
    assert_eq!(
        writes(&[
            (Character, "BOB"),
            (Dialogue, "Hi."),
            (Dialogue, ""),
            (Dialogue, "Ho.")
        ]),
        "BOB\nHi.\n  \nHo.\n"
    );
    assert_eq!(
        writes(&[(Character, "BOB"), (Action, ""), (Dialogue, "Hi.")]),
        "@BOB\n  \nHi.\n"
    );
}

#[test]
fn empty_paragraphs_are_blank_lines() {
    for kind in ALL_KINDS {
        if kind == PageBreak {
            continue;
        }
        for text in ["", "  "] {
            assert_eq!(
                writes(&[(Action, "a"), (kind, text), (Action, "b")]),
                "a\n\n\nb\n",
                "{kind:?}"
            );
        }
        assert_eq!(writes(&[(kind, "")]), "", "{kind:?}");
    }
    let empty = (Action, "");
    assert_eq!(
        writes(&[(Action, "a"), empty, empty, (SceneHeading, "INT. X")]),
        "a\n\n\n\n\nINT. X\n"
    );
    assert_eq!(writes(&[empty, (Action, "a"), empty]), "\na\n\n\n");
}

/// Texts that look like something else, or that end or start with half a mark.
const AWKWARD: [&str; 40] = [
    "BOB",
    "Bob",
    "INT. HOUSE",
    ".x",
    "...",
    "CUT TO:",
    "CUT TO: ",
    "> x <",
    "> x",
    "x <",
    "=x",
    "===",
    "# x",
    "~x",
    "!x",
    "@x",
    "(x)",
    "(x",
    "[[x]]",
    "[[x]] [[y]]",
    "/* x */",
    "[[",
    "/*",
    "]]",
    "*/",
    "x [[",
    "x ]] y",
    "x */",
    "[",
    "/",
    "*",
    "Title: x",
    "a\nb",
    "a\n\nb",
    "A\n~b",
    "\nx",
    "x\n",
    " x ",
    "\u{a0}",
    "BEAT: x END_BEAT",
];

#[test]
fn every_kind_beside_every_other_with_awkward_texts() {
    // Whatever they are, the words are there, and everything not reported is what it was.
    for first in ALL_KINDS {
        for second in ALL_KINDS {
            for (n, text) in AWKWARD.iter().enumerate() {
                let other = AWKWARD[(n * 7 + 3) % AWKWARD.len()];
                for (above, below) in [(*text, "word"), ("word", *text), (*text, other)] {
                    writes(&[(first, above), (second, below)]);
                }
                writes(&[
                    (Character, "BOB"),
                    (first, text),
                    (second, other),
                    (Dialogue, "Hi."),
                ]);
            }
        }
    }
}

#[test]
fn every_kind_beside_every_other_comes_back_the_same() {
    let text = |kind| match kind {
        Parenthetical => "(word)",
        PageBreak => "",
        _ => "Some words",
    };
    let sayable = ALL_KINDS
        .iter()
        .copied()
        .filter(|kind| !matches!(kind, Section(0) | ComicPage | ComicPanel));
    let sayable: Vec<ParaKind> = sayable.collect();
    let is_spoken = |kind| matches!(kind, Dialogue | Parenthetical);
    for first in &sayable {
        for second in &sayable {
            for third in &sayable {
                let mut script = vec![];
                for kind in [*first, *second, *third] {
                    let above = script.last().map(|(kind, _)| *kind);
                    let in_speech =
                        [Some(Character), Some(Dialogue), Some(Parenthetical)].contains(&above);
                    if is_spoken(kind) && !in_speech || kind == Dialogue && above == Some(Dialogue)
                    {
                        script.push((Character, "Bob"));
                    }
                    script.push((kind, text(kind)));
                }
                let script: Vec<_> = script.iter().map(|(kind, text)| (*kind, *text)).collect();
                assert_eq!(differs(&script), [], "{script:?}");
            }
        }
    }
}

#[test]
fn a_neighbor_that_would_mean_something_else_gets_its_mark() {
    // A name whose speech was deleted.
    assert_eq!(
        edit("One.\n\nBOB\nHi.\n\nTwo.", |desk| desk.delete(2)),
        "One.\n\n@BOB\n\nTwo."
    );
    // Action moved under a name.
    assert_eq!(
        edit("One.\n\nBOB\nHi.", |desk| desk.move_to(0..1, 2)),
        "@BOB\n\nOne.\n\nHi."
    );
    // A heading that lost its blank line, or the paragraph that counted as one.
    assert_eq!(
        edit("===\nINT. X\n\nOne.", |desk| desk.change_kind(0, Action)),
        "\n\nINT. X\n\nOne."
    );
    assert_eq!(
        edit("# Act\nINT. X", |desk| desk.change_kind(0, Action)),
        "Act\n\nINT. X"
    );
    assert_eq!(
        edit("[[a]]\nINT. X", |desk| desk.change_text(0, "a ]] b")),
        "[[a ]\u{2060}] b]]\nINT. X"
    );
    // A page break next to text.
    assert_eq!(
        edit("One.\n\n===\n\nTwo.", |desk| desk.delete(0)),
        "===\n\nTwo."
    );
    assert_eq!(
        edit("# Act\n===\nTwo.", |desk| desk.change_kind(0, Lyric)),
        "~Act\n\n===\nTwo."
    );
    // What comes first in the file and looks like a title page.
    assert_eq!(
        edit("One.\n\nDate: x\n\nTwo.", |desk| desk.delete(0)),
        "!Date: x\n\nTwo."
    );
    assert_eq!(
        edit("One.\n\nNOTES:\nHi.", |desk| desk.delete(0)),
        "@NOTES:\nHi."
    );
    // With a title page of its own above it, it cannot be taken for one.
    assert_eq!(
        edit("Title: y\n\nOne.\n\nDate: x", |desk| desk.delete(0)),
        "Title: y\n\nDate: x"
    );
}

#[test]
fn a_mark_that_nothing_closes_swallows_nothing() {
    let j = '\u{2060}';
    let file = "One.\n\nTwo.\n\nBOB\nHi.\n\n/* cut */\n\nThree.\n";
    // With an end further down, the two halves are kept apart by something that nobody can see.
    let saved = edit(file, |desk| desk.change_text(0, "One /* two"));
    assert_eq!(saved, file.replace("One.", &format!("One /{j}* two")));
    assert_eq!(opens(&saved)[0], (Action, "One /* two".to_owned()));
    // Without one, and behind the last end, nothing is needed.
    let saved = edit(file, |desk| desk.change_text(5, "Three /* four"));
    assert_eq!(saved, file.replace("Three.", "Three /* four"));
    // The end may be typed later, and in a paragraph far below.
    let file = "One /* two.\n\nTwo.\n\nThree.\n";
    let saved = edit(file, |desk| desk.change_text(2, "Three */ four"));
    assert_eq!(saved, format!("One /{j}* two.\n\nTwo.\n\nThree */ four\n"));
    // The hidden block of Beat has an end too.
    let file = "One.\n\nTwo.\n\n/* BEAT: {} END_BEAT */";
    let saved = edit(file, |desk| desk.change_text(0, "One /*"));
    assert_eq!(
        saved,
        format!("One /{j}*\n\nTwo.\n\n/* BEAT: {{}} END_BEAT */")
    );

    // A note reaches only to the next blank line.
    let file = "BOB\nHi.\n(x)\nHo.\n\n[[y]]\n";
    let saved = edit(file, |desk| desk.change_text(1, "Hi [["));
    assert_eq!(saved, file.replace("Hi.", "Hi [["));
    let saved = edit(file, |desk| {
        desk.change_text(1, "Hi [[");
        desk.change_text(3, "Ho ]]");
    });
    assert_eq!(saved, format!("BOB\nHi [{j}[\n(x)\nHo ]]\n\n[[y]]\n"));
    let saved = edit(file, |desk| {
        desk.change_text(1, "Hi [[[ a");
        desk.insert(3, &[(Note, "n")]);
    });
    assert_eq!(
        saved,
        format!("BOB\nHi [{j}[{j}[ a\n(x)\n[[n]]\nHo.\n\n[[y]]\n")
    );
    // Many at once.
    let paras: Vec<(ParaKind, &str)> = (0..200).map(|_| (Action, "a /* b [[ c")).collect();
    let with_end = [paras, vec![(CutText, "x")]].concat();
    assert_eq!(writes(&with_end).matches(j).count(), 200);
}

#[test]
fn a_mark_that_was_needed_for_a_moment_goes_away_again() {
    let j = '\u{2060}';
    let mut desk = Desk::open("INT. HOUSE\n\nShe waits.\n\nThree.\n");
    // A name is typed, and the script is saved before its speech is there.
    desk.insert(2, &[(Character, "BOB")]);
    assert_eq!(desk.saves(), "INT. HOUSE\n\nShe waits.\n\n@BOB\n\nThree.\n");
    desk.insert(3, &[(Dialogue, "Hi.")]);
    assert_eq!(
        desk.saves(),
        "INT. HOUSE\n\nShe waits.\n\nBOB\nHi.\n\nThree.\n"
    );
    // The same for a joiner, for action that looked like a heading, and for a transition.
    desk.change_text(1, "She /* waits.");
    desk.change_text(4, "Three */ four.");
    assert!(desk.saves().contains(&format!("She /{j}* waits.")));
    desk.change_text(4, "EXT. SEA");
    let saved = desk.saves();
    assert!(
        saved.contains("She /* waits.") && saved.ends_with("!EXT. SEA\n"),
        "{saved:?}"
    );
    desk.change_text(4, "EXTRA");
    desk.insert(5, &[(Transition, "CUT TO")]);
    assert!(desk.saves().ends_with("\n\nEXTRA\n\n> CUT TO\n"));
    desk.change_text(5, "CUT TO:");
    assert!(desk.saves().ends_with("\n\nEXTRA\n\nCUT TO:\n"));
    // A mark that was in the opened file stays, needed or not.
    let file = format!("!One /{j}* two.\n\n@BOB\nHi.\n\n> CUT TO:\n\n.INT. X\n");
    assert_eq!(
        edit(&file, |desk| desk.change_text(2, "Ho.")),
        file.replace("Hi.", "Ho.")
    );
}

// What Fountain cannot say.

#[test]
fn a_speech_without_a_name() {
    assert_eq!(writes(&[(Dialogue, "Hi.")]), "Hi.\n");
    assert_eq!(differs(&[(Dialogue, "Hi.")]), [(0, Action)]);
    assert_eq!(
        writes(&[(Parenthetical, "(x)"), (Dialogue, "INT. X\n~la")]),
        "(x)\n\n!INT. X\n!~la\n"
    );
    let script = [
        (Character, "BOB"),
        (Action, "He leaves."),
        (Dialogue, "Hi."),
        (Parenthetical, "(x)"),
    ];
    assert_eq!(writes(&script), "@BOB\n\nHe leaves.\n\nHi.\n\n(x)\n");
    assert_eq!(differs(&script), [(2, Action), (3, Action)]);
    // A name that was cleared does not leave its speech to the one above.
    let script = [
        (Character, "BOB"),
        (Dialogue, "Hi."),
        (Character, ""),
        (Dialogue, "Ho."),
    ];
    assert_eq!(writes(&script), "BOB\nHi.\n\n\nHo.\n");
    assert_eq!(differs(&script), [(3, Action)]);
    // With a new name it is a speech again.
    let mut desk = Desk::open("One.\n\nBOB\nHi.\n");
    desk.change_text(1, "");
    assert_eq!(desk.saves(), "One.\n\n\nHi.\n");
    desk.change_text(1, "LENA");
    assert_eq!(desk.saves(), "One.\n\nLENA\nHi.\n");
}

#[test]
fn two_speeches_in_a_row_become_one() {
    let script = [(Character, "BOB"), (Dialogue, "Hi."), (Dialogue, "Ho.")];
    assert_eq!(writes(&script), "BOB\nHi.\nHo.\n");
    assert_eq!(differs(&script), [(2, Dialogue)]);
}

#[test]
fn a_speech_that_looks_like_a_parenthetical_or_a_lyric() {
    let script = [
        (Character, "BOB"),
        (Dialogue, "(x)"),
        (Dialogue, "~x"),
        (Parenthetical, "y"),
        (Dialogue, "[[z]]"),
    ];
    assert_eq!(writes(&script), "BOB\n(x)\n~~x\ny\n[[z]]\n");
    assert_eq!(
        differs(&script),
        [(1, Parenthetical), (2, Lyric), (3, Dialogue), (4, Note)]
    );
    let script = [
        (Character, "BOB"),
        (Dialogue, "Hi.\n(x)\nHo."),
        (Parenthetical, "(a\nb)"),
    ];
    assert_eq!(differs(&script), [(1, Parenthetical), (2, Dialogue)]);
}

#[test]
fn spaces_at_the_start_of_a_line_that_is_spoken_or_sung() {
    // Fountain has no way to keep them, so the paragraph is named. Its kind and its words are right.
    let script = [
        (Character, "ANN"),
        (Dialogue, "Roses are red,\n    violets are blue."),
        (Lyric, "la\n\tla"),
        (Parenthetical, " (x)"),
        (Dialogue, "And so on.  \n   \nEnd."),
    ];
    let wanted = "ANN\nRoses are red,\nviolets are blue.\n~la\n~la\n(x)\nAnd so on.  \n  \nEnd.\n";
    assert_eq!(writes(&script), wanted);
    assert_eq!(
        differs(&script),
        [(1, Dialogue), (2, Lyric), (3, Parenthetical)]
    );
    // Where they mean nothing, or are kept, there is nothing to tell.
    assert_eq!(
        differs(&[(SceneHeading, "  INT. X"), (Action, "  x"), (Note, "  x")]),
        []
    );
}

#[test]
fn a_blank_line_at_the_edge_of_a_kind_that_is_one_line() {
    let kinds = [SceneHeading, Character, Transition, Section(1), Synopsis];
    for (kind, wanted) in kinds.into_iter().zip([".x", "@x", "> x", "# x", "= x"]) {
        for text in ["x\n", "\nx", "\n \nx\n\n"] {
            let script = [(Action, "a"), (kind, text), (Action, "b")];
            assert_eq!(writes(&script), format!("a\n\n{wanted}\n\nb\n"));
            assert_eq!(differs(&script), [], "{kind:?} {text:?}");
        }
        assert_eq!(differs(&[(kind, "x\n\ny")]), [(0, kind)]);
    }
}

#[test]
fn marks_that_meet_at_the_edges_of_lines() {
    let j = '\u{2060}';
    // The end stands at the very start of the next line.
    let script = [
        (Character, "BOB"),
        (Dialogue, "Hi /*"),
        (Parenthetical, "*/ (x)"),
        (Dialogue, "Ho."),
    ];
    assert_eq!(writes(&script), format!("BOB\nHi /{j}*\n*/ (x)\nHo.\n"));
    let script = [
        (Character, "BOB"),
        (Dialogue, "Hi [["),
        (Parenthetical, "]] (x)"),
    ];
    assert_eq!(writes(&script), format!("BOB\nHi [{j}[\n]] (x)\n"));
    // The paragraph below has an end and then opens another note, which has none.
    let script = [
        (Character, "BOB"),
        (Dialogue, "a [["),
        (Parenthetical, "(b ]] c [[)"),
        (Dialogue, "d"),
    ];
    assert_eq!(writes(&script), format!("BOB\na [{j}[\n(b ]] c [[)\nd\n"));
}

#[test]
fn a_note_or_cut_text_with_its_own_end_in_it_stays_hidden() {
    let j = '\u{2060}';
    let rows = [
        (Note, "a ]] b", format!("[[a ]{j}] b]]")),
        (Note, "a]", format!("[[a]{j}]]")),
        (Note, "]]", format!("[[]{j}]{j}]]")),
        (Note, "]a", "[[]a]]".to_owned()),
        (Note, "[[a]]", format!("[[[[a]{j}]{j}]]")),
        (Note, "a ]]\n\nb\n", format!("[[a ]{j}]\n  \nb\n]]")),
        (Note, "\n\na", "[[\n  \na]]".to_owned()),
        (Note, "*/ a /*", "[[*/ a /*]]".to_owned()),
        (
            CutText,
            "He /* x */ sits.",
            format!("/*He /* x *{j}/ sits.*/"),
        ),
        (CutText, "*/", format!("/**{j}/*/")),
        (CutText, "/", "/*/*/".to_owned()),
        (CutText, "a*", "/*a**/".to_owned()),
        (CutText, "[[a ]] b", "/*[[a ]] b*/".to_owned()),
        (
            CutText,
            "\n\nINT. X\n\nBOB\nHi */.\n",
            format!("/*\n\nINT. X\n\nBOB\nHi *{j}/.\n*/"),
        ),
        (
            CutText,
            "BEAT: */ END_BEAT",
            format!("/*BEAT{j}: *{j}/ END_BEAT*/"),
        ),
    ];
    for (kind, text, wanted) in &rows {
        let alone = [(*kind, *text)];
        assert_eq!(writes(&alone), format!("{wanted}\n"));
        assert_eq!(differs(&alone), [], "{text:?}");
        // The same in a speech, where what follows stays part of the speech.
        let speech = [(Character, "BOB"), (*kind, *text), (Dialogue, "Hi.")];
        let wanted = wanted.replace(&format!("BEAT{j}:"), "BEAT:");
        assert_eq!(writes(&speech), format!("BOB\n{wanted}\nHi.\n"));
        assert_eq!(differs(&speech), [], "{text:?}");
        let between = [
            (Action, "a [[ b /* c"),
            (*kind, *text),
            (Action, "d ]] e */ f"),
        ];
        assert_eq!(differs(&between), [], "{text:?}");
    }
    // A file that has such a mark already comes back as it was, and so does one after an edit elsewhere.
    let file = format!("One.\n\n[[a ]{j}] b]]\n\n/* c *{j}/ d */\n");
    assert_eq!(
        opens(&file)[1..],
        [
            (Note, "a ]] b".to_owned()),
            (CutText, " c */ d ".to_owned())
        ]
    );
    assert_eq!(
        edit(&file, |desk| desk.change_text(0, "Two.")),
        file.replace("One.", "Two.")
    );
    let saved = edit(&file, |desk| desk.change_text(1, "x ]] y"));
    assert_eq!(
        saved,
        file.replace(&format!("a ]{j}] b"), &format!("x ]{j}] y"))
    );
}

#[test]
fn marks_in_two_speeches_do_not_become_a_note_together() {
    let j = '\u{2060}';
    for (open, close, wanted) in [
        ("[[", "]]", format!("[{j}[")),
        ("/*", "*/", format!("/{j}*")),
    ] {
        let (first, last) = (format!("a {open} b"), format!("c {close} d"));
        let script = [
            (Character, "BOB"),
            (Dialogue, first.as_str()),
            (Dialogue, last.as_str()),
        ];
        assert_eq!(writes(&script), format!("BOB\na {wanted} b\nc {close} d\n"));
        // They come back as two, because in one paragraph they would be a note.
        assert_eq!(differs(&script), []);
        let lyrics = [
            (Character, "BOB"),
            (Lyric, first.as_str()),
            (Lyric, last.as_str()),
            (Dialogue, "e"),
        ];
        assert_eq!(differs(&lyrics), []);
        // The same lines in action, from another program.
        let file = format!("So, a {wanted} b\nc {close} d\n");
        assert_eq!(opens(&file).len(), 2);
        assert_eq!(
            edit(&file, |desk| desk.change_text(0, "x")),
            format!("x\n\nc {close} d\n")
        );
        assert_eq!(
            edit(&file, |desk| desk.change_text(1, "x")),
            format!("So, a {wanted} b\n\nx\n")
        );
    }
}

#[test]
fn words_on_a_page_break() {
    assert_eq!(
        writes(&[(Action, "a"), (PageBreak, "INT. X")]),
        "a\n\n===\n\n!INT. X\n"
    );
    assert_eq!(differs(&[(Action, "a"), (PageBreak, "x")]), [(1, Action)]);
}

#[test]
fn a_blank_line_inside_action() {
    assert_eq!(
        writes(&[(Action, "a\n\nb"), (Action, "c")]),
        "a\n\nb\n\nc\n"
    );
    assert_eq!(differs(&[(Action, "a\n\nb"), (Action, "c")]), [(0, Action)]);
    assert_eq!(
        writes(&[(Action, "a\n\n\nINT. X\n")]),
        "!a\n\n\n!INT. X\n!\n"
    );
}

#[test]
fn a_line_break_in_a_kind_that_is_one_line() {
    let script = [
        (SceneHeading, "INT. A\nB"),
        (Character, "BOB\nANN"),
        (Dialogue, "Hi."),
    ];
    assert_eq!(writes(&script), ".INT. A\n\n.B\n\n@BOB\n\n@ANN\nHi.\n");
    assert_eq!(differs(&script), [(0, SceneHeading), (1, Character)]);
    for (kind, wanted) in [
        (Transition, "> a\n\n> b\n"),
        (Section(2), "## a\n\n## b\n"),
        (Synopsis, "= a\n\n= b\n"),
    ] {
        assert_eq!(writes(&[(kind, "a\nb")]), wanted);
        assert_eq!(differs(&[(kind, "a\nb")]), [(0, kind)]);
    }
    // A line break inside a note is part of the note.
    assert_eq!(differs(&[(SceneHeading, "INT. A [[x\ny]] B")]), []);
}

#[test]
fn kinds_that_need_another() {
    assert_eq!(differs(&[(SceneHeading, "(x)")]), [(0, Action)]);
    assert_eq!(writes(&[(SceneHeading, ".x")]), "!.x\n");
    assert_eq!(writes(&[(Transition, "x <")]), "x <\n");
    assert_eq!(differs(&[(Transition, "x <")]), [(0, Action)]);
    assert_eq!(writes(&[(Section(0), "x")]), "# x\n");
    assert_eq!(differs(&[(Section(0), "x")]), [(0, Section(1))]);
    // The comic format is a later step. Its headings are spelled the way they will be.
    let comic = [(ComicPage, "PAGE 4"), (ComicPanel, "PANEL 1")];
    assert_eq!(writes(&comic), ".PAGE 4\n\n.PANEL 1\n");
    assert_eq!(differs(&comic), [(0, SceneHeading), (1, SceneHeading)]);
}

#[test]
fn control_characters_never_make_a_file_that_cannot_be_opened() {
    let file = "A\0\0\0, and enough words around it to pass for text.\n\nMore words.\n\x1a";
    let saved = edit(file, |desk| desk.change_text(1, "x"));
    assert!(saved.starts_with("A\0\0\0,"));
    let saved = edit(
        "A\0\0\0B\n\nEnough words around it to pass for text.\n\x1a",
        |desk| desk.delete(1),
    );
    assert_eq!(saved, "AB\n");
    let saved = edit("Ten letters.\n\x1a", |desk| desk.change_text(0, "x"));
    assert_eq!(saved, "x\n");
    // A blank line stays one when the only character in it is left out.
    let file = "Enough words to pass for text.\n\nOne\r\u{c}\n\nB";
    let saved = edit(file, |desk| desk.delete(0));
    assert_eq!(saved, "One\r\r\n\nB");
}

#[test]
fn a_new_script_and_no_script() {
    assert_eq!(writes(&[(Action, "")]), "");
    assert_eq!(
        writes(&[(SceneHeading, "INT. X"), (Action, "He sits.")]),
        "INT. X\n\nHe sits.\n"
    );
    let everything = "Title: x\n\nOne.\n\nTwo.\n";
    let saved = edit(everything, |desk| {
        desk.delete(1);
        desk.change_text(0, "");
    });
    assert_eq!(saved, "Title: x\n\n\n");
    assert!(read(saved.as_bytes()).unwrap().paras.is_empty());
}
