//! Document-local identities. Policy history shares immutable values and follows
//! editor history; typing never clones the mapping index. A saved review
//! (`saved`) keeps the current policy, never its history.
use super::{
    Category, Review, exact_boundary,
    names::{By, Held, How, NameError, NameStep, NameView, Names},
    restore::{MAX_ALIAS_NUMBER, parse_alias},
    valid_replacement,
};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

/// A review's identity as it reads now: its handle on one name of its
/// door, built from that name. `alias`, `category` and `custom_alias` are
/// the name's; an identity with no name (`key` empty: the door could not
/// write it) shows those it was made with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub id: u64,
    /// Its name's id in its door's table.
    pub key: String,
    pub alias: String,
    pub category: Category,
    pub owner: Option<u64>,
    pub custom_alias: bool,
}
/// What a review keeps of an identity: the name it is a handle on and the
/// owner it was made with. Only one with no name keeps how it shows.
#[derive(Clone, Debug)]
struct Defined {
    key: String,
    owner: Option<u64>,
    /// Alias, category and custom flag of an identity with no name.
    unnamed: Option<(String, Category, bool)>,
}
impl Defined {
    fn of(identity: Identity) -> Self {
        let unnamed = (identity.key.is_empty()).then_some((
            identity.alias,
            identity.category,
            identity.custom_alias,
        ));
        Self {
            key: identity.key,
            owner: identity.owner,
            unnamed,
        }
    }
    /// It as it reads in `door`, owned by `owner`: none when it has a name
    /// the door lacks.
    fn view(&self, id: u64, owner: Option<u64>, door: &dyn Names) -> Option<Identity> {
        let (alias, category, custom_alias) = match &self.unnamed {
            Some(unnamed) => unnamed.clone(),
            None => {
                let name = door.name(&self.key)?;
                (name.alias, name.category, name.custom)
            }
        };
        Some(Identity {
            id,
            key: self.key.clone(),
            alias,
            category,
            owner,
            custom_alias,
        })
    }
}
#[derive(Clone, Default)]
pub struct IdentityPolicy {
    /// The document's own mark on an identity: its owner. Its alias,
    /// category and custom flag are its name's, read from the door.
    owners: HashMap<u64, Option<u64>>,
    /// Variant id → identity, overriding the identity the variant was seeded with.
    variants: HashMap<u64, u64>,
    kept: HashMap<u64, bool>,
    /// Marked by hand: every mention of a date of birth counts, not only
    /// those after its labels (#466), and of an ordinary word, at a
    /// sentence's start too; undone with the mark.
    every_mention: HashSet<u64>,
    /// Wordings an identity lost to Not a name whose mark was made again
    /// for someone new: still taken out of that identity on save.
    dropped: Vec<(u64, Arc<str>)>,
    /// The name steps this state has made, oldest first: reaching another
    /// state undoes those it lacks and does again those it adds
    /// (Decision 39).
    log: Vec<u64>,
}
pub type IdentitySnapshot = Arc<IdentityPolicy>;
/// A review as a scan found it ([`Review::scan_start`]).
pub(super) struct ScanStart {
    next_id: u64,
    variants: Vec<crate::Variant>,
    policy: IdentitySnapshot,
    history: HashMap<u64, IdentitySnapshot>,
}

/// A mark's policy while a scan reads as if it was not made.
pub(super) struct SetAside {
    group: u64,
    /// The identity it was seeded with, where no policy moves it.
    base: Option<u64>,
    kept: Option<bool>,
    assigned: Option<u64>,
}
/// The names a door links into each name, by that name's id.
type Links = HashMap<String, Vec<String>>;
/// A custom alias refused for reading as a generated one (#1955,
/// correction 8).
const GENERATED_ALIAS: &str = "An alias may not look like one mdoc gives, such as PERSON_1.";
/// A merge of two categories, refused (Decision 48 of #1527).
const OTHER_CATEGORY: &str = "Give both the same category first, then merge them.";
const IN_TEXT: &str = "That alias is already present in the document. Choose a different alias.";
#[derive(Default)]
pub(super) struct IdentityStore {
    definitions: HashMap<u64, Arc<Defined>>,
    /// Each identity as it reads now, built from its name in the door and
    /// the policy's marks ([`Review::show_names`]); none for one whose
    /// name the door lacks.
    shown: HashMap<u64, Arc<Identity>>,
    policy: IdentitySnapshot,
    /// Each wording of its identities in the door, by its normalized form
    /// ([`normalization_key`]): read from the door when the review takes
    /// one, and kept in step with every wording the review gives it.
    index: HashMap<(Category, String), u64>,
    history: HashMap<u64, IdentitySnapshot>,
    /// The steps of [`IdentityPolicy::log`], by number: kept for the
    /// session, since a host may hold a snapshot no history state keeps
    /// (one it stages a change on).
    steps: HashMap<u64, super::names::NameStep>,
    pub(super) last_step: u64,
    /// Opposites the door refused while the review reached another state
    /// (`Changed` after another document's change): the host's to tell.
    refused: Vec<NameError>,
    /// The steps that made a hand mark's name ([`Review::add_manual`]):
    /// an Undo hands such a name's wording back unless something else
    /// uses the name (Q5 on #1961).
    pub(super) made: HashSet<u64>,
    /// The door revision whose wordings the index holds.
    indexed: Option<u64>,
    /// The names its door links into each name, by that name's id, as of
    /// a door revision ([`Review::merged_keys`]).
    links: std::sync::Mutex<Option<(u64, Arc<Links>)>>,
}
impl IdentityStore {
    /// A store from a saved review: its identities, Keep choices and marks
    /// that count every mention and the wording index. Undo starts
    /// afresh.
    pub(super) fn restored(
        definitions: Vec<Identity>,
        kept: Vec<(u64, bool)>,
        every_mention: Vec<u64>,
        normalized: Vec<(Category, String, u64)>,
    ) -> Self {
        Self {
            definitions: (definitions.into_iter())
                .map(|identity| (identity.id, Arc::new(Defined::of(identity))))
                .collect(),
            policy: Arc::new(IdentityPolicy {
                kept: kept.into_iter().collect(),
                every_mention: every_mention.into_iter().collect(),
                ..IdentityPolicy::default()
            }),
            index: (normalized.into_iter())
                .map(|(category, key, id)| ((category, key), id))
                .collect(),
            ..Self::default()
        }
    }
    /// Whether a step here linked variant `group` to another identity.
    pub(super) fn linked(&self, group: u64) -> bool {
        self.policy.variants.contains_key(&group)
    }
    /// Variant `group`'s own Keep choice, where it made one.
    pub(super) fn kept(&self, group: u64) -> Option<bool> {
        self.policy.kept.get(&group).copied()
    }
    /// Whether a mark lets every mention of variant `group` count.
    pub(super) fn every_mention(&self, group: u64) -> bool {
        self.policy.every_mention.contains(&group)
    }
    /// Every mention of variant `group` counts, as part of the current
    /// undo step.
    pub(super) fn count_every_mention(&mut self, group: u64) {
        Arc::make_mut(&mut self.policy).every_mention.insert(group);
    }
    /// Links variant `group` to `target`, part of the current undo step;
    /// `None` drops its link, back to the variant's own identity.
    pub(super) fn relink(&mut self, group: u64, target: Option<u64>) {
        let policy = Arc::make_mut(&mut self.policy);
        match target {
            Some(target) => policy.variants.insert(group, target),
            None => policy.variants.remove(&group),
        };
    }
    /// Not a name decisions kept through a mark made again
    /// ([`super::Review::add_manual`]).
    pub(super) fn dropped(&self) -> &[(u64, Arc<str>)] {
        &self.policy.dropped
    }
    pub(super) fn drop_wording(&mut self, id: u64, wording: Arc<str>) {
        let dropped = &mut Arc::make_mut(&mut self.policy).dropped;
        if !dropped.contains(&(id, wording.clone())) {
            dropped.push((id, wording));
        }
    }
    pub(crate) fn normalized_identity(&self, value: &str, category: Category) -> Option<u64> {
        self.index
            .get(&(category, normalization_key(value, category)))
            .copied()
            .filter(|id| self.get(*id).is_some_and(|i| i.category == category))
    }
    /// The index holds the words of `name`, identity `id`'s, as it has them
    /// now: one only lent to it is no way to it, in any writing.
    fn index_name(&mut self, id: u64, category: Category, name: &NameView) {
        let lent = |wording: &str| Held::finds_none(name.held(wording));
        for (_, wording) in name.wordings.iter().filter(|(at, _)| lent(at)) {
            let entry = (category, normalization_key(wording, category));
            if self.index.get(&entry) == Some(&id) {
                self.index.remove(&entry);
            }
        }
        for (_, wording) in name.wordings.iter().filter(|(at, _)| !lent(at)) {
            self.index_wording(wording, category, id, true);
        }
    }
    /// `value` is a wording of identity `id`; with `keep`, unless the
    /// index has another for it.
    fn index_wording(&mut self, value: &str, category: Category, id: u64, keep: bool) {
        let entry = self
            .index
            .entry((category, normalization_key(value, category)));
        match entry {
            std::collections::hash_map::Entry::Occupied(_) if keep => {}
            entry => {
                entry.insert_entry(id);
            }
        }
    }
    /// Identity `identity`, as it reads in `door`.
    pub(crate) fn add(&mut self, identity: Identity, door: &dyn Names) {
        let id = identity.id;
        let defined = Defined::of(identity);
        match defined.view(id, defined.owner, door) {
            Some(view) => self.shown.insert(id, Arc::new(view)),
            None => self.shown.remove(&id),
        };
        self.definitions.insert(id, Arc::new(defined));
    }
    pub(crate) fn ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.definitions.keys().copied()
    }
    pub(crate) fn aliases(&self) -> impl Iterator<Item = &str> {
        self.ids()
            .filter_map(|id| self.get(id))
            .map(|i| i.alias.as_str())
    }
    /// Whether identity `id` is the review's: made and not forgotten.
    pub(super) fn defined(&self, id: u64) -> bool {
        self.definitions.contains_key(&id)
    }
    fn get(&self, id: u64) -> Option<&Identity> {
        // Removing a definition is irreversible, including for old snapshots.
        self.definitions.get(&id)?;
        self.shown.get(&id).map(Arc::as_ref)
    }
    /// Each identity as it reads now: its name in `door` and the policy's
    /// marks. One with no name reads as it was made (a proposal whose name
    /// the door could not write); one whose name the door lacks does not
    /// read at all.
    fn show(&mut self, door: &dyn Names) {
        let policy = &self.policy;
        let before = std::mem::take(&mut self.shown);
        self.shown = (self.definitions.iter())
            .filter_map(|(id, defined)| {
                let owner = policy.owners.get(id).copied().unwrap_or(defined.owner);
                let view = defined.view(*id, owner, door)?;
                Some(match before.get(id) {
                    Some(same) if **same == view => (*id, same.clone()),
                    _ => (*id, Arc::new(view)),
                })
            })
            .collect();
    }
    /// Its step log as it stands.
    pub(super) fn log(&self) -> Vec<u64> {
        self.policy.log.clone()
    }
    /// Opposites the door refused since the last call (`Changed`: another
    /// document changed the name since).
    pub(super) fn take_refused(&mut self) -> Vec<NameError> {
        std::mem::take(&mut self.refused)
    }
    pub fn on_transaction(&mut self, tx: &mdoc_history::EditorTransaction) {
        for change in &tx.changes {
            self.history
                .entry(change.before)
                .or_insert_with(|| self.policy.clone());
            if change.edits.is_empty() {
                if let Some(policy) = self.history.get(&change.after) {
                    self.policy = policy.clone();
                }
            } else {
                self.history.insert(change.after, self.policy.clone());
            }
        }
        self.history.retain(|id, _| tx.retained.contains(id));
    }
}

/// The key two wordings of one subject share: case, whitespace, quotes and
/// line-end hyphens inside words aside, and a Russian full name with a
/// patronymic in any case, in its own word order ("Эльзы-Руты Мартыновны
/// Таль-Шнейдер" is "Эльза-Рута Мартыновна Таль-Шнейдер").
pub(crate) fn normalization_key(value: &str, category: Category) -> String {
    if category == Category::Url {
        return url_key(value);
    }
    if category == Category::Email {
        // A Markdown-escaped `_` is the address's own (#746): "\_roman@…"
        // and "_roman@…" are one address.
        return canonical_raw(&value.replace("\\_", "_"));
    }
    let words = name_words(value);
    if category == Category::Person
        && words.len() == 3
        && words.iter().all(|w| cyrillic(w))
        && let Some(nominative) = crate::propagation::nominative(&words)
    {
        return nominative.join(" ");
    }
    canonical(value)
}
/// A web address's identity: `http` or `https`, a leading
/// `www.` and a trailing slash are writings of one address; anything else,
/// letter case included, is another.
fn url_key(value: &str) -> String {
    fn strip<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
        text.get(..prefix.len())
            .filter(|head| head.eq_ignore_ascii_case(prefix))
            .map(|_| &text[prefix.len()..])
    }
    let value = value.trim();
    let rest = strip(value, "https://")
        .or_else(|| strip(value, "http://"))
        .unwrap_or(value);
    let rest = strip(rest, "www.").unwrap_or(rest);
    rest.strip_suffix('/').unwrap_or(rest).to_owned()
}
fn canonical(value: &str) -> String {
    canonical_raw(&crate::view::wording(value))
}
fn canonical_raw(value: &str) -> String {
    crate::view::unwrapped(value)
        .replace(['«', '»', '“', '”'], "\"")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
/// Lowercase courtesy titles that precede a name and never identify anyone.
pub(crate) const TITLES: [&str; 7] = ["mr", "mrs", "ms", "miss", "mx", "dr", "prof"];
fn name_parts(value: &str) -> Vec<String> {
    value
        .split(|c: char| !c.is_alphabetic())
        .filter(|v| !v.is_empty())
        .map(str::to_lowercase)
        .filter(|v| v != "ип" && !TITLES.contains(&v.as_str()))
        .collect()
}
/// Whitespace-separated name words, lowercased, without titles or edge
/// punctuation: "Ms. O'Neil," → `["o'neil"]`.
pub(crate) fn name_words(value: &str) -> Vec<String> {
    name_words_cased(value)
        .into_iter()
        .map(|w| w.to_lowercase())
        .collect()
}
/// [`name_words`] as written, so a lowercase particle ("де") can be told
/// from a given name ("Van Morrison"). A word split by a line-end hyphen is
/// one word ("Верес-\nтова" is "Верестова").
pub(crate) fn name_words_cased(value: &str) -> Vec<String> {
    crate::view::unwrapped(&crate::view::wording(value))
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphabetic()).to_owned())
        .filter(|w| !w.is_empty() && !TITLES.contains(&w.to_lowercase().as_str()))
        .collect()
}
/// Lowercase Cyrillic, with hyphens, and spaces inside a surname with a
/// particle ("де лаваль").
pub(crate) fn cyrillic(word: &str) -> bool {
    word.chars()
        .all(|c| matches!(c, 'а'..='я' | 'ё' | '-' | ' '))
}
/// Lowercase particles that belong to the surname after them ("де Лаваль",
/// "van der Berg", "ибн Рушд"): the rule pack's PERSON particles (#403).
const PARTICLES: [&str; 37] = [
    "de",
    "van",
    "von",
    "der",
    "den",
    "da",
    "di",
    "du",
    "del",
    "della",
    "le",
    "la",
    "dos",
    "das",
    "ter",
    "ten",
    "bin",
    "ibn",
    "al",
    "фон",
    "ван",
    "де",
    "дер",
    "ден",
    "да",
    "ди",
    "дю",
    "дель",
    "делла",
    "ла",
    "ля",
    "ле",
    "эль",
    "бен",
    "бин",
    "ибн",
    "аль",
];
/// A particle as written: lowercase only, so "Van" in "Van Morrison" is a
/// given name.
pub(crate) fn is_particle(word: &str) -> bool {
    PARTICLES.contains(&word)
}
/// Name words as written, lowercased, with each run of lowercase particles
/// joined to the word after it: `["Генриетта", "Яновна", "де", "Лаваль"]` →
/// `["генриетта", "яновна", "де лаваль"]`.
pub(crate) fn merge_particles<S: AsRef<str>>(words: &[S]) -> Vec<String> {
    let mut merged = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    for word in words {
        let word = word.as_ref();
        pending.push(word.to_lowercase());
        if !is_particle(word) {
            merged.push(pending.join(" "));
            pending.clear();
        }
    }
    merged.extend(pending);
    merged
}
pub(crate) fn patronymic(word: &str) -> bool {
    ["ович", "евич", "овна", "евна", "ична"]
        .iter()
        .any(|s| word.ends_with(s))
}
/// How surely a Russian word is a surname: 2 for endings first names almost
/// never have, 1 for "-ина" (Петрова Ирина, Ирина Пушкина), 0 otherwise.
fn russian_surname_score(word: &str) -> u8 {
    const STRONG: [&str; 10] = [
        "ов", "ев", "ёв", "ова", "ева", "ёва", "ский", "ская", "цкий", "цкая",
    ];
    if STRONG.iter().any(|s| word.ends_with(s)) {
        2
    } else if ["ин", "ын", "ина", "ына"].iter().any(|s| word.ends_with(s)) {
        1
    } else {
        0
    }
}
/// The surname and given names of a full person name, or `None` when the
/// wording is not one (a single word, initials) or the surname is ambiguous.
pub(crate) fn split_full_name(value: &str) -> Option<(String, Vec<String>)> {
    split_full_name_inflected(value).map(|(surname, given, _)| (surname, given))
}
/// A full name's surname and given names as the document wrote them.
pub(crate) type Written = Option<(String, Vec<String>)>;
/// [`split_full_name`], in the nominative when the name came inflected
/// ("Эльзе-Руте Мартыновне Таль-Шнейдер"), with the words as written then.
pub(crate) fn split_full_name_inflected(value: &str) -> Option<(String, Vec<String>, Written)> {
    let mut words = name_words(value);
    let full = |w: &String| {
        w.chars().filter(|c| c.is_alphabetic()).count() > 1
            && w.chars()
                .all(|c| c.is_alphabetic() || matches!(c, '-' | '\'' | '’'))
    };
    if !(2..=4).contains(&words.len()) || !words.iter().all(full) {
        return None;
    }
    // A lowercase particle is part of the surname after it.
    words = merge_particles(&name_words_cased(value));
    if words.len() < 2 {
        return None;
    }
    let last = words.len() - 1;
    let russian = words.iter().all(|w| cyrillic(w));
    // An inflected name with a patronymic is read in the nominative
    // ("Павлову Дмитрию Андреевичу": Павлов Дмитрий Андреевич).
    let nominative = (russian && words.len() >= 3)
        .then(|| crate::propagation::nominative(&words))
        .flatten();
    let mut written = None;
    if let Some(nominative) = nominative {
        written = Some(std::mem::replace(&mut words, nominative));
    }
    // Still inflected, or first name + patronymic, which has no surname.
    if russian
        && words
            .iter()
            .any(|w| crate::propagation::patronymic_like(w) && (!patronymic(w) || words.len() == 2))
    {
        return None;
    }
    let surname = if !russian {
        last
    } else if words.len() == 3 && patronymic(&words[2]) && !patronymic(&words[1]) {
        0
    } else if words.len() == 3 && patronymic(&words[1]) {
        2
    } else if words.len() == 2 {
        // "Петров Иван" or "Иван Петров"; "Ирина Пушкина" is left unsplit.
        match russian_surname_score(&words[0]).cmp(&russian_surname_score(&words[1])) {
            std::cmp::Ordering::Greater => 0,
            std::cmp::Ordering::Less => 1,
            std::cmp::Ordering::Equal if russian_surname_score(&words[1]) == 0 => 1,
            std::cmp::Ordering::Equal => return None,
        }
    } else {
        last
    };
    let written = written.map(|mut written| (written.remove(surname), written));
    let surname = words.remove(surname);
    (surname.chars().count() >= 3).then_some((surname, words, written))
}
/// Lowercase wordings that stand for `surname` alone: itself and, for a
/// Russian surname, its conservative case forms ("раман" → "рамана",
/// "раману"). Some forms are shared with relatives ("петрова"), so a form
/// links only when one full name fits.
pub(crate) fn surname_forms(surname: &str) -> Vec<String> {
    // With a particle: its forms with the particle and without it ("де
    // Лаваль", "Лаваль").
    if let Some((particles, base)) = surname.rsplit_once(' ') {
        let base = surname_forms(base);
        let mut forms: Vec<String> = base.iter().map(|f| format!("{particles} {f}")).collect();
        forms.extend(base);
        forms.sort_unstable();
        forms.dedup();
        return forms;
    }
    let mut forms = vec![surname.to_owned()];
    if cyrillic(surname) {
        let mut decline = |stem: &str, endings: &[&str]| {
            forms.extend(endings.iter().map(|e| format!("{stem}{e}")));
        };
        if let Some(stem) = surname
            .strip_suffix("ий")
            .filter(|s| s.ends_with("ск") || s.ends_with("цк"))
        {
            decline(stem, &["ого", "ому", "им", "ом"]);
        } else if let Some(stem) = surname
            .strip_suffix("ая")
            .filter(|s| s.ends_with("ск") || s.ends_with("цк"))
        {
            decline(stem, &["ой", "ую"]);
        } else if ["ова", "ева", "ёва", "ина", "ына"]
            .iter()
            .any(|s| surname.ends_with(s))
        {
            // A feminine nominative, or the genitive of "Петров".
            let stem = surname.strip_suffix('а').unwrap();
            decline(stem, &["ой", "у", "", "ым", "е"]);
        } else if surname
            .chars()
            .next_back()
            .is_some_and(|c| !"аеёиоуыэюяйь-".contains(c))
        {
            let instrumental = if ["ов", "ев", "ёв", "ин", "ын"]
                .iter()
                .any(|s| surname.ends_with(s))
            {
                "ым"
            } else {
                "ом"
            };
            decline(surname, &["а", "у", instrumental, "е"]);
        }
    }
    forms.sort_unstable();
    forms.dedup();
    forms
}
fn surname_related(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    // Suggestions only: Russian case endings with two matching initials. A
    // shared surname or character similarity never establishes identity.
    let stem = |s: &str| {
        for suffix in [
            "овой", "евым", "овым", "еву", "ову", "ева", "ова", "евой", "ину", "ина", "иной", "ым",
            "ой", "ую", "у", "а",
        ] {
            if let Some(stem) = s.strip_suffix(suffix)
                && stem.chars().count() >= 5
            {
                return stem.to_owned();
            }
        }
        s.to_owned()
    };
    stem(a) == stem(b)
}
fn related_name(a: &str, b: &str) -> bool {
    let a = name_parts(a);
    let b = name_parts(b);
    if a.len() != 3 || b.len() != 3 {
        return false;
    }
    if b[1].chars().count() == 1 && b[2].chars().count() == 1 {
        let initials = |x: &str, y: &str| x.chars().next() == y.chars().next();
        return (surname_related(&a[0], &b[0]) && initials(&a[1], &b[1]) && initials(&a[2], &b[2]))
            || (surname_related(&a[2], &b[0]) && initials(&a[0], &b[1]) && initials(&a[1], &b[2]));
    }
    a.iter().zip(&b).all(|(x, y)| surname_related(x, y))
}
/// Whether `part` occurs as whole words inside the longer `whole` ("Raman" in
/// "Priya Raman"): a proposed link, never an automatic one.
/// Containment suggests only names: "Alice" inside `Alice@example.com` is not
/// that email's identity.
fn is_name(category: Category) -> bool {
    matches!(category, Category::Person | Category::Organization)
}
fn contained_name(whole: &str, part: &str) -> bool {
    whole.len() > part.len()
        && whole
            .match_indices(part)
            .any(|(start, _)| exact_boundary(whole, &(start..start + part.len()), part))
}
impl Review {
    /// Its door's table forgot names since, here or elsewhere: each
    /// identity of one, now or at any point of undo history, is forgotten
    /// here too, its replaced occurrences kept (Decision 16).
    pub fn follow_forgotten(&mut self) {
        // A name merged into a forgotten one is itself again first.
        self.regroup();
        // From one read of the table: a key only an undo state shows is
        // one of them too.
        let keys: Vec<String> = (self.names.names.names().into_iter())
            .filter(|name| name.forgotten)
            .map(|name| name.id)
            .collect();
        for key in keys {
            self.forget_here(&key);
        }
    }
    /// The identities keyed `key` are of a forgotten name here: nothing kept
    /// and no owner names them, now or in undo history, as in a review opened
    /// again. Every place stays: its replaced occurrences show its own alias,
    /// and what the user decided nothing about is still to review in each
    /// state Undo and Redo reach (#1996).
    fn forget_here(&mut self, key: &str) {
        let store = &self.identities;
        let ids: HashSet<u64> = (store.ids())
            .filter(|id| store.definitions.get(id).is_some_and(|i| i.key == key))
            .collect();
        if ids.is_empty() {
            return;
        }
        self.revision.advance();
        for id in &ids {
            self.tracking.disown(*id);
        }
        let store = &mut self.identities;
        store.index.retain(|_, owner| !ids.contains(owner));
        let owned = |owner: &Option<u64>| owner.is_some_and(|owner| ids.contains(&owner));
        for defined in (store.definitions.values_mut()).filter(|defined| owned(&defined.owner)) {
            Arc::make_mut(defined).owner = None;
        }
        for policy in std::iter::once(&mut store.policy).chain(store.history.values_mut()) {
            if policy.owners.values().any(owned) {
                for owner in Arc::make_mut(policy).owners.values_mut() {
                    *owner = owner.filter(|owner| !ids.contains(owner));
                }
            }
        }
        self.show_names();
    }
    /// Variant `group`, a find of identity `from`, is `to`'s now, and with
    /// `before` in every state Undo and Redo reach where it was `from`'s.
    pub(super) fn reassign(&mut self, group: u64, from: u64, to: u64, before: bool) {
        let lineage: Vec<u64> = self.variant_lineage(group).map(|g| g.id).collect();
        let own = |variants: &HashMap<u64, u64>| {
            (lineage.iter().find_map(|id| variants.get(id))).copied()
        };
        let store = &mut self.identities;
        for policy in store.history.values_mut() {
            let (was, to) = match before {
                true => (Some(from), to),
                // Where none is written it would follow the variant.
                false => (None, from),
            };
            if own(&policy.variants) == was {
                Arc::make_mut(policy).variants.insert(group, to);
            }
        }
        if own(&store.policy.variants) == Some(from) {
            Arc::make_mut(&mut store.policy).variants.insert(group, to);
        }
        if let Some(variant) = self.candidates.variant_mut(group) {
            if variant.identity == from {
                variant.identity = to;
            }
            if variant.own == Some(from) {
                variant.own = Some(to);
            }
        }
        self.revision.advance();
    }
    /// Stop proposing `category`: forget its identities that are
    /// scan proposals only. An identity that replaced text (now or in undo
    /// history), or that has a manual, Project or restored variant, stays.
    /// Returns how many identities were forgotten.
    pub fn withdraw_detected(&mut self, category: Category) -> usize {
        let ids: Vec<_> = self
            .identities
            .ids()
            .filter(|&id| {
                let mut variants = self
                    .variants()
                    .iter()
                    .filter(|variant| self.variant_identity(variant.id) == Some(id))
                    .peekable();
                self.identity(id).is_some_and(|i| i.category == category)
                    && variants.peek().is_some()
                    && variants.all(|variant| variant.detected && self.mark_priority(variant) == 0)
                    && !self.tracking.uses_identity(id)
            })
            .collect();
        for &id in &ids {
            self.forget_identity(id);
        }
        ids.len()
    }
    /// Forget the mapping in live state and metadata history. Text is untouched;
    /// undo/redo cannot bring this mapping back.
    pub fn forget_identity(&mut self, id: u64) {
        self.revision.advance();
        let groups: HashSet<_> = self
            .variants()
            .iter()
            .filter(|variant| {
                self.variant_identity(variant.id) == Some(id)
                    && !self.candidates().iter().any(|candidate| {
                        candidate.variant == variant.id
                            && self
                                .occurrence_identity(candidate.variant, &candidate.range)
                                .is_some_and(|owner| owner != id)
                    })
            })
            .map(|variant| variant.id)
            .collect();
        self.candidates.forget(&groups);
        self.tracking.forget_identity(id);
        self.identities.definitions.remove(&id);
        self.identities.shown.remove(&id);
        for defined in self.identities.definitions.values_mut() {
            if defined.owner == Some(id) {
                Arc::make_mut(defined).owner = None;
            }
        }
        for identity in self.identities.shown.values_mut() {
            if identity.owner == Some(id) {
                Arc::make_mut(identity).owner = None;
            }
        }
        self.identities.index.retain(|_, owner| *owner != id);
        let scrub = |policy: &mut IdentitySnapshot| {
            let policy = Arc::make_mut(policy);
            policy.owners.remove(&id);
            policy.dropped.retain(|(owner, _)| *owner != id);
            policy
                .variants
                .retain(|group, owner| !groups.contains(group) && *owner != id);
            policy.kept.retain(|group, _| !groups.contains(group));
            for owner in policy.owners.values_mut() {
                if *owner == Some(id) {
                    *owner = None;
                }
            }
        };
        scrub(&mut self.identities.policy);
        for policy in self.identities.history.values_mut() {
            scrub(policy);
        }
        // A name merged into it shows as its group still.
        self.follow_links();
        self.show_names();
        self.discovery_version += 1;
        let source = self.source.clone();
        self.refresh(&source);
    }
    pub fn identity(&self, id: u64) -> Option<&Identity> {
        self.identities.get(id)
    }
    pub fn variant_identity(&self, group: u64) -> Option<u64> {
        self.own_identity(group).map(|id| self.shown_as(id))
    }
    /// The identity variant `group` is of, whatever its name shows as: what
    /// its occurrences are saved under.
    pub(super) fn own_identity(&self, group: u64) -> Option<u64> {
        // One whose name its door lacks stays its own: its mentions stay
        // open rather than drop out of the review.
        self.variant_lineage(group)
            .find_map(|g| self.identities.policy.variants.get(&g.id).copied())
            .or_else(|| self.variant(group).map(|g| g.identity))
            .filter(|id| self.identities.defined(*id))
    }
    /// [`Self::own_identity`] of the mention at `range`: what a Keep of it
    /// is recorded under, so an unlink leaves it its own name's.
    pub(super) fn own_occurrence(&self, group: u64, range: &Range<usize>) -> Option<u64> {
        (self.tracking.assignment(range).map(|a| a.identity)).or_else(|| self.own_identity(group))
    }
    /// The keys of the names its door links into identity `id`'s, link by
    /// link. Never its own.
    pub(crate) fn merged_keys(&self, id: u64) -> Vec<String> {
        let links = self.links();
        let Some(own) = self.identity(id).map(|i| i.key.clone()) else {
            return Vec::new();
        };
        let mut into = vec![own];
        let mut at = 0;
        while at < into.len() {
            for name in links.get(&into[at]).into_iter().flatten() {
                if !into.contains(name) {
                    into.push(name.clone());
                }
            }
            at += 1;
        }
        into.split_off(1)
    }

    /// The names its door links into each name, read once per revision.
    fn links(&self) -> Arc<Links> {
        let door = self.names.names.as_ref();
        let revision = door.revision();
        let mut cached =
            (self.identities.links.lock()).unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((at, links)) = cached.as_ref()
            && *at == revision
        {
            return links.clone();
        }
        let mut links = Links::new();
        for name in door.names() {
            if let Some(into) = name.merged_into {
                links.entry(into).or_default().push(name.id);
            }
        }
        let links = Arc::new(links);
        *cached = Some((revision, links.clone()));
        links
    }

    /// The identity here whose name identity `id` shows as, once this
    /// review followed the link ([`Self::follow_links`]): itself when none.
    pub(super) fn shown_as(&self, id: u64) -> u64 {
        self.roots.get(&id).copied().unwrap_or(id)
    }
    fn variant_lineage(&self, group: u64) -> impl Iterator<Item = &super::Variant> {
        std::iter::successors(self.variant(group), |g| {
            g.source_variant.and_then(|id| self.variant(id))
        })
    }
    pub fn occurrence_identity(&self, group: u64, range: &Range<usize>) -> Option<u64> {
        self.tracking
            .assignment(range)
            .map(|a| self.shown_as(a.identity))
            .or_else(|| self.variant_identity(group))
    }
    pub fn identity_snapshot(&self) -> IdentitySnapshot {
        self.identities.policy.clone()
    }
    /// The policy of `snapshot`, its name steps undone or done again
    /// through the door to match (Decision 39).
    pub fn restore_identity_snapshot(&mut self, snapshot: IdentitySnapshot) {
        self.revision.advance();
        let before = self.identities.log();
        self.identities.policy = snapshot;
        self.replay(&before);
        self.sync_identity_variants();
    }
    /// The review shows `snapshot` while a host stages a text commit
    /// around an action its door has done: the door is not asked again,
    /// so another document's action in between cannot come between the
    /// two (#1632's review, round 2, finding 2).
    pub fn stage_identity_snapshot(&mut self, snapshot: IdentitySnapshot) {
        self.revision.advance();
        self.identities.policy = snapshot;
        self.sync_identity_variants();
    }
    /// After the policy moved from one whose step log was `before`: undo
    /// the steps it no longer has, newest first, and do again those it
    /// gained, oldest first. One the door refuses is left as the door has
    /// it and noted ([`Self::take_name_refusals`]).
    pub(super) fn replay(&mut self, before: &[u64]) {
        let now = self.identities.policy.log.clone();
        let same = (before.iter().zip(&now))
            .take_while(|(a, b)| a == b)
            .count();
        let undone = before[same..].iter().rev().map(|step| (*step, false));
        let redone = now[same..].iter().map(|step| (*step, true));
        for (number, again) in undone.chain(redone).collect::<Vec<_>>() {
            let Some(mut step) = self.identities.steps.get(&number).cloned() else {
                continue;
            };
            // A name something else depends on keeps the wordings its
            // mark brought: the step retires, the wording stays its own,
            // and the occurrence is a proposal again (Q5 on #1961).
            if !again && self.identities.made.contains(&number) && self.hands_back_used(&step) {
                self.identities.steps.remove(&number);
                continue;
            }
            let crossed = step.checks.clone();
            let door = self.names.names.clone();
            let done = match again {
                true => door.redo(&mut step),
                false => door.undo(&mut step),
            };
            match done {
                Ok(()) => {
                    for (other, kept) in &mut self.identities.steps {
                        if *other != number {
                            kept.follow(&crossed, &step);
                        }
                    }
                    self.identities.steps.insert(number, step);
                }
                // Retired: the door has the name as another document left
                // it, and no later travel takes this step up again.
                Err(refused) => {
                    self.identities.steps.remove(&number);
                    self.identities.refused.push(refused);
                }
            }
        }
        if before.len() != same || now.len() != same {
            self.follow_links();
        }
    }
    /// Whether undoing `step` hands back a wording of a name something
    /// besides this review uses: another document of its owner, a Same as,
    /// or a merge into or out of it.
    fn hands_back_used(&self, step: &super::names::NameStep) -> bool {
        let super::names::NameStepKind::Wordings(changed) = &step.kind else {
            return false;
        };
        let door = self.names.names.as_ref();
        let all = door.names();
        (changed.iter())
            .filter(|(was, _)| was.by == super::names::By::Lent && was.left)
            .any(|(_, is)| {
                let Some(name) = all.iter().find(|n| n.id == is.name) else {
                    return false;
                };
                door.used_besides(&name.id)
                    || name.merged_into.is_some()
                    || all
                        .iter()
                        .any(|other| other.merged_into.as_ref() == Some(&name.id))
                    || (name.held.iter())
                        .any(|(id, held)| *id != is.wording && *held == super::names::Held::Lent)
            })
    }
    /// Name steps an Undo or Redo could not take back or do again, since
    /// the last call: the door's table changed under them.
    pub fn take_name_refusals(&mut self) -> Vec<NameError> {
        self.identities.take_refused()
    }
    /// Note `step`, which the door just made, in the current state's log.
    pub(super) fn record(&mut self, step: super::names::NameStep) {
        let store = &mut self.identities;
        store.last_step += 1;
        store.steps.insert(store.last_step, step);
        let number = store.last_step;
        Arc::make_mut(&mut store.policy).log.push(number);
    }
    /// Each identity reads its name in the door as it stands now, and the
    /// index takes the wordings its names gained since, another member's
    /// too (rollup #1630, finding 3).
    pub(super) fn show_names(&mut self) {
        let door = self.names.names.clone();
        self.identities.show(door.as_ref());
        let revision = door.revision();
        if self.identities.indexed == Some(revision) {
            return;
        }
        self.identities.indexed = Some(revision);
        let known: Vec<(u64, String, Category)> = (self.identities.ids())
            .filter_map(|id| (self.identities.get(id)).map(|i| (id, i.key.clone(), i.category)))
            .filter(|(_, key, _)| !key.is_empty())
            .collect();
        for (id, key, category) in known {
            if let Some(name) = door.name(&key) {
                self.identities.index_name(id, category, &name);
            }
        }
    }
    pub fn commit_identity_snapshot(&mut self, before: u64, after: u64, old: IdentitySnapshot) {
        self.revision.advance();
        self.identities.history.insert(before, old);
        self.identities
            .history
            .insert(after, self.identities.policy.clone());
    }
    pub(super) fn sync_identity_variants(&mut self) {
        self.show_names();
        let policies: Vec<_> = self
            .variants()
            .iter()
            .map(|group| {
                let kept = self
                    .variant_lineage(group.id)
                    .find_map(|g| self.identities.policy.kept.get(&g.id).copied())
                    .unwrap_or(group.keep_default);
                (kept, self.variant_identity(group.id))
            })
            .collect();
        let mut matching_changed = false;
        for (group, (kept, id)) in self.candidates.variants.iter_mut().zip(policies) {
            group.kept = kept;
            if let Some(identity) = id.and_then(|id| self.identities.get(id)) {
                matching_changed |= matches!(group.category, Category::Url | Category::Email)
                    != matches!(identity.category, Category::Url | Category::Email);
                group.category = identity.category;
                group.replacement.clone_from(&identity.alias);
            }
        }
        if matching_changed {
            self.candidates.matcher = None;
            self.discovery_version += 1;
        }
    }
    /// Identities that still own a pending or applied mention. One whose
    /// mentions all moved elsewhere frees its alias.
    pub fn active_identities(&self) -> Vec<u64> {
        let mut ids: HashSet<_> = self
            .candidates()
            .iter()
            .filter(|c| self.variant(c.variant).is_some_and(|g| !g.kept))
            .filter_map(|c| self.occurrence_identity(c.variant, &c.range))
            .collect();
        ids.extend(
            self.applied()
                .iter()
                .map(|a| a.step.identity)
                .filter(|id| *id != 0),
        );
        let mut ids: Vec<_> = ids.into_iter().collect();
        ids.sort_unstable();
        ids
    }
    pub fn identity_count(&self, id: u64) -> usize {
        self.candidates()
            .iter()
            .filter(|o| self.occurrence_identity(o.variant, &o.range) == Some(id))
            .count()
            + self
                .applied()
                .iter()
                .filter(|o| o.step.identity == id)
                .count()
    }
    /// A variant off only by default: an undone step that switched it on
    /// (a Project join, a manual addition) withdrew it. No Keep of its own.
    pub(super) fn withdrawn(&self, group: u64) -> bool {
        self.variant(group).is_some_and(|g| g.keep_default)
            && !self
                .variant_lineage(group)
                .any(|g| self.identities.policy.kept.contains_key(&g.id))
    }
    /// Whether the user's mark of variant `group` was taken back (Cancel,
    /// Undo) and nothing else knows its wording: no scan found it, and no
    /// mention of it is kept, replaced or proposed. A name an undone
    /// Project join withdrew is no mark.
    pub fn cancelled_mark(&self, group: u64) -> bool {
        self.taken_back(group) && !self.candidates().iter().any(|c| c.variant == group)
    }
    /// [`Self::cancelled_mark`] before discovery drops its mentions.
    pub(super) fn taken_back(&self, group: u64) -> bool {
        self.withdrawn(group)
            && self.marked(group)
            && self.variant(group).is_some_and(|variant| {
                let wording = variant.original.as_ref();
                !self
                    .tracking
                    .exclusions
                    .iter()
                    .any(|e| !e.silent && e.original.as_ref() == wording)
                    && !self
                        .applied()
                        .iter()
                        .any(|a| a.step.original_shared().as_ref() == wording)
            })
    }
    /// Marked by hand, a spelling of such a wording, or a form a mark found.
    fn marked(&self, group: u64) -> bool {
        self.variant_lineage(group)
            .any(|g| g.priority > 0 || g.recognizer == Some(super::Recognizer::Propagation))
    }
    /// Marked by hand, or a spelling of such a wording, the mark in place.
    pub(super) fn marked_by_hand(&self, group: u64) -> bool {
        self.variant_lineage(group)
            .any(|g| self.mark_priority(g) > 0)
    }
    /// The variants whose wordings this review knows: pending, replaced and
    /// kept ones, not those of a mark taken back.
    pub fn known_variants(&self) -> impl Iterator<Item = &super::Variant> {
        self.variants()
            .iter()
            .filter(|variant| !self.cancelled_mark(variant.id))
    }
    /// Forget the cancelled mark of `original`, so the undo step that seeds
    /// it now starts as if it was never marked: Redo cannot reach the mark
    /// any more. Outside a step, [`Self::set_aside_mark`] keeps it for Redo.
    pub(super) fn forget_cancelled(&mut self, original: &str) {
        let Some(id) = self
            .candidates
            .by_original(original)
            .filter(|id| self.cancelled_mark(*id))
        else {
            return;
        };
        let groups = self
            .variants()
            .iter()
            .map(|variant| variant.id)
            .filter(|group| {
                self.variant_lineage(*group).any(|g| g.id == id) && self.cancelled_mark(*group)
            })
            .collect();
        self.candidates.forget(&groups);
        self.discovery_version += 1;
    }
    /// A mark in place that Cancel or Undo can still take back.
    pub(super) fn cancellable_mark(&self, group: u64) -> bool {
        self.marked(group)
            && self
                .variant(group)
                .is_some_and(|v| v.keep_default && !v.kept)
            && self.identities.history.values().any(|policy| {
                !self
                    .variant_lineage(group)
                    .any(|g| policy.kept.contains_key(&g.id))
            })
    }
    /// A manual mark's priority, while the mark is in place.
    pub(super) fn mark_priority(&self, variant: &super::Variant) -> u64 {
        if variant.priority > 0
            && self
                .variant_lineage(variant.id)
                .any(|g| self.identities.policy.kept.contains_key(&g.id))
        {
            variant.priority
        } else {
            0
        }
    }
    /// A scan found what `group`, a cancellable mark or a cancelled one,
    /// marks, in `category` (or identity `link` takes it): until
    /// [`Self::put_back_mark`], as if the scan alone had seeded it, which is
    /// what taking the mark back returns to. The mark's category and matching become part of the
    /// undo steps that hold it.
    pub(super) fn set_aside_mark(
        &mut self,
        group: u64,
        category: Category,
        link: Option<u64>,
    ) -> Result<SetAside, NameError> {
        let identity = self.variant_identity(group);
        let original = self.variant(group).map(|v| v.original.clone());
        let base = self.variant(group).map(|v| v.identity);
        // Its base as its name reads now.
        let same = base
            .and_then(|id| self.identities.get(id))
            .is_some_and(|i| i.category == category);
        let same = same && link.is_none();
        let cancelled = self.cancelled_mark(group);
        let target = match (same, &original) {
            (true, _) | (_, None) => base,
            (false, Some(original)) => {
                // Its refusal comes back before anything is set aside
                // (#1645, item 4).
                let link = link.filter(|id| !self.forgotten_here(*id));
                let id = match link {
                    Some(link) => {
                        self.hold_wording(link, original, How::Found)?;
                        link
                    }
                    None => self.identity_of(original, category, None, None)?,
                };
                self.remember_normalized(original, category, id);
                Some(id)
            }
        };
        // The forms the mark of a person found too, while it is in place.
        let forms = category == Category::Person && !cancelled;
        let groups: HashSet<_> = self
            .variants()
            .iter()
            .filter(|variant| {
                variant.keep_default
                    && self.variant_lineage(variant.id).any(|g| {
                        g.id == group
                            || (forms
                                && g.recognizer == Some(super::Recognizer::Propagation)
                                && self.variant_identity(g.id) == identity)
                    })
            })
            .map(|variant| variant.id)
            .collect();
        let spellings: HashSet<_> = groups
            .iter()
            .copied()
            .filter(|id| self.variant_lineage(*id).any(|g| g.id == group))
            .collect();
        for variant in &mut self.candidates.variants {
            if !groups.contains(&variant.id) {
                continue;
            }
            variant.keep_default = false;
            if spellings.contains(&variant.id) {
                variant.detected = true;
                variant.recognizer = None;
                variant.mid_sentence = false;
                variant.cues = None;
                variant.managed = false;
                variant.own = None;
                variant.surname = false;
                if let (Some(target), true) = (target, Some(variant.identity) == base) {
                    variant.identity = target;
                }
            }
        }
        let policy = Arc::make_mut(&mut self.identities.policy);
        let aside = SetAside {
            group,
            base,
            kept: policy.kept.remove(&group),
            assigned: policy.variants.remove(&group),
        };
        policy.every_mention.remove(&group);
        self.sync_identity_variants();
        self.discovery_version += 1;
        Ok(aside)
    }
    /// Cancellable marks with a mention over one of `ranges` propose nothing
    /// until [`Self::show_marks`]: what a scan found there has its own.
    pub(super) fn hide_marks_over(&mut self, ranges: &[Range<usize>]) -> Vec<(u64, Option<bool>)> {
        let marks: HashSet<u64> = (self.variants().iter())
            .map(|v| v.id)
            .filter(|id| self.cancellable_mark(*id))
            .collect();
        let over: HashSet<u64> = (self.candidates().iter())
            .filter(|c| marks.contains(&c.variant))
            .filter(|c| ranges.iter().any(|r| super::overlaps(r, &c.range)))
            .map(|c| c.variant)
            .collect();
        over.into_iter()
            .map(|id| {
                let kept = self.identities.policy.kept.get(&id).copied();
                self.set_kept(id, true);
                (id, kept)
            })
            .collect()
    }
    pub(super) fn show_marks(&mut self, hidden: Vec<(u64, Option<bool>)>) {
        for (id, kept) in hidden {
            let policy = Arc::make_mut(&mut self.identities.policy);
            match kept {
                Some(kept) => policy.kept.insert(id, kept),
                None => policy.kept.remove(&id),
            };
        }
        self.sync_identity_variants();
        self.discovery_version += 1;
    }
    /// The mark is in place again.
    pub(super) fn put_back_mark(&mut self, aside: SetAside) {
        let group = aside.group;
        let moved = aside
            .base
            .filter(|id| self.variant(group).is_some_and(|v| v.identity != *id));
        // Each step keeps the identity it gave the mark: its own link, a
        // link of the spelling it came from, or the mark's seed.
        let lineage: Vec<u64> = self.variant_lineage(group).map(|g| g.id).collect();
        let policy = Arc::make_mut(&mut self.identities.policy);
        if let Some(kept) = aside.kept {
            policy.kept.insert(group, kept);
        }
        if let Some(assigned) = aside.assigned {
            policy.variants.insert(group, assigned);
        }
        for policy in
            std::iter::once(&mut self.identities.policy).chain(self.identities.history.values_mut())
        {
            if !policy.kept.contains_key(&group) {
                continue;
            }
            let policy = Arc::make_mut(policy);
            policy.every_mention.insert(group);
            if let Some(base) = moved
                && !lineage.iter().any(|id| policy.variants.contains_key(id))
            {
                policy.variants.insert(group, base);
            }
        }
        self.sync_identity_variants();
        self.discovery_version += 1;
    }
    pub(super) fn set_kept(&mut self, group: u64, kept: bool) {
        Arc::make_mut(&mut self.identities.policy)
            .kept
            .insert(group, kept);
        self.sync_identity_variants();
    }
    /// Renames `id`, every mention of it; `one`: the one it has, which
    /// decides no other.
    pub fn rename_mentions(&mut self, id: u64, alias: &str, one: bool) -> Result<(), String> {
        self.revision.advance();
        if let Some(refusal) = self.alias_refusal(id, alias) {
            return Err(refusal.into());
        }
        if !valid_replacement(alias) {
            return Err("Use an ASCII alias with letters, digits, underscores or hyphens (up to 128 characters).".into());
        }
        if self
            .active_identities()
            .into_iter()
            .any(|other| other != id && self.identity(other).is_some_and(|i| i.alias == alias))
        {
            return Err(
                "That alias belongs to another identity. Use Assign or Merge instead.".into(),
            );
        }
        // One a name merged into another group still holds, as its own alias
        // or an earlier one, names that group and restores it: this one
        // taking it would give one alias two ids (property test seed 431).
        // One merged into this identity itself hands it back, as below.
        let in_other_group = |other: u64| {
            (self.identity(other)).is_some_and(|o| {
                (self.identities.ids()).any(|holder| {
                    holder != other && holder != id && self.merged_keys(holder).contains(&o.key)
                })
            })
        };
        let held = (self.identities.ids()).any(|other| {
            other != id
                && self.identity(other).is_some_and(|i| i.alias == alias)
                && in_other_group(other)
        });
        if held {
            return Err(
                "That alias belongs to another identity. Use Assign or Merge instead.".into(),
            );
        }
        let identity = self
            .identity(id)
            .ok_or("Identity is no longer available.")?
            .clone();
        if identity.alias == alias && identity.custom_alias {
            return Ok(());
        }
        if identity.alias != alias && self.in_text(alias) {
            return Err(IN_TEXT.into());
        }
        // An identity no mention uses keeps its alias all the same: one
        // alias names one name for good (Decision 27).
        let other = (self.identities.ids()).find(|&other| {
            other != id
                && (self.identity(other)).is_some_and(|i| i.alias == alias && i.key != identity.key)
        });
        if other.is_some() {
            return Err(
                "That alias belongs to another identity. Use Assign or Merge instead.".into(),
            );
        }
        self.name_action(id, |door, key| match one {
            true => door.rename_one(key, alias),
            false => door.rename(key, alias),
        })?;
        self.sync_identity_variants();
        Ok(())
    }
    pub fn rename_identity(&mut self, id: u64, alias: &str) -> Result<(), String> {
        self.rename_mentions(id, alias, false)
    }
    /// Its door notes that the last find of `wording` went from `name` to
    /// another name, in the current state's log when `step`: the Undo of
    /// what took it brings it back.
    pub(super) fn leave_wording(&mut self, name: &str, wording: &str, step: bool) {
        // A name that does not hold it has nothing to lose.
        if let Ok(left) = self.names.names.leave_wording(name, wording)
            && step
        {
            self.record(left);
        }
    }
    /// `act` on the name of identity `id` in its door, its step in the log.
    /// A refusal comes back as a message and changes nothing.
    fn name_action(
        &mut self,
        id: u64,
        act: impl Fn(&dyn Names, &str) -> Result<super::names::NameStep, NameError>,
    ) -> Result<super::names::NameStep, String> {
        let key = (self.identity(id))
            .ok_or("Identity is no longer available.")?
            .key
            .clone();
        match act(self.names.names.as_ref(), &key) {
            Ok(step) => {
                self.record(step.clone());
                Ok(step)
            }
            Err(NameError::AliasHeld { .. }) => {
                Err("That alias belongs to another identity. Use Assign or Merge instead.".into())
            }
            Err(NameError::InvalidAlias) => Err("Use an ASCII alias with letters, digits, underscores or hyphens (up to 128 characters).".into()),
            Err(NameError::GeneratedAlias) => Err(GENERATED_ALIAS.into()),
            Err(NameError::NoAlias(category)) => {
                Err(format!("No {} alias is left.", category.token()))
            }
            Err(NameError::OtherCategory) => {
                Err("Give both the same category first, then merge them.".into())
            }
            Err(NameError::Unknown(_) | NameError::Forgotten(_)) => {
                Err("Identity is no longer available.".into())
            }
            Err(refused) => Err(refused.to_string()),
        }
    }
    /// Give identity `id`'s name, and every name it shows as one with,
    /// `category` (Decision 72). A generated alias follows the category.
    /// Its door changes the category of `id`'s whole group (Decision 72).
    /// Returns the identities whose names it changed, each to be shown
    /// anew (#1632's review, round 2, finding 5).
    pub fn recategorize_identity(
        &mut self,
        id: u64,
        category: Category,
    ) -> Result<Vec<u64>, String> {
        self.revision.advance();
        let identity = self
            .identity(id)
            .ok_or("Identity is no longer available.")?
            .clone();
        if identity.category == category {
            return Ok(Vec::new());
        }
        // An alias-shaped word of the text is no alias the door gives.
        self.learn_aliases(self.text_tokens.iter().cloned().collect::<Vec<_>>());
        let step = self.name_action(id, |door, key| door.set_category(key, category))?;
        // The identities whose names changed category lose their owner.
        let changed: Vec<String> = match step.kind {
            super::names::NameStepKind::Category { from, .. } => {
                from.into_iter().map(|(name, _)| name).collect()
            }
            _ => vec![identity.key.clone()],
        };
        let moved: Vec<u64> = (self.identities.ids())
            .filter(|other| {
                *other == id
                    || self
                        .identity(*other)
                        .is_some_and(|i| changed.contains(&i.key))
            })
            .collect();
        let policy = Arc::make_mut(&mut self.identities.policy);
        for other in &moved {
            policy.owners.insert(*other, None);
        }
        self.sync_identity_variants();
        if !matches!(category, Category::Person | Category::Organization) {
            let dependents: Vec<_> = self
                .active_identities()
                .into_iter()
                .filter(|target| {
                    (self.identity(*target))
                        .is_some_and(|i| i.owner.is_some_and(|o| moved.contains(&o)))
                })
                .collect();
            for dependent in dependents {
                self.set_owner(dependent, None)?;
            }
        }
        Ok(moved)
    }
    /// [`Self::identity_by_key`] for every key at once: one walk of its
    /// identities for many lookups.
    pub(crate) fn identities_by_key(&self) -> HashMap<String, u64> {
        let mut by_key = HashMap::new();
        for id in (self.active_identities().into_iter()).chain(self.identities.ids()) {
            if let Some(identity) = self.identity(id) {
                by_key.entry(identity.key.clone()).or_insert(id);
            }
        }
        by_key
    }
    /// The identity whose key is `key`, preferring one with mentions.
    pub(crate) fn identity_by_key(&self, key: &str) -> Option<u64> {
        let active = self.active_identities();
        active
            .iter()
            .copied()
            .chain(self.identities.ids())
            .find(|id| self.identity(*id).is_some_and(|i| i.key == key))
    }
    /// Whether `alias` stands in the text as a whole word.
    fn in_text(&self, alias: &str) -> bool {
        self.source.match_indices(alias).any(|(start, _)| {
            let token = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
            !self.source[..start].chars().next_back().is_some_and(token)
                && !self.source[start + alias.len()..]
                    .chars()
                    .next()
                    .is_some_and(token)
        })
    }
    /// The alias choosing `category` for `identity` gives (#179). `whole`:
    /// the choice covers all of its mentions and recategorizes it, which keeps
    /// a custom alias; otherwise the chosen mentions split off under a new
    /// alias. `None` when the alias stays as it is.
    pub fn category_choice_alias(
        &self,
        identity: u64,
        category: Category,
        whole: bool,
    ) -> Option<String> {
        let current = self.identity(identity)?;
        if !whole {
            Some(self.next_alias(category))
        } else if current.category == category || current.custom_alias {
            None
        } else {
            Some(self.next_alias(category))
        }
    }
    /// Whether `alias` is taken here: a generated token its text holds, one
    /// a name of its door holds now or held, or one an identity or a
    /// proposal of this review holds now or held before, merged into another
    /// or not (the property test's seed 277).
    fn alias_taken(&self, alias: &str) -> bool {
        self.text_tokens.contains(alias)
            || self.names.names.alias_holder(alias).is_some()
            || (self.identities.ids())
                .filter_map(|id| self.identities.get(id))
                .any(|identity| identity.alias == alias)
            || (self.candidates.variants.iter()).any(|variant| variant.replacement == alias)
    }
    /// Why identity `id` may not take `alias` that its door holds: a name
    /// that is no identity here holds it (#1527 Decision 27). The identity's own
    /// aliases, now or earlier, and a token of its text are no refusal.
    fn alias_refusal(&self, id: u64, alias: &str) -> Option<&'static str> {
        let holder = self.names.names.alias_holder(alias)?;
        let identity = self.identity(id)?;
        if identity.key == holder
            || identity.alias == alias
            || self.earlier_aliases(id).iter().any(|a| a == alias)
            || self.text_tokens.contains(alias)
        {
            return None;
        }
        let here = (self.identities.ids()).any(|other| {
            self.identities.get(other).is_some_and(|i| {
                i.key == holder
                    || i.alias == alias
                    || self.earlier_aliases(other).iter().any(|a| a == alias)
            })
        });
        (!here).then_some("That alias belongs to another identity. Use Assign or Merge instead.")
    }
    /// Identity `id`'s earlier aliases: its name's `earlier` in the door.
    pub fn earlier_aliases(&self, id: u64) -> Vec<String> {
        (self.identity(id))
            .filter(|i| !i.key.is_empty())
            .and_then(|i| self.names.names.name(&i.key))
            .map(|name| name.earlier)
            .unwrap_or_default()
    }
    /// Preview without reserving a token or mutating policy on every render:
    /// the door's next alias, or the first after it nothing here takes.
    pub fn next_alias(&self, category: Category) -> String {
        // Past the last number a generated alias takes, as the numbering
        // did: never one held, so a new name never waits for one.
        let from = (self.names.names.next_alias(category))
            .and_then(|alias| parse_alias(&alias))
            .map_or(MAX_ALIAS_NUMBER + 1, |(_, number)| number);
        (from..)
            .map(|number| format!("{}_{number}", category.token()))
            .find(|alias| !self.alias_taken(alias))
            .expect("a number no alias takes")
    }
    /// A new identity's id and alias from its door, a name holding
    /// `wording` (or, with none, only the alias): the alias is its for good.
    /// One the door refuses (a failed write) has no name: no id, and the
    /// alias a new name would get, so its mentions stay proposals, which
    /// save as no name's and keep their document from leaving.
    pub(super) fn issue(&mut self, category: Category, wording: Option<&str>) -> (String, String) {
        (self.named(category, wording))
            .unwrap_or_else(|_| (String::new(), self.next_alias(category)))
    }
    /// [`Self::issue`], or the door's refusal.
    pub(super) fn named(
        &mut self,
        category: Category,
        wording: Option<&str>,
    ) -> Result<(String, String), NameError> {
        self.named_as(category, wording, None, false)
    }
    /// [`Self::named`] under `custom`, its alias, when there is one;
    /// `given`: the user gives it `wording`, with one mention.
    fn named_as(
        &mut self,
        category: Category,
        wording: Option<&str>,
        custom: Option<&str>,
        given: bool,
    ) -> Result<(String, String), NameError> {
        let door = self.names.names.clone();
        let make = |wording: &str, alias: Option<&str>| match given {
            true => (door.give_name(category, wording, alias)).map(|made| made.name),
            false => (door.new_name(category, &[wording], alias)).map(|made| made[0].name.clone()),
        };
        if let (Some(alias), Some(wording)) = (custom, wording) {
            // A custom alias takes no generated shape (decision 6 of #1955).
            if super::restore::is_generated_alias(alias) {
                return Err(NameError::GeneratedAlias);
            }
            return Ok((make(wording, Some(alias))?, alias.to_string()));
        }
        // A word of the text is no alias its door gives: it skips them,
        // and the alias it gives stays generated (round 3, finding 6).
        self.learn_aliases(self.text_tokens.iter().cloned().collect::<Vec<_>>());
        loop {
            let alias = self.next_alias(category);
            // The door's own next alias is a generated one, not custom.
            let generated = self.names.names.next_alias(category).as_ref() == Some(&alias);
            // Past the last number none is left (round 2, P2-6 of the
            // review on #1654): no custom alias stands in for one.
            if !generated && super::restore::parse_alias(&alias).is_none() {
                return Err(NameError::NoAlias(category));
            }
            let asked = (!generated).then_some(alias.as_str());
            let made = match (wording, &self.names.local) {
                (Some(wording), _) => make(wording, asked),
                (None, Some(local)) => local.claim(category, &alias),
                (None, None) => Err(NameError::NoWording),
            };
            match made {
                // The alias the door gave: another document may have taken
                // the one previewed meanwhile.
                Ok(id) => {
                    let given = self.names.names.name(&id).map(|name| name.alias);
                    return Ok((id, given.unwrap_or(alias)));
                }
                Err(NameError::AliasHeld { .. }) => continue,
                Err(refused) => return Err(refused),
            }
        }
    }
    /// The name its door gives `wording` of `category` (`name_wordings`):
    /// its id, its alias and this review's identity of it, if any. `None`
    /// when two names that show apart hold it (`Several`: a name of its
    /// own, until #1622 leaves it unpicked). The door's refusal comes
    /// back: no name is made here instead (#1645, item 4).
    pub(super) fn name_wording(
        &mut self,
        wording: &str,
        category: Category,
    ) -> Result<Option<(String, String, Option<u64>)>, NameError> {
        // An alias-shaped word of the text is no alias the door gives.
        self.learn_aliases(self.text_tokens.iter().cloned().collect::<Vec<_>>());
        let door = self.names.names.clone();
        let named = door.name_wordings(&[(category, wording)])?;
        let Some(super::names::Named::One(named)) = named.into_iter().next() else {
            return Ok(None);
        };
        let Some(name) = door.name(&named.name).filter(|n| n.category == category) else {
            return Ok(None);
        };
        let here = self.identity_by_key(&named.name);
        Ok(Some((named.name, name.alias, here)))
    }
    /// A new identity whose name holds `wording`, or its door's refusal:
    /// none is made here instead (#1645, item 4).
    pub(super) fn named_identity_for(
        &mut self,
        category: Category,
        wording: &str,
    ) -> Result<u64, NameError> {
        self.revision.advance();
        let (key, alias) = self.named(category, Some(wording))?;
        Ok(self.add_identity(category, Some(wording.into()), key, alias))
    }
    /// The door holds `wording` among the wordings of `id`'s name, put there
    /// `how`, or its refusal comes back; one it does not know is the index's
    /// alone ([`Self::remember_normalized`]). The step is an action's of the
    /// user to record.
    pub(super) fn hold_wording(
        &self,
        id: u64,
        wording: &str,
        how: How<'_>,
    ) -> Result<Option<NameStep>, NameError> {
        let Some(key) = self.key_of(id) else {
            return Ok(None);
        };
        // One forgotten takes no wording (P2-5 of the review on #1654).
        match self.names.names.add_wording(&key, wording, how) {
            Ok((_, step)) => Ok(Some(step).filter(|step| !step.is_empty())),
            Err(NameError::Unknown(_)) => Ok(None),
            Err(refused) => Err(refused),
        }
    }
    /// [`Self::hold_wording`] by an action of the user's: its Undo takes the
    /// wording back.
    pub(super) fn give_wording(
        &mut self,
        id: u64,
        wording: &str,
        how: How<'_>,
    ) -> Result<(), NameError> {
        if let Some(step) = self.hold_wording(id, wording, how)? {
            self.record(step);
        }
        Ok(())
    }
    /// The review as a scan, or Fix the words, starts to change it: what
    /// [`Self::take_back_scan`] puts back.
    pub(super) fn scan_start(&self) -> ScanStart {
        ScanStart {
            next_id: self.next_id,
            variants: self.candidates.variants.clone(),
            policy: self.identities.policy.clone(),
            history: self.identities.history.clone(),
        }
    }
    /// A scan its door refused part-way (P2-3 and round 2's P2-5 of the
    /// review on #1654): its variants, identities and their policy, now
    /// and in history, are as `start` had them, and what it made goes.
    pub(super) fn take_back_scan(&mut self, start: ScanStart) {
        let first = start.next_id;
        let made: HashSet<u64> = (self.variants().iter())
            .map(|v| v.id)
            .filter(|id| *id > first)
            .collect();
        self.candidates.variants = start.variants;
        self.candidates.forget(&made);
        let store = &mut self.identities;
        store.definitions.retain(|id, _| *id <= first);
        store.shown.retain(|id, _| *id <= first);
        store.index.retain(|_, id| *id <= first);
        store.policy = start.policy;
        store.history = start.history;
        self.discovery_version += 1;
        self.sync_identity_variants();
    }
    /// Whether the door forgot the name of identity `id`: its wordings
    /// name nothing here any more, and are asked of the door again.
    pub(super) fn forgotten_here(&self, id: u64) -> bool {
        (self.identity(id).filter(|i| !i.key.is_empty()))
            .and_then(|i| self.names.names.name(&i.key))
            .is_some_and(|name| name.forgotten)
    }
    /// Whether two names of `category` that show apart hold `wording` in
    /// its door (`Several`), read without a write: the index's one hit
    /// does not pick between them (#1650's review, finding 2).
    pub(super) fn several_hold(&self, wording: &str, category: Category) -> bool {
        let held = self.names.names.held(category, wording);
        matches!(held, Some(super::names::Named::Several(_)))
    }
    /// Aliases its door may not know of: never given to a new identity.
    pub(super) fn learn_aliases(&mut self, aliases: impl IntoIterator<Item = String>) {
        if let Some(local) = &self.names.local {
            local.learn(aliases);
        }
    }
    /// `wording`, found here, names identity `id`: the index finds it, and
    /// the door holds it among the name's wordings. One it refuses stays out.
    pub(super) fn remember_normalized(&mut self, wording: &str, category: Category, id: u64) {
        self.identities.index_wording(wording, category, id, false);
        let _ = self.hold_wording(id, wording, How::Found);
    }
    /// Where this review's new identities get their id and alias: its
    /// owner's names (docs/specs/names.md).
    pub fn set_names(&mut self, names: Arc<dyn Names>) {
        self.set_door(super::Door { names, local: None });
    }
    /// Its door is `door` from now on; the index takes each wording the
    /// door holds of its identities, where it has none for it.
    pub(super) fn set_door(&mut self, door: super::Door) {
        self.revision.advance();
        self.names = door;
        // Its names read in it from now on; the index takes their wordings
        // at the next refresh, here only those below.
        self.identities.show(self.names.names.as_ref());
        self.identities.indexed = None;
        *(self.identities.links.lock()).unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        let known: Vec<(u64, String, Category)> = (self.identities.ids())
            .filter_map(|id| (self.identities.get(id)).map(|i| (id, i.key.clone(), i.category)))
            .filter(|(_, key, _)| !key.is_empty())
            .collect();
        for (id, key, category) in known {
            if let Some(name) = self.names.names.name(&key) {
                self.identities.index_name(id, category, &name);
            }
        }
    }
    /// Its door: the names its identities' ids name.
    pub fn names(&self) -> Arc<dyn Names> {
        self.names.names.clone()
    }
    /// The text it last read.
    pub fn source(&self) -> &str {
        &self.source
    }
    /// Whether an identity it defined has a name its door lacks: one
    /// made in a stand-in that its table did not take. A forgotten name
    /// is one the door still has.
    pub fn lacks_a_name(&self) -> bool {
        (self.identities.ids()).any(|id| self.identities.get(id).is_none())
    }
    /// How many editor states it keeps anything for: the current one and
    /// those Undo and Redo can still reach.
    pub fn states_kept(&self) -> usize {
        self.identities
            .history
            .len()
            .max(self.tracking.states_kept())
    }
    /// Undo history starts over at editor state `history`, the current
    /// one: what it kept for every other state goes. The review as it is
    /// now stays.
    pub fn start_history_at(&mut self, history: u64) {
        self.identities.history.retain(|id, _| *id == history);
        self.tracking.start_at(history);
    }
    pub fn new_identity(&mut self, category: Category) -> u64 {
        self.new_identity_with(category, None)
    }
    /// A new identity that mentions of another split off to, its name
    /// holding `wording` in the door; none when the door refuses it
    /// (rollup #1630, finding 7).
    /// With `alias`, the name takes it as its own, or the door's refusal
    /// comes back before a name is made.
    pub fn split_identity(
        &mut self,
        category: Category,
        wording: &str,
        alias: Option<&str>,
    ) -> Result<u64, String> {
        self.revision.advance();
        // A word of the text is no alias a name takes (round 2, finding 1).
        if alias.is_some_and(|alias| self.in_text(alias)) {
            return Err(IN_TEXT.into());
        }
        let refused = |e: NameError| {
            match e {
            NameError::AliasHeld { .. } => {
                "That alias belongs to another identity. Use Assign or Merge instead.".to_string()
            }
            NameError::InvalidAlias => "Use an ASCII alias with letters, digits, underscores or hyphens (up to 128 characters).".to_string(),
            NameError::GeneratedAlias => GENERATED_ALIAS.to_string(),
            e => e.to_string(),
        }
        };
        let (key, alias) =
            (self.named_as(category, Some(wording), alias, true)).map_err(refused)?;
        if let Some(given) = super::saved::number(self.names.names.as_ref(), &key, wording) {
            self.record(NameStep::brought(&given, By::Given));
        }
        let id = self.add_identity(category, Some(wording.into()), key, alias);
        self.show_names();
        Ok(id)
    }
    fn new_identity_with(&mut self, category: Category, wording: Option<&str>) -> u64 {
        self.revision.advance();
        let (key, alias) = self.issue(category, wording);
        self.add_identity(category, wording.map(Into::into), key, alias)
    }
    pub(super) fn add_identity(
        &mut self,
        category: Category,
        wording: Option<String>,
        key: String,
        alias: String,
    ) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        let door = self.names.names.clone();
        let identity = Identity {
            id,
            key,
            alias,
            category,
            owner: None,
            custom_alias: false,
        };
        self.identities.add(identity, door.as_ref());
        if let Some(wording) = wording {
            self.identities.index_wording(&wording, category, id, true);
        }
        id
    }
    /// Link variant `group` to identity `target`, as the user says: each
    /// wording that comes to name `target` so joins its name, and leaves it
    /// with Undo.
    pub fn assign_variant(&mut self, group: u64, target: u64) -> Result<(), String> {
        let before: HashMap<u64, Option<u64>> = (self.variants().iter())
            .map(|v| (v.id, self.own_identity(v.id)))
            .collect();
        self.link_variant(group, target)?;
        let moved: Vec<Arc<str>> = (self.variants().iter())
            .filter(|v| self.own_identity(v.id) == Some(target))
            .filter(|v| before.get(&v.id).copied().flatten() != Some(target))
            .map(|v| v.original.clone())
            .collect();
        for wording in moved {
            (self.give_wording(target, &wording, How::Found)).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    /// [`Self::assign_variant`], no wording joining a name by it.
    pub(crate) fn link_variant(&mut self, group: u64, target: u64) -> Result<(), String> {
        self.revision.advance();
        self.variant(group)
            .ok_or("Variant is no longer available.")?;
        self.identity(target)
            .ok_or("Identity is no longer available.")?;
        self.identities.relink(group, Some(target));
        self.sync_identity_variants();
        Ok(())
    }
    /// Link `from` into `target`, which keeps its alias; `from`'s alias
    /// retires and keeps restoring. All or nothing: an
    /// error leaves the identities as they were.
    pub fn merge_identity(&mut self, from: u64, target: u64) -> Result<(), String> {
        self.merge_identity_as(from, target)
    }
    fn merge_identity_as(&mut self, from: u64, target: u64) -> Result<(), String> {
        // Two categories are never one name (Decision 48 of #1527): the
        // user changes one first (docs/specs/names-actions.md). Refused
        // before anything, the document's revision included.
        let category = |id: u64| self.identity(id).map(|identity| identity.category);
        if let (Some(from), Some(target)) = (category(from), category(target))
            && from != target
        {
            return Err(OTHER_CATEGORY.into());
        }
        self.revision.advance();
        if from == target {
            return Ok(());
        }
        let old = self.identity_snapshot();
        let merged = self.merge_identity_into(from, target);
        if merged.is_err() {
            self.restore_identity_snapshot(old);
        }
        merged
    }
    fn merge_identity_into(&mut self, from: u64, target: u64) -> Result<(), String> {
        let into = self
            .identity(target)
            .ok_or("Identity is no longer available.")?
            .key
            .clone();
        let key = (self.identity(from))
            .ok_or("Identity is no longer available.")?
            .key
            .clone();
        // What it owns moves to a person or organization only: refused
        // before the door is asked.
        let owner = (self.identity(target))
            .is_some_and(|i| matches!(i.category, Category::Person | Category::Organization));
        let owns = (self.identities.ids())
            .any(|id| id != from && self.identity(id).is_some_and(|i| i.owner == Some(from)));
        if owns && !owner {
            return Err("Choose a person or organization as owner.".into());
        }
        // Its door links the names.
        match self.names.names.merge(&key, &into) {
            Ok(step) => self.record(step),
            // Merged elsewhere since, or not written: nothing changes.
            Err(NameError::Merged(_)) => {
                return Err("That name is merged into another already.".into());
            }
            Err(NameError::OtherCategory) => return Err(OTHER_CATEGORY.into()),
            Err(NameError::Unknown(_) | NameError::Forgotten(_)) => {
                return Err("Identity is no longer available.".into());
            }
            // Any other refusal changes nothing (round 3, finding 1).
            Err(NameError::SameGroup) => {
                return Err("These names are one already.".into());
            }
            Err(refused) => return Err(refused.to_string()),
        }
        // Its table alone holds the merge: each mention keeps its own name
        // and shows as the group, so an Unmerge anywhere gives each its own
        // person back (#1980, #1972).
        self.follow_links();
        let owners: Vec<_> = self
            .active_identities()
            .into_iter()
            .filter(|id| self.identity(*id).is_some_and(|i| i.owner == Some(from)))
            .collect();
        for id in owners {
            self.set_owner(id, Some(target))?;
        }
        Ok(())
    }
    pub fn set_owner(&mut self, id: u64, owner: Option<u64>) -> Result<(), String> {
        self.revision.advance();
        let mut identity = self
            .identity(id)
            .ok_or("Identity is no longer available.")?
            .clone();
        if matches!(identity.category, Category::Person | Category::Organization) {
            return Err("Assign ownership to a contact, address or identifier.".into());
        }
        if let Some(owner) = owner
            && !self
                .identity(owner)
                .is_some_and(|i| matches!(i.category, Category::Person | Category::Organization))
        {
            return Err("Choose a person or organization as owner.".into());
        }
        identity.owner = owner;
        Arc::make_mut(&mut self.identities.policy)
            .owners
            .insert(id, owner);
        self.show_names();
        Ok(())
    }
    pub fn suggestions(&self, group: u64) -> Vec<u64> {
        let Some(variant) = self.variant(group) else {
            return Vec::new();
        };
        let current = self.variant_identity(group);
        let mut ids: Vec<_> = self
            .variants()
            .iter()
            .filter(|g| {
                g.id != group
                    && ((g.category == Category::Person
                        && related_name(&g.original, &variant.original))
                        || (g.category == Category::Person
                            && variant.category == Category::Person
                            && crate::propagation::People::form_of(&variant.original, &g.original))
                        || (is_name(g.category)
                            && is_name(variant.category)
                            && contained_name(&g.original, &variant.original)))
            })
            .filter_map(|g| self.variant_identity(g.id))
            .filter(|id| Some(*id) != current)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Detection, Recognizer};

    #[test]
    #[ignore = "20,000 identity policy history storage; excludes editor layout and source matching"]
    fn identity_policy_history_shares_indices_and_prunes_states() {
        let mut review = Review::default();
        let mut source = String::new();
        let mut detections = Vec::new();
        for n in 0..20_000 {
            let start = source.len();
            source.push_str(&format!("Name{n:05}"));
            detections.push(Detection {
                range: start..source.len(),
                category: Category::Person,
                score: 0.9,
                recognizer: Recognizer::Model,
            });
            source.push('\n');
        }
        review.ingest(&source, detections).unwrap();
        assert_eq!(review.identities.definitions.len(), 20_000);
        let policy = review.identity_snapshot();
        for n in 1..=300u64 {
            review
                .identities
                .on_transaction(&mdoc_history::EditorTransaction {
                    revision: n,
                    changes: vec![mdoc_history::HistoryChange {
                        copies: vec![],
                        before: n - 1,
                        after: n,
                        edits: vec![mdoc_history::SourceEdit {
                            range: source.len()..source.len(),
                            new_len: 1,
                        }],
                    }],
                    retained: (n.saturating_sub(255)..=n).collect(),
                });
        }
        assert_eq!(review.identities.history.len(), 256);
        assert!(
            review
                .identities
                .history
                .values()
                .all(|state| Arc::ptr_eq(state, &policy))
        );
        let id = review.variants()[0].identity;
        review.rename_identity(id, "CLIENT_1").unwrap();
        assert!(!Arc::ptr_eq(&policy, &review.identity_snapshot()));
        assert_eq!(review.identities.policy.log.len(), 1);
        assert!(
            review
                .identities
                .definitions
                .values()
                .all(|value| Arc::strong_count(value) == 1)
        );
        assert_eq!(review.source.as_ref(), source);
        eprintln!(
            "IDENTITY_STORAGE identities=20000 retained_states=256 shared_policy_during_typing=true edited_overrides=1 immutable_definitions=20000 (excludes editor snapshots/layout, allocator and matcher costs)"
        );
    }
}
