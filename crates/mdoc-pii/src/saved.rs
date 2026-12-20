//! A review as its document keeps it between sessions
//! (docs/specs/names-saved.md): positions and references into its owner's
//! names table. Every alias and wording is read from the table, or from
//! the text at a position; the saved value holds neither. Undo history,
//! derived indexes and caches are left out: undo lasts for the session,
//! and the rest is built again. The Vault stores it as JSON.
/// A date of birth's label as an open review reads it: its text.
pub use crate::discovery::Cue as Label;
use crate::{
    Candidate, Category, Identity, Recognizer, Review, Variant,
    candidates::Candidates,
    discovery::{cue_after, cue_before},
    identities::{IdentityStore, normalization_key},
    names::{NameId, NameRef, NameView, Names, Translation},
    tracking::{self, ReplacementPlan, StepName},
    valid_replacement,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    fmt,
    ops::Range,
    sync::Arc,
};

/// The format this build writes. A newer one is refused, never guessed at.
pub const FORMAT: u32 = 3;

/// One document's review, saved as positions and references.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedReview {
    pub format: u32,
    pub wordings: Vec<SavedWording>,
    /// In source order.
    pub pending: Vec<SavedMention>,
    /// In source order.
    pub applied: Vec<SavedApplied>,
    pub assignments: Vec<SavedAssignment>,
    /// Keep and Not a name, in source order.
    pub exclusions: Vec<SavedExclusion>,
    /// A mark here that Undo took back.
    pub left_off: Vec<NameRef>,
    /// A name, the name it belongs to.
    pub owners: Vec<(NameId, NameId)>,
    pub annotation_counters: Vec<(u64, u64)>,
    pub provenance_id: u64,
    pub next_id: u64,
    pub manual_priority: u64,
    pub awaiting_discovery: bool,
}

/// An empty review of this format.
impl Default for SavedReview {
    fn default() -> Self {
        Self {
            format: FORMAT,
            wordings: Vec::new(),
            pending: Vec::new(),
            applied: Vec::new(),
            assignments: Vec::new(),
            exclusions: Vec::new(),
            left_off: Vec::new(),
            owners: Vec::new(),
            annotation_counters: Vec::new(),
            provenance_id: 0,
            next_id: 0,
            manual_priority: 0,
            awaiting_discovery: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedWording {
    pub id: u64,
    /// `None`: no name was picked for it yet.
    pub name: Option<NameRef>,
    /// Set while `name` is `None`.
    pub category: Option<Category>,
    pub mentions: Vec<Range<usize>>,
    /// The spelling it came from.
    pub source: Option<u64>,
    pub keep: Option<bool>,
    pub keep_default: bool,
    pub priority: u64,
    pub detected: bool,
    pub recognizer: Option<Recognizer>,
    pub mid_sentence: bool,
    /// Where the labels a date of birth counts its mentions after are read
    /// (Decision 97). `None`: every mention counts.
    pub cues: Option<Vec<Cue>>,
    pub managed: bool,
    /// A managed surname's fallback: its name, never a wording of it
    /// (Decision 100).
    pub own: Option<NameId>,
    /// A spelling the user moved to another name: the name it came from
    /// (Decision 98).
    pub seed: Option<NameRef>,
    pub automatic: bool,
    pub every_mention: bool,
    pub surname: bool,
}

/// Where a date of birth's label is read (Decision 97): before the text
/// at a position, as a label before the date is, or after it, as one after
/// the date is. Never the label's text, which may be a name's wording.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cue {
    Before(usize),
    After(usize),
}

impl Cue {
    fn at(self) -> usize {
        match self {
            Self::Before(at) | Self::After(at) => at,
        }
    }

    /// The label `text` reads here.
    fn label(self, text: &str) -> Label {
        match self {
            Self::Before(at) => Label::Before(cue_before(text, at)),
            Self::After(at) => Label::After(cue_after(text, at)),
        }
    }

    /// `labels` as positions of `text`: each at the first of `ranges`, in
    /// source order, where `text` reads it, a label before at a range's
    /// start and one after at its end. `None` when one reads at none of
    /// them: a wording saved so counts every mention, never fewer than
    /// before.
    pub fn placed(labels: &[Label], text: &str, ranges: &[Range<usize>]) -> Option<Vec<Self>> {
        let positions = |at: fn(&Range<usize>) -> usize| {
            let mut positions: Vec<usize> = (ranges.iter().map(at))
                .filter(|&at| text.is_char_boundary(at))
                .collect();
            positions.sort_unstable();
            positions.dedup();
            positions
        };
        let (starts, ends) = (positions(|r| r.start), positions(|r| r.end));
        (labels.iter())
            .map(|label| {
                let (positions, cue): (&[usize], fn(usize) -> Self) = match label {
                    Label::Before(_) => (&starts, Self::Before),
                    Label::After(_) => (&ends, Self::After),
                };
                (positions.iter())
                    .map(|&at| cue(at))
                    .find(|cue| cue.label(text) == *label)
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedMention {
    pub id: u64,
    pub wording: u64,
    pub range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedApplied {
    pub id: u64,
    pub range: Range<usize>,
    pub name: NameRef,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedAssignment {
    pub id: u64,
    pub range: Range<usize>,
    pub name: NameId,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedExclusion {
    pub id: u64,
    pub range: Range<usize>,
    /// The name whose wording it is, if any.
    pub name: Option<NameId>,
    /// Not a name; a Keep otherwise.
    pub silent: bool,
}

/// A replaced occurrence whose wording its name's table does not hold: a
/// save by name would lose what it restores to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unrecorded(pub Range<usize>);

impl std::fmt::Display for Unrecorded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("A replaced name's wording is missing from its Project's names.")
    }
}

impl std::error::Error for Unrecorded {}

/// `review` by name, over `text`: its identities' ids are names of
/// `names`, which it reads and never writes. A wording names the first of
/// its keys whose live name holds it; one only forgotten names held is left
/// out, with its mentions, and one no name holds keeps its category
/// instead. A replaced occurrence names `taken[id]`, the name its step took
/// it from, while that is the table's; a pinned one the door refused a
/// name is [`Unrecorded`].
fn by_name(
    review: &Review,
    text: &str,
    names: &dyn Names,
    taken: &HashMap<u64, Option<NameRef>>,
) -> Result<SavedReview, Unrecorded> {
    let store = &review.identities;
    // An identity's key, if the table knows it: a key the door refused to
    // number stays the review's own, and the review is written without it.
    let key = |id: u64| {
        (review.identity(id))
            .map(|i| i.key.as_str())
            .filter(|key| !key.is_empty() && names.name(key).is_some())
    };
    let variants: HashMap<u64, &Variant> = review.variants().iter().map(|v| (v.id, v)).collect();
    // The identity a wording names: a link of its own or of the spelling it
    // came from, else its seed.
    let named = |variant: &Variant| {
        let mut at = Some(variant);
        for _ in 0..=variants.len() {
            let Some(current) = at else { break };
            if let Some(target) = store.link(current.id) {
                return target;
            }
            at = (current.source_variant).and_then(|id| variants.get(&id).copied());
        }
        variant.identity
    };
    // The keys to look for a wording under: an identity's own, then those
    // merged into it.
    let merged = review.every_merged_keys();
    let keys_of = |id: u64| -> Vec<&str> {
        key(id)
            .into_iter()
            .chain(merged.get(&id).into_iter().flatten().map(String::as_str))
            .collect()
    };
    // The live name that holds `text` first; never a forgotten one.
    let refer = |keys: &[&str], text: &str| -> Option<NameRef> {
        keys.iter().find_map(|key| number(names, key, text))
    };
    let gone = |key: &&str| names.name(key).is_some_and(|view| view.forgotten);
    // A cue is read at one of the review's own ranges.
    let ranges: Vec<Range<usize>> = (review.variants().iter())
        .flat_map(|v| v.mentions.iter())
        .chain(review.candidates().iter().map(|c| &c.range))
        .chain(review.tracking.applied.iter().map(|a| &a.range))
        .chain(review.tracking.assignments.iter().map(|a| &a.range))
        .chain(review.tracking.exclusions.iter().map(|e| &e.range))
        .cloned()
        .collect();
    let numbered = |key: &str, text: &str| {
        number(names, key, text).unwrap_or(NameRef {
            name: key.to_owned(),
            wording: 0,
        })
    };
    let mut dropped = std::collections::HashSet::new();
    let wordings = (review.variants().iter())
        .filter_map(|variant| {
            // A wording is looked for first in the name it last joined, a
            // hand link's included, while that name is in its group; then,
            // for one a merge here linked, in the name it was in before.
            let target = named(variant);
            let mut keys: Vec<&str> = (review.wording_source(&variant.original))
                .map(|source| source.name.as_str())
                .filter(|source| review.in_group(target, source))
                .into_iter()
                .collect();
            keys.extend(key(variant.identity).filter(|_| store.merged(variant.id).is_some()));
            keys.extend(keys_of(target));
            keys.extend(key(variant.identity));
            let name = refer(&keys, &variant.original);
            // A forgotten name's wording: written as no name, it would come
            // back a proposal.
            if name.is_none() && keys.iter().any(gone) {
                dropped.insert(variant.id);
                return None;
            }
            // Its own name's id (Decision 100); a forgotten name is not
            // written.
            let own = (variant.own.and_then(key))
                .filter(|own| names.name(own).is_some_and(|view| !view.forgotten))
                .map(str::to_owned);
            // A user's link keeps the name it moved its spelling from.
            let linked = store.reassigned(variant.id);
            let seed = (key(variant.identity).filter(|_| linked))
                .map(|seed| numbered(seed, &variant.original));
            Some(SavedWording {
                id: variant.id,
                category: name.is_none().then_some(variant.category),
                name,
                mentions: variant.mentions.clone(),
                source: variant.source_variant,
                keep: store.kept(variant.id),
                keep_default: variant.keep_default,
                priority: variant.priority,
                detected: variant.detected,
                recognizer: variant.recognizer,
                mid_sentence: variant.mid_sentence,
                cues: (variant.cues.as_deref())
                    .and_then(|labels| Cue::placed(labels, text, &ranges)),
                managed: variant.managed,
                own,
                seed,
                automatic: store.linked_automatically(variant.id),
                every_mention: store.every_mention(variant.id),
                surname: variant.surname,
            })
        })
        .collect();
    // An occurrence restores to the wording its step took it from, of that
    // name, which a Forget since leaves as it was; else to that of the
    // live name its last step gave it.
    let mut applied = Vec::new();
    for occurrence in &review.tracking.applied {
        let last = occurrence.step.as_ref();
        let mut first = last;
        while let Some(step) = first.predecessor.as_deref() {
            first = step;
        }
        let identity = match last.identity {
            0 => first.identity,
            id => id,
        };
        // A live name's slot erased since (a narrowing, #1717) stays its
        // reference: it restores to its own name's fullest wording.
        let ours = |name: &&NameRef| {
            names.name(&name.name).is_some_and(|view| {
                view.forgotten
                    || (view.wordings.iter()).all(|(n, _)| *n != name.wording)
                    || (view.wordings.iter()).any(|(n, w)| *n == name.wording && *w == first.before)
            })
        };
        let mut keys = keys_of(identity);
        keys.extend(key(first.identity));
        let unrecorded = || Unrecorded(occurrence.range.clone());
        let taken = match taken.get(&occurrence.id) {
            Some(None) => return Err(unrecorded()),
            Some(Some(name)) => Some(name),
            None => None,
        };
        // A split off a slot a narrowing erased took the wording its
        // table holds now, which is not the original (#1732): its name,
        // one of the occurrence's group, stays its reference when no name
        // of the group holds the original.
        let split = |name: &&NameRef| keys.contains(&name.name.as_str());
        let name = (taken.filter(ours).cloned())
            .or_else(|| refer(&keys, &first.before))
            .or_else(|| taken.filter(split).cloned())
            .ok_or_else(unrecorded)?;
        applied.push(SavedApplied {
            id: occurrence.id,
            range: occurrence.range.clone(),
            name,
        });
    }
    let mut annotation_counters: Vec<(u64, u64)> = (review.candidates.counters().iter())
        .map(|(id, next)| (*id, *next))
        .collect();
    annotation_counters.sort_unstable();
    let mut owners: Vec<(NameId, NameId)> = (store.ids())
        .filter_map(|id| {
            let owner = key(review.identity(id)?.owner?)?;
            Some((key(id)?.to_owned(), owner.to_owned()))
        })
        .collect();
    owners.sort_unstable();
    owners.dedup();
    Ok(SavedReview {
        format: FORMAT,
        wordings,
        pending: (review.candidates().iter())
            .filter(|candidate| !dropped.contains(&candidate.variant))
            .map(|candidate| SavedMention {
                id: candidate.id,
                wording: candidate.variant,
                range: candidate.range.clone(),
            })
            .collect(),
        applied,
        assignments: (review.tracking.assignments.iter())
            .filter_map(|assignment| {
                Some(SavedAssignment {
                    id: assignment.id,
                    range: assignment.range.clone(),
                    name: key(assignment.identity)?.to_owned(),
                })
            })
            .collect(),
        exclusions: (review.tracking.exclusions.iter())
            .map(|exclusion| SavedExclusion {
                id: exclusion.id,
                range: exclusion.range.clone(),
                name: exclusion.identity.and_then(key).map(str::to_owned),
                silent: exclusion.silent,
            })
            .collect(),
        left_off: Vec::new(),
        owners,
        annotation_counters,
        provenance_id: review.tracking.last_id(),
        next_id: review.next_id,
        manual_priority: review.manual_priority,
        awaiting_discovery: review.awaiting_discovery,
    })
}

/// The number live name `key` holds `text` under.
pub(crate) fn number(names: &dyn Names, key: &str, text: &str) -> Option<NameRef> {
    let view = names.name(key).filter(|view| !view.forgotten)?;
    let wording = view.wordings.iter().find(|(_, w)| **w == *text)?.0;
    Some(NameRef {
        name: key.to_owned(),
        wording,
    })
}

/// The name a new mention of `wording`, of `category`, joins, as
/// [`Names::name_wordings`] answers `One` for a held wording, read without
/// writing: `None` when no live name holds it, or when holders show apart
/// (`Several`).
fn holder(door: &dyn Names, category: Category, wording: &str) -> Option<NameRef> {
    let holders: Vec<NameRef> = (door.names().into_iter())
        .filter(|view| view.category == category)
        .filter_map(|view| number(door, &view.id, wording))
        .collect();
    let mut shown: Vec<NameId> = (holders.iter())
        .filter_map(|held| Some(door.shown(&held.name)?.id))
        .collect();
    shown.sort_unstable();
    shown.dedup();
    let [root] = shown.as_slice() else {
        return None;
    };
    (holders.iter().find(|held| held.name == *root))
        .or(holders.first())
        .cloned()
}

impl Review {
    /// This review as its document keeps it, in format 3: its identities'
    /// ids are names of its door, which it reads and never writes.
    /// `text` is the text it is saved with, as `restore_names` takes it.
    pub fn save_names(&self, text: &str) -> Result<SavedReview, Unrecorded> {
        let mut saved = by_name(self, text, self.names.names.as_ref(), &self.taken())?;
        let marks = self.marks();
        let held = self.marks_hold(&marks);
        saved.left_off = (self.left_off.iter())
            .filter(|name| !held(name))
            .cloned()
            .collect();
        Ok(saved)
    }

    /// The wordings it marks now: those of its replaced occurrences, and
    /// each wording marked by hand and still proposed, not kept, that the
    /// table holds (#1451, marked by mistake). A proposal a scan or the
    /// table seeded is no mark. A host reads them before an Undo and gives
    /// them to [`Self::took_back`] after it.
    pub fn marks(&self) -> Vec<NameRef> {
        let door = self.names.names.as_ref();
        let applied =
            (self.tracking.applied.iter()).filter_map(|applied| applied.step.name.clone());
        // A mark an Undo took out of place keeps its priority: only one in
        // place counts, though a seed gives its wording mentions again.
        let by_hand = (self.variants().iter())
            .filter(|variant| !variant.kept && !variant.mentions.is_empty())
            .filter(|variant| self.mark_priority(variant) > 0)
            .filter_map(|variant| {
                let key = &self.identity(variant.identity)?.key;
                number(door, key, &variant.original)
            });
        let mut marks: Vec<NameRef> = Vec::new();
        for name in applied.chain(by_hand) {
            if !marks.contains(&name) {
                marks.push(name);
            }
        }
        marks
    }

    /// The wordings an Undo took the mark of here (Decision 55), until a
    /// mark of one again: what a host leaves out of the names it checks
    /// the open document against.
    pub fn left_off(&self) -> &[NameRef] {
        &self.left_off
    }

    /// After an Undo, with `before`, its [`Self::marks`] read before it:
    /// each wording whose every mark the Undo took back is left off
    /// (#1527 Decision 55) until a mark of it again. Called after Undo
    /// only, never after Redo or an edit: a Redo that marks it again, or a
    /// new mark, ends it with no call.
    pub fn took_back(&mut self, before: Vec<NameRef>) {
        let marks = self.marks();
        let taken: Vec<NameRef> = {
            let held = self.marks_hold(&marks);
            before.into_iter().filter(|name| !held(name)).collect()
        };
        for name in taken {
            if !self.left_off.contains(&name) {
                self.left_off.push(name);
            }
        }
    }

    /// Whether `marks`, as [`Self::marks`] reads them, mark a reference's
    /// wording: the same spelling in the same group under any reference,
    /// as readiness excuses one. A left-off wording marked again this way
    /// is left off no more: an Apply names the group's holder of a wording
    /// that a hand mark of another name in that group marked, and an Undo
    /// of the Apply leaves that hand mark in place. The marks are read
    /// once, for every reference asked.
    pub fn marks_hold<'a>(&'a self, marks: &'a [NameRef]) -> impl Fn(&NameRef) -> bool + 'a {
        let door = self.names.names.as_ref();
        let key = move |name: &NameRef| {
            let wordings = door.name(&name.name)?.wordings;
            let (_, wording) = wordings.into_iter().find(|(n, _)| *n == name.wording)?;
            Some((door.shown(&name.name)?.id, wording))
        };
        let held: Vec<_> = marks.iter().filter_map(key).collect();
        move |name| marks.contains(name) || key(name).is_some_and(|key| held.contains(&key))
    }

    /// The name each replaced occurrence's step took it from, and none
    /// for a pinned one whose name the door refused.
    fn taken(&self) -> HashMap<u64, Option<NameRef>> {
        (self.tracking.applied.iter())
            .filter(|applied| applied.step.pinned || applied.step.name.is_some())
            .map(|applied| (applied.id, applied.step.name.clone()))
            .collect()
    }

    /// Whether identity `other`'s name is one of identity `identity`'s.
    fn same_group(&self, identity: u64, other: u64) -> bool {
        (self.identity(other)).is_some_and(|other| self.in_group(identity, &other.key))
    }

    /// The keys of identity `identity`'s names: its own, then those merged
    /// into it, then those its table shows as it.
    fn group_keys(&self, identity: u64) -> Vec<String> {
        let own = self.identity(identity).map(|i| i.key.clone());
        let shown = (self.roots.iter())
            .filter(|(_, root)| **root == identity)
            .filter_map(|(id, _)| self.identity(*id).map(|i| i.key.clone()));
        (own.into_iter())
            .chain(self.merged_keys(identity))
            .chain(shown)
            .filter(|key| !key.is_empty())
            .collect()
    }

    /// Whether name `name` is one of identity `identity`'s: its own, one
    /// merged into it here, or one its door shows in its group (a merge
    /// staged under the policy before it).
    /// A name the table linked when the review was reopened is in the
    /// group the door shows it in, whatever this review merged since: a
    /// merge it followed comes apart with the door's Unmerge.
    pub(crate) fn in_group(&self, identity: u64, name: &str) -> bool {
        let door = self.names.names.as_ref();
        let shown = (self.identity(identity))
            .and_then(|identity| door.shown(&identity.key))
            .zip(door.shown(name))
            .is_some_and(|(group, shown)| group.id == shown.id);
        let own = self.identity(identity).is_some_and(|i| i.key == name);
        own || shown
            || (!self.grouped.contains(name)
                && (self.group_keys(identity).iter()).any(|key| key == name))
    }

    /// Before `plans` are committed, a replaced mention they move to a
    /// name outside its group, one none of whose names holds its wording,
    /// gives that name the wording its own name holds now, as
    /// [`Review::choose_names`] gives a pending mention's: its replacement
    /// is then saved under it (#1971). Undo takes back the mention's
    /// reference, and the wording stays (names-actions.md, Undo).
    ///
    /// A mention of a forgotten name is refused, as its New alias is
    /// ([`Review::split_wording`]), and so is a move to a name its door no
    /// longer has or forgot: each before anything is written. A write the
    /// door refuses after that is the error; a wording written before it
    /// stays, unused, as an Undo leaves one.
    pub fn name_moves(&mut self, plans: &[ReplacementPlan]) -> Result<(), String> {
        // The host reads its door's table as stored first: a Forget made
        // through another handle of the Vault counts though this review
        // has not followed it (#1989's review, finding 1).
        let door = self.names.names.clone();
        let names = self.step_names(plans);
        let mut moves = Vec::new();
        for (plan, (name, pinned)) in plans.iter().zip(names) {
            let Some(applied) = self.tracking.at(&plan.range) else {
                continue;
            };
            if self.same_group(plan.identity, applied.step.identity) {
                continue;
            }
            // A forgotten name's mention moves nowhere, even to a name
            // that holds its wording already (finding 2).
            if self.of_forgotten_name(applied) {
                return Err(crate::NAME_FORGOTTEN.into());
            }
            if name.is_some() || pinned {
                continue;
            }
            let Some(key) = (self.identity(plan.identity)).map(|i| i.key.clone()) else {
                continue;
            };
            if key.is_empty() {
                continue;
            }
            let wording = self.split_wording(applied)?;
            match door.name(&key) {
                Some(target) if target.forgotten => return Err(crate::NAME_FORGOTTEN.into()),
                Some(_) => moves.push((key, wording)),
                None => return Err("Identity is no longer available.".into()),
            }
        }
        for (key, wording) in moves {
            door.add_wording(&key, &wording)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// The name each of `plans`' steps takes its occurrence from, read
    /// without writing, and whether it is a pinned mention's (#1653). A
    /// pinned mention's step takes its pin's name, and a step after one
    /// keeps it. Otherwise a step after another keeps its name unless its
    /// wording's source, the name it took when it joined or was moved,
    /// differs and is one of the step's identity's names; and a first step
    /// takes that source, else one of its identity's names holding the
    /// wording.
    pub(crate) fn step_names(&self, plans: &[ReplacementPlan]) -> Vec<StepName> {
        let door = self.names.names.as_ref();
        let refer = |identity: u64, wording: &str| {
            (self.group_keys(identity).iter()).find_map(|key| number(door, key, wording))
        };
        // The name a proposal is of, which may show as `identity`'s.
        let own = |identity: u64, wording: &str| {
            let id = self.own_identity(self.candidates.by_original(wording)?)?;
            number(door, &self.identity(id)?.key, wording)
                .filter(|own| self.in_group(identity, &own.name))
        };
        let source = |identity: u64, wording: &str| {
            (self.wording_source(wording))
                .filter(|source| self.in_group(identity, &source.name))
                .cloned()
                .or_else(|| own(identity, wording))
        };
        (plans.iter())
            .map(|plan| {
                let occurrence = self.tracking.at(&plan.range);
                let predecessor = occurrence.map(|o| &o.step);
                let wording = predecessor.map_or(plan.before.as_ref(), |step| step.original());
                // A pin's name is the one its wording was written into;
                // none, when the door refused it, saves nothing (#1670's
                // review, finding 5).
                if let Some(pin) = (self.tracking.assignment(&plan.range))
                    .filter(|pin| self.same_group(plan.identity, pin.identity))
                {
                    return (pin.name.clone(), true);
                }
                // A step whose name, or whose identity, is still in this
                // group keeps its source: identity operations never move
                // it, even under a policy staged before them (finding 1).
                // A step moved to another name reads its wording from its
                // new group (finding 3).
                match predecessor {
                    Some(step)
                        if (step.name.as_ref())
                            .is_some_and(|name| self.in_group(plan.identity, &name.name))
                            || self.same_group(plan.identity, step.identity) =>
                    {
                        (step.name.clone(), step.pinned)
                    }
                    _ => {
                        // A split off a slot a narrowing erased holds the
                        // wording the table has now (#1732).
                        let name = source(plan.identity, wording)
                            .or_else(|| refer(plan.identity, wording))
                            .or_else(|| {
                                let now = self.applied_wording(occurrence?);
                                refer(plan.identity, &now)
                            });
                        (name, false)
                    }
                }
            })
            .collect()
    }

    /// The review `saved` holds, over `text`, the text it was saved with,
    /// its names read from `names`, the table of its document's owner.
    /// Nothing is scanned again, and undo starts afresh.
    ///
    /// A name the table forgot holds no wording here: its wordings and
    /// their mentions, occurrence overrides and owner pairs are dropped, as
    /// a Forget drops them from an open review. Its replaced occurrences
    /// stay, and restore to their alias.
    pub fn restore_names(
        saved: SavedReview,
        text: &str,
        names: Arc<dyn Names>,
        history: u64,
    ) -> Result<Self, RestoreError> {
        let taken: HashMap<u64, NameRef> = (saved.applied.iter())
            .map(|applied| (applied.id, applied.name.clone()))
            .collect();
        let left_off = saved.left_off.clone();
        let (mut review, proposals) = saved.open(text, names, history)?;
        review.left_off = left_off;
        // Each step is its occurrence's own.
        for applied in &mut review.tracking.applied {
            let mut step = applied.step.as_ref().clone();
            step.name = taken.get(&applied.id).cloned();
            applied.step = Arc::new(step);
        }
        review.regroup();
        // Each pin's name is the one of its identity's names holding its
        // wording: its own, else the one merged into it that it was
        // pinned under (#1670's review, finding 2).
        let door = review.names.names.clone();
        let names: Vec<Option<NameRef>> = (review.tracking.assignments.iter())
            .map(|pin| {
                let wording = match review.tracking.at(&pin.range) {
                    Some(applied) => applied.step.original(),
                    None => text.get(pin.range.clone())?,
                };
                (review.group_keys(pin.identity).iter())
                    .find_map(|key| number(door.as_ref(), key, wording))
            })
            .collect();
        for (pin, name) in review.tracking.assignments.iter_mut().zip(names) {
            pin.name = name;
        }
        // Each proposal takes a name (#1653, item 6): the one name that
        // holds its wording already, which a review of the same document
        // reopened before gave it, else a new one, as discovery names a
        // wording it finds; a name this review has already, its identity
        // (#1670's review, finding 6). Each spelling it has is the name's
        // wording, as discovery remembers a spelling it finds of a known
        // identity.
        for (id, category, wordings) in &proposals {
            let door = review.names.names.clone();
            let held = holder(door.as_ref(), *category, &wordings[0].1);
            let id = match held
                .as_ref()
                .and_then(|held| review.identity_by_key(&held.name))
            {
                Some(existing) => {
                    for (variant, _) in wordings {
                        (review.link_variant(*variant, existing))
                            .map_err(|_| RestoreError::Mismatch)?;
                    }
                    existing
                }
                None => {
                    let held = held
                        .and_then(|held| Some((held.name.clone(), door.name(&held.name)?.alias)));
                    let (key, alias) = match held {
                        Some(held) => held,
                        None => review.issue(*category, Some(&wordings[0].1)),
                    };
                    let identity = Identity {
                        id: *id,
                        key,
                        alias,
                        category: *category,
                        owner: None,
                        custom_alias: false,
                    };
                    review.identities.add(identity, door.as_ref());
                    *id
                }
            };
            for (_, wording) in &wordings[1..] {
                review.remember_normalized(wording, *category, id);
            }
        }
        if !proposals.is_empty() {
            review.sync_identity_variants();
        }
        review.regroup();
        Ok(review)
    }

    /// Its names follow the groups its door's table has now: one merged
    /// into another, there or elsewhere since, shows as its group; one
    /// unmerged or forgotten shows as itself (#1696).
    pub fn regroup(&mut self) {
        self.drop_undone_links();
        let door = self.names.names.clone();
        let groups: Vec<(u64, String, NameView)> = (self.identities.ids())
            .filter_map(|id| {
                let key = self.identity(id)?.key.clone();
                let group = door.shown(&key).filter(|group| group.id != key)?;
                Some((id, key, group))
            })
            .collect();
        self.grouped = groups.iter().map(|(_, key, _)| key.clone()).collect();
        let before = std::mem::take(&mut self.roots);
        let mut roots = BTreeMap::new();
        for (id, _, group) in groups {
            let root = match self.identity_by_key(&group.id) {
                Some(root) => root,
                // Its text holds only the linked name's wordings.
                None => self.add_identity(group.category, None, group.id, group.alias),
            };
            roots.insert(id, root);
        }
        if roots != before {
            self.revision.advance();
            self.roots = roots;
            self.sync_identity_variants();
        } else {
            self.roots = before;
        }
        // Each place already replaced is the identity its own name shows
        // as in the table now, read again each time: a regroup takes back
        // its own move once the table undoes the link. One with no name
        // here, a forgotten one or none that reads, follows its
        // identity's group. Its identities are walked once, and each name
        // read from the door once, however many places it has.
        let by_key = self.identities_by_key();
        let read = |key: &str| by_key.get(key).copied();
        let mut own_of: HashMap<&str, Option<u64>> = HashMap::new();
        let identities: Vec<u64> = (self.tracking.applied.iter())
            .map(|applied| {
                let step = &applied.step;
                let own = (step.name.as_ref()).and_then(|name| {
                    *(own_of.entry(name.name.as_str())).or_insert_with(|| {
                        let known = door.name(&name.name).is_some_and(|n| !n.forgotten);
                        known.then(|| {
                            (door.shown(&name.name))
                                .and_then(|group| read(&group.id))
                                .or_else(|| read(&name.name))
                        })?
                    })
                });
                own.unwrap_or_else(|| self.shown_as(step.identity))
            })
            .collect();
        for (applied, identity) in self.tracking.applied.iter_mut().zip(identities) {
            if applied.step.identity != identity {
                Arc::make_mut(&mut applied.step).identity = identity;
                self.revision.advance();
            }
        }
    }

    /// For each replaced occurrence whose text is not the alias of the
    /// name it shows as, the edit that makes it so. A forgotten name shows
    /// as itself.
    pub fn render(&self, text: &str) -> Vec<(Range<usize>, String)> {
        let door = self.names.names.as_ref();
        (self.tracking.applied.iter())
            .filter_map(|applied| {
                let mut first = applied.step.as_ref();
                while let Some(step) = first.predecessor.as_deref() {
                    first = step;
                }
                let id = match applied.step.identity {
                    0 => first.identity,
                    id => id,
                };
                let identity = self.identity(id)?;
                let alias = door.shown(&identity.key)?.alias;
                (text.get(applied.range.clone())? != alias).then(|| (applied.range.clone(), alias))
            })
            .collect()
    }
}

impl SavedReview {
    /// The record as stored over `text`, before a translation rewrites its
    /// replaced occurrences: its format first, then [`Self::check`], then
    /// each wording's mentions, and its pending ones, reading one text, as
    /// a restore asks of them. A translation would make a range over more
    /// than an alias, or mentions over parts of one, agree (Codex on #1731,
    /// P2 5; on #1739).
    pub fn check_stored(&self, text: &str) -> Result<(), RestoreError> {
        if self.format > FORMAT {
            return Err(RestoreError::Newer(self.format));
        }
        self.check(text)?;
        for wording in &self.wordings {
            let pending = (self.pending.iter())
                .filter(|mention| mention.wording == wording.id)
                .map(|mention| &mention.range);
            let mut read =
                (wording.mentions.iter().chain(pending)).map(|range| text.get(range.clone()));
            if let Some(first) = read.next()
                && !(first.is_some() && read.all(|other| other == first))
            {
                return Err(RestoreError::Mismatch);
            }
        }
        Ok(())
    }

    /// Every range lies on `text`'s character boundaries, each list is in
    /// source order, replaced occurrences do not overlap and each holds an
    /// alias, and wordings are one each and their spellings end.
    fn check(&self, text: &str) -> Result<(), RestoreError> {
        let ordered = |ranges: Vec<&Range<usize>>| {
            ranges.iter().all(|range| fits(text, range))
                && ranges.windows(2).all(|pair| pair[0].start <= pair[1].start)
        };
        let wordings: HashMap<u64, &SavedWording> =
            self.wordings.iter().map(|w| (w.id, w)).collect();
        let source_ends = |wording: &SavedWording| {
            let mut at = wording.source;
            for _ in 0..wordings.len() {
                match at.and_then(|id| wordings.get(&id)) {
                    Some(seed) => at = seed.source,
                    None => return true,
                }
            }
            false
        };
        let ok = wordings.len() == self.wordings.len()
            && self.wordings.iter().all(|wording| {
                source_ends(wording)
                    && wording.mentions.iter().all(|range| fits(text, range))
                    && (wording.cues.iter().flatten()).all(|cue| text.is_char_boundary(cue.at()))
            })
            && self
                .pending
                .iter()
                .all(|m| wordings.contains_key(&m.wording))
            && ordered(self.pending.iter().map(|m| &m.range).collect())
            && ordered(self.applied.iter().map(|a| &a.range).collect())
            && ordered(self.assignments.iter().map(|a| &a.range).collect())
            && ordered(self.exclusions.iter().map(|e| &e.range).collect())
            && (self.applied.windows(2)).all(|pair| pair[0].range.end <= pair[1].range.start)
            && (self.applied.iter()).all(|applied| {
                text.get(applied.range.clone())
                    .is_some_and(valid_replacement)
            });
        ok.then_some(()).ok_or(RestoreError::Mismatch)
    }

    /// The review it holds over `text`, at editor history state `history`,
    /// its door `names`: an identity for each name it refers to and each
    /// name those show as, numbered from `next_id`, and one for each
    /// proposal's wordings, which `restore_names` names.
    fn open(
        self,
        text: &str,
        names: Arc<dyn Names>,
        history: u64,
    ) -> Result<(Review, Vec<Proposal>), RestoreError> {
        let door = names.clone();
        let names = door.as_ref();
        if self.format > FORMAT {
            return Err(RestoreError::Newer(self.format));
        }
        self.check(text)?;
        let at = |range: &Range<usize>| text[range.clone()].to_owned();
        // Every id is a name of the table.
        let mut views: HashMap<NameId, NameView> = HashMap::new();
        let referred = (self.wordings.iter())
            .flat_map(|w| (w.name.iter().chain(&w.seed).map(|r| &r.name)).chain(&w.own))
            .chain(self.applied.iter().map(|a| &a.name.name))
            .chain(self.assignments.iter().map(|a| &a.name))
            .chain(self.exclusions.iter().filter_map(|e| e.name.as_ref()))
            .chain(self.owners.iter().flat_map(|(a, b)| [a, b]))
            .chain(self.left_off.iter().map(|r| &r.name));
        for id in referred {
            if !views.contains_key(id) {
                let view = names
                    .name(id)
                    .ok_or_else(|| RestoreError::UnknownName(id.clone()))?;
                views.insert(id.clone(), view);
            }
        }
        let live = |id: &NameId| views.get(id).is_some_and(|v| !v.forgotten);
        let wording_of = |r: &NameRef| -> Result<String, RestoreError> {
            let view = &views[&r.name];
            (view.wordings.iter())
                .find(|(n, _)| *n == r.wording)
                .map(|(_, w)| w.to_string())
                .ok_or(RestoreError::Mismatch)
        };
        // A live name's slot a narrowing erased (#1717); a forgotten name's
        // are all erased, and it keeps its alias.
        let erased = |r: &NameRef| {
            live(&r.name) && (views[&r.name].wordings.iter()).all(|(n, _)| *n != r.wording)
        };
        // An erased slot stands for its own name's fullest wording, never
        // another of its group's: that is another person (the read of
        // ba9332e3). Its name holding none (a move before #1992 brought
        // none), it keeps its alias, as a forgotten name's does.
        let primary = |r: &NameRef| -> String {
            let view = &views[&r.name];
            crate::restore::own_primary(view).map_or_else(|| view.alias.clone(), |w| w.to_string())
        };
        let mut store = Store {
            names,
            referred: &views,
            read: HashMap::new(),
            roots: HashMap::new(),
            ids: BTreeMap::new(),
            proposals: Vec::new(),
            next_id: self.next_id,
        };
        let mut awaiting_discovery = self.awaiting_discovery;
        // The wordings it keeps, with their text: the text at their first
        // mention, else their name's. One of a forgotten name is dropped.
        // One with no name is a proposal, rebuilt from its mentions, else
        // its pending ones, and category (#1653, item 6); with neither,
        // discovery looks again. An edit before discovery settles leaves a
        // proposal no mentions but its pending ones.
        let mut kept: Vec<(&SavedWording, String)> = Vec::new();
        for wording in &self.wordings {
            let pending = (self.pending.iter())
                .find(|mention| mention.wording == wording.id)
                .map(|mention| &mention.range);
            let first = wording
                .mentions
                .first()
                .or(pending.filter(|_| wording.name.is_none()));
            let original = match (&wording.name, first) {
                (Some(name), _) if !live(&name.name) => continue,
                // Its wording erased since: discovery looks again, and
                // proposes no wider span than the narrowed one.
                (Some(name), _) if erased(name) => {
                    awaiting_discovery = true;
                    continue;
                }
                (Some(_), Some(range)) => at(range),
                (Some(name), None) => wording_of(name)?,
                (None, Some(range)) if wording.category.is_some() => at(range),
                (None, _) => {
                    awaiting_discovery |= !wording.mentions.is_empty();
                    continue;
                }
            };
            if !(wording.mentions.iter()).all(|range| text[range.clone()] == original) {
                return Err(RestoreError::Mismatch);
            }
            kept.push((wording, original));
        }
        let texts: HashMap<u64, &str> = kept.iter().map(|(w, t)| (w.id, t.as_str())).collect();
        let pending: Vec<Candidate> = (self.pending.iter())
            .filter(|m| texts.contains_key(&m.wording))
            .map(|m| Candidate {
                id: m.id,
                variant: m.wording,
                range: m.range.clone(),
            })
            .collect();
        if !(pending.iter()).all(|c| text[c.range.clone()] == *texts[&c.variant]) {
            return Err(RestoreError::Mismatch);
        }
        // Each kept wording names its own name's identity; one the user or
        // propagation linked follows the policy to it. The name it shows as
        // is the table's, read by `regroup`.
        let (mut keep, mut automatic, mut every_mention) = (Vec::new(), Vec::new(), Vec::new());
        let mut variants = Vec::new();
        let mut targets: HashMap<u64, (u64, u64)> = HashMap::new();
        // Each named wording's source is the name it was saved under: the
        // name it last joined, a hand link's included.
        let mut sources: Vec<(Arc<str>, NameRef)> = Vec::new();
        for (wording, original) in &kept {
            if let Some(name) = &wording.name {
                sources.push((original.as_str().into(), name.clone()));
            }
            let (own, target, category, replacement) = match &wording.name {
                Some(name) => {
                    let named = store.identity(&name.name);
                    // A spelling the user moved keeps its seed, so the
                    // policy links it to the name it shows as.
                    let own = (wording.seed.as_ref())
                        .filter(|seed| live(&seed.name))
                        .map_or(named, |seed| store.identity(&seed.name));
                    let root = store.root(&name.name);
                    let shown = store.view(&root);
                    (own, named, shown.category, shown.alias)
                }
                None => {
                    let category = wording.category.expect("a proposal keeps its category");
                    let own = store.proposal(category, original);
                    (own, own, category, String::new())
                }
            };
            targets.insert(wording.id, (own, target));
            variants.push(Variant {
                id: wording.id,
                original: original.as_str().into(),
                identity: own,
                category,
                replacement,
                mentions: wording.mentions.clone(),
                source_variant: wording.source,
                kept: wording.keep.unwrap_or(wording.keep_default),
                keep_default: wording.keep_default,
                priority: wording.priority,
                detected: wording.detected,
                recognizer: wording.recognizer,
                mid_sentence: wording.mid_sentence,
                cues: (wording.cues.as_ref())
                    .map(|cues| cues.iter().map(|cue| cue.label(text)).collect()),
                managed: wording.managed,
                own: (wording.own.as_ref())
                    .filter(|own| live(own))
                    .map(|own| store.identity(own)),
                surname: wording.surname,
            });
            if let Some(kept) = wording.keep {
                keep.push((wording.id, kept));
            }
            if wording.automatic {
                automatic.push(wording.id);
            }
            if wording.every_mention {
                every_mention.push(wording.id);
            }
        }
        let links = links(&kept, &targets);
        // A replaced occurrence restores to its name's wording, or, the
        // name forgotten, to its own alias, which it shows as; its text may
        // still be the alias of a group it left (render's edit).
        let mut applied = Vec::new();
        for occurrence in &self.applied {
            let alias = at(&occurrence.range);
            let before = if erased(&occurrence.name) {
                primary(&occurrence.name)
            } else if live(&occurrence.name.name) {
                wording_of(&occurrence.name)?
            } else {
                views[&occurrence.name.name].alias.clone()
            };
            let identity = store.identity(&occurrence.name.name);
            let category = views[&occurrence.name.name].category;
            // Text that is the alias of the group a merged name shows as
            // was a merge's edit: a step on the group after the name's
            // own, as the merge leaves it, so the name claims no alias of
            // its group's.
            let root = store.root(&occurrence.name.name);
            let own = &views[&occurrence.name.name].alias;
            let step = |identity, before: &str, after: &str, predecessor| {
                Arc::new(tracking::Step {
                    identity,
                    before: before.into(),
                    after: after.into(),
                    category,
                    predecessor,
                    name: None,
                    pinned: false,
                })
            };
            let merged =
                root != occurrence.name.name && alias == store.view(&root).alias && alias != *own;
            let step = match merged {
                true => {
                    let first = step(identity, &before, own, None);
                    step(store.identity(&root), own, &alias, Some(first))
                }
                false => step(identity, &before, &alias, None),
            };
            applied.push(tracking::Applied {
                id: occurrence.id,
                range: occurrence.range.clone(),
                step,
            });
        }
        let assignments = (self.assignments.iter())
            .filter(|a| live(&a.name))
            .map(|a| tracking::Assignment {
                id: a.id,
                range: a.range.clone(),
                identity: store.identity(&a.name),
                name: None,
            })
            .collect();
        let exclusions = (self.exclusions.iter())
            .map(|e| tracking::Exclusion {
                id: e.id,
                range: e.range.clone(),
                original: at(&e.range).into(),
                identity: (e.name.as_ref())
                    .filter(|name| live(name))
                    .map(|name| store.identity(name)),
                silent: e.silent,
            })
            .collect();
        // An owner reads as the name it shows as, while the pair is one
        // `set_owner` allows: no Person or Organization, owned by one.
        let party = |c: Category| matches!(c, Category::Person | Category::Organization);
        let mut owners: HashMap<u64, u64> = HashMap::new();
        for (name, owner) in &self.owners {
            if live(name) && live(owner) {
                let (shown, root) = (store.root(name), store.root(owner));
                if party(store.view(&shown).category) || !party(store.view(&root).category) {
                    continue;
                }
                let id = store.identity(name);
                owners.insert(id, store.identity(&root));
            }
        }
        let mut normalized: Vec<(Category, String, u64)> = (variants.iter())
            .map(|v| {
                let (_, target) = targets[&v.id];
                (
                    v.category,
                    normalization_key(&v.original, v.category),
                    target,
                )
            })
            .collect();
        normalized.sort_by(|a, b| (a.0 as u8, &a.1, a.2).cmp(&(b.0 as u8, &b.1, b.2)));
        normalized.dedup();
        let ids = std::mem::take(&mut store.ids);
        let mut identities: Vec<Identity> = (ids.into_iter())
            .map(|(id, key)| {
                let view = store.view(&key);
                Identity {
                    id,
                    alias: view.alias,
                    category: view.category,
                    owner: owners.get(&id).copied(),
                    key,
                    custom_alias: view.custom,
                }
            })
            .collect();
        // A proposal's identity has no name yet: `restore_names` gives it
        // one, as discovery gives a wording it finds.
        // Each with its wordings and the variants that spell them.
        let mut proposals: Vec<Proposal> = (store.proposals.iter())
            .map(|&(id, category, _)| {
                let wordings = (variants.iter())
                    .filter(|v| v.identity == id)
                    .map(|v| (v.id, v.original.to_string()));
                (id, category, wordings.collect::<Vec<_>>())
            })
            .collect();
        identities.extend(proposals.iter().map(|&(id, category, _)| Identity {
            id,
            alias: String::new(),
            category,
            owner: None,
            key: String::new(),
            custom_alias: false,
        }));
        let mut review = Review {
            source: text.into(),
            candidates: Candidates::restored(
                variants,
                pending,
                self.annotation_counters.into_iter().collect(),
            ),
            tracking: tracking::Tracking::restored(
                applied,
                assignments,
                exclusions,
                self.provenance_id,
                history,
            ),
            identities: IdentityStore::restored(
                identities,
                links,
                keep,
                automatic,
                every_mention,
                normalized,
                sources,
            ),
            text_tokens: crate::discovery::alias_tokens(text),
            discovery_version: 0,
            names: Default::default(),
            next_id: store.next_id,
            manual_priority: self.manual_priority,
            revision: Default::default(),
            awaiting_discovery,
            scanned: Default::default(),
            grouped: Default::default(),
            roots: Default::default(),
            left_off: Vec::new(),
        };
        review.set_names(door);
        review.sync_identity_variants();
        // Saved from this text: it counts as scanned, unless the caller
        // knows it may not be (`Review::owe_whole_text`).
        review.mark_scanned();
        if review.awaiting_discovery {
            review.refresh(text);
        }
        proposals.retain(|(_, _, wordings)| !wordings.is_empty());
        Ok((review, proposals))
    }

    /// This review moved by `by` into a table where `alias` gives a name's
    /// alias, with `text`, the text it was saved with, as it reads there:
    /// each reference mapped, each replaced occurrence given its name's
    /// alias there and later positions moved by the difference. A Keep or
    /// Not a name whose name did not come keeps no name, an owner pair
    /// stays only when both its names came, and nothing is left off.
    pub fn translated(
        mut self,
        text: &str,
        by: &Translation,
        alias: &dyn Fn(&str) -> Option<String>,
    ) -> (SavedReview, String) {
        let name = |id: &NameId| by.names.get(id).cloned().unwrap_or_else(|| id.clone());
        let reference = |r: &NameRef| {
            (by.wordings.get(r).cloned()).unwrap_or_else(|| NameRef {
                name: name(&r.name),
                wording: r.wording,
            })
        };
        // The label each cue reads before the move: an alias the move
        // rewrites never becomes one (Decision 97).
        let labels: Vec<Option<Vec<Label>>> = (self.wordings.iter())
            .map(|wording| {
                (wording.cues.as_ref()).map(|cues| cues.iter().map(|cue| cue.label(text)).collect())
            })
            .collect();
        for wording in &mut self.wordings {
            wording.name = wording.name.as_ref().map(reference);
            wording.own = wording.own.as_ref().map(name);
            wording.seed = wording.seed.as_ref().map(reference);
        }
        // Each occurrence's new text, in source order.
        let mut edits: Vec<(Range<usize>, String)> = Vec::new();
        for applied in &mut self.applied {
            applied.name = reference(&applied.name);
            if let Some(alias) = alias(&applied.name.name)
                && text.get(applied.range.clone()) != Some(alias.as_str())
            {
                edits.push((applied.range.clone(), alias));
            }
        }
        for assignment in &mut self.assignments {
            assignment.name = name(&assignment.name);
        }
        for exclusion in &mut self.exclusions {
            exclusion.name = (exclusion.name.as_ref()).and_then(|id| by.names.get(id).cloned());
        }
        self.owners
            .retain(|(a, b)| by.names.contains_key(a) && by.names.contains_key(b));
        for (a, b) in &mut self.owners {
            *a = name(a);
            *b = name(b);
        }
        self.left_off.clear();
        let mut moved = String::with_capacity(text.len());
        let mut from = 0;
        for (range, alias) in &edits {
            moved.push_str(&text[from..range.start]);
            moved.push_str(alias);
            from = range.end;
        }
        moved.push_str(&text[from..]);
        let lengths: Vec<(Range<usize>, usize)> = (edits.iter())
            .map(|(range, alias)| (range.clone(), alias.len()))
            .collect();
        let shift = |range: &mut Range<usize>| {
            *range = moved_to(&lengths, range.start, false)..moved_to(&lengths, range.end, true);
        };
        for wording in &mut self.wordings {
            wording.mentions.iter_mut().for_each(shift);
            for cue in wording.cues.iter_mut().flatten() {
                *cue = match *cue {
                    Cue::Before(at) => Cue::Before(moved_to(&lengths, at, false)),
                    Cue::After(at) => Cue::After(moved_to(&lengths, at, true)),
                };
            }
        }
        self.pending.iter_mut().for_each(|m| shift(&mut m.range));
        self.applied.iter_mut().for_each(|a| shift(&mut a.range));
        self.assignments
            .iter_mut()
            .for_each(|a| shift(&mut a.range));
        self.exclusions.iter_mut().for_each(|e| shift(&mut e.range));
        // A cue still reading its label where it moved stays; else its
        // label is placed again, as a restore places one; one the moved
        // text reads nowhere leaves the wording no cues, so it counts
        // every mention.
        let ranges: Vec<Range<usize>> = (self.wordings.iter())
            .flat_map(|w| w.mentions.iter())
            .chain(self.pending.iter().map(|c| &c.range))
            .chain(self.applied.iter().map(|a| &a.range))
            .chain(self.assignments.iter().map(|a| &a.range))
            .chain(self.exclusions.iter().map(|e| &e.range))
            .cloned()
            .collect();
        for (wording, labels) in self.wordings.iter_mut().zip(labels) {
            let (Some(cues), Some(labels)) = (&wording.cues, labels) else {
                continue;
            };
            let reads = (cues.iter().zip(&labels)).all(|(cue, label)| cue.label(&moved) == *label);
            if !reads {
                wording.cues = Cue::placed(&labels, &moved, &ranges);
            }
        }
        (self, moved)
    }
}

/// Where position `at` lands after `edits` (ranges in source order, with
/// their new lengths): moved by every edit before it; inside one, at its
/// start, or its end for the `end` of a range.
fn moved_to(edits: &[(Range<usize>, usize)], at: usize, end: bool) -> usize {
    let mut delta = 0isize;
    for (range, len) in edits {
        if range.end <= at {
            delta += *len as isize - range.len() as isize;
        } else if at <= range.start {
            break;
        } else {
            let start = range.start.saturating_add_signed(delta);
            return if end { start + len } else { start };
        }
    }
    at.saturating_add_signed(delta)
}

/// The policy's links: a wording's own where the identity its spelling
/// leads to is not the one it shows as, or where propagation made it.
/// Seeds come before the spellings that follow them.
fn links(kept: &[(&SavedWording, String)], targets: &HashMap<u64, (u64, u64)>) -> Vec<(u64, u64)> {
    let sources: HashMap<u64, Option<u64>> = kept.iter().map(|(w, _)| (w.id, w.source)).collect();
    let depth = |id: u64| {
        std::iter::successors(Some(id), |id| sources.get(id).copied().flatten())
            .take(sources.len() + 1)
            .count()
    };
    let mut order: Vec<&SavedWording> = kept.iter().map(|(w, _)| *w).collect();
    order.sort_by_key(|w| (depth(w.id), w.id));
    let mut links: BTreeMap<u64, u64> = BTreeMap::new();
    for wording in order {
        let (own, target) = targets[&wording.id];
        // What the policy gives it now: the first link along its spelling.
        let followed =
            std::iter::successors(Some(wording.id), |id| sources.get(id).copied().flatten())
                .take(sources.len() + 1)
                .find_map(|id| links.get(&id).copied())
                .unwrap_or(own);
        // A user link keeps its seed (Decision 98), so one back to its seed
        // stays the user's choice though the policy would give the same.
        if followed != target || wording.automatic || wording.seed.is_some() {
            links.insert(wording.id, target);
        }
    }
    links.into_iter().collect()
}

/// A proposal's identity, its category, and its wordings with the variants
/// that spell them: no name holds them yet.
type Proposal = (u64, Category, Vec<(u64, String)>);

/// The identities a restore makes: one per name, numbered from the saved
/// review's next id in the order they are asked for.
struct Store<'a> {
    names: &'a dyn Names,
    /// The names the saved review refers to.
    referred: &'a HashMap<NameId, NameView>,
    /// Others read since: the names those show as.
    read: HashMap<NameId, NameView>,
    /// A name → the name it shows as.
    roots: HashMap<NameId, NameId>,
    ids: BTreeMap<u64, NameId>,
    /// The identities of proposals, which have no name yet, by their
    /// wordings' normalized text.
    proposals: Vec<(u64, Category, String)>,
    next_id: u64,
}

impl Store<'_> {
    fn identity(&mut self, name: &NameId) -> u64 {
        if let Some((id, _)) = self.ids.iter().find(|(_, key)| *key == name) {
            return *id;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.ids.insert(id, name.clone());
        id
    }

    /// The identity of a proposal of `wording` in `category`: one for
    /// each normalized wording, as discovery gives them.
    fn proposal(&mut self, category: Category, wording: &str) -> u64 {
        let normalized = normalization_key(wording, category);
        if let Some((id, ..)) =
            (self.proposals.iter()).find(|(_, c, n)| *c == category && *n == normalized)
        {
            return *id;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.proposals.push((id, category, normalized));
        id
    }

    /// The name `name` shows as.
    fn root(&mut self, name: &NameId) -> NameId {
        if let Some(root) = self.roots.get(name) {
            return root.clone();
        }
        let root = match self.names.shown(name) {
            Some(view) => {
                let root = view.id.clone();
                self.read.entry(root.clone()).or_insert(view);
                root
            }
            None => name.clone(),
        };
        self.roots.insert(name.clone(), root.clone());
        root
    }

    /// `name` as the table holds it: one the review refers to, or one
    /// another shows as.
    fn view(&self, name: &NameId) -> NameView {
        (self.referred.get(name))
            .or_else(|| self.read.get(name))
            .cloned()
            .expect("a name the table answered for")
    }
}

/// Why a saved review cannot be reopened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestoreError {
    /// Written by a newer mdoc, in this format.
    Newer(u32),
    /// Its ranges or references do not fit the text it was given.
    Mismatch,
    /// It refers to this name, which the table it was opened with lacks.
    UnknownName(crate::names::NameId),
}

impl fmt::Display for RestoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Newer(_) => f.write_str("This review was saved by a newer mdoc."),
            Self::Mismatch => f.write_str("The saved review does not match the document."),
            Self::UnknownName(_) => {
                f.write_str("The saved review refers to a name its Project does not hold.")
            }
        }
    }
}

impl std::error::Error for RestoreError {}

/// `range` lies on `source`'s character boundaries.
fn fits(source: &str, range: &Range<usize>) -> bool {
    range.start <= range.end
        && source.is_char_boundary(range.start)
        && source.is_char_boundary(range.end)
}

#[cfg(test)]
#[path = "saved_tests.rs"]
mod tests;
