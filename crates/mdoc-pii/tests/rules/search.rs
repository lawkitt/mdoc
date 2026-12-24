//! Random steps in up to three letters, and what must hold after each one. A
//! broken sequence is printed as steps to play again. The judges read the
//! stored records with word rules of their own, never the ones they judge.
use super::world::{Is, Letter, Owner, Stop, World, real};
use mdoc_pii::Category;
use mdoc_pii::rules::{Document, Find, Left, Names, Number, Place, Proposal, Refused, Way, Whose};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// People as the letters write them: the first form is the whole name.
const NAMES: [&[&str]; 15] = [
    &["Ann Lee", "Mr Ann Lee", "Lee", "Ann", "ANN LEE"],
    &["Bob Lee", "Lee", "Ms Lee", "Bob"],
    &["Ann Maria Lee", "Ann Lee", "A. M. Lee", "Maria"],
    &["Maya Hart", "Hart", "*Maya* Hart", "Maya", "Hart's"],
    &["Daniel Hart", "Hart", "Daniel"],
    &[
        "Анна Петрова",
        "Анны Петровой",
        "Петрова",
        "Петрову",
        "Анне",
    ],
    &["Иван Петров", "Ивана Петрова", "Петров", "Ивану Петрову"],
    &["Александр Петров", "Александру Петрову", "Петрова"],
    &["Александра Петрова", "Александру Петрову", "Петровой"],
    &["Harrow & Finch", "Harrow"],
    &["Elm Row LLP", "Elm"],
    &["12 Harbour Street, Leeds", "Leeds"],
    &["Ann Smith-Jones", "Smith-Jones"],
    &["ann.lee@x.invalid"],
    &["ann@lee.x.invalid"],
];
const FRAMES: [&str; 10] = [
    "{} met {}. {} paid.",
    "Then {} came. {} wrote to {}.",
    "Her son, {}, saw {}.\\n\\n{} left.",
    "- {}\\n- {} and {}",
    "Dear {}, **{}** agreed. FORM_2: {}.",
    "| Who | What |\\n| --- | --- |\\n| {} | {} |\\n\\n{} sat.",
    "{} {} signed. {} too.",
    "See Case 1: {}, {}; {}?",
    "See [it](https://x.invalid/Lee), {}. <!-- {} --> {} sat.",
    "Paid by {}\u{200e}and {}. Miss {} too.",
];
const VERBS: [&str; 36] = [
    "all",
    "all",
    "all",
    "scan",
    "scan",
    "scan",
    "mark",
    "mark",
    "replace",
    "replace-one",
    "keep",
    "keep-one",
    "not",
    "not-one",
    "new",
    "new",
    "same",
    "same",
    "merge",
    "list-merge",
    "unmerge",
    "rename",
    "org",
    "fix",
    "fix",
    "over",
    "after",
    "type",
    "undo",
    "redo",
    "forget",
    "move",
    "move",
    "copy",
    "add",
    "give",
];

struct Dice(u64);
impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    }
    fn of<'t, T>(&mut self, all: &'t [T]) -> &'t T {
        &all[self.below(all.len())]
    }
}

fn letter(dice: &mut Dice) -> String {
    let mut text = (*dice.of(&FRAMES)).to_owned();
    // A few people in all, so that they meet.
    let n = NAMES.len();
    let few = [dice.below(n), dice.below(n), dice.below(6)];
    while text.contains("{}") {
        let who = *dice.of(&few);
        let form = *dice.of(NAMES[who]);
        text = text.replacen("{}", form, 1);
    }
    text
}

/// A step that fits the world as it is, or one that names nothing.
fn step(world: &mut World, dice: &mut Dice) -> String {
    let letters: Vec<String> = world.letters.keys().cloned().collect();
    let letter = dice.of(&letters).clone();
    let seen = world.mentions(&letter);
    let words = |dice: &mut Dice| {
        if seen.is_empty() {
            return "nothing".to_owned();
        }
        let m = &seen[dice.below(seen.len())];
        let nth = seen
            .iter()
            .filter(|x| x.words == m.words && x.real.start < m.real.start);
        format!("{}#{}", m.words.replace('\n', "\\n"), nth.count())
    };
    let owner = world.owner(&letter);
    let known: Vec<Number> =
        (world.names.get(&owner)).map_or(Vec::new(), |n| n.iter().map(|x| x.0).collect());
    let number = |dice: &mut Dice| match known.is_empty() {
        true => 0,
        false => *dice.of(&known),
    };
    let verb = *dice.of(&VERBS);
    let rest = match verb {
        "scan" | "mark" => {
            let text = world.letters[&letter].d.real_text();
            let there: Vec<&str> = (NAMES.iter().flat_map(|forms| forms.iter()))
                .filter(|form| text.contains(**form))
                .copied()
                .collect();
            match there.is_empty() {
                true => "nothing".to_owned(),
                false => format!("{}#{}", dice.of(&there), dice.below(2)),
            }
        }
        "same" | "merge" => format!("{}|{}", words(dice), words(dice)),
        "give" => format!("{}|{}", words(dice), number(dice)),
        "add" => NAMES[dice.below(NAMES.len())][0].to_owned(),
        "list-merge" => format!("{}|{}", number(dice), number(dice)),
        "unmerge" | "forget" => number(dice).to_string(),
        "rename" => format!(
            "{}|{}",
            words(dice),
            dice.of(&["TENANT", "Managing director", "Lee", "Smith-Jones"])
        ),
        "fix" => {
            let words = words(dice);
            let bare = words.split('#').next().unwrap_or_default().to_owned();
            let parts: Vec<&str> = bare.split(' ').collect();
            let from = dice.below(parts.len());
            let to = from + 1 + dice.below(parts.len() - from);
            format!("{words}|{}", parts[from..to].join(" "))
        }
        "over" | "after" => {
            let words = words(dice);
            let bare = words.split('#').next().unwrap_or_default();
            let cut = bare.chars().count().min(1 + dice.below(4));
            let part: String = match dice.below(2) {
                0 => bare.chars().take(cut).collect(),
                _ => bare.chars().skip(bare.chars().count() - cut).collect(),
            };
            format!(
                "{part}|{}",
                dice.of(&["x", "", " ", "Bob ", "Ann Lee", "."])
            )
        }
        "type" => format!("{} called.", any_form(dice)),
        "move" => dice.below(3).to_string(),
        "all" | "undo" | "redo" | "copy" => String::new(),
        _ => words(dice),
    };
    format!("{letter}: {verb} {rest}")
        .trim_end_matches(' ')
        .to_owned()
}

fn any_form(dice: &mut Dice) -> &'static str {
    let who = dice.below(NAMES.len());
    dice.of(NAMES[who])
}

/// The lowercase stems of a name's words, its title aside: rough, for the
/// names above only.
fn stems(words: &str) -> Vec<String> {
    // Letters of two scripts are two words.
    let mut bare = String::new();
    for c in words
        .replace("'s", "")
        .replace("@.", "@")
        .chars()
        .map(|c| if "._".contains(c) { ' ' } else { c })
        .filter(|c| !"*,&".contains(*c))
    {
        if (bare.chars().next_back())
            .is_some_and(|b| b.is_alphabetic() && c.is_alphabetic() && b.is_ascii() != c.is_ascii())
        {
            bare.push(' ');
        }
        bare.push(c);
    }
    let all = bare
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|w| !["mr", "ms", "mx", "miss"].contains(&w.as_str()));
    all.map(|w| {
        let russian = w.chars().any(|c| ('а'..='я').contains(&c));
        let long = w.chars().count();
        let ending = w.trim_end_matches(['а', 'ы', 'у', 'е', 'о', 'й']);
        match russian && long > 3 {
            true => ending.to_owned(),
            false => w,
        }
    })
    .collect()
}

/// Whether one may be the other in full.
fn may_be(a: &str, b: &str) -> bool {
    let (a, b) = (stems(a), stems(b));
    let (short, full) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    short.iter().all(|w| {
        let initial = |a: &str, b: &str| a.chars().count() == 1 && b.starts_with(a);
        full.iter()
            .any(|f| f == w || initial(w, f) || initial(f, w))
    })
}

/// Whether `full` says all that `words` do.
fn fuller(full: &str, words: &str) -> bool {
    may_be(full, words) && stems(full).len() >= stems(words).len()
}

/// Whether `words` stand in the Project, or are known because of `number`.
fn knows(world: &World, owner: &Owner, number: Number, words: &str) -> bool {
    let letters = world.letters_of(owner);
    let places = letters
        .iter()
        .flat_map(|l| &world.letters[l].d.state.places);
    if places
        .clone()
        .any(|p| p.words.as_deref().map(stems) == Some(stems(words)))
    {
        return true;
    }
    let stand = (places.filter(|p| p.number == number)).filter_map(|p| p.words.as_deref());
    let names = world.names.get(owner);
    let name = names.and_then(|names| names.get(number).filter(|_| names.remembers(number)));
    let held = (name.into_iter()).flat_map(|name| name.words.iter().map(|h| h.words.as_str()));
    let person = names.is_some_and(|names| {
        (names.get(names.root(number))).is_some_and(|name| name.category == Category::Person)
    });
    let same = |w: &str| stems(w) == stems(words);
    stand
        .chain(held)
        .any(|w| same(w) || person && fuller(w, words))
}

type Kept = (Option<Number>, Option<String>, bool, bool, u32);

fn places(d: &Document) -> Vec<Kept> {
    (d.state.places.iter())
        .map(|p| {
            (
                Some(p.number),
                p.words.clone(),
                p.by_hand,
                p.corrected,
                p.id,
            )
        })
        .collect()
}

type Stood = BTreeMap<String, BTreeMap<Number, BTreeSet<u32>>>;

/// Who a letter's aliases stood for when it went out.
struct Sent {
    letter: String,
    text: String,
    /// Under each alias, who stood there and where.
    stood: Stood,
}

impl Sent {
    /// Whether the letter's own words say `alias` too.
    fn says_itself(&self, alias: &str) -> bool {
        let text = self.text.to_uppercase();
        let ends = |at: &usize| !text[at + alias.len()..].starts_with(|c: char| c.is_ascii_digit());
        let said = text.match_indices(alias).map(|(at, _)| at).filter(ends);
        let places = self.stood.get(alias).into_iter().flat_map(BTreeMap::values);
        said.count() > places.map(BTreeSet::len).sum()
    }
}

#[derive(Default)]
pub struct Judge {
    sent: Vec<Sent>,
    /// Each number that a name ever had.
    given: BTreeSet<Number>,
    /// The words that ever stood under each.
    stood: BTreeMap<Number, BTreeSet<String>>,
    /// What Add name added, and where.
    added: Vec<(Owner, Number, String)>,
    /// The same Vault, whose letters keep old aliases as long as they may.
    lazy: Option<World>,
}

impl Judge {
    /// mdoc puts no two names that don't fit each other under one number.
    fn one_person_each(&mut self, world: &World) -> Result<(), String> {
        for owner in world.names.keys() {
            let of = world.letters_of(owner);
            let texts: Vec<String> =
                (of.iter().map(|id| world.letters[id].d.real_text())).collect();
            let mut all: BTreeMap<Number, Vec<(&str, bool)>> = BTreeMap::new();
            for id in world.letters_of(owner) {
                for place in &world.letters[&id].d.state.places {
                    let words = place.words.as_deref().filter(|w| stems(w).len() > 1);
                    let by_mdoc = !place.by_hand && !place.corrected;
                    (self.stood.entry(place.number).or_default()).extend(place.words.clone());
                    all.entry(place.number)
                        .or_default()
                        .extend(words.map(|w| (w, by_mdoc)));
                }
            }
            for (number, words) in all {
                let mdoc = || {
                    words
                        .iter()
                        .filter(|(_, by_mdoc)| *by_mdoc)
                        .map(|(w, _)| *w)
                };
                for (a, b) in mdoc().flat_map(|a| mdoc().map(move |b| (a, b))) {
                    // Two short forms of one longer name are one person, also where
                    // it only stands in the text, or did.
                    let both = |full: &str| fuller(full, a) && fuller(full, b);
                    let mut full = NAMES.iter().flat_map(|forms| forms.iter());
                    if !may_be(a, b)
                        && !self.stood[&number].iter().any(|w| both(w))
                        && !full.any(|w| both(w) && texts.iter().any(|text| text.contains(w)))
                    {
                        return Err(format!("{a:?} and {b:?} are both {number}"));
                    }
                }
            }
        }
        Ok(())
    }

    /// Plays one step. An error is a broken rule.
    pub fn play(&mut self, world: &mut World, step: &str) -> Result<(), String> {
        let before = world.clone();
        let (letter, act) = step.split_once(": ").unwrap_or_default();
        let letter = letter.split('@').next().unwrap_or_default();
        let verb = act.split(' ').next().unwrap_or_default();
        let mut lazy = self.lazy.take().unwrap_or_else(|| World {
            lazy: true,
            ..world.clone()
        });
        let was = lazy.clone();
        let (done, late) = (world.step(step), lazy.step(step));
        if done != late {
            return Err(format!("with old aliases {late:?}, not {done:?}"));
        }
        match done {
            Ok(()) => {}
            Err(Stop::Broken(why)) => return Err(why),
            Err(_) => {
                *world = before;
                self.lazy = Some(was);
                return Ok(());
            }
        }
        same_when_read(&lazy, world)?;
        self.keeps(world, &before, letter, verb, act)?;
        decides(world, &before, letter, act)?;
        self.numbers(world, &before)?;
        self.untouched(world, &before, letter, verb)?;
        for id in world.letters.keys().cloned().collect::<Vec<_>>() {
            sound(world, &id)?;
        }
        self.one_person_each(world)?;
        if verb == "move" {
            apart_stays_apart(world, &before, letter)?;
        }
        undone(world, &before, letter, verb)?;
        self.leaves(world, letter)?;
        lazy.copies.clone_from(&world.copies);
        self.lazy = Some(lazy);
        self.answers(world)
    }

    /// What a Project knows goes only where the user says so.
    fn keeps(
        &mut self,
        world: &World,
        before: &World,
        letter: &str,
        verb: &str,
        act: &str,
    ) -> Result<(), String> {
        let (from, owner) = (before.owner(letter), world.owner(letter));
        let nobody = Names::default();
        let old = before.names.get(&from).unwrap_or(&nobody);
        let names = world.names.get(&owner).unwrap_or(&nobody);
        match verb {
            "add" => {
                let new = names.iter().find(|(n, _)| old.get(*n).is_none());
                let words = act.trim_start_matches("add ").to_owned();
                (self.added).extend(new.map(|(n, _)| (owner.clone(), n, words)));
            }
            "forget" => (self.added).retain(|(o, n, _)| *o != owner || names.get(*n).is_some()),
            "move" if matches!(from, Owner::Letter(_)) => {
                for (number, name) in old.iter().filter(|(n, _)| old.remembers(*n)) {
                    let gone = |w: &&str| !knows(world, &owner, number, w);
                    if let Some(w) = name.words.iter().map(|h| h.words.as_str()).find(gone) {
                        return Err(format!("the move lost {w:?} of {number}"));
                    }
                }
                for (at, ..) in self.added.iter_mut().filter(|(at, ..)| *at == from) {
                    *at = owner.clone();
                }
            }
            _ => {}
        }
        if let ("rename", Some((_, label))) = (verb, act.split_once('|')) {
            let say = |w: &str| w.split('-').any(|w| label.split('-').any(|l| l == w));
            let all = before.letters_of(&from).into_iter();
            let places = all.flat_map(|l| &before.letters[&l].d.state.places);
            let mut words = places.filter_map(|p| p.words.as_deref());
            if let Some(w) = words.find(|w| w.split(' ').any(say)) {
                return Err(format!("the label {label} says {w:?}"));
            }
        }
        let letters = world.letters_of(&owner);
        let now = &world.letters[letter].d.state.places;
        for p in &before.letters[letter].d.state.places {
            let gone = !now.iter().any(|now| now.id == p.id);
            let Some(words) = p.words.as_deref().filter(|w| gone && !stems(w).is_empty()) else {
                continue;
            };
            let typed = matches!(verb, "over" | "after");
            if typed && !knows(world, &owner, p.number, words) {
                return Err(format!("{words:?} of {} is known no more", p.number));
            }
            let held = names.get(p.number).filter(|_| names.remembers(p.number));
            let places = letters
                .iter()
                .flat_map(|l| &world.letters[l].d.state.places);
            let mut stand = places.filter(|now| now.number == p.number && now.words == p.words);
            if verb.starts_with("not")
                && stand.next().is_none()
                && held.is_some_and(|name| name.words.iter().any(|h| h.words == words))
                && !self.added.iter().any(|(_, n, _)| *n == p.number)
            {
                return Err(format!("{words:?}, no name, is still known"));
            }
        }
        Ok(())
    }

    fn numbers(&mut self, world: &World, before: &World) -> Result<(), String> {
        let all = |w: &World| -> BTreeSet<Number> {
            w.names
                .values()
                .flat_map(|names| names.iter().map(|(n, _)| n))
                .collect()
        };
        for number in all(world).difference(&all(before)) {
            if !self.given.insert(*number) {
                return Err(format!("number {number} was given twice"));
            }
        }
        Ok(())
    }

    /// Only the letter that the user worked in changes, and Forget's.
    fn untouched(
        &self,
        world: &World,
        before: &World,
        letter: &str,
        verb: &str,
    ) -> Result<(), String> {
        for (id, was) in &before.letters {
            let now = &world.letters[id];
            let names_only = matches!(verb, "list-merge" | "unmerge");
            let edits = matches!(verb, "over" | "after" | "type" | "undo" | "redo" | "forget");
            if (id != letter || names_only) && verb != "forget" && places(&now.d) != places(&was.d)
            {
                return Err(format!(
                    "{verb} in {letter} changed whose a place of {id} is"
                ));
            }
            if (id != letter || !edits)
                && verb != "forget"
                && now.d.real_text() != was.d.real_text()
            {
                return Err(format!("{verb} in {letter} changed the words of {id}"));
            }
        }
        Ok(())
    }

    /// What may leave holds no known name, and what may not says why.
    fn leaves(&mut self, world: &mut World, letter: &str) -> Result<(), String> {
        let asked = world.proposals(letter);
        fits_one(world, letter, &asked)?;
        let owner = world.owner(letter);
        let kept = matches!(owner, Owner::Project(_))
            && (world.letters[letter].d.state.left.iter()).any(|l| matches!(l.how, Left::Keep(_)));
        let text = match world.out(letter, Way::CopyForAi, None) {
            Ok(text) => text,
            Err(Stop::Refused(Refused::Undecided)) if !asked.is_empty() => return Ok(()),
            Err(Stop::Refused(Refused::Kept)) if kept => return Ok(()),
            Err(why) => return Err(format!("refused without a reason: {why:?}")),
        };
        if !asked.is_empty() || kept {
            return Err(format!("{letter} left with something to decide: {text}"));
        }
        let d = &world.letters[letter].d;
        let names = world.names.get(&owner).cloned().unwrap_or_default();
        let letters = world.letters_of(&owner);
        let mut said: Vec<(&str, Number, &str)> = Vec::new();
        for id in &letters {
            let places = world.letters[id].d.state.places.iter();
            said.extend(places.filter_map(|p| Some((&id[..], p.number, p.words.as_deref()?))));
        }
        let added = self.added.iter().filter(|(at, ..)| *at == owner);
        said.extend(added.map(|(_, n, words)| ("Add name", *n, &words[..])));
        for (id, number, words) in said {
            // A person's full name, and each longer word of it alone.
            let known = (words.contains([' ', '@']).then_some(number)).and_then(|number| {
                let person = names.get(names.root(number))?.category == Category::Person;
                let alone = words.split(' ').filter(move |w| {
                    person && w.chars().all(char::is_alphabetic) && w.chars().count() > 2
                });
                Some(std::iter::once(words).chain(alone))
            });
            for words in known.into_iter().flatten() {
                let left = |at: usize| {
                    (d.state.left.iter())
                        .map(|l| &l.range)
                        // A label may say what is known only since.
                        .chain(d.state.places.iter().map(|p| &p.range))
                        .any(|l| l.start < at + words.len() && at < l.end)
                };
                let whole = |at: usize| {
                    let part = |c: char| c.is_alphanumeric();
                    !text[..at].ends_with(part) && !text[at + words.len()..].starts_with(part)
                };
                if text
                    .match_indices(words)
                    .any(|(at, _)| whole(at) && !left(at))
                {
                    return Err(format!(
                        "{words:?}, known in {id}, left in {letter}: {text}"
                    ));
                }
            }
        }
        let mut stood = Stood::new();
        for place in &d.state.places {
            let alias = stood
                .entry(text[place.range.clone()].to_owned())
                .or_default();
            alias.entry(place.number).or_default().insert(place.id);
        }
        self.sent.push(Sent {
            letter: letter.into(),
            text,
            stood,
        });
        Ok(())
    }

    /// An answer to what was sent reads whoever is at its places now, and
    /// nobody where two are or somebody was forgotten.
    fn answers(&self, world: &mut World) -> Result<(), String> {
        for sent in self.sent.iter().rev().take(3) {
            let names = world
                .names
                .get(&world.owner(&sent.letter))
                .cloned()
                .unwrap_or_default();
            let reply = world.receive(&sent.letter, &sent.text, |_| true);
            for alias in sent.stood.keys() {
                let d = &world.letters[&sent.letter].d;
                // Whoever is at each of its places now, or, where that is gone,
                // the one with that number.
                let known = |n: Number| names.get(n).map(|_| names.root(n));
                let copies = || self.sent.iter().filter(|s| s.letter == sent.letter);
                let own = copies().any(|s| s.says_itself(alias));
                let now: BTreeSet<Option<Number>> = copies()
                    .filter_map(|s| s.stood.get(alias))
                    .flatten()
                    .flat_map(|(number, ids)| {
                        ids.iter().map(|id| {
                            let at = d.state.places.iter().find(|p| p.id == *id);
                            known(at.map_or(*number, |p| p.number))
                        })
                    })
                    .collect();
                let read: BTreeSet<Number> = (reply.state.names.iter())
                    .filter(|(range, _)| sent.text[range.clone()] == **alias)
                    .map(|(_, n)| names.root(*n))
                    .collect();
                let want: BTreeSet<Number> = match now.len() {
                    1 if !own => now.into_iter().flatten().collect(),
                    _ => BTreeSet::new(),
                };
                if read != want {
                    return Err(format!(
                        "an answer to {} reads {alias} as {read:?}, not {want:?}",
                        sent.letter
                    ));
                }
            }
            // One digit more and less changes nothing.
            if let Some(end) = (sent.stood.keys()).find_map(|a| Some(sent.text.find(a)? + a.len()))
            {
                let less = world.receive_typed(&sent.letter, &sent.text, end);
                if less.state != reply.state {
                    return Err(format!("{:?}, not {:?}", less.state, reply.state));
                }
            }
            let voices = world.voices(&sent.letter, &reply);
            let places = &world.letters[&sent.letter].d.state.places;
            for (number, said) in voices {
                let words = (places.iter().filter(|p| p.number == number))
                    .filter_map(|p| p.words.as_deref())
                    .rev()
                    .max_by_key(|w| stems(&w.replace('@', " ")).len())
                    .map(|w| w.replace(['*', '\u{200e}'], "").replace("  ", " "));
                let bare = said.trim_end_matches('.');
                let differ = |w: &String| w.trim_end_matches('.') != bare;
                if let (1, Some(words)) = (names.group(number).len(), words.filter(differ)) {
                    return Err(format!("an answer says {said:?}, not {words:?}"));
                }
            }
        }
        Ok(())
    }
}

/// A letter with old aliases is the same letter.
fn same_when_read(lazy: &World, world: &World) -> Result<(), String> {
    let mut read = lazy.clone();
    read.refresh();
    let named = |w: &World| -> Vec<(Owner, Names)> {
        let all = w.names.clone().into_iter();
        all.filter(|(_, names)| *names != Names::default())
            .collect()
    };
    let differs = |(id, l): &(&String, &Letter)| l.d.state != world.letters[*id].d.state;
    match read.letters.iter().find(differs) {
        Some((id, l)) => Err(format!(
            "with old aliases {id} is {:?}, not {:?}",
            l.d.state, world.letters[id].d.state
        )),
        None if named(&read) != named(world) => Err("with old aliases other names".into()),
        None => Ok(()),
    }
}

/// Accept replaces what was asked and no more, and Fix changes no category.
fn decides(world: &World, before: &World, letter: &str, act: &str) -> Result<(), String> {
    let (verb, rest) = act.split_once(' ').unwrap_or((act, ""));
    let (was, now) = (&before.letters[letter].d, &world.letters[letter].d);
    if matches!(verb, "all" | "replace" | "replace-one") {
        let there = before.clone().mentions(letter);
        let there = || (there.iter()).filter(|m| !matches!(m.is, Is::Left(_)));
        for p in &now.state.places {
            let at = real(now, p.range.start)..real(now, p.range.end);
            if !there().any(|m| m.real.start == at.start) || !there().any(|m| m.real.end == at.end)
            {
                return Err(format!("nobody was asked about {:?}", p.words));
            }
        }
    }
    let category = |w: &World, n| {
        let names = w.names.get(&w.owner(letter))?;
        Some(names.get(names.root(n))?.category)
    };
    let old = |id| was.state.places.iter().find(|p| p.id == id);
    let fixed = rest.split('|').next().unwrap_or_default();
    let fixed = before.clone().mention(letter, fixed).map(|m| m.is);
    if let ("fix", Ok(Is::Replaced(number, ..))) = (verb, fixed) {
        let other = |p: &&Place| old(p.id).is_some_and(|p| p.number != number);
        for p in now.state.places.iter().filter(other) {
            let was = old(p.id).and_then(|p| category(before, p.number));
            if was != category(world, p.number) {
                return Err(format!("Fix made {:?} another category", p.words));
            }
        }
    }
    Ok(())
}

/// A lone word that two of the letter fit is neither's, and a title is no
/// first name.
fn fits_one(world: &World, letter: &str, asked: &[Proposal]) -> Result<(), String> {
    let names = (world.names.get(&world.owner(letter)).cloned()).unwrap_or_default();
    let places = &world.letters[letter].d.state.places;
    for p in asked {
        if p.words.starts_with("Miss ") {
            return Err(format!("a title is asked about: {:?}", p.words));
        }
        let Whose::Known(number) = p.whose else {
            continue;
        };
        let words = stems(&p.words);
        if words.len() != 1 || words[0].len() < 3 || !words[0].is_ascii() {
            continue;
        }
        let of = |lone: bool| -> BTreeSet<Number> {
            let fit = places.iter().filter(|p| {
                let full = p.words.as_deref().map(stems).unwrap_or_default();
                let long = full.iter().filter(|w| w.len() > 1).count();
                full.contains(&words[0]) && if lone { full.len() == 1 } else { long > 1 }
            });
            fit.map(|p| names.root(p.number)).collect()
        };
        let root = names.root(number);
        if of(false).len() > 1 && of(false).contains(&root) && !of(true).contains(&root) {
            return Err(format!("{:?} fits two, but is {number}", p.words));
        }
    }
    Ok(())
}

/// A letter's record holds together, and is the same once stored and read.
fn sound(world: &mut World, id: &str) -> Result<(), String> {
    let names = world
        .names
        .get(&world.owner(id))
        .cloned()
        .unwrap_or_default();
    let d = &world.letters[id].d;
    let (mut end, mut ids) = (0, BTreeSet::new());
    for place in &d.state.places {
        let alias = match &place.words {
            Some(_) => names.alias(place.number),
            None => None,
        };
        let shown = d.state.text.get(place.range.clone());
        if place.range.start < end || shown.is_none() || !ids.insert(place.id) {
            return Err(format!("{id}: places over each other in {:?}", d.state));
        }
        if place.words.is_some() && alias.as_deref() != shown {
            return Err(format!("{id}: {shown:?} stands where {alias:?} should"));
        }
        end = place.range.end;
    }
    let at = |find: &Find| d.state.shown(&find.range);
    let over = |at: Range<usize>| {
        (d.state.places.iter()).any(|p| p.range.start <= at.start && at.end <= p.range.end)
    };
    if let Some(find) = d.state.finds.iter().find(|find| over(at(find))) {
        return Err(format!("{id}: {find:?} was decided in {:?}", d.state));
    }
    // Forget leaves her words in no Undo.
    let mut back = d.undo.iter().chain(&d.redo).flat_map(|state| &state.places);
    if let Some(p) = back.find(|p| p.words.is_some() && names.get(p.number).is_none()) {
        return Err(format!("{id}: an Undo holds {:?} of nobody", p.words));
    }
    let stored = serde_json::to_string(d).map_err(|e| e.to_string())?;
    let read: Document = serde_json::from_str(&stored).map_err(|e| e.to_string())?;
    if read != *d {
        return Err(format!("{id}: not the same once stored"));
    }
    Ok(())
}

/// A move joins nobody in the letter who was apart, and parts nobody.
fn apart_stays_apart(world: &World, before: &World, letter: &str) -> Result<(), String> {
    let roots = |w: &World| -> Vec<Number> {
        let names = w.names.get(&w.owner(letter)).cloned().unwrap_or_default();
        let places = w.letters[letter].d.state.places.iter();
        places
            .filter(|p| p.words.is_some())
            .map(|p| names.root(p.number))
            .collect()
    };
    let (was, now) = (roots(before), roots(world));
    let been = world.names.get(&world.owner(letter)).is_some_and(|there| {
        let old = before
            .names
            .get(&world.owner(letter))
            .cloned()
            .unwrap_or_default();
        there.iter().any(|(n, _)| old.get(n).is_some())
    });
    for (i, a) in was.iter().enumerate() {
        for (j, b) in was.iter().enumerate().take(i) {
            if (a == b) != (now[i] == now[j]) && !been {
                return Err(format!(
                    "the move changed who is one in {letter}: {was:?}, {now:?}"
                ));
            }
        }
    }
    Ok(())
}

/// One Undo brings back what the last step changed in the letter.
fn undone(world: &World, before: &World, letter: &str, verb: &str) -> Result<(), String> {
    let (was, now) = (&before.letters[letter].d, &world.letters[letter].d);
    if now.undo.len() != was.undo.len() + 1 || verb == "redo" {
        return Ok(());
    }
    let mut back = world.clone();
    let after = back.letters[letter].d.state.clone();
    let play = |back: &mut World, verb: &str| back.step(&format!("{letter}: {verb}"));
    play(&mut back, "undo").map_err(|e| format!("no Undo of {verb}: {e:?}"))?;
    let undone = &back.letters[letter].d;
    if places(undone) != places(was)
        || undone.real_text() != was.real_text()
        || undone.state.left != was.state.left && undone.state.text == was.state.text
    {
        return Err(format!(
            "Undo of {verb} leaves {:?}, not {:?}",
            undone.state, was.state
        ));
    }
    play(&mut back, "redo").map_err(|e| format!("no Redo of {verb}: {e:?}"))?;
    match back.letters[letter].d.state == after {
        true => Ok(()),
        false => Err(format!("Redo of {verb} is not what it was")),
    }
}

/// The kind of a broken rule: its words without names and numbers.
fn kind(why: &str) -> String {
    why.chars()
        .filter(|c| c.is_ascii_lowercase() || *c == ' ')
        .take(24)
        .collect()
}

/// Plays `steps` in an empty Vault; the first broken rule, and its step.
pub fn play(steps: &[String]) -> Result<(), (usize, String)> {
    let (mut world, mut judge) = (World::default(), Judge::default());
    for (at, step) in steps.iter().enumerate() {
        if step.contains(": doc ") {
            world.step(step).map_err(|e| (at, format!("{e:?}")))?;
            continue;
        }
        // Shortened, it may have lost its letter.
        if !world
            .letters
            .contains_key(step.split(": ").next().unwrap_or_default())
        {
            continue;
        }
        let played = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            judge.play(&mut world, step)
        }));
        played
            .unwrap_or_else(|_| Err("it panicked".into()))
            .map_err(|why| (at, why))?;
    }
    Ok(())
}

/// One random sequence; a broken one comes back shortened, with the rule.
pub fn search(seed: u64) -> Result<usize, String> {
    let mut dice = Dice(seed);
    let mut world = World::default();
    let mut steps: Vec<String> = Vec::new();
    for name in ["A", "B", "C"].iter().take(1 + dice.below(3)) {
        steps.push(format!(
            "{name}@{}: doc {}",
            dice.below(3),
            letter(&mut dice)
        ));
    }
    for step in &steps {
        world.step(step).map_err(|e| format!("{e:?}"))?;
    }
    let mut judge = Judge::default();
    for _ in 0..6 + dice.below(18) {
        let made =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| step(&mut world, &mut dice)));
        let Ok(next) = made else {
            return Err(format!(
                "it panicked before the next step\n    {}",
                steps.join(" / ")
            ));
        };
        steps.push(next.clone());
        let played = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            judge.play(&mut world, &next)
        }));
        let Err(why) = played.unwrap_or_else(|_| Err("it panicked".into())) else {
            continue;
        };
        // Without each step that it breaks without.
        let (mut short, mut said) = (steps.clone(), why.clone());
        let mut at = 0;
        while at < short.len() {
            let mut less = short.clone();
            less.remove(at);
            match play(&less) {
                Err((_, other)) if kind(&other) == kind(&why) => (short, said) = (less, other),
                _ => at += 1,
            }
        }
        return Err(format!("{said}\n    {}", short.join(" / ")));
    }
    Ok(steps.len())
}
