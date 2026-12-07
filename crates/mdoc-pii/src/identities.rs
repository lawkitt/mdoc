//! Document-local identities. Policy history shares immutable values and follows
//! editor history; typing never clones the mapping index. A saved review
//! (`saved`) keeps the current policy, never its history.
use super::{
    Category, Review, exact_boundary,
    names::{NameError, Names},
    restore::{ExportedIdentity, MAX_ALIAS_NUMBER, parse_alias},
    saved::SavedPolicy,
    valid_replacement,
};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Identity {
    pub id: u64,
    /// The identity's id in its Project or Unfiled mapping: everything that
    /// crosses between this review and the mapping names the identity by
    /// it. Empty only in a review saved before ids, until
    /// [`super::saved::SavedReview::fill_keys`] runs.
    #[serde(default)]
    pub key: String,
    pub alias: String,
    pub category: Category,
    pub owner: Option<u64>,
    pub custom_alias: bool,
}
#[derive(Clone, Default)]
pub struct IdentityPolicy {
    /// The document's own marks on an identity: its owner, and the key a
    /// join gave it ([`Review::rekey`], goes with #1624). Its alias,
    /// category and custom flag are its name's, read from the door.
    owners: HashMap<u64, Option<u64>>,
    keys: HashMap<u64, String>,
    /// An alias, category and custom flag the old mapping sync gave an
    /// identity whose name its door does not hold or would not take: the
    /// door's reading otherwise. Goes with #1624.
    unheld: HashMap<u64, (String, Category, bool)>,
    /// Variant id → identity, overriding the identity the variant was seeded with.
    variants: HashMap<u64, u64>,
    kept: HashMap<u64, bool>,
    /// The merge record: earlier aliases of merged or seeded identities,
    /// beside their names' own `earlier`. Keys of the old mapping no
    /// name of the door holds need it until #1601; goes with #1624.
    retired: HashMap<u64, Vec<String>>,
    /// Variants whose entry in `variants` propagation made, not the user;
    /// it may move them again.
    automatic: HashSet<u64>,
    /// Marked by hand: every mention of a date of birth counts, not only
    /// those after its labels (#466), and of an ordinary word, at a
    /// sentence's start too; undone with the mark.
    every_mention: HashSet<u64>,
    /// The merge record: the keys of identities merged into this one, for
    /// the old mapping sync to fold in. Follows undo, so an undone merge
    /// names none. Goes with #1624, as `retired`.
    absorbed: HashMap<u64, Vec<String>>,
    /// Wordings an identity lost to Not a name whose mark was made again
    /// for someone new: still taken out of that identity on save.
    dropped: Vec<(u64, Arc<str>)>,
    /// The name steps this state has made, oldest first: reaching another
    /// state undoes those it lacks and does again those it adds
    /// (Decision 39).
    log: Vec<u64>,
    /// Each wording's source: the name it took when it joined an identity
    /// or was moved to one, which a step of it is saved under (#1653). A
    /// merge, alias edit, Forget or unmerge leaves it.
    sources: HashMap<Arc<str>, crate::names::NameRef>,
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
    automatic: bool,
}
const IN_TEXT: &str = "That alias is already present in the document. Choose a different alias.";
/// `HashMap` entries sorted by key.
fn sorted_pairs<V: Clone>(map: &HashMap<u64, V>) -> Vec<(u64, V)> {
    let mut pairs: Vec<_> = map.iter().map(|(id, value)| (*id, value.clone())).collect();
    pairs.sort_unstable_by_key(|(id, _)| *id);
    pairs
}
#[derive(Default)]
pub(super) struct IdentityStore {
    definitions: HashMap<u64, Arc<Identity>>,
    /// Each identity as it reads now, where that is not its definition:
    /// its name's alias, category and custom flag, and the policy's marks
    /// ([`Review::show_names`]).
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
    last_step: u64,
    /// Opposites the door refused while the review reached another state
    /// (`Changed` after another document's change): the host's to tell.
    refused: Vec<NameError>,
    /// A saved review's primary wordings, for the door it takes them to.
    pins: HashMap<u64, Arc<str>>,
    /// The door revision whose wordings the index holds.
    indexed: Option<u64>,
}
impl IdentityStore {
    /// Definitions as they read now, the current policy and the wording
    /// index, as a saved review keeps them, sorted so equal stores save
    /// equal values; `door` gives each its primary wording.
    pub(super) fn saved(
        &self,
        door: &dyn Names,
    ) -> (Vec<Identity>, SavedPolicy, Vec<(Category, String, u64)>) {
        let mut definitions: Vec<_> = (self.ids())
            .filter_map(|id| self.get(id).cloned())
            .collect();
        definitions.sort_by_key(|identity| identity.id);
        let sorted = |set: &HashSet<u64>| {
            let mut ids: Vec<_> = set.iter().copied().collect();
            ids.sort_unstable();
            ids
        };
        // A pin breaks ties among wordings: one a saved review gave, or
        // the first of a name's several.
        let several = |identity: &Identity| {
            (!identity.key.is_empty())
                .then(|| door.name(&identity.key))
                .flatten()
                .is_some_and(|name| name.wordings.len() > 1)
        };
        let mut primary: Vec<(u64, String)> = (definitions.iter())
            .filter(|identity| self.pins.contains_key(&identity.id) || several(identity))
            .filter_map(|identity| {
                let wording = self.primary_wording(identity, door)?;
                Some((identity.id, wording.to_string()))
            })
            .collect();
        primary.sort_unstable();
        let policy = &self.policy;
        let policy = SavedPolicy {
            edited: Vec::new(),
            variants: sorted_pairs(&policy.variants),
            kept: sorted_pairs(&policy.kept),
            retired: sorted_pairs(&policy.retired),
            primary,
            automatic: sorted(&policy.automatic),
            every_mention: sorted(&policy.every_mention),
            absorbed: sorted_pairs(&policy.absorbed),
            dropped: (policy.dropped.iter())
                .map(|(id, wording)| (*id, wording.to_string()))
                .collect(),
        };
        let mut normalized: Vec<_> = self
            .index
            .iter()
            .map(|((category, key), id)| (*category, key.clone(), *id))
            .collect();
        normalized.sort_by(|a, b| (a.0 as u8, &a.1, a.2).cmp(&(b.0 as u8, &b.1, b.2)));
        (definitions, policy, normalized)
    }
    /// A store from a saved review, with no policy history: undo starts
    /// afresh. An edit a review saved before #1621 is its definition now.
    pub(super) fn restored(
        definitions: Vec<Identity>,
        policy: SavedPolicy,
        normalized: Vec<(Category, String, u64)>,
    ) -> Self {
        let mut definitions: HashMap<u64, Arc<Identity>> = definitions
            .into_iter()
            .map(|identity| (identity.id, Arc::new(identity)))
            .collect();
        for identity in policy.edited {
            if definitions.contains_key(&identity.id) {
                definitions.insert(identity.id, Arc::new(identity));
            }
        }
        let mut restored = Self {
            definitions,
            policy: Arc::new(IdentityPolicy {
                variants: policy.variants.into_iter().collect(),
                kept: policy.kept.into_iter().collect(),
                retired: policy.retired.into_iter().collect(),
                automatic: policy.automatic.into_iter().collect(),
                every_mention: policy.every_mention.into_iter().collect(),
                absorbed: policy.absorbed.into_iter().collect(),
                dropped: (policy.dropped.into_iter())
                    .map(|(id, wording)| (id, Arc::from(wording)))
                    .collect(),
                ..IdentityPolicy::default()
            }),
            index: normalized
                .into_iter()
                .map(|(category, key, id)| ((category, key), id))
                .collect(),
            pins: (policy.primary.into_iter())
                .map(|(id, wording)| (id, Arc::from(wording)))
                .collect(),
            ..Self::default()
        };
        // A review saved before an identity's own key came off.
        restored.drop_own_keys();
        restored
    }
    /// Identity `identity`'s primary wording: its name's first, else the
    /// one a saved review gave it.
    pub(super) fn primary_wording(
        &self,
        identity: &Identity,
        door: &dyn Names,
    ) -> Option<Arc<str>> {
        (!identity.key.is_empty())
            .then(|| door.name(&identity.key))
            .flatten()
            .and_then(|name| name.wordings.into_iter().next().map(|(_, w)| w))
            .or_else(|| self.pins.get(&identity.id).cloned())
    }
    /// Whether the user linked variant `group` to another identity.
    pub(super) fn reassigned(&self, group: u64) -> bool {
        self.policy.variants.contains_key(&group) && !self.policy.automatic.contains(&group)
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
    /// Whether propagation linked variant `group` in the policy.
    pub(super) fn linked_automatically(&self, group: u64) -> bool {
        self.policy.automatic.contains(&group)
    }
    /// Propagation's link of `group` to `target`, part of the current undo
    /// step; `None` drops it, back to the variant's seed identity.
    pub(super) fn link_automatically(&mut self, group: u64, target: Option<u64>) {
        let policy = Arc::make_mut(&mut self.policy);
        match target {
            Some(target) => {
                policy.variants.insert(group, target);
                policy.automatic.insert(group);
            }
            None => {
                policy.variants.remove(&group);
                policy.automatic.remove(&group);
            }
        }
    }
    pub(super) fn retired_aliases(&self, id: u64) -> &[String] {
        self.policy.retired.get(&id).map_or(&[], Vec::as_slice)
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
    pub(super) fn absorbed(&self, id: u64) -> &[String] {
        self.policy.absorbed.get(&id).map_or(&[], Vec::as_slice)
    }
    /// Note `keys` as merged into identity `id`, as part of the current
    /// undo step. Never its own key: an identity absorbing itself would
    /// count as merged into itself (property test seed 4164).
    pub(super) fn absorb(&mut self, id: u64, keys: impl IntoIterator<Item = String>) {
        let own = self.get(id).map(|i| i.key.clone());
        let absorbed = Arc::make_mut(&mut self.policy)
            .absorbed
            .entry(id)
            .or_default();
        for key in keys {
            if Some(&key) != own.as_ref() && !absorbed.contains(&key) {
                absorbed.push(key);
            }
        }
    }
    /// Take each identity's own key off what it absorbed: a rekey back to
    /// a key it had, a review saved so, or a mapping that folded an id into
    /// itself. As part of the current undo step.
    pub(super) fn drop_own_keys(&mut self) {
        let own: Vec<(u64, String)> = (self.policy.absorbed.iter())
            .filter_map(|(id, absorbed)| {
                let key = &self.get(*id)?.key;
                absorbed.contains(key).then(|| (*id, key.clone()))
            })
            .collect();
        if own.is_empty() {
            return;
        }
        let policy = Arc::make_mut(&mut self.policy);
        for (id, key) in own {
            if let Some(absorbed) = policy.absorbed.get_mut(&id) {
                absorbed.retain(|k| *k != key);
            }
        }
    }
    pub(super) fn seed_restoration(
        &mut self,
        id: u64,
        aliases: &[String],
        absorbed: &[String],
        primary: Option<&Arc<str>>,
    ) {
        let policy = Arc::make_mut(&mut self.policy);
        if !aliases.is_empty() {
            policy.retired.insert(id, aliases.to_vec());
        }
        if !absorbed.is_empty() {
            policy.absorbed.insert(id, absorbed.to_vec());
        }
        if let Some(primary) = primary {
            self.pins.insert(id, primary.clone());
        }
        self.drop_own_keys();
    }
    pub(crate) fn normalized_identity(&self, value: &str, category: Category) -> Option<u64> {
        self.index
            .get(&(category, normalization_key(value, category)))
            .copied()
            .filter(|id| self.get(*id).is_some_and(|i| i.category == category))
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
    pub(crate) fn add(&mut self, identity: Identity) {
        self.shown.remove(&identity.id);
        self.definitions.insert(identity.id, Arc::new(identity));
    }
    pub(crate) fn ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.definitions.keys().copied()
    }
    pub(crate) fn aliases(&self) -> impl Iterator<Item = &str> {
        self.ids()
            .filter_map(|id| self.get(id))
            .map(|i| i.alias.as_str())
    }
    fn get(&self, id: u64) -> Option<&Identity> {
        // Removing a definition is irreversible, including for old snapshots.
        let defined = self.definitions.get(&id)?;
        Some(self.shown.get(&id).unwrap_or(defined))
    }
    /// Each identity as it reads now: its definition, the policy's marks,
    /// then its name in `door`, else what the old mapping sync gave it.
    fn show(&mut self, door: &dyn Names) {
        let policy = &self.policy;
        self.shown = (self.definitions.iter())
            .filter_map(|(id, defined)| {
                let mut identity = defined.as_ref().clone();
                if let Some(key) = policy.keys.get(id) {
                    identity.key.clone_from(key);
                }
                if let Some(owner) = policy.owners.get(id) {
                    identity.owner = *owner;
                }
                if let Some((alias, category, custom)) = policy.unheld.get(id) {
                    identity.alias.clone_from(alias);
                    identity.category = *category;
                    identity.custom_alias = *custom;
                } else if let Some(name) = (!identity.key.is_empty())
                    .then(|| door.name(&identity.key))
                    .flatten()
                {
                    identity.alias = name.alias;
                    identity.category = name.category;
                    identity.custom_alias = name.custom;
                }
                (identity != **defined).then(|| (*id, Arc::new(identity)))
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
    /// Forget the Project's identity `key` here: each identity with that
    /// key now or at any point of undo history.
    pub fn forget_project_identity(&mut self, key: &str) {
        // Its door keeps its id and aliases and no wording of it.
        let _ = self.names.names.forget(key);
        let store = &self.identities;
        // The key an identity shows in a state: its edit there, else as
        // created. One rekeyed in every state (a move's new id, #1569) no
        // longer answers to the key it was created with.
        let keyed = |policy: &IdentitySnapshot, id: &u64| {
            (policy.keys.get(id))
                .or_else(|| store.definitions.get(id).map(|i| &i.key))
                .is_some_and(|own| own == key)
        };
        let ids: Vec<u64> = store
            .ids()
            .filter(|id| {
                keyed(&store.policy, id) || (store.history.values()).any(|policy| keyed(policy, id))
            })
            .collect();
        for id in ids {
            self.forget_identity(id);
        }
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
        for identity in self.identities.definitions.values_mut() {
            if identity.owner == Some(id) {
                Arc::make_mut(identity).owner = None;
            }
        }
        self.identities.index.retain(|_, owner| *owner != id);
        let scrub = |policy: &mut IdentitySnapshot| {
            let policy = Arc::make_mut(policy);
            policy.owners.remove(&id);
            policy.keys.remove(&id);
            policy.unheld.remove(&id);
            policy.retired.remove(&id);
            policy.absorbed.remove(&id);
            policy.dropped.retain(|(owner, _)| *owner != id);
            policy
                .variants
                .retain(|group, owner| !groups.contains(group) && *owner != id);
            policy.kept.retain(|group, _| !groups.contains(group));
            policy.automatic.retain(|group| !groups.contains(group));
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
        self.show_names();
        self.discovery_version += 1;
        let source = self.source.clone();
        self.refresh(&source);
    }
    pub fn identity(&self, id: u64) -> Option<&Identity> {
        self.identities.get(id)
    }
    pub fn variant_identity(&self, group: u64) -> Option<u64> {
        self.variant_lineage(group)
            .find_map(|g| self.identities.policy.variants.get(&g.id).copied())
            .or_else(|| self.variant(group).map(|g| g.identity))
            .filter(|id| self.identities.get(*id).is_some())
    }
    fn variant_lineage(&self, group: u64) -> impl Iterator<Item = &super::Variant> {
        std::iter::successors(self.variant(group), |g| {
            g.source_variant.and_then(|id| self.variant(id))
        })
    }
    pub fn occurrence_identity(&self, group: u64, range: &Range<usize>) -> Option<u64> {
        self.tracking
            .assignment(range)
            .map(|a| a.identity)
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
    }
    /// Name steps an Undo or Redo could not take back or do again, since
    /// the last call: the door's table changed under them.
    pub fn take_name_refusals(&mut self) -> Vec<NameError> {
        self.identities.take_refused()
    }
    /// Note `step`, which the door just made, in the current state's log.
    fn record(&mut self, step: super::names::NameStep) {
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
            for (_, wording) in door.name(&key).map(|n| n.wordings).unwrap_or_default() {
                self.identities.index_wording(&wording, category, id, true);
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
    /// The variants whose wordings this review knows: pending, replaced and
    /// kept ones, not those of a mark taken back.
    pub fn known_variants(&self) -> impl Iterator<Item = &super::Variant> {
        self.variants()
            .iter()
            .filter(|variant| !self.cancelled_mark(variant.id))
    }
    /// The wordings of [`Self::cancelled_mark`]s: what a save of an Unfiled
    /// document notes in its mapping as left off, under whatever alias an
    /// earlier save gave them.
    pub fn cancelled_wordings(&self) -> Vec<String> {
        self.variants()
            .iter()
            .filter(|variant| self.cancelled_mark(variant.id))
            .map(|variant| variant.original.to_string())
            .collect()
    }
    /// [`Self::cancelled_wordings`] as (identity key, wording) pairs: the
    /// identity each mark was taken back from, by its id.
    pub fn cancelled_pairs(&self) -> Vec<(String, String)> {
        (self.variants().iter())
            .filter(|variant| self.cancelled_mark(variant.id))
            .filter_map(|variant| {
                let identity = self.identity(self.variant_identity(variant.id)?)?;
                (!identity.key.is_empty())
                    .then(|| (identity.key.clone(), variant.original.to_string()))
            })
            .collect()
    }
    /// Whether this review knows `name` neither by its id in use nor by its
    /// wordings: a Project's name to seed. An identity left by a mark taken
    /// back may hold the id, and counts for nothing.
    pub fn lacks(&self, name: &super::restore::ExportedIdentity) -> bool {
        if self.identity_by_key(&name.id).is_none() {
            return true;
        }
        let named = |id: Option<u64>| {
            id.and_then(|id| self.identity(id))
                .is_some_and(|identity| identity.key == name.id)
        };
        let in_use = self
            .known_variants()
            .any(|variant| named(self.variant_identity(variant.id)))
            || self.applied().iter().any(|a| named(Some(a.step.identity)));
        !in_use
            && name
                .originals
                .iter()
                .any(|original| !self.known_variants().any(|v| v.original == *original))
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
        // Its base as the undone steps leave it, not as edited since.
        let same = base
            .and_then(|id| self.identities.definitions.get(&id))
            .is_some_and(|i| i.category == category);
        let same = same && link.is_none();
        let cancelled = self.cancelled_mark(group);
        let target = match (same, &original) {
            (true, _) | (_, None) => base,
            (false, Some(original)) => {
                // A wording the index lacks is asked of the door, as a
                // scan asks it (#1650's review, missed requirement 1).
                let known = (link.or(self.identities.normalized_identity(original, category)))
                    .filter(|id| !self.forgotten_here(*id));
                // Its refusal comes back before anything is set aside
                // (#1645, item 4).
                let id = match known {
                    Some(id) => {
                        self.hold_wording(id, original)?;
                        id
                    }
                    None => match self.name_wording(original, category)? {
                        Some((key, alias, here)) => here.unwrap_or_else(|| {
                            self.add_identity(category, Some(original.to_string()), key, alias)
                        }),
                        None => self.named_identity_for(category, original)?,
                    },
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
            automatic: policy.automatic.remove(&group),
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
        if aside.automatic {
            policy.automatic.insert(group);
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
    pub fn rename_identity(&mut self, id: u64, alias: &str) -> Result<(), String> {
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
        let merged_away = |other: u64| {
            (self.identity(other)).is_some_and(|o| {
                (self.identities.ids()).any(|holder| {
                    holder != other
                        && holder != id
                        && self.identities.absorbed(holder).contains(&o.key)
                })
            })
        };
        let held = (self.identities.ids()).any(|other| {
            other != id
                && self.identity(other).is_some_and(|i| i.alias == alias)
                && merged_away(other)
        }) || (self.identities.policy.retired.iter())
            .any(|(holder, retired)| *holder != id && retired.iter().any(|a| a == alias));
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
        self.name_action(
            id,
            |door, key| door.rename(key, alias),
            |unheld| {
                unheld.0 = alias.to_string();
                unheld.2 = true;
            },
        )?;
        self.sync_identity_variants();
        Ok(())
    }
    /// `act` on the name of identity `id` in its door, its step in the log.
    /// A door that does not hold the name (the old mapping sync's, until
    /// #1624) takes it first when it is this review's own table, else the
    /// identity keeps `edit` here. Other refusals come back as messages.
    fn name_action(
        &mut self,
        id: u64,
        act: impl Fn(&dyn Names, &str) -> Result<super::names::NameStep, NameError>,
        edit: impl FnOnce(&mut (String, Category, bool)),
    ) -> Result<Option<super::names::NameStep>, String> {
        let identity = self
            .identity(id)
            .ok_or("Identity is no longer available.")?
            .clone();
        let door = self.names.names.clone();
        let mut done = act(door.as_ref(), &identity.key);
        if let (Err(NameError::Unknown(_)), Some(local)) = (&done, &self.names.local)
            && !identity.key.is_empty()
        {
            let mut name = held(
                &identity.key,
                &identity.alias,
                identity.category,
                identity.custom_alias,
                Vec::new(),
            );
            name.previous = self.identities.retired_aliases(id).to_vec();
            local.adopt(&[name]);
            Arc::make_mut(&mut self.identities.policy)
                .unheld
                .remove(&id);
            done = act(door.as_ref(), &identity.key);
        }
        match done {
            Ok(step) => {
                let keyed: Vec<u64> = (self.identities.ids())
                    .filter(|other| self.identities.get(*other).is_some_and(|i| i.key == identity.key))
                    .collect();
                let policy = Arc::make_mut(&mut self.identities.policy);
                for other in keyed {
                    policy.unheld.remove(&other);
                }
                self.record(step.clone());
                Ok(Some(step))
            }
            Err(NameError::AliasHeld { .. }) => {
                Err("That alias belongs to another identity. Use Assign or Merge instead.".into())
            }
            Err(NameError::InvalidAlias) => Err("Use an ASCII alias with letters, digits, underscores or hyphens (up to 128 characters).".into()),
            Err(NameError::NoAlias(category)) => {
                Err(format!("No {} alias is left.", category.token()))
            }
            Err(NameError::OtherCategory) => {
                Err("Give both the same category first, then merge them.".into())
            }
            // A failed write or a gone owner changes nothing here either.
            Err(refused @ (NameError::Store(_) | NameError::Gone | NameError::Changed)) => {
                Err(refused.to_string())
            }
            Err(_) => {
                let mut unheld = (identity.alias.clone(), identity.category, identity.custom_alias);
                edit(&mut unheld);
                Arc::make_mut(&mut self.identities.policy)
                    .unheld
                    .insert(id, unheld);
                Ok(None)
            }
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
        let alias = match identity.custom_alias {
            true => identity.alias.clone(),
            false => self.next_alias(category),
        };
        // An alias-shaped word of the text is no alias the door gives.
        self.learn_aliases(self.text_tokens.iter().cloned().collect::<Vec<_>>());
        let step = self.name_action(
            id,
            |door, key| door.set_category(key, category),
            |unheld| {
                unheld.0 = alias;
                unheld.1 = category;
            },
        )?;
        // The identities whose names changed category lose their owner.
        let changed: Vec<String> = match step.map(|step| step.kind) {
            Some(super::names::NameStepKind::Category { from, .. }) => {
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
    /// The identity whose key is `key`, preferring one with mentions.
    pub fn identity_by_key(&self, key: &str) -> Option<u64> {
        let active = self.active_identities();
        active
            .iter()
            .copied()
            .chain(self.identities.ids())
            .find(|id| self.identity(*id).is_some_and(|i| i.key == key))
    }
    /// Give identity `id` the key `key`, as part of the current undo step:
    /// a join found it to be the mapping's identity of that key. Its old key
    /// is noted as absorbed, so replies bound to it follow.
    /// Goes with #1624.
    pub fn rekey(&mut self, id: u64, key: &str) -> Result<(), String> {
        self.revision.advance();
        let identity = self
            .identity(id)
            .ok_or("Identity is no longer available.")?
            .clone();
        if identity.key == key {
            return Ok(());
        }
        let old = identity.key;
        Arc::make_mut(&mut self.identities.policy)
            .keys
            .insert(id, key.to_string());
        self.show_names();
        if !old.is_empty() {
            self.identities.absorb(id, [old]);
        }
        // Given back a key it had: it absorbs it no more.
        self.identities.drop_own_keys();
        Ok(())
    }
    /// Take `aliases` off every identity's earlier aliases: a Project's
    /// reserved ones, which a forgotten name keeps, restore no one here. A
    /// merge may have brought one in from an identity this review still
    /// had; kept, every join would number its holder again (#1533).
    pub fn drop_retired_aliases(&mut self, aliases: &[String]) {
        let held = (self.identities.policy.retired.values())
            .any(|retired| retired.iter().any(|alias| aliases.contains(alias)));
        if !held {
            return;
        }
        self.revision.advance();
        let policy = Arc::make_mut(&mut self.identities.policy);
        for retired in policy.retired.values_mut() {
            retired.retain(|alias| !aliases.contains(alias));
        }
    }
    /// Take each earlier alias off its identity here where `held` (alias,
    /// and the ids of the one identity that holds it) gives it to ids none
    /// of which is that identity's or one merged into it: a mapping it
    /// joins names another by it (property test seed 692). Kept, one alias
    /// would name two ids.
    pub fn drop_retired_aliases_held(&mut self, held: &[(String, Vec<String>)]) {
        let gone: Vec<(u64, String)> = (self.identities.policy.retired.iter())
            .flat_map(|(id, retired)| retired.iter().map(move |alias| (*id, alias)))
            .filter(|(id, alias)| {
                let own = |key: &String| {
                    self.identity(*id).is_some_and(|i| i.key == *key)
                        || self.identities.absorbed(*id).contains(key)
                };
                (held.iter()).any(|(a, keys)| a == *alias && !keys.iter().any(own))
            })
            .map(|(id, alias)| (id, alias.clone()))
            .collect();
        if gone.is_empty() {
            return;
        }
        self.revision.advance();
        let policy = Arc::make_mut(&mut self.identities.policy);
        for (id, alias) in gone {
            if let Some(retired) = policy.retired.get_mut(&id) {
                retired.retain(|a| *a != alias);
            }
        }
    }
    /// Give each identity here that no mention uses (a cancelled mark, a
    /// name merged away) and whose alias `held` gives another id a fresh
    /// alias, none of `taken`: marked again, or brought back by an Undo, it
    /// would stand beside that alias's holder (property test seed 819).
    pub fn renumber_idle_held(&mut self, held: &[(String, Vec<String>)], taken: &[String]) {
        let active = self.active_identities();
        let idle: Vec<u64> = (self.identities.ids())
            .filter(|id| !active.contains(id))
            .filter(|id| {
                self.identity(*id).is_some_and(|identity| {
                    (held.iter()).any(|(alias, keys)| {
                        *alias == identity.alias && !keys.contains(&identity.key)
                    })
                })
            })
            .collect();
        if idle.is_empty() {
            return;
        }
        self.revision.advance();
        self.learn_aliases(
            taken
                .iter()
                .chain(held.iter().map(|(alias, _)| alias))
                .cloned(),
        );
        for id in idle {
            // One its door refuses keeps its alias; the join follows.
            let _ = self.renumber(id);
        }
        self.sync_identity_variants();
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
    /// A fresh generated alias for identity `id`, through its door: the
    /// next is tried while the door holds each, any other refusal comes
    /// back (#1632's review, round 2, finding 6).
    fn renumber(&mut self, id: u64) -> Result<(), String> {
        let Some(identity) = self.identity(id).cloned() else {
            return Ok(());
        };
        let mut tried = None;
        loop {
            let alias = self.next_alias(identity.category);
            if tried.as_ref() == Some(&alias) {
                let token = identity.category.token();
                return Err(format!("No {token} alias could be given."));
            }
            tried = Some(alias.clone());
            let renamed = self.name_action(
                id,
                |door, key| door.rename(key, &alias),
                |unheld| {
                    unheld.0 = alias.clone();
                    unheld.2 = false;
                },
            );
            match renamed {
                // Held since: the next one. Any other refusal comes back.
                Err(e) if self.names.names.alias_holder(&alias).is_none() => return Err(e),
                Err(_) => self.learn_aliases([alias]),
                Ok(None) => {
                    self.learn_aliases([alias]);
                    return Ok(());
                }
                // Custom, as the door reads a rename to a new alias.
                Ok(Some(_)) => return Ok(()),
            }
        }
    }
    /// The merges made here this session that stand: each identity merged
    /// away, as it stood before, and the key of the identity it is in now.
    /// The mapping links the one into the other (#1527 Decision 15).
    pub fn merge_ops(&self) -> Vec<(super::restore::ExportedIdentity, String)> {
        let merged = |key: &String| {
            (self.identities.ids()).any(|id| self.identities.absorbed(id).contains(key))
        };
        // Each direct edge, as made: one merged into another that was then
        // merged on goes into that one, not the end of the chain, so the
        // mapping links both (round 3, finding 2).
        let carrier = |key: &String| {
            (self.merged_away.iter())
                .find(|(other, own)| *other != key && own.absorbed.contains(key) && merged(other))
                .map(|(other, _)| other.clone())
        };
        let mut ops: Vec<_> = (self.merged_away.iter())
            .filter(|(key, _)| merged(key))
            .filter_map(|(key, own)| {
                let into = match carrier(key) {
                    Some(other) => other,
                    None => {
                        let into = (self.identities.ids())
                            .find(|id| self.identities.absorbed(*id).contains(key))?;
                        self.identity(into)?.key.clone()
                    }
                };
                // Its own record only: what a name merged into it before
                // brought is that one's, sent as its own edge.
                let mut own = own.clone();
                for (other, theirs) in &self.merged_away {
                    if other == key || !own.absorbed.contains(other) || !merged(other) {
                        continue;
                    }
                    own.originals.retain(|o| !theirs.originals.contains(o));
                    own.previous
                        .retain(|a| *a != theirs.alias && !theirs.previous.contains(a));
                    own.absorbed
                        .retain(|id| id != other && !theirs.absorbed.contains(id));
                }
                Some((own, into))
            })
            .collect();
        ops.sort_by(|a, b| a.0.id.cmp(&b.0.id));
        ops
    }
    /// Keys of identities merged away here this session that stand alone
    /// again: an Undo took the merge back before the mapping had it, or in
    /// an Unfiled document, whose own mapping no other document writes. A
    /// Project keeps a merge it has (#1527 Decision 19).
    pub fn split_keys(&self) -> Vec<String> {
        let active = self.active_identities();
        let mut keys: Vec<String> = (self.merged_away.keys())
            .filter(|key| {
                let alone = active
                    .iter()
                    .any(|id| self.identity(*id).is_some_and(|i| i.key == **key));
                let absorbed =
                    (self.identities.ids()).any(|id| self.identities.absorbed(id).contains(key));
                alone && !absorbed
            })
            .cloned()
            .collect();
        keys.sort();
        keys
    }
    /// [`Self::merge_ops`] the Project does not have from this review yet:
    /// a mapping other documents write takes a merge once (#1527 Decision
    /// 15). [`Self::mark_merges_sent`] once it has them.
    pub fn unsent_merge_ops(&self) -> Vec<(super::restore::ExportedIdentity, String)> {
        let mut ops = self.merge_ops();
        ops.retain(|(own, _)| !self.merges_sent.contains(&own.id));
        ops
    }
    /// The Project took `merges` (as [`Self::unsent_merge_ops`] gave them):
    /// none is sent again.
    pub fn mark_merges_sent(&mut self, merges: &[(super::restore::ExportedIdentity, String)]) {
        for (own, _) in merges {
            self.merges_sent.insert(own.id.clone());
        }
    }
    /// The keys identity `id` took in by a merge.
    pub fn absorbed_keys(&self, id: u64) -> &[String] {
        self.identities.absorbed(id)
    }
    /// Move the identity of key `key`, merged here into one other than
    /// `target`, out of that one and into `target`, as the mapping holds it:
    /// what the Project holds wins over a merge this review made that the
    /// Project never took (review of the last step of #1542, findings 1 and
    /// 3). Followed, not this review's to send. Returns the identity moved
    /// and the one it left, for [`Self::moved_occurrences`]; `None` when no
    /// other identity here took `key` in.
    pub fn move_merged(&mut self, key: &str, target: u64) -> Option<(u64, u64)> {
        self.take_merged_out(key, Some(target))
    }
    /// Take the identity of key `key` out of the group it was merged into
    /// here, to stand on its own: the place a document joins holds the two
    /// apart, and what it holds wins (property test seed 672). Returns it
    /// and the identity it left, for [`Self::moved_occurrences`]; `None`
    /// when nothing here took `key` in.
    pub fn split_merged(&mut self, key: &str) -> Option<(u64, u64)> {
        self.take_merged_out(key, None)
    }
    /// [`Self::split_merged`] for a group this review took in whole, with
    /// no record of `key` (seeded from a mapping after the merge): the
    /// wordings of `own`, that name's record there, are its own again,
    /// under its id and alias. `None` when the group holds none of them.
    pub fn split_wordings(&mut self, own: &super::restore::ExportedIdentity) -> Option<(u64, u64)> {
        let key = own.id.as_str();
        let known =
            (self.identities.ids()).any(|id| self.identity(id).is_some_and(|i| i.key == key));
        if !known {
            // The group showing its wordings: of two that took `key` in (a
            // group merged into another keeps its list), the outer one.
            let shown = |held: u64| -> Vec<u64> {
                (self.variants().iter())
                    .filter(|v| {
                        self.variant_identity(v.id) == Some(held)
                            && own.originals.contains(&v.original)
                    })
                    .map(|v| v.id)
                    .collect()
            };
            let (_, groups) = (self.identities.ids())
                .filter(|id| self.identities.absorbed(*id).iter().any(|k| k == key))
                .map(|held| (held, shown(held)))
                .find(|(_, groups)| !groups.is_empty())?;
            self.revision.advance();
            self.next_id += 1;
            let id = self.next_id;
            self.identities.add(Identity {
                id,
                key: key.to_string(),
                alias: own.alias.clone(),
                category: own.category,
                owner: None,
                custom_alias: own.custom,
            });
            let policy = Arc::make_mut(&mut self.identities.policy);
            for group in &groups {
                policy.variants.remove(group);
                policy.automatic.remove(group);
            }
            for group in &groups {
                if let Some(variant) = self.candidates.variant_mut(*group) {
                    variant.identity = id;
                }
            }
        }
        self.split_merged(key)
    }
    fn take_merged_out(&mut self, key: &str, target: Option<u64>) -> Option<(u64, u64)> {
        let absorbs = |id: u64, key: &str| self.identities.absorbed(id).iter().any(|k| k == key);
        // The group it is in here: the identity that took it in and that
        // no other took in since.
        let held = (self.identities.ids()).find(|id| {
            Some(*id) != target
                && absorbs(*id, key)
                && (self.identity(*id)).is_some_and(|held| {
                    !(self.identities.ids()).any(|other| other != *id && absorbs(other, &held.key))
                })
        })?;
        // Its record: of two holding `key` (one left with no mention by an
        // earlier join), the one whose wordings the group shows, so they
        // leave with it (property test seed 672).
        let records: Vec<u64> = (self.identities.ids())
            .filter(|id| *id != held && self.identity(*id).is_some_and(|i| i.key == key))
            .collect();
        let from = (records.iter().copied())
            .find(|id| {
                (self.variants().iter())
                    .any(|v| v.identity == *id && self.variant_identity(v.id) == Some(held))
            })
            .or_else(|| records.iter().copied().min())?;
        let old = self.identity_snapshot();
        self.revision.advance();
        let alias = self.identity(from)?.alias.clone();
        let keys: Vec<String> = std::iter::once(key.to_string())
            .chain(self.identities.absorbed(from).iter().cloned())
            .collect();
        let groups: Vec<u64> = (self.variants().iter())
            .filter(|v| v.identity == from && self.variant_identity(v.id) == Some(held))
            .map(|v| v.id)
            .collect();
        let policy = Arc::make_mut(&mut self.identities.policy);
        for group in &groups {
            policy.variants.remove(group);
            policy.automatic.remove(group);
        }
        if let Some(absorbed) = policy.absorbed.get_mut(&held) {
            absorbed.retain(|k| !keys.contains(k));
        }
        if let Some(retired) = policy.retired.get_mut(&held) {
            retired.retain(|a| *a != alias);
        }
        self.sync_identity_variants();
        if let Some(target) = target
            && self.follow_merge(from, target).is_err()
        {
            self.restore_identity_snapshot(old);
            return None;
        }
        Some((from, held))
    }
    /// After [`Self::move_merged`] of each (from, left) in `moved`: plans
    /// that give `from`'s own wordings, applied under `left`, the identity
    /// and alias of the group it is in now.
    pub fn moved_occurrences(&self, moved: &[(u64, u64)]) -> Vec<super::tracking::ReplacementPlan> {
        (self.tracking.applied.iter())
            .filter_map(|applied| {
                let group = (self.variants().iter()).find(|v| {
                    v.original.as_ref() == applied.step.original()
                        && (moved.iter()).any(|(from, left)| {
                            v.identity == *from && applied.step.identity == *left
                        })
                })?;
                let target = self.variant_identity(group.id)?;
                let identity = self.identity(target)?;
                Some(super::tracking::ReplacementPlan {
                    range: applied.range.clone(),
                    before: applied.step.after.clone(),
                    after: identity.alias.as_str().into(),
                    category: identity.category,
                    identity: target,
                })
            })
            .collect()
    }
    /// The identity currently called `alias`, preferring one with mentions.
    pub fn identity_by_alias(&self, alias: &str) -> Option<u64> {
        let active = self.active_identities();
        active
            .iter()
            .copied()
            .chain(self.identities.ids())
            .find(|id| self.identity(*id).is_some_and(|i| i.alias == alias))
    }
    /// Give several identities new aliases (and categories) at once, as a
    /// Project does when a document joins it. The result must leave active aliases
    /// unique; nothing changes otherwise.
    pub fn reassign_aliases(
        &mut self,
        changes: &[(u64, String, Category, bool)],
    ) -> Result<(), String> {
        self.revision.advance();
        self.show_names();
        let mut aliases: HashMap<u64, String> = self
            .active_identities()
            .into_iter()
            .filter_map(|id| Some((id, self.identity(id)?.alias.clone())))
            .collect();
        for (id, alias, _, _) in changes {
            if !valid_replacement(alias) || self.identity(*id).is_none() {
                return Err("Identity or alias is no longer valid.".into());
            }
            aliases.insert(*id, alias.clone());
        }
        let mut seen = HashSet::new();
        if aliases.values().any(|a| !seen.insert(a)) {
            return Err("Two identities would share an alias.".into());
        }
        // An idle identity that holds one of these aliases takes a fresh one
        // first, so its door gives the alias over.
        let moved: HashSet<_> = changes.iter().map(|c| c.0).collect();
        let claimed: HashSet<_> = changes.iter().map(|c| c.1.clone()).collect();
        let idle: Vec<_> = self
            .identities
            .ids()
            .filter(|id| !moved.contains(id))
            .filter(|id| {
                self.identity(*id)
                    .is_some_and(|i| claimed.contains(&i.alias))
            })
            .collect();
        for id in idle {
            self.renumber(id)?;
        }
        // Each through its door; one the door will not take keeps the
        // mapping's here (goes with #1624).
        let mut demoted = HashSet::new();
        for (id, alias, category, custom) in changes {
            let identity = self.identity(*id).unwrap().clone();
            if identity.category != *category {
                demoted.insert(*id);
                let _ =
                    self.name_action(*id, |door, key| door.set_category(key, *category), |_| {});
            }
            let named = self.name_action(*id, |door, key| door.rename(key, alias), |_| {});
            // What its door holds now decides (round 3, finding 4).
            self.show_names();
            let now = self.identity(*id).unwrap();
            if named.is_err()
                || now.alias != *alias
                || now.category != *category
                || now.custom_alias != *custom
            {
                Arc::make_mut(&mut self.identities.policy)
                    .unheld
                    .insert(*id, (alias.clone(), *category, *custom));
                self.learn_aliases([alias.clone()]);
            }
        }
        self.show_names();
        // A recategorized identity loses its owner; contacts owned by one
        // no longer a person or organization lose theirs, as in
        // `recategorize_identity`.
        let changed = demoted;
        let demoted: HashSet<u64> = (changes.iter())
            .filter(|(id, _, c, _)| {
                changed.contains(id) && !matches!(c, Category::Person | Category::Organization)
            })
            .map(|c| c.0)
            .collect();
        let dependents: Vec<_> = self
            .identities
            .ids()
            .filter(|id| {
                changed.contains(id)
                    || self
                        .identity(*id)
                        .and_then(|i| i.owner)
                        .is_some_and(|owner| demoted.contains(&owner))
            })
            .collect();
        for id in dependents {
            Arc::make_mut(&mut self.identities.policy)
                .owners
                .insert(id, None);
        }
        self.sync_identity_variants();
        Ok(())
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
            || (self.identities.policy.retired.values())
                .any(|retired| retired.iter().any(|a| a == alias))
            || (self.candidates.variants.iter()).any(|variant| variant.replacement == alias)
    }
    /// Why identity `id` may not take `alias` that its door holds: the
    /// Project retired it ([`Self::reserve_aliases`]), or a name that is no
    /// identity here holds it (#1527 Decision 27). The identity's own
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
        if (self.names.local.as_ref()).is_some_and(|local| local.retired(alias)) {
            return Some("That alias was retired by the Project. Choose another alias.");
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
    /// Identity `id`'s earlier aliases: its name's `earlier` in the door,
    /// then the merge record's (goes with #1624), but for one retired.
    pub fn earlier_aliases(&self, id: u64) -> Vec<String> {
        let mut aliases: Vec<String> = (self.identity(id))
            .filter(|i| !i.key.is_empty())
            .and_then(|i| self.names.names.name(&i.key))
            .map(|name| name.earlier)
            .unwrap_or_default();
        for alias in self.identities.retired_aliases(id) {
            if !aliases.contains(alias) {
                aliases.push(alias.clone());
            }
        }
        // One its Project retired restores no one here (#1533), as
        // [`Self::drop_retired_aliases`] keeps the record.
        if let Some(local) = &self.names.local {
            aliases.retain(|alias| !local.retired(alias));
        }
        aliases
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
    pub(super) fn issue(&mut self, category: Category, wording: Option<&str>) -> (String, String) {
        // Refused for another reason (a failed write): the alias is held
        // here only, for the Vault's own moves until #1595 c.
        (self.named(category, wording))
            .unwrap_or_else(|_| (super::new_key(), self.next_alias(category)))
    }
    /// [`Self::issue`], or the door's refusal.
    pub(super) fn named(
        &mut self,
        category: Category,
        wording: Option<&str>,
    ) -> Result<(String, String), NameError> {
        self.named_as(category, wording, None)
    }
    /// [`Self::named`] under `custom`, its alias, when given.
    fn named_as(
        &mut self,
        category: Category,
        wording: Option<&str>,
        custom: Option<&str>,
    ) -> Result<(String, String), NameError> {
        if let (Some(alias), Some(wording)) = (custom, wording) {
            let made = self
                .names
                .names
                .new_name(category, &[wording], Some(alias))?;
            return Ok((made[0].name.clone(), alias.to_string()));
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
                (Some(wording), _) => (self.names.names)
                    .new_name(category, &[wording], asked)
                    .map(|made| made[0].name.clone()),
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
    /// The door holds `wording` among the wordings of `id`'s name, or its
    /// refusal comes back; one it does not hold, or forgot, is the
    /// index's alone ([`Self::remember_normalized`]).
    pub(super) fn hold_wording(&mut self, id: u64, wording: &str) -> Result<(), NameError> {
        let Some(key) = (self.identity(id))
            .map(|i| i.key.clone())
            .filter(|k| !k.is_empty())
        else {
            return Ok(());
        };
        // One forgotten takes no wording (P2-5 of the review on #1654).
        match self.names.names.add_wording(&key, wording) {
            Ok(_) | Err(NameError::Unknown(_)) => Ok(()),
            Err(refused) => Err(refused),
        }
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
        let door = &self.names.names;
        let mut shown = HashSet::new();
        for name in door.names() {
            let holds = name.wordings.iter().any(|(_, w)| w.as_ref() == wording);
            if name.category == category && !name.forgotten && holds {
                shown.insert(door.shown(&name.id).map_or(name.id, |root| root.id));
            }
        }
        shown.len() > 1
    }
    /// Aliases its door may not know of: never given to a new identity.
    pub(super) fn learn_aliases(&mut self, aliases: impl IntoIterator<Item = String>) {
        if let Some(local) = &self.names.local {
            local.learn(aliases);
        }
    }
    /// `wording` names identity `id`: the index finds it, and the door
    /// holds it among the name's wordings.
    pub(super) fn remember_normalized(&mut self, wording: &str, category: Category, id: u64) {
        self.identities.index_wording(wording, category, id, false);
        self.join_name(wording, id);
    }
    /// `wording` joins identity `id`'s name: the door holds it among the
    /// name's wordings, and the number it gives is the wording's source.
    /// The one place a wording is written into a name (#1653).
    pub(super) fn join_name(&mut self, wording: &str, id: u64) {
        let Some(identity) = self.identities.get(id).filter(|i| !i.key.is_empty()) else {
            return;
        };
        let door = self.names.names.clone();
        let source = match door.add_wording(&identity.key, wording) {
            Ok(source) => Some(source),
            Err(NameError::Unknown(_)) => {
                if let Some(local) = &self.names.local {
                    let wordings = vec![Arc::from(wording)];
                    local.adopt(&[held(
                        &identity.key,
                        &identity.alias,
                        identity.category,
                        identity.custom_alias,
                        wordings,
                    )]);
                }
                crate::saved::v3::number(door.as_ref(), &identity.key, wording)
            }
            Err(_) => None,
        };
        let policy = Arc::make_mut(&mut self.identities.policy);
        match source {
            Some(source) => policy.sources.insert(Arc::from(wording), source),
            None => policy.sources.remove(wording),
        };
    }
    /// The name `wording` took when it last joined an identity's name.
    pub(crate) fn wording_source(&self, wording: &str) -> Option<&crate::names::NameRef> {
        self.identities.policy.sources.get(wording)
    }
    /// The keys merged straight into identity `id`: those it absorbed but
    /// no identity it absorbed did before it.
    fn merged_into_here(&self, id: u64) -> Vec<String> {
        let absorbed = self.identities.absorbed(id);
        let deeper: HashSet<&String> = (self.identities.ids())
            .filter(|other| {
                (self.identities.get(*other)).is_some_and(|i| absorbed.contains(&i.key))
            })
            .flat_map(|other| self.identities.absorbed(other))
            .collect();
        (absorbed.iter())
            .filter(|key| !deeper.contains(key))
            .cloned()
            .collect()
    }
    /// Its identities as names under their ids, with their aliases and the
    /// wordings its proposals hold: what a door it takes is taught.
    pub(super) fn held_names(&self) -> Vec<ExportedIdentity> {
        // Each wording goes to its own name: one merged into the name it
        // shows as now keeps its own (#1645, item 3).
        let mut wordings: HashMap<u64, Vec<Arc<str>>> = HashMap::new();
        for variant in self.variants() {
            let Some(shown) = self.variant_identity(variant.id) else {
                continue;
            };
            let own = (self
                .identities
                .normalized_identity(&variant.original, variant.category))
            .filter(|own| *own != shown)
            .filter(|own| {
                (self.identities.get(*own)).is_some_and(|i| {
                    !i.key.is_empty() && self.identities.absorbed(shown).contains(&i.key)
                })
            });
            (wordings.entry(own.unwrap_or(shown)).or_default()).push(variant.original.clone());
        }
        (self.identities.ids())
            .filter_map(|id| {
                let identity = self.identities.get(id)?;
                let mut taught = wordings.remove(&id).unwrap_or_default();
                // A saved pin first: the door's first wording is the
                // primary (round 2, missed requirement 2).
                if let Some(pin) = self.identities.pins.get(&id) {
                    taught.retain(|wording| wording != pin);
                    taught.insert(0, pin.clone());
                }
                let mut name = held(
                    &identity.key,
                    &identity.alias,
                    identity.category,
                    identity.custom_alias,
                    taught,
                );
                name.previous = self.identities.retired_aliases(id).to_vec();
                // Linked as merged here, in a door new to them: each to the
                // one it was merged into, not to its group's root, so the
                // door keeps a chain of merges link by link (#1645, item 5).
                name.absorbed = self.merged_into_here(id);
                Some(name)
            })
            .collect()
    }
    /// A Vault move's numbering: the review numbers past it, as a door of
    /// its own, until #1595 moves documents through the table.
    pub fn set_numbering(&mut self, numbering: Arc<super::numbering::Numbers>) {
        super::local_names::LocalNames::from_numbers(&numbering).attach_as(self, true);
    }
    /// Where this review's new identities get their id and alias: its
    /// owner's names (docs/specs/names.md).
    pub fn set_names(&mut self, names: Arc<dyn Names>) {
        self.set_door(super::Door {
            names,
            local: None,
            own: false,
        });
    }
    /// Its door is `door` from now on; the index takes each wording the
    /// door holds of its identities, where it has none for it.
    pub(super) fn set_door(&mut self, door: super::Door) {
        self.revision.advance();
        self.names = door;
        // Its names show at the next refresh: here they are only indexed.
        self.identities.indexed = None;
        let known: Vec<(u64, String, Category)> = (self.identities.ids())
            .filter_map(|id| (self.identities.get(id)).map(|i| (id, i.key.clone(), i.category)))
            .filter(|(_, key, _)| !key.is_empty())
            .collect();
        for (id, key, category) in known {
            for (_, wording) in self
                .names
                .names
                .name(&key)
                .map(|n| n.wordings)
                .unwrap_or_default()
            {
                self.identities.index_wording(&wording, category, id, true);
            }
        }
    }
    /// Its door: the names its identities' ids name.
    pub fn names(&self) -> Arc<dyn Names> {
        self.names.names.clone()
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
            e => e.to_string(),
        }
        };
        let (key, alias) = (self.named_as(category, Some(wording), alias)).map_err(refused)?;
        let id = self.add_identity(category, Some(wording.into()), key, alias);
        self.show_names();
        Ok(id)
    }
    fn new_identity_with(&mut self, category: Category, wording: Option<&str>) -> u64 {
        self.revision.advance();
        let (key, alias) = self.issue(category, wording);
        self.add_identity(category, wording.map(Into::into), key, alias)
    }
    fn add_identity(
        &mut self,
        category: Category,
        wording: Option<String>,
        key: String,
        alias: String,
    ) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.identities.add(Identity {
            id,
            key,
            alias,
            category,
            owner: None,
            custom_alias: false,
        });
        if let Some(wording) = wording {
            self.identities.index_wording(&wording, category, id, true);
        }
        id
    }
    /// Link variant `group` to identity `target`, as the user moves it:
    /// each wording that comes to name `target` so joins its name.
    pub fn assign_variant(&mut self, group: u64, target: u64) -> Result<(), String> {
        let before: HashMap<u64, Option<u64>> = (self.variants().iter())
            .map(|v| (v.id, self.variant_identity(v.id)))
            .collect();
        self.link_variant(group, target)?;
        let moved: Vec<Arc<str>> = (self.variants().iter())
            .filter(|v| self.variant_identity(v.id) == Some(target))
            .filter(|v| before.get(&v.id).copied().flatten() != Some(target))
            .map(|v| v.original.clone())
            .collect();
        for wording in moved {
            self.join_name(&wording, target);
        }
        Ok(())
    }
    /// [`Self::assign_variant`] as an identity operation makes it: no
    /// wording changes its name.
    pub(crate) fn link_variant(&mut self, group: u64, target: u64) -> Result<(), String> {
        self.revision.advance();
        self.variant(group)
            .ok_or("Variant is no longer available.")?;
        self.identity(target)
            .ok_or("Identity is no longer available.")?;
        let policy = Arc::make_mut(&mut self.identities.policy);
        policy.variants.insert(group, target);
        // The user's link: propagation no longer moves it.
        policy.automatic.remove(&group);
        self.sync_identity_variants();
        Ok(())
    }
    /// Link `from` into `target`, which keeps its alias; `from`'s alias
    /// retires and keeps restoring. All or nothing: an
    /// error leaves the identities as they were.
    pub fn merge_identity(&mut self, from: u64, target: u64) -> Result<(), String> {
        self.merge_identity_as(from, target, true)
    }
    /// Its door unlinks `id`'s name from the one it was merged into; the
    /// names merged into it stay with it (docs/specs/names.md). Its
    /// wordings, the ids merged into it and their earlier aliases come
    /// back to it here; Undo merges it again (#1632's review, round 2).
    pub fn unmerge_identity(&mut self, id: u64) -> Result<(), String> {
        self.revision.advance();
        let key = (self.identity(id))
            .ok_or("Identity is no longer available.")?
            .key
            .clone();
        let door = self.names.names.clone();
        let root = (self.identities.ids())
            .find(|r| self.identities.absorbed(*r).contains(&key))
            .or_else(|| self.identity_by_key(&door.shown(&key)?.id))
            .filter(|r| *r != id);
        let step = door.unmerge(&key).map_err(|e| match e {
            NameError::NotMerged => "That name is not merged into another.".to_string(),
            e => e.to_string(),
        })?;
        self.record(step);
        // What shows as `id` now goes back to it.
        let shows_here = |k: &str| door.shown(k).is_some_and(|n| n.id == key);
        if let Some(root) = root {
            let policy = Arc::make_mut(&mut self.identities.policy);
            let (back, stay): (Vec<String>, Vec<String>) = (policy.absorbed.remove(&root))
                .unwrap_or_default()
                .into_iter()
                .partition(|k| shows_here(k));
            if !stay.is_empty() {
                policy.absorbed.insert(root, stay);
            }
            // Every name of a chain it was merged through lets it go too,
            // and what goes back with it (#1662's review, finding 1): only
            // those, its former ancestors, as the names that go keep their
            // links among themselves (#1645, item 10).
            let gone: HashSet<&String> = std::iter::once(&key).chain(&back).collect();
            for absorbed in policy.absorbed.values_mut() {
                if absorbed.contains(&key) {
                    absorbed.retain(|k| !gone.contains(k));
                }
            }
            policy.absorbed.retain(|_, absorbed| !absorbed.is_empty());
            let own = door.name(&key).map(|n| n.alias);
            let (earlier, stay): (Vec<String>, Vec<String>) = (policy.retired.remove(&root))
                .unwrap_or_default()
                .into_iter()
                .partition(|a| door.alias_holder(a).is_some_and(|h| shows_here(&h)));
            if !stay.is_empty() {
                policy.retired.insert(root, stay);
            }
            let earlier: Vec<String> = (earlier.into_iter())
                .filter(|a| Some(a) != own.as_ref())
                .collect();
            if !earlier.is_empty() {
                policy.retired.entry(id).or_default().extend(earlier);
            }
            self.identities.absorb(id, back);
            let mut wordings: Vec<Arc<str>> = Vec::new();
            for k in std::iter::once(&key).chain(self.identities.absorbed(id)) {
                let name = door.name(k).map(|n| n.wordings).unwrap_or_default();
                wordings.extend(name.into_iter().map(|(_, w)| w));
            }
            // A wording the names left with `root` hold too stays: which
            // homonym its mentions meant is not known (round 3, finding 5).
            let root_key = self
                .identity(root)
                .map(|i| i.key.clone())
                .unwrap_or_default();
            let mut kept: Vec<Arc<str>> = Vec::new();
            for k in std::iter::once(&root_key).chain(self.identities.absorbed(root)) {
                let name = door.name(k).map(|n| n.wordings).unwrap_or_default();
                kept.extend(name.into_iter().map(|(_, w)| w));
            }
            let groups: Vec<u64> = (self.variants().iter())
                .filter(|g| self.variant_identity(g.id) == Some(root))
                .filter(|g| wordings.contains(&g.original) && !kept.contains(&g.original))
                .map(|g| g.id)
                .collect();
            for group in groups {
                self.link_variant(group, id)?;
            }
        }
        self.merged_away.remove(&key);
        self.merges_sent.remove(&key);
        self.sync_identity_variants();
        Ok(())
    }
    /// [`Self::merge_identity`] made elsewhere and followed here (another
    /// member's merge, a join, a move): not this review's to send to the
    /// mapping ([`Self::merge_ops`]).
    pub fn follow_merge(&mut self, from: u64, target: u64) -> Result<(), String> {
        self.merge_identity_as(from, target, false)
    }
    fn merge_identity_as(&mut self, from: u64, target: u64, authored: bool) -> Result<(), String> {
        self.revision.advance();
        if from == target {
            return Ok(());
        }
        let old = self.identity_snapshot();
        // Keys `from` carries, its own and those merged into it.
        let keys: Vec<String> = (self.identity(from).map(|i| i.key.clone()).into_iter())
            .chain(self.identities.absorbed(from).iter().cloned())
            .collect();
        let merged = self.merge_identity_into(from, target, authored);
        if merged.is_err() {
            self.restore_identity_snapshot(old);
        } else if !authored {
            // Another's merge now, even one this review made and undid
            // before: not this review's to send again.
            for key in &keys {
                self.merged_away.remove(key);
                self.merges_sent.remove(key);
            }
        }
        merged
    }
    fn merge_identity_into(
        &mut self,
        from: u64,
        target: u64,
        authored: bool,
    ) -> Result<(), String> {
        let into = self
            .identity(target)
            .ok_or("Identity is no longer available.")?
            .key
            .clone();
        let (alias, key) = self
            .identity(from)
            .map(|i| (i.alias.clone(), i.key.clone()))
            .ok_or("Identity is no longer available.")?;
        // What it owns moves to a person or organization only: refused
        // before the door is asked.
        let owner = (self.identity(target))
            .is_some_and(|i| matches!(i.category, Category::Person | Category::Organization));
        let owns = (self.identities.ids())
            .any(|id| id != from && self.identity(id).is_some_and(|i| i.owner == Some(from)));
        if owns && !owner {
            return Err("Choose a person or organization as owner.".into());
        }
        // Its door links the names; one it shows as one already, or does
        // not hold, is linked here only (the old mapping sync's, #1624).
        if authored {
            // Two categories the door does not link (change the category
            // first, docs/specs/names-actions.md): linked here only, as
            // before, until the merge dialog asks (#1597).
            match self.names.names.merge(&key, &into) {
                Ok(step) => self.record(step),
                // Merged elsewhere since, or not written: nothing changes.
                Err(NameError::Merged(_)) => {
                    return Err("That name is merged into another already.".into());
                }
                // Linked here only: two categories, or a name its door
                // does not hold or forgot.
                Err(NameError::OtherCategory | NameError::Unknown(_) | NameError::Forgotten(_)) => {
                }
                // Any other refusal changes nothing (round 3, finding 1).
                Err(NameError::SameGroup) => {
                    return Err("These names are one already.".into());
                }
                Err(refused) => return Err(refused.to_string()),
            }
        }
        let exported = self.export_identities_with_ids();
        let own = exported
            .into_iter()
            .find(|(id, _)| *id == from)
            .map(|(_, e)| e);
        let mut retired = own.as_ref().map(|e| e.previous.clone()).unwrap_or_default();
        retired.push(alias);
        let policy = Arc::make_mut(&mut self.identities.policy);
        if let Some(previous) = policy.retired.remove(&from) {
            retired.extend(previous);
        }
        let previous = policy.retired.entry(target).or_default();
        for alias in retired {
            if !previous.contains(&alias) {
                previous.push(alias);
            }
        }
        // Its mapping folds `from` in by its key.
        let absorbed = (self.identity(from).map(|i| i.key.clone()).into_iter())
            .chain(self.identities.absorbed(from).iter().cloned())
            .filter(|key| !key.is_empty())
            .collect::<Vec<_>>();
        // Sent to the mapping as one link, `from` as it stood before.
        if authored && let Some(own) = own.filter(|own| !own.id.is_empty()) {
            self.merged_away.insert(own.id.clone(), own);
        }
        self.identities.absorb(target, absorbed);
        let groups: Vec<_> = self
            .variants()
            .iter()
            .filter(|g| self.variant_identity(g.id) == Some(from))
            .map(|g| g.id)
            .collect();
        for group in groups {
            self.link_variant(group, target)?;
        }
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

/// A name as a door takes it: under `id`, with `alias`.
fn held(
    id: &str,
    alias: &str,
    category: Category,
    custom: bool,
    originals: Vec<Arc<str>>,
) -> ExportedIdentity {
    ExportedIdentity {
        id: id.to_string(),
        absorbed: Vec::new(),
        alias: alias.to_string(),
        previous: Vec::new(),
        category,
        custom,
        originals,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Detection, Recognizer};

    #[test]
    fn keys_and_name_words_keep_mains_normalization_outside_emphasis_and_ordinals() {
        for value in [
            "_jdoe",
            "Smith[^2]",
            "Lee<sup>1</sup>",
            "Pellam<sup>Ltd</sup>",
            "27 Wisp Lane<br>Norwich",
            "Ann&#97; Petrova",
            "И Н Н",
            "Ма\u{ad}рина",
            "Арте\u{308}м",
            "Верес-\nтова Дарья Ильинична",
            "Ms. O'Neil,",
            "ООО «Ромашка»",
        ] {
            let main = crate::view::unwrapped(value);
            let key = main
                .replace(['«', '»', '“', '”'], "\"")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            assert_eq!(canonical(value), key, "{value}");
            let words: Vec<_> = main
                .split_whitespace()
                .map(|w| w.trim_matches(|c: char| !c.is_alphabetic()).to_owned())
                .filter(|w| !w.is_empty() && !TITLES.contains(&w.to_lowercase().as_str()))
                .collect();
            assert_eq!(name_words_cased(value), words, "{value}");
        }
        for (marked, plain) in [
            ("Pellam* *Industries Inc", "Pellam Industries Inc"),
            ("Flat 2<sup>nd</sup>", "Flat 2nd"),
            ("Flat 2<sub>nd</sub>", "Flat 2nd"),
        ] {
            assert_eq!(canonical(marked), canonical(plain));
            assert_eq!(name_words_cased(marked), name_words_cased(plain));
            assert_ne!(
                normalization_key(marked, Category::Email),
                normalization_key(plain, Category::Email)
            );
            assert_ne!(
                normalization_key(marked, Category::Url),
                normalization_key(plain, Category::Url)
            );
        }
        for (raw, decoded) in [
            ("_jdoe", "jdoe"),
            ("Smith[^2]", "Smith"),
            ("27 Wisp Lane<br>Norwich", "27 Wisp Lane, Norwich"),
        ] {
            assert_ne!(canonical(raw), canonical(decoded));
        }
    }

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

    #[test]
    fn surnames_follow_russian_name_order_and_skip_ambiguous_pairs() {
        let surname = |name| split_full_name(name).map(|(surname, _)| surname);
        assert_eq!(
            surname("Павлова Марина Сергеевна").as_deref(),
            Some("павлова")
        );
        assert_eq!(
            surname("Марина Сергеевна Павлова").as_deref(),
            Some("павлова")
        );
        assert_eq!(surname("Петров Иван").as_deref(), Some("петров"));
        assert_eq!(surname("Иван Петров").as_deref(), Some("петров"));
        assert_eq!(surname("Марина Павлова").as_deref(), Some("павлова"));
        assert_eq!(surname("Ирина Пушкина"), None);
        assert_eq!(surname("Ms Maya Bennett").as_deref(), Some("bennett"));
        assert_eq!(surname("Павлова М.С."), None);
        assert_eq!(surname("Bennett"), None);
    }
}
