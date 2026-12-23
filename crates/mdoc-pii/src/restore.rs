//! Restoring originals into text returned by an external AI. The
//! AI often reshapes placeholders, so generated aliases match leniently; an
//! alias-shaped token that matches nothing is reported, never guessed.
use super::{
    Aliases, Category, Review,
    names::How,
    reading::{self, Part, Reading},
    view::{self, View},
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

/// The generated alias `written` spells loosely (`person 1`, `PERSON-1`,
/// `Person_01` for `PERSON_1`), as the reply matcher reads it; `None` for
/// any other text.
pub fn generated_alias(written: &str) -> Option<String> {
    let mut joined = String::new();
    let mut gap = false;
    for c in written.trim().chars() {
        if c.is_alphanumeric() {
            if gap && !joined.is_empty() {
                joined.push('_');
            }
            gap = false;
            joined.extend(c.to_uppercase());
        } else {
            gap = true;
        }
    }
    let (category, number) = parse_alias(&joined)?;
    Some(format!("{}_{number}", category.token()))
}

/// The alias `written` is in a reply over `names` (#1785): as written when
/// a name holds it so, current or earlier, forgotten included, and it is
/// not a generated alias's own spelling (a custom alias reads first);
/// else the generated alias it spells, else as written. Grouping a
/// reply's tokens and its kept bindings, both sides use it.
pub fn alias_key(names: &[crate::names::NameView], written: &str) -> String {
    generated_key(names, written).unwrap_or_else(|| written.to_string())
}

/// [`alias_key`] when that is a generated alias.
fn generated_key(names: &[crate::names::NameView], written: &str) -> Option<String> {
    let generated = generated_alias(written)?;
    let held = (names.iter())
        .any(|name| name.alias == written || name.earlier.iter().any(|alias| alias == written));
    (generated == written || !held).then_some(generated)
}

/// One name a restore map reads: its id in its table (empty for a
/// wording no name holds yet), its alias and category, and its wordings.
#[derive(Clone, Debug, PartialEq)]
pub struct RestoreName {
    pub id: String,
    pub alias: String,
    pub category: Category,
    pub custom: bool,
    pub originals: Vec<Arc<str>>,
}

/// A name as a map is built from it: with its earlier aliases and the
/// name it is merged into.
#[derive(Clone)]
struct Entry {
    name: RestoreName,
    /// Where its `originals` hold words that are not its own.
    others: Vec<usize>,
    /// Where its `originals` hold words corrected since: no lone word of
    /// theirs is its name's.
    corrected: Vec<usize>,
    earlier: Vec<String>,
    merged_into: Option<String>,
}

/// The highest number a generated alias takes: what nine digits hold.
pub const MAX_ALIAS_NUMBER: u64 = 999_999_999;

/// `PERSON_3` → (Person, 3). Only the canonical shape: uppercase token, `_`, digits
/// (nine at most, so [`MAX_ALIAS_NUMBER`] at most): the one reading of a
/// generated alias, for numbering and for what a mapping keeps of it.
pub fn parse_alias(value: &str) -> Option<(Category, u64)> {
    let (prefix, digits) = value.split_once('_')?;
    let category = *Category::ALL.iter().find(|c| c.token() == prefix)?;
    if digits.is_empty() || digits.len() > 9 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let number: u64 = digits.parse().ok()?;
    (number <= MAX_ALIAS_NUMBER).then_some((category, number))
}

/// Each identity's group's primary wording ([`crate::names::primary_of`]).
/// With each identity's group, the index of the name it shows as, the one it
/// is merged into, followed to the end.
fn group_primaries(entries: &[Entry]) -> (Vec<usize>, Vec<Option<Arc<str>>>) {
    let at: HashMap<&str, usize> = (entries.iter().enumerate())
        .filter(|(_, entry)| !entry.name.id.is_empty())
        .map(|(index, entry)| (entry.name.id.as_str(), index))
        .collect();
    let into: Vec<Option<usize>> = (entries.iter().enumerate())
        .map(|(index, entry)| {
            let target = *at.get(entry.merged_into.as_deref()?)?;
            (target != index).then_some(target)
        })
        .collect();
    let identities: Vec<&RestoreName> = entries.iter().map(|entry| &entry.name).collect();
    let shown = |mut index: usize| {
        for _ in 0..identities.len() {
            match into[index] {
                Some(next) => index = next,
                None => break,
            }
        }
        index
    };
    let roots: Vec<usize> = (0..identities.len()).map(shown).collect();
    /// Whether it is an own word, and the name's the group shows as.
    type Word<'a> = (bool, bool, &'a Arc<str>);
    let mut words: HashMap<usize, Vec<Word>> = HashMap::new();
    for (index, entry) in entries.iter().enumerate() {
        let root = roots[index];
        (words.entry(root).or_default()).extend(
            (entry.name.originals.iter().enumerate())
                .map(|(at, text)| (!entry.others.contains(&at), index == root, text)),
        );
    }
    let group: HashMap<usize, Arc<str>> = (words.into_iter())
        .filter_map(|(root, words)| {
            let words = words.into_iter();
            let primary = crate::names::primary_of(
                words.map(|(own, named, text)| (own, named, text.as_ref(), text)),
            )?;
            Some((root, primary.clone()))
        })
        .collect();
    let primaries = roots.iter().map(|root| group.get(root).cloned()).collect();
    (roots, primaries)
}

/// Alias lookup for one source document's identities.
#[derive(Clone, Debug, Default)]
pub struct RestoreMap {
    identities: Vec<RestoreName>,
    /// Each name's corrected originals, by index: no lone word of theirs
    /// counts.
    corrected: Vec<Vec<usize>>,
    /// Each name's earlier aliases, which name it too.
    earlier: Vec<Vec<String>>,
    /// The aliases of names its table forgot, current and earlier, that no
    /// name here holds: a token written as one names no one, never a
    /// looser spelling of another's alias (#1716's review, finding 1).
    retired: Vec<String>,
    /// Reply-only readable primaries; saved originals remain exact source.
    wordings: Vec<Arc<str>>,
    /// Each identity's group: the index of the name it shows as, whose
    /// alias pseudonymizes its wordings.
    shown: Vec<usize>,
    generated: HashMap<(Category, u64), usize>,
    custom: Vec<(String, usize)>,
}
/// Of a table's names: every one with a wording, each one of those is
/// merged into on the way to the name it shows as, and every name not
/// forgotten whose group holds a wording, with the ids linked into it. A
/// forgotten name has no wording and is no member, so it restores nothing
/// (names-replies.md, Restoring).
fn entries_of(names: &[crate::names::NameView]) -> Vec<Entry> {
    let by_id: HashMap<&str, &crate::names::NameView> = (names.iter())
        .map(|name| (name.id.as_str(), name))
        .collect();
    let root = |name: &'_ crate::names::NameView| -> &str {
        let mut at: &str = by_id
            .get_key_value(name.id.as_str())
            .map_or("", |(id, _)| id);
        for _ in 0..names.len() {
            match by_id.get(at).and_then(|name| name.merged_into.as_deref()) {
                Some(next) if by_id.contains_key(next) => at = next,
                _ => break,
            }
        }
        at
    };
    // A wording whose mark an Undo took back is nobody's (#1955, decision
    // 11): no one's text, known nowhere; a name of none such is unworded.
    let taken_back = |name: &crate::names::NameView, id: &str| {
        name.held(id) == Some(crate::names::Held::TakenBack)
    };
    let has_words =
        |name: &crate::names::NameView| (name.wordings.iter()).any(|(id, _)| !taken_back(name, id));
    let worded: HashSet<&str> = (names.iter())
        .filter(|name| has_words(name))
        .map(root)
        .collect();
    let mut kept: HashSet<&str> = (names.iter())
        .filter(|name| !name.forgotten && worded.contains(root(name)))
        .map(|name| name.id.as_str())
        .collect();
    for name in names.iter().filter(|name| has_words(name)) {
        kept.insert(&name.id);
        let mut at = name.merged_into.as_deref();
        while let Some(id) = at.filter(|id| kept.insert(id)) {
            at = (names.iter().find(|other| other.id == id))
                .and_then(|other| other.merged_into.as_deref());
        }
    }
    (names.iter())
        .filter(|name| kept.contains(name.id.as_str()))
        .map(|name| {
            let wordings: Vec<_> = (name.wordings.iter())
                .filter(|(id, _)| !taken_back(name, id))
                .collect();
            (name, wordings)
        })
        .map(|(name, wordings)| Entry {
            name: RestoreName {
                id: name.id.clone(),
                alias: name.alias.clone(),
                category: name.category,
                custom: name.custom,
                originals: (wordings.iter()).map(|(_, w)| w.clone()).collect(),
            },
            others: (wordings.iter().enumerate())
                .filter(|(_, (id, _))| !crate::names::Held::own(name.held(id)))
                .map(|(at, _)| at)
                .collect(),
            corrected: (wordings.iter().enumerate())
                .filter(|(_, (id, _))| name.corrected.iter().any(|(from, _)| from == id))
                .map(|(at, _)| at)
                .collect(),
            earlier: name.earlier.clone(),
            merged_into: name.merged_into.clone(),
        })
        .collect()
}

/// One alias a reply's tokens are read over; who holds it is the
/// caller's to know.
#[derive(Clone)]
pub struct Spelling<'a> {
    pub alias: &'a str,
    pub category: Category,
    /// Read only as written.
    pub custom: bool,
    /// What its holder restores to: read only for an identity document's
    /// check digit.
    pub wording: Arc<str>,
}

/// The alias tokens of `text` over `spellings`: each token's range and
/// the spelling it reads as, `None` for one naming none. An alias as
/// written names the first spelling of it; only then does the matcher read
/// a looser spelling of a generated alias.
pub fn read_spellings(
    text: &str,
    spellings: &[Spelling<'_>],
) -> Vec<(Range<usize>, Option<usize>)> {
    let entries = (spellings.iter())
        .map(|spelling| Entry {
            name: RestoreName {
                id: String::new(),
                alias: spelling.alias.to_owned(),
                category: spelling.category,
                custom: spelling.custom,
                originals: vec![spelling.wording.clone()],
            },
            others: Vec::new(),
            corrected: Vec::new(),
            earlier: Vec::new(),
            merged_into: None,
        })
        .collect();
    let map = RestoreMap::build(entries, Vec::new());
    let mut exact: HashMap<&str, usize> = HashMap::new();
    for (at, spelling) in spellings.iter().enumerate() {
        exact.entry(spelling.alias).or_insert(at);
    }
    (map.tokens(text).into_iter())
        .map(|token| {
            let written = text.get(token.range.clone()).and_then(|t| exact.get(t));
            (token.range, written.copied().or(token.identity))
        })
        .collect()
}

/// The aliases, current and earlier, of `names` its table forgot.
fn retired_of(names: &[crate::names::NameView]) -> Vec<String> {
    (names.iter())
        .filter(|name| name.forgotten)
        .flat_map(|name| std::iter::once(name.alias.clone()).chain(name.earlier.clone()))
        .collect()
}

/// What a document restores and pseudonymizes with: its door's names and
/// the wordings its review proposes or keeps under no name of the door.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Restorable {
    pub names: Vec<crate::names::NameView>,
    pub pending: Vec<Pending>,
}

/// A wording its review proposes or keeps under no name of its door: a
/// pending or kept variant, with the alias it would take.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub alias: String,
    pub category: Category,
    pub wording: Arc<str>,
}

impl RestoreMap {
    /// The map of `restorable`: its names as [`Self::from_names`] takes
    /// them, then each pending wording under its own alias.
    pub fn from_restorable(restorable: Restorable) -> Self {
        let mut entries = entries_of(&restorable.names);
        entries.extend(restorable.pending.into_iter().map(|pending| Entry {
            name: RestoreName {
                id: String::new(),
                alias: pending.alias,
                category: pending.category,
                custom: false,
                originals: vec![pending.wording],
            },
            others: Vec::new(),
            corrected: Vec::new(),
            earlier: Vec::new(),
            merged_into: None,
        }));
        Self::build(entries, retired_of(&restorable.names))
    }
    /// The map of a table's names, as its door gives them: a token
    /// restores to the primary wording of the group its name shows in,
    /// [`crate::names::primary_of`]; a token of a forgotten name stays as
    /// written (names-replies.md, Restoring).
    pub fn from_names(names: Vec<crate::names::NameView>) -> Self {
        Self::build(entries_of(&names), retired_of(&names))
    }
    /// `text` restored from a table's names with its tokens as read, each
    /// a range and the id it names: a token restores to the primary
    /// wording of the group its name shows in, as [`Self::from_names`]
    /// restores it; one of a forgotten or unknown name, or of a group with
    /// no wording, stays as written, unrecognized.
    pub fn restore_tokens(
        names: &[crate::names::NameView],
        text: &str,
        tokens: &[(Range<usize>, Option<crate::names::NameId>)],
    ) -> RestoredText {
        let map = Self::from_names(names.to_vec());
        let at: HashMap<&str, usize> = (map.identities.iter().enumerate())
            .map(|(index, identity)| (identity.id.as_str(), index))
            .collect();
        let read: Vec<_> = (tokens.iter())
            .map(|(range, id)| {
                let index = id.as_deref().and_then(|id| at.get(id).copied());
                (range.clone(), index)
            })
            .collect();
        map.restore_read(text, &read)
    }
    fn build(entries: Vec<Entry>, retired: Vec<String>) -> Self {
        let (shown, primaries) = group_primaries(&entries);
        let identities: Vec<RestoreName> = entries.iter().map(|e| e.name.clone()).collect();
        let earlier: Vec<Vec<String>> = entries.iter().map(|e| e.earlier.clone()).collect();
        let corrected: Vec<Vec<usize>> = entries.iter().map(|e| e.corrected.clone()).collect();
        let wordings = identities
            .iter()
            .zip(primaries)
            .map(|(identity, primary)| {
                let primary = primary.unwrap_or_else(|| "".into());
                match crate::view::wording(&primary) {
                    std::borrow::Cow::Owned(read)
                        if !matches!(identity.category, Category::Url | Category::Email) =>
                    {
                        Arc::from(read)
                    }
                    _ => primary,
                }
            })
            .collect();
        let mut generated = HashMap::new();
        let mut custom = Vec::new();
        // Current aliases first: an alias that is one identity's own names it,
        // never another identity that used it before (a join can hand a
        // document's old alias to a different identity of its Project).
        let current = identities
            .iter()
            .enumerate()
            .map(|(index, identity)| (true, &identity.alias, index));
        let previous = (earlier.iter().enumerate())
            .flat_map(|(index, earlier)| earlier.iter().map(move |p| (false, p, index)));
        for (current, alias, index) in current.chain(previous) {
            // A custom alias matches exactly, even one that looks generated.
            let custom_alias = current && identities[index].custom;
            match parse_alias(alias).filter(|_| !custom_alias) {
                Some(key) => {
                    generated.entry(key).or_insert(index);
                }
                None if custom.iter().any(|(a, _)| a == alias) => {}
                None => custom.push((alias.clone(), index)),
            }
        }
        // Longer custom aliases win where one contains another.
        custom.sort_by_key(|(alias, _)| std::cmp::Reverse(alias.len()));
        let held = |alias: &String| {
            (identities.iter()).any(|name| name.alias == *alias)
                || earlier.iter().flatten().any(|earlier| earlier == alias)
        };
        let mut retired: Vec<String> = retired.into_iter().filter(|a| !held(a)).collect();
        retired.sort();
        retired.dedup();
        Self {
            identities,
            corrected,
            earlier,
            retired,
            wordings,
            shown,
            generated,
            custom,
        }
    }
    /// Its names, indexed as [`Token::identity`] and
    /// [`RestoredText::restored`] index them.
    pub fn names(&self) -> &[RestoreName] {
        &self.identities
    }
    /// Whether `written` is name `index`'s alias, current or earlier.
    fn written_as(&self, index: usize, written: &str) -> bool {
        self.identities[index].alias == written || self.earlier[index].iter().any(|p| p == written)
    }
    pub fn is_empty(&self) -> bool {
        self.identities.is_empty()
    }
    /// Alias-shaped tokens in `text`, in source order and non-overlapping.
    pub fn tokens(&self, text: &str) -> Vec<Token> {
        let mut tokens = generated_tokens(text, &|key| {
            self.generated
                .get(key)
                .map(|&index| self.wordings[index].as_ref())
        })
        .into_iter()
        .filter_map(|(range, key, strict)| {
            let identity = self.generated.get(&key).copied();
            // Loose forms ("Tax 2023", "date-1") are only placeholders
            // when they name a known identity.
            (identity.is_some() || strict).then_some(Token { range, identity })
        })
        .collect::<Vec<_>>();
        for (alias, index) in &self.custom {
            for (start, _) in text.match_indices(alias.as_str()) {
                let range = start..start + alias.len();
                if alias_stands(text, &range)
                    || (zone_surname(text, &range) && alias_end(text, range.end, false))
                    || crate::mrz::number_at(text, &range)
                {
                    tokens.push(Token {
                        range,
                        identity: Some(*index),
                    });
                }
            }
        }
        // A reading written as a forgotten name's alias, not as its own
        // name's, names no one: a custom `PERSON-2` forgotten is never the
        // loose spelling of a live `PERSON_2` (#1716's review, finding 1).
        // Only readings are vetoed, at the reader's own bounds: a retired
        // alias that is a plain word finds nothing in a text by itself
        // (#1727's review, findings 1 and 2).
        for token in &mut tokens {
            if let Some(index) = token.identity {
                let written = &text[token.range.clone()];
                if !self.written_as(index, written) && self.retired.iter().any(|a| a == written) {
                    token.identity = None;
                }
            }
        }
        // Where two readings cover the same span, the one naming an identity
        // wins, and of those the one written as its alias: a custom
        // `PERSON-1` is its holder's, not the loose spelling of `PERSON_1`.
        let exact = |t: &Token| {
            (t.identity).is_some_and(|index| self.written_as(index, &text[t.range.clone()]))
        };
        tokens.sort_by_key(|t| {
            (
                t.range.start,
                std::cmp::Reverse(t.range.end),
                t.identity.is_none(),
                !exact(t),
            )
        });
        let mut end = 0;
        tokens.retain(|t| {
            let keep = t.range.start >= end;
            if keep {
                end = t.range.end;
            }
            keep
        });
        tokens
    }
    /// Replace every known alias in `text` with its group's primary wording.
    pub fn restore(&self, text: &str) -> Restoration {
        let mut edits = Vec::new();
        let mut sources = Vec::new();
        let mut values = HashSet::new();
        let mut unresolved = 0;
        for token in self.tokens(text) {
            match token.identity {
                Some(index) => {
                    // A group's members restore one value: its wording.
                    values.insert(self.shown[index]);
                    let mut wording = self.wordings[index].as_ref();
                    // A wording detected with its full stop ("Ltd.") does not
                    // double the one the reply already has after the alias.
                    if wording.ends_with('.') && text[token.range.end..].starts_with('.') {
                        wording = &wording[..wording.len() - 1];
                    }
                    edits.push((token.range, wording.to_string()));
                    sources.push(index);
                }
                None => unresolved += 1,
            }
        }
        Restoration {
            restored: edits.len(),
            values: values.len(),
            unresolved,
            edits,
            sources,
        }
    }
    /// The reverse of [`Self::restore`]: replace every known original in
    /// `text` with its identity's alias (exact wording or in capitals, whole
    /// words, longest first). Returns the text and how many names were replaced. Names this
    /// map doesn't know stay as they are; no detection runs.
    pub fn pseudonymize(&self, text: &str) -> (String, usize) {
        let (out, replaced) = self.pseudonymized(text);
        (out, replaced.len())
    }
    /// [`Self::pseudonymize`], with where each alias stands in the text it
    /// gives, the wording it replaced and its name's id: the marks
    /// [`unmarked`] reads.
    pub fn pseudonymized(&self, text: &str) -> (String, Vec<(Range<usize>, String, String)>) {
        let reading = Reading::of(text);
        let mut out = String::with_capacity(text.len());
        let mut replaced = Vec::new();
        let mut last = 0;
        for (found, owner) in self.originals_in(&reading, text, &[]) {
            // Where formatting holds other words too, no alias can stand: the
            // name stays, and the check of what leaves refuses it (#2024).
            // So does one before a letter or digit, which would run on.
            let range = match reading.replaceable(text, &found) {
                Some(range) if super::runs_on(text, &range) => continue,
                Some(range) => range,
                None if reading.holds_markup(&found) => continue,
                None => found,
            };
            if range.start < last {
                continue;
            }
            out.push_str(&text[last..range.start]);
            let identity = &self.identities[self.shown[owner]];
            let start = out.len();
            out.push_str(&identity.alias);
            let wording = text[range.clone()].to_string();
            replaced.push((start..out.len(), wording, identity.id.clone()));
            last = range.end;
        }
        out.push_str(&text[last..]);
        (out, replaced)
    }
    /// Which of `places` in `text` hold a name [`Self::pseudonymized`] would
    /// take out again, also as detection reads the text ("&#1103;Anna" is
    /// "яAnna"): none in "契約Anna Petrovaと" (#2082).
    pub fn finds(&self, text: &str, places: &[Range<usize>]) -> Vec<bool> {
        let mut grown = 0;
        let found: Vec<Range<usize>> = (self.pseudonymized(text).1.into_iter())
            .map(|(alias, wording, _)| {
                let start = alias.start.strict_add_signed(-grown);
                grown += alias.len().cast_signed() - wording.len().cast_signed();
                start..start + wording.len()
            })
            .collect();
        let view = super::view::View::new(text);
        (places.iter())
            .map(|place| {
                let read = view.view_range(place.clone());
                (found.iter()).any(|at| at.start <= place.start && place.end <= at.end)
                    && super::exact_boundary(&view.text, &read, &view.text[read.clone()])
            })
            .collect()
    }
    /// A title as a window over any app shows it (#1913): each known wording
    /// replaced by its name's alias wherever it stands, joined to letters or
    /// digits too. Title and wording are compared folded ([`Folded`]): in
    /// any case, accents aside, invisible characters dropped after a
    /// character reference is decoded, and each break between a wording's
    /// words met by any space or mark of `_`, `-` or `.`, or by none. A
    /// wording of fewer than 4 letters or digits is replaced only as a whole
    /// word, so "Ann" leaves "Annual" be. Text, unlike a title, keeps
    /// [`Self::pseudonymize`]'s whole words.
    pub fn mask_title(&self, title: &str) -> String {
        let read = view::decoded(title);
        let text = read.as_ref();
        let reading = Reading::of(text);
        // The words alone last: formatting inside a wording hides nothing.
        let titles: Vec<(Part, &str, Folded)> = (reading.parts())
            .map(|(part, text)| (part, text, Folded::of(text)))
            .collect();
        let mut patterns: Vec<(Folded, bool, usize)> = Vec::new();
        for (index, identity) in self.identities.iter().enumerate() {
            let raw = matches!(identity.category, Category::Url | Category::Email);
            for original in &identity.originals {
                let decoded = view::decoded(original);
                let mut wordings = vec![decoded.to_string()];
                if !raw && let Cow::Owned(read) = view::wording(original) {
                    wordings.push(read);
                }
                wordings.push(reading::flow(original).into_owned());
                wordings.dedup();
                for wording in wordings {
                    let pattern = Folded::of(&wording);
                    if pattern.chars.is_empty() {
                        continue;
                    }
                    let short = wording.chars().filter(|c| c.is_alphanumeric()).count() < 4;
                    patterns.push((pattern, short, index));
                }
            }
        }
        let mut found: Vec<(Range<usize>, usize)> = Vec::new();
        for (part, read, folded) in &titles {
            for at in 0..folded.chars.len() {
                for (pattern, short, owner) in &patterns {
                    let Some(range) = folded.find_at(at, pattern) else {
                        continue;
                    };
                    if *short && !super::exact_boundary(read, &range, &read[range.clone()]) {
                        continue;
                    }
                    found.push((reading.source_range(*part, range), *owner));
                }
            }
        }
        // The leftmost, then the longest, of overlapping matches.
        found.sort_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.end)));
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for (range, owner) in found {
            if range.start < last {
                continue;
            }
            out.push_str(&text[last..range.start]);
            out.push_str(&self.identities[self.shown[owner]].alias);
            last = range.end;
        }
        out.push_str(&text[last..]);
        out
    }
    /// How many names of this map still appear in `text`: by an original
    /// wording (whole words, as written or in capitals), or by a lone word
    /// of a multi-word person original ("Марина" of "Марина Сергеевна",
    /// "МАРИНА"): names a pseudonymized text did not replace. Counted by
    /// alias, as a document's mapping and its Project's list one person
    /// twice. Text and originals are read as an AI reads them
    /// ([`Reading`]): "Ann&#97; Petrova" is "Anna Petrova", and so is
    /// "**Anna** Petrova". An alias in the text hides nothing by its
    /// spelling: another name's custom alias `Anna` is Anna Petrova's first
    /// name here (#1958).
    pub fn known_names(&self, text: &str) -> usize {
        self.known_names_except(text, &[], &[])
    }
    /// [`Self::known_names`] without the matches that lie wholly inside one
    /// of `excused`, ranges of `text`: a Keep or Not a name excuses its own
    /// text, never a longer name around it nor one across two of them, nor
    /// one in a link's target or a comment it reaches over.
    /// `replaced` are the ranges of `text` its review replaced, each an
    /// alias: a lone word inside one is that alias's, as a custom alias may
    /// share a word with an original.
    pub fn known_names_except(
        &self,
        text: &str,
        excused: &[Range<usize>],
        replaced: &[Range<usize>],
    ) -> usize {
        let reading = Reading::with(text, replaced);
        let places = self.leftover_places(&reading, text, excused, replaced);
        self.aliases_of(&places).len()
    }
    /// The aliases of the names found at `places`.
    fn aliases_of(&self, places: &[Leftover]) -> HashSet<&str> {
        (places.iter())
            .map(|place| self.identities[self.shown[place.owner]].alias.as_str())
            .collect()
    }
    /// The whole known wordings `text` holds, in capitals too, outside
    /// `excused`, as [`unmarked`] counts them, each with its name's
    /// category: where a review proposes them (reader O on #2014, item 3),
    /// formatting at a wording's edge included. One whose formatting holds
    /// other text too can't be replaced: it is left out, and hides none
    /// inside it ("LEE" of "*Dee of ANN* LEE"), which the next open would
    /// find once the text around it is replaced. A lone word it counts is
    /// not proposed: as a find it would make a name of its own.
    pub fn unmarked_places(
        &self,
        text: &str,
        excused: &[Range<usize>],
        replaced: &[Range<usize>],
    ) -> Vec<(Range<usize>, Category)> {
        let reading = Reading::with(text, replaced);
        let mut found: Vec<_> = (self.wordings_in(&reading, text, excused).into_iter())
            .filter_map(|(range, owner)| {
                let whole = reading.replaceable(text, &range)?;
                Some((range, (whole, owner)))
            })
            .collect();
        leftmost_longest(&mut found);
        (found.into_iter())
            .filter(|(range, _)| !bare_token(&text[range.clone()]))
            .map(|(_, (range, owner))| (range, self.identities[self.shown[owner]].category))
            .collect()
    }
    fn leftover_places(
        &self,
        reading: &Reading,
        text: &str,
        excused: &[Range<usize>],
        replaced: &[Range<usize>],
    ) -> Vec<Leftover> {
        let whole = self.originals_in(reading, text, excused);
        // A word inside a whole original or a replaced occurrence is no
        // leftover of its own: a custom alias may share a word with an
        // original. Only the review's ranges say where an alias stands.
        let taken: Vec<Range<usize>> = (whole.iter().map(|(range, _)| range.clone()))
            .chain(replaced.iter().cloned())
            .collect();
        let words = (self.name_words_in(reading, text).into_iter())
            .filter(|(range, _)| !taken.iter().any(|t| super::overlaps(t, range)))
            .filter(|(range, _)| !excused.iter().any(|e| reading.excuses(e, range)));
        let found = |whole| {
            move |(range, owner)| Leftover {
                range,
                owner,
                whole,
            }
        };
        // A bare category token ("BANK") is no name a review proposes, nor
        // one that blocks (reader O on #2014, item 3).
        (whole.into_iter().map(found(true)))
            .chain(words.map(found(false)))
            .filter(|place| !bare_token(&text[place.range.clone()]))
            .collect()
    }
    /// The names a known wording in `text` names that a replaced occurrence
    /// covers in part ([`Self::partly_covered`]).
    fn partly_replaced<'a>(
        &'a self,
        reading: &Reading,
        text: &str,
        marks: &Marks<'_>,
    ) -> HashSet<&'a str> {
        (self.partly_covered(reading, text, marks).into_iter())
            .map(|part| self.identities[self.shown[part.owner]].alias.as_str())
            .collect()
    }
    /// Each known wording in `text` that a replaced occurrence covers in
    /// part, by the wording it stands for, or by any part of the known one
    /// where that is unknown (a forgotten name's), the rest of it written
    /// out with a word that reads as a name (#2001): "12 Harbour Street,
    /// ADDRESS_1" for "12 Harbour Street, Leeds" where "Leeds" alone was
    /// replaced. A title, a short or a lowercase word left is no name ("Mr
    /// PERSON_1"). Read as written and as the whole-wording check reads it
    /// ([`Reading`]): "12&#32;Harbour Street, ADDRESS_1" (reader S on
    /// #2014), "**12 Harbour Street**, ADDRESS_1" (#2024).
    fn partly_covered<'a>(
        &'a self,
        reading: &Reading,
        text: &str,
        marks: &Marks<'_>,
    ) -> Vec<PartlyCovered<'a>> {
        if marks.replaced.is_empty() {
            return Vec::new();
        }
        let as_written: Vec<(usize, &Arc<str>, Cow<'_, str>)> = (self.identities.iter())
            .enumerate()
            .filter(|(_, name)| !matches!(name.category, Category::Url | Category::Email))
            .flat_map(|(index, name)| (name.originals.iter()).map(move |w| (index, w)))
            .map(|(index, wording)| (index, wording, Cow::Borrowed(wording.as_ref())))
            .collect();
        let same = |range: Range<usize>| range;
        let mut found = self.partly_covered_in(text, marks, &as_written, &same);
        // A wording kept with its formatting is read without it, whatever
        // the text has (the review of #2076).
        for (part, read) in [
            (Part::Plain, reading.plain_text()),
            (Part::Flow, reading.flow_text()),
        ] {
            let flow = part == Part::Flow;
            if read == text
                && (!flow
                    || (as_written.iter()).all(|(_, w, _)| reading::flow(w) == w.as_ref())
                        && (marks.replaced.iter()).all(|(_, w)| reading::flow(w) == *w))
            {
                continue;
            }
            let originals: Vec<Cow<'_, str>> = (marks.replaced.iter())
                .map(|(_, original)| match flow {
                    true => reading::flow(original),
                    false => Cow::Borrowed(*original),
                })
                .collect();
            let marks = Marks {
                replaced: (marks.replaced.iter().zip(&originals))
                    .map(|((at, _), original)| {
                        (reading.read_range(part, at.clone()), original.as_ref())
                    })
                    .collect(),
                excused: (marks.excused.iter())
                    .map(|range| reading.read_range(part, range.clone()))
                    .collect(),
            };
            let wordings: Vec<_> = match flow {
                true => (as_written.iter())
                    .map(|(index, wording, _)| (*index, *wording, reading::flow(wording)))
                    .collect(),
                false => as_written.clone(),
            };
            let back = |range: Range<usize>| reading.source_range(part, range);
            for more in self.partly_covered_in(read, &marks, &wordings, &back) {
                if !(found.iter()).any(|f| {
                    f.owner == more.owner
                        && f.wording == more.wording
                        && super::overlaps(&f.alias, &more.alias)
                }) {
                    found.push(more);
                }
            }
        }
        found
    }

    /// [`Self::partly_covered`] in one text, `back` its ranges' way to the
    /// source: `wordings` are the known ones as that text reads them, each
    /// with its identity's index and as its name holds it.
    fn partly_covered_in<'a>(
        &self,
        text: &str,
        marks: &Marks<'_>,
        wordings: &[(usize, &'a Arc<str>, Cow<'_, str>)],
        back: &dyn Fn(Range<usize>) -> Range<usize>,
    ) -> Vec<PartlyCovered<'a>> {
        let excused = |at: usize| (marks.excused.iter()).any(|range| range.contains(&at));
        let name_like = |word: &str| {
            word.chars().filter(|c| c.is_alphabetic()).count() >= 3
                && !word.starts_with(char::is_lowercase)
                && !super::identities::TITLES.contains(&word.to_lowercase().as_str())
        };
        let named = |rest: &str| {
            (rest.split(|c: char| !c.is_alphanumeric())).any(|w| !w.is_empty() && name_like(w))
        };
        let mut found = Vec::new();
        // The text with each replaced occurrence whose wording is known put
        // back, so a wording two of them hide in part reads whole
        // ("ADDRESS_1 Harbour Street, ADDRESS_2"). Only what is left
        // written out between them can name anyone: two occurrences put
        // back side by side never count alone.
        let rebuilt = Rebuilt::of(text, marks);
        let aliases = Aliases::at(marks.replaced.iter().map(|(range, _)| range));
        let put_back_at =
            Aliases::at((rebuilt.pieces.iter().filter(|p| p.replaced)).map(|piece| &piece.at));
        // A wording many occurrences stand for is looked up once.
        let mut put_back: HashMap<&str, Vec<&Piece>> = HashMap::new();
        for piece in rebuilt.pieces.iter().filter(|p| p.replaced) {
            (put_back.entry(&rebuilt.text[piece.at.clone()]).or_default()).push(piece);
        }
        let mut originals: Vec<(&str, Vec<&Piece>)> = put_back.into_iter().collect();
        originals.sort_by_key(|(_, pieces)| pieces[0].at.start);
        let unknown: Vec<&Range<usize>> = (marks.replaced.iter())
            .filter(|(range, original)| original.is_empty() && text.get(range.clone()).is_some())
            .map(|(range, _)| range)
            .collect();
        for (owner, held, wording) in wordings {
            for (original, pieces) in &originals {
                for offset in offsets(wording, original) {
                    for piece in pieces {
                        let Some(start) = piece.at.start.checked_sub(offset) else {
                            continue;
                        };
                        let Some(span) = rebuilt.matches(start, wording) else {
                            continue;
                        };
                        if !put_back_at.whole(&rebuilt.text, &span, wording) {
                            continue;
                        }
                        let rest: String = (rebuilt.text[span.clone()].char_indices())
                            .map(|(i, c)| match rebuilt.in_text(span.start + i) {
                                Some(at) if !excused(at) => c,
                                _ => ' ',
                            })
                            .collect();
                        if named(&rest) {
                            found.push(PartlyCovered {
                                owner: *owner,
                                wording: held,
                                alias: back(piece.from.clone()),
                                place: back(rebuilt.leaving(&span)),
                            });
                        }
                    }
                }
            }
            // A forgotten name's occurrence stands for a wording no
            // longer known: any part of a known wording around it.
            for range in &unknown {
                for (prefix, suffix) in around(wording, "") {
                    let fits = text[..range.start].ends_with(prefix)
                        && text[range.end..].starts_with(suffix);
                    if !fits {
                        continue;
                    }
                    let span = range.start - prefix.len()..range.end + suffix.len();
                    if !aliases.whole(text, &span, &text[span.clone()]) {
                        continue;
                    }
                    let covered = |at: usize| {
                        (marks.replaced.iter()).any(|(r, _)| r.contains(&at)) || excused(at)
                    };
                    let rest: String = (text[span.clone()].char_indices())
                        .map(|(i, c)| if covered(span.start + i) { ' ' } else { c })
                        .collect();
                    if named(&rest) {
                        found.push(PartlyCovered {
                            owner: *owner,
                            wording: held,
                            alias: back((*range).clone()),
                            place: back(span),
                        });
                    }
                }
            }
        }
        found
    }
    /// Lone words of multi-word person originals in `text`, exact and
    /// whole, with the first identity that has each. Only name-like words:
    /// 3+ letters, not starting lowercase, no courtesy title, so
    /// "Ms", "van" and initials never count.
    fn name_words_in(&self, reading: &Reading, text: &str) -> Vec<(Range<usize>, usize)> {
        let mut patterns = Patterns::default();
        let mut seen: HashSet<String> = HashSet::new();
        for (index, identity) in self.identities.iter().enumerate() {
            if identity.category != Category::Person {
                continue;
            }
            for (at, original) in identity.originals.iter().enumerate() {
                if self.corrected[index].contains(&at) {
                    continue;
                }
                let read = reading::flow(original);
                let words: Vec<&str> = read
                    .split_whitespace()
                    .map(|w| w.trim_matches(|c: char| !c.is_alphabetic()))
                    .filter(|w| {
                        !w.is_empty()
                            && !super::identities::TITLES.contains(&w.to_lowercase().as_str())
                    })
                    .collect();
                if words.len() < 2 {
                    continue;
                }
                for word in words {
                    let name_like = word.chars().filter(|c| c.is_alphabetic()).count() >= 3
                        && !word.starts_with(char::is_lowercase);
                    // As written, and in capitals ("ANNA").
                    for word in [word.to_string(), word.to_uppercase()] {
                        if name_like && seen.insert(word.clone()) {
                            patterns.push(word, index);
                        }
                    }
                }
            }
        }
        patterns.found_in(reading, text)
    }
    /// Known originals in `text`, read as `reading` does, with their
    /// identity index: whole words, then the leftmost and longest of those,
    /// non-overlapping, as ranges of `text`. A match `excused` covers is set
    /// aside before overlaps are settled, so it never hides a name it
    /// overlaps (#1429).
    fn originals_in(
        &self,
        reading: &Reading,
        text: &str,
        excused: &[Range<usize>],
    ) -> Vec<(Range<usize>, usize)> {
        let mut found = self.wordings_in(reading, text, excused);
        leftmost_longest(&mut found);
        found
    }
    /// [`Self::originals_in`] before overlaps are settled.
    fn wordings_in(
        &self,
        reading: &Reading,
        text: &str,
        excused: &[Range<usize>],
    ) -> Vec<(Range<usize>, usize)> {
        let mut patterns = Patterns {
            whole: true,
            ..Patterns::default()
        };
        for (index, identity) in self.identities.iter().enumerate() {
            let raw = matches!(identity.category, Category::Url | Category::Email);
            for original in &identity.originals {
                if original.trim().is_empty() {
                    continue;
                }
                let mut spellings: Vec<Cow<'_, str>> = vec![original.as_ref().into()];
                // Also the wording a reply restores ("Pellam Industries Inc"
                // for "Pellam* *Industries Inc"), so restored text pasted
                // back is masked again (#552).
                if !raw && let Cow::Owned(read) = view::wording(original) {
                    spellings.push(read.into());
                }
                // A web or email address keeps each mark of its own.
                if raw {
                    let read = View::of_addresses(original).text;
                    if read != **original {
                        patterns.raw.push((read, index));
                    }
                    patterns.raw.push((original.to_string(), index));
                } else {
                    spellings.push(view::decoded(original));
                    spellings.push(reading::flow(original));
                }
                // In capitals too: "ANNA PETROVA" is Anna Petrova.
                for at in 0..spellings.len() {
                    if spellings[at].is_empty() || spellings[..at].contains(&spellings[at]) {
                        continue;
                    }
                    let upper = spellings[at].to_uppercase();
                    if !raw && upper != spellings[at] {
                        patterns.push(upper, index);
                    }
                    patterns.push(spellings[at].to_string(), index);
                }
            }
        }
        let mut found = patterns.found_in(reading, text);
        found.retain(|(range, _)| !excused.iter().any(|e| reading.excuses(e, range)));
        found
    }
    /// Alias tokens of `text` written exactly as an identity's current or
    /// earlier alias, in source order: what a stored document's text
    /// holds of its names.
    pub fn exact_aliases<'t>(&self, text: &'t str) -> Vec<&'t str> {
        self.tokens(text)
            .into_iter()
            .filter_map(|token| {
                let written = &text[token.range.clone()];
                self.written_as(token.identity?, written).then_some(written)
            })
            .collect()
    }
    /// The alias the group of identity `index` shows as: its shown
    /// name's.
    pub fn shown_alias(&self, index: usize) -> &str {
        &self.identities[self.shown[index]].alias
    }
    /// Alias-shaped tokens that name no identity of this map.
    pub fn unresolved(&self, text: &str) -> Vec<Range<usize>> {
        self.tokens(text)
            .into_iter()
            .filter(|t| t.identity.is_none())
            .map(|t| t.range)
            .collect()
    }
    /// [`Self::restore`] applied to `text` for reading in place:
    /// the restored text, where each restored wording landed and where each
    /// unresolved token sits in it. Same matching as the restore tab.
    pub fn restore_in_place(&self, text: &str) -> RestoredText {
        let restoration = self.restore(text);
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        for (range, value) in &restoration.edits {
            out.push_str(&text[at..range.start]);
            out.push_str(value);
            at = range.end;
        }
        out.push_str(&text[at..]);
        // An unresolved token moves by the length change of the edits before it.
        let mut edits = restoration.edits.iter().peekable();
        let mut delta = 0isize;
        let unresolved = self
            .unresolved(text)
            .into_iter()
            .map(|range| {
                while let Some((edit, value)) = edits.next_if(|(e, _)| e.end <= range.start) {
                    delta += value.len() as isize - edit.len() as isize;
                }
                let start = range.start.saturating_add_signed(delta);
                start..start + range.len()
            })
            .collect();
        RestoredText {
            restored: restoration.restored_ranges(),
            values: restoration.values,
            text: out,
            unresolved,
        }
    }
    /// [`Self::restore_in_place`] with each token's reading given: its
    /// range in `text` and the identity of this map it names, `None` for
    /// one that names no one. A reply box that read its tokens when they
    /// were pasted restores them so, whatever this map would read now.
    pub fn restore_read(
        &self,
        text: &str,
        tokens: &[(Range<usize>, Option<usize>)],
    ) -> RestoredText {
        let mut out = String::with_capacity(text.len());
        let (mut restored, mut unresolved, mut values) = (Vec::new(), Vec::new(), HashSet::new());
        let mut at = 0;
        for (range, identity) in tokens {
            // A span out of order, empty or past the text (a stored reading
            // gone bad) is left as it stands.
            let fits = range.start >= at
                && range.start < range.end
                && range.end <= text.len()
                && text.is_char_boundary(range.start)
                && text.is_char_boundary(range.end);
            if !fits {
                continue;
            }
            out.push_str(&text[at..range.start]);
            match identity.filter(|index| *index < self.wordings.len()) {
                Some(index) => {
                    values.insert(self.shown[index]);
                    let mut wording = self.wordings[index].as_ref();
                    if wording.ends_with('.') && text[range.end..].starts_with('.') {
                        wording = &wording[..wording.len() - 1];
                    }
                    let start = out.len();
                    out.push_str(wording);
                    restored.push((start..out.len(), index));
                }
                None => {
                    let start = out.len();
                    out.push_str(&text[range.clone()]);
                    unresolved.push(start..out.len());
                }
            }
            at = range.end;
        }
        out.push_str(&text[at..]);
        RestoredText {
            text: out,
            restored,
            values: values.len(),
            unresolved,
        }
    }
}

/// A reply restored for reading in place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RestoredText {
    pub text: String,
    /// Each restored wording's span in `text`, with its identity index.
    pub restored: Vec<(Range<usize>, usize)>,
    /// Distinct groups restored ([`Restoration::values`]).
    pub values: usize,
    /// Unresolved alias-shaped tokens' spans in `text`, in order.
    pub unresolved: Vec<Range<usize>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub range: Range<usize>,
    /// Index into [`RestoreMap::names`]; `None` for an unresolved token.
    pub identity: Option<usize>,
}

/// Edits to apply in one batch, with counts for the summary.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Restoration {
    pub edits: Vec<(Range<usize>, String)>,
    /// The identity index each edit restores, in edit order.
    pub sources: Vec<usize>,
    /// Restored mentions.
    pub restored: usize,
    /// Distinct groups among them: a group's members restore one value.
    pub values: usize,
    pub unresolved: usize,
}

impl Restoration {
    /// Where each restored wording lands once the edits are applied, with the
    /// identity index it restores.
    pub fn restored_ranges(&self) -> Vec<(Range<usize>, usize)> {
        let mut delta = 0isize;
        self.edits
            .iter()
            .zip(&self.sources)
            .map(|((range, value), &source)| {
                let start = range.start.saturating_add_signed(delta);
                delta += value.len() as isize - range.len() as isize;
                (start..start + value.len(), source)
            })
            .collect()
    }
}

/// A name [`unmarked`] counts at `range` of a text: its whole wording, or a
/// lone word of it.
struct Leftover {
    range: Range<usize>,
    owner: usize,
    whole: bool,
}

/// A known wording a replaced occurrence covers in part, in a text as it
/// leaves: `alias` is that occurrence, `place` the whole wording.
struct PartlyCovered<'a> {
    owner: usize,
    wording: &'a str,
    alias: Range<usize>,
    place: Range<usize>,
}

/// Leaves the leftmost and longest of `found`, whole words all: a longer
/// match that is not a whole word must not hide a shorter one that is.
fn leftmost_longest<T>(found: &mut Vec<(Range<usize>, T)>) {
    found.sort_by_key(|(r, _)| (r.start, std::cmp::Reverse(r.end)));
    let mut last = 0;
    found.retain(|(range, _)| {
        let keep = range.start >= last;
        if keep {
            last = range.end;
        }
        keep
    });
}

/// What is looked for in a [`Reading`], each with its identity's index.
#[derive(Default)]
struct Patterns {
    texts: Vec<String>,
    owners: Vec<usize>,
    /// Web and email addresses, looked for in the source as written too: a
    /// reading may drop a mark that is their own ("…/page_").
    raw: Vec<(String, usize)>,
    /// They are whole wordings, which stand beside what the reading passes
    /// over too ([`Reading::stands`]).
    whole: bool,
}

impl Patterns {
    fn push(&mut self, text: String, owner: usize) {
        self.texts.push(text);
        self.owners.push(owner);
    }

    /// Where they stand as whole words, as ranges of `source`.
    fn found_in(&self, reading: &Reading, source: &str) -> Vec<(Range<usize>, usize)> {
        let mut found = Vec::new();
        if self.texts.is_empty() {
            return found;
        }
        if !self.raw.is_empty()
            && let Ok(raw) = aho_corasick::AhoCorasick::new(self.raw.iter().map(|(text, _)| text))
        {
            let read = reading.addresses(source);
            for text in std::iter::once(source).chain(read.map(|view| view.text.as_str())) {
                found.extend(
                    (raw.find_overlapping_iter(text))
                        .map(|m| (m.start()..m.end(), self.raw[m.pattern().as_usize()].1))
                        .filter_map(|(at, owner)| {
                            let found = match read {
                                Some(view) if text != source => view.source_range(at.clone()),
                                _ => at.clone(),
                            };
                            let beside = reading.aliases().beside(&found);
                            super::whole_beside(text, &at, &text[at.clone()], beside)
                                .then_some((found, owner))
                        }),
                );
            }
        }
        let words = aho_corasick::AhoCorasick::new(&self.texts).ok();
        for (part, text) in reading.parts() {
            let labels = (part == Part::Labels).then(|| {
                aho_corasick::AhoCorasick::new(self.texts.iter().map(|t| reading::as_label(t)))
            });
            let Some(matcher) = (match &labels {
                Some(labels) => labels.as_ref().ok(),
                None => words.as_ref(),
            }) else {
                continue;
            };
            found.extend(
                (matcher.find_overlapping_iter(text))
                    .map(|m| (m.start()..m.end(), self.owners[m.pattern().as_usize()]))
                    .filter(|(range, _)| reading.stands(source, part, range, !self.whole))
                    .map(|(range, owner)| (reading.source_range(part, range), owner))
                    .filter(|(range, _)| source.get(range.clone()).is_some_and(|t| !t.is_empty())),
            );
        }
        found
    }
}

/// Whether `text` is a category's bare token ("BANK").
fn bare_token(text: &str) -> bool {
    Category::ALL.iter().any(|c| c.token() == text)
}

/// A text with each replaced occurrence whose wording is known put back
/// (#1961), in pieces that say where each came from.
struct Rebuilt {
    text: String,
    pieces: Vec<Piece>,
}

/// A piece of a [`Rebuilt`] text: `at` there, `from` in the text as it
/// leaves; `replaced`: an occurrence put back, else text as written.
struct Piece {
    at: Range<usize>,
    from: Range<usize>,
    replaced: bool,
}

impl Rebuilt {
    fn of(text: &str, marks: &Marks<'_>) -> Self {
        let mut known: Vec<&(Range<usize>, &str)> = (marks.replaced.iter())
            .filter(|(range, original)| !original.is_empty() && text.get(range.clone()).is_some())
            .collect();
        known.sort_by_key(|(range, _)| range.start);
        let mut rebuilt = Self {
            text: String::new(),
            pieces: Vec::new(),
        };
        let mut last = 0;
        for (range, original) in known {
            if range.start < last {
                continue;
            }
            rebuilt.push(&text[last..range.start], last..range.start, false);
            rebuilt.push(original, range.clone(), true);
            last = range.end;
        }
        rebuilt.push(&text[last..], last..text.len(), false);
        rebuilt
    }

    fn push(&mut self, piece: &str, from: Range<usize>, replaced: bool) {
        if piece.is_empty() {
            return;
        }
        let at = self.text.len()..self.text.len() + piece.len();
        self.text.push_str(piece);
        self.pieces.push(Piece { at, from, replaced });
    }

    fn piece(&self, at: usize) -> Option<&Piece> {
        self.pieces.iter().find(|piece| piece.at.contains(&at))
    }

    /// Where `at` stands in the text as it leaves, when written there.
    fn in_text(&self, at: usize) -> Option<usize> {
        let piece = self.piece(at).filter(|piece| !piece.replaced)?;
        Some(piece.from.start + at - piece.at.start)
    }

    /// Where `span` stands in the text as it leaves.
    fn leaving(&self, span: &Range<usize>) -> Range<usize> {
        let at = |at: usize, end: bool| {
            let piece = (self.pieces.iter())
                .find(|p| p.at.contains(&at) || end && p.at.end == at && p.at.start < at);
            match piece {
                Some(piece) if piece.replaced && end => piece.from.end,
                Some(piece) if piece.replaced => piece.from.start,
                Some(piece) => piece.from.start + at - piece.at.start,
                None => 0,
            }
        };
        let last = (self.text[..span.end].char_indices().next_back()).map_or(0, |(i, _)| i);
        let end = match self.piece(last) {
            Some(piece) if piece.replaced => piece.from.end,
            _ => at(span.end, true),
        };
        at(span.start, false)..end
    }

    /// The span `wording` takes from `start`, as written or in capitals
    /// where the text is written, in any case where a wording was put back
    /// (its case is the table's).
    fn matches(&self, start: usize, wording: &str) -> Option<Range<usize>> {
        let rest = self.text.get(start..)?;
        let mut written = rest.char_indices();
        for want in wording.chars() {
            let (i, got) = written.next()?;
            let put_back = self.piece(start + i)?.replaced;
            let same = got == want
                || (!put_back && single_upper(want) == Some(got))
                || (put_back && got.to_lowercase().eq(want.to_lowercase()));
            if !same {
                return None;
            }
        }
        let end = written.next().map_or(self.text.len(), |(i, _)| start + i);
        Some(start..end)
    }
}

/// `c` in capitals, where that is one character.
fn single_upper(c: char) -> Option<char> {
    let mut upper = c.to_uppercase();
    let first = upper.next()?;
    upper.next().is_none().then_some(first)
}

/// Where `original` stands inside `wording`, in any case.
fn offsets(wording: &str, original: &str) -> Vec<usize> {
    let mut at: Vec<usize> = wording.match_indices(original).map(|(i, _)| i).collect();
    let (low, low_original) = (wording.to_lowercase(), original.to_lowercase());
    if low.len() == wording.len() && low_original.len() == original.len() {
        at.extend(low.match_indices(&low_original).map(|(i, _)| i));
    }
    at.sort_unstable();
    at.dedup();
    at.retain(|i| wording.is_char_boundary(*i));
    at
}

/// Whether `c` right beside an alias makes it part of a longer word: a
/// Latin letter, accented too, a digit of any script or `_`. A letter of
/// another script does not (#2082): Japanese and Chinese write no spaces,
/// Korean and Russian put endings right after a word. Nor does a hyphen.
fn continues_alias(c: char) -> bool {
    static LATIN: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    if c.is_ascii() {
        return c.is_ascii_alphanumeric() || c == '_';
    }
    let latin = LATIN.get_or_init(|| regex::Regex::new(r"\p{Latin}").expect("one script"));
    c.is_numeric() || latin.is_match(c.encode_utf8(&mut [0; 4]))
}
/// Whether a cut of a text beside `c` could make or change an alias: `c` is
/// part of one, or of the word that keeps it from being one.
pub fn part_of_alias(c: char) -> bool {
    c == '-' || continues_alias(c) || unicode_normalization::char::is_combining_mark(c)
}
/// What stands right before `at`: a combining mark is read by the letter it
/// stands on.
fn before(text: &str, at: usize) -> Option<char> {
    let mark = |c: &char| unicode_normalization::char::is_combining_mark(*c);
    text[..at].chars().rev().find(|c| !mark(c))
}
/// Whether an alias may start at `at`: one mdoc numbered right after a digit
/// too, which makes no other of it ("第3PERSON_1", #2082).
fn alias_start(text: &str, at: usize, numbered: bool) -> bool {
    !before(text, at).is_some_and(|c| continues_alias(c) && !(numbered && c.is_numeric()))
}
/// Whether `c` is a letter of a script whose words take no other script's
/// inside them, so a custom alias right after one is part of a word
/// ("ПромOKбанк"); a generated alias spells itself there ("замPERSON_1").
fn joins_custom(c: char) -> bool {
    static SCRIPTS: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let scripts =
        SCRIPTS.get_or_init(|| regex::Regex::new(r"[\p{Cyrillic}\p{Greek}]").expect("two scripts"));
    !c.is_ascii() && c.is_alphabetic() && scripts.is_match(c.encode_utf8(&mut [0; 4]))
}
/// Whether an alias may end at `at`: one mdoc numbered before a raised digit
/// too, a note's mark and no part of its number ("PERSON_1²"), and before
/// the next such alias, itself whole ("ORG_1PERSON_1", #2082).
fn alias_end(text: &str, at: usize, numbered: bool) -> bool {
    let mut after = &text[at..];
    // Far more than stand side by side: a text of nothing else stays quick.
    for _ in 0..16 {
        let next = after.chars().next();
        if !next.is_some_and(continues_alias) || numbered && next.is_some_and(view::note_marker) {
            return true;
        }
        match numbered_start(after).filter(|_| numbered) {
            Some(end) => after = &after[end..],
            None => return false,
        }
    }
    true
}
/// Where the token and number `text` starts with end, as a numbered alias
/// is written; `None` where it starts with none.
fn numbered_start(text: &str) -> Option<usize> {
    let number = (Category::ALL.iter())
        .find_map(|category| text.strip_prefix(category.token())?.strip_prefix('_'))?;
    let digits = number.bytes().take_while(u8::is_ascii_digit).count();
    (1..=9)
        .contains(&digits)
        .then_some(text.len() - number.len() + digits)
}
/// Whether the alias written at `range` stands there as one, no part of a
/// longer word.
pub fn alias_stands(text: &str, range: &Range<usize>) -> bool {
    let numbered = parse_alias(&text[range.clone()]).is_some();
    alias_start(text, range.start, numbered)
        && alias_end(text, range.end, numbered)
        && (numbered || !before(text, range.start).is_some_and(joins_custom))
}
/// Whether `range` is a token glued to a machine-readable zone's document
/// head, as a surname's alias stands there, a filler after it
/// ("P<RUSPERSON_1<<PERSON_2", #495).
fn zone_surname(text: &str, range: &Range<usize>) -> bool {
    crate::mrz::filler_at(text, range.end) && crate::mrz::head_before(text, range.start)
}
/// Whether a loose spelling (`Person 1`) at `range` stands apart from the
/// letters of every script, but for a Cyrillic ending: beside others it may
/// be a word and its counter ("Date 1月5日").
fn stands_apart(text: &str, range: &Range<usize>) -> bool {
    let (before, after) = (&text[..range.start], &text[range.end..]);
    !before
        .chars()
        .next_back()
        .is_some_and(char::is_alphanumeric)
        && (after.chars().next()).is_none_or(|c| !c.is_alphanumeric() || is_cyrillic(c))
}
/// Whether an alias right before `c` would read as another or as none: a
/// Latin letter, or a digit of any script, which an AI may write as ASCII.
/// Never a note's raised digit: a name with a footnote is ordinary text.
pub(crate) fn runs_into(c: char) -> bool {
    c.is_ascii_alphabetic() || c.is_numeric() && !crate::view::note_marker(c)
}
fn is_cyrillic(c: char) -> bool {
    matches!(c, '\u{0400}'..='\u{04FF}' | '\u{0500}'..='\u{052F}')
}
/// Each way `wording` reads as a prefix, `original`, then a suffix: where
/// `original` is empty, unknown, each split of it around a part of at
/// least one character.
fn around<'w>(wording: &'w str, original: &str) -> Vec<(&'w str, &'w str)> {
    if !original.is_empty() {
        return (wording.match_indices(original))
            .map(|(at, _)| (&wording[..at], &wording[at + original.len()..]))
            .collect();
    }
    let bounds: Vec<usize> = (wording.char_indices().map(|(at, _)| at))
        .chain([wording.len()])
        .collect();
    let mut splits = Vec::new();
    for (n, &start) in bounds.iter().enumerate() {
        for &end in &bounds[n + 1..] {
            splits.push((&wording[..start], &wording[end..]));
        }
    }
    splits
}

/// What a document marked in a text as it leaves: each replaced occurrence
/// (its range, holding an alias, and the wording it stands for), and each
/// Not a name mark, with an Unfiled document's Keeps (#1955, decision 11).
#[derive(Clone, Debug, Default)]
pub struct Marks<'a> {
    pub replaced: Vec<(Range<usize>, &'a str)>,
    pub excused: Vec<Range<usize>>,
}

/// Decision 11 of #1955: how many names of `names` `text` sends written
/// out that the user did not mark. A known wording, or a lone word of a
/// known person's wording, as written or in capitals, counts unless it
/// stands inside a replaced occurrence or one of `marks.excused`; a
/// wording a replaced occurrence covers only in part counts too (#2001).
/// What an alias spells hides nothing: only `marks` say where one stands
/// (#1958). Counted by name, as a document's own names and its Project's
/// list one person twice.
pub fn unmarked(text: &str, names: &RestoreMap, marks: &Marks<'_>) -> usize {
    let replaced: Vec<Range<usize>> = marks
        .replaced
        .iter()
        .map(|(range, _)| range.clone())
        .collect();
    let reading = Reading::with(text, &replaced);
    let places = names.leftover_places(&reading, text, &marks.excused, &replaced);
    let mut aliases = names.aliases_of(&places);
    aliases.extend(names.partly_replaced(&reading, text, marks));
    aliases.len()
}

/// One thing [`unmarked`] counts in `text`, the first of its kind, by
/// what lets the text leave (#1961).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WrittenOut {
    /// A known wording a replaced occurrence covers only in part (#2001),
    /// with that occurrence's range: Fix the words of it to cover the
    /// wording.
    PartlyHidden { wording: String, at: Range<usize> },
    /// A whole known wording written out where no mark stands: a review
    /// opened over the text proposes it.
    Whole { wording: String },
    /// A whole known wording an alias spells, alone or with the words beside
    /// it, where a review proposes nothing (#2016): another alias for that
    /// name.
    AsAlias { alias: String },
    /// A whole known wording around a word its Not a name or Keep excuses,
    /// which no review proposes over that mark.
    AroundMark { wording: String },
    /// `place`, as the text has it, holds a known name no alias can take
    /// the place of there: formatting inside it holds other text too, or it
    /// is a lone word in a footnote label or under formatting (#2024). Only
    /// a change of the text clears it.
    InText { wording: String, cause: InTextCause },
    /// A lone word of a known name, which no review proposes.
    Word { word: String },
}

/// Why no alias can take a known name's place ([`WrittenOut::InText`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InTextCause {
    /// Bold, a tag, an image or other formatting starts or ends inside it.
    Formatting,
    /// A link starts or ends inside it.
    Link,
    /// It is a word in a footnote label.
    FootnoteLabel,
    /// A letter or digit right after it would run on from the alias.
    RunsOn,
    /// Anything else: an alias could stand there, but none is proposed
    /// around a word the document marks Not a name, nor for a lone word:
    /// the user marks it by hand.
    Other,
}

/// What [`unmarked`] counts in `text`, as the step that clears it would
/// read it: a known wording hidden in part first, then a whole one clear
/// of the marks that excuse, then one only a change of the text clears, then
/// one an alias spells, then one around such a mark, then a lone word.
/// `None` where it counts nothing.
pub fn written_out(text: &str, names: &RestoreMap, marks: &Marks<'_>) -> Option<WrittenOut> {
    let replaced: Vec<Range<usize>> = (marks.replaced.iter()).map(|(r, _)| r.clone()).collect();
    let reading = Reading::with(text, &replaced);
    let in_text = |range: &Range<usize>| WrittenOut::InText {
        wording: reading.words(text, range),
        cause: reading.why_in_text(text, range),
    };
    let fits = |range: &Range<usize>| {
        let whole = reading.replaceable(text, range);
        whole.is_some_and(|whole| !super::runs_on(text, &whole))
    };
    let mut partly = names.partly_covered(&reading, text, marks);
    partly.sort_by_key(|part| part.alias.start);
    if let Some(part) = partly.into_iter().next() {
        if !fits(&part.place) {
            return Some(in_text(&part.place));
        }
        let wording = part.wording.to_string();
        return Some(WrittenOut::PartlyHidden {
            wording,
            at: part.alias,
        });
    }
    let mut places = names.leftover_places(&reading, text, &marks.excused, &replaced);
    places.sort_by_key(|place| place.range.start);
    let marked = |r: &Range<usize>| marks.excused.iter().any(|e| super::overlaps(e, r));
    let alias_of = |r: &Range<usize>| replaced.iter().find(|at| super::overlaps(at, r));
    let whole = || places.iter().filter(|place| place.whole).map(|p| &p.range);
    let clear = || whole().filter(|r| !marked(r) && alias_of(r).is_none());
    if let Some(range) = clear().find(|r| fits(r)) {
        let wording = text[range.clone()].to_string();
        return Some(WrittenOut::Whole { wording });
    }
    if let Some(range) = clear().next() {
        return Some(in_text(range));
    }
    if let Some(at) = whole().find_map(alias_of) {
        let alias = text[at.clone()].to_string();
        return Some(WrittenOut::AsAlias { alias });
    }
    // Written plainly, or only as an AI reads it.
    let as_written = |range: &Range<usize>| {
        let written = &text[range.clone()];
        written.chars().all(|c| c == ' ' || !c.is_whitespace())
            && reading::flow(written) == written
            && reading.label(text, range).is_none()
    };
    if let Some(range) = whole().next() {
        if !as_written(range) {
            return Some(in_text(range));
        }
        let wording = text[range.clone()].to_string();
        return Some(WrittenOut::AroundMark { wording });
    }
    let range = &places.first()?.range;
    if !as_written(range) || !fits(range) {
        return Some(in_text(range));
    }
    Some(WrittenOut::Word {
        word: text[range.clone()].to_string(),
    })
}

/// Whether `text` is, or holds, a spelling the reply matcher reads as a
/// generated alias (`PERSON_1`, `person 1`, `PERSON-1-led`).
fn holds_generated_alias(text: &str) -> bool {
    !generated_tokens(text, &|_| None).is_empty()
}

/// Each generated alias `text` holds in any spelling a reply reads as one
/// (`PERSON_7` for `person 7`).
pub fn aliases_in(text: &str) -> HashSet<String> {
    (alias_places(text).into_iter())
        .map(|(_, alias)| alias)
        .collect()
}

/// [`aliases_in`], each where it stands.
pub fn alias_places(text: &str) -> Vec<(Range<usize>, String)> {
    (generated_tokens(text, &|_| None).into_iter())
        .map(|(range, (category, number), _)| (range, format!("{}_{number}", category.token())))
        .collect()
}

/// Whether `alias` is, or holds, one only mdoc gives, in any spelling: a
/// generated alias, or a Personal document's (`SURNAME_P1`, ADR 0129), any
/// word and a `P` number.
pub fn reserved_alias(alias: &str) -> bool {
    let parts: Vec<&str> = (alias.split(['_', '-']))
        .filter(|part| !part.is_empty())
        .collect();
    let personal = |part: &str| {
        let number = part.strip_prefix(['P', 'p']).unwrap_or_default();
        !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
    };
    holds_generated_alias(alias) || parts.iter().skip(1).any(|part| personal(part))
}

/// Generated-alias candidates: a category token in any case, one separator
/// (`_`, `-`, space or no-break space) and up to nine digits. `strict` marks the
/// canonical look (uppercase, `_` or `-`) that is reported even when unknown;
/// only it is read right beside another script's letters.
/// Where a zone's document number stood, an identity document's alias is
/// glued to the check digit after it ("IDENTITY_18RUS…" is `IDENTITY_1`
/// then 8, #495), so a token there may leave digits after it: only one
/// whose `lookup` gives the value it restores (see [`zone_number_cut`]).
fn generated_tokens<'w>(
    text: &str,
    lookup: &dyn Fn(&(Category, u64)) -> Option<&'w str>,
) -> Vec<(Range<usize>, (Category, u64), bool)> {
    // Longest first, so REDACTED is not read as a shorter token.
    let mut categories = Category::ALL;
    categories.sort_by_key(|c| std::cmp::Reverse(c.token().len()));
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if !bytes[at].is_ascii_alphabetic() {
            at += 1;
            continue;
        }
        // Glued to the letters before it, a token is only a zone's surname
        // (checked once its end is known).
        let glued = !alias_start(text, at, true);
        if glued && !bytes[at].is_ascii_uppercase() {
            at += 1;
            continue;
        }
        let mut matched = None;
        for category in categories {
            let token = category.token();
            let Some(prefix) = text.get(at..at + token.len()) else {
                continue;
            };
            if !prefix.eq_ignore_ascii_case(token) {
                continue;
            }
            let rest = &text[at + token.len()..];
            let Some(separator) = rest.chars().next() else {
                continue;
            };
            if !matches!(separator, '_' | '-' | ' ' | '\u{a0}') {
                continue;
            }
            let digits_start = at + token.len() + separator.len_utf8();
            let digits = text[digits_start..]
                .bytes()
                .take_while(u8::is_ascii_digit)
                .count();
            let number = |end: usize| text[digits_start..end].parse().unwrap_or(u64::MAX);
            let strict = prefix == token && matches!(separator, '_' | '-');
            let reading = if category == Category::Identity {
                zone_number_reading(text, at, digits_start, digits, &|end| {
                    lookup(&(category, number(end)))
                })
            } else {
                ZoneReading::Plain
            };
            match reading {
                ZoneReading::Cut(end) => {
                    matched = Some((at..end, (category, number(end)), strict));
                    break;
                }
                ZoneReading::Leave => continue,
                ZoneReading::Plain => {}
            }
            let end = digits_start + digits;
            if digits == 0
                || digits > 9
                || !alias_end(text, end, true)
                || (glued || !strict && !stands_apart(text, &(at..end)))
                    && !zone_surname(text, &(at..end))
            {
                continue;
            }
            matched = Some((at..end, (category, number(end)), strict));
            break;
        }
        match matched {
            Some(token) => {
                at = token.0.end;
                found.push(token);
            }
            None => at += 1,
        }
    }
    found
}

/// How an identity document's alias reads where a zone's document number
/// stood (#495).
enum ZoneReading {
    /// It ends here, before its check digit.
    Cut(usize),
    /// It is read as anywhere else.
    Plain,
    /// It is left as it is: no reading is sure, and a visible alias is
    /// better than a wrong value.
    Leave,
}

/// How an identity document's alias at `at`, its `digits` digits from
/// `digits_start`, reads where a zone's document number stood (#495): the
/// check digit right after it may be a digit, or a letter OCR reads for one
/// ("IDENTITY_1ORUS…"), and on a TD1 card optional data may follow it in
/// digits too. A reading validates when the ICAO 9303 check digit of the
/// value it restores (`value`, by its end) is the character after it; a
/// filler after all the digits (a number shorter than nine, padded) makes
/// them a reading too, checked after the fillers.
///
/// On a passport's or a TD2 card's line, whose nationality fixes where the
/// check digit is, the longest cut that validates wins, else the longest
/// known one; padded, the whole run wins unless only a cut validates. On a
/// TD1 card a reading is taken only when it alone validates; where another
/// is known, the card's composite check digit must also hold for it, which
/// settles two that validate. A composite that fails (the first line it
/// restores is not of 30 characters, say) or cannot be read (the second
/// line is not of 30 characters) vetoes it then. Else the alias is left as
/// it is.
fn zone_number_reading<'w>(
    text: &str,
    at: usize,
    digits_start: usize,
    digits: usize,
    value: &dyn Fn(usize) -> Option<&'w str>,
) -> ZoneReading {
    use crate::mrz::{NumberLine, card_composite, check_digit, ocr_digit};
    if digits == 0 {
        return ZoneReading::Plain;
    }
    let full = digits_start + digits;
    let padded = digits <= 9 && crate::mrz::filler_at(text, full);
    let lettered = digits <= 9 && text[full..].starts_with(['O', 'I', 'S', 'B', 'l']);
    let checks = |value: &str, at: usize| {
        check_digit(value)
            .is_some_and(|check| text[at..].chars().next().map(ocr_digit) == Some(check))
    };
    let ends = (1..digits.min(10))
        .map(|n| digits_start + n)
        .chain(lettered.then_some(full));
    let mut cuts: Vec<(usize, NumberLine, &str)> = ends
        .filter_map(|end| {
            let line = crate::mrz::number_line_at(text, &(at..end))?;
            Some((end, line, value(end)?))
        })
        .collect();
    cuts.reverse();
    let Some(&(_, line, _)) = cuts.first() else {
        return ZoneReading::Plain;
    };
    let settled: Vec<_> = cuts
        .iter()
        .filter(|(end, _, value)| checks(value, *end))
        .collect();
    let whole_value = value(full).filter(|_| padded);
    let whole =
        whole_value.is_some_and(|value| checks(value, crate::mrz::after_fillers(text, full)));
    if line == NumberLine::Passport {
        let cut = if padded {
            settled.first().copied().filter(|_| !whole)
        } else {
            settled.first().copied().or(cuts.first())
        };
        return cut.map_or(ZoneReading::Plain, |(end, _, _)| ZoneReading::Cut(*end));
    }
    // Each reading that validates, by its end (none for the whole run), with
    // the card's composite check digit for it.
    let mut readings: Vec<(Option<usize>, Option<bool>)> = settled
        .iter()
        .map(|(end, _, value)| (Some(*end), card_composite(text, &(at..*end), value)))
        .chain(
            whole_value
                .filter(|_| whole)
                .map(|value| (None, card_composite(text, &(at..full), value))),
        )
        .collect();
    // Where another alias is known, a reading needs the composite check
    // digit to hold: one that fails, or cannot be read, vetoes it.
    if cuts.len() + usize::from(whole_value.is_some()) > 1 {
        readings.retain(|(_, composite)| *composite == Some(true));
    }
    match readings.as_slice() {
        [(Some(end), _)] => ZoneReading::Cut(*end),
        [(None, _)] => ZoneReading::Plain,
        _ => ZoneReading::Leave,
    }
}

/// An identity as [`Review::names_here`] gives it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Here {
    /// Its name's id ([`super::Identity::key`]).
    pub(crate) id: String,
    pub(crate) alias: String,
    pub(crate) custom: bool,
    /// Its earlier aliases its text still holds.
    pub(crate) previous: Vec<String>,
    pub(crate) category: Category,
    /// The primary wording first.
    pub(crate) originals: Vec<Arc<str>>,
}

impl Review {
    /// Each identity this document still replaces or proposes, by its id
    /// here, with the aliases its text holds and its wordings, the
    /// primary first: what its merge hints compare and a merge retires.
    pub(crate) fn names_here(&self) -> Vec<(u64, Here)> {
        #[derive(Default)]
        struct Entry {
            aliases: Vec<String>,
            originals: Vec<Arc<str>>,
        }
        fn push<T: PartialEq>(list: &mut Vec<T>, value: T) {
            if !list.contains(&value) {
                list.push(value);
            }
        }
        let active: HashSet<u64> = self.active_identities().into_iter().collect();
        // What its table forgot restores nothing (Decision 16), here or
        // elsewhere, before or after a follow or an Undo: no occurrence
        // or wording of a forgotten name, no forgotten name and none of
        // their aliases as an earlier one (#1696).
        let door = self.names.names.as_ref();
        let forgotten = |key: &str| door.name(key).is_some_and(|name| name.forgotten);
        let of_forgotten = |variant: u64| {
            (self.own_identity(variant))
                .and_then(|id| self.identity(id))
                .is_some_and(|own| forgotten(&own.key))
        };
        let retired: HashSet<String> = (door.names().into_iter())
            .filter(|name| name.forgotten)
            .flat_map(|name| std::iter::once(name.alias).chain(name.earlier))
            .collect();
        let mut entries: BTreeMap<u64, Entry> = BTreeMap::new();
        for applied in self.applied() {
            if applied.step.identity == 0
                || (applied.step.name.as_ref()).is_some_and(|name| forgotten(&name.name))
            {
                continue;
            }
            let entry = entries.entry(applied.step.identity).or_default();
            push(&mut entry.aliases, applied.step.after.to_string());
            push(&mut entry.originals, applied.step.original_shared().clone());
        }
        for variant in self.variants() {
            if variant.kept || self.silenced(variant) || of_forgotten(variant.id) {
                continue;
            }
            if let Some(id) = self
                .variant_identity(variant.id)
                .filter(|id| active.contains(id))
            {
                push(
                    &mut entries.entry(id).or_default().originals,
                    variant.original.clone(),
                );
            }
        }
        // A homonym's explicitly assigned occurrence can outlive its group's
        // default identity, e.g. when that identity was forgotten from a Project.
        for candidate in self.candidates() {
            if let Some(id) = self.occurrence_identity(candidate.variant, &candidate.range)
                && active.contains(&id)
                && let Some(variant) = self.variant(candidate.variant)
                && !of_forgotten(variant.id)
            {
                push(
                    &mut entries.entry(id).or_default().originals,
                    variant.original.clone(),
                );
            }
        }
        entries
            .into_iter()
            .filter_map(|(id, mut entry)| {
                let identity = self.identity(id)?;
                if entry.originals.is_empty()
                    || (!identity.key.is_empty() && forgotten(&identity.key))
                {
                    return None;
                }
                // The primary wording is the fullest form: most characters
                // as read (a word split by a line-end hyphen counts whole),
                // then one with no such hyphen, then the saved or merge
                // target's primary, then first seen. The pin only breaks
                // ties, so a longer wording linked later still becomes
                // primary; "Верес-\nтова Дарья Ильинична" never restores
                // over "Дарья Ильинична Верестова" (#388). Emphasis gaps and
                // ordinal tags count as read too, so "Pellam* *Industries
                // Inc" ties with "Pellam Industries Inc" and the plain one
                // wins: a reopened document restores no stray markers (#552).
                // A letter and its combining marks count as one, as NFC
                // writes them, and on a tie the composed wording wins, so
                // "Jose\u{301} García" restores as "José García" (#418).
                let read = |o: &str| {
                    use unicode_normalization::UnicodeNormalization;
                    crate::view::unwrapped(&crate::view::wording(o))
                        .nfc()
                        .count()
                };
                // Its group's words in the table's order, then any it lacks.
                let names: Vec<_> = (self.group_keys(id).iter())
                    .filter_map(|key| door.name(key))
                    .collect();
                let here = |wording: &str| entry.originals.iter().position(|o| **o == *wording);
                let held = (names.iter().enumerate()).flat_map(|(at, name)| {
                    (name.wordings.iter()).filter_map(move |(id, wording)| {
                        let own = crate::names::Held::own(name.held(id));
                        Some((own, at == 0, wording.as_ref(), here(wording)?))
                    })
                });
                let others = (entry.originals.iter().enumerate())
                    .filter(|(_, o)| !names.iter().any(|name| name.holding(o).is_some()))
                    .map(|(at, o)| (false, false, o.as_ref(), at));
                let primary = crate::names::primary_of(held.chain(others)).unwrap_or(0);
                entry.originals.swap(0, primary);
                let wording = entry.originals.remove(0);
                entry.originals.sort_by_key(|o| std::cmp::Reverse(read(o)));
                entry.originals.insert(0, wording);
                let mut seen = HashSet::new();
                entry.originals.retain(|o| seen.insert(o.clone()));
                for alias in self.earlier_aliases(id) {
                    push(&mut entry.aliases, alias);
                }
                entry
                    .aliases
                    .retain(|a| *a != identity.alias && !retired.contains(a));
                Some((
                    id,
                    Here {
                        id: identity.key.clone(),
                        alias: identity.alias.clone(),
                        custom: identity.custom_alias,
                        previous: entry.aliases,
                        category: identity.category,
                        originals: entry.originals,
                    },
                ))
            })
            .collect()
    }
    /// Propose the wordings of `names`, names its door holds, that this
    /// review lacks: each a known wording with its name's alias, or a mark
    /// put back. Returns the ids of the identities they take here, in the
    /// order of `names`, and how many wordings it proposed. One its door
    /// refuses (`NameError::Gone` for a document moved away) is none
    /// (#1718's review, finding 2).
    pub(crate) fn seed_proposing(
        &mut self,
        names: &[crate::names::NameView],
        source: &str,
    ) -> (Vec<u64>, usize) {
        self.revision.advance();
        let mut ids = Vec::with_capacity(names.len());
        let mut proposed = 0;
        // A wording two of them hold names neither: it is proposed as its
        // own identity, for the user to link.
        let shared = |original: &Arc<str>| {
            (names.iter())
                .filter(|name| name.wordings.iter().any(|(_, w)| w == original))
                .nth(1)
                .is_some()
        };
        let mut refused: HashSet<Arc<str>> = HashSet::new();
        for name in names {
            // An identity this review has by its id already takes the
            // wordings: one id is one identity.
            let known = self.identity_by_key(&name.id);
            let id = match known {
                Some(id) => id,
                None => {
                    self.next_id += 1;
                    let id = self.next_id;
                    let identity = super::Identity {
                        id,
                        key: name.id.clone(),
                        alias: name.alias.clone(),
                        category: name.category,
                        owner: None,
                        custom_alias: name.custom,
                    };
                    let door = self.names.names.clone();
                    self.identities.add(identity, door.as_ref());
                    id
                }
            };
            ids.push(id);
            for (_, original) in &name.wordings {
                if let Some(group) = (self.candidates.by_original(original))
                    .filter(|group| self.cancelled_mark(*group))
                {
                    // Linked to a name it holds: its door has the name.
                    let Ok(mark) = self.set_aside_mark(group, name.category, Some(id)) else {
                        continue;
                    };
                    self.put_back_mark(mark);
                    proposed += 1;
                    if let Some(variant) = self.candidates.variant_mut(group) {
                        variant.detected = false;
                    }
                    continue;
                }
                if self.candidates.by_original(original).is_some() {
                    continue;
                }
                // One its door refuses a name is not proposed, nor asked
                // again for its next holder (#1645, item 7; #1662's
                // review, finding 3).
                let id = match shared(original) {
                    true if refused.contains(original) => continue,
                    true => match self.named_identity_for(name.category, original) {
                        Ok(id) => id,
                        Err(_) => {
                            refused.insert(original.clone());
                            continue;
                        }
                    },
                    false => id,
                };
                // One its door refuses to hold here (`Gone` for a document
                // moved away) is not proposed (Codex on #1723).
                if self.hold_wording(id, original, How::Found).is_err() {
                    continue;
                }
                self.next_id += 1;
                self.candidates.push(super::Variant {
                    id: self.next_id,
                    original: original.clone(),
                    identity: id,
                    category: name.category,
                    replacement: name.alias.clone(),
                    mentions: Vec::new(),
                    source_variant: None,
                    kept: false,
                    keep_default: false,
                    priority: 0,
                    detected: false,
                    recognizer: None,
                    mid_sentence: false,
                    cues: None,
                    managed: false,
                    own: None,
                    surname: false,
                });
                self.remember_normalized(original, name.category, id);
                proposed += 1;
            }
        }
        self.follow_links();
        self.refresh(source);
        (ids, proposed)
    }
}

/// A title or wording as [`RestoreMap::mask_title`] compares them: each
/// character lower-cased (beyond ASCII too) and stripped of its accents,
/// invisible characters (zero-width, soft hyphen, direction marks) gone,
/// and spaces and the marks `_`, `-`, `.` gone too but remembered as a
/// break before the next character.
struct Folded {
    chars: Vec<char>,
    /// The bytes of the read text each folded character came from.
    spans: Vec<Range<usize>>,
    /// A break (space or mark) stood before this character.
    apart: Vec<bool>,
}

impl Folded {
    fn of(text: &str) -> Self {
        let mut folded = Folded {
            chars: Vec::new(),
            spans: Vec::new(),
            apart: Vec::new(),
        };
        let mut apart = false;
        for (at, c) in text.char_indices() {
            if view::invisible(c) {
                continue;
            }
            if c.is_whitespace() || matches!(c, '_' | '-' | '.' | '\u{2010}'..='\u{2015}') {
                apart = !folded.chars.is_empty();
                continue;
            }
            let span = at..at + c.len_utf8();
            for lower in c.to_lowercase() {
                unicode_normalization::char::decompose_canonical(lower, |base| {
                    if unicode_normalization::char::is_combining_mark(base) {
                        return;
                    }
                    folded.chars.push(base);
                    folded.spans.push(span.clone());
                    folded.apart.push(std::mem::take(&mut apart));
                });
            }
        }
        folded
    }

    /// `pattern` read from folded character `at`, as the bytes of the read
    /// text it covers: a break there may stand only where the pattern has
    /// one, and the pattern's own breaks may be closed up.
    fn find_at(&self, at: usize, pattern: &Folded) -> Option<Range<usize>> {
        let end = at + pattern.chars.len();
        if end > self.chars.len() || self.chars[at..end] != pattern.chars[..] {
            return None;
        }
        let breaks = (1..pattern.chars.len()).all(|k| !self.apart[at + k] || pattern.apart[k]);
        breaks.then(|| self.spans[at].start..self.spans[end - 1].end)
    }
}

#[cfg(test)]
#[path = "restore_tests.rs"]
pub(crate) mod tests;
