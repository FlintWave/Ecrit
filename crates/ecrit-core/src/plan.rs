// SPDX-License-Identifier: GPL-3.0-or-later
//! The titles of drafts and plan documents, and making and deleting plan documents.
//!
//! All of it is in fields with ordinary names, so each of these is a step of undo. A plan document that was deleted
//! is still in the project with the mark [`DELETED`], and undo takes the mark away again.

use crate::command::{Command, Origin, Refusal};
use crate::document::{Document, DocumentKind};
use crate::fields::{Field, FieldChange, Fields};
use crate::ids::PartId;
use crate::paragraph::{Place, Selection, Spot};
use crate::project::Project;
use crate::session::{Outcome, Session};

/// The title, as in the title page of a script.
pub const TITLE: &str = "Title";
/// A plan document with this field is not shown. Its text means nothing.
pub const DELETED: &str = "Deleted";
/// Where a plan document stands among the others: a whole number, the smallest one first.
pub const PLACE: &str = "Place";

impl Document {
    /// Empty when there is none.
    pub fn title(&self) -> &str {
        self.fields().get(TITLE).unwrap_or_default()
    }

    /// Whether it is a plan document that was deleted.
    pub fn is_deleted(&self) -> bool {
        self.kind() == DocumentKind::Plan && self.fields().get(DELETED).is_some()
    }

    fn place(&self) -> Option<u64> {
        self.fields().get(PLACE)?.parse().ok()
    }
}

impl Project {
    /// The plan documents that were not deleted, in their order. The latest one is the last.
    pub fn plan(&self) -> Vec<&Document> {
        let mut plan: Vec<&Document> = self.all_of_plan().filter(|own| !own.is_deleted()).collect();
        // One that says nothing about its place comes after all others.
        plan.sort_by_key(|own| (own.place().is_none(), own.place(), own.part()));
        plan
    }

    fn all_of_plan(&self) -> impl Iterator<Item = &Document> {
        let documents = self.documents();
        documents.filter(|own| own.kind() == DocumentKind::Plan)
    }

    fn plan_document(&self, part: PartId) -> Result<&Document, Refusal> {
        let document = self.to_write(part)?;
        let is_plan = document.kind() == DocumentKind::Plan;
        is_plan.then_some(document).ok_or(Refusal::NoPlan)
    }
}

impl Session {
    /// Gives a draft or a plan document another title. Letters that are typed one after another make up one step, as
    /// in a paragraph.
    ///
    /// A script without a title gets it at the top of its title page. If the title was all there was on the title
    /// page, an empty one takes the page away with it. Otherwise its line stays where it is, for the next title.
    pub fn set_title(
        &mut self,
        before: Spot,
        part: PartId,
        text: String,
        origin: Origin,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        let document = self.project().to_write(part)?;
        let fields = document.fields();
        let is_alone = document.kind() == DocumentKind::Plan
            || fields.as_slice().iter().filter(|own| !own.is_own()).count() == 1;
        let change = match fields.get(TITLE) {
            None if text.is_empty() => return Err(Refusal::Nothing),
            None => FieldChange::Add { text, after: None },
            Some(_) if text.is_empty() && is_alone => FieldChange::Remove,
            Some(_) => FieldChange::Set(text),
        };
        self.change_field(before, part, TITLE, change, origin, now_ms)
    }

    /// Makes an empty plan document below the others. The new one is in the notices.
    ///
    /// Adding a part is no step, because parts are never taken away again. So it is added as one that was deleted,
    /// and bringing it back is the step. Undo makes it a deleted one again.
    pub fn add_plan_document(&mut self, before: Spot, now_ms: u64) -> Result<Outcome, Refusal> {
        let last = self
            .project()
            .all_of_plan()
            .filter_map(Document::place)
            .max();
        let place = last.map_or(1, |last| last.saturating_add(1));
        let field = |name: &str, text: String| Field {
            name: name.to_owned(),
            text,
        };
        let fields = vec![
            field(PLACE, place.to_string()),
            field(DELETED, String::new()),
        ];
        let document = Document::new_plan(PartId::random(), vec![]);
        let part = document.part();
        let paras = document.paragraphs().iter();
        let add = Command::AddPart {
            part,
            kind: DocumentKind::Plan,
            fields: Fields::new(fields)?,
            paras: paras.map(|para| (**para).clone()).collect(),
            copied_from: None,
        };
        let added = self.run(vec![add], Origin::Menu, now_ms, before, before)?;
        let show = Command::SetField {
            part,
            name: DELETED.to_owned(),
            change: FieldChange::Remove,
        };
        let start = Place {
            para: document.paragraphs()[0].id,
            at: 0,
        };
        let after = Selection::cursor(start).within(part);
        let shown = self.run(vec![show], Origin::Menu, now_ms, before, after)?;
        Ok(Outcome {
            notices: [added.notices, shown.notices].concat(),
            ..shown
        })
    }

    /// Deletes a plan document. It keeps all its words, and undo brings it back.
    pub fn delete_plan_document(
        &mut self,
        before: Spot,
        part: PartId,
        now_ms: u64,
    ) -> Result<Outcome, Refusal> {
        if self.project().plan_document(part)?.is_deleted() {
            return Err(Refusal::Nothing);
        }
        let change = FieldChange::Add {
            text: String::new(),
            after: None,
        };
        self.change_field(before, part, DELETED, change, Origin::Menu, now_ms)
    }
}

/// The name of a step that changes nothing but fields.
pub(crate) fn label<'a>(
    is_draft: bool,
    commands: impl Iterator<Item = &'a Command> + Clone,
) -> &'static str {
    let all = |test: fn(&str, &FieldChange) -> bool| {
        commands.clone().all(|command| match command {
            Command::SetField { name, change, .. } => test(name, change),
            _ => false,
        })
    };
    let is_title = all(|name, _| name.eq_ignore_ascii_case(TITLE));
    if is_draft {
        return if is_title {
            "Change Title"
        } else {
            "Change Title Page"
        };
    }
    if is_title {
        "Rename Document"
    } else if all(|name, change| name == DELETED && matches!(change, FieldChange::Remove)) {
        "New Document"
    } else if all(|name, change| name == DELETED && matches!(change, FieldChange::Add { .. })) {
        "Delete Document"
    } else {
        "Change Details"
    }
}
