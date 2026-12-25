// SPDX-License-Identifier: GPL-3.0-or-later
//! Random title pages: two people change one, and somebody types in it while they are combined. Every word
//! is there once in the shared page and in what each person adds, so each can be followed.
//!
//! See `edits/many.rs` for the environment variables that make this run longer.
mod common;
mod edits;

use std::collections::{BTreeSet, HashSet};
use std::sync::atomic::AtomicBool;

use common::Random;
use ecrit_core::combine::{Combined, Version, combine, commands};
use ecrit_core::{
    Document, Field, FieldChange, Fields, ParaId, ParaKind, Paragraph, PartId, Place, Selection,
    Session,
};
use edits::many::{for_many, judge};
use edits::triples::run;

const NAMES: [&str; 8] = [
    "Title",
    "Credit",
    "Author",
    "Source",
    "Draft date",
    "Contact",
    "Copyright",
    "Notes",
];

/// Somebody who changes title pages. The words that are written are `w1`, `w2` and so on.
struct Editor<'a> {
    random: Random,
    next: &'a mut u32,
}

impl Editor<'_> {
    fn text(&mut self) -> String {
        let count = self.random.below(5);
        let words = (0..count).map(|_| {
            *self.next += 1;
            let after = *self.random.pick(&[" ", " ", "\n", ", ", " - "]);
            format!("w{}{after}", self.next)
        });
        let text: String = words.collect();
        text.trim_end_matches([' ', '\n', ',', '-']).to_owned()
    }

    fn name(&mut self) -> String {
        let name = *self.random.pick(&NAMES);
        match self.random.below(6) {
            0 => name.to_uppercase(),
            1 => name.to_lowercase(),
            _ => name.to_owned(),
        }
    }

    fn add(&mut self, page: &mut Vec<Field>) {
        let (name, text) = (self.name(), self.text());
        if !page.iter().any(|field| same_name(&field.name, &name)) {
            page.insert(self.random.below(page.len() + 1), Field { name, text });
        }
    }

    fn change(&mut self, page: &mut Vec<Field>) {
        if page.is_empty() {
            return self.add(page);
        }
        let row = self.random.below(page.len());
        match self.random.below(10) {
            0..3 => {
                let mut words: Vec<String> = page[row].text.split(' ').map(str::to_owned).collect();
                let at = self.random.below(words.len());
                words[at] = self.text();
                page[row].text = words.join(" ").trim().to_owned();
            }
            3 => page[row].text += &format!(" {}", self.text()),
            4 => page[row].text = self.text(),
            5 => drop(page.remove(row)),
            6 => {
                let field = page.remove(row);
                page.insert(self.random.below(page.len() + 1), field);
            }
            // What makes no difference.
            7 => page[row].text = page[row].text.replace(' ', "  "),
            8 => page[row].name = page[row].name.to_uppercase(),
            _ => self.add(page),
        }
    }
}

fn same_name(one: &str, other: &str) -> bool {
    one.eq_ignore_ascii_case(other)
}

/// Spaces and line breaks make no difference.
fn squeezed(text: &str) -> String {
    text.split_whitespace().collect()
}

fn words(text: &str) -> HashSet<String> {
    let words = text.split(|letter: char| !letter.is_alphanumeric());
    let words = words.filter(|word| word.starts_with('w') && word[1..].parse::<u32>().is_ok());
    words.map(str::to_owned).collect()
}

fn get<'a>(page: &'a [Field], name: &str) -> Option<&'a Field> {
    page.iter().find(|field| same_name(&field.name, name))
}

fn text_of<'a>(page: &'a [Field], name: &str) -> &'a str {
    get(page, name).map_or("", |field| &field.text)
}

fn script() -> Vec<Paragraph> {
    let lines = [
        (ParaKind::SceneHeading, "INT. HALL - DAY"),
        (ParaKind::Action, "The clock ticks."),
    ];
    let lines = lines.into_iter().zip(1..);
    let lines = lines.map(|((kind, text), id)| Paragraph {
        id: ParaId::from_u128(id),
        kind,
        text: text.to_owned(),
    });
    lines.collect()
}

fn version(page: &[Field]) -> Version {
    Version {
        paras: script(),
        fields: Fields::new(page.to_vec()).unwrap(),
        ids_are_known: true,
        ..Version::default()
    }
}

fn go(shared: Option<&Version>, one: &Version, other: &Version) -> Combined {
    combine(shared, one, other, &AtomicBool::new(false)).unwrap()
}

fn notes(paras: &[Paragraph]) -> impl Iterator<Item = &str> {
    let notes = paras.iter().filter(|para| para.kind == ParaKind::Note);
    notes.map(|note| note.text.as_str())
}

/// The words that a version added or both kept, and that are neither in a field nor in a note.
fn lost(old: &[Field], sides: [&[Field]; 2], result: &[Field], paras: &[Paragraph]) -> Vec<String> {
    let mut there: HashSet<String> = notes(paras).flat_map(words).collect();
    there.extend(result.iter().flat_map(|field| words(&field.text)));
    let mut lost = vec![];
    for name in NAMES {
        let was = words(text_of(old, name));
        let [one, other] = sides.map(|side| words(text_of(side, name)));
        let wanted = one.union(&other);
        let wanted = wanted
            .filter(|word| !was.contains(*word) || one.contains(*word) && other.contains(*word));
        lost.extend(wanted.filter(|word| !there.contains(*word)).cloned());
    }
    lost
}

fn check(seed: u64) -> Vec<&'static str> {
    let mut next = 0;
    let mut editor = Editor {
        random: Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15)),
        next: &mut next,
    };
    let mut old = vec![];
    for _ in 0..editor.random.below(8) {
        editor.add(&mut old);
    }
    let mut sides = [old.clone(), old.clone()];
    for side in &mut sides {
        for _ in 0..editor.random.below(5) {
            editor.change(side);
        }
    }
    let [one, other] = &sides;
    let has_shared = editor.random.below(8) > 0;
    let versions = [&old, one, other].map(|page| version(page));
    let [shared, first, second] = &versions;
    let shared = has_shared.then_some(shared);
    let was = if has_shared { &old[..] } else { &[] };
    let result = go(shared, first, second);
    let page = result.fields.as_slice();
    let show = |name: &str, last: &[Field]| {
        if std::env::var("ECRIT_SHOW").is_ok_and(|shown| shown == name) {
            let pages = [&old[..], one, other, page, last];
            let names = ["shared", "one", "other", "combined", "last"];
            for (name, page) in names.iter().zip(pages) {
                println!("  == {name}");
                let mut lines = page.iter().map(|field| (&field.name, &field.text));
                lines.by_ref().for_each(|line| println!("  {line:?}"));
            }
        }
    };
    let mut failed = vec![];
    if !lost(was, [one, other], page, &result.paras).is_empty() {
        failed.push("lost");
    }
    let mut seen = HashSet::new();
    let texts = page.iter().flat_map(|field| words(&field.text));
    if !{ texts }.all(|word| seen.insert(word)) {
        failed.push("doubled");
    }
    let swapped = go(shared, second, first);
    if swapped.fields != result.fields || swapped.paras != result.paras {
        failed.push("swapped");
    }
    // What one side removed and the other left alone is gone, and nobody else's fields go.
    for name in NAMES {
        let [was, now, there] = [was, one, other].map(|page| get(page, name));
        // Whoever emptied a field has removed it, too.
        let is_left = |field: Option<&Field>| {
            field.is_some_and(|field| {
                let text = squeezed(&field.text);
                text.is_empty() || was.is_some_and(|was| squeezed(&was.text) == text)
            })
        };
        let is_gone = now.is_none() && there.is_none()
            || was.is_some() && now.is_none() && is_left(there)
            || was.is_some() && there.is_none() && is_left(now);
        if is_gone == get(page, name).is_some() {
            show("came back", &[]);
            failed.push("came back");
        }
    }
    // Once more, with the old shared version and with the right one.
    let done = Version {
        paras: result.paras.clone(),
        fields: result.fields.clone(),
        ids_are_known: true,
        ..Version::default()
    };
    let contents = |fields: &Fields| {
        let fields = fields.as_slice().iter();
        let fields = fields.map(|field| (field.name.to_lowercase(), squeezed(&field.text)));
        fields.collect::<BTreeSet<_>>()
    };
    for side in [first, second] {
        let again = go(shared, &done, side);
        if again.paras != result.paras || contents(&again.fields) != contents(&result.fields) {
            show("again", again.fields.as_slice());
            failed.push("again");
        } else if again.fields != result.fields {
            failed.push("again, in another order");
        }
        let again = go(Some(side), &done, side);
        if again.fields != result.fields || again.paras != result.paras {
            failed.push("newer");
        }
        let alone = go(Some(side), side, first);
        if alone.fields != first.fields || alone.paras != first.paras {
            failed.push("alone");
        }
    }

    // Somebody has the first page open, with fields of ours, and types in it.
    let own = [(":name", "Second draft"), (":color", "blue")];
    let own = own.map(|(name, text)| Field {
        name: name.to_owned(),
        text: text.to_owned(),
    });
    let fields = Fields::new([&one[..], &own].concat()).unwrap();
    let draft = Document::new(PartId::random(), script()).with_fields(fields);
    let mut session = Session::of(draft);
    let mut typed = one.clone();
    for _ in 0..editor.random.below(4) {
        editor.change(&mut typed);
    }
    type_into(&mut session, &typed);
    let start = session.snapshot();
    let Ok(changes) = commands(&start, &result) else {
        failed.push("refused");
        return failed;
    };
    if changes.commands.is_empty() {
        return failed;
    }
    if !run(&mut session, changes.commands) {
        failed.push("commands");
        return failed;
    }
    let now = session.snapshot();
    let (ours, page): (Vec<Field>, Vec<Field>) = now
        .fields()
        .as_slice()
        .iter()
        .cloned()
        .partition(Field::is_own);
    let paras = common::plain(now.paragraphs());
    if ours != own {
        failed.push("our own");
    }
    if typed == *one && (page != result.fields.as_slice() || paras != result.paras) {
        failed.push("not the combined page");
    }
    if !lost(one, [&typed, result.fields.as_slice()], &page, &paras).is_empty() {
        failed.push("lost while typing");
    }
    // What was typed stands, unless it was only taken out.
    for field in &typed {
        let text = squeezed(&field.text);
        let is_typed = !text.is_empty() && text != squeezed(text_of(one, &field.name));
        if is_typed && squeezed(text_of(&page, &field.name)) != text {
            failed.push("typed");
        }
    }
    let before = |session: &Session| {
        let now = session.snapshot();
        (now.fields().clone(), common::plain(now.paragraphs()))
    };
    session.undo(1).unwrap();
    if before(&session) != (start.fields().clone(), common::plain(start.paragraphs())) {
        failed.push("undo");
    }
    failed
}

/// Makes the title page of the live script say this, one field after the other.
fn type_into(session: &mut Session, wanted: &[Field]) {
    let names = |session: &Session| -> Vec<Field> {
        let fields = session.document().fields().as_slice().iter();
        fields.filter(|field| !field.is_own()).cloned().collect()
    };
    let set = |session: &mut Session, name: &str, change| {
        let para = session.document().paragraphs()[0].id;
        let draft = session.draft();
        let at = Selection::cursor(Place { para, at: 0 }).within(draft);
        session.set_field(at, draft, name, change, 0).unwrap();
    };
    for field in names(session) {
        if !wanted.iter().any(|other| other.name == field.name) {
            set(session, &field.name, FieldChange::Remove);
        }
    }
    let mut after = None;
    for (row, field) in wanted.iter().enumerate() {
        let now = names(session);
        let text = field.text.clone();
        if now.get(row).is_some_and(|there| there.name == field.name) {
            if now[row].text != text {
                set(session, &field.name, FieldChange::Set(text));
            }
        } else {
            if now.iter().any(|there| there.name == field.name) {
                set(session, &field.name, FieldChange::Remove);
            }
            set(session, &field.name, FieldChange::Add { text, after });
        }
        after = Some(field.name.clone());
    }
}

#[test]
fn every_word_of_a_title_page_is_there() {
    let failures = for_many(500, check);
    // Both moved some of the fields, or put in more spaces.
    judge(&failures, 500, &[("again, in another order", 1.0)]);
}
