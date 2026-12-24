// SPDX-License-Identifier: GPL-3.0-or-later
//! Turns "replace this range with this text" into named commands. Typing, erasing, pasting, dropping
//! and finishing an input method are all this one request.

use std::sync::Arc;

use crate::command::{Command, Refusal};
use crate::document::Document;
use crate::ids::{DraftId, ParaId};
use crate::paragraph::{ParaKind, Paragraph, Place, length};

/// Plans the commands that replace everything between two places with `text`, and gives the place where
/// the new text ends once they are applied. The places may come in either order. Nothing is changed.
///
/// - The first paragraph of the range keeps its ID and kind. New paragraphs take its kind.
/// - Erasing everything in a script of several paragraphs leaves one empty Action.
/// - Text that has nothing usable in it is refused, so that a damaged clipboard cannot erase anything.
pub fn replace_range(
    document: &Document,
    draft: DraftId,
    start: Place,
    end: Place,
    text: &str,
    new_ids: &mut dyn FnMut() -> ParaId,
) -> Result<(Vec<Command>, Place), Refusal> {
    if draft != document.draft() {
        return Err(Refusal::UnknownDraft);
    }
    let (mut first, mut start) = (document.check(start)?, start);
    let (mut last, mut end) = (document.check(end)?, end);
    if (last, end.at) < (first, start.at) {
        (first, start, last, end) = (last, end, first, start);
    }
    let lines = split_lines(text);
    let no_text = lines == [""];
    if no_text && (start == end || !text.is_empty()) {
        return Err(Refusal::Nothing);
    }

    let range = &document.paragraphs()[first..=last];
    let kind = range[0].kind;
    let mut commands = erase(draft, range, start, end);
    if !no_text {
        let cursor = insert(draft, start, kind, lines, new_ids, &mut commands);
        return Ok((commands, cursor));
    }
    let everything = range.len() == document.paragraphs().len()
        && start.at == 0
        && end.at == length(&range[range.len() - 1].text);
    // One command alone is Backspace: in the only paragraph, or between two empty ones.
    if everything && commands.len() > 1 && kind != ParaKind::Action {
        commands.push(Command::ChangeKind {
            draft,
            para: start.para,
            kind: ParaKind::Action,
        });
    }
    Ok((commands, start))
}

/// Takes out everything between two places. `range` holds the paragraphs from the one `start` is in to
/// the one `end` is in.
fn erase(draft: DraftId, range: &[Arc<Paragraph>], start: Place, end: Place) -> Vec<Command> {
    let mut commands = vec![];
    let mut delete_text = |para, start, end| {
        if start < end {
            commands.push(Command::DeleteText {
                draft,
                para,
                start,
                end,
            });
        }
    };
    let [first, between @ .., _] = range else {
        delete_text(start.para, start.at, end.at);
        return commands;
    };
    delete_text(start.para, start.at, length(&first.text));
    delete_text(end.para, 0, end.at);
    if !between.is_empty() {
        commands.push(Command::DeleteParas {
            draft,
            ids: between.iter().map(|para| para.id).collect(),
        });
    }
    commands.push(Command::Join {
        draft,
        first: start.para,
        second: end.para,
    });
    commands
}

/// Puts lines in at a place and gives the place where they end. The first line goes where `at` is and
/// the last in front of the text that followed it. Lines between them become whole paragraphs.
fn insert(
    draft: DraftId,
    at: Place,
    kind: ParaKind,
    mut lines: Vec<String>,
    new_ids: &mut dyn FnMut() -> ParaId,
    commands: &mut Vec<Command>,
) -> Place {
    let insert_text = |commands: &mut Vec<Command>, at: Place, text: String| {
        let end = Place {
            at: at.at + length(&text),
            ..at
        };
        if !text.is_empty() {
            commands.push(Command::InsertText { draft, at, text });
        }
        end
    };
    let last = lines.pop().unwrap_or_default();
    if lines.is_empty() {
        return insert_text(commands, at, last);
    }
    let first = lines.remove(0);
    let below = new_ids();
    commands.push(Command::Split {
        draft,
        at,
        new_id: below,
        new_kind: kind,
    });
    insert_text(commands, at, first);
    if !lines.is_empty() {
        let paras = lines.into_iter().map(|text| Paragraph {
            id: new_ids(),
            kind,
            text,
        });
        commands.push(Command::InsertParas {
            draft,
            after: Some(at.para),
            paras: paras.collect(),
        });
    }
    insert_text(commands, Place { para: below, at: 0 }, last)
}

/// Cuts text from outside into paragraphs. There is always at least one, which may be empty. U+2028 is
/// a line break inside a paragraph. Control characters other than the tab are dropped.
fn split_lines(text: &str) -> Vec<String> {
    let mut lines = vec![];
    let mut line = String::new();
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '\r' | '\n' | '\u{2029}' => {
                if letter == '\r' {
                    letters.next_if_eq(&'\n');
                }
                lines.push(std::mem::take(&mut line));
            }
            '\u{2028}' => line.push('\n'),
            '\t' => line.push('\t'),
            _ if letter.is_control() => {}
            _ => line.push(letter),
        }
    }
    lines.push(line);
    lines
}
