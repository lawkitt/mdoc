//! Random steps in up to three letters of one Project, and what must hold
//! after each one, whoever is named how. A short run goes with the other
//! tests. Any of `MDOC_WALK_COUNT` sequences (1,000), from `MDOC_WALK_SEED`
//! (0), `MDOC_WALK_JOBS` at a time (4), makes a long one, which plays every
//! known case too; `MDOC_WALK_RULE` checks one rule alone.
//! What it finds it prints shortened, as a script to play again
//! (`MDOC_WALK_SCRIPT`) and to pin: fixed, in `waiting.rs`; in [`KNOWN`]
//! while its issue is open.
use super::{
    play::{self, Cut, Letters, Undone, mentions},
    *,
};
use crate::document_session::snapshot::{Mention, MentionState};
use crate::{
    document_session::vault::WrittenOutRemedy,
    vault::{Readiness, SharedFrom},
};
use mdoc_pii::names::{NameView, Names};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    sync::atomic::{AtomicU64, Ordering},
};

#[cfg(test)]
mod probes;

/// Letters that share names, each with the words a scan or a user may take.
const LETTERS: [(&str, &[&str]); 18] = [
    (
        "Mr Ann Lee met Bob. Lee paid.",
        &["Mr Ann Lee", "Ann Lee", "Lee", "Bob", "Ann"],
    ),
    (
        "Ann Lee wrote. Lee paid Bob. Ann Lee left.",
        &["Ann Lee", "Lee", "Bob", "Ann"],
    ),
    ("Lee Kim ran. Lee sat.", &["Lee Kim", "Lee", "Kim"]),
    (
        "Bob Penrow met Alex. Penrow left. Bob sat.",
        &["Bob", "Bob Penrow", "Penrow", "Alex"],
    ),
    (
        "Alex met Bob. Alex Lee left. Alex sat.",
        &["Alex", "Bob", "Alex Lee", "Lee"],
    ),
    (
        "Mr Ann Lee came. Mr Ann Lee ran. Alex sat.",
        &["Mr Ann Lee", "Ann Lee", "Lee", "Alex"],
    ),
    (
        "Анна Петрова и Пётр. Петрова тут.",
        &["Анна Петрова", "Анна", "Петрова", "Пётр"],
    ),
    (
        "Анна Петрова писала. Анны Петровой нет.",
        &["Анна Петрова", "Анны Петровой", "Петровой", "Анна"],
    ),
    (
        "Dee met 12 Harbour Street, Leeds.",
        &["Dee", "12 Harbour Street, Leeds", "Leeds"],
    ),
    (
        "Dee paid 12 Harbour Street, Leeds today.",
        &["Dee", "12 Harbour Street, Leeds", "Leeds"],
    ),
    (
        "Elm Row LLP paid Dee. Elm sat.",
        &["Elm Row LLP", "Elm", "Dee"],
    ),
    // In capitals, as a heading or a signature has them.
    (
        "ANN LEE met BOB. LEE paid Bob.",
        &["ANN LEE", "LEE", "BOB", "Bob", "ANN"],
    ),
    // A surname inside somebody else's full name, which is asked about.
    (
        "Maya Hart came. Ms Hart sat. Her son, Daniel Hart, left.",
        &["Maya Hart", "Maya Hart", "Hart", "Daniel Hart"],
    ),
    (
        "Maya Hart ran. Rob Hart sat. Her son, Daniel Hart, met Ms Hart.",
        &["Maya Hart", "Rob Hart", "Hart", "Daniel Hart"],
    ),
    (
        "Анна Петрова тут. Госпожа Петрова там. Её сын, Даниил Петров, ушёл.",
        &["Анна Петрова", "Анна Петрова", "Петрова", "Петров"],
    ),
    // Formatting, a wrapped line and a footnote label around a name (#2024,
    // #1912).
    (
        "Dee met **12 Harbour Street**, Leeds.",
        &["Dee", "**12 Harbour Street**, Leeds", "Leeds"],
    ),
    (
        "Mr Ann\nLee met *Ann* Lee. Lee paid.",
        &["Ann\nLee", "*Ann* Lee", "Lee", "Ann"],
    ),
    (
        "Elm Row LLP paid Dee.[^Elm] Elm sat.",
        &["Elm Row LLP", "Elm", "Dee"],
    ),
];
/// The first names of those [`LETTERS`] never name in full to a scan.
const OTHERS: [&str; 2] = ["Daniel ", "Даниил "];
const TITLES: [&str; 2] = ["Mr", "Ms"];

/// A step by which the user decides whose the words are that it names.
const DECIDES: [&str; 19] = [
    "mark",
    "new",
    "same",
    "same-all",
    "merge",
    "rename",
    "rename-one",
    "keep",
    "keep-one",
    "not",
    "not-one",
    "fix",
    "list-rename",
    "list-merge",
    "unmerge",
    "org",
    "org-one",
    "answer-same",
    "answer-other",
];

/// Sequences that still panic, each with what its panic says, as another in
/// one is no known find, and its open issue.
const KNOWN_PANICS: [(&str, &str, u32); 0] = [];

/// Sequences that still break a rule, each with it and its open issue. One
/// the short run meets passes as the same steps alone, never by its rule.
const KNOWN: [(&str, &str, u32); 15] = [
    // One person's two wordings, and only one follows the rename.
    (
        "A: early-filed Ann Lee|Lee = Ann Lee wrote. Lee paid Bob. Ann Lee left. \
         / B: doc Lee Kim ran. Lee sat. / B: scan Lee|Kim|Lee Kim / B: type person 1 \
         / B: rename Lee|C1",
        "nobody joins or splits unasked",
        2078,
    ),
    (
        "A: early Bob|Bob = Alex met Bob. Alex Lee left. Alex sat. / A: back / A: keep Bob \
         / A: forget Bob / A: undo / A: redo",
        "Undo then Redo changes nothing",
        2007,
    ),
    (
        "A: early Lee|Alex Lee = Alex met Bob. Alex Lee left. Alex sat. \
         / B: draft Alex Lee|Alex = Alex met Bob. Alex Lee left. Alex sat. \
         / A: back / B: back / B: hand / B: reply 0",
        "a reply restores the name every exit carried",
        2031,
    ),
    // Whether a Not a name lets out a word of a name another letter holds
    // is the maintainer's to say.
    (
        "A: early-filed Петрова|Анна = Анна Петрова и Пётр. Петрова тут. \
         / B: early-filed Анна|Анна Петрова = Анна Петрова и Пётр. Петрова тут. \
         / A: not Анна / A: connector",
        "an exit sends no word the user did not mark",
        1099,
    ),
    // A name filed beside someone who holds one of its case forms leaves
    // that form with them, unlinked (`keep_forms_apart`); the walk counts
    // the form's exits for them, and the reply reads the right person.
    (
        "A: early Анна Петрова|Петровой = Анна Петрова писала. Анны Петровой нет. \
         / B: doc Анна Петрова и Пётр. Петрова тут. / B: scan Анна|Пётр|Анна Петрова \
         / A: back / A: hand / A: reply-project 2",
        "a reply restores no one where its exits disagree",
        2007,
    ),
    (
        "A: doc Lee Kim ran. Lee sat. / A: scan Lee Kim / A: all / A: keep-one Lee Kim \
         / A: forget Lee Kim / A: undo / A: redo",
        "Undo then Redo changes nothing",
        2007,
    ),
    (
        "A: doc Анна Петрова писала. Анны Петровой нет. / A: scan Анна Петрова|Петровой \
         / A: forget Анна Петрова / A: reopen",
        "nobody joins or splits unasked",
        2007,
    ),
    (
        "A: doc Ann Lee wrote. Lee paid Bob. Ann Lee left. \
         / C: doc Mr Ann Lee met Bob. Lee paid. / C: scan Ann / A: scan Lee|Ann Lee|Lee \
         / A: all / A: fix Ann Lee|Ann",
        "an alias restores its own words",
        2007,
    ),
    (
        "A: doc Анна Петрова писала. Анны Петровой нет. \
         / B: doc Анна Петрова писала. Анны Петровой нет. \
         / A: scan Анна Петрова|Анна|Анны Петровой / B: scan Анна Петрова \
         / A: fix Анна Петрова|Анна / B: reopen",
        "nobody joins or splits unasked",
        2007,
    ),
    (
        "A: doc Mr Ann Lee came. Mr Ann Lee ran. Alex sat. \
         / B: doc Mr Ann Lee met Bob. Lee paid. / B: scan Lee|Mr Ann Lee|Ann Lee \
         / B: mark Lee / A: scan Lee|Mr Ann Lee / A: fix Mr Ann Lee#1|Lee / B: all",
        "nobody joins or splits unasked",
        2007,
    ),
    (
        "A: doc Bob Penrow met Alex. Penrow left. Bob sat. / A: scan Bob Penrow|Bob \
         / A: new Bob Penrow / A: forget Bob Penrow / A: all",
        "an alias restores its own words",
        2007,
    ),
    (
        "B: doc Анна Петрова писала. Анны Петровой нет. / B: mark Анна Петрова \
         / B: forget Анна Петрова / B: scan Анна Петрова|Анна Петрова|Анна Петрова / B: all",
        "an alias restores its own words",
        2007,
    ),
    // A lone word of a name another letter knows is counted, and no step
    // proposes it.
    (
        "A: doc Mr Ann Lee met Bob. Lee paid. / B: doc Ann Lee wrote. Lee paid Bob. Ann Lee left. \
         / A: scan Ann|Mr Ann Lee|Mr Ann Lee / B: scan Lee|Lee / B: all / B: copy",
        "a refusal names its remedy",
        2017,
    ),
    // A Not a name inside a known wording excuses only itself; no review
    // proposes the wording over it.
    (
        "A: doc Bob Penrow met Alex. Penrow left. Bob sat. / A: scan Penrow|Bob Penrow \
         / A: fix Bob Penrow|Penrow / A: scan Bob Penrow|Bob / A: not Bob / A: copy",
        "a refusal names its remedy",
        2017,
    ),
    // The one New alias leaves to itself still reads the other's words.
    (
        "A: doc Dee met 12 Harbour Street, Leeds. / A: scan Dee / A: all / A: scan Leeds \
         / A: same Dee|Leeds / A: new Leeds / A: move",
        "an alias restores its own words",
        2089,
    ),
];

/// Sequences that broke a rule once, each with the issue that fixed it:
/// each part plays its share, and each must break none now.
const FIXED: [(&str, u32); 33] = [
    // Undo put a mark its step had lifted where the step's own edits had
    // moved it: the letter no longer opened, or the next read panicked.
    (
        "A: doc Elm Row LLP paid Dee. Elm sat. / A: scan Elm Row LLP|Dee / A: all / A: scan Elm \
         / A: not Elm / A: fix Elm Row LLP|Elm / A: undo",
        2028,
    ),
    (
        "A: doc Анна Петрова и Пётр. Петрова тут. / A: scan Анна Петрова|Петрова \
         / A: keep-one Петрова / A: all / A: not Петрова / A: undo",
        2030,
    ),
    // A kept name lost its category when its letter moved, and its surname
    // was then no person's.
    (
        "A: draft Alex Lee|Alex = Alex met Bob. Alex Lee left. Alex sat. \
         / C: doc Mr Ann Lee met Bob. Lee paid. / C: scan Bob / C: all / A: keep Alex Lee \
         / A: back / C: connector",
        1998,
    ),
    (
        "A: doc Ms Ann Lee wrote. Bob left. / C: doc Mr Kim met Dee. Lee paid. / C: scan Kim|Dee \
         / C: all / C: move / A: scan Ms Ann Lee|Bob / A: keep Ms Ann Lee / A: unfile \
         / A: fix Ms Ann Lee|Ann Lee / A: move / C: connector",
        1998,
    ),
    // An alias a letter only said was read as whoever had it in another
    // letter, or in its own once it named them.
    (
        "A: doc Ann Lee wrote. Lee paid Bob. Ann Lee left. / A: scan Bob / A: all / A: copy \
         / B: doc Lee Kim ran. Lee sat. / B: type person 1 / B: hand / B: reply 0",
        1962,
    ),
    (
        "A: doc Bob Penrow met Alex. Penrow left. Bob sat. / A: scan Alex / A: all \
         / B: doc Alex met Bob. Alex Lee left. Alex sat. / B: type PERSON_1 / B: hand \
         / B: scan Alex / B: all / B: hand / B: reply 2",
        1962,
    ),
    // A forgotten name's wording replaced in part blocks (#2001).
    (
        "A: doc Dee paid 12 Harbour Street, Leeds today. / B: doc Dee met 12 Harbour Street, Leeds. \
         / A: scan Leeds / A: all / B: scan 12 Harbour Street, Leeds|Dee / B: forget Leeds \
         / A: all / A: copy",
        1961,
    ),
    (
        "A: doc Ann Lee wrote. Lee paid Bob. Ann Lee left. / B: doc Mr Ann Lee met Bob. Lee paid. \
         / B: move / B: scan Ann Lee|Bob / B: all / A: scan Ann Lee|Bob / A: all / A: copy \
         / A: move / A: copy / A: reply 2",
        1961,
    ),
    (
        "A: doc Ann Lee wrote. Lee paid Bob. Ann Lee left. / B: doc Mr Ann Lee met Bob. Lee paid. \
         / A: unfile / A: scan Ann Lee|Bob / A: all / A: copy / B: scan Ann Lee|Bob / B: all \
         / B: copy / A: back / B: reply 2",
        1961,
    ),
    (
        "A: doc Mr Ann Lee met Bob. Lee paid. / A: scan Mr Ann Lee|Ann / A: hand \
         / A: replace-one Mr Ann Lee / A: reply 1",
        1961,
    ),
    (
        "A: doc Alex met Bob. Alex Lee left. Alex sat. / A: scan Lee|Alex|Lee / A: hand \
         / A: replace Lee / A: reply-project 1",
        1961,
    ),
    (
        "A: doc Alex met Bob. Alex Lee left. Alex sat. / A: scan Bob / A: hand / A: all \
         / A: reply 1",
        1961,
    ),
    (
        "A: doc Dee met 12 Harbour Street, Leeds. / B: doc Dee paid 12 Harbour Street, Leeds today. \
         / A: scan Leeds / B: scan 12 Harbour Street, Leeds / A: all / B: all / A: copy",
        2001,
    ),
    (
        "A: doc Elm Row LLP paid Dee. Elm sat. / B: doc Elm Row LLP paid Dee. Elm sat. \
         / A: scan Elm|Dee / A: all / B: scan Elm|Elm Row LLP / B: all / A: copy",
        2001,
    ),
    (
        "A: doc Mr Ann Lee met Bob. Lee paid. / A: scan Ann|Bob / A: all / A: mark Lee \
         / A: undo / A: copy",
        1990,
    ),
    (
        "A: doc Mr Ann Lee met Bob. Lee paid. \
         / B: doc Mr Ann Lee came. Mr Ann Lee ran. Alex sat. \
         / B: scan Ann Lee|Ann Lee|Ann Lee / A: scan Lee|Bob|Ann Lee / B: mark Mr Ann Lee \
         / A: forget Ann Lee / A: all / B: undo",
        2007,
    ),
    (
        "B: doc Bob Penrow met Alex. Penrow left. Bob sat. \
         / C: doc Bob Penrow met Alex. Penrow left. Bob sat. / C: scan Penrow|Alex|Penrow \
         / B: reopen / B: mark Bob Penrow",
        2006,
    ),
    (
        "A: doc Lee Kim ran. Lee sat. / B: doc Lee Kim ran. Lee sat. / A: scan Lee \
         / B: scan Lee Kim / A: reopen",
        2006,
    ),
    (
        "A: doc Lee Kim ran. Lee sat. / C: doc Mr Ann Lee met Bob. Lee paid. \
         / C: scan Mr Ann Lee / A: reopen / A: scan Lee Kim",
        2006,
    ),
    (
        "A: doc Анна Петрова писала. Анны Петровой нет. \
         / B: doc Анна Петрова писала. Анны Петровой нет. / B: scan Петровой \
         / A: scan Анны Петровой|Анна Петрова|Анна / B: mark Анны Петровой \
         / A: keep Анны Петровой / A: scan Анна Петрова / B: all",
        2006,
    ),
    (
        "A: doc Mr Ann Lee met Bob. Lee paid. / A: scan Ann|Lee / A: mark Mr Ann Lee \
         / A: scan Ann Lee / A: undo",
        2009,
    ),
    (
        "A: doc Mr Ann Lee met Bob. Lee paid. / A: scan Mr Ann Lee / C: doc Lee Kim ran. Lee sat. \
         / C: move / C: scan Lee Kim / C: back / C: all / C: copy",
        2006,
    ),
    (
        "A: doc Mr Ann Lee met Bob. Lee paid. / A: scan Mr Ann Lee / C: doc Lee Kim ran. Lee sat. \
         / C: scan Lee Kim / C: all / C: reopen / C: copy / C: reply 1 / C: move / C: back \
         / C: reopen",
        2006,
    ),
    (
        "A: doc Mr Ann Lee met Bob. Lee paid. / A: scan Mr Ann Lee / C: doc Lee Kim ran. Lee sat. \
         / C: scan Lee Kim / C: replace-one Lee / C: reopen / C: undo / C: reopen / C: all \
         / C: copy",
        2006,
    ),
    // A custom alias that spells another name's wording in the text was
    // proposed as that name.
    (
        "A: doc Alex met Bob. Alex Lee left. Alex sat. / A: scan Alex Lee|Lee|Bob / A: all \
         / A: rename Bob|Alex",
        2016,
    ),
    (
        "A: doc Bob Penrow met Alex. Penrow left. Bob sat. / A: scan Alex|Bob Penrow|Bob \
         / A: fix Bob Penrow|Bob / A: all / A: rename Bob#1|Alex",
        2016,
    ),
    (
        "B: doc Bob Penrow met Alex. Penrow left. Bob sat. / B: scan Bob Penrow|Alex|Penrow \
         / B: all / B: rename Bob Penrow|Alex",
        2016,
    ),
    (
        "A: doc Alex met Bob. Alex Lee left. Alex sat. / A: scan Alex|Lee|Alex Lee / A: all \
         / A: rename Alex Lee|Alex",
        2016,
    ),
    // A surname its letter joined to a full name, filed where that name is
    // known, then forgotten there.
    (
        "A: doc Mr Ann Lee met Bob. Lee paid. / A: scan Ann Lee \
         / B: draft Ann Lee = Mr Ann Lee met Bob. Lee paid. / B: back / B: forget Lee",
        2005,
    ),
    (
        "B: doc Lee Kim ran. Lee sat. / B: scan Kim|Kim|Lee Kim / B: keep Lee Kim \
         / B: forget Lee Kim / B: replace-one Lee Kim",
        2005,
    ),
    // A custom alias that spells a known name does not leave: the refusal
    // asks for another one.
    (
        "A: doc Mr Ann Lee met Bob. Lee paid. / A: scan Ann Lee|Bob / A: all / A: rename Lee|Bob \
         / A: copy",
        2016,
    ),
    // The walk's own: an edited reply was held to the words of its save,
    // which Fix the words or an Undo had changed since.
    (
        "A: draft Leeds|Dee = Dee met 12 Harbour Street, Leeds. / A: copy / A: reply 1 \
         / A: fix Leeds|12 Harbour Street, Leeds / A: edit 0",
        2007,
    ),
    (
        "A: draft Kim|Lee Kim = Lee Kim ran. Lee sat. / A: copy / A: hand / A: new Lee Kim \
         / A: reply 3 / A: undo / A: edit 0",
        2007,
    ),
];

struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((x ^ (x >> 31)) % n as u64) as usize
    }
}

/// Aliases no name may take: what mdoc gives a name, or will give a
/// personal detail (ADR 0129), in the spellings a reply may read.
const RESERVED: [&str; 8] = [
    "PERSON_7",
    "person-7",
    "ACME-ORG_3",
    "SURNAME_P1",
    "ID_P2",
    "id-p2",
    "CLIENT-P3-led",
    "ACME_ID_P1",
];

/// Aliases a letter's own words may spell: those the first names of a run
/// get, as a reply may write them.
const TYPED: [&str; 6] = [
    "PERSON_1", "PERSON_2", "PERSON_3", "person 1", "Person-2", "ORG_1",
];

/// The generated alias `written` spells (`PERSON_2` for `person 2`), read
/// here by its parts; else as written.
fn spelled(written: &str) -> String {
    let parts: Vec<&str> = written.split([' ', '_', '-']).collect();
    match parts[..] {
        [word, number] if ["PERSON", "ORG"].contains(&word.to_uppercase().as_str()) => {
            format!("{}_{number}", word.to_uppercase())
        }
        _ => written.into(),
    }
}

/// Whether `alias` is, or holds, a word and a number (`PERSON_7`) of a
/// category, or any word and a `P` number (`ID_P2`): read here by its
/// parts, not by the app's matcher.
fn reserved(alias: &str) -> bool {
    let parts: Vec<String> = (alias.split(['_', '-']))
        .map(str::to_ascii_uppercase)
        .collect();
    let number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let given = [
        "PERSON", "ORG", "EMAIL", "URL", "PHONE", "ADDRESS", "IDENTITY", "TAX", "BANK", "CASE",
        "DATE", "REDACTED",
    ];
    parts.windows(2).any(|pair| {
        let word = !pair[0].is_empty() && pair[0].bytes().all(|b| b.is_ascii_uppercase());
        (given.contains(&pair[0].as_str()) && number(&pair[1]))
            || (word && pair[1].strip_prefix('P').is_some_and(number))
    })
}

/// The steps of `seed`, each with its letter: `A: scan Ann Lee|Bob`.
fn sequence(seed: u64) -> Vec<String> {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9));
    // Exits and replies draw from a stream of their own, so the other
    // steps of a seed stay as they were.
    let mut exits = Random(seed.wrapping_mul(0x5EED_0E17).wrapping_add(1));
    // And so do drafts, a Project's delete and reserved aliases.
    let mut more = Random(seed.wrapping_mul(0x0DE1_E7ED).wrapping_add(2));
    // And which drafts were begun before the Vault was open.
    let mut early = Random(seed.wrapping_mul(0x0EA1_1E57).wrapping_add(3));
    // And what a letter types itself.
    let mut typing = Random(seed.wrapping_mul(0x0717_ED01).wrapping_add(4));
    let mut near = [&[0, 1, 2][..], &[0, 4, 5], &[3, 4], &[6, 7]][random.below(4)];
    match exits.below(5) {
        0 => near = &[8, 9, 10],
        1 if near[0] == 0 => near = &[0, 1, 11],
        _ => {}
    }
    // And surnames in doubt, with the actions that must not settle one.
    let mut doubts = Random(seed.wrapping_mul(0x0D0B_7F15).wrapping_add(5));
    let doubtful = doubts.below(4) == 0;
    if doubtful {
        near = &[12, 13, 14];
    }
    // And names with formatting, a wrapped line or a footnote label (#2024).
    if !doubtful && Random(seed.wrapping_mul(0x0F0A_3A77).wrapping_add(6)).below(5) == 0 {
        near = &[15, 16, 17];
    }
    let names = &["A", "B", "C"][..1 + random.below(3)];
    let mut letters = Vec::new();
    let mut steps = Vec::new();
    for name in names {
        let (text, words) = LETTERS[near[random.below(near.len())]];
        letters.push((name, text, words, false));
        steps.push(match more.below(4) {
            0 => {
                let (one, two) = (more.below(words.len()), more.below(words.len()));
                let begun = ["draft", "early", "early-filed"][early.below(3)];
                format!("{name}: {begun} {}|{} = {text}", words[one], words[two])
            }
            _ => format!("{name}: doc {text}"),
        });
    }
    for at in 0..6 + random.below(6) {
        let picked = random.below(letters.len());
        let (name, text, words, scanned) = &mut letters[picked];
        let mut word = || {
            let word = words[random.below(words.len())];
            match text.matches(word).count() > 1 && random.below(3) == 0 {
                true => format!("{word}#1"),
                false => word.to_owned(),
            }
        };
        let (one, two, three) = (word(), word(), word());
        let plain = |word: &str| word.trim_end_matches("#1").to_owned();
        let verb = match *scanned {
            false => 0,
            true => random.below(40),
        };
        *scanned = true;
        let step = match verb {
            0..=3 => {
                let mut found = vec![plain(&one), plain(&two), plain(&three)];
                found.truncate(1 + random.below(3));
                format!("scan {}", found.join("|"))
            }
            4..=7 => format!("mark {}", plain(&one)),
            8..=11 => "all".into(),
            12..=16 => format!("fix {one}|{}", plain(&two)),
            17..=20 => "undo".into(),
            21 => "redo".into(),
            22..=25 => format!("forget {}", plain(&one)),
            26..=27 => format!("replace-one {one}"),
            28 => format!("replace {one}"),
            29 => format!("keep {one}"),
            30 => format!("keep-one {one}"),
            31 => format!("not {one}"),
            32 => format!("new {one}"),
            33 => format!("same {one}|{two}"),
            34 => format!("same-all {one}|{two}"),
            35 => format!("merge {one}|{two}"),
            // Now and then to a word a letter holds: a custom alias that
            // spells a known name's word.
            36 => match exits.below(3) {
                0 => format!(
                    "rename {one}|{}",
                    ["Ann", "Lee", "Bob", "Alex", "Elm"][exits.below(5)]
                ),
                _ => format!("rename {one}|C{at}"),
            },
            37 => ["move", "back", "unfile"][random.below(3)].into(),
            38 => format!("unmerge {}", plain(&one)),
            _ => "reopen".into(),
        };
        steps.push(format!("{name}: {step}"));
        if (4..=36).contains(&verb) && random.below(3) == 0 {
            steps.push(format!("{name}: undo"));
            steps.push(format!("{name}: redo"));
        }
        if doubtful && doubts.below(2) == 0 {
            let (name, _, words, _) = letters[doubts.below(letters.len())];
            let word = words[doubts.below(words.len())];
            let step = match doubts.below(7) {
                0 | 1 => format!("org {word}"),
                2 => format!("org-one {word}"),
                3 => format!("not {word}"),
                verb => {
                    // The surname in the other full name.
                    let asked = match words[1] {
                        "Rob Hart" => "Hart",
                        "Maya Hart" => "Hart#1",
                        _ => "Петров",
                    };
                    if verb == 6 {
                        // Kept, and asked about again.
                        steps.push(format!("{name}: keep-one {asked}"));
                    }
                    let does = ["answer-same", "answer-other", "replace-one"][verb - 4];
                    format!("{does} {asked}")
                }
            };
            steps.push(format!("{name}: {step}"));
            if doubts.below(2) == 0 {
                steps.push(format!("{name}: all"));
            }
        }
        if exits.below(2) == 0 {
            let who = names[exits.below(names.len())];
            let exit = match exits.below(16) {
                0..=3 => "copy".to_owned(),
                4 => "hand".to_owned(),
                5 => "connector".to_owned(),
                6..=8 => format!("reply {}", exits.below(4)),
                9 => format!("reply-project {}", exits.below(4)),
                10..=11 => format!("edit {}", exits.below(2)),
                12 => format!("paste {}", exits.below(4)),
                // A move between an exit and its reply.
                _ => ["move", "back", "unfile"][exits.below(3)].to_owned(),
            };
            steps.push(format!("{who}: {exit}"));
        }
        if typing.below(12) == 0 {
            let who = names[typing.below(names.len())];
            let alias = TYPED[typing.below(TYPED.len())];
            steps.push(format!("{who}: type {alias}"));
            if typing.below(3) > 0 {
                steps.push(format!("{who}: {}", ["hand", "copy"][typing.below(2)]));
                steps.push(format!("{who}: reply 0"));
            }
        }
        let (name, _, words, _) = letters[more.below(letters.len())];
        let word = words[more.below(words.len())];
        let step = match more.below(20) {
            0 => "delete".to_owned(),
            1 => format!("delete {}", 1 + more.below(24)),
            2 => format!("rename {word}|{}", RESERVED[more.below(RESERVED.len())]),
            3 => format!(
                "list-rename {word}|{}",
                RESERVED[more.below(RESERVED.len())]
            ),
            _ => continue,
        };
        steps.push(format!("{name}: {step}"));
    }
    steps
}

/// A mention where it stands in the letter as written.
#[derive(Clone, Debug, PartialEq)]
struct Place {
    at: Range<usize>,
    words: String,
    alias: String,
    state: MentionState,
    /// Its name was forgotten: the letter has no words to restore.
    forgotten: bool,
}

/// The places of `letter`, written as `text`. A replaced name `corrected`
/// in another letter has the new words here too, not those of the text.
fn places(letter: &DocumentSession, text: &str, corrected: bool) -> Result<Vec<Place>, String> {
    let shown = letter.snapshot().unwrap().text;
    let all = mentions(letter);
    // A kept part of a longer find still waiting: the find hides it.
    let within = |m: &Mention, of: &Mention| {
        m.range != of.range && of.range.start <= m.range.start && m.range.end <= of.range.end
    };
    let mentions: Vec<&Mention> = (all.iter())
        .filter(|m| !all.iter().any(|of| within(m, of)))
        .collect();
    let (mut read, mut at) = (0, 0);
    let mut places = Vec::new();
    for (i, mention) in mentions.iter().enumerate() {
        let range = mention.range.start as usize..mention.range.end as usize;
        // One over the end of another, both waiting: the first stands for it.
        if range.start < read {
            continue;
        }
        let before = &shown[read..range.start];
        let rest = (text[at..].strip_prefix(before))
            .ok_or_else(|| format!("{shown:?} is not {text:?}"))?;
        at += before.len();
        let replaced = mention.state == MentionState::Replaced;
        let forgotten = replaced && mention.original == shown[range.clone()];
        let length = if forgotten || (replaced && corrected) {
            let next = (mentions.get(i + 1)).map_or(shown.len(), |m| m.range.start as usize);
            match &shown[range.end..next] {
                "" => rest.len(),
                after => rest.find(after).ok_or("no end of a changed name")?,
            }
        } else {
            let words = match replaced {
                true => mention.original.as_str(),
                false => &shown[range.clone()],
            };
            if !rest.starts_with(words) {
                return Err(format!("{words:?} stands at {rest:?}"));
            }
            words.len()
        };
        places.push(Place {
            at: at..at + length,
            words: match replaced && !forgotten {
                true => mention.original.clone(),
                false => text[at..at + length].into(),
            },
            alias: mention.alias.clone().unwrap_or_default(),
            state: mention.state,
            forgotten,
        });
        (at, read) = (at + length, range.end);
    }
    match text[at..] == shown[read..] {
        true => Ok(places),
        false => Err(format!("{shown:?} is not {text:?}")),
    }
}

/// What does not hold: the rule, and what was seen.
type Broken = (&'static str, String);
type Views = BTreeMap<String, Vec<Place>>;
/// Where, an alias, and words it showed there.
type Word = (String, String, String);
/// The words a letter marked Not a name: how many times, or every time
/// (`None`).
type Marks = BTreeMap<String, Option<usize>>;
/// A step Undo can take back: its letter, what it added to `read`, and the
/// letter's Not a name marks before and after it.
type Step = (String, Vec<Word>, Marks, Marks);

const RENUMBERS: &str = "a move renumbers no alias mdoc gave";
const OWN: &str = "a filed letter keeps its own table";
const REFUSED: &str = "a reserved alias is refused";
const WHOLE: &str = "a Project's delete is done whole or not at all";

/// A letter a step moves: where from and where to, each table as it stood,
/// and the wordings the letter's copies and replies carry.
struct Landing {
    letter: String,
    from: String,
    to: String,
    left: Vec<NameView>,
    joined: Vec<NameView>,
    carried: BTreeSet<String>,
}

struct Walk {
    letters: Letters,
    texts: BTreeMap<String, String>,
    /// What each letter typed at its end (`type`), and what an Undo took
    /// back of it.
    typed: BTreeMap<String, Vec<String>>,
    untyped: BTreeMap<String, Vec<String>>,
    /// Whether Fix the words was used in any letter.
    corrected: bool,
    /// Words the user decided whose they are, in any letter.
    decided: BTreeSet<String>,
    /// The letters where the user took a surname alone for a name, or acted
    /// on one in doubt.
    halved: BTreeSet<String>,
    /// The words each alias showed, by its Project, or its letter Unfiled.
    read: BTreeSet<Word>,
    /// The steps that Undo can take back.
    steps: Vec<Step>,
    /// The steps an Undo took back, for Redo.
    redo: Vec<Step>,
    /// The letter whose Undo was the last step, and all letters before it.
    undone: Option<(String, Views)>,
    /// What each exit carried, oldest first.
    copies: Vec<Carried>,
    /// The words each letter marked Not a name, by the walk's own account.
    not_names: BTreeMap<String, Marks>,
    /// The names the user forgot, each with the place whose table it was
    /// forgotten in: the walk's own account of who is live.
    forgot: BTreeSet<(String, String)>,
    /// The names a letter brought to a place where it was not held, one the
    /// user had forgotten in the place it left (names-moves.md, What comes).
    came_dead: BTreeSet<(String, String)>,
    /// The names of letters begun before the Vault was open, each with the
    /// aliases given before its letter joined it.
    early: BTreeMap<String, BTreeSet<String>>,
    /// Each letter's own table as it last left it: it keeps it for good, and
    /// the app reads it only once the letter is Unfiled again.
    own: BTreeMap<String, Vec<NameView>>,
    /// Each reply saved, oldest first, for an edit of it or a paste over it.
    replies: Vec<Saved>,
    log: String,
}

/// What an exit carried by the walk's own account: the letter, the place
/// whose table it was made under, and each alias it showed with its
/// words and the id of the name that held it there, and in `with` the
/// other names of that one's group then (Decision 107). `typed`: the
/// aliases the letter only says, as it wrote them, which name no one.
/// `recorded`: where the letter was as the exit was recorded, `place` but
/// for one made before the letter joined a Project with its first save.
struct Carried {
    letter: String,
    place: String,
    recorded: String,
    aliases: Vec<(String, String, String)>,
    with: Vec<Vec<String>>,
    typed: Vec<String>,
}

/// A reply as saved: where it was saved from, the letter whose box it was
/// pasted in (none for its Project's), its text, its aliases and what each
/// read, and the name each was bound to by the walk's rule.
struct Saved {
    id: String,
    from: SharedFrom,
    by: Option<String>,
    markdown: String,
    aliases: Vec<String>,
    read: Vec<String>,
    bound: Vec<Option<String>>,
}

/// What `reply` restores to, its tokens split as the walk wrote them:
/// `"A and B wrote."`, then `" Then C paid."` for each edit.
fn split_reply(read: &str) -> Vec<String> {
    let (first, rest) = read.split_once(" wrote.").unwrap_or((read, ""));
    let mut tokens: Vec<String> = first.split(" and ").map(str::to_owned).collect();
    for then in rest.split(" Then ").skip(1) {
        tokens.push(then.trim_end_matches(" paid.").to_owned());
    }
    tokens
}

/// Copies for AI tried, and those refused for a known word the user did
/// not mark (`NamesNotReplaced`), over a run.
static COPIES: AtomicU64 = AtomicU64::new(0);
static UNMARKED: AtomicU64 = AtomicU64::new(0);
static FIX_WORDS: AtomicU64 = AtomicU64::new(0);
static REOPENS: AtomicU64 = AtomicU64::new(0);

/// The ways text leaves, and replies come back, that the walk plays.
const EXITS: [&str; 7] = [
    "copy",
    "hand",
    "connector",
    "reply",
    "reply-project",
    "edit",
    "paste",
];

impl Walk {
    fn new() -> Self {
        Self {
            letters: Letters::new(),
            texts: BTreeMap::new(),
            corrected: false,
            decided: BTreeSet::new(),
            halved: BTreeSet::new(),
            read: BTreeSet::new(),
            steps: Vec::new(),
            redo: Vec::new(),
            undone: None,
            copies: Vec::new(),
            not_names: BTreeMap::new(),
            forgot: BTreeSet::new(),
            came_dead: BTreeSet::new(),
            early: BTreeMap::new(),
            typed: BTreeMap::new(),
            untyped: BTreeMap::new(),
            own: BTreeMap::new(),
            replies: Vec::new(),
            log: String::new(),
        }
    }

    fn views(&self) -> Result<Views, Broken> {
        (self.letters.open.iter())
            .map(|(name, letter)| {
                let places = places(letter, &self.texts[name], self.corrected);
                let mut places =
                    places.map_err(|why| ("the text stays", format!("{name}: {why}")))?;
                // Forgotten by the walk's own record of its Forgets (reader
                // O, item 2), not by the words the text shows; one that came
                // here forgotten from there too.
                let place = self.place_of(name);
                let table = self.table(&place);
                for p in places
                    .iter_mut()
                    .filter(|p| p.state == MentionState::Replaced)
                {
                    let held = holder(&table, &p.alias).and_then(|id| root(&table, &id));
                    p.forgotten = held.is_some_and(|root| self.dead_in(&place, &table, &root));
                }
                Ok((name.clone(), places))
            })
            .collect()
    }

    /// Plays `step`; whether it was done.
    fn play(&mut self, step: &str) -> Result<bool, Broken> {
        let (letter, act) = step.split_once(": ").unwrap();
        if let Some(text) = act.strip_prefix("doc ") {
            self.letters.write(letter, text);
            self.texts.insert(letter.into(), text.into());
            return Ok(false);
        }
        if let Some((found, text)) =
            (act.strip_prefix("draft ")).and_then(|draft| draft.split_once(" = "))
        {
            self.halve(letter, "scan", found);
            self.letters.draft(letter, found, text);
            self.texts.insert(letter.into(), text.into());
            // What it replaced, it accepted, as `all` does.
            let after = self.views()?;
            let is_replaced = |p: &&Place| p.state == MentionState::Replaced;
            let words = after[letter].iter().filter(is_replaced);
            self.decided.extend(words.map(|p| p.words.clone()));
            self.read_now(letter, "all", &after, &after, Marks::new());
            self.undone = None;
            return Ok(true);
        }
        let (verb, rest) = act.split_once(' ').unwrap_or((act, ""));
        if let ("early" | "early-filed", Some((found, text))) = (verb, rest.split_once(" = ")) {
            self.halve(letter, "scan", found);
            self.begin_early(letter, found, text, verb == "early-filed")?;
            return Ok(true);
        }
        if EXITS.contains(&verb) {
            return self.exit(step, letter, verb, rest);
        }
        let before = self.views()?;
        self.halve(letter, verb, rest);
        let landings = self.landings(letter, verb);
        // A rename to a reserved alias, and every table as it stood.
        let asked = rest.split_once('|').map(|(_, alias)| alias.to_owned());
        let asked = asked.filter(|alias| verb.contains("rename") && reserved(alias));
        let asked = asked.map(|alias| (alias, self.tables()));
        self.corrected |= verb == "fix";
        let marks_before = self.not_names.get(letter).cloned().unwrap_or_default();
        // The name a Forget acts on, and its group, as the step picks it.
        let forgets = match verb {
            "forget" => self.forget_of(letter, rest),
            _ => Vec::new(),
        };
        // Replace on a surname in doubt says to answer it first.
        let asks = verb.starts_with("replace")
            && (self.letters.mention(letter, rest)).is_some_and(|m| m.doubt.is_some());
        match self.letters.play(letter, act) {
            Ok(()) => {}
            Err(Undone::Missing) => return Ok(false),
            // What the user may ask and mdoc may decline; a save after it
            // may not be refused.
            Err(Undone::Refused(why)) => {
                let may = DECIDES.contains(&verb) || verb == "forget" || asks;
                if let Some((alias, tables)) = &asked {
                    self.a_refused_rename_changes_no_name(alias, tables)?;
                }
                (self.letters.play(letter, "save"))
                    .map_err(|saved| ("a save is never refused", format!("{why}, {saved:?}")))?;
                return match may {
                    true => Ok(false),
                    false => Err(("an action is never refused", format!("{verb}: {why}"))),
                };
            }
        }
        if let Some(cut) = self.letters.cut.take() {
            self.a_delete_is_done_whole_or_not_at_all(&cut)?;
        }
        // Its letters are gone, and with them all the walk says of them.
        if verb == "erase" {
            return Ok(true);
        }
        self.follow_typing(letter, verb, rest);
        self.take_in_the_forgotten(&landings);
        self.a_letter_keeps_its_own_table(&landings)?;
        let after = self.views()?;
        if let Some((alias, tables)) = &asked {
            self.a_reserved_alias_is_refused(alias, tables)?;
        }
        // One a delete cut short left where it was landed nowhere.
        for landing in &landings {
            if self.place_of(&landing.letter) == landing.to {
                let held = (landing.joined.iter())
                    .flat_map(|n| n.wordings.iter().map(|(id, _)| id.to_string()))
                    .collect();
                let (of, to) = (&landing.letter, &landing.to);
                self.a_move_brings_only_what_its_letter_uses(of, to, &held, &landing.carried)?;
                self.a_move_renumbers_no_alias(landing)?;
            }
        }
        if verb == "delete" {
            // Every letter was opened again; a Project's replies go with it.
            self.steps.clear();
            let gone = |id: &String| self.letters.vault.store().project(id).is_err();
            let gone: Vec<String> = (self.letters.projects.iter())
                .filter(|id| gone(id))
                .cloned()
                .collect();
            self.replies
                .retain(|r| !matches!(&r.from, SharedFrom::Project { id } if gone.contains(id)));
        }
        self.forgot.extend(forgets);
        if !landings.is_empty() {
            self.a_place_picked_reads_no_one_else()?;
        }
        if DECIDES.contains(&verb) {
            self.decide(rest, &before);
        }
        if ["not", "not-one"].contains(&verb)
            && let Some(of) = self.mention_of(&before, letter, rest)
        {
            // Every mention takes all its name's words with it.
            let words: BTreeSet<String> = match verb {
                "not" => (before[letter].iter())
                    .filter(|p| p.alias == of.alias)
                    .map(|p| p.words.clone())
                    .collect(),
                _ => BTreeSet::from([of.words.clone()]),
            };
            let marks = self.not_names.entry(letter.into()).or_default();
            for words in words {
                let times = marks.entry(words).or_insert(Some(0));
                *times = match verb {
                    "not" => None,
                    _ => times.map(|n| n + 1),
                };
            }
        }

        if ["all", "replace", "replace-one"].contains(&verb) {
            // Its name accepted.
            let is_replaced = |p: &&Place| p.state == MentionState::Replaced;
            let words = after[letter].iter().filter(is_replaced);
            self.decided.extend(words.map(|p| p.words.clone()));
        }
        self.log += &format!("  {step:<34} {}\n", shown(&after));
        self.read_now(letter, act, &before, &after, marks_before);
        self.one_person_stays_one(letter, act, &before, &after)?;
        self.an_action_moves_only_whom_it_names(letter, act, &before, &after)?;
        self.no_alias_stands_for_half_a_name(&after)?;
        self.a_lone_surname_is_its_letter_s(&after)?;
        self.an_alias_restores_its_own_words(&after)?;
        self.opens_as_it_was(&after)?;
        // Undo then Redo is where it was.
        match (&self.undone, verb) {
            (Some((of, was)), "redo") if of == letter && *was != after => {
                let what = format!("{} now {}", shown(was), shown(&after));
                return Err(("Undo then Redo changes nothing", what));
            }
            _ => self.undone = (verb == "undo").then(|| (letter.into(), before)),
        }
        Ok(true)
    }

    /// A letter begun and copied before the Vault was open (`early`).
    fn begin_early(
        &mut self,
        letter: &str,
        found: &str,
        text: &str,
        filed: bool,
    ) -> Result<(), Broken> {
        let mut given: BTreeSet<String> = (self.tables().into_values().flatten())
            .flat_map(|name| name.earlier.into_iter().chain([name.alias]))
            .collect();
        given.extend((self.views()?.into_values().flatten()).map(|place| place.alias));
        let showed = self.letters.early(letter, found, text, filed);
        self.texts.insert(letter.into(), text.into());
        let after = self.views()?;
        let is_replaced = |p: &&Place| p.state == MentionState::Replaced;
        let words = after[letter].iter().filter(is_replaced);
        self.decided.extend(words.map(|p| p.words.clone()));
        let place = self.place_of(letter);
        let table = self.table(&place);
        // The name the copy meant: of those holding its words, the one
        // holding the alias it showed, or held then, as its record names
        // the letter's own name (walk seed 1031000835); else as the words
        // read now.
        let own = |words: &str, showed: &str| {
            let held = |n: &&NameView| n.alias == showed || n.earlier.iter().any(|a| a == showed);
            let holding = (table.iter())
                .filter(|n| !n.forgotten && n.wordings.iter().any(|(_, w)| &**w == words));
            if let [one] = holding.filter(held).collect::<Vec<_>>().as_slice() {
                return Some(one.id.to_string());
            }
            let now = after[letter].iter().find(|p| p.words == words)?;
            own_name(&table, words, &now.alias)
        };
        let aliases: Vec<_> = (showed.into_iter())
            .filter_map(|(alias, words)| Some((alias.clone(), words.clone(), own(&words, &alias)?)))
            .collect();
        (self.early).extend(aliases.iter().map(|(.., id)| (id.clone(), given.clone())));
        self.copies.push(Carried {
            letter: letter.into(),
            // Copied before it joined any Project: made in its own table.
            place: letter.into(),
            recorded: place,
            with: vec![Vec::new(); aliases.len()],
            aliases,
            typed: Vec::new(),
        });
        self.read_now(letter, "all", &after, &after, Marks::new());
        self.undone = None;
        Ok(())
    }

    /// The letter's text as written holds what it typed, but what an Undo
    /// took back, until a Redo.
    fn follow_typing(&mut self, letter: &str, verb: &str, rest: &str) {
        let typed = self.typed.entry(letter.into()).or_default();
        let untyped = self.untyped.entry(letter.into()).or_default();
        let text = self.texts.get_mut(letter).unwrap();
        let shown = || self.letters.open[letter].snapshot().unwrap().text;
        // At its end, the words before them only ever change.
        let tail = |typed: &[String]| typed.iter().map(|t| format!(" {t}")).collect::<String>();
        match verb {
            "type" => {
                text.push_str(&format!(" {rest}"));
                typed.push(rest.into());
                untyped.clear();
            }
            "undo" if !typed.is_empty() && !shown().ends_with(&tail(typed)) => {
                let last = typed.pop().unwrap();
                text.truncate(text.len() - last.len() - 1);
                untyped.push(last);
            }
            "redo" if !untyped.is_empty() => {
                let mut again = typed.clone();
                again.push(untyped.last().unwrap().clone());
                if shown().ends_with(&tail(&again)) {
                    text.push_str(&format!(" {}", untyped.pop().unwrap()));
                    *typed = again;
                }
            }
            _ => {}
        }
    }

    /// The aliases `letter` only says, as its next exit carries them: not
    /// one it shows for a name too, nor one that named, at an exit of its
    /// own before, the name that has it now.
    fn says(&self, letter: &str, shows: &[(String, String, String)]) -> Vec<String> {
        let table = self.table(&self.place_of(letter));
        let named = |alias: &String| {
            (self.copies.iter().filter(|c| c.letter == letter))
                .flat_map(|c| &c.aliases)
                .filter(|(was, ..)| was == alias)
                .filter_map(|(.., id)| table.iter().find(|n| *n.id == **id))
                .any(|n| n.alias == *alias && !n.forgotten)
        };
        let mut says: Vec<String> = Vec::new();
        for typed in self.typed.get(letter).into_iter().flatten() {
            let alias = spelled(typed);
            let shown = shows.iter().any(|(shown, ..)| *shown == alias);
            if !shown && !named(&alias) && !says.contains(typed) {
                says.push(typed.clone());
            }
        }
        says
    }

    /// The letters `verb` moves, played in `letter`, and where each goes.
    fn landings(&self, letter: &str, verb: &str) -> Vec<Landing> {
        let home = self.letters.home(letter);
        let moved: Vec<(String, String)> = match verb {
            "move" => vec![(letter.into(), self.letters.now[1].to_string())],
            "back" => vec![(letter.into(), self.letters.now[0].to_string())],
            "unfile" => vec![(letter.into(), letter.into())],
            // Each of the Project's goes home to its own table.
            "delete" if home.is_some() => (self.letters.open.keys())
                .filter(|other| self.letters.home(other) == home)
                .map(|other| (other.clone(), other.clone()))
                .collect(),
            _ => Vec::new(),
        };
        (moved.into_iter())
            .map(|(letter, to)| Landing {
                from: self.place_of(&letter),
                left: self.table(&self.place_of(&letter)),
                joined: match to == letter && self.letters.home(&letter).is_some() {
                    true => self.own.get(&letter).cloned().unwrap_or_default(),
                    false => self.table(&to),
                },
                carried: self.carried_wordings(&letter),
                letter,
                to,
            })
            .collect()
    }

    /// A letter that landed brought the names forgotten where it was, by the
    /// walk's own account, to a place that did not hold them, and made live
    /// those that only ever came there forgotten.
    fn take_in_the_forgotten(&mut self, landings: &[Landing]) {
        for landing in landings {
            if self.place_of(&landing.letter) != landing.to {
                continue;
            }
            let now = self.table(&landing.to);
            for name in &landing.left {
                let (from, to) = (&landing.from, &landing.to);
                let at = |place: &String| (place.clone(), name.id.to_string());
                let is_dead = self.forgot.contains(&at(from)) || self.came_dead.contains(&at(from));
                let held = landing.joined.iter().any(|n| n.id == name.id);
                let lives = now.iter().any(|n| n.id == name.id && !n.forgotten);
                if is_dead && !held {
                    self.came_dead.insert(at(to));
                } else if !is_dead && lives {
                    self.came_dead.remove(&at(to));
                }
            }
        }
    }

    /// The table of every letter's place and of both Projects, by place.
    fn tables(&self) -> BTreeMap<String, Vec<NameView>> {
        let letters = self.letters.open.keys().map(|letter| self.place_of(letter));
        (letters.chain(self.letters.now.map(|now| now.to_string())))
            .map(|place| (place.clone(), self.table(&place)))
            .collect()
    }

    /// #1955 decision 6: numbers are the Vault's, so a name that arrives
    /// where its id was not known keeps the alias mdoc gave it, but where a
    /// letter begun before the Vault was open, numbered from 1, gave another
    /// the same: one also from 1, or numbered before that letter joined the
    /// Vault. One numbered since is above its numbers.
    fn a_move_renumbers_no_alias(&self, landing: &Landing) -> Result<(), Broken> {
        let now = self.table(&landing.to);
        for name in landing.left.iter().filter(|n| !n.custom) {
            if landing.joined.iter().any(|n| n.id == name.id) {
                continue;
            }
            let holds = |n: &&NameView| n.alias == name.alias || n.earlier.contains(&name.alias);
            // Both from 1, or one the Vault gave before the other joined it.
            let twice = (landing.joined.iter().filter(holds)).any(|n| {
                let early = |id: &str| self.early.get(id);
                match (early(&n.id), early(&name.id)) {
                    (Some(_), Some(_)) => true,
                    (Some(given), None) | (None, Some(given)) => given.contains(&name.alias),
                    (None, None) => false,
                }
            });
            if let Some(new) = now.iter().find(|n| n.id == name.id)
                && new.alias != name.alias
                && !twice
            {
                let (letter, to) = (&landing.letter, &landing.to);
                let what = format!("{letter} to {to}: {} is now {}", name.alias, new.alias);
                return Err((RENUMBERS, what));
            }
        }
        Ok(())
    }

    /// #1955 decision 6: no name of any table took the reserved `alias` it
    /// never held; one it held, it may take back.
    fn a_reserved_alias_is_refused(
        &self,
        alias: &str,
        before: &BTreeMap<String, Vec<NameView>>,
    ) -> Result<(), Broken> {
        let asked = alias.replace('-', "_");
        for (place, was) in before {
            let is = |given: &str| given.replace('-', "_").eq_ignore_ascii_case(&asked);
            for name in self.table(place).iter().filter(|n| is(&n.alias)) {
                let held = (was.iter().filter(|n| n.id == name.id))
                    .any(|n| is(&n.alias) || n.earlier.iter().any(|e| is(e)));
                if !held {
                    let what = format!("{alias} was given in {place}");
                    return Err((REFUSED, what));
                }
            }
        }
        Ok(())
    }

    /// A refused rename leaves every table as it was.
    fn a_refused_rename_changes_no_name(
        &self,
        alias: &str,
        before: &BTreeMap<String, Vec<NameView>>,
    ) -> Result<(), Broken> {
        for (place, was) in before {
            let now = self.table(place);
            if now != *was {
                let what = format!("{alias} was refused, and {place} changed: {was:?} is {now:?}");
                return Err((REFUSED, what));
            }
        }
        Ok(())
    }

    /// #1955 decision 15: a Project's delete stopped by a crash left every
    /// record as it was, byte for byte, or, once the Vault is opened again,
    /// no record of the Project, its replies or the letters deleted with it,
    /// and every other letter, none in it.
    fn a_delete_is_done_whole_or_not_at_all(&self, cut: &Cut) -> Result<(), Broken> {
        if cut.after == cut.before {
            return Ok(());
        }
        let of_it: Vec<&String> = (cut.after.keys())
            .filter(|path| cut.goes.iter().any(|id| path.contains(id)))
            .collect();
        let store = self.letters.vault.store();
        let inside: Vec<String> = (store.documents().into_iter())
            .filter(|d| d.project.as_ref() == Some(&cut.project))
            .map(|d| d.title)
            .collect();
        let letters = store.documents().len();
        match of_it.is_empty() && inside.is_empty() && letters == cut.letters {
            true => Ok(()),
            false => {
                let of = cut.letters;
                let what = format!("left {of_it:?}, {inside:?} in it, {letters} of {of} letters");
                Err((WHOLE, what))
            }
        }
    }

    /// The mention `named` (`Lee#1`) in `letter` as `views` show it.
    fn mention_of(&self, views: &Views, letter: &str, named: &str) -> Option<Place> {
        let (named, nth) = named.split_once('#').unwrap_or((named, "0"));
        (views[letter].iter())
            .filter(|p| p.words == named || p.alias == named)
            .nth(nth.parse().unwrap())
            .cloned()
    }

    /// The id of a letter in the Vault, saved as it stands.
    fn id_of(&self, letter: &str) -> Result<String, Broken> {
        let saved = self.letters.open[letter].save_into_vault(self.letters.vault.clone());
        Ok(saved
            .map_err(|why| ("a save is never refused", why.to_string()))?
            .id)
    }

    /// The table `place` reads now: its Project's, or an Unfiled letter's.
    fn table(&self, place: &str) -> Vec<NameView> {
        let owner = match place.parse::<usize>() {
            Ok(home) => mdoc_vault::Owner::Project(self.letters.projects[home].clone()),
            Err(_) => match self.id_of(place) {
                Ok(id) => mdoc_vault::Owner::Document(id),
                Err(_) => return Vec::new(),
            },
        };
        let names = self.letters.vault.store().names(&owner);
        names.map(|names| names.names()).unwrap_or_default()
    }

    /// Decision 66: a letter's own table stays with it as it left it, whatever
    /// the Projects it goes through make of its names.
    fn a_letter_keeps_its_own_table(&mut self, landings: &[Landing]) -> Result<(), Broken> {
        for landing in landings {
            if landing.from == landing.letter && self.place_of(&landing.letter) == landing.to {
                (self.own).insert(landing.letter.clone(), landing.left.clone());
            }
        }
        for letter in self.letters.open.keys() {
            if self.letters.home(letter).is_none() {
                continue;
            }
            let was = self.own.get(letter).cloned().unwrap_or_default();
            let is = self.own_table(letter);
            if is != was {
                return Err((OWN, format!("{letter}: {was:?} is {is:?}")));
            }
        }
        Ok(())
    }

    /// The own table of `letter`, filed, as stored.
    fn own_table(&self, letter: &str) -> Vec<NameView> {
        let store = self.letters.vault.store();
        (self.id_of(letter).ok())
            .and_then(|id| {
                let owner = mdoc_vault::Owner::Document(id);
                mdoc_vault::test_support::stored_table(store, &owner).ok()
            })
            .map(|table| table.views())
            .unwrap_or_default()
    }

    /// The names a Forget of the wording `named` in `letter` forgets: the
    /// one its Project's list holds it under, as the step picks it, and
    /// every name of its group, each with that Project.
    fn forget_of(&self, letter: &str, named: &str) -> Vec<(String, String)> {
        let place = (self.letters.home(letter)).unwrap_or(self.letters.now[0]);
        let place = place.to_string();
        let table = self.table(&place);
        let named = named.split('#').next().unwrap();
        let Some(name) = (table.iter()).find(|n| n.wordings.iter().any(|(_, w)| **w == *named))
        else {
            return Vec::new();
        };
        let root = root(&table, &name.id);
        (table.iter())
            .filter(|n| root.is_some() && root == self::root(&table, &n.id))
            .map(|n| (place.clone(), n.id.to_string()))
            .collect()
    }

    /// Plays an exit or a reply: Copy for AI (`copy`), a hand copy of the
    /// whole letter (`hand`), a connector's read (`connector`), or a reply
    /// pasted into the letter's box (`reply k`) or its Project's
    /// (`reply-project k`), made of what one of the last two exits carried
    /// (`k / 2`), with an alias the letter shows that this exit did not
    /// carry when `k` is odd; an edit of one of the letter's last two
    /// replies that adds an alias (`edit k`), or a paste over one of them
    /// (`paste k`), as `reply k` makes its text.
    fn exit(&mut self, step: &str, letter: &str, verb: &str, rest: &str) -> Result<bool, Broken> {
        let vault = self.letters.vault.clone();
        let session = self.letters.open[letter].clone();
        let id = self.id_of(letter)?;
        let views = self.views()?;
        let place = self.place_of(letter);
        let table = self.table(&place);
        let shows: Vec<(String, String, String)> = (views[letter].iter())
            .filter(|p| p.state == MentionState::Replaced && !p.forgotten)
            .filter_map(|p| {
                let name = own_name(&table, &p.words, &p.alias)?;
                Some((p.alias.clone(), p.words.clone(), name))
            })
            .collect();
        let says = self.says(letter, &shows);
        let carried = |aliases: Vec<(String, String, String)>| Carried {
            typed: says.clone(),
            letter: letter.into(),
            place: place.clone(),
            recorded: place.clone(),
            with: (aliases.iter())
                .map(|(_, _, id)| {
                    let group = root(&table, id);
                    (table.iter())
                        .filter(|n| *n.id != **id && root(&table, &n.id) == group)
                        .map(|n| n.id.to_string())
                        .collect()
                })
                .collect(),
            aliases,
        };
        match verb {
            "copy" => {
                COPIES.fetch_add(1, Ordering::Relaxed);
                let sent = match vault.text_for_ai(id.clone()) {
                    Ok(sent) => sent,
                    Err(_) => {
                        if let Ok(Readiness::NamesNotReplaced { .. }) = vault.readiness(id.clone())
                        {
                            UNMARKED.fetch_add(1, Ordering::Relaxed);
                            // The letter shows what stops it: a proposal
                            // or a Keep to change (#1961, the hub's p5).
                            let shown =
                                (views[letter].iter()).any(|p| p.state != MentionState::Replaced);
                            if !shown {
                                self.refusal_names_its_remedy(letter, &session, &id, &views)?;
                            }
                        }
                        return Ok(false);
                    }
                };
                let body = (sent.split_once("\n\n---\n\n")).map_or(sent.as_str(), |(_, b)| b);
                self.sends_no_word_the_user_did_not_mark(letter, body, &views)?;
                self.copies.push(carried(shows));
            }
            "connector" => {
                let Some(home) = self.letters.home(letter) else {
                    return Ok(false);
                };
                let project = &self.letters.projects[home];
                let read = vault.store().text_for_ai_in(project, &id);
                let Ok((Ok(text), at)) = read.map(|read| (read.checked, read.at)) else {
                    return Ok(false);
                };
                let body = (text.markdown.split_once("\n\n---\n\n"))
                    .map_or(text.markdown.as_str(), |(_, b)| b);
                self.sends_no_word_the_user_did_not_mark(letter, body, &views)?;
                // Recorded as the connector records it, its read noted.
                let exit = mdoc_vault::Exit::Connector {
                    project,
                    app: "walk",
                    document: &id,
                    part: None,
                    at,
                    text: &text.markdown,
                    request: None,
                };
                if (vault.store().exit(exit))
                    .map_err(|e| ("a connector read is recorded", e.to_string()))?
                    .is_none()
                {
                    return Ok(false);
                }
                self.copies.push(carried(shows));
            }
            "hand" => {
                let text = session.snapshot().unwrap().text;
                let all = TextRange {
                    start: 0,
                    end: text.len() as u64,
                };
                // Never refused: the user's own copy, recorded once made.
                drop(session.check_selection(vault.clone(), all));
                session.record_copy(vault.clone(), text).unwrap();
                self.copies.push(carried(shows));
            }
            "edit" => {
                let k: usize = rest.parse().unwrap();
                let home = self.letters.home(letter);
                let mine = |r: &&Saved| match &r.from {
                    SharedFrom::Document { .. } => r.by.as_deref() == Some(letter),
                    SharedFrom::Project { id } => {
                        home.is_some_and(|h| self.letters.projects[h] == *id)
                    }
                };
                let Some(at) = (self.replies.iter().enumerate().rev())
                    .filter(|(_, r)| mine(r))
                    .nth(k)
                    .map(|(at, _)| at)
                else {
                    return Ok(false);
                };
                let saved = &self.replies[at];
                let added = (shows.iter())
                    .map(|(alias, ..)| alias)
                    .find(|alias| !saved.aliases.contains(alias))
                    .or(saved.aliases.first());
                let Some(added) = added.cloned() else {
                    return Ok(false);
                };
                let markdown = format!("{} Then {added} paid.", saved.markdown);
                let from = mdoc_vault::SharedFrom::from(&saved.from);
                let before = vault.store().restore_reply(&saved.id);
                let edited = (vault.store()).update_shared_reply(
                    &saved.id,
                    &from,
                    "Reply".into(),
                    markdown.clone(),
                    mdoc_vault::ReplyChange::Edit,
                );
                let Ok(edited) = edited else {
                    return Ok(false);
                };
                let read = vault.store().restore_reply(&edited.id).unwrap().text;
                let read = split_reply(&read);
                let mut aliases = saved.aliases.clone();
                aliases.push(added);
                if read.len() != aliases.len() {
                    return Err(("the text stays", format!("{aliases:?} read {read:?}")));
                }
                // Each token the edit left alone keeps what it read just
                // before, but a forgotten person: the words it was saved
                // with, or others its own name has since (names-replies.md,
                // Restoring). The new one reads as a new reply would.
                let before = split_reply(&before.unwrap().text);
                let (by, reply_place) = self.reply_place(saved, letter);
                let table = self.table(&reply_place);
                for (i, alias) in saved.aliases.iter().enumerate() {
                    let id = saved.bound[i].as_ref();
                    let dead = id.is_some_and(|id| self.dead_in(&reply_place, &table, id));
                    let want = match dead {
                        true => alias.as_str(),
                        false => before[i].as_str(),
                    };
                    let whose = id.and_then(|id| root(&table, id));
                    let its_words = whose.is_some()
                        && (table.iter())
                            .filter(|name| root(&table, &name.id) == whose)
                            .flat_map(|name| &name.wordings)
                            .any(|(_, words)| **words == *want);
                    if read[i] != want || !dead && want != saved.read[i] && !its_words {
                        let what = format!(
                            "{alias} read {:?}, then {:?}, now {:?} after an edit",
                            saved.read[i], before[i], read[i]
                        );
                        return Err(("an edit keeps what its reply read", what));
                    }
                }
                let last = aliases.len() - 1;
                let bound = self.a_reply_restores_what_its_exits_carried(
                    &reply_place,
                    by.as_deref(),
                    &aliases[last..],
                    &[read[last].as_str()],
                )?;
                let saved = &mut self.replies[at];
                saved.id = edited.id;
                saved.markdown = markdown;
                saved.aliases = aliases;
                saved.read = read;
                saved.bound.extend(bound);
            }
            _ => {
                let k: usize = rest.parse().unwrap();
                let Some(copy) = self.copies.iter().rev().nth(k / 2) else {
                    return Ok(false);
                };
                let mut aliases: Vec<String> = Vec::new();
                for (alias, ..) in &copy.aliases {
                    if !aliases.contains(alias) {
                        aliases.push(alias.clone());
                    }
                }
                aliases.extend(copy.typed.iter().cloned());
                let never = (shows.iter()).find(|(alias, ..)| !aliases.contains(alias));
                if let (1, Some((alias, ..))) = (k % 2, never) {
                    aliases.push(alias.clone());
                }
                if aliases.is_empty() {
                    return Ok(false);
                }
                let markdown = format!("{} wrote.", aliases.join(" and "));
                let (saved, from, by, reply_place) = match verb {
                    // A paste over one of the letter's replies: a new reply.
                    "paste" => {
                        let Some(at) = self
                            .replies
                            .iter()
                            .rposition(|r| r.by.as_deref() == Some(letter))
                        else {
                            return Ok(false);
                        };
                        let old = &self.replies[at];
                        let from = mdoc_vault::SharedFrom::from(&old.from);
                        let pasted = (vault.store()).update_shared_reply(
                            &old.id,
                            &from,
                            "Reply".into(),
                            markdown.clone(),
                            mdoc_vault::ReplyChange::Replaced,
                        );
                        let Ok(pasted) = pasted else {
                            return Ok(false);
                        };
                        let (by, reply_place) = self.reply_place(old, letter);
                        (pasted.id, old.from.clone(), by, reply_place)
                    }
                    _ => {
                        let (from, reply_place) = match (verb, self.letters.home(letter)) {
                            ("reply", _) => (SharedFrom::Document { id }, place.clone()),
                            (_, Some(home)) => {
                                let id = self.letters.projects[home].clone();
                                (SharedFrom::Project { id }, home.to_string())
                            }
                            (_, None) => return Ok(false),
                        };
                        let by = (verb == "reply").then(|| letter.to_owned());
                        let reply =
                            vault.save_reply(from.clone(), "Reply".into(), None, markdown.clone());
                        let reply = reply.map_err(|why| ("a reply saves", why.to_string()))?;
                        (reply.id, from, by, reply_place)
                    }
                };
                let read = vault.restore_reply(saved.clone()).unwrap().text;
                let read = split_reply(&read);
                if read.len() != aliases.len() {
                    return Err(("the text stays", format!("{aliases:?} read {read:?}")));
                }
                let reads: Vec<&str> = read.iter().map(String::as_str).collect();
                let bound = self.a_reply_restores_what_its_exits_carried(
                    &reply_place,
                    by.as_deref(),
                    &aliases,
                    &reads,
                )?;
                if verb == "paste" {
                    self.replies.retain(|r| r.id != saved);
                }
                self.replies.push(Saved {
                    id: saved,
                    from,
                    by,
                    markdown,
                    aliases,
                    read,
                    bound,
                });
            }
        }
        self.log += &format!("  {step:<34}\n");
        Ok(true)
    }

    /// Where a reply reads now, and the letter whose box it is in: a
    /// letter's reply reads at its letter's place, wherever it was saved.
    fn reply_place(&self, saved: &Saved, letter: &str) -> (Option<String>, String) {
        match (&saved.from, &saved.by) {
            (SharedFrom::Document { .. }, Some(by)) => (Some(by.clone()), self.place_of(by)),
            _ => {
                let home = self.letters.home(letter).unwrap_or(self.letters.now[0]);
                let place = (self.letters.projects.iter())
                    .position(|p| matches!(&saved.from, SharedFrom::Project { id } if id == p))
                    .unwrap_or(home);
                (None, place.to_string())
            }
        }
    }

    /// The user forgot `id`'s group in `place`, or where a letter brought it
    /// from, by the walk's account.
    fn dead_in(&self, place: &str, table: &[NameView], id: &str) -> bool {
        let Some(root) = root(table, id) else {
            return false;
        };
        self.forgot_in(place, table, &root)
            || (table.iter())
                .filter(|n| self::root(table, &n.id).as_deref() == Some(&root))
                .any(|n| (self.came_dead).contains(&(place.to_owned(), n.id.to_string())))
    }

    /// What a Ready letter sends holds no word its Project's names list
    /// holds or a replaced name shows in any letter of its place, as
    /// written or in capitals, nor a lone word of a person's, unless the
    /// user marked it Not a name, or kept it in an Unfiled letter, as many
    /// times in the letter. An alias where the letter replaced a name is no
    /// word of a name, whatever it spells.
    fn sends_no_word_the_user_did_not_mark(
        &self,
        letter: &str,
        body: &str,
        views: &Views,
    ) -> Result<(), Broken> {
        let home = self.place_of(letter);
        let places = &views[letter];
        // Decision 11: only an Unfiled letter's Keep lets a word leave.
        let unfiled = self.letters.home(letter).is_none();
        let mut marked: Vec<(&str, Option<usize>)> = (places.iter())
            .filter(|p| unfiled && p.state == MentionState::Kept)
            .map(|p| (p.words.as_str(), Some(1)))
            .collect();
        let not_names = self.not_names.get(letter).into_iter().flatten();
        marked.extend(not_names.map(|(words, times)| (words.as_str(), *times)));
        // The body less the aliases its replaced names stand as.
        let snapshot = self.letters.open[letter].snapshot().unwrap();
        let mut rest = body.to_owned();
        if snapshot.text == body {
            // Only where the text holds the mention's alias (reader O,
            // item 2): a Replaced range showing words is no alias.
            for m in mentions(&self.letters.open[letter]).iter().rev() {
                let at = m.range.start as usize..m.range.end as usize;
                let alias = m
                    .alias
                    .as_deref()
                    .filter(|a| rest.get(at.clone()) == Some(*a));
                if m.state == MentionState::Replaced && alias.is_some() {
                    rest.replace_range(at.clone(), &" ".repeat(at.len()));
                }
            }
        }
        let mut known: BTreeSet<String> = (views.iter())
            .filter(|(other, _)| self.place_of(other) == home)
            .flat_map(|(_, places)| places)
            .filter(|p| p.state == MentionState::Replaced && !p.forgotten)
            .map(|p| p.words.clone())
            .collect();
        if let Some(project) = self.letters.home(letter) {
            let listed = self
                .letters
                .vault
                .project_names(self.letters.projects[project].clone());
            let listed = listed.unwrap().into_iter().filter(|name| !name.forgotten);
            known.extend(listed.flat_map(|name| name.wordings));
        }
        // As written, and in capitals.
        let count = |text: &str, word: &str| {
            let upper = word.to_uppercase();
            match upper == word {
                true => whole_words(text, word),
                false => whole_words(text, word) + whole_words(text, &upper),
            }
        };
        for words in &known {
            let words = words.as_str();
            for word in words_of(words) {
                let every =
                    |(m, times): &&(&str, Option<usize>)| times.is_none() && count(m, &word) > 0;
                if marked.iter().any(|m| every(&m)) {
                    continue;
                }
                let marked: usize = (marked.iter())
                    .map(|(m, times)| count(m, &word) * times.unwrap_or(0))
                    .sum();
                if count(&rest, &word) > marked {
                    let what = format!("{letter}: {word:?} in {body:?}");
                    return Err(("an exit sends no word the user did not mark", what));
                }
            }
            // A name hidden in part leaves the rest of it, but for a title.
            let text = &self.texts[letter];
            let replaced: Vec<&Place> = (places.iter())
                .filter(|p| p.state == MentionState::Replaced)
                .collect();
            let found = (text.match_indices(words)).map(|(at, _)| at..at + words.len());
            for at in found {
                if !replaced
                    .iter()
                    .any(|p| p.at.start < at.end && at.start < p.at.end)
                {
                    continue;
                }
                let hidden = |i: usize| replaced.iter().any(|p| p.at.contains(&i));
                let rest: String = (text[at.clone()].char_indices())
                    .map(|(i, c)| if hidden(at.start + i) { ' ' } else { c })
                    .collect();
                let named = (rest.split(|c: char| !c.is_alphanumeric()))
                    .any(|w| !w.is_empty() && !TITLES.contains(&w));
                if named {
                    let what = format!("{letter}: {rest:?} of {words:?} in {body:?}");
                    return Err(("an exit sends no word the user did not mark", what));
                }
            }
        }
        Ok(())
    }

    /// Decision 9 with corrections 2 and 3: a reply to text read in
    /// `place`, pasted in letter `by`'s box (none for its Project's), takes
    /// a vote for each alias from each exit made under `place`'s table, or
    /// recorded there, or by a letter there now, or by `by`: for the name it carried, but one
    /// made elsewhere by another letter votes for no one where `place`'s
    /// table gives the alias to another group. A vote whose name was one
    /// with others at the exit and is not one with each of them there now
    /// (apart, forgotten, or never held) is for no one (Decision 107), as is
    /// one for an alias its letter only said. No
    /// vote, or votes for names apart there now, or a forgotten name: no
    /// one. Votes for one group live there: one of its wordings. Answers
    /// the name each alias is bound to, if any.
    fn a_reply_restores_what_its_exits_carried(
        &self,
        place: &str,
        by: Option<&str>,
        aliases: &[String],
        read: &[&str],
    ) -> Result<Vec<Option<String>>, Broken> {
        let table = self.table(place);
        let here = |letter: &str| self.place_of(letter) == place;
        // A Project keeps what it recorded, though the letter has left.
        let kept = |c: &Carried| c.place == place || c.recorded == place;
        let speaks = |c: &&Carried| kept(c) || here(&c.letter) || by == Some(&c.letter);
        let mut bound = Vec::new();
        for (alias, read) in aliases.iter().zip(read) {
            let key = &spelled(alias);
            let held = holder(&table, key).and_then(|id| root(&table, &id));
            let said = (self.copies.iter().filter(speaks))
                .flat_map(|c| &c.typed)
                .filter(|typed| spelled(typed) == *key);
            let votes: Vec<Option<String>> = (self.copies.iter().filter(speaks))
                .flat_map(|c| (c.aliases.iter().zip(&c.with)).map(move |a| (c, a)))
                .filter(|(_, ((a, ..), _))| a == key)
                .map(|(c, ((_, _, id), with))| {
                    let own = c.place == place || by == Some(&c.letter);
                    let other = held
                        .as_ref()
                        .is_some_and(|held| root(&table, id).as_ref() != Some(held));
                    let apart = (with.iter()).any(|other| {
                        let live = (table.iter()).any(|n| *n.id == **other && !n.forgotten);
                        !live || root(&table, other) != root(&table, id)
                    });
                    ((own || !other) && !apart).then(|| id.clone())
                })
                .chain(said.map(|_| None))
                .collect();
            let roots: BTreeSet<Option<String>> = (votes.iter())
                .map(|vote| vote.as_ref().and_then(|id| root(&table, id)))
                .collect();
            let one = match (roots.len(), roots.first()) {
                (1, Some(Some(root))) => Some(root.clone()),
                _ => None,
            };
            let what = || format!("{alias} reads {read:?} in {place}, votes {votes:?}");
            let Some(root) = one else {
                if *read != alias {
                    let rule = match votes.is_empty() {
                        true => "a reply restores only what an exit carried",
                        false => "a reply restores no one where its exits disagree",
                    };
                    return Err((rule, what()));
                }
                bound.push(None);
                continue;
            };
            let words: BTreeSet<&str> = (table.iter())
                .filter(|n| self::root(&table, &n.id).as_ref() == Some(&root))
                .flat_map(|n| n.wordings.iter().map(|(_, w)| &**w))
                .collect();
            let forgot_here = self.forgot_in(place, &table, &root);
            match (*read != alias, self.dead_in(place, &table, &root)) {
                (true, _) if forgot_here => {
                    return Err(("a reply restores no forgotten person", what()));
                }
                (true, _) if !words.contains(read) => {
                    return Err(("a reply restores the person its exits carried", what()));
                }
                // An alias spelled as one of its person's own words reads
                // the same restored or not.
                (false, false) if !words.contains(alias.as_str()) => {
                    return Err(("a reply restores the name every exit carried", what()));
                }
                _ => {}
            }
            bound.push(Some(root));
        }
        Ok(bound)
    }

    /// The one place mdoc picks for a reply with an alias (`reply_places`)
    /// restores it only to a person every copy that carried it carried: a
    /// copy that place does not speak for leaves none to pick (reader AB on
    /// #2027). It reads no copy of a letter erased since.
    fn a_place_picked_reads_no_one_else(&self) -> Result<(), Broken> {
        let store = self.letters.vault.store();
        let copies = || (self.copies.iter()).filter(|c| self.letters.open.contains_key(&c.letter));
        let aliases: BTreeSet<&String> =
            (copies().flat_map(|c| c.aliases.iter().map(|(alias, ..)| alias))).collect();
        // Each alias as written, a numbered one spelled loosely too, and
        // beside each other alias (readers AC and AD on #2027).
        let mut replies: Vec<(&String, String, String)> = Vec::new();
        for alias in &aliases {
            replies.push((alias, alias.to_string(), format!("{alias} called.")));
            if mdoc_pii::restore::parse_alias(alias).is_some() {
                let loose = alias.replace('_', " ");
                replies.push((alias, loose.clone(), format!("{loose} called.")));
            }
            for beside in aliases.iter().filter(|beside| *beside != alias) {
                let reply = format!("{alias} met {beside}.");
                replies.push((alias, alias.to_string(), reply));
            }
        }
        for (alias, written, reply) in replies {
            let places = store.reply_places(&reply).unwrap();
            let [place] = places.as_slice() else {
                continue;
            };
            let (read, _) = store.restore_text(place, &reply).unwrap();
            if read.text.starts_with(&written) {
                continue;
            }
            let owner = match place {
                mdoc_vault::SharedFrom::Project(id) => mdoc_vault::Owner::Project(id.clone()),
                mdoc_vault::SharedFrom::Document(id) => mdoc_vault::Owner::Document(id.clone()),
            };
            let table = Names::names(store.names(&owner).unwrap().as_ref());
            let carried = copies()
                .flat_map(|c| &c.aliases)
                .filter(|(a, ..)| a == alias);
            let said = (copies().flat_map(|c| &c.typed)).filter(|typed| spelled(typed) == *alias);
            let people: BTreeSet<Option<String>> = carried
                .map(|(.., id)| root(&table, id))
                .chain(said.map(|_| None))
                .collect();
            if people.len() != 1 || people.contains(&None) {
                let what = format!("{alias} reads {:?} in {place:?}, of {people:?}", read.text);
                return Err(("a place picked reads no one else", what));
            }
        }
        Ok(())
    }

    /// The user forgot a name of `root`'s group in `place`'s table.
    fn forgot_in(&self, place: &str, table: &[NameView], root: &str) -> bool {
        (table.iter())
            .filter(|n| self::root(table, &n.id).as_deref() == Some(root))
            .any(|n| self.forgot.contains(&(place.to_owned(), n.id.to_string())))
    }

    /// The user decided whose the words in `named` are, and all that the
    /// same name had.
    fn decide(&mut self, named: &str, before: &Views) {
        for word in named.split('|') {
            let word = word.split('#').next().unwrap();
            let places = || before.values().flatten();
            let of: BTreeSet<&str> = (places())
                .filter(|p| p.words == word)
                .map(|p| p.alias.as_str())
                .collect();
            (self.decided).extend(
                (places().filter(|p| of.contains(p.alias.as_str()))).map(|p| p.words.clone()),
            );
            self.decided.insert(word.into());
        }
    }

    fn place_of(&self, letter: &str) -> String {
        (self.letters.home(letter)).map_or(letter.into(), |home| home.to_string())
    }

    /// Takes down which words each alias shows after a step: not those that
    /// only the step undone showed, nor those it corrected.
    fn read_now(&mut self, letter: &str, act: &str, before: &Views, after: &Views, marks: Marks) {
        let (verb, rest) = act.split_once(' ').unwrap_or((act, ""));
        if verb == "undo"
            && let Some(at) = self.steps.iter().rposition(|(of, ..)| of == letter)
        {
            let step = self.steps.remove(at);
            self.read.retain(|word| !step.1.contains(word));
            self.not_names.insert(letter.into(), step.2.clone());
            self.redo.push(step);
        }
        if verb == "redo"
            && let Some(at) = self.redo.iter().rposition(|(of, ..)| of == letter)
        {
            let step = self.redo.remove(at);
            self.read.extend(step.1.iter().cloned());
            self.not_names.insert(letter.into(), step.3.clone());
            self.steps.push(step);
        }
        if verb == "fix" {
            let was = rest.split(['#', '|']).next().unwrap();
            let home = self.place_of(letter);
            self.read
                .retain(|(of, _, words)| *of != home || words != was);
        }
        let mut shows = Vec::new();
        for (name, places) in after {
            let home = self.place_of(name);
            let shown = places.iter().filter(|p| !p.forgotten);
            shows.extend(shown.map(|p| (home.clone(), p.alias.clone(), p.words.clone())));
            // Renamed, or merged: the new alias has what the old one had.
            if ["rename", "rename-one", "list-rename", "merge", "same-all"].contains(&verb) {
                for (was, now) in before[name].iter().zip(places) {
                    let had = (self.read.iter())
                        .filter(|(of, alias, _)| *of == home && *alias == was.alias)
                        .map(|(_, _, words)| (home.clone(), now.alias.clone(), words.clone()));
                    shows.extend(had);
                }
            }
        }
        shows.retain(|word| self.read.insert(word.clone()));
        match ["reopen", "move", "back", "unfile", "delete"].contains(&verb) {
            // Opened again, it has nothing to undo.
            true => self.steps.retain(|(of, ..)| of != letter),
            false if ["scan", "undo", "redo", "forget", "unmerge"].contains(&verb) => {}
            false => {
                let now = self.not_names.get(letter).cloned().unwrap_or_default();
                self.steps.push((letter.into(), shows, marks, now));
            }
        }
    }

    /// `letter`'s text as written and as it shows now: a hand mark inside
    /// a longer name replaced shows only as that name's alias.
    fn written_in(&self, letter: &str) -> String {
        let shown = (self.letters.open.get(letter))
            .and_then(|session| session.snapshot().ok())
            .map(|snapshot| snapshot.text)
            .unwrap_or_default();
        let written = self.texts.get(letter).cloned().unwrap_or_default();
        written + "\n" + &shown
    }

    /// The wording ids its copies and replies carried in, where `letter` is
    /// now: those of each name they carried, and of the group head each
    /// shows as, whose wording a record brings (Decision 4); never of a
    /// name between, nor one an alias was only one with.
    fn carried_wordings(&self, letter: &str) -> BTreeSet<String> {
        let table = self.table(&self.place_of(letter));
        let copies = self.copies.iter().filter(|c| c.letter == letter);
        let mut names: BTreeSet<String> = copies
            .flat_map(|c| c.aliases.iter().map(|(_, _, id)| id.clone()))
            .collect();
        let replies = self
            .replies
            .iter()
            .filter(|r| r.by.as_deref() == Some(letter));
        names.extend(replies.flat_map(|r| r.bound.iter().flatten().cloned()));
        let heads: Vec<String> = names.iter().filter_map(|id| root(&table, id)).collect();
        names.extend(heads);
        (table.iter())
            .filter(|n| names.contains(&*n.id))
            .flat_map(|n| n.wordings.iter().map(|(id, _)| id.to_string()))
            .collect()
    }

    /// #1781: a move makes the table it lands in hold no wording its letter
    /// does not place (in its text as written or shown, as a whole word)
    /// nor carried in, unless that table held it already: a name that
    /// comes only by a link comes without one (readers T and U on #2014: a
    /// copy's `with` name came with its wording and joined Sale's own Ann).
    fn a_move_brings_only_what_its_letter_uses(
        &self,
        letter: &str,
        to: &str,
        held: &BTreeSet<String>,
        carried: &BTreeSet<String>,
    ) -> Result<(), Broken> {
        let text = self.written_in(letter);
        let placed = |words: &str| {
            (text.match_indices(words)).any(|(at, _)| {
                let before = text[..at].chars().next_back();
                let after = text[at + words.len()..].chars().next();
                !before.is_some_and(char::is_alphanumeric)
                    && !after.is_some_and(char::is_alphanumeric)
            })
        };
        let table = self.table(to);
        let brought: Vec<String> = (table.iter())
            .filter(|n| !n.forgotten)
            .flat_map(|n| n.wordings.iter().map(move |(id, words)| (n, id, words)))
            .filter(|(_, id, words)| {
                !held.contains(&**id) && !carried.contains(&**id) && !placed(words)
            })
            .map(|(n, _, words)| format!("{} {words:?}", n.alias))
            .collect();
        match brought.is_empty() {
            true => Ok(()),
            false => {
                let what = format!("{letter} brought {brought:?} to {to}");
                Err(("a move brings no name its letter does not use", what))
            }
        }
    }

    /// Nothing joins two people or splits one but an action that says so; in
    /// another letter, only one on the names themselves.
    fn one_person_stays_one(
        &self,
        acted: &str,
        act: &str,
        before: &Views,
        after: &Views,
    ) -> Result<(), Broken> {
        let verb = act.split(' ').next().unwrap();
        // Same person is a merge where another letter knows the other name.
        let names = [
            "merge",
            "same-all",
            "unmerge",
            "undo",
            "redo",
            "move",
            "back",
            "unfile",
            "delete",
            "answer-same",
        ];
        let here = [
            "scan",
            "mark",
            "fix",
            "new",
            "same",
            "rename-one",
            "not",
            "org-one",
        ];
        for (letter, was) in before {
            if names.contains(&verb) || (letter == acted && here.contains(&verb)) {
                continue;
            }
            let now = |place: &Place| {
                (after[letter].iter())
                    .find(|p| p.at == place.at && p.state != MentionState::Kept && !p.forgotten)
                    .map(|p| p.alias.clone())
            };
            // A merge or a choice goes with the name it was made of.
            let gone = |p: &Place| {
                self.letters.forgotten(letter, &p.alias) && self.decided.contains(&p.words)
            };
            let known = |p: &&Place| p.state != MentionState::Kept && !p.forgotten && !gone(p);
            for (i, one) in was.iter().enumerate().filter(|(_, p)| known(p)) {
                for two in was[i + 1..].iter().filter(known) {
                    let (Some(a), Some(b)) = (now(one), now(two)) else {
                        continue;
                    };
                    if (one.alias == two.alias) != (a == b) {
                        let what = format!(
                            "{letter} after {act}: {} {}, {} {}, now {a}, {b}",
                            one.words, one.alias, two.words, two.alias
                        );
                        return Err(("nobody joins or splits unasked", what));
                    }
                }
            }
        }
        Ok(())
    }

    /// An action on a name, or the answer to a question, leaves everyone
    /// else the alias they had (#2083).
    fn an_action_moves_only_whom_it_names(
        &self,
        acted: &str,
        act: &str,
        before: &Views,
        after: &Views,
    ) -> Result<(), Broken> {
        let (verb, rest) = act.split_once(' ').unwrap_or((act, ""));
        let names = [
            "not",
            "not-one",
            "keep",
            "keep-one",
            "org",
            "org-one",
            "replace",
            "replace-one",
            "answer-same",
            "answer-other",
            "all",
        ];
        if !names.contains(&verb) {
            return Ok(());
        }
        let named = self.mention_of(before, acted, rest);
        for (letter, was) in before {
            for one in was.iter().filter(|p| !p.forgotten && !p.alias.is_empty()) {
                // An answer names its own place, every other action a name.
                let is_it = named.as_ref().is_some_and(|named| match verb {
                    "answer-same" | "answer-other" => *letter == acted && one.at == named.at,
                    _ => one.alias == named.alias,
                });
                // One forgotten in the table is named anew, perhaps as
                // somebody known there.
                let is_it = is_it
                    || self.letters.forgotten(letter, &one.alias)
                    || named
                        .as_ref()
                        .is_some_and(|n| self.letters.forgotten(acted, &n.alias));
                let now = (after[letter].iter()).find(|p| p.at == one.at && !p.forgotten);
                // The other name, known in another letter, goes with it.
                let is_it = is_it || verb == "answer-same" && letter != acted;
                // One still asked about has no alias of its own yet.
                let asks = |p: &Place| {
                    let half =
                        (OTHERS.iter()).any(|o| self.texts[letter][..p.at.start].ends_with(o));
                    half && p.state == MentionState::Proposed
                };
                if let Some(now) = now
                    && !is_it
                    && !asks(now)
                    && now.alias != one.alias
                {
                    let what = format!(
                        "{letter} after {act}: {} {} is {}",
                        one.words, one.alias, now.alias
                    );
                    return Err(("an action moves only whom it names", what));
                }
            }
        }
        Ok(())
    }

    /// Notes a step of `letter` that itself takes a surname alone.
    fn halve(&mut self, letter: &str, verb: &str, rest: &str) {
        let lone = |words: &str| !words.is_empty() && !words.contains(' ');
        let (one, other) = rest.split_once('|').unwrap_or((rest, ""));
        let takes = match verb {
            "scan" | "mark" => rest.split('|').any(lone),
            "fix" => lone(other),
            "new" | "same" | "same-all" | "merge" | "rename" | "rename-one" | "org" | "org-one" => {
                (self.letters.mention(letter, one)).is_some_and(|m| m.doubt.is_some())
            }
            _ => false,
        };
        if takes {
            self.halved.insert(letter.into());
        }
    }

    /// No alias stands for the surname alone in somebody else's full name,
    /// but where the user acted on that very mention, or marked the surname.
    fn no_alias_stands_for_half_a_name(&self, views: &Views) -> Result<(), Broken> {
        for (letter, places) in views {
            let text = &self.texts[letter];
            let half = |p: &&Place| {
                p.state == MentionState::Replaced
                    && OTHERS
                        .iter()
                        .any(|first| text[..p.at.start].ends_with(first))
            };
            if let Some(half) = places.iter().find(half)
                && !self.halved.contains(letter)
            {
                let what = format!("{letter}: {} in {}", half.words, shown(views));
                return Err(("no alias stands for half a name", what));
            }
        }
        Ok(())
    }

    /// A lone surname still waiting, and not decided by the user, is the one
    /// full name's of its own letter that it fits.
    fn a_lone_surname_is_its_letter_s(&self, views: &Views) -> Result<(), Broken> {
        for (letter, places) in views {
            // One that two people there share stays whose it was when the
            // user takes one of them off (#2083).
            if OTHERS
                .iter()
                .any(|first| self.texts[letter].contains(first))
            {
                continue;
            }
            // An organization or an address has no surname.
            let known = |p: &&Place| {
                p.state != MentionState::Kept
                    && !p.forgotten
                    && play::category(&p.words) == Category::Person
            };
            let name = |p: &Place| -> Vec<String> {
                (p.words.split(' '))
                    .filter(|word| !TITLES.contains(word))
                    .map(str::to_owned)
                    .collect()
            };
            let lone = |p: &&Place| p.state == MentionState::Proposed && known(p);
            for lone in places.iter().filter(lone) {
                let own = name(lone);
                if own.len() != 1 || self.decided.contains(&lone.words) {
                    continue;
                }
                let full: Vec<&Place> = (places.iter().filter(known))
                    .filter(|p| name(p).len() > 1 && name(p).contains(&own[0]))
                    .collect();
                let people: BTreeSet<&str> = full.iter().map(|p| p.alias.as_str()).collect();
                if people.len() != 1 || people.contains(lone.alias.as_str()) {
                    continue;
                }
                let elsewhere = (views.iter().filter(|(other, _)| *other != letter))
                    .flat_map(|(_, places)| places)
                    .any(|p| p.alias == lone.alias && name(p).len() > 1);
                return Err((
                    match elsewhere {
                        true => "a lone surname is no other letter's",
                        false => "a lone surname is its own letter's",
                    },
                    shown(views),
                ));
            }
        }
        Ok(())
    }

    /// Each alias in a letter's text reads, in a reply, as words that it
    /// showed there.
    fn an_alias_restores_its_own_words(&self, views: &Views) -> Result<(), Broken> {
        for (letter, places) in views {
            let replaced = |p: &&Place| p.state == MentionState::Replaced && !p.forgotten;
            for alias in places.iter().filter(replaced).map(|p| &p.alias) {
                let read = self.letters.open[letter].table_reads(alias.clone());
                let read = read.unwrap().text;
                let word = (self.place_of(letter), alias.clone(), read);
                // Or the words its name read, under whichever alias it had,
                // where the letter copied it: the record brings its group
                // head's wording (Decision 4, reader U on #2014).
                let table = self.table(&self.place_of(letter));
                let here = table.iter().find(|n| n.alias == *alias);
                let is_it = |a: &String, id: &String| {
                    a == alias || here.is_some_and(|n| root(&table, id) == root(&table, &n.id))
                };
                let copied = (self.copies.iter().filter(|c| c.letter == *letter))
                    .flat_map(|c| c.aliases.iter().map(move |(a, _, id)| (c, a, id)))
                    .filter(|(_, a, id)| is_it(a, id))
                    .any(|(c, a, _)| {
                        (self.read).contains(&(c.recorded.clone(), a.clone(), word.2.clone()))
                    });
                // Without the formatting it had there, which a reply has of
                // its own.
                let read_as = |(place, a, read): &Word| {
                    (place, a) == (&word.0, alias) && mdoc_pii::view::as_read(read) == word.2
                };
                let shown_so = self.read.contains(&word) || self.read.iter().any(read_as);
                if word.2 != *alias && !shown_so && !copied {
                    let what = format!("{letter}: {alias} reads {:?} in {}", word.2, shown(views));
                    return Err(("an alias restores its own words", what));
                }
            }
        }
        Ok(())
    }

    /// A copy refused for a known word while `letter` shows nothing to act
    /// on names the step that lets it leave (#1961): Fix the words where a
    /// known wording is replaced only in part; else a reopen, which then
    /// lets the copy go or shows a proposal.
    fn refusal_names_its_remedy(
        &self,
        letter: &str,
        session: &DocumentSession,
        id: &str,
        views: &Views,
    ) -> Result<(), Broken> {
        let what = || format!("{letter}: {}", shown_one(&views[letter]));
        match session.written_out_remedy(self.letters.vault.clone()) {
            None => {
                let counted = self.letters.vault.store().written_out(id);
                Err((
                    "a refusal names its remedy",
                    format!("{} counts {counted:?}", what()),
                ))
            }
            Some(WrittenOutRemedy::FixWords { .. }) => {
                FIX_WORDS.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
            // The words it quotes are in the text, for the user to change.
            Some(WrittenOutRemedy::EditText { wording, .. }) => {
                let text = self.letters.vault.store().document(id);
                let text = text.map(|d| d.markdown).unwrap_or_default();
                match mdoc_pii::view::as_read(&text).contains(&wording)
                    || text.contains(&format!("[^{wording}"))
                {
                    true => Ok(()),
                    false => Err((
                        "a refusal names its remedy",
                        format!("{}: {wording}", what()),
                    )),
                }
            }
            // Renamed, the alias counts no more.
            Some(WrittenOutRemedy::OtherAlias { alias }) => {
                let copy = Scratch::new();
                copy_folder(self.letters.scratch.path(), copy.path());
                let vault = vault(&copy);
                let reopened = DocumentSession::new();
                (reopened.open_from_vault(vault.clone(), id.to_string()))
                    .map_err(|why| ("a letter opens", format!("{letter}: {why}")))?;
                let of = (mentions(&reopened).into_iter())
                    .find(|m| m.alias.as_ref() == Some(&alias))
                    .map(|m| m.id);
                let renamed = of.map(|mention| {
                    reopened.review(ReviewAction::Rename {
                        mention,
                        scope: Scope::All,
                        alias: "OTHER_ONE".into(),
                    })
                });
                let saved = reopened.save_into_vault(vault.clone());
                let saved = saved.map_err(|why| ("a save is never refused", why.to_string()))?;
                let left = vault.store().written_out(&saved.id);
                let still = matches!(&left, Ok(Some(mdoc_vault::WrittenOut::AsAlias { alias: a })) if *a == alias);
                match matches!(renamed, Some(Ok(_))) && !still {
                    true => Ok(()),
                    false => Err((
                        "a refusal names its remedy",
                        format!("{} asks another alias for {alias}, then {left:?}", what()),
                    )),
                }
            }
            Some(WrittenOutRemedy::Reopen) => {
                REOPENS.fetch_add(1, Ordering::Relaxed);
                let copy = Scratch::new();
                copy_folder(self.letters.scratch.path(), copy.path());
                let vault = vault(&copy);
                let reopened = DocumentSession::new();
                (reopened.open_from_vault(vault.clone(), id.to_string()))
                    .map_err(|why| ("a letter opens", format!("{letter}: {why}")))?;
                let shows = (reopened.snapshot().unwrap().mentions.iter())
                    .any(|m| m.state != MentionState::Replaced);
                let saved = reopened.save_into_vault(vault.clone());
                let saved = saved.map_err(|why| ("a save is never refused", why.to_string()))?;
                match shows || vault.text_for_ai(saved.id).is_ok() {
                    true => Ok(()),
                    false => {
                        let counted = self.letters.vault.store().written_out(id);
                        let text = vault.store().document(id).map(|d| d.markdown);
                        Err((
                            "a reopen shows what stops a copy",
                            format!("{} counts {counted:?} in {text:?}", what()),
                        ))
                    }
                }
            }
        }
    }

    /// Saved and opened again, a letter hides no less; and opened once more
    /// it is the same.
    fn opens_as_it_was(&self, views: &Views) -> Result<(), Broken> {
        let copy = Scratch::new();
        copy_folder(self.letters.scratch.path(), copy.path());
        let vault = vault(&copy);
        for (name, letter) in &self.letters.open {
            let id = letter.save_into_vault(self.letters.vault.clone());
            let id = id
                .map_err(|why| ("a save is never refused", why.to_string()))?
                .id;
            let open = || {
                let letter = DocumentSession::new();
                (letter.open_from_vault(vault.clone(), id.clone()))
                    .map_err(|why| ("a letter opens", format!("{name}: {why}")))?;
                let view = places(&letter, &self.texts[name], self.corrected);
                let view = view.map_err(|why| ("the text stays", format!("{name}: {why}")))?;
                let saved = letter.save_into_vault(vault.clone());
                saved.map_err(|why| ("a save is never refused", why.to_string()))?;
                Ok::<_, Broken>(view)
            };
            let (first, second) = (open()?, open()?);
            let what = || {
                let (first, second) = (shown_one(&first), shown_one(&second));
                format!(
                    "{name}: {} opens {first}, then {second}",
                    shown_one(&views[name])
                )
            };
            if first != second {
                return Err(("opened once more it is the same", what()));
            }
            let hidden = |view: &[Place], at: usize| {
                view.iter()
                    .any(|p| p.state != MentionState::Kept && p.at.contains(&at))
            };
            let text = &self.texts[name];
            if (0..text.len()).any(|at| hidden(&views[name], at) && !hidden(&first, at)) {
                return Err(("opened again it hides no less", what()));
            }
        }
        Ok(())
    }
}

/// The name that holds `alias` in `table`, now or before: an alias is its
/// name's for good (#1527 Decision 27).
fn holder(table: &[NameView], alias: &str) -> Option<String> {
    let before = |n: &&NameView| n.earlier.iter().any(|a| a == alias);
    (table.iter().find(|n| n.alias == alias))
        .or_else(|| table.iter().find(before))
        .map(|n| n.id.to_string())
}

/// The name a replaced mention of `words` stood for, read apart from its
/// group (reader O, item 1): the one name holding the words, else the one
/// of them in the group of the alias's holder, else that holder. Groups are
/// compared when a reply is read.
fn own_name(table: &[NameView], words: &str, alias: &str) -> Option<String> {
    let held = holder(table, alias)?;
    let group = root(table, &held);
    let holding: Vec<&NameView> = (table.iter())
        .filter(|n| !n.forgotten && n.wordings.iter().any(|(_, w)| &**w == words))
        .collect();
    // A form its letter joined to its full name, whose words another
    // person holds, is that full name's there (#2006).
    let form = |n: &NameView| {
        let full = |id: &str| table.iter().find(|m| *m.id == *id);
        root(table, &n.id) != group
            && (table.iter())
                .filter(|m| !m.forgotten && root(table, &m.id) == group)
                .chain(full(&held))
                .any(|m| (m.wordings.iter()).any(|(_, w)| w.split(' ').any(|word| word == words)))
    };
    match holding.as_slice() {
        [one] if form(one) => Some(held),
        [one] => Some(one.id.to_string()),
        many => (many.iter())
            .find(|n| root(table, &n.id) == group)
            .map_or(Some(held), |n| Some(n.id.to_string())),
    }
}

/// The name `id`'s group shows as in `table`: the end of its links.
fn root(table: &[NameView], id: &str) -> Option<String> {
    let mut at = table.iter().find(|n| *n.id == *id)?;
    for _ in 0..table.len() {
        match &at.merged_into {
            Some(next) => at = table.iter().find(|n| n.id == *next)?,
            None => return Some(at.id.to_string()),
        }
    }
    None
}

/// The words an exit may not send of `words`: all of it, and each lone
/// word of a person's name of two words or more that reads as a name.
fn words_of(words: &str) -> Vec<String> {
    let mut all = vec![words.to_owned()];
    let parts: Vec<&str> = (words.split_whitespace())
        .map(|w| w.trim_matches(|c: char| !c.is_alphabetic()))
        .filter(|w| !w.is_empty() && !TITLES.contains(w))
        .collect();
    if parts.len() > 1 && play::category(words) == Category::Person {
        let name_like = |w: &&&str| w.chars().count() >= 3 && w.starts_with(char::is_uppercase);
        all.extend(parts.iter().filter(name_like).map(|w| w.to_string()));
    }
    all
}

/// How often `word` stands in `text` as words of its own.
fn whole_words(text: &str, word: &str) -> usize {
    let part = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    (text.match_indices(word))
        .filter(|(at, _)| {
            !part(text[..*at].chars().next_back()) && !part(text[at + word.len()..].chars().next())
        })
        .count()
}

fn shown_one(places: &[Place]) -> String {
    let each = places.iter().map(|p| {
        let state = match (p.state, p.forgotten) {
            (_, true) => "(forgotten)",
            (MentionState::Proposed, _) => "?",
            (MentionState::Kept, _) => "(kept)",
            (MentionState::Replaced, _) => "",
        };
        format!("{}={}{state}", p.words, p.alias)
    });
    each.collect::<Vec<_>>().join(" ")
}

fn shown(views: &Views) -> String {
    (views.iter())
        .map(|(letter, places)| format!("{letter}: {}", shown_one(places)))
        .collect::<Vec<_>>()
        .join(" | ")
}

fn copy_folder(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let to = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy_folder(&entry.path(), &to),
            false => drop(std::fs::copy(entry.path(), to).unwrap()),
        }
    }
}

const PANICS: &str = "no step panics";

/// [`walk`], a panic in it a find as any other.
fn tried(steps: &[String]) -> (Option<Broken>, String) {
    std::panic::catch_unwind(|| walk(steps)).unwrap_or_else(|panic| {
        let what = (panic.downcast_ref::<String>().cloned())
            .or_else(|| panic.downcast_ref::<&str>().map(|what| what.to_string()));
        (Some((PANICS, what.unwrap_or_default())), String::new())
    })
}

/// Plays `steps`: what broke, if anything, and how each step left it.
fn walk(steps: &[String]) -> (Option<Broken>, String) {
    let mut walk = Walk::new();
    let only = std::env::var("MDOC_WALK_RULE").unwrap_or_default();
    let broken = steps.iter().find_map(|step| {
        let broken = walk
            .play(step)
            .err()
            .filter(|(rule, _)| rule.contains(&only))?;
        Some(broken)
    });
    (broken, walk.log)
}

/// `steps` without those that `rule` breaks without too.
fn shortened(mut steps: Vec<String>, rule: &str) -> Vec<String> {
    loop {
        let before = steps.len();
        for at in (0..before).rev() {
            let mut fewer = steps.clone();
            let gone = fewer.remove(at);
            let letter = gone.split(": ").next().unwrap();
            let is_of = |step: &String| step.split(": ").next() == Some(letter);
            let begins = [": doc ", ": draft ", ": early"]
                .iter()
                .any(|begin| gone.contains(begin));
            if begins && fewer.iter().any(is_of) {
                continue;
            }
            if tried(&fewer).0.is_some_and(|(broke, _)| broke == rule) {
                steps = fewer;
            }
        }
        if steps.len() == before {
            return steps;
        }
    }
}

fn number(name: &str, or: u64) -> u64 {
    (std::env::var(name).ok()).map_or(or, |value| value.parse().unwrap())
}

/// The short run in parts that run side by side, each a share of
/// [`KNOWN`] and of the fixed seeds: one test of all of them passes
/// nextest's two minutes on a hosted Windows runner. A long run, or a
/// script, is the first part's.
mod no_sequence_of_steps_names_anyone_wrong {
    const PARTS: u64 = 8;

    #[test]
    fn part_1() {
        super::part(0, PARTS);
    }

    #[test]
    fn part_2() {
        super::part(1, PARTS);
    }

    #[test]
    fn part_3() {
        super::part(2, PARTS);
    }

    #[test]
    fn part_4() {
        super::part(3, PARTS);
    }

    #[test]
    fn part_5() {
        super::part(4, PARTS);
    }

    #[test]
    fn part_6() {
        super::part(5, PARTS);
    }

    #[test]
    fn part_7() {
        super::part(6, PARTS);
    }

    #[test]
    fn part_8() {
        super::part(7, PARTS);
    }
}

fn part(part: u64, parts: u64) {
    let long = (["MDOC_WALK_COUNT", "MDOC_WALK_SEED", "MDOC_WALK_JOBS"].iter())
        .any(|name| std::env::var_os(name).is_some());
    if let Ok(script) = std::env::var("MDOC_WALK_SCRIPT") {
        if part == 0 {
            let steps: Vec<String> = script.split(" / ").map(str::to_owned).collect();
            let (broken, log) = tried(&steps);
            println!("{log}{broken:?}");
        }
        return;
    }
    if long && part > 0 {
        return;
    }
    let play = |script: &str| tried(&script.split(" / ").map(str::to_owned).collect::<Vec<_>>());
    let (skip, step) = match long {
        true => (0, 1),
        false => (part as usize, parts as usize),
    };
    // A run of one rule alone (`MDOC_WALK_RULE`) sees no other rule break.
    let one_rule = std::env::var_os("MDOC_WALK_RULE").is_some();
    for (script, rule, issue) in KNOWN.iter().skip(skip).step_by(step).filter(|_| !one_rule) {
        let broken = play(script).0.map(|(rule, _)| rule);
        assert_eq!(broken, Some(*rule), "#{issue}, fixed? {script}");
    }
    for (script, says, issue) in KNOWN_PANICS.iter().skip(skip).step_by(step) {
        let broken = play(script).0;
        let known = Some((PANICS, says.to_string()));
        assert_eq!(broken, known, "#{issue}, fixed? {script}");
    }
    for (script, issue) in FIXED.iter().skip(skip).step_by(step) {
        let broken = play(script).0;
        assert_eq!(broken, None, "#{issue} again: {script}");
    }
    // The short run's 64 seeds break no rule. A find is shortened before
    // it is matched against [`KNOWN`].
    let (first, count, jobs) = match long {
        true => (
            number("MDOC_WALK_SEED", 0),
            number("MDOC_WALK_COUNT", 1000),
            number("MDOC_WALK_JOBS", 4),
        ),
        false => (part * 8, 8, 2),
    };
    let next = AtomicU64::new(first);
    let found = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    if seed >= first + count {
                        break;
                    }
                    let steps = sequence(seed);
                    if let Some((rule, _)) = tried(&steps).0 {
                        let steps = shortened(steps, rule);
                        let script = steps.join(" / ");
                        let (broken, log) = tried(&steps);
                        let what = broken.map(|(_, what)| what).unwrap_or_default();
                        let panic = |(known, says, _): &(&str, &str, u32)| {
                            *known == script && rule == PANICS && *says == what
                        };
                        if KNOWN.iter().any(|(known, ..)| *known == script)
                            || KNOWN_PANICS.iter().any(panic)
                        {
                            continue;
                        }
                        println!("### {seed} {rule}\n{script}\n{log}  => {what}\n");
                        found.lock().unwrap().push((seed, rule));
                    }
                }
            });
        }
    });
    if long {
        let (copies, unmarked) = (
            COPIES.load(Ordering::Relaxed),
            UNMARKED.load(Ordering::Relaxed),
        );
        println!("copies for AI {copies}, refused for a word the user did not mark {unmarked}");
        println!(
            "refused with nothing shown: Fix the words {}, reopen {}",
            FIX_WORDS.load(Ordering::Relaxed),
            REOPENS.load(Ordering::Relaxed)
        );
    }
    let found = found.into_inner().unwrap();
    assert!(found.is_empty(), "{found:?}");
}
