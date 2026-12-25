// SPDX-License-Identifier: GPL-3.0-or-later
//! The names of kinds and origins, as Python sees them or as the history stores them. Stored histories
//! are read for good, so a name that is here stays.

use std::borrow::Cow;

use crate::command::Origin;
use crate::document::DocumentKind;
use crate::paragraph::ParaKind;

const KINDS: [(ParaKind, &str); 14] = [
    (ParaKind::SceneHeading, "scene_heading"),
    (ParaKind::Action, "action"),
    (ParaKind::Character, "character"),
    (ParaKind::Dialogue, "dialogue"),
    (ParaKind::Parenthetical, "parenthetical"),
    (ParaKind::Transition, "transition"),
    (ParaKind::Lyric, "lyric"),
    (ParaKind::Centered, "centered"),
    (ParaKind::Synopsis, "synopsis"),
    (ParaKind::Note, "note"),
    (ParaKind::PageBreak, "page_break"),
    (ParaKind::CutText, "cut_text"),
    (ParaKind::ComicPage, "comic_page"),
    (ParaKind::ComicPanel, "comic_panel"),
];

const ORIGINS: [(Origin, &str); 12] = [
    (Origin::Typing, "typing"),
    (Origin::Paste, "paste"),
    (Origin::Drop, "drop"),
    (Origin::InputMethod, "input_method"),
    (Origin::Menu, "menu"),
    (Origin::StoryMap, "story_map"),
    (Origin::OutsideFile, "outside_file"),
    (Origin::Restore, "restore"),
    (Origin::Dictation, "dictation"),
    (Origin::CoWriter, "co_writer"),
    (Origin::Undo, "undo"),
    (Origin::Redo, "redo"),
];

impl ParaKind {
    /// Sections carry their depth in the name, as in `section_2`.
    pub fn name(self) -> Cow<'static, str> {
        if let Self::Section(depth) = self {
            return Cow::Owned(format!("section_{depth}"));
        }
        let known = KINDS.iter().find(|(known, _)| *known == self);
        Cow::Borrowed(known.expect("every kind but sections is in the table").1)
    }

    pub fn from_name(name: &str) -> Option<Self> {
        if let Some((kind, _)) = KINDS.iter().find(|(_, known)| *known == name) {
            return Some(*kind);
        }
        let kind = Self::Section(name.strip_prefix("section_")?.parse().ok()?);
        // Each kind has one name, so "section_02" and "section_+2" are not names.
        (kind.name() == name).then_some(kind)
    }
}

impl DocumentKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Plan => "plan",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let mut all = [Self::Draft, Self::Plan].into_iter();
        all.find(|kind| kind.name() == name)
    }
}

impl Origin {
    pub fn name(self) -> &'static str {
        let known = ORIGINS.iter().find(|(known, _)| *known == self);
        known.expect("every origin is in the table").1
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let known = ORIGINS.iter().find(|(_, known)| *known == name);
        known.map(|(origin, _)| *origin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A kind that is missing in the table would only be found when someone uses it.
    #[test]
    fn every_kind_and_origin_has_its_name() {
        let kind = |kind: ParaKind| match kind {
            ParaKind::SceneHeading => "scene_heading",
            ParaKind::Action => "action",
            ParaKind::Character => "character",
            ParaKind::Dialogue => "dialogue",
            ParaKind::Parenthetical => "parenthetical",
            ParaKind::Transition => "transition",
            ParaKind::Lyric => "lyric",
            ParaKind::Centered => "centered",
            ParaKind::Section(_) => "section_7",
            ParaKind::Synopsis => "synopsis",
            ParaKind::Note => "note",
            ParaKind::PageBreak => "page_break",
            ParaKind::CutText => "cut_text",
            ParaKind::ComicPage => "comic_page",
            ParaKind::ComicPanel => "comic_panel",
        };
        let all = KINDS.iter().map(|(kind, _)| *kind);
        for known in all.chain([ParaKind::Section(7)]) {
            assert_eq!(known.name(), kind(known));
            assert_eq!(ParaKind::from_name(kind(known)), Some(known));
        }
        for depth in 0..=255 {
            let kind = ParaKind::Section(depth);
            assert_eq!(ParaKind::from_name(&kind.name()), Some(kind));
        }
        for name in [
            "",
            "Action",
            "section",
            "section_",
            "section_256",
            "section_01",
            "section_+1",
        ] {
            assert_eq!(ParaKind::from_name(name), None);
        }
        let origin = |origin: Origin| match origin {
            Origin::Typing => "typing",
            Origin::Paste => "paste",
            Origin::Drop => "drop",
            Origin::InputMethod => "input_method",
            Origin::Menu => "menu",
            Origin::StoryMap => "story_map",
            Origin::OutsideFile => "outside_file",
            Origin::Restore => "restore",
            Origin::Dictation => "dictation",
            Origin::CoWriter => "co_writer",
            Origin::Undo => "undo",
            Origin::Redo => "redo",
        };
        for (known, _) in ORIGINS {
            assert_eq!(known.name(), origin(known));
            assert_eq!(Origin::from_name(origin(known)), Some(known));
        }
        assert_eq!(Origin::from_name("Typing"), None);
        for (kind, name) in [(DocumentKind::Draft, "draft"), (DocumentKind::Plan, "plan")] {
            assert_eq!(kind.name(), name);
            assert_eq!(DocumentKind::from_name(name), Some(kind));
        }
        assert_eq!(DocumentKind::from_name("project"), None);
    }
}
