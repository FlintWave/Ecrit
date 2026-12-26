// SPDX-License-Identifier: GPL-3.0-or-later
//! Takes in what changed elsewhere.
//!
//! A script file changes behind the app's back: in another program, through a cloud folder, on the
//! writer's other computer. A file has no paragraph IDs, so [`match_paras`] first finds out which
//! paragraph is which. [`combine`] makes one script of two versions and the one that both grew from.
//! [`commands`] turns the live script into it, whatever was typed in the meantime.
//!
//! The two versions are never "here" and "there". What comes out follows from their words alone, so that
//! two computers which combine the same versions get the same script with the same IDs.

mod findings;
mod likeness;
mod lines;
mod matching;
mod merging;
mod moved;
mod names;
mod new_ids;
mod order;
mod plan;
mod script;
mod texts;
mod title;

use std::borrow::Borrow;
use std::cmp::Ordering as Order;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

pub use findings::{By, Finding};
pub use matching::Matches;
pub(crate) use new_ids::made_for;
pub use plan::{Changes, commands};

use crate::fields::Fields;
use crate::fountain::{self, Opened, Reshaped, Source};
use crate::ids::ParaId;
use crate::paragraph::{ParaKind, Paragraph};
use crate::snapshot::Snapshot;
use likeness::Strictness;
use lines::Lines;
use merging::Merging;
use names::NewNames;
use new_ids::Taken;
use title::TitleOf;

/// The work was stopped from outside, and there is no result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The work was stopped.")
    }
}

impl std::error::Error for Stopped {}

/// Asked now and then whether to go on.
#[derive(Clone, Copy, Debug)]
struct Stop<'a>(&'a AtomicBool);

impl Stop<'_> {
    fn check(self) -> Result<(), Stopped> {
        if self.0.load(Ordering::Relaxed) {
            Err(Stopped)
        } else {
            Ok(())
        }
    }
}

/// One version of a script.
#[derive(Clone, Debug, Default)]
pub struct Version {
    /// As they are read from a file. See [`Version::of_script`] for the live script.
    pub paras: Vec<Paragraph>,
    /// The title page. Écrit's own fields among them are not looked at.
    pub fields: Fields,
    /// Only for the live script, and only if its file cannot say everything about it.
    pub live: LiveScript,
    /// Whether the paragraphs have the IDs that the app gave them. Those of a file that was just read say
    /// nothing. IDs are used only if they are known for all versions, because otherwise the two computers
    /// would not know the same, and would not come to the same script.
    pub ids_are_known: bool,
}

/// What the live script was when its version was made, where that is not what its file says.
#[derive(Clone, Debug, Default)]
pub struct LiveScript {
    pub paras: Vec<Paragraph>,
    /// See [`fountain::Saved::reshaped`].
    pub reshaped: Vec<Reshaped>,
}

impl Version {
    /// The live script. It is compared as it would come back from its file, because the other version was
    /// one. The IDs are worth recording beside every file that is written: they are those of the paragraphs
    /// that somebody else will read in it.
    pub fn of_script(script: &Snapshot, source: &Source) -> Self {
        let saved = fountain::as_saved(script, source);
        let paras = script.paragraphs().iter();
        let paras: Vec<Paragraph> = paras.map(|para| para.as_ref().clone()).collect();
        let live = if paras == saved.paras {
            LiveScript::default()
        } else {
            LiveScript {
                paras,
                reshaped: saved.reshaped,
            }
        };
        Self {
            paras: saved.paras,
            fields: saved.fields,
            live,
            ids_are_known: true,
        }
    }

    /// Whether this version is the one to take when two contain the same saves and still differ, because
    /// each was combined on another computer. Both computers come to the same answer.
    pub fn goes_before(&self, other: &Self) -> bool {
        goes_first(&self.paras, &other.paras).is_lt()
    }

    fn title(&self) -> TitleOf<'_> {
        TitleOf {
            fields: &self.fields,
            paras: &self.paras,
        }
    }

    /// A file that was read, about which nothing else is known.
    pub fn of_file(file: &Opened) -> Self {
        Self {
            paras: file.paras.clone(),
            fields: file.fields.clone(),
            live: LiveScript::default(),
            ids_are_known: false,
        }
    }
}

/// One script made of two versions.
#[derive(Clone, Debug)]
pub struct Combined {
    pub paras: Vec<Paragraph>,
    /// The title page.
    pub fields: Fields,
    /// What a person may have to know, in the order of the script. What was removed stands where it was.
    pub findings: Vec<Finding>,
    /// The paragraphs of the first version that was given.
    one: Vec<Paragraph>,
    fields_of_one: Fields,
    live: LiveScript,
    /// For each paragraph, the ID that it has in that version.
    ids_in_one: Vec<Option<ParaId>>,
    /// For paragraphs that are gone, the ID that they had there, by the one that they have in the findings.
    other_ids: HashMap<ParaId, ParaId>,
}

/// Finds out which paragraphs of a script are which paragraphs of an older one, by their words and where
/// they stand. When in doubt a paragraph is taken for a new one.
///
/// Setting `stop` to true ends the work soon after.
pub fn match_paras(
    old: &[impl Borrow<Paragraph>],
    new: &[impl Borrow<Paragraph>],
    stop: &AtomicBool,
) -> Result<Matches, Stopped> {
    matching::find(old, new, &[], Strictness::Usual, Stop(stop))
}

/// Makes one script of two versions. `shared` is the newest version that both contain. Without one nothing
/// is removed, and what stands on only one side is named in the findings.
///
/// It does not matter which version is `one` and which is `other`. Only [`commands`] needs the live script
/// to be `one`. Setting `stop` to true ends the work soon after.
pub fn combine(
    shared: Option<&Version>,
    one: &Version,
    other: &Version,
    stop: &AtomicBool,
) -> Result<Combined, Stopped> {
    let versions = [Some(one), Some(other), shared].into_iter().flatten();
    let ids_are_known = versions.clone().all(|version| version.ids_are_known);
    let paras = |version: &Version, is_shared: bool| {
        // The shared version comes from this computer's history. If its IDs are known they are the ones to
        // keep, however the paragraphs are found.
        if ids_are_known || is_shared && version.ids_are_known {
            with_sound_ids(&version.paras)
        } else {
            new_ids::from_contents(&version.paras)
        }
    };
    let old = shared.map_or_else(Vec::new, |shared| paras(shared, true));
    let mut sides = [paras(one, false), paras(other, false)];
    let titles = title::combine(
        shared.map(Version::title),
        [one.title(), other.title()],
        false,
    );
    let mut combination = combine_paras(
        &old,
        &mut sides,
        How {
            ids_are_known,
            has_shared: shared.is_some(),
            first_stands: false,
        },
        Stop(stop),
    )?;
    let known = combination.paras.iter().chain(sides.iter().flatten());
    let mut taken: Taken = known.map(|para| para.id).collect();
    let (notes, findings) = titles.notes(&combination.paras, &mut taken);
    let about_notes = vec![None; notes.len()];
    combination.rows_in_one.splice(0..0, about_notes);
    combination.paras.splice(0..0, notes);
    combination.findings.splice(0..0, findings);
    let ids_in_one = combination.rows_in_one.iter();
    let ids_in_one = ids_in_one.map(|row| row.map(|row| one.paras[row].id));
    let gone = combination.gone_rows_in_one.iter();
    Ok(Combined {
        ids_in_one: ids_in_one.collect(),
        other_ids: gone.map(|(id, row)| (*id, one.paras[*row].id)).collect(),
        paras: combination.paras,
        fields: titles.fields,
        findings: combination.findings,
        one: one.paras.clone(),
        fields_of_one: one.fields.clone(),
        live: one.live.clone(),
    })
}

/// How two versions are combined.
#[derive(Clone, Copy, Debug)]
struct How {
    ids_are_known: bool,
    has_shared: bool,
    /// Where both changed something the first version stands, and not the one that goes first by its words.
    /// This is for the live script, which has what was typed last.
    first_stands: bool,
}

#[derive(Debug, Default)]
struct Combination {
    paras: Vec<Paragraph>,
    /// The row that each paragraph has in the first version.
    rows_in_one: Vec<Option<usize>>,
    /// The same for paragraphs of the first version that are gone.
    gone_rows_in_one: Vec<(ParaId, usize)>,
    findings: Vec<Finding>,
}

fn combine_paras(
    old: &[Paragraph],
    sides: &mut [Vec<Paragraph>; 2],
    how: How,
    stop: Stop<'_>,
) -> Result<Combination, Stopped> {
    let mut is_swapped = !how.first_stands && goes_first(&sides[0], &sides[1]).is_gt();
    if is_swapped {
        sides.swap(0, 1);
    }
    let mut lines = Lines::find(old, [&sides[0], &sides[1]], how, stop)?;
    let mut one_name = OneName::find(old, sides, &lines, how.has_shared);
    if !how.first_stands && one_name.was_chosen_by_second(&sides[1]) {
        sides.swap(0, 1);
        lines.swap_sides();
        is_swapped = !is_swapped;
        one_name = OneName::find(old, sides, &lines, how.has_shared);
    }
    one_name.put_into_second(&mut sides[1], &lines.of[1]);

    // If one side has all that is new on the other, the two were combined before, and what was chosen then
    // stays. If both do, nothing is new, and the one with fewer lines is the later one.
    if !how.first_stands {
        let merging = Merging::new(old, [&sides[0], &sides[1]], &lines, how);
        let has_all = [0, 1].map(|side| merging.has_all_of_other(side));
        let count = |side: usize| {
            lines
                .all
                .iter()
                .filter(|line| line.at[side].is_some())
                .count()
        };
        if has_all[1] && (!has_all[0] || count(1) < count(0)) {
            sides.swap(0, 1);
            lines.swap_sides();
            is_swapped = !is_swapped;
        }
    }

    let sides = [&sides[0][..], &sides[1][..]];
    let mut merging = Merging::new(old, sides, &lines, how);
    let order = order::put_in_order(old, sides, &lines);
    merging.decide(&order, stop)?;
    // If only one side changed something, nothing can be missing. Where all that is new on both is a line such
    // as "CUT TO:", that does not tell which one is later. Then no equal line may be missing.
    let have_both_changed = !sides.iter().any(|side| lines::is_unchanged(old, side));
    if have_both_changed && !merging.has_enough_of_other() {
        merging.put_back_equal_lines();
    }
    let is_later =
        !how.first_stands && order.first_knows_all_moves && merging.is_first_side_later();
    if have_both_changed && !is_later {
        merging.put_back_equal_lines();
    }
    stop.check()?;
    let mut script = if is_later {
        merging.first_side()
    } else {
        merging.finish(&order)
    };
    one_name.add_note(&mut script, &merging);
    let one = usize::from(is_swapped);
    let findings = findings::find(&merging, &order, &script, how.has_shared, one);
    let gone = lines.all.iter().enumerate();
    let gone = gone.filter(|(line, _)| merging.stands[*line].is_none());
    let gone = gone.filter_map(|(line, at)| Some((merging.id(line), at.at[one]?)));
    Ok(Combination {
        gone_rows_in_one: gone.collect(),
        rows_in_one: script
            .iter()
            .map(|out| lines.all[out.line?].at[one])
            .collect(),
        paras: script.into_iter().map(|out| out.para).collect(),
        findings,
    })
}

/// Which of two versions goes first, by their words alone: the longer one, and then the alphabet decides.
fn goes_first(one: &[Paragraph], other: &[Paragraph]) -> Order {
    let size = |paras: &[Paragraph]| paras.iter().map(|para| para.text.len()).sum::<usize>();
    let by_size = size(other).cmp(&size(one));
    by_size.then(one.len().cmp(&other.len())).then_with(|| {
        let paras = one.iter().zip(other);
        let differing = paras.map(|(one, other)| {
            let by_text = one.text.cmp(&other.text);
            by_text.then_with(|| new_ids::number_of(one.kind).cmp(&new_ids::number_of(other.kind)))
        });
        let mut differing = differing.filter(|order| order.is_ne());
        // Two scripts may say the same with other IDs. That decides last.
        let ids = |paras: &[Paragraph]| paras.iter().map(|para| para.id).collect::<Vec<_>>();
        let by_ids = || ids(one).cmp(&ids(other));
        differing.next().unwrap_or_else(by_ids)
    })
}

/// IDs from outside may be damaged. One that comes twice stays with the first paragraph.
fn with_sound_ids(paras: &[Paragraph]) -> Vec<Paragraph> {
    let mut taken = Taken::default();
    let paras = paras.iter().map(|para| Paragraph {
        id: taken.give(para.id),
        ..para.clone()
    });
    paras.collect()
}

/// A character that has another name on each side: the name of the first side goes everywhere, and one note
/// says so. Otherwise every line with the name would be there twice.
#[derive(Debug, Default)]
struct OneName {
    /// The names of the second side, and those of the first.
    names: NewNames,
    /// The line where the second side has its name first.
    line: Option<usize>,
}

impl OneName {
    fn find(
        old: &[Paragraph],
        sides: &[Vec<Paragraph>; 2],
        lines: &Lines,
        has_shared: bool,
    ) -> Self {
        let names = if has_shared {
            let find = |side: usize| {
                let both = lines
                    .all
                    .iter()
                    .filter_map(|line| line.old.zip(line.at[side]));
                NewNames::find(old, both.map(|(row, at)| (&old[row], &sides[side][at])))
            };
            let (first, second) = (find(0), find(1));
            let both = second.iter().filter_map(|(old, second)| {
                let first = first.get(old).filter(|first| *first != second)?;
                Some((second.to_owned(), first.to_owned()))
            });
            both.collect()
        } else {
            let both = lines
                .all
                .iter()
                .filter_map(|line| line.at[1].zip(line.at[0]));
            let both = both.map(|(second, first)| (&sides[1][second], &sides[0][first]));
            NewNames::find(&sides[1], both)
        };
        Self { names, line: None }
    }

    /// What the note says.
    fn text(&self, is_second_chosen: bool) -> String {
        let names = self.names.iter().map(|(second, first)| {
            let (gone, chosen) = if is_second_chosen {
                (first, second)
            } else {
                (second, first)
            };
            format!("{gone} for {chosen}")
        });
        let mut names: Vec<String> = names.collect();
        names.sort_unstable();
        names.join(", ")
    }

    /// Whether the two were combined before, and the second side has the name that was chosen then.
    fn was_chosen_by_second(&self, second: &[Paragraph]) -> bool {
        let text = self.text(true);
        !self.names.is_empty()
            && second.iter().any(|para| {
                let note = para.text.strip_prefix(likeness::OTHER_VERSION);
                para.kind == ParaKind::Note && note == Some(&text)
            })
    }

    fn put_into_second(&mut self, second: &mut [Paragraph], lines: &[usize]) {
        if self.names.is_empty() {
            return;
        }
        for (para, line) in second.iter_mut().zip(lines) {
            let text = self.names.put_into(&para.text).into_owned();
            if para.kind != ParaKind::Note && text != para.text {
                self.line = self.line.or(Some(*line));
                para.text = text;
            }
        }
    }

    fn add_note(&self, script: &mut Vec<merging::Out>, merging: &Merging<'_>) {
        if let Some(line) = self.line {
            merging.add_note_behind(script, line, &self.text(false));
        }
    }
}
