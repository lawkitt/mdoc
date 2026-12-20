//! Random steps in up to three letters of one Project, and what must hold
//! after each one, whoever is named how. A short run goes with the other
//! tests. Any of `MDOC_WALK_COUNT` sequences (1,000), from `MDOC_WALK_SEED`
//! (0), `MDOC_WALK_JOBS` at a time (4), makes a long one, which plays every
//! known case too; `MDOC_WALK_RULE` checks one rule alone.
//! What it finds it prints shortened, as a script to play again
//! (`MDOC_WALK_SCRIPT`) and to pin: in [`KNOWN`] while its issue is open,
//! then in [`FIXED`].
use super::{
    play::{Letters, Undone, mentions},
    *,
};
use crate::document_session::snapshot::{Mention, MentionState};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    sync::atomic::{AtomicU64, Ordering},
};

/// Letters that share names, each with the words a scan or a user may take.
const LETTERS: [(&str, &[&str]); 8] = [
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
];
const TITLES: [&str; 2] = ["Mr", "Ms"];

/// A step by which the user decides whose the words are that it names.
const DECIDES: [&str; 14] = [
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
    "list-merge",
    "unmerge",
];

/// Sequences that still break a rule, each with it and its open issue. One
/// the short run meets passes as the same steps alone, never by its rule.
const KNOWN: [(&str, &str, u32); 9] = [
    (
        "B: doc Lee Kim ran. Lee sat. / B: scan Kim|Kim|Lee Kim / B: keep Lee Kim \
         / B: forget Lee Kim / B: replace-one Lee Kim",
        "a save is never refused",
        2005,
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
    (
        "A: doc Mr Ann Lee met Bob. Lee paid. / A: scan Ann|Lee / A: mark Mr Ann Lee \
         / A: scan Ann Lee / A: undo",
        "a lone surname is its own letter's",
        2007,
    ),
];

/// Sequences that broke a rule until their issue was fixed: each breaks
/// none now.
const FIXED: [(&str, u32); 5] = [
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
        2007,
    ),
    (
        "A: doc Mr Ann Lee met Bob. Lee paid. \
         / B: doc Mr Ann Lee came. Mr Ann Lee ran. Alex sat. \
         / B: scan Ann Lee|Ann Lee|Ann Lee / A: scan Lee|Bob|Ann Lee / B: mark Mr Ann Lee \
         / A: forget Ann Lee / A: all / B: undo",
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

/// The steps of `seed`, each with its letter: `A: scan Ann Lee|Bob`.
fn sequence(seed: u64) -> Vec<String> {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9));
    let near = [&[0, 1, 2][..], &[0, 4, 5], &[3, 4], &[6, 7]][random.below(4)];
    let names = &["A", "B", "C"][..1 + random.below(3)];
    let mut letters = Vec::new();
    let mut steps = Vec::new();
    for name in names {
        let (text, words) = LETTERS[near[random.below(near.len())]];
        letters.push((name, text, words, false));
        steps.push(format!("{name}: doc {text}"));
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
            36 => format!("rename {one}|C{at}"),
            37 => ["move", "back", "unfile"][random.below(3)].into(),
            38 => format!("unmerge {}", plain(&one)),
            _ => "reopen".into(),
        };
        steps.push(format!("{name}: {step}"));
        if (4..=36).contains(&verb) && random.below(3) == 0 {
            steps.push(format!("{name}: undo"));
            steps.push(format!("{name}: redo"));
        }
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

struct Walk {
    letters: Letters,
    texts: BTreeMap<String, String>,
    /// Whether Fix the words was used in any letter.
    corrected: bool,
    /// Words the user decided whose they are, in any letter.
    decided: BTreeSet<String>,
    /// The words each alias showed, by its Project, or its letter Unfiled.
    read: BTreeSet<Word>,
    /// What each step that Undo can take back added to `read`, with its letter.
    steps: Vec<(String, Vec<Word>)>,
    /// The steps an Undo took back, for Redo.
    redo: Vec<(String, Vec<Word>)>,
    /// The letter whose Undo was the last step, and all letters before it.
    undone: Option<(String, Views)>,
    log: String,
}

impl Walk {
    fn views(&self) -> Result<Views, Broken> {
        (self.letters.open.iter())
            .map(|(name, letter)| {
                let places = places(letter, &self.texts[name], self.corrected);
                let places = places.map_err(|why| ("the text stays", format!("{name}: {why}")))?;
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
        let (verb, rest) = act.split_once(' ').unwrap_or((act, ""));
        let before = self.views()?;
        self.corrected |= verb == "fix";
        match self.letters.play(letter, act) {
            Ok(()) => {}
            Err(Undone::Missing) => return Ok(false),
            // What the user may ask and mdoc may decline; a save after it
            // may not be refused.
            Err(Undone::Refused(why)) => {
                let may = DECIDES.contains(&verb) || verb == "forget";
                (self.letters.play(letter, "save"))
                    .map_err(|saved| ("a save is never refused", format!("{why}, {saved:?}")))?;
                return match may {
                    true => Ok(false),
                    false => Err(("an action is never refused", format!("{verb}: {why}"))),
                };
            }
        }
        let after = self.views()?;
        if DECIDES.contains(&verb) {
            self.decide(rest, &before);
        }
        if ["all", "replace", "replace-one"].contains(&verb) {
            // Its name accepted.
            let is_replaced = |p: &&Place| p.state == MentionState::Replaced;
            let words = after[letter].iter().filter(is_replaced);
            self.decided.extend(words.map(|p| p.words.clone()));
        }
        self.log += &format!("  {step:<34} {}\n", shown(&after));
        self.read_now(letter, act, &before, &after);
        self.one_person_stays_one(letter, act, &before, &after)?;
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
    fn read_now(&mut self, letter: &str, act: &str, before: &Views, after: &Views) {
        let (verb, rest) = act.split_once(' ').unwrap_or((act, ""));
        if verb == "undo"
            && let Some(at) = self.steps.iter().rposition(|(of, _)| of == letter)
        {
            let step = self.steps.remove(at);
            self.read.retain(|word| !step.1.contains(word));
            self.redo.push(step);
        }
        if verb == "redo"
            && let Some(at) = self.redo.iter().rposition(|(of, _)| of == letter)
        {
            let step = self.redo.remove(at);
            self.read.extend(step.1.iter().cloned());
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
            if ["rename", "rename-one", "merge", "same-all"].contains(&verb) {
                for (was, now) in before[name].iter().zip(places) {
                    let had = (self.read.iter())
                        .filter(|(of, alias, _)| *of == home && *alias == was.alias)
                        .map(|(_, _, words)| (home.clone(), now.alias.clone(), words.clone()));
                    shows.extend(had);
                }
            }
        }
        shows.retain(|word| self.read.insert(word.clone()));
        match ["reopen", "move", "back", "unfile"].contains(&verb) {
            // Opened again, it has nothing to undo.
            true => self.steps.retain(|(of, _)| of != letter),
            false if ["scan", "undo", "redo", "forget", "unmerge"].contains(&verb) => {}
            false => self.steps.push((letter.into(), shows)),
        }
    }

    /// Nothing joins two people or splits one but an action that says so; in
    /// another letter, only one on the names themselves. Opened again, a
    /// letter may join a proposal nobody decided to its one full name that
    /// it fits.
    fn one_person_stays_one(
        &self,
        acted: &str,
        act: &str,
        before: &Views,
        after: &Views,
    ) -> Result<(), Broken> {
        let verb = act.split(' ').next().unwrap();
        let names = [
            "merge", "same-all", "unmerge", "undo", "redo", "move", "back", "unfile",
        ];
        let here = ["scan", "mark", "fix", "new", "same", "rename-one", "not"];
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
                    let joins = |p: &&Place| {
                        p.alias == a || joins_its_full_name(p, &a, &after[letter], &self.decided)
                    };
                    let opened = verb == "reopen" && letter == acted;
                    if a == b && opened && [one, two].iter().all(joins) {
                        continue;
                    }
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

    /// A lone surname still waiting, and not decided by the user, is the one
    /// full name's of its own letter that it fits.
    fn a_lone_surname_is_its_letter_s(&self, views: &Views) -> Result<(), Broken> {
        for (letter, places) in views {
            let known = |p: &&Place| p.state != MentionState::Kept && !p.forgotten;
            for lone in (places.iter()).filter(|p| p.state == MentionState::Proposed) {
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
                let read = self.letters.open[letter].restore_reply(alias.clone());
                let read = read.unwrap().text;
                let word = (self.place_of(letter), alias.clone(), read);
                if word.2 != *alias && !self.read.contains(&word) {
                    let what = format!("{letter}: {alias} reads {:?} in {}", word.2, shown(views));
                    return Err(("an alias restores its own words", what));
                }
            }
        }
        Ok(())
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

/// Plays `steps`: what broke, if anything, and how each step left it.
fn walk(steps: &[String]) -> (Option<Broken>, String) {
    let mut walk = Walk {
        letters: Letters::new(),
        texts: BTreeMap::new(),
        corrected: false,
        decided: BTreeSet::new(),
        read: BTreeSet::new(),
        steps: Vec::new(),
        redo: Vec::new(),
        undone: None,
        log: String::new(),
    };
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
            if gone.contains(": doc ") && fewer.iter().any(is_of) {
                continue;
            }
            if walk(&fewer).0.is_some_and(|(broke, _)| broke == rule) {
                steps = fewer;
            }
        }
        if steps.len() == before {
            return steps;
        }
    }
}

/// Its words but titles.
fn name(p: &Place) -> Vec<String> {
    (p.words.split(' '))
        .filter(|word| !TITLES.contains(word))
        .map(str::to_owned)
        .collect()
}

/// Whether `p`, a proposal nobody `decided`, fits a full name of `places`,
/// its letter's, and all those it fits are `alias`.
fn joins_its_full_name(
    p: &Place,
    alias: &str,
    places: &[Place],
    decided: &BTreeSet<String>,
) -> bool {
    let own = name(p);
    let full: BTreeSet<&str> = (places.iter())
        .filter(|q| q.state != MentionState::Kept && !q.forgotten)
        .filter(|q| name(q).len() > own.len() && own.iter().all(|w| name(q).contains(w)))
        .map(|q| q.alias.as_str())
        .collect();
    p.state == MentionState::Proposed
        && !decided.contains(&p.words)
        && full == BTreeSet::from([alias])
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
            let (broken, log) = walk(&steps);
            println!("{log}{broken:?}");
        }
        return;
    }
    if long && part > 0 {
        return;
    }
    let play = |script: &str| walk(&script.split(" / ").map(str::to_owned).collect::<Vec<_>>());
    let (skip, step) = match long {
        true => (0, 1),
        false => (part as usize, parts as usize),
    };
    for (script, rule, issue) in KNOWN.iter().skip(skip).step_by(step) {
        let broken = play(script).0.map(|(rule, _)| rule);
        assert_eq!(broken, Some(*rule), "#{issue}, fixed? {script}");
    }
    for (script, issue) in FIXED.iter().skip(skip).step_by(step) {
        let broken = play(script).0;
        assert_eq!(broken, None, "#{issue} again: {script}");
    }
    // The short run's 64 seeds break no rule now: one that breaks a known
    // one is shortened before it is matched, a cost each run, and its steps
    // play in KNOWN anyway.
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
                    if let Some((rule, _)) = walk(&steps).0 {
                        let steps = shortened(steps, rule);
                        let script = steps.join(" / ");
                        if KNOWN.iter().any(|(known, ..)| *known == script) {
                            continue;
                        }
                        let (broken, log) = walk(&steps);
                        let what = broken.map(|(_, what)| what).unwrap_or_default();
                        println!("### {seed} {rule}\n{script}\n{log}  => {what}\n");
                        found.lock().unwrap().push((seed, rule));
                    }
                }
            });
        }
    });
    let found = found.into_inner().unwrap();
    assert!(found.is_empty(), "{found:?}");
}

/// Opened again, a letter joins two proposals nobody decided to the full
/// name it now has, the one they fit.
#[test]
fn an_open_joins_waiting_proposals_to_their_letter_s_one_full_name() {
    let script = "B: doc Bob Penrow met Alex. Penrow left. Bob sat. \
         / C: doc Bob Penrow met Alex. Penrow left. Bob sat. / C: scan Bob|Penrow \
         / B: scan Bob Penrow / C: reopen";
    let (broken, log) = walk(&script.split(" / ").map(str::to_owned).collect::<Vec<_>>());
    assert_eq!(broken, None, "{log}");
    let joined = "C: Bob Penrow=PERSON_3? Penrow=PERSON_3? Bob=PERSON_3?\n";
    assert!(log.ends_with(joined), "{log}");
}

/// No other join passes: not where two full names fit, nor to a name the
/// letter does not have in full, nor of a name decided or replaced.
#[test]
fn only_a_waiting_proposal_joins_its_letter_s_one_full_name() {
    let place = |words: &str, alias: &str, state| Place {
        at: 0..0,
        words: words.into(),
        alias: alias.into(),
        state,
        forgotten: false,
    };
    let (proposed, replaced) = (MentionState::Proposed, MentionState::Replaced);
    let lone = place("Penrow", "PERSON_2", proposed);
    let full = [place("Mr Bob Penrow", "PERSON_3", proposed)];
    let two = [full[0].clone(), place("Ann Penrow", "PERSON_4", replaced)];
    let none = BTreeSet::new();
    assert!(joins_its_full_name(&lone, "PERSON_3", &full, &none));
    assert!(!joins_its_full_name(&lone, "PERSON_3", &two, &none));
    assert!(!joins_its_full_name(&lone, "PERSON_5", &full, &none));
    let decided = BTreeSet::from(["Penrow".to_string()]);
    assert!(!joins_its_full_name(&lone, "PERSON_3", &full, &decided));
    let lone = place("Penrow", "PERSON_2", replaced);
    assert!(!joins_its_full_name(&lone, "PERSON_3", &full, &none));
}
