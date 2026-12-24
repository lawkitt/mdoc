//! Random steps in up to three letters, and what must hold after each one. A
//! broken sequence is printed as steps to play again. The judges read the
//! stored records with word rules of their own, never the ones they judge.
use super::world::{Owner, Stop, World};
use mdoc_pii::Category;
use mdoc_pii::rules::{Document, Left, Number, Refused, Way};
use std::collections::{BTreeMap, BTreeSet};

/// People as the letters write them: the first form is the whole name.
const NAMES: [&[&str]; 12] = [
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
];
const FRAMES: [&str; 8] = [
    "{} met {}. {} paid.",
    "Then {} came. {} wrote to {}.",
    "Her son, {}, saw {}.\\n\\n{} left.",
    "- {}\\n- {} and {}",
    "Dear {}, **{}** agreed. FORM_2: {}.",
    "| Who | What |\\n| --- | --- |\\n| {} | {} |\\n\\n{} sat.",
    "{} {} signed. {} too.",
    "See Case 1: {}, {}; {}?",
];
const VERBS: [&str; 34] = [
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
    let few = [dice.below(12), dice.below(12), dice.below(6)];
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
        "list-merge" => format!("{}|{}", number(dice), number(dice)),
        "unmerge" | "forget" => number(dice).to_string(),
        "rename" => format!(
            "{}|{}",
            words(dice),
            dice.of(&["TENANT", "Managing director", "Lee", "WITNESS 2"])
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
        .chars()
        .map(|c| if c == '.' { ' ' } else { c })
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
        .filter(|w| !["mr", "ms", "mx"].contains(&w.as_str()));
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
                    let both = |full: &str| may_be(a, full) && may_be(b, full);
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
        match world.step(step) {
            Ok(()) => {}
            Err(Stop::Broken(why)) => return Err(why),
            Err(_) => {
                *world = before;
                return Ok(());
            }
        }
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
        self.answers(world)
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
        for id in world.letters_of(&owner) {
            let places = world.letters[&id].d.state.places.iter();
            // A person's full name, and each longer word of it alone.
            let known = places.filter_map(|p| {
                let words = p.words.as_deref().filter(|w| w.contains(' '))?;
                let person = names.get(names.root(p.number))?.category == Category::Person;
                let alone = words.split(' ').filter(move |w| {
                    person && w.chars().all(char::is_alphabetic) && w.chars().count() > 2
                });
                Some(std::iter::once(words).chain(alone))
            });
            for words in known.flatten() {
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
                // Whoever is at the places of each one now, or, where none of
                // them is left, the one with that number.
                let known = |n: Number| names.get(n).map(|_| names.root(n));
                let copies = || self.sent.iter().filter(|s| s.letter == sent.letter);
                let own = copies().any(|s| s.says_itself(alias));
                let now: BTreeSet<Option<Number>> = copies()
                    .filter_map(|s| s.stood.get(alias))
                    .flatten()
                    .flat_map(|(number, ids)| {
                        let at = d.state.places.iter().filter(|p| ids.contains(&p.id));
                        let now: Vec<_> = at.map(|p| known(p.number)).collect();
                        match now.is_empty() {
                            true => vec![known(*number)],
                            false => now,
                        }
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
        }
        Ok(())
    }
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
