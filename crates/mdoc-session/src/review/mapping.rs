//! Changing whose the mentions are: a rename, a category, an owner, a merge,
//! and mentions given to another name or split off.
use super::doubt::{doubtful, only_asked};
use crate::app::App;
use mdoc_pii::{Category, IdentitySnapshot, Review, names::NameView, tracking::ReplacementPlan};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

/// How many mentions the user acts on: one decides nothing for another, also
/// when it is the only one.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Reach {
    #[default]
    Entity,
    Mention,
    Wording,
}

#[derive(Clone, Debug)]
pub enum MappingAction {
    Rename(u64, String),
    Category(u64, Category),
    Owner(u64, Option<u64>),
    Merge(u64, u64),
    /// The pending mention of a variant at a range, to a name or to one of
    /// its own.
    AssignCandidate(u64, Range<usize>, Option<u64>),
    /// The replaced mention with this id, likewise.
    AssignApplied(u64, Option<u64>),
    Scoped {
        identity: u64,
        ranges: Vec<Range<usize>>,
        target: Option<u64>,
        alias: Option<String>,
        category: Option<Category>,
        scope: Reach,
    },
}

/// Pending mentions a change also replaces, as ranges of the text.
#[derive(Clone)]
pub enum Applying {
    Nothing,
    All,
    Ranges(HashSet<(usize, usize)>),
}

/// Why a change was refused: it changed nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MappingError {
    EntityGone,
    IdentityGone,
    CandidateChanged,
    ReplacementChanged,
    ReplacementGone,
    /// Only an open question is left of the name to join (`only_asked`).
    OnlyAsked,
    /// Another name holds the alias, or held it (Decision 27).
    AliasHeld(String),
    /// The review refused this alias, in its own words.
    Alias {
        alias: String,
        why: String,
    },
    /// The review's own words.
    Refused(String),
}

/// Why no one can be joined to a name of `only_asked`'s.
pub const ONLY_ASKED: &str = "Only a possible match is left of this name. Decide that first.";

impl From<String> for MappingError {
    fn from(why: String) -> Self {
        Self::Refused(why)
    }
}

impl std::fmt::Display for MappingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::EntityGone => "Entity is no longer available.",
            Self::IdentityGone => "Identity is no longer available.",
            Self::CandidateChanged => "Candidate changed. Review it again.",
            Self::ReplacementChanged => "Replacement changed. Review it again.",
            Self::ReplacementGone => "Replacement is no longer available.",
            Self::OnlyAsked => ONLY_ASKED,
            Self::AliasHeld(alias) => {
                return write!(
                    f,
                    "{alias} is another name's alias, given to it or used before."
                );
            }
            Self::Alias { why, .. } | Self::Refused(why) => why,
        })
    }
}

/// A change staged on the review: the replacements to rewrite in the text,
/// and the pending mentions to pin once they are.
pub struct Staged {
    pub plans: Vec<ReplacementPlan>,
    /// The policy before the change; Undo returns to it.
    pub before: IdentitySnapshot,
    /// The wordings it also replaces.
    pub applying: Vec<Arc<str>>,
    /// The identity the action leaves its mentions with.
    pub now: Option<u64>,
    assignments: Vec<(Range<usize>, u64)>,
    applies: bool,
}

/// Text corrections and occurrence assignments of one change.
struct Prepared {
    plans: Vec<ReplacementPlan>,
    assignments: Vec<(Range<usize>, u64)>,
}

/// Stage `action` over `text`: `None` when what it chooses is so already,
/// which makes no Undo step. `held`: the names of the document's Project a
/// rename is checked against first. A refusal leaves the review as it was.
pub fn stage(
    app: App,
    review: &mut Review,
    text: &str,
    action: &MappingAction,
    applying: &Applying,
    held: &[NameView],
) -> Result<Option<Staged>, MappingError> {
    let before = review.identity_snapshot();
    let staged = stage_from(app, review, text, action, applying, held, &before);
    if staged.is_err() && !Arc::ptr_eq(&before, &review.identity_snapshot()) {
        review.restore_identity_snapshot(before);
    }
    staged
}

fn stage_from(
    app: App,
    review: &mut Review,
    text: &str,
    action: &MappingAction,
    applying: &Applying,
    held: &[NameView],
    before: &IdentitySnapshot,
) -> Result<Option<Staged>, MappingError> {
    let Prepared {
        mut plans,
        assignments,
    } = prepare(review, text, action, held)?;
    let now = left_with(review, action, &plans, &assignments);
    let applies = !matches!(applying, Applying::Nothing);
    let mut applied = Vec::new();
    if applies {
        let assigned: HashMap<_, _> = (assignments.iter())
            .map(|(range, id)| ((range.start, range.end), *id))
            .collect();
        let mut pending = review.pending_plans(text, &assigned)?;
        pending.retain(|plan| match applying {
            Applying::Ranges(ranges) => ranges.contains(&(plan.range.start, plan.range.end)),
            _ => true,
        });
        applied.extend(pending.iter().map(|plan| plan.before.clone()));
        plans.extend(pending);
        plans.sort_by_key(|plan| plan.range.start);
    }
    let first = app.hands_words_over_before_it_looks();
    if first {
        review.give_moved(&plans, &assignments)?;
    }
    // Re-choosing what is already so (the current category) changes
    // nothing. An applied mention always gets a plan, so a plan that
    // rewrites it to its own alias, category and identity counts as nothing
    // too.
    let unchanged = |plan: &ReplacementPlan| {
        review.applied().iter().any(|a| {
            a.range == plan.range
                && a.step.after == plan.after
                && a.step.category == plan.category
                && a.step.identity == plan.identity
        })
    };
    if plans.iter().all(unchanged)
        && assignments.is_empty()
        && Arc::ptr_eq(before, &review.identity_snapshot())
    {
        return Ok(None);
    }
    // A mention moved to another name brings that name its words first, or
    // nothing changes (#1971; #1670's review, finding 4).
    if !first {
        review.give_moved(&plans, &assignments)?;
    }
    if let MappingAction::Scoped {
        scope: Reach::Wording,
        category: None,
        ..
    } = action
    {
        review.choose_moved(&plans, &assignments)?;
    }
    Ok(Some(Staged {
        plans,
        before: before.clone(),
        applying: applied,
        now,
        assignments,
        applies,
    }))
}

/// The identity `action` leaves its mentions with.
fn left_with(
    review: &Review,
    action: &MappingAction,
    plans: &[ReplacementPlan],
    assignments: &[(Range<usize>, u64)],
) -> Option<u64> {
    let assigned = |of: &dyn Fn(&Range<usize>) -> bool| {
        (assignments.iter())
            .find(|(range, _)| of(range))
            .map(|(_, id)| *id)
    };
    match action {
        MappingAction::Rename(id, _)
        | MappingAction::Category(id, _)
        | MappingAction::Owner(id, _) => Some(*id),
        MappingAction::Merge(_, target) => Some(*target),
        MappingAction::AssignCandidate(_, at, _) => assigned(&|range| range == at),
        MappingAction::Scoped { target, ranges, .. } => target
            .or_else(|| assigned(&|range| ranges.contains(range)))
            .or_else(|| plans.first().map(|plan| plan.identity)),
        MappingAction::AssignApplied(id, _) => (review.applied_occurrence(*id))
            .and_then(|a| plans.iter().find(|plan| plan.range == a.range))
            .map(|plan| plan.identity),
    }
}

impl Staged {
    /// Its plans are made and the review followed them to the state `after`:
    /// the pending mentions it moved are pinned there.
    pub fn settle(self, review: &mut Review, after: u64) {
        let edits: Vec<_> = (self.plans.iter())
            .map(|plan| (plan.range.clone(), plan.after.len()))
            .collect();
        let edited: HashSet<_> = edits.iter().map(|(r, _)| (r.start, r.end)).collect();
        let mut assignments = self.assignments;
        assignments.sort_by_key(|(range, _)| range.start);
        assignments.dedup_by(|a, b| a.0 == b.0);
        let (mut index, mut shift) = (0, 0isize);
        for (range, identity) in assignments {
            if self.applies && edited.contains(&(range.start, range.end)) {
                continue;
            }
            while index < edits.len() && edits[index].0.end <= range.start {
                shift += edits[index].1 as isize - edits[index].0.len() as isize;
                index += 1;
            }
            let range =
                range.start.saturating_add_signed(shift)..range.end.saturating_add_signed(shift);
            review.commit_assignment(after, range, identity);
        }
    }
}

/// The name `action` joins mentions to, but for one of their own.
fn joined(action: &MappingAction) -> Option<u64> {
    match action {
        MappingAction::Merge(_, target) => Some(*target),
        MappingAction::Scoped { target, .. }
        | MappingAction::AssignCandidate(_, _, target)
        | MappingAction::AssignApplied(_, target) => *target,
        MappingAction::Rename(..) | MappingAction::Category(..) | MappingAction::Owner(..) => None,
    }
}

/// The policy change `action` makes, and what it rewrites and moves.
fn prepare(
    review: &mut Review,
    text: &str,
    action: &MappingAction,
    held: &[NameView],
) -> Result<Prepared, MappingError> {
    if joined(action).is_some_and(|name| only_asked(review, text).contains(&name)) {
        return Err(MappingError::OnlyAsked);
    }
    let mut assignments = Vec::new();
    // Whose each identity's replaced mentions, and each replaced mention by
    // its id, are now.
    let mut identities: HashMap<u64, u64> = HashMap::new();
    let mut applied: HashMap<u64, u64> = HashMap::new();
    match *action {
        MappingAction::Scoped {
            identity,
            ref ranges,
            target,
            ref alias,
            category,
            scope,
        } => {
            let ranges: HashSet<_> = ranges.iter().map(|r| (r.start, r.end)).collect();
            let current = (review.identity(identity))
                .ok_or(MappingError::EntityGone)?
                .clone();
            let target = if let Some(target) = target {
                review.identity(target).ok_or(MappingError::EntityGone)?;
                target
            } else if ranges.len() == review.identity_count(identity) && alias.is_some() {
                identity
            } else {
                // Split off: a new name holding the mentions' wording.
                let wording = (ranges.iter())
                    .find_map(|(start, end)| review.mention_wording(&(*start..*end)))
                    .ok_or(MappingError::EntityGone)??;
                let category = category.unwrap_or(current.category);
                review.split_identity(category, &wording, alias.as_deref())?
            };
            if let Some(category) = category {
                review.recategorize_identity(target, category)?;
            }
            if let Some(alias) = alias {
                refuse_held(held, review, target, alias)?;
                (review.rename_mentions(target, alias, scope == Reach::Mention))
                    .map_err(|why| refused_alias(alias, why))?;
            }
            // An uncertain mention waits for its own Same or Different
            // person, which a change made for the name doesn't give it
            // (#1891 item 1); one made for that mention alone does.
            let doubtful = match scope {
                Reach::Mention => Vec::new(),
                Reach::Entity | Reach::Wording => doubtful(review),
            };
            for c in review.candidates() {
                if ranges.contains(&(c.range.start, c.range.end))
                    && !doubtful.contains(&c.range)
                    && review.occurrence_identity(c.variant, &c.range) == Some(identity)
                {
                    if text.get(c.range.clone())
                        != review.variant(c.variant).map(|g| g.original.as_ref())
                    {
                        return Err(MappingError::CandidateChanged);
                    }
                    // One that stays the name it shows as keeps its own
                    // (#1980): a pin would give it the group's.
                    if target != identity {
                        assignments.push((c.range.clone(), target));
                    }
                }
            }
            for a in review.applied() {
                if ranges.contains(&(a.range.start, a.range.end)) && a.step.identity == identity {
                    applied.insert(a.id, target);
                }
            }
        }
        MappingAction::Rename(id, ref alias) => {
            refuse_held(held, review, id, alias)?;
            (review.rename_identity(id, alias)).map_err(|why| refused_alias(alias, why))?;
            identities.insert(id, id);
        }
        MappingAction::Category(id, category) => {
            // Each name of the group shows anew (round 2, finding 5).
            for moved in review.recategorize_identity(id, category)? {
                identities.insert(moved, moved);
            }
            identities.insert(id, id);
        }
        MappingAction::Owner(id, owner) => {
            review.set_owner(id, owner)?;
        }
        MappingAction::Merge(from, target) => {
            review.merge_identity(from, target)?;
            identities.insert(from, target);
        }
        MappingAction::AssignCandidate(group, ref range, target) => {
            let variant = (review.variant(group))
                .filter(|g| {
                    g.mentions.contains(range)
                        && text.get(range.clone()) == Some(g.original.as_ref())
                })
                .ok_or(MappingError::CandidateChanged)?;
            let target = match target {
                Some(target) => target,
                None => {
                    let (category, wording) = (variant.category, variant.original.clone());
                    review.split_identity(category, &wording, None)?
                }
            };
            review.identity(target).ok_or(MappingError::IdentityGone)?;
            assignments.push((range.clone(), target));
        }
        MappingAction::AssignApplied(id, target) => {
            let selected = (review.applied_occurrence(id))
                .ok_or(MappingError::ReplacementGone)?
                .clone();
            let target = match target {
                Some(target) => target,
                None => {
                    let wording = review.split_wording(&selected)?;
                    review.split_identity(selected.step.category, &wording, None)?
                }
            };
            review.identity(target).ok_or(MappingError::IdentityGone)?;
            applied.insert(id, target);
        }
    }
    let mut plans = Vec::new();
    for a in review.applied() {
        let Some(target) = (applied.get(&a.id))
            .or_else(|| identities.get(&a.step.identity))
            .copied()
        else {
            continue;
        };
        if text.get(a.range.clone()) != Some(a.step.after.as_ref()) {
            return Err(MappingError::ReplacementChanged);
        }
        let identity = review.identity(target).ok_or(MappingError::IdentityGone)?;
        // An equal visible alias can still need a different identity/category.
        plans.push(ReplacementPlan {
            range: a.range.clone(),
            before: a.step.after.clone(),
            after: identity.alias.as_str().into(),
            category: identity.category,
            identity: target,
        });
    }
    plans.sort_by_key(|plan| plan.range.start);
    Ok(Prepared { plans, assignments })
}

fn refused_alias(alias: &str, why: String) -> MappingError {
    let alias = alias.to_owned();
    MappingError::Alias { alias, why }
}

/// Decision 27: an alias another of the Project's names holds, or held
/// before, stays its own; a rename to it is refused with the reason. The
/// name's own alias, or one it held before, is not refused.
fn refuse_held(
    names: &[NameView],
    review: &Review,
    id: u64,
    alias: &str,
) -> Result<(), MappingError> {
    let Some(key) = review.identity(id).map(|i| i.key.as_str()) else {
        return Ok(());
    };
    // The name it is merged into holds its alias with it.
    let into =
        (names.iter().find(|name| name.id == key)).and_then(|name| name.merged_into.as_deref());
    let held = names.iter().any(|name| {
        name.id != key
            && !name.forgotten
            && into != Some(name.id.as_str())
            && (name.alias == alias || name.earlier.iter().any(|p| p == alias))
    });
    match held {
        true => Err(MappingError::AliasHeld(alias.to_owned())),
        false => Ok(()),
    }
}
