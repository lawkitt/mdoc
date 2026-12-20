//! Random steps in up to three letters of one Project, and what must hold
//! after each one, whoever is named how. A short run goes with the other
//! tests; `MDOC_WALK_COUNT` sequences from `MDOC_WALK_SEED` make a long one
//! (`MDOC_WALK_JOBS` at a time, `MDOC_WALK_RULE` for one rule alone).
//! What it finds it prints shortened, as a script to play again
//! (`MDOC_WALK_SCRIPT`) and to pin: fixed, in `waiting.rs`; in [`KNOWN`]
//! while its issue is open.
use super::{
    play::{self, Letters, Undone, mentions},
    *,
};
use crate::document_session::snapshot::{Mention, MentionState};
use crate::vault::{Readiness, SharedFrom};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    sync::atomic::{AtomicU64, Ordering},
};

/// Letters that share names, each with the words a scan or a user may take.
const LETTERS: [(&str, &[&str]); 11] = [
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
const KNOWN: [(&str, &str, u32); 19] = [
    (
        "B: doc Lee Kim ran. Lee sat. / B: scan Kim|Kim|Lee Kim / B: keep Lee Kim \
         / B: forget Lee Kim / B: replace-one Lee Kim",
        "a save is never refused",
        2005,
    ),
    (
        "B: doc Bob Penrow met Alex. Penrow left. Bob sat. \
         / C: doc Bob Penrow met Alex. Penrow left. Bob sat. / C: scan Penrow|Alex|Penrow \
         / B: reopen / B: mark Bob Penrow",
        "a lone surname is its own letter's",
        2006,
    ),
    (
        "A: doc Lee Kim ran. Lee sat. / B: doc Lee Kim ran. Lee sat. / A: scan Lee \
         / B: scan Lee Kim / A: reopen",
        "a lone surname is its own letter's",
        2006,
    ),
    (
        "A: doc Lee Kim ran. Lee sat. / C: doc Mr Ann Lee met Bob. Lee paid. \
         / C: scan Mr Ann Lee / A: reopen / A: scan Lee Kim",
        "a lone surname is no other letter's",
        2006,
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
         / B: doc Анна Петрова писала. Анны Петровой нет. / B: scan Петровой \
         / A: scan Анны Петровой|Анна Петрова|Анна / B: mark Анны Петровой \
         / A: keep Анны Петровой / A: scan Анна Петрова / B: all",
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
        "A: doc Mr Ann Lee met Bob. Lee paid. \
         / B: doc Mr Ann Lee came. Mr Ann Lee ran. Alex sat. \
         / B: scan Ann Lee|Ann Lee|Ann Lee / A: scan Lee|Bob|Ann Lee / B: mark Mr Ann Lee \
         / A: forget Ann Lee / A: all / B: undo",
        "an alias restores its own words",
        2007,
    ),
    (
        "A: doc Mr Ann Lee met Bob. Lee paid. / A: scan Ann|Lee / A: mark Mr Ann Lee \
         / A: scan Ann Lee / A: undo",
        "a lone surname is its own letter's",
        2007,
    ),
    (
        "A: doc Dee met 12 Harbour Street, Leeds. / B: doc Dee paid 12 Harbour Street, Leeds today. \
         / A: scan Leeds / B: scan 12 Harbour Street, Leeds / A: all / B: all / A: copy",
        "an exit sends no word the user did not mark",
        2001,
    ),
    (
        "A: doc Elm Row LLP paid Dee. Elm sat. / B: doc Elm Row LLP paid Dee. Elm sat. \
         / A: scan Elm|Dee / A: all / B: scan Elm|Elm Row LLP / B: all / A: copy",
        "an exit sends no word the user did not mark",
        2001,
    ),
    (
        "A: doc Ann Lee wrote. Lee paid Bob. Ann Lee left. / B: doc Mr Ann Lee met Bob. Lee paid. \
         / B: move / B: scan Ann Lee|Bob / B: all / A: scan Ann Lee|Bob / A: all / A: copy \
         / A: move / A: copy / A: reply 2",
        "a reply restores the name every exit carried",
        1961,
    ),
    (
        "A: doc Ann Lee wrote. Lee paid Bob. Ann Lee left. / B: doc Mr Ann Lee met Bob. Lee paid. \
         / A: unfile / A: scan Ann Lee|Bob / A: all / A: copy / B: scan Ann Lee|Bob / B: all \
         / B: copy / A: back / B: reply 2",
        "a reply restores the name every exit carried",
        1961,
    ),
    (
        "A: doc Mr Ann Lee met Bob. Lee paid. / A: scan Mr Ann Lee|Ann / A: hand \
         / A: replace-one Mr Ann Lee / A: reply 1",
        "a reply restores only what an exit carried",
        1961,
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
    // Exits and replies draw from a stream of their own, so the other
    // steps of a seed stay as they were.
    let mut exits = Random(seed.wrapping_mul(0x5EED_0E17).wrapping_add(1));
    let mut near = [&[0, 1, 2][..], &[0, 4, 5], &[3, 4], &[6, 7]][random.below(4)];
    if exits.below(5) == 0 {
        near = &[8, 9, 10];
    }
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
        if exits.below(2) == 0 {
            let who = names[exits.below(names.len())];
            let exit = match exits.below(12) {
                0..=4 => "copy".to_owned(),
                5 => "hand".to_owned(),
                6..=8 => format!("reply {}", exits.below(4)),
                9 => format!("reply-project {}", exits.below(4)),
                // A move between an exit and its reply.
                _ => ["move", "back", "unfile"][exits.below(3)].to_owned(),
            };
            steps.push(format!("{who}: {exit}"));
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
    /// What each exit carried, oldest first.
    copies: Vec<Carried>,
    /// The words each letter marked Not a name: how many times, or every
    /// time (`None`).
    not_names: BTreeMap<String, BTreeMap<String, Option<usize>>>,
    log: String,
}

/// What an exit carried by the walk's own account: the letter, where it
/// was then, and each alias it showed with its words.
struct Carried {
    letter: String,
    place: String,
    aliases: Vec<(String, String)>,
}

/// Copies for AI tried, and those refused for a known word the user did
/// not mark (`NamesNotReplaced`), over a run.
static COPIES: AtomicU64 = AtomicU64::new(0);
static UNMARKED: AtomicU64 = AtomicU64::new(0);

/// The ways text leaves, and replies come back, that the walk plays.
const EXITS: [&str; 4] = ["copy", "hand", "reply", "reply-project"];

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
        if EXITS.contains(&verb) {
            return self.exit(step, letter, verb, rest);
        }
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

    /// The mention `named` (`Lee#1`) in `letter` as `views` show it.
    fn mention_of(&self, views: &Views, letter: &str, named: &str) -> Option<Place> {
        let (named, nth) = named.split_once('#').unwrap_or((named, "0"));
        (views[letter].iter())
            .filter(|p| p.words == named || p.alias == named)
            .nth(nth.parse().unwrap())
            .cloned()
    }

    /// Plays an exit or a reply: Copy for AI (`copy`), a hand copy of the
    /// whole letter (`hand`), or a reply pasted into the letter's box
    /// (`reply k`) or its Project's (`reply-project k`), made of what
    /// one of the last two exits carried (`k / 2`), with an alias the
    /// letter shows that this exit did not carry when `k` is odd.
    fn exit(&mut self, step: &str, letter: &str, verb: &str, rest: &str) -> Result<bool, Broken> {
        let vault = self.letters.vault.clone();
        let session = self.letters.open[letter].clone();
        let saved = session.save_into_vault(vault.clone());
        let id = (saved.map_err(|why| ("a save is never refused", why.to_string())))?.id;
        let views = self.views()?;
        let place = self.place_of(letter);
        let shows: Vec<(String, String)> = (views[letter].iter())
            .filter(|p| p.state == MentionState::Replaced && !p.forgotten)
            .map(|p| (p.alias.clone(), p.words.clone()))
            .collect();
        let carried = |aliases| Carried {
            letter: letter.into(),
            place: place.clone(),
            aliases,
        };
        match verb {
            "copy" => {
                COPIES.fetch_add(1, Ordering::Relaxed);
                let sent = match vault.text_for_ai(id.clone()) {
                    Ok(sent) => sent,
                    Err(_) => {
                        if let Ok(Readiness::NamesNotReplaced { .. }) = vault.readiness(id) {
                            UNMARKED.fetch_add(1, Ordering::Relaxed);
                        }
                        return Ok(false);
                    }
                };
                let body = (sent.split_once("\n\n---\n\n")).map_or(sent.as_str(), |(_, b)| b);
                self.sends_no_word_the_user_did_not_mark(letter, body, &views)?;
                self.copies.push(carried(shows));
            }
            "hand" => {
                let text = session.snapshot().unwrap().text;
                let all = TextRange {
                    start: 0,
                    end: text.len() as u64,
                };
                // Never refused: the user's own copy.
                drop(session.check_selection(vault.clone(), all));
                self.copies.push(carried(shows));
            }
            _ => {
                let k: usize = rest.parse().unwrap();
                let Some(copy) = self.copies.iter().rev().nth(k / 2) else {
                    return Ok(false);
                };
                let mut aliases: Vec<String> = Vec::new();
                for (alias, _) in &copy.aliases {
                    if !aliases.contains(alias) {
                        aliases.push(alias.clone());
                    }
                }
                let never = (shows.iter()).find(|(alias, _)| !aliases.contains(alias));
                if let (1, Some((alias, _))) = (k % 2, never) {
                    aliases.push(alias.clone());
                }
                if aliases.is_empty() {
                    return Ok(false);
                }
                let (from, place) = match (verb, self.letters.home(letter)) {
                    ("reply", _) => (SharedFrom::Document { id }, place),
                    (_, Some(home)) => {
                        let id = self.letters.projects[home].clone();
                        (SharedFrom::Project { id }, home.to_string())
                    }
                    (_, None) => return Ok(false),
                };
                let by = (verb == "reply").then_some(letter);
                let markdown = format!("{} wrote.", aliases.join(" and "));
                let reply = vault.save_reply(from, "Reply".into(), None, markdown);
                let reply = reply.map_err(|why| ("a reply saves", why.to_string()))?;
                let read = vault.restore_reply(reply.id).unwrap().text;
                let read: Vec<&str> = (read.strip_suffix(" wrote."))
                    .map_or_else(Vec::new, |read| read.split(" and ").collect());
                if read.len() != aliases.len() {
                    return Err(("the text stays", format!("{aliases:?} read {read:?}")));
                }
                self.a_reply_restores_what_its_exits_carried(&place, by, &aliases, &read, &views)?;
            }
        }
        self.log += &format!("  {step:<34}\n");
        Ok(true)
    }

    /// What a Ready letter sends holds no word its Project's names list
    /// holds or a replaced name shows in any letter of its place, nor a
    /// lone word of a person's, unless the user kept or marked Not a name
    /// as many of it in the letter.
    fn sends_no_word_the_user_did_not_mark(
        &self,
        letter: &str,
        body: &str,
        views: &Views,
    ) -> Result<(), Broken> {
        let home = self.place_of(letter);
        let places = &views[letter];
        let mut marked: Vec<(&str, Option<usize>)> = (places.iter())
            .filter(|p| p.state == MentionState::Kept)
            .map(|p| (p.words.as_str(), Some(1)))
            .collect();
        let not_names = self.not_names.get(letter).into_iter().flatten();
        marked.extend(not_names.map(|(words, times)| (words.as_str(), *times)));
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
        for words in &known {
            let words = words.as_str();
            for word in words_of(words) {
                let every = |(m, times): &&(&str, Option<usize>)| {
                    times.is_none() && whole_words(m, &word) > 0
                };
                if marked.iter().any(|m| every(&m)) {
                    continue;
                }
                let marked: usize = (marked.iter())
                    .map(|(m, times)| whole_words(m, &word) * times.unwrap_or(0))
                    .sum();
                if whole_words(body, &word) > marked {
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

    /// A reply to text read in `place` restores an alias only as a person
    /// an exit that may speak there carried under it (one made there, or
    /// by a letter there now, or by the letter `by` it was pasted in), and
    /// restores it when every such exit carried the same words and the
    /// alias still shows them there.
    fn a_reply_restores_what_its_exits_carried(
        &self,
        place: &str,
        by: Option<&str>,
        aliases: &[String],
        read: &[&str],
        views: &Views,
    ) -> Result<(), Broken> {
        let here = |letter: &str| self.place_of(letter) == place;
        let speaks = |c: &&Carried| c.place == place || here(&c.letter) || by == Some(&c.letter);
        let shown: Vec<&Place> = (views.iter())
            .filter(|(letter, _)| here(letter))
            .flat_map(|(_, places)| places)
            .filter(|p| p.state == MentionState::Replaced && !p.forgotten)
            .collect();
        // Who showed `words` in `place` at any time: an alias there names
        // one person for good.
        let showed = |words: &str| -> BTreeSet<&str> {
            (self.read.iter())
                .filter(|(of, _, w)| of == place && w == words)
                .map(|(_, alias, _)| alias.as_str())
                .collect()
        };
        for (alias, read) in aliases.iter().zip(read) {
            let carried: BTreeSet<&str> = (self.copies.iter().filter(speaks))
                .flat_map(|c| &c.aliases)
                .filter(|(a, _)| a == alias)
                .map(|(_, words)| words.as_str())
                .collect();
            let what = || format!("{alias} reads {read:?} in {place}, carried {carried:?}");
            if read != alias {
                if carried.is_empty() {
                    return Err(("a reply restores only what an exit carried", what()));
                }
                // The person carried: any words an alias showed there that
                // showed the words carried, or this alias's own.
                let people: BTreeSet<&str> = carried.iter().flat_map(|w| showed(w)).collect();
                let same = |words: &str| {
                    carried.contains(words)
                        || showed(words)
                            .iter()
                            .any(|a| people.contains(a) || a == alias)
                };
                if !same(read) {
                    return Err(("a reply restores the person its exits carried", what()));
                }
            } else if let [words] = carried.iter().collect::<Vec<_>>()[..]
                && !self.corrected
                && shown
                    .iter()
                    .any(|p| p.alias == *alias && p.words == **words)
            {
                return Err(("a reply restores the name every exit carried", what()));
            }
        }
        Ok(())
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
    /// another letter, only one on the names themselves.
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
        copies: Vec::new(),
        not_names: BTreeMap::new(),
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
    let long = std::env::var_os("MDOC_WALK_COUNT").is_some();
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
    let known = (KNOWN.iter()).skip(part as usize).step_by(parts as usize);
    // A run of one rule alone (`MDOC_WALK_RULE`) sees no other rule break.
    let one_rule = std::env::var_os("MDOC_WALK_RULE").is_some();
    for (script, rule, issue) in known.filter(|_| !one_rule) {
        let broken = play(script).0.map(|(rule, _)| rule);
        assert_eq!(broken, Some(*rule), "#{issue}, fixed? {script}");
    }
    // The short run's seeds break no rule now: one that breaks a known one
    // is shortened before it is matched, a cost each run, and its steps play
    // in KNOWN anyway.
    let (first, count, jobs) = match long {
        true => (
            number("MDOC_WALK_SEED", 0),
            number("MDOC_WALK_COUNT", 0),
            number("MDOC_WALK_JOBS", 4),
        ),
        false => (100_022 + part * 5, 5, 2),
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
    if long {
        let (copies, unmarked) = (
            COPIES.load(Ordering::Relaxed),
            UNMARKED.load(Ordering::Relaxed),
        );
        println!("copies for AI {copies}, refused for a word the user did not mark {unmarked}");
    }
    let found = found.into_inner().unwrap();
    assert!(found.is_empty(), "{found:?}");
}
