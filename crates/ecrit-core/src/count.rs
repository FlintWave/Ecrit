// SPDX-License-Identifier: GPL-3.0-or-later
//! How many words there are.

use crate::document::DocumentKind;
use crate::fountain;
use crate::paragraph::ParaKind;
use crate::snapshot::Snapshot;

/// How many words a script has, or a plan document.
///
/// A word is a stretch without blank space that has a letter or a digit in it. Chinese and Japanese have nothing
/// between their words, so each character counts as one there. In a draft only what belongs to the script counts,
/// which leaves out notes, cut text, synopses and sections. In a plan document everything does.
pub fn count_words(script: &Snapshot) -> u64 {
    let is_draft = script.kind() == DocumentKind::Draft;
    let paras = script.paragraphs().iter();
    let paras = paras.filter(|para| !is_draft || is_of_the_script(para.kind));
    let counts = paras.map(|para| {
        if is_draft {
            words_in(&fountain::without_notes(&para.text))
        } else {
            words_in(&para.text)
        }
    });
    counts.sum()
}

fn is_of_the_script(kind: ParaKind) -> bool {
    match kind {
        ParaKind::SceneHeading
        | ParaKind::Action
        | ParaKind::Character
        | ParaKind::Dialogue
        | ParaKind::Parenthetical
        | ParaKind::Transition
        | ParaKind::Lyric
        | ParaKind::Centered
        | ParaKind::ComicPage
        | ParaKind::ComicPanel => true,
        ParaKind::Section(_)
        | ParaKind::Synopsis
        | ParaKind::Note
        | ParaKind::PageBreak
        | ParaKind::CutText => false,
    }
}

fn words_in(text: &str) -> u64 {
    let (mut words, mut is_in_word) = (0, false);
    for letter in text.chars() {
        if letter.is_whitespace() {
            is_in_word = false;
        } else if letter.is_alphanumeric() {
            let is_alone = is_a_word_alone(letter);
            words += u64::from(is_alone || !is_in_word);
            is_in_word = !is_alone;
        }
    }
    words
}

/// Chinese characters, and both kinds of Japanese syllables.
fn is_a_word_alone(letter: char) -> bool {
    matches!(
        letter,
        '\u{3005}'..='\u{3007}'
            | '\u{3040}'..='\u{30ff}'
            | '\u{31f0}'..='\u{31ff}'
            | '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{ff66}'..='\u{ff9f}'
            | '\u{20000}'..='\u{3ffff}'
    )
}
