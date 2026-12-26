// SPDX-License-Identifier: GPL-3.0-or-later
//! Helpers shared by the tests. Each test program uses only some of them.
#![allow(dead_code)]

pub mod model;

use std::collections::HashSet;
use std::sync::Arc;

use ecrit_core::{
    Command, Document, Field, FieldChange, Fields, Notice, Origin, Outcome, ParaId, ParaKind,
    Paragraph, PartId, PartNotice, Place, Project, Refusal, Selection, Session, Spot,
};

pub const DRAFT: PartId = PartId::from_u128(0xd);

/// A paragraph ID that is easy to recognize in a failure message.
pub fn id(number: u128) -> ParaId {
    ParaId::from_u128(number)
}

pub fn para(number: u128, kind: ParaKind, text: &str) -> Paragraph {
    Paragraph {
        id: id(number),
        kind,
        text: text.to_owned(),
    }
}

pub fn place(number: u128, at: usize) -> Place {
    Place {
        para: id(number),
        at,
    }
}

pub fn field(name: &str, text: &str) -> Field {
    Field {
        name: name.to_owned(),
        text: text.to_owned(),
    }
}

pub fn fields(fields: &[(&str, &str)]) -> Fields {
    let fields = fields.iter().map(|(name, text)| field(name, text));
    Fields::new(fields.collect()).unwrap()
}

pub fn cursor(number: u128, at: usize) -> Selection {
    Selection::cursor(place(number, at))
}

/// Four short paragraphs. The third holds an emoji, an accent built from two code points and a flag.
pub fn small_script() -> Vec<Paragraph> {
    vec![
        para(1, ParaKind::SceneHeading, "INT. LIGHTHOUSE - NIGHT"),
        para(2, ParaKind::Character, "MARA"),
        para(3, ParaKind::Dialogue, "a😀e\u{301}🇨🇦z"),
        para(4, ParaKind::Action, "Rain."),
    ]
}

/// A script of `count` paragraphs with the mix and lengths of a screenplay.
pub fn long_script(count: usize) -> Vec<Paragraph> {
    (0..count)
        .map(|n| {
            let (kind, text) = match n % 5 {
                0 => (ParaKind::SceneHeading, "INT. LIGHTHOUSE - NIGHT"),
                1 => (
                    ParaKind::Action,
                    "The lamp turns. Mara counts the seconds between flashes, lips moving, one hand flat against the cold glass.",
                ),
                2 => (ParaKind::Character, "MARA"),
                3 => (ParaKind::Dialogue, "Nine. It was always nine. Who’s been up here?"),
                _ => (ParaKind::Action, "Nobody answers."),
            };
            para(n as u128 + 1, kind, text)
        })
        .collect()
}

pub fn plain(paras: &[Arc<Paragraph>]) -> Vec<Paragraph> {
    paras.iter().map(|p| p.as_ref().clone()).collect()
}

fn wide(letters: &[char]) -> usize {
    letters
        .iter()
        .filter(|letter| letter.len_utf16() == 2)
        .count()
}

/// A copy of the script and its fields that learns of changes only from notices. It is written without any
/// of the core's own code, as the page will be.
#[derive(Clone, Debug, PartialEq)]
pub struct Mirror(pub Vec<Paragraph>, pub Vec<Field>);

/// The notices of an edit that changed one part and no other.
pub fn about(part: PartId, notices: &[PartNotice]) -> Vec<Notice> {
    let notices = notices.iter().map(|notice| match notice {
        PartNotice::Changed { part: own, notice } if *own == part => notice.clone(),
        other => panic!("{other:?} is not about {part}"),
    });
    notices.collect()
}

/// What is selected after an edit in one document.
pub fn selection_of(outcome: &Outcome) -> Selection {
    outcome.selection.unwrap().selection
}

impl Mirror {
    pub fn of(document: &Document) -> Self {
        let fields = document.fields().as_slice().to_vec();
        Self(plain(document.paragraphs()), fields)
    }

    /// A copy of all that undo can change. It leaves Écrit's own fields alone.
    pub fn without_own(document: &Document) -> Self {
        let mut copy = Self::of(document);
        copy.1.retain(|field| !field.is_own());
        copy
    }

    pub fn follow(&mut self, notices: &[Notice]) {
        for notice in notices {
            self.follow_one(notice);
        }
    }

    fn row(&self, id: ParaId) -> usize {
        let rows: Vec<usize> = (0..self.0.len()).filter(|&n| self.0[n].id == id).collect();
        assert_eq!(rows.len(), 1, "{id} must be in the copy exactly once");
        rows[0]
    }

    fn row_after(&self, after: Option<ParaId>) -> usize {
        after.map_or(0, |id| self.row(id) + 1)
    }

    fn take(&mut self, ids: &[ParaId]) -> Vec<Paragraph> {
        ids.iter()
            .map(|&id| {
                let row = self.row(id);
                self.0.remove(row)
            })
            .collect()
    }

    fn field_row(&self, name: &str) -> usize {
        let named = |&n: &usize| self.1[n].name == name;
        let rows: Vec<usize> = (0..self.1.len()).filter(named).collect();
        assert_eq!(rows.len(), 1, "{name} must be in the copy exactly once");
        rows[0]
    }

    fn follow_one(&mut self, notice: &Notice) {
        match notice {
            Notice::TextInserted {
                para,
                at,
                wide_before,
                text,
            } => {
                let row = self.row(*para);
                let mut letters: Vec<char> = self.0[row].text.chars().collect();
                assert_eq!(*wide_before, wide(&letters[..*at]));
                letters.splice(at..at, text.chars());
                self.0[row].text = letters.into_iter().collect();
            }
            Notice::TextDeleted {
                para,
                start,
                end,
                wide_before,
                wide_inside,
            } => {
                let row = self.row(*para);
                let mut letters: Vec<char> = self.0[row].text.chars().collect();
                assert_eq!(*wide_before, wide(&letters[..*start]));
                assert_eq!(*wide_inside, wide(&letters[*start..*end]));
                letters.drain(start..end);
                self.0[row].text = letters.into_iter().collect();
            }
            Notice::Split {
                para,
                at,
                wide_before,
                new,
                kind,
            } => {
                let row = self.row(*para);
                let letters: Vec<char> = self.0[row].text.chars().collect();
                assert_eq!(*wide_before, wide(&letters[..*at]));
                self.0[row].text = letters[..*at].iter().collect();
                let new = Paragraph {
                    id: *new,
                    kind: *kind,
                    text: letters[*at..].iter().collect(),
                };
                self.0.insert(row + 1, new);
            }
            Notice::Joined {
                first,
                at,
                wide_before,
                second,
            } => {
                let row = self.row(*first);
                let letters: Vec<char> = self.0[row].text.chars().collect();
                assert_eq!((letters.len(), wide(&letters)), (*at, *wide_before));
                assert_eq!(self.0[row + 1].id, *second);
                let second = self.0.remove(row + 1);
                self.0[row].text.push_str(&second.text);
            }
            Notice::KindChanged { para, kind } => {
                let row = self.row(*para);
                self.0[row].kind = *kind;
            }
            Notice::ParasInserted { after, paras } => {
                let row = self.row_after(*after);
                self.0.splice(row..row, paras.iter().cloned());
            }
            Notice::ParasDeleted { ids } => {
                self.take(ids);
            }
            Notice::ParasMoved { ids, after } => {
                let moved = self.take(ids);
                let row = self.row_after(*after);
                self.0.splice(row..row, moved);
            }
            Notice::FieldSet { name, change } => match change {
                FieldChange::Set(text) => {
                    let row = self.field_row(name);
                    self.1[row].text = text.clone();
                }
                FieldChange::Add { text, after } => {
                    let row = after.as_ref().map_or(0, |name| {
                        let named = |own: &Field| own.name.eq_ignore_ascii_case(name);
                        1 + self.1.iter().position(named).unwrap()
                    });
                    self.1.insert(row, field(name, text));
                }
                FieldChange::Remove => {
                    let row = self.field_row(name);
                    self.1.remove(row);
                }
            },
        }
    }
}

/// How many times more than usual, for long series by hand.
pub fn times() -> u64 {
    let times = std::env::var("ECRIT_TIMES").ok();
    times.and_then(|times| times.parse().ok()).unwrap_or(1)
}

/// SplitMix64: small, repeatable random numbers.
pub struct Random(pub u64);

impl Random {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number from 0 up to but not including `limit`.
    pub fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    pub fn one_in(&mut self, times: usize) -> bool {
        self.below(times) == 0
    }

    pub fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }
}

/// Pieces of text that are easy to cut in the wrong place.
pub const PIECES: [&str; 14] = [
    "a",
    "b ",
    "Rain",
    ". ",
    "?\u{201d} ",
    "\n",
    "\t",
    "é",
    "e\u{301}",
    "😀",
    "🇨🇦",
    "👩\u{200d}🚀",
    "漢字",
    "",
];

pub const KINDS: [ParaKind; 8] = [
    ParaKind::Action,
    ParaKind::Dialogue,
    ParaKind::Character,
    ParaKind::SceneHeading,
    ParaKind::Section(1),
    ParaKind::Section(2),
    ParaKind::PageBreak,
    ParaKind::Note,
];

/// Names of fields, those of title pages and others.
pub const NAMES: [&str; 8] = [
    "Title",
    "Credit",
    "Author",
    "Draft date",
    "Contact",
    "Shooting place",
    "漢字",
    ":name",
];

/// Raw numbers that become a command once there is a document to aim it at. Most of the commands
/// fit the document. About one in ten is refused.
#[derive(Clone, Debug)]
pub struct Op {
    pub what: usize,
    pub a: usize,
    pub b: usize,
    pub c: usize,
    pub id: u128,
}

impl Op {
    pub fn random(random: &mut Random) -> Self {
        Self {
            what: random.below(1 << 16),
            a: random.below(1 << 16),
            b: random.below(1 << 16),
            c: random.below(1 << 16),
            id: u128::from(random.next()) << 64 | u128::from(random.next()),
        }
    }

    pub fn text(&self) -> String {
        [self.b, self.c, self.what / 16]
            .iter()
            .take(self.b % 3 + 1)
            .map(|n| PIECES[n / 7 % PIECES.len()])
            .collect()
    }

    pub fn kind(&self) -> ParaKind {
        KINDS[self.c % KINDS.len()]
    }

    /// A place that exists.
    pub fn place(&self, document: &Document, row: usize, at: usize) -> Place {
        let para = &document.paragraphs()[row % document.paragraphs().len()];
        Place {
            para: para.id,
            at: at % (para.text.chars().count() + 1),
        }
    }

    pub fn command(&self, document: &Document) -> Command {
        let draft = document.part();
        let paras = document.paragraphs();
        let row = self.a % paras.len();
        let run = 1 + self.b % 3;
        let ids: Vec<ParaId> = paras[row..].iter().take(run).map(|p| p.id).collect();
        let other = self.c % (paras.len() + 1);
        let after = other.checked_sub(1).map(|row| paras[row].id);
        let at = self.place(document, row, self.b);
        match self.what % 18 {
            0..=3 => Command::InsertText {
                part: draft,
                at,
                text: self.text(),
            },
            4 | 5 => {
                let to = self.place(document, row, self.c);
                Command::DeleteText {
                    part: draft,
                    para: at.para,
                    start: at.at.min(to.at),
                    end: at.at.max(to.at),
                }
            }
            6 | 7 => Command::Split {
                part: draft,
                at,
                new_id: ParaId::from_u128(self.id),
                new_kind: self.kind(),
            },
            8 | 9 => Command::Join {
                part: draft,
                first: at.para,
                second: paras[(row + 1) % paras.len()].id,
            },
            10 => Command::ChangeKind {
                part: draft,
                para: at.para,
                kind: self.kind(),
            },
            11 => Command::InsertParas {
                part: draft,
                after,
                paras: (0..run as u128)
                    .map(|n| Paragraph {
                        id: ParaId::from_u128(self.id.wrapping_add(n)),
                        kind: self.kind(),
                        text: self.text(),
                    })
                    .collect(),
            },
            12 => Command::DeleteParas { part: draft, ids },
            13 | 14 => Command::MoveParas {
                part: draft,
                ids,
                after,
            },
            15 | 16 => self.field_command(draft, document.fields()),
            _ => self.wrong_command(document, at, ids),
        }
    }

    /// Sets, adds or removes a field. About one in eight is refused.
    pub fn field_command(&self, part: PartId, fields: &Fields) -> Command {
        let there = fields.as_slice();
        let of_those = |n: usize| {
            there
                .get(n % there.len().max(1))
                .map(|own| own.name.clone())
        };
        let any = NAMES[self.a % NAMES.len()].to_owned();
        let bad = ["", "a:b", "a\nb", " a", "a\u{2028}"][self.c % 5].to_owned();
        let text = if (self.what / 18).is_multiple_of(16) {
            "a\rb".to_owned()
        } else {
            self.text()
        };
        let add = |after| FieldChange::Add {
            text: text.clone(),
            after,
        };
        let (name, change) = match self.b % 16 {
            0..=5 => (of_those(self.c), FieldChange::Set(text.clone())),
            6..=8 => (of_those(self.c), FieldChange::Remove),
            // Its neighbor may be the field itself, which is not there yet.
            9 => (None, add(Some(any.clone()))),
            10 => (None, FieldChange::Remove),
            11 => (Some(bad), add(None)),
            _ => {
                let row = self.c % (there.len() + 1);
                (None, add(row.checked_sub(1).and_then(of_those)))
            }
        };
        Command::SetField {
            part,
            name: name.unwrap_or(any),
            change,
        }
    }

    /// A command for some part of a project, or one that adds a part.
    pub fn project_command(&self, project: &Project) -> Command {
        let documents: Vec<&Document> = project.documents().collect();
        let n = (self.id >> 8) as usize;
        let some = documents.get(n % documents.len().max(1));
        match (self.id as usize % 16, some) {
            (0, _) | (_, None) => self.add_part(project, some.copied()),
            (1, _) => self.field_command(project.part(), project.fields()),
            // It has no paragraphs, so most of these are refused.
            (2, _) => self.command(&Document::new(project.part(), small_script())),
            (_, Some(document)) => self.command(document),
        }
    }

    fn add_part(&self, project: &Project, from: Option<&Document>) -> Command {
        let plan = Document::new_plan(project.part(), vec![para(self.id, self.kind(), "Plan")]);
        let from = from.filter(|_| !self.a.is_multiple_of(3));
        let mut copied_from = from.map(Document::part);
        let from = from.unwrap_or(&plan);
        let mut part = PartId::from_u128(self.id.rotate_left(17));
        let mut paras = plain(from.paragraphs());
        match self.c % 24 {
            0 => part = project.part(),
            1 => part = from.part(),
            2 => copied_from = Some(project.part()),
            3 => copied_from = Some(part),
            4 => paras.clear(),
            5 => paras.push(paras[0].clone()),
            6 => paras[0].text.push('\r'),
            _ => {}
        }
        Command::AddPart {
            part,
            kind: from.kind(),
            fields: from.fields().clone(),
            paras,
            copied_from,
        }
    }

    /// A command that has to be refused.
    fn wrong_command(&self, document: &Document, at: Place, mut ids: Vec<ParaId>) -> Command {
        let draft = document.part();
        let unknown = ParaId::from_u128(self.id);
        match self.c % 7 {
            0 => Command::InsertText {
                part: draft,
                at: Place {
                    at: usize::MAX - self.b,
                    ..at
                },
                text: "lost".to_owned(),
            },
            1 => Command::DeleteText {
                part: draft,
                para: at.para,
                start: at.at,
                end: at.at + 1_000_000,
            },
            2 => Command::Split {
                part: draft,
                at,
                new_id: ids[0],
                new_kind: ParaKind::Action,
            },
            3 => Command::Join {
                part: draft,
                first: at.para,
                second: at.para,
            },
            4 => {
                ids.push(unknown);
                Command::DeleteParas { part: draft, ids }
            }
            5 => {
                ids.push(ids[0]);
                Command::MoveParas {
                    part: draft,
                    ids,
                    after: None,
                }
            }
            _ => Command::ChangeKind {
                part: PartId::from_u128(self.id),
                para: at.para,
                kind: ParaKind::Lyric,
            },
        }
    }
}

/// The command that adds a document to a project just as it is.
pub fn add_part(document: &Document, copied_from: Option<PartId>) -> Command {
    Command::AddPart {
        part: document.part(),
        kind: document.kind(),
        fields: document.fields().clone(),
        paras: plain(document.paragraphs()),
        copied_from,
    }
}

pub const PROJECT: PartId = PartId::from_u128(0xecc);

/// A copy of a project that learns of changes only from notices. The project itself comes first, and the
/// others in the order in which they were added.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectMirror(pub Vec<(PartId, Mirror)>);

impl ProjectMirror {
    pub fn of(project: &Project) -> Self {
        let itself = Mirror(vec![], project.fields().as_slice().to_vec());
        let documents = project.documents().map(|own| (own.part(), Mirror::of(own)));
        Self(
            [(project.part(), itself)]
                .into_iter()
                .chain(documents)
                .collect(),
        )
    }

    pub fn follow(&mut self, notices: &[PartNotice]) {
        for notice in notices {
            match notice {
                PartNotice::Changed { part, notice } => {
                    let own = self.0.iter_mut().find(|(id, _)| id == part);
                    own.unwrap().1.follow_one(notice);
                }
                PartNotice::Added { part, .. } => {
                    assert!(self.0.iter().all(|(id, _)| *id != part.part()));
                    let copy = Mirror::of(&Document::from_snapshot(part));
                    self.0.push((part.part(), copy));
                }
            }
        }
    }

    #[track_caller]
    pub fn assert_is(&self, project: &Project) {
        let mut ours = self.clone();
        ours.0[1..].sort_by_key(|(id, _)| *id);
        assert_eq!(ours, Self::of(project));
    }
}

/// The promises every document keeps: at least one paragraph, and no ID twice.
pub fn assert_sound(document: &Document) {
    let paras = document.paragraphs();
    let ids: HashSet<ParaId> = paras.iter().map(|p| p.id).collect();
    assert!(!paras.is_empty(), "a script must keep one paragraph");
    assert_eq!(ids.len(), paras.len(), "two paragraphs share an ID");
}

/// Someone at the keyboard: a session, a clock, a cursor and a copy that follows the notices.
pub struct Writer {
    pub session: Session,
    pub now: u64,
    pub selection: Selection,
    pub mirror: Mirror,
}

impl Writer {
    /// Starts with the cursor at the end of the script.
    pub fn new(paras: Vec<Paragraph>) -> Self {
        Self::of(Session::new(paras))
    }

    pub fn of(session: Session) -> Self {
        let mirror = Mirror::of(session.document());
        let last = mirror.0.last().unwrap();
        let end = Place {
            para: last.id,
            at: last.text.chars().count(),
        };
        Self {
            session,
            now: 1_000_000,
            selection: Selection::cursor(end),
            mirror,
        }
    }

    pub fn script(&self) -> Vec<Paragraph> {
        plain(self.session.document().paragraphs())
    }

    /// The text of every paragraph.
    pub fn texts(&self) -> Vec<String> {
        self.script().into_iter().map(|p| p.text).collect()
    }

    /// Checks everything an outcome promises.
    pub fn take(&mut self, result: Result<Outcome, Refusal>) -> Result<Outcome, Refusal> {
        if let Ok(outcome) = &result {
            assert_eq!(outcome.version, self.session.version());
            let record = self.session.records().last().unwrap();
            assert_eq!(outcome.version, record.base + record.commands.len() as u64);
            assert_eq!(outcome.notices.len(), record.commands.len());
            assert_eq!(outcome.selection, Some(record.after));
            assert_eq!((record.open, record.rest), (self.session.draft(), 0));
            let notices = about(self.session.draft(), &outcome.notices);
            self.mirror.follow(&notices);
            self.session.project().check(record.after).unwrap();
            self.selection = selection_of(outcome);
        }
        assert_eq!(self.mirror, Mirror::of(self.session.document()));
        assert_sound(self.session.document());
        result
    }

    /// What is selected, with the draft that it is in.
    pub fn spot(&self) -> Spot {
        self.selection.within(self.session.draft())
    }

    /// Replaces what is selected, as a key press or a paste does.
    pub fn put(&mut self, text: &str, origin: Origin) -> Result<Outcome, Refusal> {
        let Selection { anchor, cursor } = self.selection;
        let result = self
            .session
            .replace_range(anchor, cursor, text, origin, self.now);
        self.take(result)
    }

    /// Types one letter after another, a tenth of a second apart.
    pub fn types(&mut self, text: &str) {
        for letter in text.chars() {
            self.now += 100;
            self.put(&letter.to_string(), Origin::Typing).unwrap();
        }
    }

    /// Presses Backspace inside a paragraph.
    pub fn erases(&mut self, times: usize) {
        for _ in 0..times {
            self.now += 100;
            let end = self.selection.cursor;
            let start = Place {
                at: end.at - 1,
                ..end
            };
            let result = self.session.replace_range_from(
                self.spot(),
                start,
                end,
                "",
                Origin::Typing,
                self.now,
            );
            self.take(result).unwrap();
        }
    }

    /// Clicks somewhere else, or selects something.
    pub fn moves_to(&mut self, selection: Selection) {
        self.selection = selection;
        self.session.end_step();
    }

    pub fn runs(&mut self, commands: Vec<Command>, after: Selection) -> Result<Outcome, Refusal> {
        let before = self.spot();
        let after = after.within(before.part);
        let result = self
            .session
            .run(commands, Origin::Menu, self.now, before, after);
        self.take(result)
    }

    pub fn undo(&mut self) -> Result<Outcome, Refusal> {
        let result = self.session.undo(self.now);
        self.take(result)
    }

    pub fn redo(&mut self) -> Result<Outcome, Refusal> {
        let result = self.session.redo(self.now);
        self.take(result)
    }

    pub fn sets_field(&mut self, name: &str, change: FieldChange) -> Result<Outcome, Refusal> {
        let before = self.spot();
        let result = self
            .session
            .set_field(before, before.part, name, change, self.now);
        self.take(result)
    }

    /// Does one random thing that writers do, which may be refused.
    pub fn anything(&mut self, random: &mut Random) -> Result<Outcome, Refusal> {
        const ORIGINS: [Origin; 5] = [
            Origin::Typing,
            Origin::Paste,
            Origin::Drop,
            Origin::InputMethod,
            Origin::Menu,
        ];
        let most = if random.one_in(20) { 5_000 } else { 200 };
        self.now += random.below(most) as u64;
        let op = Op::random(random);
        let place = |document: &Document, row, at| op.place(document, row, at);
        if random.one_in(12) {
            let cursor = place(self.session.document(), op.a, op.b);
            let anchor = place(self.session.document(), op.a + op.b % 3, op.c);
            let anchor = if random.one_in(2) { anchor } else { cursor };
            self.moves_to(Selection { anchor, cursor });
        }
        let end = self.selection.cursor;
        match random.below(20) {
            0..=9 => self.put(random.pick(&PIECES), Origin::Typing),
            10..=12 if end.at > 0 && self.selection.anchor == end => {
                self.erases(1);
                self.now += 1;
                self.put("e", Origin::Typing)
            }
            10..=12 => self.put("", Origin::Typing),
            13 => {
                let text = [op.text(), "\n".to_owned(), op.text()].concat();
                self.put(&text, *random.pick(&ORIGINS))
            }
            14 if random.one_in(2) => {
                let to = place(self.session.document(), op.c, op.b);
                let Selection { anchor, cursor } = self.selection;
                let before = self.spot();
                let result = self
                    .session
                    .move_range(before, anchor, cursor, to, self.now);
                self.take(result)
            }
            15 if random.one_in(3) => {
                let mut paras = vec![];
                for n in 0..random.below(4) {
                    let script = self.session.document().paragraphs();
                    // Often one of the script, as when a copy is pasted.
                    let copied = script[random.below(script.len())].id;
                    let new = ParaId::from_u128(op.id.wrapping_add(n as u128));
                    paras.push(Paragraph {
                        id: if random.one_in(2) { copied } else { new },
                        kind: *random.pick(&KINDS),
                        text: random.pick(&PIECES).to_string(),
                    });
                }
                let Selection { anchor, cursor } = self.selection;
                let before = self.spot();
                let result = self.session.insert_paras(
                    before,
                    anchor,
                    cursor,
                    paras,
                    Origin::Paste,
                    self.now,
                );
                self.take(result)
            }
            15 if random.one_in(3) => {
                let result = self.session.split(self.spot(), end, op.kind(), self.now);
                self.take(result)
            }
            15 if random.one_in(6) => {
                let paras = self.session.document().paragraphs();
                let (first, last) = (&paras[0], &paras[paras.len() - 1]);
                let anchor = Place {
                    para: first.id,
                    at: 0,
                };
                let cursor = Place {
                    para: last.id,
                    at: last.text.chars().count(),
                };
                self.moves_to(Selection { anchor, cursor });
                self.put("", Origin::Typing)
            }
            16 if random.one_in(3) => {
                let document = self.session.document();
                let command = op.field_command(document.part(), document.fields());
                let Command::SetField { name, change, .. } = command else {
                    unreachable!("a field command");
                };
                self.sets_field(&name, change)
            }
            _ => {
                let commands = vec![op.command(self.session.document())];
                let mut trial = self.session.document().clone();
                let after = match trial.apply_all(&commands) {
                    Ok(_) => Selection {
                        anchor: place(&trial, op.b, op.c),
                        cursor: place(&trial, op.c, op.a),
                    },
                    Err(_) => self.selection,
                };
                let origin = *random.pick(&ORIGINS);
                let before = self.spot();
                let after = after.within(before.part);
                let result = self.session.run(commands, origin, self.now, before, after);
                self.take(result)
            }
        }
    }
}
