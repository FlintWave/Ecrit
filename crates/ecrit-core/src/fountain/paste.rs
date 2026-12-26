// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether pasted text has the shape of a script. The whole rule is here.
//!
//! Lists, poems, letters and notes look like Fountain here and there, and reading them as it would
//! change their kinds and take characters for marks. So a shape has to be plain to see, and when in
//! doubt the text goes in as it always did. It has a shape when at least two of its lines have words,
//! and one of these is found in it:
//!
//! - a scene heading that starts with `INT`, `EXT`, `EST` or `I/E` in capitals
//! - a name with a speech. The name is at most 40 letters, two of them capitals or more and none
//!   small, and does not end like a sentence or a label. The speech is not all in capitals.
//! - a transition in capitals that ends in `TO:`, with a word before that
//! - two paragraphs or more that are all plain action, with no character of the text taken for a mark.
//!   This is prose with blank lines in it, and counts only where action would follow anyway, so that
//!   among speeches it stays speech.
//!
//! Text with settings that would be hidden, or that the reader refuses, never has a shape.

use super::look::is_text;
use super::read::{paragraphs_of, read_lines};
use crate::paragraph::{ParaKind, Paragraph};
use crate::text::clean_lines;

/// Longer than any name, and shorter than most headlines.
const LONGEST_NAME: usize = 40;

/// How the headings that count on their own start.
const HEADINGS: [&str; 4] = ["INT", "EXT", "EST", "I/E"];

/// The paragraphs to put in for a text from outside, if it has the shape of a script. `into` is the
/// kind of the first paragraph that the text is put into.
pub(crate) fn as_script(text: &str, into: ParaKind) -> Option<Vec<Paragraph>> {
    let text = clean_lines(text).join("\n");
    let has_words = |line: &&str| !line.trim().is_empty();
    text.split('\n').filter(has_words).nth(1)?;
    let prose_counts = into.next_line() == ParaKind::Action;
    if !may_have_a_sign(&text, prose_counts) {
        return None;
    }
    // Read as a file is, but without keeping how it was spelled, which nothing here needs.
    if !is_text(&text) {
        return None;
    }
    let script = read_lines(&text);
    // The reader keeps the settings of Beat out of sight.
    if text[script.hidden..].contains("BEAT:") {
        return None;
    }
    let mut paras = paragraphs_of(&script.lines).0;
    let title = script.title.lines(&text);
    if !title.is_empty() {
        let title = title.strip_suffix('\n').unwrap_or(title);
        let title = Paragraph {
            text: clean_lines(title).join("\n"),
            ..Paragraph::empty()
        };
        paras.insert(0, title);
    }
    let is_script = paras.iter().any(is_heading_or_transition)
        || paras.windows(2).any(is_name_with_speech)
        || (prose_counts && is_prose(&paras, &text));
    is_script.then_some(paras)
}

/// A quick look for anything that could be a sign, so that a long text without one is not read for
/// nothing. It may say yes too often, and the signs then decide.
fn may_have_a_sign(text: &str, prose_counts: bool) -> bool {
    let (mut words_seen, mut blank_seen, mut name_above) = (false, false, false);
    text.split('\n').any(|line| {
        let line = line.trim();
        let is_parted = prose_counts && words_seen && blank_seen && !line.is_empty();
        let is_sign = is_parted
            || (name_above && !line.is_empty())
            || HEADINGS.iter().any(|start| line.starts_with(start))
            || line.contains("TO:");
        words_seen |= !line.is_empty();
        blank_seen |= line.is_empty();
        name_above = is_name(line);
        is_sign
    })
}

fn is_heading_or_transition(para: &Paragraph) -> bool {
    let text = para.text.as_str();
    match para.kind {
        ParaKind::SceneHeading => HEADINGS.iter().any(|start| {
            text.strip_prefix(start)
                .is_some_and(|rest| rest.starts_with(['.', ' ', '/']))
        }),
        ParaKind::Transition => text.strip_suffix("TO:").is_some_and(|before| {
            before.chars().any(char::is_alphabetic) && !before.chars().any(char::is_lowercase)
        }),
        _ => false,
    }
}

fn is_name_with_speech(pair: &[Paragraph]) -> bool {
    let [name, speech] = pair else {
        return false;
    };
    let is_speech = matches!(
        speech.kind,
        ParaKind::Dialogue | ParaKind::Parenthetical | ParaKind::Lyric
    );
    // Letters of writing without capitals count as small ones here.
    let is_said = |letter: char| letter.is_alphabetic() && !letter.is_uppercase();
    name.kind == ParaKind::Character
        && is_name(&name.text)
        && is_speech
        && speech.text.chars().any(is_said)
}

/// Whether a name looks like one, leaving out what is in brackets behind it.
fn is_name(cue: &str) -> bool {
    let name = cue.split(['(', '^']).next().unwrap_or_default().trim();
    name.chars().count() <= LONGEST_NAME
        && name.chars().filter(|letter| letter.is_uppercase()).count() >= 2
        && !name.chars().any(char::is_lowercase)
        && !name.ends_with([':', '!', '?', ',', ';'])
}

/// Whether these are paragraphs of plain action that hold every character of the text.
fn is_prose(paras: &[Paragraph], text: &str) -> bool {
    let seen = |letter: &char| !letter.is_whitespace();
    let kept = paras.iter().flat_map(|para| para.text.chars());
    paras.iter().all(|para| para.kind == ParaKind::Action)
        && paras.iter().filter(|para| !para.text.is_empty()).count() >= 2
        && kept.filter(seen).eq(text.chars().filter(seen))
}
