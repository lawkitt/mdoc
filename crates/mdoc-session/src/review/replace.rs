//! Replacing proposals and taking replacements back, as an app commits them.
use crate::app::App;
use mdoc_pii::{
    IdentitySnapshot, Review,
    tracking::{Applied, ReplacementPlan},
};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

/// An edit of the text: the range it replaces, and with what.
pub type Edit = (Range<usize>, String);

/// Planned replacements between their staging and their step.
pub struct Replacing {
    added: Vec<Applied>,
    /// The policy before a staged mapping change, and the one it staged.
    staged: Option<(IdentitySnapshot, IdentitySnapshot)>,
}

impl Replacing {
    /// `plans` about to be committed. `policy_before` is the identity policy
    /// before a staged mapping change; Undo returns to it.
    pub fn new(
        review: &mut Review,
        plans: &[ReplacementPlan],
        policy_before: Option<IdentitySnapshot>,
    ) -> Self {
        // Staged without asking the door again: it did the action once,
        // and keeps it (#1632's review, round 2, finding 2).
        let staged = policy_before.map(|old| {
            let next = review.identity_snapshot();
            review.stage_identity_snapshot(old.clone());
            (old, next)
        });
        Self {
            added: review.prepare_replacements(plans),
            staged,
        }
    }

    /// The replaced occurrences it adds.
    pub fn added(&self) -> &[Applied] {
        &self.added
    }

    /// Its edits are the step from `before` to `after`, which the review
    /// followed.
    pub fn settle(self, review: &mut Review, before: u64, after: u64) {
        if let Some((old, next)) = self.staged {
            review.stage_identity_snapshot(next);
            review.commit_identity_snapshot(before, after, old);
        }
        review.commit_replacements(after, self.added);
    }

    /// Its edits were not made: the door takes the action back.
    pub fn abandon(self, review: &mut Review) {
        if let Some((old, next)) = self.staged {
            review.stage_identity_snapshot(next);
            review.restore_identity_snapshot(old);
        }
    }
}

/// What reverted replacements become.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reverted {
    /// Proposals again.
    Proposed,
    /// Kept as their originals.
    Kept,
    /// Not a name: excluded, shown nowhere.
    NotAName,
}

/// Replaced occurrences going back to their prior text.
pub struct Reverting {
    edits: Vec<Edit>,
    restored: Vec<(Applied, Range<usize>)>,
    reverted: Reverted,
}

impl Reverting {
    /// The occurrences `ids` of `text` returned to what they were: a kept
    /// one or a proposal to its prior text, Not a name to its original.
    pub fn new(
        review: &mut Review,
        text: &str,
        ids: &HashSet<u64>,
        reverted: Reverted,
    ) -> Result<Self, String> {
        let edits = match reverted {
            Reverted::NotAName => review.reversion_edits_to_originals(text, ids),
            Reverted::Kept | Reverted::Proposed => review.reversion_edits(text, ids),
        }?;
        Ok(Self {
            restored: review.prepare_restore(&edits),
            edits,
            reverted,
        })
    }

    pub fn edits(&self) -> &[Edit] {
        &self.edits
    }

    /// Its edits made the state `after`, which the review followed; the
    /// edits.
    pub fn settle(self, review: &mut Review, after: u64) -> Vec<Edit> {
        match self.reverted {
            Reverted::Kept => review.commit_restore(after, self.restored),
            Reverted::NotAName => review.commit_not_a_name(after, self.restored),
            Reverted::Proposed => review.commit_unapply(after, self.restored),
        }
        self.edits
    }
}

/// `range` where it is once `edits` are made.
pub fn carried(edits: &[Edit], range: &Range<usize>) -> Range<usize> {
    let shift: isize = (edits.iter())
        .filter(|(edited, _)| edited.end <= range.start)
        .map(|(edited, text)| text.len() as isize - edited.len() as isize)
        .sum();
    range.start.saturating_add_signed(shift)..range.end.saturating_add_signed(shift)
}

/// Keep `pending`, mentions by variant and range, in the step whose `edits`
/// took their name's replaced mentions back.
pub fn keep_shifted(review: &mut Review, pending: Vec<(u64, Range<usize>)>, edits: &[Edit]) {
    let shifted = (pending.into_iter()).map(|(variant, range)| (variant, carried(edits, &range)));
    review.keep_mentions(shifted.collect::<Vec<_>>());
}

/// `pending` and the mentions `kept` are no name, in the step whose `edits`
/// took their name's replaced mentions back.
pub fn not_a_name_shifted(
    review: &mut Review,
    pending: Vec<(u64, Range<usize>)>,
    kept: &HashSet<(usize, usize)>,
    edits: &[Edit],
) {
    let pending = (pending.into_iter()).map(|(variant, range)| (variant, carried(edits, &range)));
    let kept = (kept.iter())
        .map(|(start, end)| carried(edits, &(*start..*end)))
        .map(|range| (range.start, range.end))
        .collect();
    review.not_a_name_mentions(pending.collect::<Vec<_>>(), &kept);
}

/// The mentions of identity `identity` an action on all of it reaches:
/// pending ones by variant and range, and replaced ones by id.
pub fn occurrences(
    app: App,
    review: &Review,
    identity: u64,
) -> (Vec<(u64, Range<usize>)>, Vec<u64>) {
    let doubtful = match app.leaves_a_doubtful_mention_out() {
        true => doubtful(review),
        false => Vec::new(),
    };
    let pending = (review.candidates().iter())
        .filter(|c| !doubtful.contains(&c.range))
        .filter(|c| review.occurrence_identity(c.variant, &c.range) == Some(identity))
        .map(|c| (c.variant, c.range.clone()))
        .collect();
    let applied = (review.applied().iter())
        .filter(|a| a.step.identity == identity)
        .map(|a| a.id)
        .collect();
    (pending, applied)
}

/// The mentions with a question of their own: Same or Different person.
pub(super) fn doubtful(review: &Review) -> Vec<Range<usize>> {
    (review.uncertain_mentions().into_iter())
        .map(|mention| mention.range)
        .collect()
}

/// Why Replace all has no plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanError {
    /// Two proposals share text.
    Overlap,
    /// An alias could not be corrected, in the review's own words.
    Refused(String),
    /// A proposal could not be planned, likewise.
    Pending(String),
}

/// Replace all: every proposal, and the aliases that no longer show their
/// names, in the order of the text.
pub fn apply_all_plans(review: &Review, text: &str) -> Result<Vec<ReplacementPlan>, PlanError> {
    let mut plans = review.alias_corrections(text).map_err(PlanError::Refused)?;
    let pending = review.pending_plans(text, &HashMap::new());
    plans.extend(pending.map_err(PlanError::Pending)?);
    plans.sort_by_key(|plan| plan.range.start);
    match plans.windows(2).any(|p| p[0].range.end > p[1].range.start) {
        true => Err(PlanError::Overlap),
        false => Ok(plans),
    }
}
