// SPDX-License-Identifier: GPL-3.0-or-later
//! Makes up scripts of any length that repeat what real ones repeat: names, headings and short lines.
//! What they say makes no sense.

use ecrit_core::ParaKind;

use crate::common::Random;

const THINGS: &str = "lamp door kettle harbor rope window letter engine blanket radio gull ladder coat \
    bucket mirror ticket bridge candle drawer envelope fence garden hammer island jacket key lantern map \
    needle oar piano quilt railing sail table umbrella valley whistle anchor bottle clock desk elevator \
    feather glove hallway iron jar knife lock moon newspaper office photograph queue roof stairs tide \
    tower uncle voice wall yard zipper cellar storm sister pocket road snow bread fire fish glass";
const DEEDS: &str = "turns opens holds drops finds lifts watches counts folds breaks follows leaves throws \
    pulls ties burns carries hides cuts fills knocks paints reads shakes steals wakes hears builds loses \
    answers borrows chases dries empties forgets guards";
const QUALITIES: &str = "old wet narrow silent broken yellow heavy cold empty crooked bright rusty patient \
    tired hollow loud thin foreign sudden dusty familiar gentle strange careful angry";
const WAYS: &str = "slowly twice again somewhere almost never quietly outside downstairs tonight anyway \
    together backwards suddenly carefully once";
const SMALL: &str = "the a his her and with from under behind without into every that this one no";
const NAMES: [&str; 9] = [
    "MARA",
    "TOM",
    "INES VARGA",
    "OLD FISHERMAN",
    "BRAM",
    "THE BOY",
    "NURSE",
    "JONAS",
    "CLERK",
];
const PLACES: [&str; 8] = [
    "LIGHTHOUSE",
    "KITCHEN",
    "HARBOR",
    "TRAM DEPOT",
    "MARA'S ROOM",
    "ROAD",
    "HOSPITAL",
    "BOAT",
];
const TIMES: [&str; 4] = ["DAY", "NIGHT", "MORNING", "LATER"];
const REPLIES: [&str; 12] = [
    "Yes.",
    "No.",
    "What?",
    "I don't know.",
    "Go on.",
    "Again?",
    "Nothing.",
    "Sit down.",
    "Why not?",
    "Never.",
    "All right.",
    "Listen.",
];

struct Words(Vec<&'static str>);

impl Words {
    fn new(words: &'static str) -> Self {
        Self(words.split_whitespace().collect())
    }
}

/// A script with this many scenes.
pub fn made_script(scenes: usize, random: &mut Random) -> Vec<(ParaKind, String)> {
    let words = [THINGS, DEEDS, QUALITIES, WAYS, SMALL].map(Words::new);
    let mut script = vec![];
    for _ in 0..scenes {
        let inside = random.pick(&["INT.", "EXT."]);
        let heading = format!(
            "{inside} {} - {}",
            random.pick(&PLACES),
            random.pick(&TIMES)
        );
        script.push((ParaKind::SceneHeading, heading));
        for _ in 0..random.between(2, 14) {
            if random.percent(40) {
                let count = random.between(1, 4);
                script.push((ParaKind::Action, sentences(count, &words, random)));
                continue;
            }
            script.push((ParaKind::Character, (*random.pick(&NAMES)).to_owned()));
            if random.percent(8) {
                let way = random.pick(&words[3].0);
                script.push((ParaKind::Parenthetical, format!("({way})")));
            }
            let speech = if random.percent(25) {
                (*random.pick(&REPLIES)).to_owned()
            } else {
                let count = random.between(1, 3);
                sentences(count, &words, random)
            };
            script.push((ParaKind::Dialogue, speech));
        }
        if random.percent(20) {
            script.push((ParaKind::Transition, "CUT TO:".to_owned()));
        }
        if random.percent(10) {
            script.push((ParaKind::Action, String::new()));
        }
    }
    script
}

fn sentences(count: usize, words: &[Words; 5], random: &mut Random) -> String {
    let mut text = String::new();
    for _ in 0..count {
        let mut sentence = String::new();
        for n in 0..random.between(3, 14) {
            let kind = [4, 0, 1, 4, 2, 0, 3][n % 7];
            let kind = if random.percent(20) {
                random.below(4)
            } else {
                kind
            };
            let word = random.pick(&words[kind].0);
            sentence += if n > 0 { " " } else { "" };
            sentence += word;
        }
        let (first, rest) = sentence.split_at(1);
        text += if text.is_empty() { "" } else { " " };
        text += &(first.to_uppercase() + rest + *random.pick(&[".", ".", ".", "?", "!"]));
    }
    text
}
