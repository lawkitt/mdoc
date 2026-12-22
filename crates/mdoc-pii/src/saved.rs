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
    names::{NameId, NameRef, NameView, Names, WordingId},
    tracking::{self, ReplacementPlan, StepName},
    valid_replacement,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt,
    ops::Range,
    sync::Arc,
};

/// The format this build writes. A newer one is refused, never guessed at.
pub const FORMAT: u32 = 4;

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
    pub every_mention: bool,
    pub surname: bool,
    /// The name it stands for here, when `name`, whose words it reads,
    /// is another's: a form this document joined to its one full name
    /// there, the table left as it was (#2006). A move admits no wording
    /// through it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form_of: Option<NameId>,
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
    /// As [`SavedWording::form_of`]: whose it was replaced as, when `name`
    /// only holds its words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form_of: Option<NameId>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedAssignment {
    pub id: u64,
    pub range: Range<usize>,
    /// Its own name, not the one it shows as.
    pub name: NameId,
    /// The wording it was given that name with; `None` when the table
    /// refused to take it.
    pub wording: Option<WordingId>,
    /// mdoc put the name there itself ([`tracking::Assignment::restored`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub restored: bool,
}

/// A place where a text made by restoring aliases has a name's wording:
/// its range there, and whose it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoredPlace {
    pub range: Range<usize>,
    pub name: NameRef,
}

impl SavedReview {
    /// The review `text` starts with when mdoc restored it: each of
    /// `places`, in source order, is a proposal of its name, whatever
    /// letters stand beside it (#2082). Nothing in it counts as scanned.
    pub fn of_restored(text: &str, places: Vec<RestoredPlace>) -> Self {
        let mut review = Self {
            awaiting_discovery: true,
            ..Self::default()
        };
        let mut wordings: HashMap<&str, usize> = HashMap::new();
        for RestoredPlace { range, name } in places {
            let Some(words) = text.get(range.clone()) else {
                continue;
            };
            // One wording for its text, whoever has it: the pin says whose
            // each place is.
            let at = *wordings.entry(words).or_insert_with(|| {
                review.next_id += 1;
                review.wordings.push(SavedWording {
                    id: review.next_id,
                    name: Some(name.clone()),
                    category: None,
                    mentions: Vec::new(),
                    source: None,
                    keep: None,
                    keep_default: false,
                    priority: 0,
                    detected: false,
                    recognizer: None,
                    mid_sentence: false,
                    cues: None,
                    managed: false,
                    own: None,
                    every_mention: false,
                    surname: false,
                    form_of: None,
                });
                review.wordings.len() - 1
            });
            review.wordings[at].mentions.push(range.clone());
            review.next_id += 1;
            review.pending.push(SavedMention {
                id: review.next_id,
                wording: review.wordings[at].id,
                range: range.clone(),
            });
            review.provenance_id += 1;
            review.assignments.push(SavedAssignment {
                id: review.provenance_id,
                range,
                name: name.name,
                wording: Some(name.wording),
                restored: true,
            });
        }
        review
    }

    /// Whether it holds only what [`Self::of_restored`] gave it and the
    /// names its table proposes: no scan found, and nobody decided, anything
    /// in it yet.
    pub fn only_restored(&self) -> bool {
        self.assignments.iter().any(|pin| pin.restored)
            && self.assignments.iter().all(|pin| pin.restored)
            && self.applied.is_empty()
            && self.exclusions.is_empty()
            && (self.wordings.iter())
                .all(|wording| !wording.detected && wording.priority == 0 && wording.keep.is_none())
    }

    /// Its places mdoc put a name back at itself that nothing decides: not
    /// replaced, kept, nor Not a name. Such a text is never Ready, also
    /// where no proposal can stand (code, a link's address).
    pub fn undecided(&self) -> impl Iterator<Item = &SavedAssignment> {
        let covers =
            |at: &Range<usize>, range: &Range<usize>| at.start < range.end && range.start < at.end;
        let kept = |pin: &SavedAssignment| {
            (self.wordings.iter()).any(|wording| {
                let whose = wording.name.as_ref();
                wording.keep == Some(true)
                    && whose.is_some_and(|n| {
                        n.name == pin.name && Some(&n.wording) == pin.wording.as_ref()
                    })
            })
        };
        (self.assignments.iter()).filter(move |pin| {
            pin.restored
                && !kept(pin)
                && !(self.applied.iter()).any(|applied| covers(&applied.range, &pin.range))
                && !(self.exclusions.iter()).any(|e| covers(&e.range, &pin.range))
        })
    }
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
    // The keys to look for a wording under: an identity's own, then those
    // merged into it.
    let mut groups: HashMap<u64, Vec<String>> = HashMap::new();
    for id in store.ids() {
        groups.insert(id, review.merged_keys(id));
    }
    let keys_of = |id: u64| -> Vec<&str> {
        key(id)
            .into_iter()
            .chain(groups.get(&id).into_iter().flatten().map(String::as_str))
            .collect()
    };
    // The live name that holds `text` first; never a forgotten one.
    let refer = |keys: &[&str], text: &str| -> Option<NameRef> {
        keys.iter().find_map(|key| number(names, key, text))
    };
    let gone = |key: &&str| names.name(key).is_some_and(|view| view.forgotten);
    let held_by = |category: Category, text: &str| holder(names, category, text);
    // A cue is read at one of the review's own ranges.
    let ranges: Vec<Range<usize>> = (review.variants().iter())
        .flat_map(|v| v.mentions.iter())
        .chain(review.candidates().iter().map(|c| &c.range))
        .chain(review.tracking.applied.iter().map(|a| &a.range))
        .chain(review.tracking.assignments.iter().map(|a| &a.range))
        .chain(review.tracking.exclusions.iter().map(|e| &e.range))
        .cloned()
        .collect();
    let mut dropped = std::collections::HashSet::new();
    let wordings = (review.variants().iter())
        .filter_map(|variant| {
            // Its own name's, else its group's that holds it.
            let own = review.own_identity(variant.id).unwrap_or(variant.identity);
            let keys = keys_of(own);
            let name = refer(&keys, &variant.original);
            // A form joined here to a name that lacks its words reads them
            // by the name that holds them (#2006).
            let (name, form_of) = match name {
                None if review.joined_apart(variant) => (
                    held_by(variant.category, &variant.original),
                    key(own).map(str::to_owned),
                ),
                name => (name, None),
            };
            let form_of = form_of.filter(|_| name.is_some());
            // A forgotten name's wording goes with it, unless the text shows
            // it and the user kept none of it: written as no name, it comes
            // back a proposal, marked by hand or not (#1996).
            let decided = || {
                store.kept(variant.id) == Some(true)
                    || variant.mentions.is_empty()
                        && !(review.candidates().iter()).any(|c| c.variant == variant.id)
            };
            if name.is_none() && keys.iter().any(gone) && decided() {
                dropped.insert(variant.id);
                return None;
            }
            // Its own name's id (Decision 100); a forgotten name is not
            // written.
            let own = (variant.own.and_then(key))
                .filter(|own| names.name(own).is_some_and(|view| !view.forgotten))
                .map(str::to_owned);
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
                every_mention: store.every_mention(variant.id),
                surname: variant.surname,
                form_of,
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
        let mut keys = keys_of(identity);
        keys.extend(key(first.identity));
        let unrecorded = || Unrecorded(occurrence.range.clone());
        let taken = match taken.get(&occurrence.id) {
            Some(None) => return Err(unrecorded()),
            Some(Some(name)) => Some(name),
            None => None,
        };
        // Its own name, whatever that holds now, else one of its group's
        // that holds the original.
        let own = (taken.as_ref()).and_then(|name| Some(current(&names.name(&name.name)?, name)));
        // A form joined here to a name that lacks its words reads them by
        // the name that holds them (#2006).
        let (name, form_of) = match own.or_else(|| refer(&keys, &first.before)) {
            Some(name) => (name, None),
            None => {
                let person = (review.identity(identity)).filter(|i| i.category == Category::Person);
                // One forgotten since keeps the occurrence, which restores
                // none of its words.
                let lent = (last.lent.clone())
                    .filter(|lent| names.name(&lent.name).is_some_and(|v| v.forgotten));
                let holder =
                    lent.or_else(|| person.and_then(|_| held_by(Category::Person, &first.before)));
                (
                    holder.ok_or_else(unrecorded)?,
                    key(identity).map(str::to_owned),
                )
            }
        };
        applied.push(SavedApplied {
            id: occurrence.id,
            range: occurrence.range.clone(),
            name,
            form_of,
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
                let own = (assignment.name.as_ref()).and_then(|own| {
                    let view = names.name(&own.name).filter(|view| !view.forgotten)?;
                    Some(current(&view, own))
                });
                Some(SavedAssignment {
                    id: assignment.id,
                    range: assignment.range.clone(),
                    name: match &own {
                        Some(own) => own.name.clone(),
                        None => key(assignment.identity)?.to_owned(),
                    },
                    wording: own.map(|own| own.wording.clone()),
                    restored: assignment.restored,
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
        owners,
        annotation_counters,
        provenance_id: review.tracking.last_id(),
        next_id: review.next_id,
        manual_priority: review.manual_priority,
        awaiting_discovery: review.awaiting_discovery,
    })
}

/// `name` by the wording it stands for now in `view`, its name.
fn current(view: &NameView, name: &NameRef) -> NameRef {
    NameRef {
        name: name.name.clone(),
        wording: (view.now(&name.wording))
            .map_or_else(|| name.wording.clone(), |(id, _)| id.clone()),
    }
}

/// The live name of `category` that holds `text`, as another's form in a
/// document reads it by (#2006).
fn holder(names: &dyn Names, category: Category, text: &str) -> Option<NameRef> {
    match names.held(category, text)? {
        crate::names::Named::One(name) => Some(name),
        crate::names::Named::Several(ids) => ids.iter().find_map(|id| number(names, id, text)),
    }
}

/// The wording live name `key` holds `text` under.
pub(crate) fn number(names: &dyn Names, key: &str, text: &str) -> Option<NameRef> {
    let view = names.name(key).filter(|view| !view.forgotten)?;
    Some(NameRef {
        name: key.to_owned(),
        wording: view.holding(text)?.clone(),
    })
}

impl Review {
    /// This review as its document keeps it, in format 4: its identities'
    /// ids are names of its door, which it reads and never writes.
    /// `text` is the text it is saved with, as `restore_names` takes it.
    pub fn save_names(&self, text: &str) -> Result<SavedReview, Unrecorded> {
        self.bring_back_taken();
        by_name(self, text, self.names.names.as_ref(), &self.taken())
    }

    /// Each wording this review names its mentions by that an Undo
    /// elsewhere handed back is its name's again: what a document saves
    /// under a name, the name holds (reader P on #2014).
    fn bring_back_taken(&self) {
        let door = self.names.names.as_ref();
        let pending = (self.variants().iter())
            .filter(|v| !v.kept && !v.mentions.is_empty())
            .filter_map(|v| {
                Some((
                    self.identity(self.own_identity(v.id)?)?.key.clone(),
                    v.original.to_string(),
                ))
            });
        let applied = (self.tracking.applied.iter()).filter_map(|applied| {
            let name = applied.step.name.as_ref()?;
            let text = door.name(&name.name)?.text(&name.wording)?.to_string();
            Some((name.name.clone(), text))
        });
        for (key, wording) in pending.chain(applied).collect::<Vec<_>>() {
            let taken = door.name(&key).is_some_and(|name| {
                !name.forgotten
                    && (name.holding(&wording))
                        .is_some_and(|id| name.held(id) == Some(super::names::Held::TakenBack))
            });
            if taken {
                let _ = door.add_wording(&key, &wording, super::names::How::Found);
            }
        }
    }

    /// The wordings it marks now: those of its replaced occurrences, and
    /// each wording marked by hand and still proposed, not kept, that the
    /// table holds (#1451, marked by mistake). A proposal a scan or the
    /// table seeded is no mark. A host reads them before an Undo and gives
    /// them to [`Self::propose_taken_back`] after it.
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

    /// Whether `marks`, as [`Self::marks`] reads them, mark a reference's
    /// wording: the same spelling in the same group under any reference,
    /// as readiness counts one: an Apply names the group's holder of a
    /// wording that a hand mark of another name in that group marked, and
    /// an Undo of the Apply leaves that hand mark in place. The marks are
    /// read once, for every reference asked.
    pub fn marks_hold<'a>(&'a self, marks: &'a [NameRef]) -> impl Fn(&NameRef) -> bool + 'a {
        let door = self.names.names.as_ref();
        let key = move |name: &NameRef| {
            let wording = door.name(&name.name)?.text(&name.wording)?.clone();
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
    pub(crate) fn same_group(&self, identity: u64, other: u64) -> bool {
        (self.identity(other)).is_some_and(|other| self.in_group(identity, &other.key))
    }

    /// The keys of identity `identity`'s names: its own, then those its
    /// door's table links into it.
    pub(crate) fn group_keys(&self, identity: u64) -> Vec<String> {
        let own = self.identity(identity).map(|i| i.key.clone());
        (own.into_iter())
            .chain(self.merged_keys(identity))
            .filter(|key| !key.is_empty())
            .collect()
    }

    /// Whether name `name` is one of identity `identity`'s: its own, or one
    /// its door shows in its group.
    pub(crate) fn in_group(&self, identity: u64, name: &str) -> bool {
        (self.identity(identity)).is_some_and(|identity| self.same_name(&identity.key, name))
    }

    /// Whether the door shows names `a` and `b` as one.
    pub(crate) fn same_name(&self, a: &str, b: &str) -> bool {
        let door = self.names.names.as_ref();
        a == b || (door.shown(a).zip(door.shown(b))).is_some_and(|(a, b)| a.id == b.id)
    }

    /// The name each of `plans`' steps takes its occurrence from, read
    /// without writing, and whether it is a pinned mention's (#1653). A
    /// pinned mention's step takes its pin's name, and a step after one
    /// keeps it. Otherwise a step after another keeps its name while that
    /// is in the step's group, and a first step takes its proposal's own
    /// name, else one of its group's that holds the wording.
    pub(crate) fn step_names(&self, plans: &[ReplacementPlan]) -> Vec<StepName> {
        let door = self.names.names.as_ref();
        let refer = |identity: u64, wording: &str| {
            (self.group_keys(identity).iter()).find_map(|key| number(door, key, wording))
        };
        // The name a proposal is of, which may show as `identity`'s.
        let own = |identity: u64, wording: &str| {
            let id = self.own_identity(self.candidates.by_original(wording)?)?;
            number(door, &self.identity(id)?.key, wording)
                .filter(|_| self.shown_as(id) == identity || self.same_group(identity, id))
        };
        (plans.iter())
            .map(|plan| {
                let occurrence = self.tracking.at(&plan.range);
                let predecessor = occurrence.map(|o| &o.step);
                let wording = predecessor.map_or(plan.before.as_ref(), |step| step.original());
                // A pin's name is the one its wording was written into;
                // none, when the door refused it, saves nothing (#1670's
                // review, finding 5).
                if let Some(pin) = (self.tracking.assignment(&plan.range)).filter(|pin| {
                    self.shown_as(pin.identity) == plan.identity
                        || self.same_group(plan.identity, pin.identity)
                }) {
                    return StepName {
                        name: pin.name.clone(),
                        pinned: true,
                        lent: None,
                    };
                }
                // A step whose name, or whose identity, is still in this
                // group keeps its source: identity operations never move
                // it, even under a policy staged before them (finding 1).
                // A step moved to another name reads its wording from its
                // new group (finding 3).
                match predecessor {
                    Some(step) if self.keeps_name(step, plan.identity) => {
                        let lent = step.lent.clone();
                        StepName {
                            name: step.name.clone(),
                            pinned: step.pinned,
                            lent,
                        }
                    }
                    _ => {
                        // One moved has its words, as its table has them
                        // now (#1732), in its new name ([`Self::give_moved`]).
                        let moved = occurrence.and_then(|o| {
                            let now = self.split_wording(o).ok()?;
                            refer(plan.identity, &now)
                        });
                        let name = moved
                            .or_else(|| own(plan.identity, wording))
                            .or_else(|| refer(plan.identity, wording));
                        // A form held apart has its words from another name.
                        let lent = (name.is_none() && plan.category == Category::Person)
                            .then(|| holder(door, plan.category, wording))
                            .flatten();
                        StepName {
                            name,
                            pinned: false,
                            lent,
                        }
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
        // A form held apart is its own name's, which holds none of its
        // words: its step names none, so it follows that name (#2006).
        let apart = |applied: &&SavedApplied| {
            (applied.form_of.as_ref())
                .is_some_and(|form| names.name(form).is_some_and(|v| !v.forgotten))
        };
        let taken: HashMap<u64, (Option<NameRef>, Option<NameRef>)> = (saved.applied.iter())
            .map(|applied| {
                let name = Some(applied.name.clone());
                let names = match apart(&applied) {
                    true => (None, name),
                    false => (name, None),
                };
                (applied.id, names)
            })
            .collect();
        let mut review = saved.open(text, names, history)?;
        // Each step is its occurrence's own.
        for applied in &mut review.tracking.applied {
            let mut step = applied.step.as_ref().clone();
            (step.name, step.lent) = taken.get(&applied.id).cloned().unwrap_or_default();
            applied.step = Arc::new(step);
        }
        review.regroup();
        // A pin its name never took the wording of reads it from its
        // identity's names.
        let door = review.names.names.clone();
        let names: Vec<Option<NameRef>> = (review.tracking.assignments.iter())
            .map(|pin| {
                if let Some(own) = &pin.name {
                    return Some(current(&door.name(&own.name)?, own));
                }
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
        // Each proposal takes a name, as a scan of this text would give it
        // one. What its door refuses stays a proposal of none.
        let _ = review.bring_up();
        review.regroup();
        Ok(review)
    }

    /// Its names follow the groups its door's table has now: one merged
    /// into another, there or elsewhere since, shows as its group; one
    /// unmerged or forgotten shows as itself (#1696). No find changes what
    /// it hides: one no name has any more waits for [`Review::bring_up`].
    pub fn regroup(&mut self) {
        self.follow_links();
        let door = self.names.names.clone();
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

    /// The identities here show as the groups its door's table has now.
    pub(crate) fn follow_links(&mut self) {
        let door = self.names.names.clone();
        let groups: Vec<(u64, NameView)> = (self.identities.ids())
            .filter_map(|id| {
                let key = &self.identity(id)?.key;
                let group = door.shown(key).filter(|group| group.id != *key)?;
                Some((id, group))
            })
            .collect();
        let before = std::mem::take(&mut self.roots);
        let mut roots = BTreeMap::new();
        for (id, group) in groups {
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
    /// The record as stored over `text`, before [`Self::rendered`] edits its
    /// replaced occurrences: its format first, then [`Self::check`], then
    /// each wording's mentions, and its pending ones, reading one text, as
    /// a restore asks of them. That edit would make a range over more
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

    /// Each of its finds `gone` gives a category becomes a find of no name,
    /// as a fresh detection's: what the text shows stays to decide. One
    /// with no place in the text is left as it is.
    pub fn unname(&mut self, gone: impl Fn(&SavedWording, &NameRef) -> Option<Category>) {
        let pending: HashSet<u64> = self.pending.iter().map(|m| m.wording).collect();
        for wording in &mut self.wordings {
            if wording.mentions.is_empty() && !pending.contains(&wording.id) {
                continue;
            }
            let category = wording.name.as_ref().and_then(|name| gone(wording, name));
            if category.is_some() {
                wording.category = wording.category.or(category);
                (wording.name, wording.own) = (None, None);
            }
        }
    }

    /// The review it holds over `text`, at editor history state `history`,
    /// its door `names`: an identity for each name it refers to and each
    /// name those show as, numbered from `next_id`, and one with no name for
    /// each proposal's wordings ([`Review::bring_up`]).
    fn open(
        mut self,
        text: &str,
        names: Arc<dyn Names>,
        history: u64,
    ) -> Result<Review, RestoreError> {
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
            .flat_map(|w| (w.name.iter().map(|r| &r.name)).chain(&w.own))
            .chain(self.applied.iter().map(|a| &a.name.name))
            .chain(self.assignments.iter().map(|a| &a.name))
            .chain(self.exclusions.iter().filter_map(|e| e.name.as_ref()))
            .chain(self.owners.iter().flat_map(|(a, b)| [a, b]));
        for id in referred {
            if !views.contains_key(id) {
                let view = names
                    .name(id)
                    .ok_or_else(|| RestoreError::UnknownName(id.clone()))?;
                views.insert(id.clone(), view);
            }
        }
        // A form's name, when the table still has it: else the form is its
        // words' holder's, as before it joined (#2006).
        let forms = (self.wordings.iter().filter_map(|w| w.form_of.as_ref()))
            .chain(self.applied.iter().filter_map(|a| a.form_of.as_ref()));
        for id in forms.cloned().collect::<Vec<_>>() {
            if let Some(view) = names.name(&id).filter(|_| !views.contains_key(&id)) {
                views.insert(id, view);
            }
        }
        let live = |id: &NameId| views.get(id).is_some_and(|v| !v.forgotten);
        // A find of a name forgotten since stays to decide, a mark by hand
        // too (#1996); what the user kept goes with the name.
        self.unname(|wording, name| {
            let view = views.get(&name.name).filter(|view| view.forgotten)?;
            (wording.keep != Some(true)).then_some(view.category)
        });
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
        // The wordings it keeps, with their text: their name's, which
        // their places read too. A Keep of a forgotten name is dropped.
        // One with no name is a proposal, rebuilt from its mentions, else
        // its pending ones, and category (#1653, item 6); with neither,
        // discovery looks again. An edit before discovery settles leaves a
        // proposal no mentions but its pending ones.
        let mut kept: Vec<(&SavedWording, String)> = Vec::new();
        for wording in &self.wordings {
            let pending = (self.pending.iter())
                .find(|mention| mention.wording == wording.id)
                .map(|mention| &mention.range);
            let first = wording.mentions.first().or(pending);
            let original = match (&wording.name, first) {
                (Some(name), _) if !live(&name.name) => continue,
                (Some(name), first) => {
                    let held = views[&name.name].now(&name.wording);
                    let same = held.is_some_and(|(id, text)| match first {
                        Some(range) => **text == at(range),
                        None => *id == name.wording,
                    });
                    // Corrected since, or lacking here: discovery looks
                    // again. One shown still follows its name's words of
                    // now ([`Review::regroup`]).
                    awaiting_discovery |= !same;
                    let corrected = held.is_some_and(|(id, _)| *id != name.wording);
                    match (held, first) {
                        (Some((_, text)), _) if same => text.to_string(),
                        (_, Some(range)) if corrected => at(range),
                        _ => continue,
                    }
                }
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
        // Each kept wording names its own name's identity. The name it
        // shows as is the table's, read by `regroup`.
        let (mut keep, mut every_mention) = (Vec::new(), Vec::new());
        let mut variants = Vec::new();
        for (wording, original) in &kept {
            let (own, category, replacement) = match &wording.name {
                Some(name) => {
                    let name = (wording.form_of.as_ref())
                        .filter(|form| live(form))
                        .map_or(&name.name, |form| form);
                    let own = store.identity(name);
                    let root = store.root(name);
                    let shown = store.view(&root);
                    (own, shown.category, shown.alias)
                }
                None => {
                    let category = wording.category.expect("a proposal keeps its category");
                    (store.proposal(category, original), category, String::new())
                }
            };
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
            if wording.every_mention {
                every_mention.push(wording.id);
            }
        }
        // A replaced occurrence restores to its own name's words, or, that
        // forgotten or holding none, to its alias; its text may still be
        // the alias of a group it left (render's edit).
        let mut applied = Vec::new();
        for occurrence in &self.applied {
            let alias = at(&occurrence.range);
            let view = &views[&occurrence.name.name];
            // Whose it was replaced as: a form's own name, else the one
            // that holds its words (#2006).
            let whose = (occurrence.form_of.as_ref())
                .filter(|form| live(form))
                .unwrap_or(&occurrence.name.name);
            let before = (view.own(&occurrence.name.wording))
                .map_or_else(|| views[whose].alias.clone(), |(_, text)| text.to_string());
            let identity = store.identity(whose);
            let category = views[whose].category;
            // Text that is the alias of the group a merged name shows as
            // was replaced as the group: a step on it, so the name claims
            // no alias of its group's.
            let root = store.root(whose);
            let merged =
                root != *whose && alias == store.view(&root).alias && alias != views[whose].alias;
            let step = Arc::new(tracking::Step {
                identity: match merged {
                    true => store.identity(&root),
                    false => identity,
                },
                before: before.into(),
                after: alias.into(),
                category,
                predecessor: None,
                name: None,
                pinned: false,
                lent: None,
            });
            applied.push(tracking::Applied {
                id: occurrence.id,
                range: occurrence.range.clone(),
                step,
            });
        }
        let assignments = (self.assignments.iter())
            // One still to decide stays apart from its wording's name, its
            // own forgotten since.
            .filter(|a| live(&a.name) || self.pending.iter().any(|m| m.range == a.range))
            .map(|a| tracking::Assignment {
                id: a.id,
                range: a.range.clone(),
                identity: store.identity(&a.name),
                name: (a.wording.as_ref()).map(|wording| NameRef {
                    name: a.name.clone(),
                    wording: wording.clone(),
                }),
                restored: a.restored,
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
                let key = normalization_key(&v.original, v.category);
                (v.category, key, v.identity)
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
        identities.extend(store.proposals.iter().map(|&(id, category, _)| Identity {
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
            identities: IdentityStore::restored(identities, keep, every_mention, normalized),
            text_tokens: crate::restore::aliases_in(text),
            discovery_version: 0,
            names: Default::default(),
            next_id: store.next_id,
            manual_priority: self.manual_priority,
            revision: Default::default(),
            awaiting_discovery,
            scanned: Default::default(),
            roots: Default::default(),
        };
        review.set_names(door);
        review.sync_identity_variants();
        // Saved from this text: it counts as scanned, unless the caller
        // knows it may not be (`Review::owe_whole_text`).
        review.mark_scanned();
        if review.awaiting_discovery {
            review.refresh(text);
        }
        Ok(review)
    }

    /// This review over a table where `alias` gives the alias a name shows,
    /// none when it holds no such name, with `text`, the text it was saved
    /// with, as it reads there: each reference as `now` gives it, each
    /// replaced occurrence given its name's alias there and later positions
    /// moved by the difference. A Keep or Not a name whose name is not there
    /// keeps no name, and an owner pair stays only when both its names are.
    pub fn rendered(
        mut self,
        text: &str,
        now: &dyn Fn(&NameRef) -> NameRef,
        alias: &dyn Fn(&str) -> Option<String>,
    ) -> (SavedReview, String) {
        let there = |id: &NameId| alias(id).is_some();
        // The label each cue reads before the move: an alias the move
        // rewrites never becomes one (Decision 97).
        let labels: Vec<Option<Vec<Label>>> = (self.wordings.iter())
            .map(|wording| {
                (wording.cues.as_ref()).map(|cues| cues.iter().map(|cue| cue.label(text)).collect())
            })
            .collect();
        for wording in &mut self.wordings {
            wording.name = wording.name.as_ref().map(now);
        }
        // Each occurrence's new text, in source order.
        let mut edits: Vec<(Range<usize>, String)> = Vec::new();
        for applied in &mut self.applied {
            applied.name = now(&applied.name);
            // A form held apart shows as whose it is here (#2006).
            let whose = applied.form_of.as_ref().unwrap_or(&applied.name.name);
            if let Some(alias) = alias(whose)
                && text.get(applied.range.clone()) != Some(alias.as_str())
            {
                edits.push((applied.range.clone(), alias));
            }
        }
        for assignment in &mut self.assignments {
            if let Some(wording) = assignment.wording.take() {
                let name = assignment.name.clone();
                assignment.wording = Some(now(&NameRef { name, wording }).wording);
            }
        }
        for exclusion in &mut self.exclusions {
            exclusion.name = exclusion.name.take().filter(&there);
        }
        self.owners.retain(|(a, b)| there(a) && there(b));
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
