//! Restoring originals into text returned by an external AI. The
//! AI often reshapes placeholders, so generated aliases match leniently; an
//! alias-shaped token that matches nothing is reported, never guessed.
use super::{Category, Review};
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

/// Where a reply's aliases came from (#1781): what the documents of the
/// table it restores from handed out, as read there now. The default
/// knows nothing: every alias names its holder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Origin {
    /// Each alias handed out, with the one name every handoff read it as;
    /// `None` where they disagree or it names no one there now.
    pub handed: HashMap<String, Option<crate::names::NameId>>,
    /// It could not be read: no alias a stored binding does not hold
    /// names anyone.
    pub unread: bool,
}

impl Origin {
    /// What a reader that could not read the origin uses.
    pub fn unread() -> Self {
        Self {
            unread: true,
            ..Self::default()
        }
    }
}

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

/// Each identity's group's primary wording (names-replies.md, Restoring):
/// the fullest wording of the name it shows as, the one it is merged
/// into, followed to the end; when that name has none, the
/// fullest over the names merged into it. Fullest by
/// [`crate::view::wording_rank`], then the lowest number. With each
/// identity's group, the index of the name it shows as.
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
    let fullest = |originals: &mut dyn Iterator<Item = &Arc<str>>| {
        (originals.enumerate())
            .max_by_key(|(i, o)| (crate::view::wording_rank(o), std::cmp::Reverse(*i)))
            .map(|(_, o)| o.clone())
    };
    let primaries = (0..identities.len())
        .map(|index| {
            let root = roots[index];
            fullest(&mut identities[root].originals.iter()).or_else(|| {
                let mut members = (0..identities.len())
                    .filter(|&m| m != root && roots[m] == root)
                    .flat_map(|m| identities[m].originals.iter());
                fullest(&mut members)
            })
        })
        .collect();
    (roots, primaries)
}

/// The leftmost and longest of `found`, non-overlapping, in order.
/// `text` with each character (extended grapheme cluster) in NFC and
/// each format character `format` (nothing: it joins; a space: it parts),
/// and where each character starts there and in `text`, the end last;
/// `None` when it reads the same.
fn composed(text: &str, format: &str) -> Option<(String, Vec<(usize, usize)>)> {
    use super::view::format_character;
    use unicode_normalization::{IsNormalized, UnicodeNormalization, is_nfc_quick};
    use unicode_segmentation::UnicodeSegmentation;
    if is_nfc_quick(text.chars()) == IsNormalized::Yes && !text.contains(format_character) {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut starts = Vec::new();
    for (at, character) in text.grapheme_indices(true) {
        starts.push((out.len(), at));
        for c in character.nfc() {
            match format_character(c) {
                true => out.push_str(format),
                false => out.push(c),
            }
        }
    }
    starts.push((out.len(), text.len()));
    (out != text).then_some((out, starts))
}

fn leftmost_longest(mut found: Vec<(Range<usize>, usize)>) -> Vec<(Range<usize>, usize)> {
    found.sort_by_key(|(r, _)| (r.start, std::cmp::Reverse(r.end)));
    let mut last = 0;
    found.retain(|(range, _)| {
        let keep = range.start >= last;
        if keep {
            last = range.end;
        }
        keep
    });
    found
}

/// Alias lookup for one source document's identities.
#[derive(Clone, Debug, Default)]
pub struct RestoreMap {
    identities: Vec<RestoreName>,
    /// Each name's earlier aliases, which name it too.
    earlier: Vec<Vec<String>>,
    /// Each name's merge link, as it was built.
    merged_into: Vec<Option<String>>,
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
    let worded: HashSet<&str> = (names.iter())
        .filter(|name| !name.wordings.is_empty())
        .map(root)
        .collect();
    let mut kept: HashSet<&str> = (names.iter())
        .filter(|name| !name.forgotten && worded.contains(root(name)))
        .map(|name| name.id.as_str())
        .collect();
    for name in names.iter().filter(|name| !name.wordings.is_empty()) {
        kept.insert(&name.id);
        let mut at = name.merged_into.as_deref();
        while let Some(id) = at.filter(|id| kept.insert(id)) {
            at = (names.iter().find(|other| other.id == id))
                .and_then(|other| other.merged_into.as_deref());
        }
    }
    (names.iter())
        .filter(|name| kept.contains(name.id.as_str()))
        .map(|name| Entry {
            name: RestoreName {
                id: name.id.clone(),
                alias: name.alias.clone(),
                category: name.category,
                custom: name.custom,
                originals: (name.wordings.iter()).map(|(_, w)| w.clone()).collect(),
            },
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

/// The primary wording of the group name `id` shows in, as a token of it
/// restores to: what an occurrence of a wording a narrowing erased
/// restores to (#1717).
pub(crate) fn group_primary(names: &[crate::names::NameView], id: &str) -> Option<Arc<str>> {
    let entries = entries_of(names);
    let (_, primaries) = group_primaries(&entries);
    let at = entries.iter().position(|entry| entry.name.id == id)?;
    primaries[at].clone()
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
            earlier: Vec::new(),
            merged_into: None,
        }));
        Self::build(entries, retired_of(&restorable.names))
    }
    /// The map of a table's names, as its door gives them: a token
    /// restores to the primary wording of the group its name shows in,
    /// the shown name's fullest or else its members'; a token of a
    /// forgotten name stays as written (names-replies.md, Restoring).
    pub fn from_names(names: Vec<crate::names::NameView>) -> Self {
        Self::build(entries_of(&names), retired_of(&names))
    }
    /// The alias tokens of `text`, a reply, read over every alias of
    /// `names`, current and earlier, forgotten names' included
    /// ([`read_spellings`]): each token's range and the id of the name
    /// holding its alias, `None` for one naming none. `kept` is what a
    /// stored reply binds, each alias as written and the id it names: a
    /// token of one takes that id, so after a move it keeps the
    /// translated one whatever `names` give its alias now, also a spelling
    /// they no longer hold, and stands where it is written, before a
    /// longer alias over it. Only an alias new to the reply is read from
    /// `names` (names-replies.md, Changing a reply; #1527 Decision 59).
    fn read_reply(
        names: &[crate::names::NameView],
        text: &str,
        kept: &HashMap<&str, &str>,
    ) -> Vec<(Range<usize>, Option<crate::names::NameId>)> {
        let map = Self::build(entries_of(names), retired_of(names));
        let at: HashMap<&str, usize> = (map.identities.iter().enumerate())
            .map(|(index, identity)| (identity.id.as_str(), index))
            .collect();
        let wording = |id: &str, alias: &str| {
            (at.get(id)).map_or_else(|| Arc::from(alias), |&index| map.wordings[index].clone())
        };
        let mut spelled: Vec<(&str, &str)> = (kept.iter()).map(|(a, id)| (*a, *id)).collect();
        spelled.sort_unstable();
        let spelled: Vec<(&str, Spelling<'_>)> = (spelled.into_iter())
            .map(|(alias, id)| {
                let category = (names.iter().find(|name| name.id == id))
                    .map_or(Category::Person, |name| name.category);
                let spelling = Spelling {
                    alias,
                    category,
                    custom: true,
                    wording: wording(id, alias),
                };
                (id, spelling)
            })
            .collect();
        let current = (names.iter()).map(|name| (name, name.alias.as_str(), name.custom));
        let earlier = (names.iter())
            .flat_map(|name| (name.earlier.iter()).map(move |alias| (name, alias.as_str(), false)));
        let held = (current.chain(earlier)).map(|(name, alias, custom)| {
            let spelling = Spelling {
                alias,
                category: name.category,
                custom,
                wording: wording(&name.id, alias),
            };
            (name.id.as_str(), spelling)
        });
        let read = |entries: &[(&str, Spelling<'_>)]| {
            let spellings: Vec<Spelling<'_>> = (entries.iter())
                .map(|(_, spelling)| spelling.clone())
                .collect();
            (read_spellings(text, &spellings).into_iter())
                .map(|(range, read)| (range, read.map(|k| entries[k].0.to_owned())))
                .collect::<Vec<_>>()
        };
        let written = |range: &Range<usize>| text.get(range.clone()).and_then(|t| kept.get(t));
        // A spelling it binds is a token where it stands, before a longer
        // alias over it (#1589 lane 1, finding 1).
        let bound: Vec<_> = (read(&spelled).into_iter())
            .filter(|(range, _)| written(range).is_some())
            .collect();
        let all: Vec<_> = spelled.into_iter().chain(held).collect();
        let free = (read(&all).into_iter()).filter(|(range, _)| {
            !(bound.iter()).any(|(b, _)| b.start < range.end && range.start < b.end)
        });
        let mut tokens: Vec<_> = bound.iter().cloned().chain(free).collect();
        tokens.sort_by_key(|(range, _)| range.start);
        (tokens.into_iter())
            .map(|(range, name)| match written(&range) {
                Some(id) => (range, Some(id.to_string())),
                None => (range, name),
            })
            .collect()
    }
    /// What a stored reply binds, for [`Self::read_reply_from`]'s `kept`:
    /// each token of `markdown` as written, with the id it names, `None`
    /// where it names no one; one that names someone wins.
    pub fn kept<'a>(
        markdown: &'a str,
        tokens: impl IntoIterator<Item = (Range<usize>, Option<&'a str>)>,
    ) -> HashMap<&'a str, Option<&'a str>> {
        let mut kept: HashMap<&str, Option<&str>> = HashMap::new();
        for (range, id) in tokens {
            if let Some(written) = markdown.get(range) {
                let entry = kept.entry(written).or_insert(id);
                if entry.is_none() {
                    *entry = id;
                }
            }
        }
        kept
    }
    /// [`Self::read_reply`] of a reply to text its owner's documents
    /// handed out (#1781; docs/specs/names-replies.md, Where an alias came
    /// from). Read with `kept` alone first, so a stored binding stands
    /// where it is written whatever was handed out over it; then a token
    /// `kept` does not bind names what `origin` read its alias as, a loose
    /// spelling of a generated alias by that alias, else its holder; with
    /// `origin` unread, no one. Before that, another spelling of a
    /// generated alias `kept` binds takes its id, when every spelling of
    /// it `kept` binds names one (#1804: one alias, one name in a reply).
    /// Both sides are grouped by [`alias_key`]: a spelling a name holds as
    /// written is its own alias.
    pub fn read_reply_from(
        names: &[crate::names::NameView],
        text: &str,
        kept: &HashMap<&str, Option<&str>>,
        origin: &Origin,
    ) -> Vec<(Range<usize>, Option<crate::names::NameId>)> {
        // The name `id` shows as: links followed, a forgotten name itself.
        let shown = |id: &str| -> String {
            let mut at = id.to_string();
            for _ in 0..names.len() {
                let Some(name) = names.iter().find(|name| name.id == at) else {
                    break;
                };
                match (&name.merged_into, name.forgotten) {
                    (Some(next), false) => at = next.clone(),
                    _ => break,
                }
            }
            at
        };
        let holder = |alias: &str| {
            (names.iter())
                .find(|name| name.alias == alias || name.earlier.iter().any(|held| held == alias))
                .map(|name| name.id.as_str())
        };
        // A kept alias another name holds now, which the document's
        // handoffs read as someone else (a move gave it away), binds no
        // more (#1826).
        let stale = |written: &str, id: &str| {
            let key = alias_key(names, written);
            let other = |alias: &str| {
                (origin.handed.get(alias))
                    .is_some_and(|handed| handed.as_deref().map(shown) != Some(shown(id)))
            };
            (other(written) || other(&key))
                && (holder(&key).or_else(|| holder(written)))
                    .is_some_and(|at| shown(at) != shown(id))
        };
        // What the stored reply reads as no one stays so until Who is: an
        // alias it holds is never new to it.
        let none: HashSet<&str> = (kept.iter())
            .filter(|(written, id)| id.is_none_or(|id| stale(written, id)))
            .map(|(written, _)| *written)
            .collect();
        let none_keys: HashSet<String> = none
            .iter()
            .map(|written| alias_key(names, written))
            .collect();
        let bound: HashMap<&str, &str> = (kept.iter())
            .filter_map(|(written, id)| Some((*written, (*id)?)))
            .collect();
        let kept: HashMap<&str, &str> = (bound.iter())
            .filter(|(written, _)| !none.contains(*written))
            .map(|(written, id)| (*written, *id))
            .collect();
        let kept = &kept;
        // Kept spellings of generated aliases, by alias: one a name holds
        // as written is its own alias, never a spelling of another. One
        // that binds no more still counts as a name it binds, so it binds
        // no other spelling and leaves none to another name (#1804).
        let mut spelled: HashMap<String, Option<&str>> = HashMap::new();
        for (written, id) in &bound {
            if let Some(alias) = generated_key(names, written) {
                let id = (!none.contains(written)).then_some(*id);
                let agreed = spelled.entry(alias).or_insert(id);
                if *agreed != id {
                    *agreed = None;
                }
            }
        }
        // Read with every stored spelling, those that name no one too, so
        // they tokenize as they did; those are cleared below.
        let spellings: HashMap<&str, &str> = (kept.iter().map(|(written, id)| (*written, *id)))
            .chain(
                none.iter()
                    .map(|written| (*written, bound.get(written).copied().unwrap_or(""))),
            )
            .collect();
        (Self::read_reply(names, text, &spellings).into_iter())
            .map(|(range, name)| {
                let written = text.get(range.clone()).unwrap_or_default();
                if none.contains(written) {
                    return (range, None);
                }
                if kept.contains_key(written) {
                    return (range, name);
                }
                let bound = (generated_key(names, written))
                    .and_then(|alias| spelled.get(&alias).copied().flatten());
                if let Some(id) = bound {
                    return (range, Some(id.to_string()));
                }
                if none_keys.contains(&alias_key(names, written)) {
                    return (range, None);
                }
                if origin.unread {
                    return (range, None);
                }
                // Its handoffs by the alias it is (`alias_key`): a spelling
                // of a generated alias reads as that alias's. A custom one
                // held as written that the matcher also reads as a
                // generated alias is either where that alias went out for
                // someone else than it reads: no one (#1810).
                let key = alias_key(names, written);
                let handed = (origin.handed.get(written)).or_else(|| origin.handed.get(&key));
                let read = handed.cloned().unwrap_or(name);
                let spelled = (key == written).then(|| matched_alias(written)).flatten();
                let other = (spelled.filter(|alias| alias != written))
                    .and_then(|alias| origin.handed.get(&alias))
                    .is_some_and(|handed| *handed != read);
                (range, if other { None } else { read })
            })
            .collect()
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
        let merged_into = entries.into_iter().map(|e| e.merged_into).collect();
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
            earlier,
            merged_into,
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
    /// The aliases of names in `text` as written: tokens naming an
    /// identity, spelled as its alias now or before, in source order. Not
    /// a loose spelling ("CASE 1" of CASE_1), nor text shaped like an
    /// alias that names nobody.
    pub fn aliases(&self, text: &str) -> Vec<Token> {
        let mut tokens = self.tokens(text);
        tokens.retain(|token| {
            (token.identity).is_some_and(|index| self.written_as(index, &text[token.range.clone()]))
        });
        tokens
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
                if ((word_start(text, start) || zone_surname(text, &range))
                    && word_end(text, range.end))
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
    /// `text` with its identity's alias (exact wording, whole words, longest
    /// first). Returns the text and how many names were replaced. Names this
    /// map doesn't know stay as they are; no detection runs.
    pub fn pseudonymize(&self, text: &str) -> (String, usize) {
        let found = self.originals_in(text);
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for (range, owner) in &found {
            out.push_str(&text[last..range.start]);
            out.push_str(&self.identities[self.shown[*owner]].alias);
            last = range.end;
        }
        out.push_str(&text[last..]);
        (out, found.len())
    }
    /// How many names of this map still appear in `text`: by an original
    /// wording (exact, whole words), or by a lone word of a multi-word
    /// person original ("Марина" of "Марина Сергеевна"): names a
    /// pseudonymized text did not replace. Counted by alias, as
    /// a document's mapping and its Project's list one person twice. Text and
    /// originals are read as detection reads them (`view`): "Ann&#97;
    /// Petrova" is "Anna Petrova".
    pub fn known_names(&self, text: &str) -> usize {
        self.known_names_outside(text, &[])
    }
    /// [`Self::known_names`], but a name found wholly inside one of
    /// `excused`, ranges of `text`, is not counted: inside a Not a name
    /// mention (no alias) any name, inside a Keep (the alias its name shows
    /// as) only that name; an empty alias, a Keep of no name, excuses none
    /// but is read against as the others are. Every name is found in the whole text, overlaps
    /// included, before any is excused, so one reaching past an excused
    /// range or another name inside it still counts: a Keep of "New York"
    /// excuses neither "New York University" nor "York University".
    ///
    /// The text with each excused range blanked is read too, as a boundary
    /// there, and, where a format character stands (a zero-width space, a
    /// soft hyphen), the text with each one a space, both ways: read as
    /// detection reads it a format character joins its neighbours, read so
    /// it parts them. A name any of those reads finds counts.
    ///
    /// Against an excused range no boundary is trusted: a name, or a word
    /// of a person's, whose letters and digits stand in a row there
    /// (`near_excused`), whatever joins or parts them, counts unless the
    /// range excuses it.
    pub fn known_names_outside(
        &self,
        text: &str,
        excused: &[(Range<usize>, Option<String>)],
    ) -> usize {
        self.known_aliases_outside(text, excused).len()
    }
    /// The aliases of the names [`Self::known_names_outside`] counts.
    pub fn known_aliases_outside(
        &self,
        text: &str,
        excused: &[(Range<usize>, Option<String>)],
    ) -> HashSet<String> {
        // Same lengths, so `excused` stands where it did.
        let spaced = text.contains(super::view::format_character).then(|| {
            text.chars()
                .map(|c| {
                    if super::view::format_character(c) {
                        " ".repeat(c.len_utf8())
                    } else {
                        c.to_string()
                    }
                })
                .collect::<String>()
        });
        let mut found = HashSet::new();
        for text in std::iter::once(text).chain(spaced.as_deref()) {
            found.extend(self.leftovers_outside(text, excused));
            if !excused.is_empty() {
                let mut blanked = text.to_owned();
                for (range, _) in excused {
                    if let Some(blank) = blanked.get(range.clone()).map(|b| " ".repeat(b.len())) {
                        blanked.replace_range(range.clone(), &blank);
                    }
                }
                found.extend(self.leftovers_outside(&blanked, &[]));
            }
        }
        found.extend(self.near_excused(text, excused));
        found
    }
    /// The names whose letters and digits, folded (NFC, lowercase), stand
    /// in a row in `text` as detection reads it, touching or overlapping
    /// one of `excused`: by alias, as `leftovers` counts them.
    ///
    /// Spaces, punctuation, markup, entities, notes and format characters
    /// inside it part nothing, but a name starts and ends as a word does:
    /// at a separator, the text's edge, or a boundary detection's read lost
    /// (a note, a format character, a tag), never inside a word ("bob" in
    /// "Bob objected", "ann" in "announced"). Wholly beside an excused
    /// range, it counts only at such a lost boundary: the other reads find
    /// the rest.
    ///
    /// Not counted: a name one range that excuses it holds whole, all its
    /// letters (two Not a name marks never excuse one together), and one
    /// wholly inside an alias of a name.
    fn near_excused(
        &self,
        text: &str,
        excused: &[(Range<usize>, Option<String>)],
    ) -> HashSet<String> {
        if excused.is_empty() {
            return HashSet::new();
        }
        // Its originals, and so their words, as detection reads them.
        let decoded = self.decoded_originals();
        decoded
            .as_ref()
            .unwrap_or(self)
            .near_excused_in(text, excused)
    }
    fn near_excused_in(
        &self,
        text: &str,
        excused: &[(Range<usize>, Option<String>)],
    ) -> HashSet<String> {
        use unicode_normalization::UnicodeNormalization;
        use unicode_segmentation::UnicodeSegmentation;
        let mut found = HashSet::new();
        let view = super::view::View::new(text);
        let source = |range: &Range<usize>| {
            view.source_offset(range.start, false)..view.source_offset(range.end, true)
        };
        // Each character (extended grapheme cluster) in NFC, its letters
        // and digits lowercased, as `view::occurrences` reads a wording:
        // marks, vowel signs and Hangul jamo compose within it.
        let folds = |character: &str| -> Vec<char> {
            (character.nfc())
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect()
        };
        // A name folded, and where its own words part (a space, a hyphen,
        // a comma): the only places a separator may stand inside a match.
        let fold = |text: &str| -> (String, Vec<usize>) {
            let (mut out, mut parts, mut apart) = (String::new(), Vec::new(), false);
            for character in text.graphemes(true) {
                let letters = folds(character);
                if letters.is_empty() {
                    apart |= !out.is_empty();
                    continue;
                }
                if std::mem::take(&mut apart) {
                    parts.push(out.len());
                }
                out.extend(letters);
            }
            (out, parts)
        };
        // Each folded character's byte in `folded`, and the place of its
        // character in the view and in `text`.
        let (mut folded, mut starts) = (String::new(), Vec::new());
        let (mut shown, mut places) = (Vec::new(), Vec::new());
        for (at, character) in view.text.grapheme_indices(true) {
            let end = at + character.len();
            let place = source(&(at..end));
            for lower in folds(character) {
                starts.push(folded.len());
                shown.push(at..end);
                places.push(place.clone());
                folded.push(lower);
            }
        }
        // Each folded name, the identities that have it, in order, and
        // each identity's spellings of it by where they part.
        let mut patterns: Vec<String> = Vec::new();
        let mut owners: Vec<Vec<usize>> = Vec::new();
        let mut spelled: Vec<Vec<(usize, Vec<usize>)>> = Vec::new();
        let mut add = |(pattern, parts): (String, Vec<usize>), index: usize| {
            if pattern.is_empty() {
                return;
            }
            let at = patterns
                .iter()
                .position(|p| *p == pattern)
                .unwrap_or_else(|| {
                    patterns.push(pattern);
                    owners.push(Vec::new());
                    spelled.push(Vec::new());
                    patterns.len() - 1
                });
            if !owners[at].contains(&index) {
                owners[at].push(index);
            }
            spelled[at].push((index, parts));
        };
        for (index, identity) in self.identities.iter().enumerate() {
            for original in &identity.originals {
                add(fold(original), index);
            }
        }
        let (words, word_owners) = self.name_words();
        for (word, indexes) in words.into_iter().zip(word_owners) {
            for index in indexes {
                add(fold(word), index);
            }
        }
        let Ok(matcher) = aho_corasick::AhoCorasick::new(&patterns) else {
            return found;
        };
        // The excused ranges, merged and sorted.
        let mut every: Vec<_> = excused.iter().map(|(range, _)| range.clone()).collect();
        every.sort_by_key(|range| range.start);
        let every = every
            .into_iter()
            .fold(Vec::<Range<usize>>::new(), |mut out, range| {
                match out.last_mut() {
                    Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
                    _ => out.push(range),
                }
                out
            });
        // Those that excuse any name, and those of each alias: each sorted
        // by start, with the furthest end so far, so one binary search says
        // whether a single one holds a place whole.
        let mut by_alias: HashMap<Option<&str>, Vec<(usize, usize)>> = HashMap::new();
        for (range, alias) in excused {
            (by_alias.entry(alias.as_deref()).or_default()).push((range.start, range.end));
        }
        for ranges in by_alias.values_mut() {
            ranges.sort_unstable();
            let mut furthest = 0;
            for (_, end) in ranges.iter_mut() {
                furthest = furthest.max(*end);
                *end = furthest;
            }
        }
        let held_whole = |ranges: Option<&Vec<(usize, usize)>>, place: &Range<usize>| {
            ranges.is_some_and(|ranges| {
                let at = ranges.partition_point(|(start, _)| *start <= place.start);
                at > 0 && place.end <= ranges[at - 1].1
            })
        };
        // How many folded characters before each stand in an excused range:
        // one sweep, as both are sorted.
        let mut held = Vec::with_capacity(places.len() + 1);
        held.push(0usize);
        let mut range = every.iter().peekable();
        for place in &places {
            while range.next_if(|range| range.end < place.end).is_some() {}
            let inside = range.peek().is_some_and(|range| range.start <= place.start);
            held.push(held[held.len() - 1] + usize::from(inside));
        }
        let held_in = |from: usize, to: usize| held[to] - held[from];
        // What stands between folded characters `at` and `at + 1`: a
        // separator detection reads, one its read lost (a note, a format
        // character, written or as an entity, a tag) or nothing, inside a
        // word.
        let between = |at: usize| &view.text[shown[at].end..shown[at + 1].start];
        let parted = |at: usize| (between(at).chars()).any(|c| !super::view::format_character(c));
        let lost = |at: usize| {
            !parted(at) && (!between(at).is_empty() || places[at].end < places[at + 1].start)
        };
        let inside_word = |at: usize| !parted(at) && !lost(at);
        // Aliases of names as written, in order, but over a Keep: text
        // shaped like one, a loose spelling, one only its reading spells,
        // or one over a kept wording hides nothing.
        let kept = |range: &Range<usize>| {
            (excused.iter())
                .any(|(e, only)| only.is_some() && e.start < range.end && range.start < e.end)
        };
        // As the text sends them: "Sm&#105;th" reads "Smith" but is no
        // alias.
        let aliases: Vec<Range<usize>> = (self.aliases(text).into_iter())
            .map(|token| token.range)
            .filter(|range| !kept(range))
            .collect();
        // The letters and digits of excused range `e`, folded.
        let folded_in = |e: &Range<usize>| {
            let from = places.partition_point(|p| p.start < e.start);
            let to = places.partition_point(|p| p.end <= e.end);
            match from < to {
                true => &folded[starts[from]..starts.get(to).copied().unwrap_or(folded.len())],
                false => "",
            }
        };
        let in_alias = |place: &Range<usize>| {
            let at = aliases.partition_point(|alias| alias.start <= place.start);
            at > 0 && place.end <= aliases[at - 1].end
        };
        let alias = |owner: usize| self.identities[self.shown[owner]].alias.as_str();
        for m in matcher.find_overlapping_iter(&folded) {
            let first = starts.partition_point(|s| *s < m.start());
            let last = starts.partition_point(|s| *s < m.end()) - 1;
            let inner = held_in(first, last + 1);
            // Against or across an excused range: one of its characters is
            // inside one, or next to one.
            let before = first > 0 && held_in(first - 1, first) > 0;
            let after = last + 1 < places.len() && held_in(last + 1, last + 2) > 0;
            let range = places[first].start..places[last].end;
            if (inner == 0 && !before && !after) || in_alias(&range) {
                continue;
            }
            // It starts and ends as a word does; wholly beside an excused
            // range, at a boundary detection's read lost.
            let edges = [
                first.checked_sub(1),
                (last + 1 < places.len()).then_some(last),
            ];
            let edges = edges.into_iter().flatten();
            if edges.clone().any(inside_word) || (inner == 0 && !edges.into_iter().any(lost)) {
                continue;
            }
            // A separator still in the text parts it only where one of an
            // identity's own spellings parts: "Ann, a" is no "Anna", and
            // the kept "New Ark" no "Newark".
            let crossed: Vec<usize> = (first..last)
                .filter(|at| parted(*at))
                .map(|at| starts[at + 1] - m.start())
                .collect();
            let spellings = &spelled[m.pattern().as_usize()];
            let spells = |owner: usize| {
                (spellings.iter()).any(|(index, parts)| {
                    *index == owner && crossed.iter().all(|at| parts.contains(at))
                })
            };
            // Only the halves of two occurrences of its own wording, each
            // kept or marked whole: "50/50, 50/50" holds no third 50/50.
            let pattern = &folded[m.start()..m.end()];
            let halves = |owner: usize| {
                let mut spanned = 0;
                for (e, only) in excused {
                    let holds =
                        (places[first..=last].iter()).any(|p| e.start <= p.start && p.end <= e.end);
                    if !holds {
                        continue;
                    }
                    if !only.as_deref().is_none_or(|a| a == alias(owner)) || folded_in(e) != pattern
                    {
                        return false;
                    }
                    spanned += 1;
                }
                spanned >= 2
            };
            let excuses = |owner: usize| {
                held_whole(by_alias.get(&None), &range)
                    || held_whole(by_alias.get(&Some(alias(owner))), &range)
                    || (inner == last + 1 - first && halves(owner))
            };
            if let Some(owner) = owners[m.pattern().as_usize()]
                .iter()
                .find(|o| spells(**o) && !excuses(**o))
            {
                found.insert(alias(*owner).to_owned());
            }
        }
        found
    }
    /// This map with each original as detection reads it ("Ann&#97;" is
    /// "Anna"), in NFC; `None` when none reads otherwise.
    fn decoded_originals(&self) -> Option<Self> {
        use unicode_normalization::UnicodeNormalization;
        let read = |value: &str| -> String { super::view::decoded(value).nfc().collect() };
        let changed = |value: &str| read(value) != value;
        let references = (self.identities.iter())
            .flat_map(|identity| &identity.originals)
            .any(|original| changed(original));
        if !references {
            return None;
        }
        let entries = (self
            .identities
            .iter()
            .zip(&self.earlier)
            .zip(&self.merged_into))
        .map(|((name, earlier), merged_into)| {
            let mut name = name.clone();
            for original in &mut name.originals {
                *original = Arc::from(read(original));
            }
            Entry {
                name,
                earlier: earlier.clone(),
                merged_into: merged_into.clone(),
            }
        })
        .collect();
        Some(Self::build(entries, self.retired.clone()))
    }
    /// The aliases [`Self::known_names_outside`] finds in `text` itself.
    fn leftovers_outside(
        &self,
        text: &str,
        excused: &[(Range<usize>, Option<String>)],
    ) -> HashSet<String> {
        let view = super::view::View::new(text);
        // An alias as the text sends it, but over a kept wording: what a
        // word inside it is part of.
        let aliases: Vec<Range<usize>> = (self.aliases(text).into_iter())
            .map(|token| token.range)
            .filter(|range| {
                (excused.iter())
                    .all(|(e, only)| only.is_none() || e.end <= range.start || range.end <= e.start)
            })
            .collect();
        let decoded = self.decoded_originals();
        let names = decoded.as_ref().unwrap_or(self);
        // The text as read, each character (extended grapheme cluster) in
        // NFC as the names are: a mark an entity left composes with its
        // letter ("Mu&#776;ller" reads "Müller"). A format character an
        // entity left joins its neighbours, and is read as a space too.
        let parting = view.text.contains(super::view::format_character);
        let mut found = HashSet::new();
        for format in ["", " "].into_iter().take(1 + usize::from(parting)) {
            // Each character's start there and in the view, while any
            // differs.
            let composed = composed(&view.text, format);
            let read = (composed.as_ref()).map_or(view.text.as_ref(), |(text, _)| text.as_str());
            let in_view = |range: &Range<usize>| match &composed {
                None => range.clone(),
                Some((_, starts)) => {
                    let start = starts.partition_point(|(at, _)| *at <= range.start);
                    let end = starts.partition_point(|(at, _)| *at < range.end);
                    starts[start.saturating_sub(1)].1..starts[end.min(starts.len() - 1)].1
                }
            };
            // Where a name found in the text as read stands in `text`: an
            // entity or a join it touches is taken whole, markup around it
            // not.
            let source = |range: &Range<usize>| {
                let range = in_view(range);
                view.source_offset(range.start, false)..view.source_offset(range.end, true)
            };
            let inside = |range: &Range<usize>, alias: &str| {
                let range = source(range);
                (excused.iter()).any(|(e, only)| {
                    e.start <= range.start
                        && range.end <= e.end
                        && only.as_deref().is_none_or(|a| a == alias)
                })
            };
            let in_alias = |range: &Range<usize>| {
                let range = source(range);
                (aliases.iter()).any(|a| a.start <= range.start && range.end <= a.end)
            };
            if decoded.is_none() && view.is_source() && composed.is_none() {
                found.extend(self.leftovers(text, inside, in_alias));
            } else {
                found.extend(names.leftovers(read, inside, in_alias));
            }
        }
        found
    }
    /// The aliases of the names `text` holds as written, but those
    /// `excused` says of where they stand and the alias they show as. A
    /// word wholly `in_alias` is the alias's.
    fn leftovers(
        &self,
        text: &str,
        excused: impl Fn(&Range<usize>, &str) -> bool,
        in_alias: impl Fn(&Range<usize>) -> bool,
    ) -> HashSet<String> {
        let alias = |owner: usize| self.identities[self.shown[owner]].alias.as_str();
        // Excused before overlaps are settled: an excused name never hides
        // another one over it, a whole name or a word of one.
        let counted: Vec<_> = (self.whole_originals(text).into_iter())
            .filter(|(range, owner)| !excused(range, alias(*owner)))
            .collect();
        let whole = leftmost_longest(counted);
        // A word over a whole original, or wholly inside an alias of a
        // name as written, is no leftover of its own: a custom alias may
        // share a word with an original. An alias over part of a word
        // ("Smith" of "Smith-Jones"), alias-shaped text naming nobody, or a
        // loose spelling of an alias hides nothing.
        let taken = |range: &Range<usize>| {
            whole
                .iter()
                .any(|(t, _)| t.start < range.end && range.start < t.end)
                || in_alias(range)
        };
        // A word several people share is excused only where it is for
        // each of them: counted as the first it is not excused for.
        let words = (self.name_words_in(text).into_iter())
            .filter(|(range, _)| !taken(range))
            .filter_map(|(range, owners)| {
                let owner = owners.into_iter().find(|o| !excused(&range, alias(*o)))?;
                Some((range, owner))
            })
            .collect::<Vec<_>>();
        whole
            .into_iter()
            .chain(words)
            .map(|(_, owner)| alias(owner).to_owned())
            .collect()
    }
    /// Lone words of multi-word person originals in `text`, exact and
    /// whole, with every identity that has each, in order. Only name-like
    /// words: 3+ letters, not starting lowercase, no courtesy title, so
    /// "Ms", "van" and initials never count.
    fn name_words_in(&self, text: &str) -> Vec<(Range<usize>, Vec<usize>)> {
        let (patterns, owners) = self.name_words();
        if patterns.is_empty() {
            return Vec::new();
        }
        let Ok(matcher) = aho_corasick::AhoCorasick::new(&patterns) else {
            return Vec::new();
        };
        matcher
            .find_overlapping_iter(text)
            .map(|m| (m.start()..m.end(), owners[m.pattern().as_usize()].clone()))
            .filter(|(range, _)| super::exact_boundary(text, range, &text[range.clone()]))
            .collect()
    }
    /// The name-like words of multi-word person originals, each with every
    /// identity that has it, in order ([`Self::name_words_in`]).
    fn name_words(&self) -> (Vec<&str>, Vec<Vec<usize>>) {
        let mut patterns: Vec<&str> = Vec::new();
        let mut owners: Vec<Vec<usize>> = Vec::new();
        for (index, identity) in self.identities.iter().enumerate() {
            if identity.category != Category::Person {
                continue;
            }
            for original in &identity.originals {
                let words: Vec<&str> = original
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
                    match patterns.iter().position(|p| *p == word) {
                        _ if !name_like => {}
                        Some(at) if !owners[at].contains(&index) => owners[at].push(index),
                        Some(_) => {}
                        None => {
                            patterns.push(word);
                            owners.push(vec![index]);
                        }
                    }
                }
            }
        }
        (patterns, owners)
    }
    /// Known originals in `text` with their identity index: exact wording,
    /// whole words, then the leftmost and longest of those, non-overlapping.
    fn originals_in(&self, text: &str) -> Vec<(Range<usize>, usize)> {
        leftmost_longest(self.whole_originals(text))
    }
    /// Known originals in `text` with their identity index: exact wording,
    /// whole words, overlapping ones included.
    fn whole_originals(&self, text: &str) -> Vec<(Range<usize>, usize)> {
        let mut patterns: Vec<Cow<'_, str>> = Vec::new();
        let mut owners = Vec::new();
        for (index, identity) in self.identities.iter().enumerate() {
            let raw = matches!(identity.category, Category::Url | Category::Email);
            for original in &identity.originals {
                if original.trim().is_empty() {
                    continue;
                }
                // Also the wording a reply restores ("Pellam Industries Inc"
                // for "Pellam* *Industries Inc"), so restored text pasted
                // back is masked again (#552).
                if !raw && let Cow::Owned(read) = super::view::wording(original) {
                    patterns.push(Cow::Owned(read));
                    owners.push(index);
                }
                patterns.push(Cow::Borrowed(original.as_ref()));
                owners.push(index);
            }
        }
        if patterns.is_empty() {
            return Vec::new();
        }
        let Ok(matcher) = aho_corasick::AhoCorasick::new(patterns.iter().map(|p| p.as_bytes()))
        else {
            return Vec::new();
        };
        // Whole words first: a longer match that is not a whole word must not
        // hide a shorter one that is.
        matcher
            .find_overlapping_iter(text)
            .map(|m| (m.start()..m.end(), owners[m.pattern().as_usize()]))
            .filter(|(range, _)| super::exact_boundary(text, range, &text[range.clone()]))
            .collect()
    }
    /// Alias tokens of `text` written exactly as an identity's current or
    /// earlier alias, in source order: what a stored document's text
    /// holds of its names.
    pub fn exact_aliases<'t>(&self, text: &'t str) -> Vec<&'t str> {
        (self.aliases(text).into_iter())
            .map(|token| &text[token.range])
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

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
fn word_start(text: &str, at: usize) -> bool {
    !text[..at].chars().next_back().is_some_and(word_char)
}
/// Whether `range` is a token glued to a machine-readable zone's document
/// head, as a surname's alias stands there, a filler after it
/// ("P<RUSPERSON_1<<PERSON_2", #495).
fn zone_surname(text: &str, range: &Range<usize>) -> bool {
    crate::mrz::filler_at(text, range.end) && crate::mrz::head_before(text, range.start)
}
/// A token ends at a non-word character, or where Cyrillic letters are glued
/// on as an inflection (`PERSON_1у`). Latin letters continue the word.
fn word_end(text: &str, at: usize) -> bool {
    text[at..]
        .chars()
        .next()
        .is_none_or(|c| !word_char(c) || is_cyrillic(c))
}
fn is_cyrillic(c: char) -> bool {
    matches!(c, '\u{0400}'..='\u{04FF}' | '\u{0500}'..='\u{052F}')
}

/// The generated alias the matcher reads all of `written` as, if any.
fn matched_alias(written: &str) -> Option<String> {
    match generated_tokens(written, &|_| None).as_slice() {
        [(range, (category, number), _)] if *range == (0..written.len()) => {
            Some(format!("{}_{number}", category.token()))
        }
        _ => None,
    }
}

/// Generated-alias candidates: a category token in any case, one separator
/// (`_`, `-`, space or no-break space) and up to nine digits. `strict` marks the
/// canonical look (uppercase, `_` or `-`) that is reported even when unknown.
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
        let glued = !word_start(text, at);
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
                || !word_end(text, end)
                || glued && !zone_surname(text, &(at..end))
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
        let of_forgotten = |wording: &str| {
            (self.wording_source(wording)).is_some_and(|source| forgotten(&source.name))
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
            if variant.kept || self.silenced(variant) || of_forgotten(&variant.original) {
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
                && !of_forgotten(&variant.original)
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
                let pinned = self
                    .identities
                    .primary_wording(identity, self.names.names.as_ref());
                let primary = entry
                    .originals
                    .iter()
                    .enumerate()
                    .max_by_key(|(i, o)| {
                        (
                            crate::view::wording_rank(o),
                            pinned.as_ref() == Some(o),
                            std::cmp::Reverse(*i),
                        )
                    })
                    .map_or(0, |(i, _)| i);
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
        let door = self.names.names.clone();
        let table = door.names();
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
                    self.identities.add(super::Identity {
                        id,
                        key: name.id.clone(),
                        alias: name.alias.clone(),
                        category: name.category,
                        owner: None,
                        custom_alias: name.custom,
                    });
                    let absorbed: Vec<String> = (table.iter())
                        .filter(|other| other.merged_into.as_ref() == Some(&name.id))
                        .map(|other| other.id.clone())
                        .collect();
                    let first = name.wordings.first().map(|(_, w)| w);
                    (self.identities).seed_restoration(id, &name.earlier, &absorbed, first);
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
                if self.hold_wording(id, original).is_err() {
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
        self.refresh(source);
        (ids, proposed)
    }
}

#[cfg(test)]
#[path = "restore_tests.rs"]
pub(crate) mod tests;
