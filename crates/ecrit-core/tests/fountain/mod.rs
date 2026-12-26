// SPDX-License-Identifier: GPL-3.0-or-later
//! Helpers shared by the tests that read and write Fountain. They know the promises of the reader and
//! the writer, but use none of their code. Each test program uses only some of them.
#![allow(dead_code)]

use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use ecrit_core::ParaKind::PageBreak;
use ecrit_core::combine::{Version, combine, commands};
use ecrit_core::fountain::{
    Opened, Source, Written, as_saved, read, read_again, read_changed, write,
};
use ecrit_core::{
    Field, Origin, ParaId, ParaKind, Paragraph, PartId, Selection, Session, Snapshot,
};

use crate::common::{Random, Writer};

pub type Shape = Vec<(ParaKind, String)>;

pub fn shape<'a>(paras: impl IntoIterator<Item = &'a Paragraph>) -> Shape {
    let paras = paras.into_iter();
    paras.map(|para| (para.kind, para.text.clone())).collect()
}

/// The paragraphs of a file as kinds and texts.
pub fn opens(file: &str) -> Shape {
    shape(&open(file).paras)
}

/// Opens a file and checks what has to hold for any file: nothing is missing, and it comes back.
pub fn open(file: &str) -> Opened {
    let opened = read(file.as_bytes()).unwrap_or_else(|error| panic!("{error}\n{file:?}"));
    assert_nothing_missing(file, &opened);
    let session = desk(&opened);
    if !opened.paras.is_empty() {
        let kept = session.document().paragraphs().iter().map(|para| &**para);
        assert_eq!(
            shape(kept),
            shape(&opened.paras),
            "the document must take the text as it is"
        );
    }
    let written = write(&session.snapshot(), &opened.source);
    assert_same_bytes(&written.file, file.as_bytes());
    assert_eq!(written.stored_differently, [], "in {file:?}");
    opened
}

/// Saves a script, closes it and opens it again, and checks what has to hold for any script: the same bytes, the same report and
/// the same IDs. Gives what to write it with from then on.
pub fn opens_again(script: &Snapshot, source: &Source) -> Source {
    let written = write(script, source);
    let again = read_again(&written.file, script).unwrap();
    let rewritten = write(script, &again.source);
    assert_same_bytes(&rewritten.file, &written.file);
    let file = String::from_utf8_lossy(&written.file);
    // One empty paragraph among others is only a blank line or a mark, and nobody can tell which one it was.
    let paras = script.paragraphs().iter();
    let sure = paras.filter(|para| !para.text.trim().is_empty() && para.kind != PageBreak);
    let sure: HashSet<ParaId> = sure.map(|para| para.id).collect();
    let report = |written: &Written| {
        let mut report = written.stored_differently.clone();
        report.retain(|(id, ..)| sure.contains(id));
        report
    };
    assert_eq!(report(&rewritten), report(&written), "in {file:?}");
    let saved = as_saved(script, source);
    let names = |paras: &[Paragraph]| -> Vec<(ParaKind, String, Option<ParaId>)> {
        let id = |para: &Paragraph| sure.get(&para.id).copied();
        let paras = paras.iter();
        paras
            .map(|para| (para.kind, para.text.clone(), id(para)))
            .collect()
    };
    assert_eq!(names(&again.paras), names(&saved.paras), "in {file:?}");
    assert_eq!(again.fields, saved.fields);
    again.source
}

/// A new session with the draft that was in a file.
pub fn desk(opened: &Opened) -> Session {
    Session::of(opened.draft(PartId::random()))
}

/// An open script, and the last file that was written from it.
pub struct Desk {
    pub writer: Writer,
    pub source: Source,
    written: Version,
}

impl Desk {
    pub fn new(file: &str) -> Self {
        let opened = open(file);
        let writer = Writer::of(desk(&opened));
        let script = writer.session.snapshot();
        let source = opens_again(&script, &opened.source);
        let written = Version::of_script(&script, &source);
        Self {
            writer,
            source,
            written,
        }
    }

    /// Takes in what another program has made of the file, as the app does.
    pub fn takes_in(&mut self, file: &str) {
        let theirs = Version::of_file(&read(file.as_bytes()).unwrap());
        let live = self.writer.session.snapshot();
        let ours = Version::of_script(&live, &self.source);
        let never = AtomicBool::new(false);
        let made = combine(Some(&self.written), &ours, &theirs, &never).unwrap();
        let changes = commands(&live, &made).unwrap();
        if !changes.commands.is_empty() {
            let before = self.writer.spot();
            let after = changes.place_after(&live, before.selection.cursor);
            let after = Selection::cursor(after).within(before.part);
            let session = &mut self.writer.session;
            let done = session.run(changes.commands, Origin::OutsideFile, 0, before, after);
            self.writer.take(done).unwrap();
        }
        let script = self.writer.session.snapshot();
        let again = read_changed(file.as_bytes(), &script).unwrap();
        self.written = Version {
            ids_are_known: true,
            ..Version::of_file(&again)
        };
        self.source = again.source;
    }

    pub fn file(&self) -> String {
        let written = write(&self.writer.session.snapshot(), &self.source);
        String::from_utf8(written.file).unwrap()
    }
}

pub fn assert_same_bytes(got: &[u8], wanted: &[u8]) {
    if got != wanted {
        let same = got.iter().zip(wanted).take_while(|(a, b)| a == b).count();
        let near = |bytes: &[u8]| {
            let part = &bytes[same.saturating_sub(60)..bytes.len().min(same + 60)];
            String::from_utf8_lossy(part).into_owned()
        };
        panic!(
            "byte {same} differs\n   got {:?}\nwanted {:?}",
            near(got),
            near(wanted)
        );
    }
}

/// Characters that the document cannot hold.
fn is_foreign(letter: char) -> bool {
    match letter {
        '\t' | '\n' => false,
        '\u{2028}' | '\u{2029}' | '\u{fdd0}' | '\u{fdd1}' | '\u{feff}' | '\u{200b}'
        | '\u{2060}' => true,
        '\u{202a}'..='\u{202e}' => true,
        _ => letter.is_control(),
    }
}

/// The characters a reader sees, with the place of each.
fn visible(text: &str) -> impl Iterator<Item = (usize, char)> {
    let letters = text.char_indices();
    letters.filter(|(_, letter)| !matches!(letter, ' ' | '\t' | '\n') && !is_foreign(*letter))
}

/// The marks that say what a line is and are not in the text, and how many of them a paragraph with
/// this many lines may have.
fn marks(kind: ParaKind, lines: usize) -> (&'static str, usize) {
    match kind {
        ParaKind::SceneHeading => (".", 1),
        ParaKind::Action => ("!", lines),
        ParaKind::Character => ("@", 1),
        ParaKind::Transition => (">", 1),
        ParaKind::Lyric => ("~", lines),
        ParaKind::Centered => ("><", 2 * lines),
        ParaKind::Section(depth) => ("#", depth.into()),
        ParaKind::Synopsis => ("=", 1),
        ParaKind::PageBreak => ("=", usize::MAX),
        ParaKind::Note => ("[]", 4),
        ParaKind::CutText => ("/*", 4),
        _ => ("", 0),
    }
}

/// Checks that the text of a paragraph has every visible character of its place in the file, except
/// the marks of its kind.
fn assert_only_marks_are_gone(para: &Paragraph, in_file: &str) {
    let (marks, most) = marks(para.kind, in_file.split(['\n', '\r']).count());
    let mut text = visible(&para.text).map(|(_, letter)| letter).peekable();
    let mut gone = 0;
    for (_, letter) in visible(in_file) {
        if text.next_if_eq(&letter).is_none() {
            assert!(
                marks.contains(letter),
                "{letter:?} of {in_file:?} is not in {para:?}"
            );
            gone += 1;
        }
    }
    assert_eq!(text.next(), None, "{para:?} has more than {in_file:?}");
    assert!(
        gone <= most,
        "{gone} marks are gone from {in_file:?} in {para:?}"
    );
}

/// What a line of a title page is. This knows the rules and uses none of the reader's code.
pub enum TitleLine {
    Blank,
    /// A key, and the value in its line, if there is one.
    Key(String, Option<String>),
    Value(String),
}

pub fn title_line(line: &str, has_begun: bool) -> TitleLine {
    let seen = |text: &str| visible(text).next().is_some();
    if !seen(line) && !(has_begun && line.contains('\u{2060}')) {
        return TitleLine::Blank;
    }
    let clean = |text: &str| -> String {
        let letters = text.chars().filter_map(|letter| match letter {
            '\u{b}' | '\u{85}' | '\u{2028}' | '\u{2029}' => Some('\n'),
            _ => (!is_foreign(letter)).then_some(letter),
        });
        letters.collect()
    };
    // Blank space at an edge means nothing, unless it stands inside of a word joiner.
    let value = |text: &str| {
        let means_nothing = |letter: char| {
            letter != '\u{2060}' && (letter == ' ' || letter == '\t' || is_foreign(letter))
        };
        let mut text = text;
        while let Some(rest) = text.strip_prefix(means_nothing) {
            text = rest;
        }
        while let Some(rest) = text.strip_suffix(means_nothing) {
            text = rest;
        }
        let is_there = !text.is_empty();
        let text = text.strip_prefix('\u{2060}').unwrap_or(text);
        let text = text.strip_suffix('\u{2060}').unwrap_or(text);
        is_there.then(|| clean(text))
    };
    let first = line.chars().find(|letter| !is_foreign(*letter));
    match line.split_once(':') {
        Some((key, rest)) if !first.is_some_and(|first| " \t:".contains(first)) => {
            let key = clean(key).replace('\n', " ");
            TitleLine::Key(key.trim_matches([' ', '\t']).to_owned(), value(rest))
        }
        _ => TitleLine::Value(value(line).expect("the line is not blank")),
    }
}

/// The fields in what stands before a script. A key that comes twice is one field.
fn title_fields(top: &str) -> Vec<Field> {
    let mut found: Vec<(String, Vec<String>)> = vec![];
    let mut own = 0;
    let top = top.strip_prefix('\u{feff}').unwrap_or(top);
    for line in top.replace("\r\n", "\n").split(['\n', '\r']) {
        let value = match title_line(line, !found.is_empty()) {
            // Everything below the title page is blank, or it would not stand before the script.
            TitleLine::Blank if !found.is_empty() => break,
            TitleLine::Blank => continue,
            TitleLine::Key(key, value) => {
                let is_same = |(name, _): &(String, _)| key.eq_ignore_ascii_case(name);
                own = found.iter().position(is_same).unwrap_or_else(|| {
                    found.push((key, vec![]));
                    found.len() - 1
                });
                value
            }
            TitleLine::Value(value) => Some(value),
        };
        found[own].1.extend(value);
    }
    let fields = found.into_iter().map(|(name, values)| Field {
        name,
        text: values.join("\n"),
    });
    fields.collect()
}

/// Finds every paragraph in the file, in order, and checks that nothing that can be seen stands
/// outside of them, except the title page and the hidden block of Beat at the end. Gives the place of
/// each.
pub fn assert_nothing_missing(file: &str, opened: &Opened) -> Vec<Range<usize>> {
    let sees_nothing = |part: &str| assert_eq!(visible(part).next(), None, "in {file:?}");
    let title = title_fields(&opened.source.frame().top);
    assert_eq!(opened.fields.as_slice(), title, "in {file:?}");
    let mut at = if title.is_empty() {
        0
    } else {
        opened.source.frame().top.len()
    };
    let mut places = vec![];
    for para in &opened.paras {
        let in_file = opened
            .source
            .written(para.id)
            .expect("every paragraph has a place");
        assert_only_marks_are_gone(para, in_file);
        let start = at
            + file[at..]
                .find(in_file)
                .expect("paragraphs are in the file, in order");
        sees_nothing(&file[at..start]);
        at = start + in_file.len();
        places.push(start..at);
    }
    let rest = file[at..].trim_matches(|letter: char| letter.is_whitespace() || is_foreign(letter));
    let is_hidden_block = rest.starts_with("/*")
        && rest.ends_with("*/")
        && rest.contains("BEAT:")
        && rest.contains("END_BEAT");
    assert!(
        rest.is_empty() || is_hidden_block,
        "{rest:?} is missing in {file:?}"
    );
    places
}

/// The text as the reader promises to give it back. Spaces at the start of a line mean nothing in a kind
/// that is one line, and Fountain has none in centered text. A line of nothing but spaces is an empty
/// line, and at the edges of a kind that is one line there are none.
pub fn settled(kind: ParaKind, text: &str) -> String {
    let is_blank = |letter: char| letter == ' ' || letter == '\t';
    let lines = text.split('\n').map(|line| {
        let start = line.trim_start_matches(is_blank);
        match kind {
            _ if start.is_empty() => "",
            ParaKind::Centered => start.trim_end_matches(is_blank),
            _ if is_one_line(kind) => start,
            _ => line,
        }
    });
    let text = lines.collect::<Vec<_>>().join("\n");
    if is_one_line(kind) {
        return text.trim_matches('\n').to_owned();
    }
    text
}

fn is_one_line(kind: ParaKind) -> bool {
    matches!(
        kind,
        ParaKind::SceneHeading
            | ParaKind::Character
            | ParaKind::Transition
            | ParaKind::Section(_)
            | ParaKind::Synopsis
    )
}

fn is_empty(kind: ParaKind, text: &str) -> bool {
    kind != ParaKind::PageBreak
        && text
            .chars()
            .all(|letter| matches!(letter, ' ' | '\t' | '\n'))
}

/// The script without empty paragraphs at its ends, and with every other empty one the same.
fn settled_script<'a>(paras: impl IntoIterator<Item = &'a Paragraph>) -> Shape {
    let settle = |para: &Paragraph| {
        if is_empty(para.kind, &para.text) {
            // One blank line for every line of it.
            let blank_line = (ParaKind::Action, String::new());
            return vec![blank_line; para.text.split('\n').count()];
        }
        vec![(para.kind, settled(para.kind, &para.text))]
    };
    let mut script: Shape = paras.into_iter().flat_map(settle).collect();
    let is_empty = |(kind, text): &(ParaKind, String)| is_empty(*kind, text);
    while script.last().is_some_and(is_empty) {
        script.pop();
    }
    let start = script.iter().position(|para| !is_empty(para));
    script.split_off(start.unwrap_or(script.len()))
}

/// Whether an empty paragraph may stand inside a speech. There it is a blank line of the speech, so it
/// comes back as part of the paragraph above it.
fn has_blank_lines_in_speeches(paras: &[Paragraph]) -> bool {
    let mut in_speech = false;
    paras.iter().any(|para| {
        let is_empty = is_empty(para.kind, &para.text);
        let is_blank_line = in_speech && is_empty;
        in_speech = match para.kind {
            // An empty one may still stand in the file as a lone mark, which is a name.
            ParaKind::Character => true,
            ParaKind::Dialogue | ParaKind::Parenthetical | ParaKind::Lyric => in_speech,
            ParaKind::Note | ParaKind::CutText => in_speech,
            _ => in_speech && is_empty,
        };
        is_blank_line
    })
}

fn without_blank_lines(script: Shape) -> Shape {
    let paras = script
        .into_iter()
        .map(|(kind, text)| (kind, text.trim_matches('\n').to_owned()));
    paras
        .filter(|(kind, text)| !is_empty(*kind, text))
        .collect()
}

/// Everything that can be seen in a paragraph. The marks around notes and cut text are left out
/// everywhere, because a note that is stored as something else gains or loses them.
fn words(para: &Paragraph) -> String {
    let letters = visible(&para.text).map(|(_, letter)| letter);
    letters.filter(|letter| !"[]/*".contains(*letter)).collect()
}

/// Every visible character of a script, and whether it is hidden from the reader of the finished script
/// because it stands in a note or in cut text. The marks around those are left out, as in `words`. A
/// mark that opens something ends with the first mark that closes it, and without one it is text.
fn words_and_hiding(paras: &[Paragraph]) -> Vec<(char, bool)> {
    let mut all = vec![];
    for para in paras {
        let is_hidden = matches!(para.kind, ParaKind::Note | ParaKind::CutText);
        let mut rest = para.text.as_str();
        while !rest.is_empty() {
            let inside = [("[[", "]]"), ("/*", "*/")]
                .iter()
                .find_map(|(open, close)| {
                    let inside = rest.strip_prefix(open)?;
                    Some(&inside[..inside.find(close)?])
                });
            let (part, hides) = match inside {
                Some(inside) => (&rest[..inside.len() + 4], true),
                None => (&rest[..rest.chars().next().unwrap().len_utf8()], false),
            };
            let letters = visible(part).map(|(_, letter)| letter);
            let letters = letters.filter(|letter| !"[]/*".contains(*letter));
            all.extend(letters.map(|letter| (letter, is_hidden || hides)));
            rest = &rest[part.len()..];
        }
    }
    all
}

fn plain(paras: &Snapshot) -> Vec<Paragraph> {
    let paras = paras.paragraphs().iter();
    paras.map(|para| para.as_ref().clone()).collect()
}

/// Checks everything `write` promises about this script, and gives what was written.
pub fn assert_written(script: &Snapshot, source: &Source) -> Written {
    let written = write(script, source);
    let file = String::from_utf8(written.file.clone()).expect("a written file is UTF-8");
    let paras = plain(script);
    let about = || format!("{:#?}\nwas written as\n{file:?}", shape(&paras));
    let opened = read(&written.file).unwrap_or_else(|error| panic!("{error}: {}", about()));
    assert_nothing_missing(&file, &opened);
    let shown = script.fields().as_slice().iter();
    let shown: Vec<_> = shown.filter(|field| !field.name.starts_with(':')).collect();
    assert_eq!(
        opened.fields.as_slice().iter().collect::<Vec<_>>(),
        shown,
        "{file:?}"
    );

    // What was hidden stays hidden, and what could be seen can still be seen.
    let (got, wanted) = (words_and_hiding(&opened.paras), words_and_hiding(&paras));
    if got != wanted {
        let same = got.iter().zip(&wanted).take_while(|(a, b)| a == b).count();
        let rest =
            |words: &[(char, bool)]| words[same..].iter().take(20).copied().collect::<Vec<_>>();
        panic!("got {:?}\nnot {:?}\n{}", rest(&got), rest(&wanted), about());
    }

    // The same words in the same order.
    let all = |paras: &[Paragraph]| paras.iter().map(words).collect::<String>();
    assert_eq!(all(&opened.paras), all(&paras), "{}", about());

    let reported = |id: ParaId| {
        let mut named = written.stored_differently.iter();
        named.find(|(named, _, _)| *named == id).copied()
    };
    if written.stored_differently.is_empty() {
        let (got, wanted) = (settled_script(&opened.paras), settled_script(&paras));
        if has_blank_lines_in_speeches(&paras) {
            assert_eq!(
                without_blank_lines(got),
                without_blank_lines(wanted),
                "{}",
                about()
            );
        } else {
            assert_eq!(got, wanted, "{}", about());
        }
    }
    assert_each_is_there(&paras, &opened.paras, &reported, &about);

    // Written again it is the same file, and opened again it comes back.
    let again = write(script, &written.source);
    assert_same_bytes(&again.file, &written.file);
    assert_eq!(again.stored_differently, written.stored_differently);
    let untouched = write(&desk(&opened).snapshot(), &opened.source);
    assert_same_bytes(&untouched.file, &written.file);
    written
}

/// Whether Fountain has a way to say what this paragraph is, by the rules of the format alone. Texts with
/// marks of notes and cut text or with line breaks in them are left out, so `false` may mean "not sure".
fn can_be_said(paras: &[Paragraph], n: usize) -> bool {
    let para = &paras[n];
    if matches!(para.kind, ParaKind::Note | ParaKind::CutText) {
        // Whatever is in it. These must never become something that can be seen.
        return true;
    }
    let text = para.text.trim_matches([' ', '\t']);
    if para.text.contains(['[', ']', '/', '*', '\n']) {
        return false;
    }
    let is_empty = |para: &&Paragraph| is_empty(para.kind, &para.text);
    // What stands above it in the same speech, without what may stand between two parts of one.
    let above = paras[..n].iter().rev().find(|para| match para.kind {
        ParaKind::Note | ParaKind::CutText | ParaKind::Lyric => false,
        ParaKind::Action | ParaKind::Dialogue | ParaKind::Parenthetical => !is_empty(para),
        _ => true,
    });
    let is_spoken = above.is_some_and(|above| {
        let row = paras.iter().position(|para| para.id == above.id).unwrap();
        match above.kind {
            ParaKind::Character => !is_empty(&above),
            ParaKind::Dialogue | ParaKind::Parenthetical => has_name(paras, row),
            _ => false,
        }
    });
    let is_joined = n > 0 && paras[n - 1].kind == para.kind || n > 0 && is_empty(&&paras[n - 1]);
    let is_indented = para.text.starts_with([' ', '\t']);
    match para.kind {
        ParaKind::Section(depth) => depth > 0,
        ParaKind::Action | ParaKind::Character | ParaKind::Centered | ParaKind::Synopsis => true,
        ParaKind::Note | ParaKind::CutText => true,
        ParaKind::SceneHeading => text.starts_with(char::is_alphanumeric),
        ParaKind::Transition => !text.ends_with('<'),
        ParaKind::Lyric => !is_joined && !is_indented,
        ParaKind::Dialogue => {
            let is_parenthetical = text.starts_with('(') && text.ends_with(')');
            is_spoken && !is_joined && !is_parenthetical && !text.starts_with('~') && !is_indented
        }
        ParaKind::Parenthetical => {
            is_spoken && text.starts_with('(') && text.ends_with(')') && !is_indented
        }
        ParaKind::PageBreak | ParaKind::ComicPage | ParaKind::ComicPanel => false,
    }
}

/// Whether a spoken paragraph has a name above it, with nothing between that ends the speech.
fn has_name(paras: &[Paragraph], n: usize) -> bool {
    for para in paras[..n].iter().rev() {
        let is_empty = is_empty(para.kind, &para.text);
        match para.kind {
            ParaKind::Character => return !is_empty,
            ParaKind::Dialogue | ParaKind::Parenthetical | ParaKind::Lyric => {}
            ParaKind::Note | ParaKind::CutText => {}
            ParaKind::Action if is_empty => {}
            _ => return false,
        }
    }
    false
}

/// Finds every paragraph again by the place of its words. One that is not reported has to come back as
/// a paragraph of its own with its kind and text. One that is reported has to be the way it was told.
fn assert_each_is_there(
    before: &[Paragraph],
    after: &[Paragraph],
    reported: &dyn Fn(ParaId) -> Option<(ParaId, ParaKind, ParaKind)>,
    about: &dyn Fn() -> String,
) {
    let mut at = 0;
    let mut row = 0;
    let mut row_start = 0;
    for (n, para) in before.iter().enumerate() {
        let length = words(para).chars().count();
        if length == 0 {
            continue;
        }
        while row_start + words(&after[row]).chars().count() <= at {
            row_start += words(&after[row]).chars().count();
            row += 1;
        }
        let found = &after[row];
        match reported(para.id) {
            None => {
                let joined = before[n + 1..]
                    .iter()
                    .any(|next| reported(next.id).is_some());
                let (got, wanted) = (
                    settled(found.kind, &found.text),
                    settled(para.kind, &para.text),
                );
                // Blank lines of the speech behind it.
                let below = before.get(n + 1);
                let has_blank_below = below.is_some_and(|next| is_empty(next.kind, &next.text));
                let is_same = got == wanted
                    || joined && got.starts_with(&(wanted.clone() + "\n"))
                    || has_blank_below
                        && got.trim_end_matches('\n') == wanted.trim_end_matches('\n');
                assert!(
                    (row_start, found.kind) == (at, para.kind) && is_same,
                    "{para:?} came back as {found:?} and was not reported\n{}",
                    about()
                );
            }
            Some((_, from, to)) => {
                assert_eq!(from, para.kind);
                // A speech under something that became part of the speech joins it.
                let joins = matches!(para.kind, ParaKind::Dialogue | ParaKind::Lyric)
                    && n > 0
                    && reported(before[n - 1].id).is_some();
                assert!(
                    joins || !can_be_said(before, n),
                    "{para:?} did not have to be {to:?}\n{}",
                    about()
                );
                let mut covering = (row, row_start);
                let mut kinds = vec![];
                while covering.1 < at + length {
                    kinds.push(after[covering.0].kind);
                    covering.1 += words(&after[covering.0]).chars().count();
                    covering.0 += 1;
                }
                assert!(
                    // Half a mark alone is not among the words, and may be what is of that kind.
                    kinds.contains(&to) || para.text.contains(['[', ']', '/', '*']),
                    "{para:?} is {kinds:?}, not {to:?}\n{}",
                    about()
                );
                let is_the_same = kinds == [para.kind]
                    && row_start == at
                    && settled(found.kind, &found.text) == settled(para.kind, &para.text);
                assert!(
                    !is_the_same,
                    "{para:?} was reported for nothing\n{}",
                    about()
                );
            }
        }
        at += length;
    }
}

pub fn script(paras: &[(ParaKind, &str)]) -> Snapshot {
    let paras = paras.iter().map(|(kind, text)| Paragraph {
        id: ParaId::random(),
        kind: *kind,
        text: (*text).to_owned(),
    });
    Session::new(paras.collect()).snapshot()
}

/// Writes a new script, checks it, and gives the file.
pub fn writes(paras: &[(ParaKind, &str)]) -> String {
    let written = assert_written(&script(paras), &Source::default());
    String::from_utf8(written.file).unwrap()
}

/// What a new script is stored as where that is not what it is.
pub fn differs(paras: &[(ParaKind, &str)]) -> Vec<(usize, ParaKind)> {
    let script = script(paras);
    let written = assert_written(&script, &Source::default());
    let row = |id| {
        script
            .paragraphs()
            .iter()
            .position(|para| para.id == id)
            .unwrap()
    };
    let differs = written.stored_differently.iter();
    differs.map(|(id, _, to)| (row(*id), *to)).collect()
}

/// The folder with the sample scripts.
pub fn samples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/scripts")
}

/// Every sample script that is text, with its name.
pub fn sample_scripts() -> Vec<(String, String)> {
    fn collect(folder: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect(&path, found);
            } else if path.extension().is_some_and(|end| end == "fountain") {
                found.push(path);
            }
        }
    }
    let mut paths = vec![];
    collect(&samples(), &mut paths);
    // Scripts that may not be published, on the computer of somebody who has them.
    if let Ok(folder) = std::env::var("ECRIT_SCRIPTS") {
        collect(Path::new(&folder), &mut paths);
    }
    paths.sort();
    let texts = paths.into_iter().filter_map(|path| {
        let text = String::from_utf8(std::fs::read(&path).unwrap()).ok()?;
        read(text.as_bytes()).ok()?;
        Some((path.display().to_string(), text))
    });
    texts.collect()
}

/// Pieces that mean something to Fountain, alone or beside each other.
pub const FRAGMENTS: [&str; 72] = [
    "\n",
    "\n",
    "\n",
    "\n",
    "\n\n",
    "\n\n",
    "\n\n",
    "\n\n\n",
    "\r\n",
    "\r\n\r\n",
    "\r",
    " ",
    "  ",
    "   ",
    "\t",
    "INT. HOUSE - DAY",
    "ext. sea",
    "EXT/INT. CAR",
    "INT",
    "I/E ",
    ".",
    "..",
    "BOB",
    "ANNA (V.O.)",
    "bob",
    "23",
    "Hello there.",
    "He leaves",
    "(softly)",
    "(",
    ")",
    "CUT TO:",
    "CUT TO: ",
    "TO:",
    ">",
    "<",
    "> THE END <",
    "><",
    "@",
    "^",
    " ^",
    "!",
    "~",
    "#",
    "##",
    "# Act One",
    "=",
    "==",
    "===",
    "= What happens.",
    "[[",
    "]]",
    "[[a note]]",
    "[",
    "]",
    "/*",
    "*/",
    "/* cut */",
    "/",
    "*",
    "**bold**",
    "Title: ",
    "Author:",
    "FADE IN:",
    ":",
    "漢字",
    "é",
    "\u{a0}",
    "\u{2028}",
    "\0",
    "😀",
    "\u{2060}",
];

/// A file put together from such pieces.
pub fn random_file(random: &mut Random, most: usize) -> String {
    let count = random.below(most) + 1;
    let pieces = (0..count).map(|_| match random.below(40) {
        0 => "\u{feff}",
        1 => "\u{c}",
        2 => "BEAT: {} END_BEAT",
        3 => "\u{b}",
        _ => random.pick(&FRAGMENTS),
    });
    pieces.collect()
}

pub const ALL_KINDS: [ParaKind; 18] = [
    ParaKind::SceneHeading,
    ParaKind::Action,
    ParaKind::Character,
    ParaKind::Dialogue,
    ParaKind::Parenthetical,
    ParaKind::Transition,
    ParaKind::Lyric,
    ParaKind::Centered,
    ParaKind::Section(0),
    ParaKind::Section(1),
    ParaKind::Section(3),
    ParaKind::Section(255),
    ParaKind::Synopsis,
    ParaKind::Note,
    ParaKind::PageBreak,
    ParaKind::CutText,
    ParaKind::ComicPage,
    ParaKind::ComicPanel,
];

/// The value in one of the files with expected results. They hold only lists, objects, strings and
/// `true`, so this is all of JSON that is needed.
#[derive(Debug, PartialEq)]
pub enum Json {
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
    Bare(String),
}

impl Json {
    pub fn parse(text: &str) -> Self {
        let mut letters = text.chars().peekable();
        Self::value(&mut letters)
    }

    pub fn get(&self, name: &str) -> Option<&Self> {
        let Self::Object(fields) = self else {
            panic!("{self:?} has no fields");
        };
        let mut fields = fields.iter();
        fields.find(|(key, _)| key == name).map(|(_, value)| value)
    }

    pub fn list(&self) -> &[Self] {
        let Self::List(items) = self else {
            panic!("{self:?} is not a list");
        };
        items
    }

    pub fn text(&self) -> &str {
        let Self::Text(text) = self else {
            panic!("{self:?} is not text");
        };
        text
    }

    fn value(letters: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Self {
        let is_space = |letter: &char| letter.is_whitespace() || matches!(letter, ',' | ':');
        while letters.next_if(is_space).is_some() {}
        match letters.next().expect("a value") {
            '"' => {
                let mut text = String::new();
                loop {
                    match letters.next().expect("the end of a string") {
                        '"' => return Self::Text(text),
                        '\\' => match letters.next().unwrap() {
                            'n' => text.push('\n'),
                            't' => text.push('\t'),
                            'u' => {
                                let code: String = letters.by_ref().take(4).collect();
                                let code = u32::from_str_radix(&code, 16).unwrap();
                                text.push(char::from_u32(code).unwrap());
                            }
                            other => text.push(other),
                        },
                        letter => text.push(letter),
                    }
                }
            }
            open @ ('[' | '{') => {
                let mut items = vec![];
                loop {
                    while letters.next_if(is_space).is_some() {}
                    if letters
                        .next_if(|letter| matches!(letter, ']' | '}'))
                        .is_some()
                    {
                        break;
                    }
                    items.push(Self::value(letters));
                }
                if open == '[' {
                    return Self::List(items);
                }
                let mut items = items.into_iter();
                let mut fields = vec![];
                while let (Some(Self::Text(key)), Some(value)) = (items.next(), items.next()) {
                    fields.push((key, value));
                }
                Self::Object(fields)
            }
            first => {
                let is_word = |letter: &char| letter.is_alphanumeric();
                let rest = std::iter::from_fn(|| letters.next_if(is_word));
                Self::Bare(std::iter::once(first).chain(rest).collect())
            }
        }
    }
}

pub fn kind_named(name: &str) -> ParaKind {
    match name {
        "scene_heading" => ParaKind::SceneHeading,
        "action" => ParaKind::Action,
        "character" => ParaKind::Character,
        "dialogue" => ParaKind::Dialogue,
        "parenthetical" => ParaKind::Parenthetical,
        "transition" => ParaKind::Transition,
        "lyric" => ParaKind::Lyric,
        "centered" => ParaKind::Centered,
        "synopsis" => ParaKind::Synopsis,
        "note" => ParaKind::Note,
        "page_break" => ParaKind::PageBreak,
        "cut_text" => ParaKind::CutText,
        _ => {
            let depth = name.strip_prefix("section_").expect("a known kind");
            ParaKind::Section(depth.parse().unwrap())
        }
    }
}
