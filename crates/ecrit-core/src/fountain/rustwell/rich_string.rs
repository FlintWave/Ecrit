// SPDX-License-Identifier: GPL-3.0-or-later
//! Stands in for the text with bold, italic and underline of `rustwell`. In Écrit the marks for those
//! are part of the words, so this is the text as it is written.

#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct RichString(String);

impl RichString {
    pub fn to_plain_string(&self) -> String {
        self.0.clone()
    }

    pub fn join<'a>(parts: impl IntoIterator<Item = &'a Self>, separator: &str) -> Self {
        let parts: Vec<&str> = parts.into_iter().map(|part| part.0.as_str()).collect();
        Self(parts.join(separator))
    }
}

impl<T: AsRef<str>> From<T> for RichString {
    fn from(text: T) -> Self {
        Self(text.as_ref().to_owned())
    }
}
