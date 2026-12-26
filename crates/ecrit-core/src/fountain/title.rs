// SPDX-License-Identifier: GPL-3.0-or-later
//! The title page of a file as fields, and the fields of a script as a title page.

use std::borrow::Cow;
use std::collections::HashMap;

use super::read::View;
use super::rustwell::parser::scanner::is_blank;
use super::rustwell::parser::{key_name, parse_title, starts_title_page};
use super::spell::JOINER;
use super::write::push;
use crate::fields::{Field, Fields};
use crate::text::without_foreign;

/// The title page of a file, and where it stands there.
#[derive(Clone, Debug, Default)]
pub(super) struct Title {
    pub fields: Fields,
    /// The start of the line of every key, and the field that the key belongs to. A key that comes twice
    /// is one field with the lines of both.
    keys: Vec<(usize, usize)>,
    /// The start of the line below the title page.
    end: usize,
}

/// What stands before the script in a file.
pub(super) struct Top<'a> {
    /// The title page and what is above it. Empty if there is none.
    pub title: Cow<'a, str>,
    /// Blank lines.
    pub space: Cow<'a, str>,
    /// Whether the title page is that of the opened file.
    pub is_as_opened: bool,
}

impl Title {
    /// Reads the title page, if there is one, and tells where the script starts in the view.
    pub fn read(view: &View<'_>) -> (Self, usize) {
        let src: &str = &view.text;
        let (Some(title), start) = parse_title(src) else {
            return (Self::default(), 0);
        };
        let mut found: Vec<(String, Vec<String>)> = vec![];
        let mut rows = HashMap::new();
        let mut keys = Vec::with_capacity(title.entries.len());
        for entry in &title.entries {
            let name = key_name(&src[entry.key.span]);
            let row = *rows.entry(name.to_ascii_lowercase()).or_insert(found.len());
            if row == found.len() {
                found.push((name, vec![]));
            }
            let values = entry.values.iter();
            found[row]
                .1
                .extend(values.map(|value| without_foreign(&src[value.span])));
            let above = src[..entry.key.span.start].rfind('\n');
            keys.push((view.place(above.map_or(0, |end| end + 1)), row));
        }
        let fields = found.into_iter().map(|(name, lines)| Field {
            name,
            text: lines.join("\n"),
        });
        let fields = Fields::new(fields.collect());
        let title = Self {
            fields: fields.expect("a key can be a name, and each is here once"),
            keys,
            end: view.place(start),
        };
        (title, start)
    }

    /// The same title page when no more than this is left for it. An empty paragraph may stand at the end of its last line.
    pub fn within(mut self, top: &str) -> Self {
        self.end = self.end.min(top.len());
        self
    }

    /// Where the title page ends in the file.
    pub fn end(&self) -> usize {
        self.end
    }

    /// The lines of the title page in the file.
    pub fn lines<'a>(&self, file: &'a str) -> &'a str {
        let start = self.keys.first().map_or(self.end, |(start, _)| *start);
        &file[start..self.end]
    }

    /// The top of the file with these fields as its title page. `top` is what stood there before. Every
    /// field that is still the same keeps its bytes.
    pub fn top_with<'a>(&self, top: &'a str, fields: &Fields, line_ending: &str) -> Top<'a> {
        let fields: Vec<&Field> = fields
            .as_slice()
            .iter()
            .filter(|own| !own.is_own())
            .collect();
        let (title, space) = top.split_at(self.end);
        if fields.iter().copied().eq(self.fields.as_slice()) {
            return Top {
                title: Cow::Borrowed(title),
                space: Cow::Borrowed(space),
                is_as_opened: true,
            };
        }
        // What is above the title page, and below it.
        let (above, space) = match self.keys.first() {
            Some((start, _)) => (&top[..*start], space),
            None => top.split_at(top.len() - top.trim_start_matches('\u{feff}').len()),
        };
        if fields.is_empty() {
            return Top {
                title: Cow::Borrowed(""),
                space: Cow::Borrowed(above),
                is_as_opened: false,
            };
        }
        let mut page = Page {
            text: above.to_owned(),
            above: above.len(),
            line_ending,
        };
        self.copy_and_spell(&mut page, title, &fields);
        Top {
            title: Cow::Owned(page.text),
            space: Cow::Borrowed(space),
            is_as_opened: false,
        }
    }

    /// Puts all fields on a page. When a key came twice, its later pieces stay between the same neighbors.
    fn copy_and_spell(&self, page: &mut Page<'_>, title: &str, fields: &[&Field]) {
        let old = self.fields.as_slice();
        let rows = old.iter().enumerate();
        let rows: HashMap<&str, usize> = rows.map(|(row, own)| (own.name.as_str(), row)).collect();
        let mut keys_of = vec![vec![]; old.len()];
        for (n, (_, row)) in self.keys.iter().enumerate() {
            keys_of[*row].push(n);
        }
        let piece = |n: usize| {
            let end = self.keys.get(n + 1).map_or(self.end, |(start, _)| *start);
            &title[self.keys[n].0..end]
        };
        // Pieces of fields that are on the page already, up to where the page has come.
        let mut waits = vec![false; self.keys.len()];
        let mut next = 0;
        for field in fields {
            let row = rows.get(field.name.as_str()).copied();
            let keys = row.map_or(&[][..], |row| &keys_of[row]);
            let is_same = row.is_some_and(|row| old[row] == **field);
            let is_in_order = keys.first().is_some_and(|first| *first >= next);
            if is_in_order {
                (next..keys[0])
                    .filter(|n| waits[*n])
                    .for_each(|n| page.add(piece(n)));
                next = keys[0] + 1;
            }
            match keys {
                [first, later @ ..] if is_same && is_in_order => {
                    page.add(piece(*first));
                    later.iter().for_each(|n| waits[*n] = true);
                }
                _ if is_same => keys.iter().for_each(|n| page.add(piece(*n))),
                _ => page.add(&spell(field, page.line_ending)),
            }
        }
        (next..self.keys.len())
            .filter(|n| waits[*n])
            .for_each(|n| page.add(piece(n)));
    }
}

/// A title page that is being written.
struct Page<'a> {
    text: String,
    /// How much of it stands above the title page.
    above: usize,
    line_ending: &'a str,
}

impl Page<'_> {
    fn add(&mut self, piece: &str) {
        self.end_line();
        let line = piece.split(['\n', '\r']).next().unwrap_or_default();
        if self.text.len() == self.above && !starts_title_page(line) {
            self.text.push(JOINER);
        }
        push(&mut self.text, piece);
    }

    /// The last line of a file may have no ending.
    fn end_line(&mut self) {
        let has_lines = self.text.len() > self.above;
        if has_lines && !self.text.ends_with(['\n', '\r']) {
            self.text.push_str(self.line_ending);
        }
    }
}

/// A field in the plainest way there is.
fn spell(field: &Field, line_ending: &str) -> String {
    let mut text = format!("{}:", field.name);
    if field.text.contains('\n') {
        for line in field.text.split('\n') {
            text.push_str(line_ending);
            text.push_str("    ");
            text.push_str(&held(line));
        }
    } else if !field.text.is_empty() {
        text.push(' ');
        text.push_str(&held(&field.text));
    }
    text.push_str(line_ending);
    text
}

/// A line with a word joiner where blank space, or nothing at all, would be lost.
fn held(line: &str) -> Cow<'_, str> {
    let is_open = line.is_empty() || line.starts_with(is_blank);
    let is_open_below = line.ends_with(is_blank);
    if !is_open && !is_open_below {
        return Cow::Borrowed(line);
    }
    let mut text = String::with_capacity(line.len() + 2 * JOINER.len_utf8());
    text.extend(is_open.then_some(JOINER));
    text.push_str(line);
    text.extend(is_open_below.then_some(JOINER));
    Cow::Owned(text)
}
