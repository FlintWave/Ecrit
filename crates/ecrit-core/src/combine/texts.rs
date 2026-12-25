// SPDX-License-Identifier: GPL-3.0-or-later
//! Compares and changes the words of single paragraphs.

use std::ops::Range;

use super::likeness::{is_numbered_heading, text_that_counts};
use crate::paragraph::ParaKind;

/// A text without what other programs do to it: curly quotes, dashes, spaces and line breaks.
pub(super) fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut is_apart = false;
    for letter in text.chars() {
        let letter = match letter {
            '’' | '‘' => '\'',
            '“' | '”' => '"',
            '—' | '–' => '-',
            _ => letter,
        };
        if letter.is_whitespace() {
            is_apart = true;
            continue;
        }
        // Two hyphens are a dash, and it does not matter whether there are spaces around one.
        let is_behind_dash = plain.ends_with('-');
        if letter == '-' && is_behind_dash {
            continue;
        }
        if is_apart && letter != '-' && !is_behind_dash && !plain.is_empty() {
            plain.push(' ');
        }
        is_apart = false;
        if letter == '…' {
            plain.push_str("...");
        } else {
            plain.push(letter);
        }
    }
    plain
}

/// The same without any spaces, to compare a paragraph with its pieces.
pub(super) fn squeezed(text: &str) -> String {
    plain(text).replace(' ', "")
}

/// Whether two texts for one paragraph differ at most in their layout, or in the number of a comic page
/// or panel, which says only where it stands.
pub(super) fn say_the_same(kind: ParaKind, one: &str, other: &str) -> bool {
    one == other || {
        let (one, other) = (plain(one), plain(other));
        one == other || without_page_number(kind, &one) == without_page_number(kind, &other)
    }
}

fn without_page_number(kind: ParaKind, text: &str) -> String {
    if !is_numbered_heading(kind, text) {
        return text.to_owned();
    }
    let number = text.find(char::is_numeric).unwrap_or(text.len());
    // Only "PAGES" has two numbers.
    let has_two = text[..number].trim_end().to_lowercase().ends_with('s');
    let is_number = |letter: char| letter.is_numeric() || has_two && letter == '-';
    text[..number].to_owned() + "#" + text[number..].trim_start_matches(is_number)
}

/// Whether two texts are the same to somebody who only lays out a whole file: capitals in headings and
/// the "(CONT'D)" of names count as layout, too.
pub(super) fn differ_in_layout(kind: ParaKind, one: &str, other: &str) -> bool {
    let shown = |text: &str| match kind {
        ParaKind::SceneHeading => plain(text).to_uppercase(),
        ParaKind::Character => plain(super::likeness::without_continued(text)),
        _ => plain(text),
    };
    one == other || shown(one) == shown(other)
}

/// Where a text was changed, in bytes of the old one, and what stands there now.
pub(super) fn change<'a>(old: &str, new: &'a str) -> (Range<usize>, &'a str) {
    let same = |pair: &(char, char)| pair.0 == pair.1;
    let start = old.chars().zip(new.chars()).take_while(same);
    let start: usize = start.map(|(letter, _)| letter.len_utf8()).sum();
    let ends = old[start..].chars().rev().zip(new[start..].chars().rev());
    let end: usize = ends
        .take_while(same)
        .map(|(letter, _)| letter.len_utf8())
        .sum();
    (start..old.len() - end, &new[start..new.len() - end])
}

/// Whether a text is another one with nothing but a number, a color or a note put into it.
pub(super) fn has_only_more_marks(kind: ParaKind, text: &str, other: &str) -> bool {
    let counts = |text| plain(&text_that_counts(kind, text));
    let (now, was) = (squeezed(text), squeezed(other));
    change(&was, &now).0.is_empty() && counts(text) == counts(other)
}

/// Both changes of a paragraph in one text, if one of them only numbered or colored it or put a note into
/// it, and they are at different places. Words that both sides changed are never mixed.
pub(super) fn with_both_changes(
    kind: ParaKind,
    old: &str,
    first: &str,
    second: &str,
) -> Option<String> {
    let counts = |text| plain(&text_that_counts(kind, text));
    let words = counts(old);
    let have_words = [first, second].map(|text| counts(text) != words);
    if have_words == [true, true] {
        return None;
    }
    let (marked, worded) = if have_words[1] {
        (first, second)
    } else {
        (second, first)
    };
    let (_, mark) = change(old, marked);
    if !mark.trim().is_empty() && squeezed(worded).contains(&squeezed(mark)) {
        // It is there already.
        return Some(worded.to_owned());
    }
    let (one, other) = (change(old, first), change(old, second));
    let (above, below) = if one.0.end <= other.0.start {
        (one, other)
    } else if other.0.end <= one.0.start {
        (other, one)
    } else {
        return None;
    };
    let between = &old[above.0.end..below.0.start];
    let text = [&old[..above.0.start], above.1, between, below.1];
    let text = text.concat() + &old[below.0.end..];
    // Where the two meet, words may have grown together. Apart from the mark it has to say what the side
    // with the other words says.
    (counts(&text) == counts(worded)).then_some(text)
}

/// Cuts a changed text at the places where `pieces` cut the old one. `None` if the change goes across
/// such a place, or if a piece would have other words than it had, or none.
pub(super) fn cut_alike(old: &str, new: &str, pieces: &[&str]) -> Option<Vec<String>> {
    let (changed, now) = change(old, new);
    let mut cut = vec![];
    let (mut at, mut start) = (0, 0);
    let (_, first) = pieces.split_last()?;
    for piece in first {
        let is_letter = |letter: &char| !letter.is_whitespace();
        let count = piece.chars().filter(is_letter).count();
        let letters = old[at..].char_indices();
        let mut letters = letters.filter(|(_, letter)| is_letter(letter));
        let (last, letter) = letters.nth(count.checked_sub(1)?)?;
        let end = at + last + letter.len_utf8();
        if squeezed(&old[at..end]) != squeezed(piece) {
            return None;
        }
        at = end;
        let place = if at <= changed.start {
            at
        } else if at >= changed.end {
            at - changed.len() + now.len()
        } else {
            return None;
        };
        let goes_on = |text: &str| text.starts_with(|letter: char| !letter.is_whitespace());
        if goes_on(new.get(place..)?) && !goes_on(&old[at..]) {
            return None;
        }
        cut.push(new.get(start..place)?);
        start = place;
    }
    cut.push(&new[start..]);
    // Only the spaces where it was cut are gone. The indent of the first piece is the writer's.
    let last = cut.len() - 1;
    let cut = cut.into_iter().enumerate().map(|(n, piece)| {
        let piece = if n > 0 { piece.trim_start() } else { piece };
        let piece = if n < last { piece.trim_end() } else { piece };
        piece.to_owned()
    });
    let cut: Vec<String> = cut.collect();
    let has_words = |piece: &String| !piece.trim().is_empty();
    cut.iter().all(has_words).then_some(cut)
}

/// Cuts a text into words and what stands between them, letter for letter.
pub(super) fn tokens(text: &str) -> Vec<&str> {
    let mut tokens = vec![];
    let mut start = 0;
    let mut was_word = None;
    for (at, letter) in text.char_indices() {
        let is_word = letter.is_alphanumeric();
        if was_word.is_some_and(|was| was != is_word) {
            tokens.push(&text[start..at]);
            start = at;
        }
        was_word = Some(is_word);
    }
    if start < text.len() {
        tokens.push(&text[start..]);
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_is_not_words() {
        let same = |one, other| say_the_same(ParaKind::Action, one, other);
        assert!(same(
            "He’s “here” — now…  or\nnever ",
            " He's \"here\"--now... or never"
        ));
        assert!(same("a - b", "a–b"));
        for other in ["He is here!", "He is Here.", "He is there.", "He is here"] {
            assert!(!same("He is here.", other), "{other}");
        }
        assert!(!same("well-known", "well known"));
        assert_eq!(squeezed("a b\nc — d"), "abc-d");
    }

    #[test]
    fn the_number_of_a_page_says_only_where_it_stands() {
        let same = |one, other| say_the_same(ParaKind::SceneHeading, one, other);
        assert!(same("PAGE 4", "PAGE 5"));
        assert!(same("PAGES 2-3 - splash", "PAGES 4-5 - splash"));
        assert!(!same("PAGE 4 - splash", "PAGE 5 - inset"));
        assert!(!same("PAGE 4 - 20 years on", "PAGE 4 - 30 years on"));
        assert!(!same("INT. ROOM 4", "INT. ROOM 5"));
        assert!(!say_the_same(ParaKind::Action, "PAGE 4", "PAGE 5"));
    }

    #[test]
    fn a_whole_file_may_be_laid_out_with_other_capitals_and_names() {
        assert!(differ_in_layout(
            ParaKind::SceneHeading,
            "Int. Hall",
            "INT. HALL"
        ));
        assert!(differ_in_layout(
            ParaKind::Character,
            "ANNA",
            "ANNA (CONT’D)"
        ));
        assert!(!differ_in_layout(
            ParaKind::Character,
            "ANNA",
            "ANNA (V.O.)"
        ));
        assert!(!differ_in_layout(ParaKind::Action, "no", "NO"));
    }

    #[test]
    fn a_mark_and_a_changed_word_go_together() {
        let both = |old, one, other| with_both_changes(ParaKind::SceneHeading, old, one, other);
        let old = "INT. HALL - DAY";
        let (numbered, night) = ("INT. HALL - DAY #12A#", "INT. HALL - NIGHT");
        let wanted = Some("INT. HALL - NIGHT #12A#".to_owned());
        assert_eq!(both(old, numbered, night), wanted);
        assert_eq!(both(old, night, numbered), wanted);
        let red = "INT. HALL - DAY [[COLOR RED]]";
        let wanted = Some("INT. HALL - DAY [[COLOR RED]] #12A#".to_owned());
        assert_eq!(both(old, red, numbered), wanted);
        let kind = ParaKind::SceneHeading;
        assert!(has_only_more_marks(kind, numbered, old));
        assert!(!has_only_more_marks(kind, old, numbered));
        assert!(!has_only_more_marks(kind, "INT. HALL - DAY - LATER", old));
        // One that is there already is not put in again.
        let done = "INT. HALL - NIGHT #12A#";
        assert_eq!(both(old, done, numbered).unwrap(), done);
        // Where two changes meet, no two words may grow together.
        let old_line = "Through the lobby to the desk.  The woman smiles.";
        let nilsen = "Through the to the desk.  Nilsen The woman smiles.";
        let marked = "Through the lobby to the desk. The woman smiles. [[who?]]";
        let action = |one, other| with_both_changes(ParaKind::Action, old_line, one, other);
        for text in [action(nilsen, marked), action(marked, nilsen)] {
            assert!(text.is_none_or(|text| text.contains("Nilsen The")));
        }
        // Words on both sides are not for us to mix.
        assert_eq!(both(old, "EXT. HALL - DAY", night), None);
        // The note goes around the word that the other side changed.
        assert_eq!(
            both(old, "INT. [[a]] HALL [[b]] - DAY", "INT. BAR - DAY"),
            None
        );
    }

    #[test]
    fn changed_words_are_cut_at_the_same_place() {
        let old = "The lights go out. Somewhere below, a door slams.";
        let new = "The lights go out. Somewhere above, a door slams.";
        let pieces = ["The lights go out.", "Somewhere below, a door slams."];
        let wanted = ["The lights go out.", "Somewhere above, a door slams."];
        assert_eq!(cut_alike(old, new, &pieces).unwrap(), wanted);
        let across = "The lights go on somewhere below, a door slams.";
        assert_eq!(cut_alike(old, across, &pieces), None);
        let run_on = "The lights go out.side. Somewhere below, a door slams.";
        assert_eq!(cut_alike(old, run_on, &pieces), None);
        let with_dash = ["one—two", "three"];
        assert_eq!(
            cut_alike("one--two three", "one--two four", &with_dash),
            None
        );
        assert_eq!(cut_alike(old, new, &[old]).unwrap(), [new]);
        assert_eq!(
            cut_alike("  a b", "  a c", &["  a", "b"]).unwrap(),
            ["  a", "c"]
        );
        assert_eq!(cut_alike("  a", "  a b ", &["  a"]).unwrap(), ["  a b "]);
        assert_eq!(cut_alike("é ü", "é", &["é", "ü"]), None);
        assert_eq!(cut_alike("a", "b", &["", "a"]), None);
    }

    #[test]
    fn tokens_make_up_the_text() {
        assert_eq!(
            tokens("O'Neil, 2 é."),
            ["O", "'", "Neil", ", ", "2", " ", "é", "."]
        );
        assert!(tokens("").is_empty());
    }
}
