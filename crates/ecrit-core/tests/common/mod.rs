// SPDX-License-Identifier: GPL-3.0-or-later
//! Helpers shared by the tests. Each test program uses only some of them.
#![allow(dead_code)]

use std::collections::HashSet;
use std::sync::Arc;

use ecrit_core::{
    Command, Document, Notice, Origin, Outcome, ParaId, ParaKind, Paragraph, PartId, Place,
    Refusal, Selection, Session,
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

/// A copy of the script that learns of changes only from notices. It is written without any of the
/// core's own code, as the page will be.
#[derive(Clone, Debug, PartialEq)]
pub struct Mirror(pub Vec<Paragraph>);

impl Mirror {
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
            } => {
                let row = self.row(*para);
                let letters: Vec<char> = self.0[row].text.chars().collect();
                assert_eq!(*wide_before, wide(&letters[..*at]));
                let tail: String = letters[*at..].iter().collect();
                assert_eq!(new.text, tail, "the notice must carry the text that moved");
                self.0[row].text = letters[..*at].iter().collect();
                self.0.insert(row + 1, new.clone());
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
        }
    }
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
        match self.what % 16 {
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
            _ => self.wrong_command(document, at, ids),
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
        let session = Session::new(paras);
        let paras = plain(session.document().paragraphs());
        let last = paras.last().unwrap();
        let end = Place {
            para: last.id,
            at: last.text.chars().count(),
        };
        Self {
            session,
            now: 1_000_000,
            selection: Selection::cursor(end),
            mirror: Mirror(paras),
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
            assert_eq!(outcome.selection, record.after);
            self.mirror.follow(&outcome.notices);
            self.session
                .document()
                .check(outcome.selection.anchor)
                .unwrap();
            self.session
                .document()
                .check(outcome.selection.cursor)
                .unwrap();
            self.selection = outcome.selection;
        }
        assert_eq!(self.mirror.0, self.script());
        assert_sound(self.session.document());
        result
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
                self.selection,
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
        let before = self.selection;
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
                let before = self.selection;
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
                let before = self.selection;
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
                let result = self.session.split(self.selection, end, op.kind(), self.now);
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
                let before = self.selection;
                let result = self.session.run(commands, origin, self.now, before, after);
                self.take(result)
            }
        }
    }
}
