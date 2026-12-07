//! The old formats, read once: verbatim serde copies of what v0.4.0 and the
//! dev builds before stage 2 wrote (docs/specs/names-converter.md). Each
//! type here reads; none writes, so no old shape is ever written again.
//! The field comments are the originals', shortened.
use mdoc_pii::{Category, Recognizer};
use serde::Deserialize;
use std::{collections::HashMap, ops::Range};

/// One identity of an old mapping (`mdoc_vault::Identity`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct Identity {
    /// 32 lowercase hex digits, random.
    pub id: String,
    pub alias: String,
    /// Earlier aliases.
    #[serde(default)]
    pub previous: Vec<String>,
    /// The category token, e.g. `PERSON`.
    pub category: String,
    #[serde(default)]
    pub custom: bool,
    /// The primary wording first. Empty once forgotten.
    pub originals: Vec<String>,
    /// The Document whose Not a name took wordings out of this identity.
    #[serde(default)]
    pub not_a_name_by: Option<String>,
    /// Ids folded into this one that have no record here (a merge stored by
    /// v0.4.0 among them).
    #[serde(default)]
    pub folded: Vec<String>,
    /// The identity this one was merged into.
    #[serde(default)]
    pub merged_into: Option<String>,
}

impl Identity {
    /// Its id, then the ids folded into it.
    pub fn ids(&self) -> impl Iterator<Item = &String> {
        std::iter::once(&self.id).chain(&self.folded)
    }

    /// Whether `alias` is its alias now or was before.
    pub fn names(&self, alias: &str) -> bool {
        self.alias == alias || self.previous.iter().any(|p| p == alias)
    }
}

/// A Not a name note of an old mapping.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NotName {
    pub document: String,
    /// The identity's id.
    pub identity: String,
    pub wording: String,
}

/// An old mapping: a Project's, or an Unfiled Document's own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "StoredMapping")]
pub(crate) struct Mapping {
    pub identities: Vec<Identity>,
    pub not_names: Vec<NotName>,
    /// The highest number its numbering gave per category token.
    pub given: Vec<(String, u64)>,
}

/// A mapping as stored, a v0.4.0 one included, whose notes name their
/// identity by alias.
#[derive(Deserialize)]
struct StoredMapping {
    #[serde(default)]
    identities: Vec<Identity>,
    #[serde(default)]
    not_names: Vec<StoredNotName>,
    #[serde(default)]
    given: Vec<(String, u64)>,
}

#[derive(Deserialize)]
struct StoredNotName {
    document: String,
    #[serde(default)]
    identity: String,
    #[serde(default)]
    alias: String,
    wording: String,
}

impl From<StoredMapping> for Mapping {
    /// A note without an id takes it from its alias, once.
    fn from(stored: StoredMapping) -> Self {
        let mut mapping = Self {
            identities: stored.identities,
            not_names: Vec::new(),
            given: stored.given,
        };
        mapping.not_names = (stored.not_names.into_iter())
            .filter_map(|note| {
                let identity = match note.identity.is_empty() {
                    false => note.identity,
                    true => mapping.identity_named(&note.alias)?.id.clone(),
                };
                Some(NotName {
                    document: note.document,
                    identity,
                    wording: note.wording,
                })
            })
            .collect();
        mapping
    }
}

impl Mapping {
    pub fn identity(&self, id: &str) -> Option<&Identity> {
        self.identities.iter().find(|i| i.id == id)
    }

    /// The identity `alias` names now or named before.
    pub fn identity_named(&self, alias: &str) -> Option<&Identity> {
        self.identities.iter().find(|i| i.names(alias))
    }

    /// The identity a review's `alias` names, its identity holding
    /// `wordings`: the one identity that held the alias; of several (an
    /// alias Decision 80 gives to one), the one that holds any of
    /// `wordings`, else, when it holds none, the one Decision 80 keeps it
    /// for. `Err` when the wordings name none of them, or more than one, or
    /// when a holder's wordings are gone (forgotten, or emptied): it may
    /// have held these too, the review could be its, and its wordings
    /// would come back on a live name.
    pub fn holder(&self, alias: &str, wordings: &[&str]) -> Result<Option<&Identity>, ()> {
        let holders: Vec<&Identity> = self.identities.iter().filter(|i| i.names(alias)).collect();
        if holders.len() < 2 {
            return Ok(holders.first().copied());
        }
        if wordings.is_empty() {
            let current = holders.iter().find(|i| i.alias == alias);
            return Ok(current.or(holders.first()).copied());
        }
        // A holder whose wordings are gone may have used any of these: no
        // wording tells the review is not its (review of #1672, finding 3).
        if holders.iter().any(|i| i.originals.is_empty()) {
            return Err(());
        }
        let holding: Vec<&Identity> = (holders.into_iter())
            .filter(|i| i.originals.iter().any(|o| wordings.contains(&o.as_str())))
            .collect();
        match holding.as_slice() {
            [one] => Ok(Some(one)),
            _ => Err(()),
        }
    }

    /// The wordings `identity`'s group shows with, as `export_of` gave
    /// them: its root's, then each merged one's not given yet, in the
    /// mapping's order.
    pub fn group_wordings<'a>(&'a self, identity: &'a Identity) -> Vec<&'a str> {
        let root = self.root(identity);
        let mut wordings: Vec<&str> = Vec::new();
        let linked =
            (self.identities.iter()).filter(|i| i.id != root.id && self.root(i).id == root.id);
        for original in (root.originals.iter()).chain(linked.flat_map(|i| &i.originals)) {
            if !wordings.contains(&original.as_str()) {
                wordings.push(original);
            }
        }
        wordings
    }

    /// Whether two identities or more held `alias`, now or before.
    pub fn held_twice(&self, alias: &str) -> bool {
        self.identities.iter().filter(|i| i.names(alias)).count() > 1
    }

    /// The identity `identity` shows as: the end of its merge links.
    pub fn root<'a>(&'a self, mut identity: &'a Identity) -> &'a Identity {
        // At most one step per identity: a cycle stops.
        for _ in 0..self.identities.len() {
            match (identity.merged_into.as_deref()).and_then(|into| self.identity(into)) {
                Some(into) if into.id != identity.id => identity = into,
                _ => break,
            }
        }
        identity
    }

    /// The identities on `identity`'s links, past it, up to its root.
    pub fn path<'a>(&'a self, identity: &'a Identity) -> Vec<&'a Identity> {
        let root = &self.root(identity).id;
        let mut path = Vec::new();
        let mut at = identity;
        for _ in 0..self.identities.len() {
            if at.id == *root {
                break;
            }
            match (at.merged_into.as_deref()).and_then(|into| self.identity(into)) {
                Some(into) => {
                    path.push(into);
                    at = into;
                }
                None => break,
            }
        }
        path
    }

    /// Whether the group `root` heads still restores: `export_of` gave it,
    /// with a known category and a wording of its own or of an identity
    /// merged into it.
    fn restores(&self, root: &Identity) -> bool {
        Category::ALL.iter().any(|c| c.token() == root.category)
            && (self.identities.iter())
                .filter(|i| self.root(i).id == root.id)
                .any(|i| !i.originals.is_empty())
    }

    /// Whether `identity` is forgotten here: no wording left, not by a Not
    /// a name, and in no group that still shows.
    pub fn is_forgotten(&self, identity: &Identity) -> bool {
        identity.originals.is_empty()
            && identity.not_a_name_by.is_none()
            && !self.restores(self.root(identity))
    }
}

/// An alias a saved reply uses and the identity it meant then.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct Binding {
    pub alias: String,
    /// The identity's id.
    pub identity: String,
    #[serde(default)]
    pub custom: bool,
}

/// One alias token of a saved reply as the tab that saved it read it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct ReplyToken {
    pub start: usize,
    pub end: usize,
    /// An index into the reply's bindings; `None`: it named no one.
    #[serde(default)]
    pub binding: Option<usize>,
    /// The identity id it names, for a reply saved since #1595, which has
    /// no bindings.
    #[serde(default)]
    pub name: Option<String>,
}

/// An old AI Reply: its text in aliases and its bindings.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct Reply {
    pub id: String,
    // Read so that a record the Vault's reader refuses does not open
    // (`mdoc_vault::Reply`'s required fields).
    #[serde(rename = "owner")]
    _owner: mdoc_vault::ReplyOwner,
    #[serde(rename = "title")]
    _title: String,
    #[serde(rename = "created")]
    _created: u64,
    pub markdown: String,
    /// Empty for a reply saved since #1595: its tokens name.
    #[serde(default)]
    pub bindings: Vec<Binding>,
    /// `None` for a reply saved without a tab, or before 0.5.0.
    #[serde(default)]
    pub tokens: Option<Vec<ReplyToken>>,
}

/// What the converter reads of an old Project record.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Project {
    // Read so that a record the Vault's reader refuses, such as `{}`, does
    // not open (`mdoc_vault::Project`'s required fields).
    #[serde(rename = "id")]
    _id: String,
    #[serde(rename = "name")]
    _name: String,
    #[serde(rename = "created")]
    _created: u64,
    #[serde(rename = "updated")]
    _updated: u64,
    #[serde(rename = "revision")]
    _revision: u64,
    #[serde(default)]
    pub mapping: Mapping,
    /// Dismissed merge hints, as the identities' primary wordings.
    #[serde(default)]
    pub dismissed_hints: Vec<(String, String)>,
    #[serde(default)]
    pub dismissed_hint_ids: Vec<(String, String)>,
}

/// What the converter reads of an old Document record.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Document {
    // Read so that a record the Vault's reader refuses does not open
    // (`mdoc_vault::Document`'s required fields).
    #[serde(rename = "id")]
    _id: String,
    #[serde(rename = "project")]
    _project: Option<String>,
    #[serde(rename = "title")]
    _title: String,
    #[serde(rename = "source_kind")]
    _source_kind: mdoc_vault::SourceKind,
    #[serde(rename = "created")]
    _created: u64,
    #[serde(rename = "updated")]
    _updated: u64,
    #[serde(rename = "revision")]
    _revision: u64,
    pub markdown: String,
    /// An Unfiled Document's own names, read apart (`own_mapping`); read
    /// here too, so a document whose mapping does not open does not.
    #[serde(default, rename = "mapping")]
    _mapping: Mapping,
    #[serde(default)]
    pub review: Option<SavedReview>,
}

/// The newest old format; a review of format 1 lacks keys
/// ([`SavedReview::fill_keys`]).
pub(crate) const FORMAT: u32 = 2;

/// A saved review of format 1 or 2 (`mdoc_pii::saved::SavedReview`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct SavedReview {
    pub format: u32,
    /// Wordings with their pending mentions.
    pub variants: Vec<SavedVariant>,
    /// Pending mentions with their annotation ids, in source order.
    pub pending: Vec<SavedCandidate>,
    /// Variant id → its next annotation number.
    pub annotation_counters: Vec<(u64, u64)>,
    /// Replacement steps; a predecessor comes before the steps that name it.
    pub steps: Vec<SavedStep>,
    /// Applied replacements in source order.
    pub applied: Vec<SavedApplied>,
    /// Occurrence overrides: one mention pinned to an identity.
    pub assignments: Vec<SavedAssignment>,
    /// Keep and Not a name decisions in source order.
    pub exclusions: Vec<SavedExclusion>,
    /// The last provenance id handed out.
    pub provenance_id: u64,
    /// As created; `policy.edited` holds later edits.
    pub identities: Vec<ReviewIdentity>,
    pub policy: SavedPolicy,
    /// Normalized wording → identity.
    pub normalized: Vec<(Category, String, u64)>,
    pub occupied_tokens: Vec<String>,
    pub reserved_tokens: Vec<String>,
    pub next_id: u64,
    pub manual_priority: u64,
    /// Saved after an edit, before discovery found its mentions again.
    pub awaiting_discovery: bool,
}

/// A review's identity (`mdoc_pii::Identity`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct ReviewIdentity {
    /// Its number in the review.
    pub id: u64,
    /// Its mapping's id; empty in format 1.
    #[serde(default)]
    pub key: String,
    pub alias: String,
    pub category: Category,
    pub owner: Option<u64>,
    pub custom_alias: bool,
}

/// The identity policy as it stood, without its history.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct SavedPolicy {
    pub edited: Vec<ReviewIdentity>,
    pub variants: Vec<(u64, u64)>,
    pub kept: Vec<(u64, bool)>,
    pub retired: Vec<(u64, Vec<String>)>,
    pub primary: Vec<(u64, String)>,
    pub automatic: Vec<u64>,
    pub every_mention: Vec<u64>,
    #[serde(default)]
    pub absorbed: Vec<(u64, Vec<String>)>,
    #[serde(default)]
    pub dropped: Vec<(u64, String)>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct SavedVariant {
    pub id: u64,
    pub original: String,
    pub identity: u64,
    pub category: Category,
    pub replacement: String,
    pub mentions: Vec<Range<usize>>,
    pub source_variant: Option<u64>,
    pub kept: bool,
    pub keep_default: bool,
    pub priority: u64,
    pub detected: bool,
    pub recognizer: Option<Recognizer>,
    pub mid_sentence: bool,
    /// Read as they were stored: their type is mdoc-pii's own.
    pub cues: Option<Vec<serde_json::Value>>,
    pub managed: bool,
    pub own: Option<u64>,
    pub surname: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct SavedCandidate {
    pub id: u64,
    pub variant: u64,
    pub range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct SavedStep {
    pub identity: u64,
    pub before: String,
    pub after: String,
    pub category: Category,
    /// An index into `SavedReview::steps`, below this step's own.
    pub predecessor: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct SavedApplied {
    pub id: u64,
    pub range: Range<usize>,
    /// An index into `SavedReview::steps`.
    pub step: usize,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct SavedAssignment {
    pub id: u64,
    pub range: Range<usize>,
    pub identity: u64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct SavedExclusion {
    pub id: u64,
    pub range: Range<usize>,
    pub original: String,
    pub identity: Option<u64>,
    /// Not a name; a Keep otherwise.
    pub silent: bool,
}

impl SavedReview {
    /// Saved before identities carried their mapping's ids.
    pub fn lacks_keys(&self) -> bool {
        self.identities.iter().any(|i| i.key.is_empty())
    }

    /// Give each identity saved without an id one, as the Vault did at
    /// read: `by_alias` gives, for an alias and the wordings the identity
    /// holds, the id of the mapping's identity it names, whether that is its
    /// alias now, and the ids folded into it, or fails;
    /// else `fallback` gives one. An id goes to one identity only, first to
    /// the one whose alias is that identity's alias now. Unlike the
    /// original, `fallback` may fail: the converter gives a fresh id.
    pub fn fill_keys<E>(
        &mut self,
        by_alias: impl Fn(&str, &[&str]) -> Result<Option<(String, bool, Vec<String>)>, E>,
        fallback: &mut dyn FnMut(u64) -> Result<String, E>,
    ) -> Result<(), E> {
        let mut given: Vec<String> = Vec::new();
        let held: Vec<(u64, Vec<String>)> = (self.wordings().into_iter())
            .map(|(number, held)| (number, held.into_iter().map(String::from).collect()))
            .collect();
        for current in [true, false] {
            for at in 0..self.identities.len() {
                let identity = &self.identities[at];
                if !identity.key.is_empty() {
                    continue;
                }
                // The alias it has now: an edit's, else its own.
                let edited = self.policy.edited.iter().position(|e| e.id == identity.id);
                let alias = edited.map_or(&identity.alias, |e| &self.policy.edited[e].alias);
                let wordings: Vec<&str> = (held.iter())
                    .find(|(number, _)| *number == identity.id)
                    .map(|(_, held)| held.iter().map(String::as_str).collect())
                    .unwrap_or_default();
                let found = by_alias(alias, &wordings)?;
                if current && !found.as_ref().is_some_and(|(_, now, _)| *now) {
                    continue;
                }
                let number = identity.id;
                let key = found.and_then(|(key, _, folded)| {
                    std::iter::once(key)
                        .chain(folded)
                        .find(|key| !given.contains(key))
                });
                let key = match key {
                    Some(key) => key,
                    None => fallback(number)?,
                };
                given.push(key.clone());
                if let Some(e) = edited {
                    self.policy.edited[e].key.clone_from(&key);
                }
                self.identities[at].key = key;
            }
        }
        if !self.lacks_keys() {
            self.format = self.format.max(FORMAT);
        }
        Ok(())
    }

    /// Every range lies on `source`'s character boundaries and holds what
    /// the review says is there, the lists searched by position are in
    /// source order, and every reference points at something saved, with
    /// no loop (`mdoc_pii::saved::SavedReview::check`). No replaced
    /// occurrence overlaps another: each is one edit of the text when its
    /// alias is moved (review of #1672, finding 4).
    pub fn fits(&self, source: &str) -> bool {
        let holds = |range: &Range<usize>, text: &str| {
            fits(source, range) && source.get(range.clone()) == Some(text)
        };
        let ordered = |ranges: Vec<&Range<usize>>| {
            ranges.iter().all(|range| fits(source, range))
                && ranges.windows(2).all(|pair| pair[0].start <= pair[1].start)
        };
        let variants: HashMap<u64, &SavedVariant> =
            self.variants.iter().map(|v| (v.id, v)).collect();
        let lineage_ends = |variant: &SavedVariant| {
            let mut at = variant.source_variant;
            for _ in 0..variants.len() {
                match at.and_then(|id| variants.get(&id)) {
                    Some(seed) => at = seed.source_variant,
                    None => return true,
                }
            }
            false
        };
        let steps_point_back = (self.steps.iter().enumerate())
            .all(|(at, step)| step.predecessor.is_none_or(|index| index < at));
        variants.len() == self.variants.len()
            && steps_point_back
            && self.variants.iter().all(|variant| {
                lineage_ends(variant)
                    && (variant.mentions.iter()).all(|range| holds(range, &variant.original))
            })
            && self.pending.iter().all(|candidate| {
                (variants.get(&candidate.variant))
                    .is_some_and(|variant| holds(&candidate.range, &variant.original))
            })
            && self.applied.iter().all(|applied| {
                (self.steps.get(applied.step))
                    .is_some_and(|step| holds(&applied.range, &step.after))
            })
            && (self.exclusions.iter())
                .all(|exclusion| holds(&exclusion.range, &exclusion.original))
            && ordered(self.pending.iter().map(|c| &c.range).collect())
            && ordered(self.applied.iter().map(|a| &a.range).collect())
            && (self.applied.windows(2)).all(|pair| pair[0].range.end <= pair[1].range.start)
            && ordered(self.assignments.iter().map(|a| &a.range).collect())
            && ordered(self.exclusions.iter().map(|e| &e.range).collect())
    }

    /// Take off as Not a name each pending mention that a note names, as
    /// `mdoc_pii::Review::leave_off` does when its document opens: a note
    /// is (id, wording), and a mention is named when its wording is the
    /// note's and the identity it goes to has, as `read` reads its key, the
    /// note's id. Each becomes a silent exclusion of that identity, and is
    /// no longer a mention of its variant.
    pub fn leave_off(&mut self, notes: &[(String, String)], read: impl Fn(&str) -> String) {
        if notes.is_empty() {
            return;
        }
        let mut taken: Vec<(u64, Range<usize>, String, u64)> = Vec::new();
        for candidate in &self.pending {
            let Some(variant) = self.variants.iter().find(|v| v.id == candidate.variant) else {
                continue;
            };
            if !variant.mentions.contains(&candidate.range) {
                continue;
            }
            let Some(identity) = self.occurrence_identity(candidate.variant, &candidate.range)
            else {
                continue;
            };
            let Some(key) = self.identity(identity).map(|i| read(&i.key)) else {
                continue;
            };
            // Its own id, or one merged into it in the review: a note
            // under a merged name reads through the merge (review of
            // #1672, finding 5).
            let absorbed = (self.policy.absorbed.iter())
                .filter(|(id, _)| *id == identity)
                .flat_map(|(_, keys)| keys)
                .map(|key| read(key));
            let keys: Vec<String> = std::iter::once(key).chain(absorbed).collect();
            if (notes.iter()).any(|(id, wording)| *wording == variant.original && keys.contains(id))
            {
                let original = variant.original.clone();
                taken.push((variant.id, candidate.range.clone(), original, identity));
            }
        }
        (self.pending).retain(|c| !taken.iter().any(|(_, range, _, _)| *range == c.range));
        for (variant, range, original, identity) in taken {
            if let Some(variant) = self.variants.iter_mut().find(|v| v.id == variant) {
                variant.mentions.retain(|mention| *mention != range);
            }
            self.provenance_id += 1;
            self.exclusions.push(SavedExclusion {
                id: self.provenance_id,
                range,
                original,
                identity: Some(identity),
                silent: true,
            });
        }
        self.exclusions.sort_by_key(|e| e.range.start);
    }

    /// Identity `id` as it stands: its edit's, else as created.
    pub fn identity(&self, id: u64) -> Option<&ReviewIdentity> {
        (self.policy.edited.iter().find(|e| e.id == id))
            .or_else(|| self.identities.iter().find(|i| i.id == id))
    }

    /// The wording an applied occurrence of step `step` replaced: the
    /// `before` of the first step of its chain. `None` past a broken chain.
    pub fn original_of(&self, step: usize) -> Option<&str> {
        self.first_step(step).map(|first| first.before.as_str())
    }

    /// The first step of step `step`'s chain. `None` past a broken chain.
    pub fn first_step(&self, step: usize) -> Option<&SavedStep> {
        let mut at = self.steps.get(step)?;
        for _ in 0..self.steps.len() {
            match at.predecessor {
                Some(index) => at = self.steps.get(index)?,
                None => return Some(at),
            }
        }
        None
    }

    /// The identity variant `variant`'s mentions go to: the first of its
    /// spelling lineage the policy moved, else its own; only one the
    /// review holds (`mdoc_pii::Review::variant_identity`).
    pub fn variant_identity(&self, variant: u64) -> Option<u64> {
        let of = |id: u64| self.variants.iter().find(|v| v.id == id);
        let lineage = std::iter::successors(of(variant), |v| v.source_variant.and_then(of))
            .take(self.variants.len());
        let moved = |v: &SavedVariant| {
            (self.policy.variants.iter())
                .find(|(group, _)| *group == v.id)
                .map(|(_, identity)| *identity)
        };
        let mut lineage = lineage.peekable();
        let own = lineage.peek().map(|v| v.identity);
        lineage
            .find_map(moved)
            .or(own)
            .filter(|id| self.identity(*id).is_some())
    }

    /// The identity a pending mention of `variant` at `range` goes to: the
    /// one it is pinned to, else its variant's
    /// (`mdoc_pii::Review::occurrence_identity`).
    pub fn occurrence_identity(&self, variant: u64, range: &Range<usize>) -> Option<u64> {
        (self.assignments.iter())
            .find(|a| a.range == *range)
            .map(|a| a.identity)
            .or_else(|| self.variant_identity(variant))
    }

    /// The identities that still own a pending or applied mention
    /// (`mdoc_pii::Review::active_identities`).
    pub fn active_identities(&self) -> Vec<u64> {
        let kept = |variant: u64| self.variants.iter().any(|v| v.id == variant && v.kept);
        let mut ids: Vec<u64> = (self.pending.iter())
            .filter(|c| self.variants.iter().any(|v| v.id == c.variant) && !kept(c.variant))
            .filter_map(|c| self.occurrence_identity(c.variant, &c.range))
            .collect();
        ids.extend(
            (self.applied.iter()).filter_map(|a| self.steps.get(a.step).map(|s| s.identity)),
        );
        ids.retain(|id| *id != 0);
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// Every mention of `variant` was taken off as Not a name: its wording
    /// names nothing any more (`mdoc_pii::Review::silenced`).
    pub fn silenced(&self, variant: &SavedVariant) -> bool {
        let wording = variant.original.as_str();
        let excluded = |silent: bool| {
            (self.exclusions.iter()).any(|e| e.silent == silent && e.original == wording)
        };
        excluded(true)
            && !excluded(false)
            && !self.pending.iter().any(|c| c.variant == variant.id)
            && !(0..self.steps.len())
                .filter(|step| self.applied.iter().any(|a| a.step == *step))
                .any(|step| self.original_of(step) == Some(wording))
    }

    /// The identity that holds `original`, a wording of `identity`: that
    /// one, unless a merge in the review folded into it an identity that
    /// held `original` itself (`first`, the one its occurrence's first step
    /// named, or one whose variant or primary wording it was), as `by_name`
    /// refers it through the names merged in (review of #1672, finding 1).
    /// The merge is a link: the group's name does not take the member's
    /// wording.
    fn member(&self, identity: u64, original: &str, first: Option<u64>) -> u64 {
        let keys: Vec<&String> = (self.policy.absorbed.iter())
            .filter(|(id, _)| *id == identity)
            .flat_map(|(_, keys)| keys)
            .collect();
        let folded = |member: u64| {
            member != identity
                && (self.identities.iter()).any(|i| i.id == member && keys.contains(&&i.key))
        };
        let held = (self.variants.iter())
            .filter(|v| v.original == original)
            .map(|v| v.identity)
            .chain(
                (self.policy.primary.iter())
                    .filter(|(_, wording)| wording == original)
                    .map(|(id, _)| *id),
            );
        (first.into_iter().chain(held))
            .find(|member| folded(*member))
            .unwrap_or(identity)
    }

    /// Each identity's wordings, as the review exported them to its
    /// mapping (`mdoc_pii::Review::export_identities_with_ids`): what its
    /// applied occurrences replaced, the wordings of its variants neither
    /// kept nor silenced, and of the pending mentions pinned to it; for an
    /// identity that still owns a mention. In the order first met.
    pub fn wordings<'a>(&'a self) -> Vec<(u64, Vec<&'a str>)> {
        let active = self.active_identities();
        let mut held: Vec<(u64, Vec<&'a str>)> = Vec::new();
        let mut hold = |identity: u64, wording: &'a str| {
            let at = match held.iter().position(|(id, _)| *id == identity) {
                Some(at) => at,
                None => {
                    held.push((identity, Vec::new()));
                    held.len() - 1
                }
            };
            if !held[at].1.contains(&wording) {
                held[at].1.push(wording);
            }
        };
        for applied in &self.applied {
            let Some(step) = self.steps.get(applied.step) else {
                continue;
            };
            if let (true, Some(original)) = (step.identity != 0, self.original_of(applied.step)) {
                let first = self.first_step(applied.step).map(|s| s.identity);
                hold(self.member(step.identity, original, first), original);
            }
        }
        for variant in &self.variants {
            if variant.kept || self.silenced(variant) {
                continue;
            }
            if let Some(id) = (self.variant_identity(variant.id)).filter(|id| active.contains(id)) {
                hold(self.member(id, &variant.original, None), &variant.original);
            }
        }
        for candidate in &self.pending {
            let identity = self.occurrence_identity(candidate.variant, &candidate.range);
            let variant = self.variants.iter().find(|v| v.id == candidate.variant);
            if let (Some(id), Some(variant)) = (identity, variant)
                && active.contains(&id)
            {
                hold(id, &variant.original);
            }
        }
        held
    }
}

/// `range` lies on `source`'s character boundaries.
fn fits(source: &str, range: &Range<usize>) -> bool {
    range.start <= range.end
        && source.is_char_boundary(range.start)
        && source.is_char_boundary(range.end)
}
