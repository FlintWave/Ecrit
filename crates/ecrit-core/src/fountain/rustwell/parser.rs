// SPDX-License-Identifier: MIT
pub mod scanner;

use std::borrow::Cow;
use std::iter::Peekable;

use super::rich_string::RichString;
use super::screenplay::Character;
use super::screenplay::Dialogue;
use super::screenplay::DialogueElement;
use super::screenplay::Element;
use super::screenplay::Lines;
use super::screenplay::Screenplay;
use super::screenplay::SourceRange;
use super::screenplay::Span;
use super::screenplay::{TitleEntry, TitlePage};
use crate::fountain::spell::JOINER;
use crate::text::{is_foreign, without_foreign};
use scanner::LogicalLine;
use scanner::Scan;
use scanner::{holds_blank_line, is_blank};

/// Parses a Fountain source string into a [`Screenplay`] structure.
///
/// Preprocesses the source text by removing
/// boneyards, notes and normalizing tabs to spaces.
#[must_use]
pub fn parse(src: &str) -> Screenplay {
    let (titlepage, start) = parse_title(src);
    let Scan {
        lines,
        notes,
        boneyards,
    } = scanner::scan_from(src, start);
    let elements = parse_lines(src, &lines);
    Screenplay {
        titlepage,
        elements,
        notes,
        boneyards,
    }
}

/// Parses the lines of a script, which come after any title page.
pub fn parse_lines(src: &str, lines: &[LogicalLine]) -> Vec<Span<Element>> {
    Parser::new(src, lines).parse()
}

/// The keys that a title page can start with.
const TITLE_KEYS: [&str; 15] = [
    "Title",
    "Credit",
    "Author",
    "Authors",
    "Source",
    "Draft",
    "Draft date",
    "Date",
    "Contact",
    "Copyright",
    "Notes",
    "Revision",
    "Format",
    "Fmt",
    "Issue",
];

/// Splits a line of a title page behind its key, if it has one. A key starts in the first column.
fn title_key(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_start_matches(is_foreign);
    let (key, value) = line.split_once(':')?;
    let starts_line = !key.starts_with(is_blank) && !key.is_empty();
    starts_line.then_some((key, value))
}

/// The name of a key as it is shown: one line, without blank space at its ends and without what nobody
/// can see.
pub fn key_name(key: &str) -> String {
    let key = key.trim_matches(|letter| is_blank(letter) || is_foreign(letter));
    without_foreign(key).replace('\n', " ")
}

/// Whether a title page can start with this line. Its key is a known one, or a word joiner before it says
/// that it is one.
pub fn starts_title_page(line: &str) -> bool {
    let is_known = |key: &str| {
        let key = key_name(key);
        TITLE_KEYS
            .iter()
            .any(|known| known.eq_ignore_ascii_case(&key))
    };
    let mut before = line.chars().take_while(|letter| is_foreign(*letter));
    title_key(line).is_some_and(|(key, _)| before.any(|letter| letter == JOINER) || is_known(key))
}

/// The value in a line of a title page, or in what stands behind the key. Blank space around it means
/// nothing, unless it stands inside of a word joiner.
fn title_value(text: &str) -> Option<&str> {
    let means_nothing = |letter: char| is_blank(letter) || is_foreign(letter) && letter != JOINER;
    let text = text.trim_matches(means_nothing);
    let inside = text.strip_prefix(JOINER).unwrap_or(text);
    let inside = inside.strip_suffix(JOINER).unwrap_or(inside);
    (!text.is_empty()).then_some(inside)
}

/// Parses the title page, if `src` starts with one, and gives the offset where the line after it
/// starts.
///
/// Only blank lines may stand before it, its first line has a known key, and it ends at the first
/// blank line. A line without a key continues the value above. A word joiner alone in a line holds it,
/// so that a value can have an empty line. Notes and boneyards mean nothing here, so that one opened on
/// the title page cannot reach into the script.
pub fn parse_title(src: &str) -> (Option<TitlePage>, usize) {
    let mut entries: Vec<TitleEntry> = Vec::new();
    let mut end = 0;
    let mut start = 0;
    // The range of a piece of `src`.
    let range_of = |piece: &str| {
        let start = piece.as_ptr() as usize - src.as_ptr() as usize;
        SourceRange::from(start..start + piece.len())
    };
    let skip = |letter: char| is_blank(letter) || is_foreign(letter);

    for line in src.split('\n') {
        let next = start + line.len() + 1;
        start = next;
        if entries.is_empty() {
            if line.trim_matches(skip).is_empty() {
                continue;
            }
            if !starts_title_page(line) {
                return (None, 0);
            }
        }
        let Some(whole) = title_value(line) else {
            break;
        };
        let value = match title_key(line) {
            Some((key, value)) => {
                let key = key.trim_matches(skip);
                entries.push(TitleEntry {
                    key: Span::new(key.to_string(), range_of(key)),
                    values: Vec::new(),
                });
                title_value(value)
            }
            None => Some(whole),
        };
        let Some(entry) = entries.last_mut() else {
            return (None, 0);
        };
        if let Some(value) = value {
            let value = Span::new(RichString::from(value), range_of(value));
            entry.values.push(value);
        }
        end = next.min(src.len());
    }
    if entries.is_empty() {
        return (None, 0);
    }
    (Some(TitlePage { entries }), end)
}

/// The text of a forced heading (`.HEADING`), if `trimmed` is one.
///
/// A lone `.` followed by something non-alphanumeric (like `...`) is not forced.
fn forced_heading_text(trimmed: &str) -> Option<&str> {
    let rest = trimmed.strip_prefix('.')?;
    rest.chars().next()?.is_alphanumeric().then_some(rest)
}

/// If `raw` begins with a scene heading prefix (`INT.`, `EXT `, `I/E.` and so on), spaces and tabs in
/// front aside. Nothing has to follow the space.
fn starts_like_heading(raw: &str) -> bool {
    const PREFIXES: [&str; 7] = ["INT", "EXT", "EST", "I/E", "INT./EXT", "INT/EXT", "EXT/INT"];
    let bytes = raw.trim_start_matches(is_blank).as_bytes();

    PREFIXES.iter().any(|prefix| {
        let n = prefix.len();
        bytes
            .get(..n)
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
            && bytes.get(n).is_some_and(|&end| end == b' ' || end == b'.')
    })
}

/// Splits a trailing scene number (`#S.1#`) off the heading text.
fn split_heading_number(text: &str) -> (&str, Option<&str>) {
    if let Some(start) = text.trim_end().strip_suffix('#')
        && let Some((text, number)) = start.rsplit_once('#')
        && number
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '.')
    {
        return (text.trim_end(), Some(number));
    }

    (text, None)
}

/// If `trimmed` looks like a character cue: all caps outside of any extension,
/// with at least one capital letter. In writing without capitals nothing looks like a cue.
/// Behind an extension only more of them and a caret may follow, so `JOHN (30s) walks in.` is none.
/// A `(` that is never closed is part of the name, so all behind it has to be caps, too.
fn looks_like_character(trimmed: &str) -> bool {
    let is_caps = |text: &str| !text.chars().any(char::is_lowercase);
    let (head, extensions) = trimmed.split_at(trimmed.find('(').unwrap_or(trimmed.len()));
    if !head.chars().any(char::is_uppercase) || !is_caps(head) {
        return false;
    }
    let (mut depth, mut opened) = (0, 0);
    for (at, letter) in extensions.char_indices() {
        match letter {
            '(' => {
                if depth == 0 {
                    opened = at;
                }
                depth += 1;
            }
            ')' if depth > 0 => depth -= 1,
            '^' => {}
            _ if depth == 0 && !is_blank(letter) => return false,
            _ => {}
        }
    }
    depth == 0 || is_caps(&extensions[opened..])
}

/// Parses the character cue `cue`, the text of the cue line without a leading `@` when `forced`.
///
/// A trailing `^` is the caret. The name is what comes before the first `(`, followed by every
/// parenthesized extension. A `(` that is never closed is part of the name.
fn parse_character(line: &LineView, forced: bool, cue: &str) -> Character {
    let (cue, caret) = match cue.trim_end().strip_suffix('^') {
        Some(rest) => (rest.trim_end(), true),
        None => (cue, false),
    };

    let mut extensions = Vec::new();
    let name = match cue.split_once('(') {
        Some((name, mut rest)) if rest.contains(')') => {
            while let Some((extension, after)) = rest.split_once(')') {
                extensions.push(Span::new(
                    RichString::from(extension),
                    line.source_range(extension),
                ));
                match after.split_once('(') {
                    Some((_, next)) => rest = next,
                    None => break,
                }
            }
            name.trim_end()
        }
        _ => cue,
    };

    Character {
        forced,
        name: Span::new(RichString::from(name), line.source_range(name)),
        extensions,
        caret,
    }
}

/// A line of the source as the parser rules see it.
struct LineView<'t> {
    /// The text of the line, with boneyards and notes removed.
    raw: &'t str,
    /// `raw` with surrounding spaces and tabs removed.
    trimmed: &'t str,
    /// The byte range of the line in the source.
    range: SourceRange,
    /// The line as the scanner split it, which `raw` was made from.
    logical: &'t LogicalLine,
}

impl LineView<'_> {
    /// Whether the line is `===` or longer. A page break holds no words, not even hidden ones.
    fn is_page_break(&self) -> bool {
        self.trimmed.len() >= 3
            && self.trimmed.bytes().all(|byte| byte == b'=')
            && self.logical.fragments().next().is_none()
    }

    /// The range in the source of `piece`, which must be a substring of `raw`.
    ///
    /// `raw` has its notes and boneyards removed, so the position of `piece` in it is not an
    /// offset in the source. This maps it back.
    fn source_range(&self, piece: &str) -> SourceRange {
        let start = piece.as_ptr() as usize - self.raw.as_ptr() as usize;
        debug_assert!(
            start + piece.len() <= self.raw.len(),
            "`piece` is not in `raw`"
        );
        self.logical
            .source_range(SourceRange::from(start..start + piece.len()))
    }
}

/// The kinds of element made of consecutive lines.
#[derive(Debug, Clone, Copy)]
enum Block {
    Action,
    Lyrics,
    Centered,
}

impl Block {
    /// The lines of `element` if it is a block of this kind.
    fn lines_mut(self, element: &mut Element) -> Option<&mut Lines> {
        match (self, element) {
            (Block::Action, Element::Action { lines, .. })
            | (Block::Lyrics, Element::Lyrics(lines))
            | (Block::Centered, Element::CenteredText(lines)) => Some(lines),
            _ => None,
        }
    }

    /// A new element of this kind holding `lines`.
    fn element(self, lines: Lines) -> Element {
        match self {
            Block::Action => Element::Action {
                forced: false,
                lines,
            },
            Block::Lyrics => Element::Lyrics(lines),
            Block::Centered => Element::CenteredText(lines),
        }
    }
}

/// A parser rule. Returns `true` if it claimed the line, having added it to
/// the screenplay, and `false` to leave the line to the next rule.
type Rule = for<'a, 'v> fn(&mut Parser<'a>, &LineView<'v>) -> bool;

/// Builds a `&[Rule]` from the names of [`Parser`] methods.
macro_rules! rules {
    ($($rule:ident),+ $(,)?) => {
        &[$(|parser, line| parser.$rule(line)),+]
    };
}

/// The defaults rules for a line in priority order: the first rule to claim
/// a line wins.
const DEFAULT_RULES: &[Rule] = rules![
    section,
    // `===` is a page break and `=` a synopsis, so page breaks go first.
    page_break,
    synopsis,
    // `!` forces action, so it must beat everything that would otherwise match.
    forced_action,
    centered,
    lyrics,
    // A forced heading (`.`) or an INT/EXT prefix.
    heading,
    // `@` forces a character cue, also one that ends like a transition.
    forced_dialogue_start,
    // `>` forces a transition, but `> text <` is centered, which comes first.
    transition,
    // All caps with something following, so after the more specific rules.
    dialogue_start,
    // Anything not claimed above, so this must stay last.
    action,
];

/// The rules for a line inside a dialogue, after its character cue.
const IN_DIALOGUE_RULES: &[Rule] = rules![parenthetical, dialogue_lyric, dialogue_line,];

/// The rules for a line directly after centered text, lyrics, a heading, a transition or action.
/// Without a blank line before it, a line is only what its mark says, and headings and page breaks
/// need the blank line even so.
const IN_BLOCK_RULES: &[Rule] = rules![
    section,
    synopsis,
    forced_action,
    centered,
    lyrics,
    forced_transition,
    forced_dialogue_start,
    action,
];

/// Internal parser state machine for Fountain.
///
/// Keeps an iterator of the source, a accumulative list of [`Element`]s, and
/// a state.
struct Parser<'a> {
    src: &'a str,
    lines: Peekable<std::slice::Iter<'a, LogicalLine>>,
    state: State,
    elements: Vec<Span<Element>>,
}

impl<'a> Parser<'a> {
    /// Create new parser
    fn new(src: &'a str, lines: &'a [LogicalLine]) -> Self {
        Self {
            src,
            lines: lines.iter().peekable(),
            state: State::Default,
            elements: Vec::new(),
        }
    }

    /// Main entry point for parser
    ///
    /// In a dialogue, a line with two or more spaces is an intentional empty line.
    ///
    /// Each line is trimmed once, into a [`LineView`] that the rules read.
    fn parse(mut self) -> Vec<Span<Element>> {
        while let Some(logical) = self.lines.next() {
            let range = logical.range;
            let line = self.text(logical);
            let view = LineView {
                raw: &line,
                trimmed: line.trim_matches(is_blank),
                range,
                logical,
            };

            if logical.is_one_fragment(self.src) {
                // A note or boneyard on lines of its own is no element. It counts as a blank line,
                // but it does not end a dialogue.
                if self.state != State::InDialogue {
                    self.state = State::Default;
                }
                continue;
            }
            if self.is_empty(logical)
                && (self.state != State::InDialogue || !holds_blank_line(view.raw))
            {
                self.state = State::Default;
                continue;
            }

            match self.state {
                State::Default => self.apply_rules(DEFAULT_RULES, &view),
                State::InDialogue => self.apply_rules(IN_DIALOGUE_RULES, &view),
                State::InBlock => self.apply_rules(IN_BLOCK_RULES, &view),
            }
        }

        self.elements
    }

    /// The text of `line` as the parser sees it, boneyards and notes removed.
    fn text(&self, line: &'a LogicalLine) -> Cow<'a, str> {
        line.text(self.src)
    }

    /// Runs `rules` in order on `line`, stopping at the first that claims it.
    fn apply_rules(&mut self, rules: &[Rule], line: &LineView) {
        for rule in rules {
            if rule(self, line) {
                return;
            }
        }
    }

    /// Recognizes a section (`#`, `##`, ...).
    fn section(&mut self, line: &LineView) -> bool {
        let rest = line.trimmed.trim_start_matches('#');
        let hashes = line.trimmed.len() - rest.len();
        if hashes == 0 {
            return false;
        }

        self.elements.push(Span::new(
            Element::Section {
                depth: u8::try_from(hashes).unwrap_or(u8::MAX),
                heading: Span::new(
                    RichString::from(rest.trim()),
                    line.source_range(rest.trim()),
                ),
            },
            line.range,
        ));
        self.state = State::Default;
        true
    }

    fn synopsis(&mut self, line: &LineView) -> bool {
        // `===` is a page break, or action if there is no blank line before it.
        if line.is_page_break() {
            return false;
        }
        let Some(inner) = line.trimmed.strip_prefix('=') else {
            return false;
        };

        let lines = vec![Span::new(RichString::from(inner), line.range)].into();
        self.elements
            .push(Span::new(Element::Synopsis(lines), line.range));
        self.state = State::Default;
        true
    }

    fn page_break(&mut self, line: &LineView) -> bool {
        if !line.is_page_break() {
            return false;
        }

        self.elements
            .push(Span::new(Element::PageBreak, line.range));
        self.state = State::Default;
        true
    }

    fn forced_action(&mut self, line: &LineView) -> bool {
        let Some(inner) = line.trimmed.strip_prefix('!') else {
            return false;
        };

        // Directly under action, the line belongs to it like any other.
        self.push_block_line(Block::Action, inner, line.range);
        if let Some(Span {
            inner: Element::Action { forced, lines },
            ..
        }) = self.elements.last_mut()
            && lines.len() == 1
        {
            *forced = true;
        }
        true
    }

    fn centered(&mut self, line: &LineView) -> bool {
        let Some(inner) = line
            .trimmed
            .strip_prefix('>')
            .and_then(|u| u.strip_suffix('<'))
        else {
            return false;
        };

        self.push_block_line(Block::Centered, inner.trim_matches(is_blank), line.range);
        true
    }

    fn lyrics(&mut self, line: &LineView) -> bool {
        let Some(inner) = line.trimmed.strip_prefix('~') else {
            return false;
        };

        self.push_block_line(Block::Lyrics, inner, line.range);
        true
    }

    fn action(&mut self, line: &LineView) -> bool {
        self.push_block_line(Block::Action, line.raw, line.range);
        true
    }

    /// Adds a line to the block element being built, or starts a new one.
    ///
    /// The line continues the last element if that is a block of the same kind and the parser
    /// is in a block, otherwise it begins a new element.
    fn push_block_line(&mut self, block: Block, text: &str, range: SourceRange) {
        let line = Span::new(RichString::from(text), range);

        if self.state == State::InBlock
            && let Some(last) = self.elements.last_mut()
            && let Some(lines) = block.lines_mut(&mut last.inner)
        {
            lines.push(line);
            last.span.end = range.end;
            return;
        }

        self.elements
            .push(Span::new(block.element(vec![line].into()), range));
        self.state = State::InBlock;
    }

    fn heading(&mut self, line: &LineView) -> bool {
        let (forced, text) = if let Some(text) = forced_heading_text(line.trimmed) {
            (true, text)
        } else if starts_like_heading(line.raw) {
            (false, line.trimmed)
        } else {
            return false;
        };

        let (text, number) = split_heading_number(text);
        self.elements.push(Span::new(
            Element::Heading {
                forced,
                text: Span::new(RichString::from(text), line.source_range(text)),
                number: number
                    .map(|number| Span::new(number.to_string(), line.source_range(number))),
            },
            line.range,
        ));

        self.state = State::InBlock;
        true
    }

    /// Extends the last dialogue, the second half if it is a dual dialogue, and the element
    /// holding it to end at `end`. Returns the dialogue.
    ///
    /// # Panics
    /// If the last element is not a dialogue, which the parser state rules out.
    fn extend_last_dialogue(&mut self, end: usize) -> &mut Dialogue {
        match self.elements.last_mut() {
            Some(Span {
                span,
                inner: Element::Dialogue(dialogue),
            }) => {
                span.end = end;
                dialogue
            }
            Some(Span {
                span,
                inner: Element::DualDialogue { dual, .. },
            }) => {
                span.end = end;
                dual.span.end = end;
                &mut dual.inner
            }
            _ => unreachable!("Must exist since we are in dialogue block"),
        }
    }

    /// Starts a dialogue with `character`.
    ///
    /// If the character has a caret and the previous element is a dialogue a
    /// `DualDialogue` is created.
    fn push_dialogue(&mut self, character: Span<Character>, range: SourceRange) {
        let dialogue = Dialogue {
            character,
            elements: Vec::new(),
        };

        if dialogue.character.inner.caret
            && let Some(Span {
                span,
                inner: Element::Dialogue(primary),
            }) = self
                .elements
                .pop_if(|e| matches!(e.inner, Element::Dialogue(_)))
        {
            self.elements.push(Span::new(
                Element::DualDialogue {
                    primary: Span::new(primary, span),
                    dual: Span::new(dialogue, range),
                },
                SourceRange::from(span.start..range.end),
            ));
            return;
        }

        self.elements
            .push(Span::new(Element::Dialogue(dialogue), range));
    }

    fn dialogue_start(&mut self, line: &LineView) -> bool {
        if !looks_like_character(line.trimmed) || !self.has_words_below() {
            return false;
        }
        self.start_dialogue(line, false, line.trimmed)
    }

    fn forced_dialogue_start(&mut self, line: &LineView) -> bool {
        let Some(cue) = line.trimmed.strip_prefix('@') else {
            return false;
        };
        self.start_dialogue(line, true, cue)
    }

    fn start_dialogue(&mut self, line: &LineView, forced: bool, cue: &str) -> bool {
        let character = Span::new(parse_character(line, forced, cue), line.range);
        self.push_dialogue(character, line.range);

        self.state = State::InDialogue;
        true
    }

    /// Recognizes a line wrapped in parentheses.
    fn parenthetical(&mut self, line: &LineView) -> bool {
        if !(line.trimmed.starts_with('(') && line.trimmed.ends_with(')')) {
            return false;
        }

        self.extend_last_dialogue(line.range.end)
            .elements
            .push(Span::new(
                DialogueElement::Parenthetical(RichString::from(line.trimmed)),
                line.range,
            ));
        true
    }

    /// Recognizes a sung line (`~`) in a dialogue.
    fn dialogue_lyric(&mut self, line: &LineView) -> bool {
        let Some(inner) = line.trimmed.strip_prefix('~') else {
            return false;
        };

        self.extend_last_dialogue(line.range.end)
            .elements
            .push(Span::new(
                DialogueElement::Lyric(RichString::from(inner)),
                line.range,
            ));
        true
    }

    fn dialogue_line(&mut self, line: &LineView) -> bool {
        self.extend_last_dialogue(line.range.end)
            .elements
            .push(Span::new(
                DialogueElement::Line(RichString::from(line.trimmed)),
                line.range,
            ));
        true
    }

    fn transition(&mut self, line: &LineView) -> bool {
        if self.forced_transition(line) {
            return true;
        }
        // A space behind the colon makes it action.
        if !line.raw.ends_with("TO:")
            || line.trimmed.chars().any(char::is_lowercase)
            || !self.next_line_is_empty()
        {
            return false;
        }
        self.push_transition(line, false, line.trimmed)
    }

    fn forced_transition(&mut self, line: &LineView) -> bool {
        match line.trimmed.strip_prefix('>') {
            Some(text) if !text.ends_with('<') => self.push_transition(line, true, text),
            _ => false,
        }
    }

    fn push_transition(&mut self, line: &LineView, forced: bool, text: &str) -> bool {
        self.elements.push(Span::new(
            Element::Transition {
                forced,
                text: Span::new(RichString::from(text), line.source_range(text)),
            },
            line.range,
        ));
        self.state = State::InBlock;
        true
    }

    /// Whether nothing is in a line. Two notes on one line are something: together they are text.
    fn is_empty(&self, line: &LogicalLine) -> bool {
        line.fragments().next().is_none() && line.text(self.src).trim_matches(is_blank).is_empty()
    }

    fn next_line_is_empty(&mut self) -> bool {
        let next = self.lines.peek().copied();
        next.is_none_or(|line| self.is_empty(line) || line.is_one_fragment(self.src))
    }

    /// Whether the next line has text, apart from notes and boneyards on lines of their own.
    fn has_words_below(&self) -> bool {
        let mut below = self.lines.clone();
        let next = below.find(|line| !line.is_one_fragment(self.src));
        next.is_some_and(|line| !self.is_empty(line))
    }
}

#[derive(Debug, PartialEq, Eq)]
/// The different states the state machine can be in.
enum State {
    Default,
    InDialogue,
    InBlock,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_in_the_text_stays_a_tab() {
        let screenplay = parse("a\tb");
        let Element::Action { lines, .. } = &screenplay.elements[0].inner else {
            panic!("expected action");
        };
        assert_eq!(lines.join().to_plain_string(), "a\tb");
    }

    #[test]
    fn a_line_with_only_a_tab_ends_a_dialogue() {
        let screenplay = parse("CHAR\nOne.\n\t\nTwo.");
        let Element::Dialogue(dialogue) = &screenplay.elements[0].inner else {
            panic!("expected dialogue");
        };
        let lines: Vec<String> = dialogue
            .elements
            .iter()
            .map(|e| match &e.inner {
                DialogueElement::Line(s)
                | DialogueElement::Lyric(s)
                | DialogueElement::Parenthetical(s) => s.to_plain_string(),
            })
            .collect();
        assert_eq!(lines, ["One."]);
    }

    #[test]
    fn a_tab_indents_a_title_page_value() {
        let screenplay = parse("Title:\n\tMy Movie\n\tThe Sequel\n\nAction.");
        let title_page = screenplay.titlepage.expect("expected a title page");
        let title: Vec<String> = title_page
            .title()
            .map(|t| t.inner.to_plain_string())
            .collect();
        assert_eq!(title, ["My Movie", "The Sequel"]);
    }

    mod end_to_end_parse {
        use super::*;

        macro_rules! test_screenplay {
            ($name:ident, $input:expr, [$($elem:expr),*]) => {
                #[test]
                fn $name() {
                test_parse($input, [$($elem),*]);
                }
            };
        }

        fn zero_span() -> SourceRange {
            SourceRange::from(0..0)
        }

        fn span<T>(inner: T) -> Span<T> {
            Span::new(inner, zero_span())
        }

        /// An unforced heading with zeroed ranges.
        fn heading(text: &str, number: Option<&str>) -> Element {
            Element::Heading {
                forced: false,
                text: span(text.into()),
                number: number.map(|number| span(number.to_string())),
            }
        }

        /// An unforced action with the given lines and zeroed ranges.
        fn action(texts: &[&str]) -> Element {
            Element::Action {
                forced: false,
                lines: lines(texts),
            }
        }

        /// An unforced transition.
        fn transition(text: &str) -> Element {
            Element::Transition {
                forced: false,
                text: span(text.into()),
            }
        }

        /// A character cue with the given name and extensions and zeroed ranges, matching what
        /// [`without_spans`] produces.
        fn cue(name: &str, extensions: &[&str]) -> Character {
            Character {
                forced: false,
                name: span(name.into()),
                extensions: extensions.iter().map(|e| span((*e).into())).collect(),
                caret: false,
            }
        }

        /// Lines with the given text and zeroed ranges.
        fn lines(texts: &[&str]) -> Lines {
            texts
                .iter()
                .map(|text| span((*text).into()))
                .collect::<Vec<_>>()
                .into()
        }

        /// Zeroes the spans of the lines and dialogue elements inside an [`Element`].
        fn without_spans(element: &Element) -> Element {
            let zero_dialogue = |d: &Dialogue| {
                let mut d = d.clone();
                d.character.span = zero_span();
                d.character.inner.name.span = zero_span();
                for e in &mut d.character.inner.extensions {
                    e.span = zero_span();
                }
                for e in &mut d.elements {
                    e.span = zero_span();
                }
                d
            };
            let zero_lines = |l: &Lines| {
                l.iter()
                    .map(|line| span(line.inner.clone()))
                    .collect::<Vec<_>>()
                    .into()
            };
            match element {
                Element::Dialogue(d) => Element::Dialogue(zero_dialogue(d)),
                Element::DualDialogue { primary, dual } => Element::DualDialogue {
                    primary: span(zero_dialogue(&primary.inner)),
                    dual: span(zero_dialogue(&dual.inner)),
                },
                Element::Heading {
                    forced,
                    text,
                    number,
                } => Element::Heading {
                    forced: *forced,
                    text: span(text.inner.clone()),
                    number: number.as_ref().map(|n| span(n.inner.clone())),
                },
                Element::Transition { forced, text } => Element::Transition {
                    forced: *forced,
                    text: span(text.inner.clone()),
                },
                Element::Section { depth, heading } => Element::Section {
                    depth: *depth,
                    heading: span(heading.inner.clone()),
                },
                Element::Action { forced, lines } => Element::Action {
                    forced: *forced,
                    lines: zero_lines(lines),
                },
                Element::Lyrics(l) => Element::Lyrics(zero_lines(l)),
                Element::CenteredText(l) => Element::CenteredText(zero_lines(l)),
                Element::Synopsis(l) => Element::Synopsis(zero_lines(l)),
                other => other.clone(),
            }
        }

        fn test_parse(input: &str, expected: impl IntoIterator<Item = Element>) {
            let parsed = parse(input);
            let expected: Vec<Element> = expected.into_iter().collect();
            assert_eq!(
                parsed.elements.len(),
                expected.len(),
                "number of elements, parsed: {:?}",
                parsed.elements
            );
            for (Span { inner: actual, .. }, expected) in parsed.elements.iter().zip(expected) {
                assert_eq!(without_spans(actual), expected);
            }
        }

        test_screenplay!(
            parses_heading_without_number,
            "InT. OUTSIDE - DAY",
            [heading("InT. OUTSIDE - DAY", None)]
        );

        test_screenplay!(
            does_not_parse_heading_whitout_dot,
            "Intro music plays.",
            [action(&["Intro music plays."])]
        );

        test_screenplay!(
            parses_heading_with_number,
            "INT. OUTSIDE - DAY #S.1#",
            [heading("INT. OUTSIDE - DAY", Some("S.1"))]
        );

        test_screenplay!(
            parses_heading_forced,
            ".OUTSIDE - DAY",
            [Element::Heading {
                forced: true,
                text: span("OUTSIDE - DAY".into()),
                number: None,
            }]
        );

        test_screenplay!(
            parses_heading_forced_with_number,
            ".OUTSIDE - DAY #S.1#",
            [Element::Heading {
                forced: true,
                text: span("OUTSIDE - DAY".into()),
                number: Some(span("S.1".to_string())),
            }]
        );

        test_screenplay!(
            parses_action,
            "They look at the test output - it's all failing.",
            [action(&[
                "They look at the test output - it's all failing."
            ])]
        );

        test_screenplay!(
            parses_action_forced,
            "!INT. They look at the test output - it's all failing.",
            [Element::Action {
                forced: true,
                lines: lines(&["INT. They look at the test output - it's all failing."]),
            }]
        );

        test_screenplay!(
            forced_action_continues_with_plain_lines,
            "!INT. A forced action\nand a plain line",
            [Element::Action {
                forced: true,
                lines: lines(&["INT. A forced action", "and a plain line"]),
            }]
        );

        test_screenplay!(
            bang_after_action_belongs_to_it,
            "A plain action\n!INT. forced",
            [action(&["A plain action", "INT. forced"])]
        );

        test_screenplay!(
            parses_dialogue_without_extension,
            r"
CHAR
(sad)
Nooo!
(angry)
I am angry.",
            [Element::Dialogue(Dialogue {
                character: span(cue("CHAR", &[])),
                elements: vec![
                    span(DialogueElement::Parenthetical("(sad)".into())),
                    span(DialogueElement::Line("Nooo!".into())),
                    span(DialogueElement::Parenthetical("(angry)".into())),
                    span(DialogueElement::Line("I am angry.".into())),
                ],
            })]
        );

        test_screenplay!(
            parses_dialogue_with_extension,
            r"
CHAR (V.O)
(sad)
Nooo!",
            [Element::Dialogue(Dialogue {
                character: span(cue("CHAR", &["V.O"])),
                elements: vec![
                    span(DialogueElement::Parenthetical("(sad)".into())),
                    span(DialogueElement::Line("Nooo!".into())),
                ],
            })]
        );

        test_screenplay!(
            parses_dialogue_without_extension_forced,
            r"
@char
(sad)
Nooo!
(angry)
I am angry.",
            [Element::Dialogue(Dialogue {
                character: span(Character {
                    forced: true,
                    ..cue("char", &[])
                }),
                elements: vec![
                    span(DialogueElement::Parenthetical("(sad)".into())),
                    span(DialogueElement::Line("Nooo!".into())),
                    span(DialogueElement::Parenthetical("(angry)".into())),
                    span(DialogueElement::Line("I am angry.".into())),
                ],
            })]
        );

        test_screenplay!(
            parses_dialogue_with_extension_forced,
            r"
@char (V.O)
(sad)
Nooo!",
            [Element::Dialogue(Dialogue {
                character: span(Character {
                    forced: true,
                    ..cue("char", &["V.O"])
                }),
                elements: vec![
                    span(DialogueElement::Parenthetical("(sad)".into())),
                    span(DialogueElement::Line("Nooo!".into())),
                ],
            })]
        );

        test_screenplay!(
            parses_dual_dialogue,
            r"
@CHaR
(sad)
Nooo!

CHOR (V.O) ^
YES!",
            [Element::DualDialogue {
                primary: span(Dialogue {
                    character: span(Character {
                        forced: true,
                        ..cue("CHaR", &[])
                    }),
                    elements: vec![
                        span(DialogueElement::Parenthetical("(sad)".into())),
                        span(DialogueElement::Line("Nooo!".into())),
                    ],
                }),
                dual: span(Dialogue {
                    character: span(Character {
                        caret: true,
                        ..cue("CHOR", &["V.O"])
                    }),
                    elements: vec![span(DialogueElement::Line("YES!".into()))],
                }),
            }]
        );

        test_screenplay!(
            parses_dialogue_with_several_extensions,
            "\nBOB (V.O.) (CONT'D)\nHello.",
            [Element::Dialogue(Dialogue {
                character: span(cue("BOB", &["V.O.", "CONT'D"])),
                elements: vec![span(DialogueElement::Line("Hello.".into()))],
            })]
        );

        test_screenplay!(
            keeps_a_caret_with_nothing_to_pair_with,
            "\nBOB ^\nHello.",
            [Element::Dialogue(Dialogue {
                character: span(Character {
                    caret: true,
                    ..cue("BOB", &[])
                }),
                elements: vec![span(DialogueElement::Line("Hello.".into()))],
            })]
        );

        test_screenplay!(
            keeps_an_unclosed_parenthesis_in_the_name,
            "\nBOB (V.O.\nHello.",
            [Element::Dialogue(Dialogue {
                character: span(cue("BOB (V.O.", &[])),
                elements: vec![span(DialogueElement::Line("Hello.".into()))],
            })]
        );

        test_screenplay!(
            parses_lyrics,
            "~Hey ho let's go",
            [Element::Lyrics(lines(&["Hey ho let's go"]))]
        );

        test_screenplay!(parses_transition, "\nCUT TO:\n", [transition("CUT TO:")]);

        test_screenplay!(
            parses_transition_forced,
            ">Camera does a spin",
            [Element::Transition {
                forced: true,
                text: span("Camera does a spin".into()),
            }]
        );

        test_screenplay!(
            parses_centered,
            "> The end    <",
            [Element::CenteredText(lines(&["The end"]))]
        );

        test_screenplay!(parses_pagebreak_with_3_equals, "===", [Element::PageBreak]);

        test_screenplay!(
            parses_pagebreak_with_8_equals,
            "========",
            [Element::PageBreak]
        );

        test_screenplay!(
            parses_synopsis,
            "=In this scene everyone gets cake.",
            [Element::Synopsis(lines(&[
                "In this scene everyone gets cake."
            ]))]
        );

        test_screenplay!(
            parses_sections,
            r"
# Act 1

INT. HOUSE

## Montage

House is empty.",
            [
                Element::Section {
                    depth: 1,
                    heading: span("Act 1".into()),
                },
                heading("INT. HOUSE", None),
                Element::Section {
                    depth: 2,
                    heading: span("Montage".into()),
                },
                action(&["House is empty."])
            ]
        );

        test_screenplay!(
            filters_out_boneyard,
            r"
INT. HOUSE

/* This is a boneyard
                and should not be parsed
, you understand?*/

House is empty.",
            [heading("INT. HOUSE", None), action(&["House is empty."])]
        );

        test_screenplay!(
            filters_out_boneyard_inlined,
            "The house is /*extremely full*/empty.",
            [action(&["The house is empty."])]
        );

        test_screenplay!(
            not_filters_out_boneyard_unended,
            r"
INT. HOUSE

/* This is no boneyard

House is empty.",
            [
                heading("INT. HOUSE", None),
                action(&["/* This is no boneyard"]),
                action(&["House is empty."])
            ]
        );

        test_screenplay!(
            filters_out_note_multiline,
            r"
INT. HOUSE

[[ This is a note
                and should not be parsed
, you understand?]]

House is empty.",
            [heading("INT. HOUSE", None), action(&["House is empty."])]
        );

        test_screenplay!(
            filters_out_note_inlined,
            "The house is [[should it be full?]]empty.",
            [action(&["The house is empty."])]
        );

        test_screenplay!(
            filters_out_note_inlined_multiline,
            r"
INT. HOUSE

The house [[ This is a note
                and should not be parsed
, you understand?]]is empty.",
            [
                heading("INT. HOUSE", None),
                action(&["The house is empty."])
            ]
        );

        test_screenplay!(
            filters_out_note_multiline_empty_newline,
            "INT. HOUSE\n\nThe house [[This is a note\n  \nand should not be parsed\n, you understand?]]is empty.",
            [
                heading("INT. HOUSE", None),
                action(&["The house is empty."])
            ]
        );

        test_screenplay!(
            not_filters_out_unended_note_multiline,
            r"
INT. HOUSE

The house [[wow

no",
            [
                heading("INT. HOUSE", None),
                action(&["The house [[wow"]),
                action(&["no"])
            ]
        );

        test_screenplay!(
            not_filters_out_unended_note,
            "This is [[ not right",
            [action(&["This is [[ not right"])]
        );

        test_screenplay!(
            parenthetical_must_be_closed,
            "NAME\n(This is dialogue",
            [Element::Dialogue(Dialogue {
                character: span(cue("NAME", &[])),
                elements: vec![span(DialogueElement::Line("(This is dialogue".into()))]
            })]
        );

        test_screenplay!(
            dialogue_with_whiteline_in_middle,
            "NAME\nThis dialogue should visibly have a line below it.\n  \nVisually separating it from this line, due to the two spaces at the start of the previous line.",
            [Element::Dialogue(Dialogue {
                character: span(cue("NAME", &[])),
                elements: vec![
                    span(DialogueElement::Line("This dialogue should visibly have a line below it.".into())),
                    span(DialogueElement::Line("".into())),
                    span(DialogueElement::Line("Visually separating it from this line, due to the two spaces at the start of the previous line.".into())),
                ]
            })]
        );

        test_screenplay!(
            not_forced_header_consumes_next_line,
            ".FORCED\nAction line.",
            [
                Element::Heading {
                    forced: true,
                    text: span("FORCED".into()),
                    number: None,
                },
                Element::Action {
                    forced: false,
                    lines: lines(&["Action line."])
                }
            ]
        );
    }

    /// Tests the byte ranges the parser attaches to what it parses.
    ///
    /// Every test checks a range by slicing the source with it and comparing
    /// the slice, so the expected values read as text instead of offsets.
    /// A range always refers to the original source, so boneyards and notes are
    /// included in the ranges they sit inside.
    mod spans {
        use super::*;

        /// The source slice covered by each top-level element, in order.
        fn element_sources(src: &str) -> Vec<&str> {
            parse(src).elements.iter().map(|e| &src[e.span]).collect()
        }

        /// The source slice covered by each parenthetical and line of dialogue,
        /// grouped per speaker. A dual dialogue gives two groups.
        fn dialogue_part_sources(src: &str) -> Vec<Vec<&str>> {
            let screenplay = parse(src);
            let speakers = screenplay.elements.iter().flat_map(|e| match &e.inner {
                Element::Dialogue(d) => vec![d],
                Element::DualDialogue { primary, dual } => {
                    vec![&primary.inner, &dual.inner]
                }
                _ => vec![],
            });
            speakers.map(|d| sources(src, &d.elements)).collect()
        }

        /// The source slice covered by each of `values`.
        fn sources<'s, T>(src: &'s str, values: &[Span<T>]) -> Vec<&'s str> {
            values.iter().map(|v| &src[v.span]).collect()
        }

        #[test]
        fn action_covers_its_line() {
            assert_eq!(element_sources("Some action."), ["Some action."]);
        }

        #[test]
        fn consecutive_action_lines_form_one_element() {
            let src = "One.\nTwo.\nThree.";
            assert_eq!(element_sources(src), [src]);
        }

        #[test]
        fn each_line_of_a_block_has_its_own_range() {
            let src = "One.\nTwo.\nThree.";
            let screenplay = parse(src);
            let [
                Span {
                    inner: Element::Action { lines, .. },
                    ..
                },
            ] = &screenplay.elements[..]
            else {
                panic!("expected a single action element");
            };
            assert_eq!(sources(src, lines.as_ref()), ["One.", "Two.", "Three."]);
        }

        #[test]
        fn lines_of_every_block_kind_are_kept_apart() {
            let cases: &[(&str, &[&str])] = &[
                ("~one\n~two", &["~one", "~two"]),
                ("> one <\n> two <", &["> one <", "> two <"]),
                ("!one\ntwo", &["!one", "two"]),
            ];
            for (src, expected) in cases {
                let screenplay = parse(src);
                let [Span { inner, .. }] = &screenplay.elements[..] else {
                    panic!("expected a single element for {src:?}");
                };
                let (Element::Action { lines, .. }
                | Element::Lyrics(lines)
                | Element::CenteredText(lines)) = inner
                else {
                    panic!("expected a block element for {src:?}");
                };
                assert_eq!(&sources(src, lines.as_ref()), expected, "input: {src:?}");
            }
        }

        #[test]
        fn dialogue_lines_are_kept_apart_and_a_blank_line_is_empty() {
            let src = "CHAR\nOne.\n  \nTwo.";
            assert_eq!(dialogue_part_sources(src), [["One.", "  ", "Two."]]);
        }

        #[test]
        fn blank_lines_belong_to_no_element() {
            let src = "INT. ROOM - DAY\n\nSome action.\n\n===\n\nMore action.";
            assert_eq!(
                element_sources(src),
                ["INT. ROOM - DAY", "Some action.", "===", "More action."]
            );
        }

        #[test]
        fn boneyard_is_recorded_with_its_offsets_and_is_not_an_element() {
            let src = "One.\n\n/* a\nmulti-line\nboneyard */\nTwo.";
            let screenplay = parse(src);
            assert_eq!(element_sources(src), ["One.", "Two."]);

            let [boneyard] = &screenplay.boneyards[..] else {
                panic!("expected exactly one boneyard");
            };
            assert_eq!(&src[boneyard.span], "/* a\nmulti-line\nboneyard */");
            assert_eq!(&src[boneyard.inner], " a\nmulti-line\nboneyard ");
            assert_eq!(boneyard.text, " a\nmulti-line\nboneyard ");
        }

        #[test]
        fn note_inside_a_line_is_in_the_element_range_but_not_its_content() {
            let src = "Hello [[a note]] there.";
            let screenplay = parse(src);
            assert_eq!(element_sources(src), [src]);
            let Element::Action { lines, .. } = &screenplay.elements[0].inner else {
                panic!("expected action");
            };
            assert_eq!(lines.join().to_plain_string(), "Hello  there.");

            let [note] = &screenplay.notes[..] else {
                panic!("expected exactly one note");
            };
            assert_eq!(&src[note.span], "[[a note]]");
            assert_eq!(&src[note.inner], "a note");
            assert_eq!(note.text, "a note");
        }

        #[test]
        fn dialogue_runs_from_the_character_to_its_last_line() {
            let src = "\nCHAR\n(sad)\nNooo!\n(angry)\nI am angry.";
            assert_eq!(
                element_sources(src),
                ["CHAR\n(sad)\nNooo!\n(angry)\nI am angry."]
            );
        }

        #[test]
        fn dialogue_parentheticals_and_lines_have_their_own_ranges() {
            let src = "\nCHAR\n(sad)\nNooo!\n(angry)\nI am angry.";
            assert_eq!(
                dialogue_part_sources(src),
                [["(sad)", "Nooo!", "(angry)", "I am angry."]]
            );
        }

        #[test]
        fn consecutive_dialogue_lines_are_separate_parts() {
            let src = "\nCHAR\nFirst line.\nSecond line.";
            assert_eq!(
                dialogue_part_sources(src),
                [["First line.", "Second line."]]
            );
        }

        /// The source slice covered by each extension of the first speaker.
        fn extension_sources(src: &str) -> Vec<&str> {
            let screenplay = parse(src);
            let Some(Span {
                inner: Element::Dialogue(dialogue),
                ..
            }) = screenplay.elements.first()
            else {
                panic!("expected a dialogue");
            };
            sources(src, &dialogue.character.inner.extensions)
        }

        /// The source slice covered by the cue and by the name of each speaker, in order.
        fn cue_and_name_sources(src: &str) -> Vec<(&str, &str)> {
            let screenplay = parse(src);
            let speakers = screenplay.elements.iter().flat_map(|e| match &e.inner {
                Element::Dialogue(d) => vec![d],
                Element::DualDialogue { primary, dual } => {
                    vec![&primary.inner, &dual.inner]
                }
                _ => vec![],
            });
            speakers
                .map(|d| (&src[d.character.span], &src[d.character.inner.name.span]))
                .collect()
        }

        #[test]
        fn cue_covers_the_whole_line_and_name_only_the_name() {
            let src = "\nBOB (V.O.) (CONT'D)\nHello.";
            assert_eq!(cue_and_name_sources(src), [("BOB (V.O.) (CONT'D)", "BOB")]);
        }

        #[test]
        fn cue_includes_the_at_sign_and_name_excludes_it() {
            let src = "\n@bob (V.O.)\nHello.";
            assert_eq!(cue_and_name_sources(src), [("@bob (V.O.)", "bob")]);
        }

        #[test]
        fn cue_includes_the_caret_and_name_excludes_it() {
            let src = "\nALICE\nHi there.\n\nBOB ^\nHello.";
            assert_eq!(
                cue_and_name_sources(src),
                [("ALICE", "ALICE"), ("BOB ^", "BOB")]
            );
        }

        #[test]
        fn name_range_stays_clear_of_a_note_before_it() {
            let src = "\n[[loud]]BOB (V.O.)\nHello.";
            assert_eq!(cue_and_name_sources(src), [("[[loud]]BOB (V.O.)", "BOB")]);
        }

        /// The source slice covered by the scene number of the first element.
        fn number_source(src: &str) -> &str {
            let screenplay = parse(src);
            let Some(Span {
                inner: Element::Heading { number, .. },
                ..
            }) = screenplay.elements.first()
            else {
                panic!("expected a heading");
            };
            &src[number.as_ref().expect("expected a number").span]
        }

        /// The source slice covered by the text of the first element, which is a heading,
        /// a transition or a section.
        fn text_source(src: &str) -> &str {
            let screenplay = parse(src);
            let Some(Span { inner, .. }) = screenplay.elements.first() else {
                panic!("expected an element");
            };
            match inner {
                Element::Heading { text, .. } | Element::Transition { text, .. } => &src[text.span],
                Element::Section { heading, .. } => &src[heading.span],
                _ => panic!("expected a heading, transition or section"),
            }
        }

        #[test]
        fn heading_text_leaves_out_the_marker_and_the_number() {
            assert_eq!(text_source("INT. ROOM - DAY #S.1#"), "INT. ROOM - DAY");
            assert_eq!(text_source(".FORCED #12#"), "FORCED");
            assert_eq!(text_source(".FORCED"), "FORCED");
        }

        #[test]
        fn heading_text_range_accounts_for_a_note() {
            assert_eq!(text_source("[[x]]INT. ROOM - DAY"), "INT. ROOM - DAY");
        }

        #[test]
        fn transition_text_leaves_out_the_marker() {
            assert_eq!(text_source("\nCUT TO:\n"), "CUT TO:");
            assert_eq!(text_source(">Camera spins"), "Camera spins");
        }

        #[test]
        fn section_heading_leaves_out_the_hashes() {
            assert_eq!(text_source("# Act 1"), "Act 1");
            assert_eq!(text_source("##Montage"), "Montage");
        }

        #[test]
        fn empty_section_heading_before_a_trailing_note_has_an_empty_range() {
            assert_eq!(text_source("#[[x]]"), "");
            assert_eq!(text_source("#/* x */"), "");
        }

        #[test]
        fn heading_number_covers_the_number_only() {
            assert_eq!(number_source("INT. ROOM - DAY #S.1#"), "S.1");
            assert_eq!(number_source(".FORCED #12#"), "12");
        }

        #[test]
        fn heading_number_range_accounts_for_a_note() {
            assert_eq!(number_source("INT. ROOM [[where?]] #S.1#"), "S.1");
        }

        #[test]
        fn extensions_cover_the_text_inside_the_parentheses() {
            let src = "\nBOB (V.O.) (CONT'D)\nHello.";
            assert_eq!(extension_sources(src), ["V.O.", "CONT'D"]);
        }

        #[test]
        fn extension_ranges_account_for_a_note_in_the_cue() {
            let src = "\nBOB [[loud]] (V.O.)\nHello.";
            assert_eq!(extension_sources(src), ["V.O."]);
        }

        #[test]
        fn extension_ranges_account_for_a_boneyard_in_the_cue() {
            let src = "\nBOB /* x */(V.O.) /* y */(CONT'D)\nHello.";
            assert_eq!(extension_sources(src), ["V.O.", "CONT'D"]);
        }

        #[test]
        fn extension_ranges_account_for_tabs_in_the_cue() {
            let src = "\n\tBOB\t(V.O.)\t(CONT'D)\nHello.";
            assert_eq!(extension_sources(src), ["V.O.", "CONT'D"]);
        }

        #[test]
        fn extension_ranges_account_for_multibyte_names() {
            let src = "\nÅSA (V.O.)\nHello.";
            assert_eq!(extension_sources(src), ["V.O."]);
        }

        #[test]
        fn dual_dialogue_halves_have_their_own_ranges() {
            let src = "\nALICE\n(smiling)\nHi there.\n\nBOB ^\nHello.\nAgain.";
            let screenplay = parse(src);
            let [
                Span {
                    inner: Element::DualDialogue { primary, dual },
                    span,
                },
            ] = &screenplay.elements[..]
            else {
                panic!("expected a single dual dialogue");
            };
            assert_eq!(&src[*span], &src[1..]);
            assert_eq!(&src[primary.span], "ALICE\n(smiling)\nHi there.");
            assert_eq!(&src[dual.span], "BOB ^\nHello.\nAgain.");
        }

        #[test]
        fn a_third_caret_in_a_row_is_a_plain_dialogue() {
            let src = "\nALICE\nHi.\n\nBOB ^\nHello.\n\nCAROL ^\nHey.";
            let screenplay = parse(src);
            let [
                Span {
                    inner: Element::DualDialogue { .. },
                    span: dual_span,
                },
                Span {
                    inner: Element::Dialogue(carol),
                    span: carol_span,
                },
            ] = &screenplay.elements[..]
            else {
                panic!("expected a dual dialogue and a dialogue");
            };
            assert_eq!(&src[*dual_span], "ALICE\nHi.\n\nBOB ^\nHello.");
            assert_eq!(&src[*carol_span], "CAROL ^\nHey.");
            assert!(carol.character.inner.caret);
        }

        #[test]
        fn dual_dialogue_covers_both_speakers() {
            let src = "\nALICE\nHi there.\n\nBOB ^\nHello.";
            assert_eq!(element_sources(src), ["ALICE\nHi there.\n\nBOB ^\nHello."]);
            assert_eq!(
                dialogue_part_sources(src),
                [vec!["Hi there."], vec!["Hello."]]
            );
        }

        #[test]
        fn title_page_value_covers_the_value_only() {
            let src = "Title: My Movie\nCredit: Written by\nAuthor: A. Writer\n\nAction.";
            let title_page = parse(src).titlepage.expect("expected a title page");
            let values =
                |key: &str| -> Vec<&str> { title_page.values(key).map(|v| &src[v.span]).collect() };
            assert_eq!(values("title"), ["My Movie"]);
            assert_eq!(values("credit"), ["Written by"]);
            assert_eq!(values("author"), ["A. Writer"]);
            assert_eq!(element_sources(src), ["Action."]);
        }

        #[test]
        fn title_page_keeps_every_entry_in_order_with_the_key_range() {
            let src = "Title: A\nFoo Bar: x\nTitle: B\n\nAction.";
            let title_page = parse(src).titlepage.expect("expected a title page");
            let keys: Vec<&str> = title_page
                .entries
                .iter()
                .map(|e| &src[e.key.span])
                .collect();
            assert_eq!(keys, ["Title", "Foo Bar", "Title"]);
            let title: Vec<String> = title_page
                .title()
                .map(|v| v.inner.to_plain_string())
                .collect();
            assert_eq!(title, ["A", "B"]);
            assert_eq!(title_page.entries("FOO  bar").count(), 1);
        }

        #[test]
        fn indented_title_page_values_each_cover_one_line() {
            let src = "Title:\n   My Movie\n   The Sequel\n\nAction.";
            let title_page = parse(src).titlepage.expect("expected a title page");
            let title: Vec<&str> = title_page.title().map(|v| &src[v.span]).collect();
            assert_eq!(title, ["My Movie", "The Sequel"]);
            assert_eq!(element_sources(src), ["Action."]);
        }

        #[test]
        fn every_kind_of_element_covers_its_source_lines() {
            let cases: &[(&str, &[&str])] = &[
                ("INT. ROOM - DAY", &["INT. ROOM - DAY"]),
                (".FORCED HEADING", &[".FORCED HEADING"]),
                ("Plain action.", &["Plain action."]),
                ("!INT. Forced action.", &["!INT. Forced action."]),
                ("\nCUT TO:\n\nAfter.", &["CUT TO:", "After."]),
                (
                    "\n> Forced transition\n\nAfter.",
                    &["> Forced transition", "After."],
                ),
                ("> THE END <", &["> THE END <"]),
                ("> one <\n> two <", &["> one <\n> two <"]),
                ("~A sung line", &["~A sung line"]),
                ("~verse one\n~verse two", &["~verse one\n~verse two"]),
                ("= A synopsis", &["= A synopsis"]),
                ("===", &["==="]),
                ("# A section", &["# A section"]),
            ];
            for (src, expected) in cases {
                assert_eq!(&element_sources(src), expected, "input: {src:?}");
            }
        }
    }
}
