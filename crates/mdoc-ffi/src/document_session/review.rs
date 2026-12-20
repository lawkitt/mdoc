//! One document's text and its review, driven as the desktop's document view
//! drives them: the text stands in for the editor, so every change reaches
//! `mdoc_pii::Review` as the same `mdoc_history` transactions, in the same
//! order, as on desktop (`src/pii/ui.rs` `commit_plans` and
//! `checkpoint_review`, `src/pii/ui/mapping/popup.rs` and
//! `src/pii/ui/mapping.rs`). The history is a line of states, each
//! one user action, typing coalesced into "Typing" steps (`typing`): Undo
//! and Redo travel it as desktop's editor does (`history`), and the identity
//! tools are desktop's mapping changes (`mapping`).
mod door;
mod history;
mod ids;
mod mapping;
mod selection;
mod typing;
pub(crate) mod words;

pub(crate) use door::ReviewDoor;

use crate::CoreError;
pub use history::StepKind;
pub(crate) use history::{Focus, Step};
use mdoc_history::{EditorTransaction, HistoryChange, SourceEdit};
use mdoc_pii::{
    Category, Detection, IdentitySnapshot, Review,
    merge_hints::MergeHint,
    names::{NameId, NameView, Translation},
    saved::SavedReview,
    tracking::ReplacementPlan,
};
use mdoc_vault::names::{Incoming, IncomingName};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::Arc,
};
pub use typing::Typed;

/// Where a decision or an identity change reaches (the review sheet's
/// scope chip).
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Scope {
    /// Just this mention.
    This,
    /// Every mention of its identity.
    All,
}

/// What reverted replacements become.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reverted {
    /// Proposals again.
    Proposed,
    /// Kept as their originals.
    Kept,
    /// Not a name: excluded, shown nowhere.
    NotAName,
}

/// What sits at a mention's range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum At {
    Proposed { variant: u64, identity: Option<u64> },
    Replaced { id: u64, identity: u64 },
    Kept { identity: Option<u64> },
}

#[derive(Default)]
pub(crate) struct ReviewText {
    pub text: String,
    pub review: Review,
    /// The current history state; every change makes the next one.
    history: u64,
    /// Bumped by every transaction, as the editor's revision is.
    transaction: u64,
    /// The step that made the current state; none at the start.
    step: Option<Step>,
    /// States Undo reaches, oldest first, at most `history::UNDO_LIMIT`.
    undo: Vec<history::Saved>,
    /// States Redo reaches, nearest last; a new step clears them.
    redo: Vec<history::Saved>,
    /// The state the step in progress started from.
    base: Option<history::Saved>,
    /// The step in progress's edits, one sorted batch per transaction.
    edits: Vec<Vec<SourceEdit>>,
    /// Merge hints dismissed here or in the Project, by their two names'
    /// ids (`Project::dismissed_hint_ids`, #1527 Decision 82).
    dismissed: HashSet<(NameId, NameId)>,
    /// Mention ids that survive changes (`ids`).
    pub ids: ids::MentionIds,
    /// The text's hash, taken when it changes: an app keeps what it built
    /// from the text while this stays.
    pub text_revision: u64,
    /// The run of typing the next typed edit may join (`typing`).
    typing: typing::Run,
    /// Where the review's names live: its owner's table, or a stand-in
    /// until it has one. A review that replaces this one asks it too.
    door: ReviewDoor,
    /// The last Undo or Redo its names refused: another document changed
    /// a name since (#1645). Until the next step.
    pub(super) refused: Option<String>,
    /// Its door's revision when it last followed its table (#1696).
    followed: u64,
    /// The `followed` its text was brought in line with: a state Undo or
    /// Redo reaches from before a follow is brought in line on arrival.
    rendered: u64,
}

/// A review's counts (`ReviewText::counts`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    pub proposed: u64,
    pub replaced: u64,
    pub kept: u64,
}

pub(crate) fn text_revision(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

impl ReviewText {
    pub fn new(text: String) -> Self {
        let mut document = Self {
            text_revision: text_revision(&text),
            text,
            ..Default::default()
        };
        let text = document.text.clone();
        document.review.refresh(&text);
        document.set_door(ReviewDoor::default());
        document
    }

    /// The review as the document keeps it: format 3, by name in its
    /// door's table.
    pub(crate) fn saved_review(&self) -> Result<SavedReview, CoreError> {
        (self.review.save_names(&self.text)).map_err(|_| {
            CoreError::review("A replaced name is missing from its names. Review it again.")
        })
    }

    /// Its names, made in a stand-in before it had a table, admitted into
    /// `door`'s table by `admit` (`Vault::admit_new`), which it asks from
    /// now on: its text takes the aliases they have there, and it reopens
    /// over that table, Undo starting afresh. Only the names its state now
    /// uses are admitted. A review that goes on over the table as it is
    /// keeps its history unless the table lacks a name it made before;
    /// then Undo starts over here too (the maintainer, 2026-12-20). A
    /// review on a table already just takes `door`.
    pub(crate) fn adopt(
        &mut self,
        door: ReviewDoor,
        admit: impl FnOnce(&Incoming) -> Result<Translation, CoreError>,
    ) -> Result<(), CoreError> {
        let ReviewDoor::StandIn(local) = &self.door else {
            self.set_door(door);
            return Ok(());
        };
        // A table that held names before brings those this review lacks
        // as proposals; one it alone fills (an Unfiled first save) has
        // none, and discovery stays owed as it was.
        let held = !door.names().names().is_empty();
        let saved = self.saved_review()?;
        // What the review refers to comes, with the names on its links: a
        // mark Undo took back left its name in the stand-in only.
        let mut used = referred(&saved);
        let all = mdoc_pii::names::Names::names(local.as_ref());
        loop {
            let linked: Vec<String> = (all.iter())
                .filter(|name| used.contains(&name.id))
                .filter_map(|name| name.merged_into.clone())
                .filter(|into| !used.contains(into))
                .collect();
            if linked.is_empty() {
                break;
            }
            used.extend(linked);
        }
        let names: Vec<_> = all
            .into_iter()
            .filter(|name| used.contains(&name.id))
            .collect();
        // Nothing to translate: the review goes on over the table as it
        // is, the scan and discovery it owes with it, and its Undo unless
        // a name it made is lacking.
        if names.is_empty() {
            self.set_door(door);
            self.start_over_if_a_name_is_lacking();
            if held {
                self.propose_door_names();
            }
            return Ok(());
        }
        let incoming = Incoming {
            names: (names.into_iter())
                .map(|name| IncomingName {
                    slots: (name.wordings.iter())
                        .map(|(number, _)| number + 1)
                        .max()
                        .unwrap_or(0),
                    erased: Vec::new(),
                    wordings: (name.wordings.into_iter())
                        .map(|(number, wording)| (number, wording.to_string()))
                        .collect(),
                    id: name.id,
                    alias: name.alias,
                    custom: name.custom,
                    category: name.category,
                    forgotten: name.forgotten,
                    merged_into: name.merged_into,
                })
                .collect(),
        };
        let by = admit(&incoming)?;
        self.set_door(door);
        // Every name kept its id and wording numbers and shows as it did
        // (an Unfiled first save): the review goes on over the table as it
        // is, the discovery it owes with it, and its Undo unless a name it
        // made is lacking.
        let same = (by.names.iter()).all(|(was, is)| was == is)
            && (by.wordings.iter()).all(|(was, is)| was == is);
        if !(same && self.review.render(&self.text).is_empty()) {
            // Rebuilt: a scan of edited text it owed is owed still.
            let owed = self.review.edits_unscanned();
            self.reopen_as_now(saved, &by)?;
            if owed {
                self.review.owe_whole_text();
            }
        } else {
            // Its names show as the groups the table put them in.
            self.review.regroup();
            self.start_over_if_a_name_is_lacking();
        }
        if held {
            self.propose_door_names();
        }
        Ok(())
    }

    /// `saved` over its door as it is now: each replaced occurrence takes
    /// the alias its name shows as now (Decision 54), every reference kept.
    pub(crate) fn reopen_now(&mut self, saved: SavedReview) -> Result<(), CoreError> {
        let same = Translation {
            names: (referred(&saved).into_iter())
                .map(|id| (id.clone(), id))
                .collect(),
            wordings: Default::default(),
        };
        self.reopen_as_now(saved, &same)
    }

    /// `saved`, its references mapped by `by`, in place of the review
    /// here, over its door: each replaced occurrence takes the alias its
    /// name shows as now, the text with it, and Undo starts afresh.
    pub(crate) fn reopen_as_now(
        &mut self,
        saved: SavedReview,
        by: &Translation,
    ) -> Result<(), CoreError> {
        // It opens over the text as stored, or not at all: the
        // translation edits each replaced occurrence to an alias, which
        // would make a range over more than one pass (Codex on #1693,
        // finding 2; on #1731, P2 5; on #1739).
        (saved.check_stored(&self.text)).map_err(|error| CoreError::review(error.to_string()))?;
        let door = self.door.clone();
        let names = door.names();
        let alias = |id: &str| names.shown(id).map(|name| name.alias);
        // A reopen or an admission is no move: what it leaves off stays
        // left off, under the names `by` gives (#1527 Decision 55).
        let left_off: Vec<mdoc_pii::names::NameRef> = (saved.left_off.iter())
            .filter_map(|at| {
                (by.wordings.get(at).cloned()).or_else(|| {
                    (by.names.get(&at.name)).map(|name| mdoc_pii::names::NameRef {
                        name: name.clone(),
                        wording: at.wording,
                    })
                })
            })
            .collect();
        let (mut saved, text) = saved.translated(&self.text, by, &alias);
        saved.left_off = left_off;
        // A hint dismissed here stays dismissed under the names `by` gives
        // (Codex on #1704, finding 2).
        let to = |id: NameId| by.names.get(&id).cloned().unwrap_or(id);
        self.dismissed = (std::mem::take(&mut self.dismissed).into_iter())
            .map(|(a, b)| (to(a), to(b)))
            .collect();
        if text != self.text {
            let dismissed = std::mem::take(&mut self.dismissed);
            *self = Self::new(text);
            self.dismissed = dismissed;
            self.set_door(door);
        }
        self.reopen(saved)
    }

    /// The review `saved` from this text in place of the one here, with no
    /// rescan: undo starts afresh and the mentions take new ids, as in a
    /// document just opened; hints dismissed here stay dismissed.
    pub(crate) fn reopen(&mut self, saved: SavedReview) -> Result<(), CoreError> {
        let mut reopened = Self {
            text: self.text.clone(),
            text_revision: self.text_revision,
            ..Default::default()
        };
        let names = self.door.names();
        reopened.review = Review::restore_names(saved, &reopened.text, names, reopened.history)
            .map_err(|error| CoreError::review(error.to_string()))?;
        reopened.set_door(self.door.clone());
        reopened.dismissed = std::mem::take(&mut self.dismissed);
        *self = reopened;
        self.sync_ids();
        Ok(())
    }

    /// Whether its names are still its stand-in's, not yet a table's.
    pub(crate) fn stands_in(&self) -> bool {
        matches!(self.door, ReviewDoor::StandIn(_))
    }

    /// The review asks `door` for its names from now on.
    pub(crate) fn set_door(&mut self, door: ReviewDoor) {
        door.attach(&mut self.review);
        self.followed = door.names().revision();
        self.rendered = self.followed;
        self.door = door;
    }

    /// Its door's table as it is now, followed (#1696): a rename, merge,
    /// unmerge or Forget made elsewhere shows in its text, as replaced
    /// occurrences show their names' aliases now (Decision 54). No step:
    /// its edits, Undo and `left_off` stay, and a state Undo or Redo
    /// reaches later is brought in line too. False when its door has not
    /// changed since it last followed.
    pub(crate) fn follow(&mut self) -> Result<bool, CoreError> {
        let door = self.door.names();
        door.reload()
            .map_err(|error| CoreError::review(error.to_string()))?;
        let revision = door.revision();
        if revision == self.followed {
            return Ok(false);
        }
        self.followed = revision;
        let text = self.text.clone();
        self.review.refresh(&text);
        self.review.regroup();
        self.render_followed();
        self.sync_ids();
        Ok(true)
    }

    /// This state's text in line with the table it last followed, if it
    /// was written before.
    pub(super) fn render_followed(&mut self) {
        if self.rendered != self.followed {
            self.correct_aliases();
            self.rendered = self.followed;
        }
    }

    /// Its Keeps of wordings another name of its door holds, proposed
    /// again (#1527 Decision 17): a Keep made where it was, before a move,
    /// is asked again where it went. The name a Keep's own proposal gave
    /// holds its wording too and asks nothing. No step.
    pub(crate) fn reask_kept(&mut self) {
        let own: HashSet<String> = (self.review.kept_mentions().into_iter())
            .filter_map(|(_, _, identity)| identity)
            .filter_map(|id| self.review.identity(id).map(|i| i.key.clone()))
            .collect();
        let mut holders: Vec<NameView> = (self.review.names().names().into_iter())
            .filter(|name| !own.contains(&name.id))
            .collect();
        // Names linked into one group are one holder (Decision 46). A
        // wording one group holds is asked under one of its names: the
        // one it shows as when that holds it, else the first that does.
        let group: Vec<String> = {
            let door = self.review.names();
            (holders.iter())
                .map(|name| {
                    door.shown(&name.id)
                        .map_or_else(|| name.id.clone(), |s| s.id)
                })
                .collect()
        };
        let mut held: HashMap<Arc<str>, Vec<usize>> = HashMap::new();
        for (at, name) in holders.iter().enumerate() {
            let unique: HashSet<&Arc<str>> = name.wordings.iter().map(|(_, w)| w).collect();
            for wording in unique {
                held.entry(wording.clone()).or_default().push(at);
            }
        }
        // A wording several groups hold is not asked again: it stays kept
        // until the user acts, and no name is made for it here. This
        // narrows Decision 46, whose proposal under no name pii cannot hold
        // (hub on #1693, Codex finding 5).
        let carrier: HashMap<Arc<str>, usize> = (held.into_iter())
            .filter_map(|(wording, at)| {
                let groups: HashSet<&str> = at.iter().map(|&i| group[i].as_str()).collect();
                let shown = at.iter().find(|&&i| holders[i].id == group[i]);
                (groups.len() == 1).then(|| (wording, *shown.unwrap_or(&at[0])))
            })
            .collect();
        for (at, name) in holders.iter_mut().enumerate() {
            name.wordings
                .retain(|(_, wording)| carrier.get(wording) == Some(&at));
        }
        holders.retain(|name| !name.wordings.is_empty());
        if self.review.repropose_kept(&holders, self.history) > 0 {
            self.sync_ids();
        }
    }

    /// The names its door holds that it lacks, proposed: another
    /// document's, or those a review begun elsewhere joins. No step.
    pub(crate) fn propose_door_names(&mut self) {
        self.propose_door_names_but(&[]);
    }

    /// Its door's names it lacks proposed, but for the wordings
    /// `left_off` names: a mark here Undo took back stays off until
    /// another document names it (#1527 Decision 55).
    pub(crate) fn propose_door_names_but(&mut self, left_off: &[mdoc_pii::names::NameRef]) {
        let text = self.text.clone();
        if self.review.propose_known_but(&text, left_off) > 0 {
            self.sync_ids();
        }
    }

    /// Every mention's range, proposed, replaced or kept, in source order.
    pub(crate) fn mention_ranges(&self) -> Vec<Range<usize>> {
        let review = &self.review;
        let mut ranges: Vec<_> = review
            .candidates()
            .iter()
            .map(|c| c.range.clone())
            .chain(review.applied().iter().map(|a| a.range.clone()))
            .chain(
                review
                    .kept_mentions()
                    .into_iter()
                    .map(|(range, _, _)| range),
            )
            .collect();
        ranges.sort_by_key(|r| (r.start, r.end));
        ranges.dedup();
        ranges
    }

    /// Proposed, replaced and kept mentions, as the snapshot and lists
    /// count them.
    pub(crate) fn counts(&self) -> Counts {
        let review = &self.review;
        Counts {
            proposed: review
                .candidates()
                .iter()
                .filter(|c| review.variant(c.variant).is_some())
                .count() as u64,
            replaced: review.applied().len() as u64,
            kept: review.kept_mentions().len() as u64,
        }
    }

    /// Give the mentions as they are now their ids.
    pub fn sync_ids(&mut self) {
        let ranges = self.mention_ranges();
        self.ids.sync(ranges);
    }

    /// The mention with id `id` now.
    pub fn mention_range(&mut self, id: u64) -> Option<Range<usize>> {
        self.sync_ids();
        self.ids.range(id)
    }

    /// Every change shows in this: the review's revision, the history's
    /// state and the hints dismissed.
    pub fn change_key(&self) -> (u64, u64, usize) {
        (self.review.revision(), self.history, self.dismissed.len())
    }

    // ---- The editor's part --------------------------------------------------

    /// Replace sorted, non-overlapping ranges as one history step, as
    /// `EditorState::replace_ranges` does; an empty list is a metadata
    /// checkpoint (`checkpoint_metadata`). Refuses invalid geometry.
    fn commit_edits(&mut self, edits: &[(Range<usize>, String)]) -> Result<(), CoreError> {
        let mut end = 0;
        for (range, _) in edits {
            if range.start < end
                || range.start >= range.end
                || range.end > self.text.len()
                || !self.text.is_char_boundary(range.start)
                || !self.text.is_char_boundary(range.end)
            {
                return Err(CoreError::review(
                    "Document changed. Review the replacement again.",
                ));
            }
            end = range.end;
        }
        debug_assert!(self.base.is_some(), "every change is part of a step");
        self.commit_checked(edits);
        Ok(())
    }

    /// `commit_edits` once the geometry is checked: the text changes and
    /// the review follows, as the next history state.
    fn commit_checked(&mut self, edits: &[(Range<usize>, String)]) {
        let source_edits = if edits.is_empty() {
            vec![SourceEdit {
                range: 0..0,
                new_len: 0,
            }]
        } else {
            for (range, replacement) in edits.iter().rev() {
                self.text.replace_range(range.clone(), replacement);
            }
            edits
                .iter()
                .map(|(range, replacement)| SourceEdit {
                    range: range.clone(),
                    new_len: replacement.len(),
                })
                .collect()
        };
        if !edits.is_empty() {
            self.text_revision = text_revision(&self.text);
        }
        self.ids.edited(&source_edits);
        self.edits.push(source_edits.clone());
        let before = self.history;
        // Past every state the history still reaches: a step Redo keeps
        // (a refused one, P2-7 of the review on #1654) never shares one.
        self.history = self.retained().into_iter().max().unwrap_or(before) + 1;
        self.transaction += 1;
        let transaction = EditorTransaction {
            revision: self.transaction,
            changes: vec![HistoryChange {
                copies: vec![],
                before,
                after: self.history,
                edits: source_edits,
            }],
            retained: self.retained(),
        };
        self.review.on_transaction(&transaction, &self.text);
    }

    /// A metadata-only review change as its own step (`checkpoint_review`).
    fn checkpoint<R>(&mut self, change: impl FnOnce(&mut Review) -> R) -> Result<R, CoreError> {
        let old = self.review.identity_snapshot();
        let before = self.history;
        self.commit_edits(&[])?;
        let result = change(&mut self.review);
        self.review
            .commit_identity_snapshot(before, self.history, old);
        Ok(result)
    }

    /// Commit planned replacements as one step, or a checkpoint when there
    /// are none (`commit_plans`). `policy_before` is the identity policy
    /// before a staged mapping change.
    fn commit_plans(
        &mut self,
        plans: &[ReplacementPlan],
        policy_before: Option<IdentitySnapshot>,
    ) -> Result<(), CoreError> {
        let before = self.history;
        let review = &mut self.review;
        // Staged without asking the door again: it did the action once,
        // and keeps it (round 2, finding 2).
        let staged = policy_before.as_ref().map(|old| {
            let next = review.identity_snapshot();
            review.stage_identity_snapshot(old.clone());
            next
        });
        let added = review.prepare_replacements(plans);
        let edits: Vec<_> = plans
            .iter()
            .map(|p| (p.range.clone(), p.after.to_string()))
            .collect();
        if let Err(error) = self.commit_edits(&edits) {
            // Not committed: the door takes the action back.
            if let (Some(old), Some(next)) = (policy_before, staged) {
                self.review.stage_identity_snapshot(next);
                self.review.restore_identity_snapshot(old);
            }
            return Err(error);
        }
        let review = &mut self.review;
        if let (Some(old), Some(next)) = (policy_before, staged) {
            review.stage_identity_snapshot(next);
            review.commit_identity_snapshot(before, self.history, old);
        }
        review.commit_replacements(self.history, added);
        Ok(())
    }

    /// `plans` replaced, each pinned to the name in `names` at its index:
    /// one its door holds forgotten (#1698).
    fn commit_pinned(
        &mut self,
        plans: &[ReplacementPlan],
        names: Vec<mdoc_pii::names::NameRef>,
    ) -> Result<(), CoreError> {
        let added = self.review.prepare_pinned(plans, names);
        let edits: Vec<_> = (plans.iter())
            .map(|p| (p.range.clone(), p.after.to_string()))
            .collect();
        self.commit_edits(&edits)?;
        self.review.commit_replacements(self.history, added);
        Ok(())
    }

    /// Return applied occurrences to their prior text as one step; `keep`
    /// records Keep decisions, otherwise they are proposed again
    /// (`revert_applied`). Returns the edits made.
    fn revert_applied(
        &mut self,
        ids: &HashSet<u64>,
        reverted: Reverted,
    ) -> Result<Vec<(Range<usize>, String)>, CoreError> {
        if !self.review.matches_history(self.history) {
            return Err(CoreError::review(
                "Document changed. Review the replacement again.",
            ));
        }
        let edits = if reverted == Reverted::NotAName {
            self.review.reversion_edits_to_originals(&self.text, ids)
        } else {
            self.review.reversion_edits(&self.text, ids)
        }
        .map_err(CoreError::review)?;
        let restored = self.review.prepare_restore(&edits);
        self.commit_edits(&edits)?;
        match reverted {
            Reverted::Kept => self.review.commit_restore(self.history, restored),
            Reverted::NotAName => self.review.commit_not_a_name(self.history, restored),
            Reverted::Proposed => self.review.commit_unapply(self.history, restored),
        }
        self.refresh();
        Ok(edits)
    }

    fn refresh(&mut self) {
        let text = self.text.clone();
        self.review.refresh(&text);
    }

    /// Copy for AI's text: the note naming the first applied aliases,
    /// then the text, built by `mdoc_pii::handoff` as desktop builds it.
    pub fn copy_for_ai(&self) -> String {
        mdoc_pii::handoff::for_ai(
            &self.text,
            self.review.applied().iter().map(|a| a.step.after.as_ref()),
        )
    }

    // ---- Lookups ------------------------------------------------------------

    /// The pending, applied or kept mention at exactly `range`.
    pub fn at(&self, range: &Range<usize>) -> Option<At> {
        let review = &self.review;
        if let Some(c) = review.candidates().iter().find(|c| c.range == *range) {
            return Some(At::Proposed {
                variant: c.variant,
                identity: review.occurrence_identity(c.variant, &c.range),
            });
        }
        if let Some(a) = review.applied().iter().find(|a| a.range == *range) {
            return Some(At::Replaced {
                id: a.id,
                identity: a.step.identity,
            });
        }
        review
            .kept_mentions()
            .into_iter()
            .find(|(r, _, _)| r == range)
            .map(|(_, _, identity)| At::Kept { identity })
    }

    /// Pending mentions (variant, range) and applied ids of `identity`.
    fn occurrences(&self, identity: u64) -> (Vec<(u64, Range<usize>)>, Vec<u64>) {
        let review = &self.review;
        let pending = review
            .candidates()
            .iter()
            .filter(|c| review.occurrence_identity(c.variant, &c.range) == Some(identity))
            .map(|c| (c.variant, c.range.clone()))
            .collect();
        let applied = review
            .applied()
            .iter()
            .filter(|a| a.step.identity == identity)
            .map(|a| a.id)
            .collect();
        (pending, applied)
    }

    fn mention(&self, range: &Range<usize>) -> Result<At, CoreError> {
        self.at(range)
            .ok_or_else(|| CoreError::review("Document changed. Review it again."))
    }

    /// The original wording of the mention at `range`.
    fn original_at(&self, range: &Range<usize>) -> String {
        match self.at(range) {
            Some(At::Replaced { id, .. }) => self
                .review
                .applied_occurrence(id)
                .map(|a| self.review.applied_wording(a).to_string())
                .unwrap_or_default(),
            Some(_) => self.text.get(range.clone()).unwrap_or_default().to_owned(),
            None => String::new(),
        }
    }

    /// A step deciding the mention at `range`.
    fn decision(&self, kind: StepKind, range: &Range<usize>) -> Step {
        let identity = self.at(range).and_then(|at| self.entity(&at));
        Step::new(
            kind,
            self.original_at(range),
            Focus {
                range: Some(range.clone()),
                identity,
            },
        )
    }

    // ---- Merge hints --------------------------------------------------------

    /// Merge hints without the dismissed ones.
    pub fn merge_hints(&self) -> Vec<MergeHint> {
        let mut hints = self.review.merge_hints();
        hints.retain(|hint| {
            !(self.hint_ids(hint)).is_some_and(|(a, b)| {
                self.dismissed.contains(&(a.clone(), b.clone())) || self.dismissed.contains(&(b, a))
            })
        });
        hints
    }

    /// The ids of a hint's two names, `from`'s first.
    fn hint_ids(&self, hint: &MergeHint) -> Option<(NameId, NameId)> {
        let id = |identity| {
            (self.review.identity(identity))
                .map(|i| i.key.clone())
                .filter(|key| !key.is_empty())
        };
        Some((id(hint.from)?, id(hint.into)?))
    }

    /// × on the hint from `from` into `into`: it stays hidden, and saving
    /// keeps it hidden in the Project. Not an undo step, as on desktop.
    pub fn dismiss_hint(&mut self, from: u64, into: u64) -> Result<(), CoreError> {
        let hint = self
            .merge_hints()
            .into_iter()
            .find(|hint| hint.from == from && hint.into == into)
            .and_then(|hint| self.hint_ids(&hint))
            .ok_or_else(|| CoreError::review("That hint is no longer shown."))?;
        self.dismissed.insert(hint);
        Ok(())
    }

    /// Hints the Project's documents dismissed (`Project::dismissed_hint_ids`).
    pub fn dismiss_ids(&mut self, ids: &[(NameId, NameId)]) {
        self.dismissed.extend(ids.iter().cloned());
    }

    /// Every dismissed pair of ids, sorted, for the Project.
    pub fn dismissed_ids(&self) -> Vec<(NameId, NameId)> {
        let mut ids: Vec<_> = self.dismissed.iter().cloned().collect();
        ids.sort_unstable();
        ids
    }

    // ---- Transitions --------------------------------------------------------

    /// Scan results, or injected candidates, as proposals (`complete_pii_scan`).
    pub fn ingest(&mut self, detections: Vec<Detection>) -> Result<(), CoreError> {
        let text = self.text.clone();
        self.review
            .ingest(&text, detections)
            .map_err(CoreError::review)
    }

    /// A selection added as proposals of every exact repeat
    /// (`add_manual_candidate`): `picked` is taken for new wording, else the
    /// guess; proposed wording keeps its own category.
    ///
    /// The selection is taken as Hide name's callout shows it: snapped to
    /// whole words and trimmed (`hide_target`) when that leaves a name to
    /// hide, else as it is. Returns the range marked.
    pub fn add_selection(
        &mut self,
        range: Range<usize>,
        picked: Option<Category>,
    ) -> Result<Range<usize>, CoreError> {
        let range = match self.text.get(range.clone()) {
            Some(_) => self
                .review
                .selection_target(&self.text, range.clone())
                .unwrap_or(range),
            None => range,
        };
        let source = self.text.clone();
        let wording = source
            .get(range.clone())
            .ok_or_else(|| CoreError::invalid("The selection is not in the text."))?;
        let category = match self.review.proposed_wording_category(wording) {
            Some(category) => category,
            None => picked.unwrap_or_else(|| mdoc_detect::guess_category(&source, range.clone())),
        };
        // Checked first, so a refused selection makes no step.
        Review::validate_manual(&source, range.clone()).map_err(CoreError::review)?;
        let step = Step::new(
            StepKind::Mark,
            wording,
            Focus {
                range: Some(range.clone()),
                identity: None,
            },
        );
        self.step(step, |document, step| {
            document
                .checkpoint(|review| review.add_manual(&source, range.clone(), category))?
                .map_err(CoreError::review)?;
            step.after = Focus {
                identity: document.at(&range).and_then(|at| document.entity(&at)),
                range: Some(range.clone()),
            };
            Ok(())
        })?;
        Ok(range)
    }

    /// Replace the proposals in scope (`apply_scope`): this mention, or
    /// every proposal of its identity, whatever state the mention picked
    /// is in. A kept mention is proposed again first, with its identity's
    /// other kept mentions under All (`toggle_replace`).
    pub fn replace(&mut self, range: Range<usize>, scope: Scope) -> Result<(), CoreError> {
        let step = self.decision(StepKind::Replace, &range);
        self.step(step, |document, _| document.replace_now(range, scope))
    }

    fn replace_now(&mut self, range: Range<usize>, scope: Scope) -> Result<(), CoreError> {
        let at = self.mention(&range)?;
        let mut identity = match at {
            At::Proposed { identity, .. } | At::Kept { identity } => identity,
            At::Replaced { identity, .. } => Some(identity),
        };
        if let At::Kept { .. } = at {
            let ranges: Vec<_> = match (scope, identity) {
                (Scope::All, Some(identity)) => self
                    .review
                    .kept_mentions()
                    .into_iter()
                    .filter(|(_, _, id)| *id == Some(identity))
                    .map(|(r, _, _)| r)
                    .collect(),
                _ => vec![range.clone()],
            };
            let source = self.text.clone();
            self.checkpoint(|review| review.propose_kept_mentions(&source, &ranges))?;
            // Proposed again, a mention without an identity has one now.
            if let Some(At::Proposed { identity: now, .. }) = self.at(&range) {
                identity = identity.or(now);
            }
        }
        let ranges: HashSet<_> = match (scope, identity) {
            (Scope::All, Some(identity)) => self
                .occurrences(identity)
                .0
                .into_iter()
                .map(|(_, r)| (r.start, r.end))
                .collect(),
            (Scope::This, _) if matches!(at, At::Replaced { .. }) => return Ok(()),
            _ => HashSet::from([(range.start, range.end)]),
        };
        let plans: Vec<_> = self
            .review
            .pending_plans(&self.text, &HashMap::new())
            .map_err(CoreError::review)?
            .into_iter()
            .filter(|p| ranges.contains(&(p.range.start, p.range.end)))
            .collect();
        if plans.is_empty() {
            return Ok(());
        }
        self.commit_plans(&plans, None)?;
        self.refresh();
        Ok(())
    }

    /// Replace every proposal and correct applied aliases (`apply_aliases`).
    pub fn replace_all(&mut self) -> Result<(), CoreError> {
        let step = Step::new(StepKind::ReplaceAll, String::new(), Focus::default());
        self.step(step, |document, step| {
            let before = document.review.remaining();
            document.replace_all_now()?;
            let replaced = before.saturating_sub(document.review.remaining());
            if replaced > 0 {
                step.subject = replaced.to_string();
            }
            Ok(())
        })
    }

    fn replace_all_now(&mut self) -> Result<(), CoreError> {
        let mut plans = self
            .review
            .alias_corrections(&self.text)
            .map_err(CoreError::review)?;
        plans.extend(
            self.review
                .pending_plans(&self.text, &HashMap::new())
                .map_err(CoreError::review)?,
        );
        plans.sort_by_key(|p| p.range.start);
        if plans.windows(2).any(|p| p[0].range.end > p[1].range.start) {
            return Err(CoreError::review("Candidates overlap. Review them again."));
        }
        if !plans.is_empty() {
            self.commit_plans(&plans, None)?;
        }
        self.refresh();
        Ok(())
    }

    /// Not a name: every mark in scope comes off, shown nowhere
    /// but still excluded, so Find names again doesn't propose it; applied
    /// mentions return to their originals first. One step.
    pub fn not_a_name(&mut self, range: Range<usize>, scope: Scope) -> Result<(), CoreError> {
        let step = self.decision(StepKind::NotAName, &range);
        self.step(step, |document, _| document.not_a_name_now(range, scope))
    }

    fn not_a_name_now(&mut self, range: Range<usize>, scope: Scope) -> Result<(), CoreError> {
        let kept_of = |document: &Self, identity: u64| -> HashSet<(usize, usize)> {
            document
                .review
                .kept_mentions()
                .into_iter()
                .filter(|(_, _, id)| *id == Some(identity))
                .map(|(r, _, _)| (r.start, r.end))
                .collect()
        };
        let (pending, applied, kept) = match (self.mention(&range)?, scope) {
            (
                At::Kept {
                    identity: Some(identity),
                },
                Scope::All,
            )
            | (
                At::Proposed {
                    identity: Some(identity),
                    ..
                },
                Scope::All,
            )
            | (At::Replaced { identity, .. }, Scope::All) => {
                let (pending, applied) = self.occurrences(identity);
                (pending, applied, kept_of(self, identity))
            }
            (At::Kept { .. }, _) => (
                Vec::new(),
                Vec::new(),
                HashSet::from([(range.start, range.end)]),
            ),
            (At::Proposed { variant, .. }, _) => {
                (vec![(variant, range)], Vec::new(), HashSet::new())
            }
            (At::Replaced { id, .. }, Scope::This) => (Vec::new(), vec![id], HashSet::new()),
        };
        if pending.is_empty() && applied.is_empty() && kept.is_empty() {
            return Ok(());
        }
        if applied.is_empty() {
            self.checkpoint(|review| review.not_a_name_mentions(pending, &kept))?;
            return Ok(());
        }
        let edits = self.revert_applied(&applied.into_iter().collect(), Reverted::NotAName)?;
        let shift_of = |range: &Range<usize>| -> isize {
            edits
                .iter()
                .filter(|(r, _)| r.end <= range.start)
                .map(|(r, text)| text.len() as isize - r.len() as isize)
                .sum()
        };
        let shifted = |range: Range<usize>| {
            let shift = shift_of(&range);
            range.start.saturating_add_signed(shift)..range.end.saturating_add_signed(shift)
        };
        let pending: Vec<_> = pending
            .into_iter()
            .map(|(variant, range)| (variant, shifted(range)))
            .collect();
        let kept: HashSet<_> = kept
            .into_iter()
            .map(|(start, end)| {
                let r = shifted(start..end);
                (r.start, r.end)
            })
            .collect();
        self.review.not_a_name_mentions(pending, &kept);
        Ok(())
    }

    /// Keep the originals in scope: proposals stop being proposed and
    /// applied mentions return to their originals, as one step
    /// (`keep_originals`, `keep_mentions_now`).
    pub fn keep(&mut self, range: Range<usize>, scope: Scope) -> Result<(), CoreError> {
        let step = self.decision(StepKind::Keep, &range);
        self.step(step, |document, _| document.keep_now(range, scope))
    }

    fn keep_now(&mut self, range: Range<usize>, scope: Scope) -> Result<(), CoreError> {
        let (pending, applied) = match (self.mention(&range)?, scope) {
            (
                At::Kept {
                    identity: Some(identity),
                },
                Scope::All,
            )
            | (
                At::Proposed {
                    identity: Some(identity),
                    ..
                },
                Scope::All,
            )
            | (At::Replaced { identity, .. }, Scope::All) => self.occurrences(identity),
            (At::Kept { .. }, _) => return Ok(()),
            (At::Proposed { variant, .. }, _) => (vec![(variant, range)], Vec::new()),
            (At::Replaced { id, .. }, Scope::This) => (Vec::new(), vec![id]),
        };
        if pending.is_empty() && applied.is_empty() {
            return Ok(());
        }
        if applied.is_empty() {
            self.checkpoint(|review| review.keep_mentions(pending))?;
            return Ok(());
        }
        let edits = self.revert_applied(&applied.into_iter().collect(), Reverted::Kept)?;
        let shifted: Vec<_> = pending
            .into_iter()
            .map(|(variant, range)| {
                let shift: isize = edits
                    .iter()
                    .filter(|(r, _)| r.end <= range.start)
                    .map(|(r, text)| text.len() as isize - r.len() as isize)
                    .sum();
                (
                    variant,
                    range.start.saturating_add_signed(shift)
                        ..range.end.saturating_add_signed(shift),
                )
            })
            .collect();
        self.review.keep_mentions(shifted);
        Ok(())
    }
}

/// Every name `saved` refers to: its wordings', seeds' and owns', its
/// replaced occurrences', assignments', exclusions', owner pairs' and
/// left-off references'.
fn referred(saved: &SavedReview) -> HashSet<String> {
    (saved.wordings.iter())
        .flat_map(|w| {
            (w.name.iter().chain(&w.seed))
                .map(|r| r.name.clone())
                .chain(w.own.clone())
        })
        .chain(saved.applied.iter().map(|a| a.name.name.clone()))
        .chain(saved.assignments.iter().map(|a| a.name.clone()))
        .chain(saved.exclusions.iter().filter_map(|e| e.name.clone()))
        .chain(
            saved
                .owners
                .iter()
                .flat_map(|(a, b)| [a.clone(), b.clone()]),
        )
        .chain(saved.left_off.iter().map(|r| r.name.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdoc_pii::Recognizer;

    fn detect(text: &str, wording: &str, category: Category) -> Vec<Detection> {
        text.match_indices(wording)
            .map(|(start, _)| Detection {
                range: start..start + wording.len(),
                category,
                score: 0.9,
                recognizer: Recognizer::Model,
            })
            .collect()
    }

    fn document(text: &str, names: &[(&str, Category)]) -> ReviewText {
        let mut document = ReviewText::new(text.into());
        let detections = names
            .iter()
            .flat_map(|(wording, category)| detect(text, wording, *category))
            .collect();
        document.ingest(detections).unwrap();
        document
    }

    fn range(text: &str, wording: &str, nth: usize) -> Range<usize> {
        let start = text.match_indices(wording).nth(nth).unwrap().0;
        start..start + wording.len()
    }

    /// An alias as written names the name whose alias it is (Codex on
    /// #1719, finding 2): a custom `PERSON-2` restores to its own name,
    /// not to the name whose generated `PERSON_2` it also reads as, in a
    /// reply and at the head of its row. Forgotten, it stays as written.
    #[test]
    fn a_custom_alias_restores_to_its_own_name() {
        let text = "Carl Ames met Boris Kay.";
        let mut document = document(
            text,
            &[
                ("Carl Ames", Category::Person),
                ("Boris Kay", Category::Person),
            ],
        );
        document.replace_all().unwrap();
        let carl = range(&document.text.clone(), "PERSON_1", 0);
        document.rename(carl, Scope::All, "PERSON-2").unwrap();
        assert_eq!(document.text, "PERSON-2 met PERSON_2.");
        let restored = |document: &ReviewText| {
            let names = document.review.names().names();
            crate::text::RestoredReply::of_names(names, "PERSON-2 and PERSON_2 met.").text
        };
        assert_eq!(restored(&document), "Carl Ames and Boris Kay met.");
        document.sync_ids();
        let rows = super::super::snapshot::of("", &Default::default(), &document, None, true);
        let carl = (rows.identities.iter())
            .find(|row| row.alias == "PERSON-2")
            .unwrap();
        assert_eq!(carl.originals[0], "Carl Ames");
        let names = document.door.names();
        names
            .forget(&names.alias_holder("PERSON-2").unwrap())
            .unwrap();
        assert_eq!(restored(&document), "PERSON-2 and Boris Kay met.");
    }

    // ---- Undo and redo ---------------------------------------------

    /// What the review screen shows, without the history's ends.
    fn shown(document: &mut ReviewText) -> String {
        document.sync_ids();
        let snapshot = super::super::snapshot::of("", &Default::default(), document, None, true);
        let mut shown = format!("{}\n", snapshot.text);
        for m in &snapshot.mentions {
            shown += &format!(
                "{}..{} {:?} {} {} {:?}\n",
                m.range.start,
                m.range.end,
                m.state,
                m.alias.as_deref().unwrap_or("-"),
                m.original,
                m.category
            );
        }
        for i in &snapshot.identities {
            shown += &format!(
                "{} {:?} {:?} {:?}\n",
                i.alias, i.category, i.originals, i.owner
            );
        }
        for h in &snapshot.link_hints {
            shown += &format!("hint {} → {}\n", h.from, h.into);
        }
        shown
    }

    /// Undo reaches `before` exactly, and Redo the state after, twice over.
    fn round_trip(document: &mut ReviewText, before: &str) {
        let after = shown(document);
        assert_ne!(before, after, "the step changed nothing");
        for _ in 0..2 {
            assert!(document.undo());
            assert_eq!(shown(document), before, "undo");
            assert!(document.redo());
            assert_eq!(shown(document), after, "redo");
        }
    }

    fn undo_label(document: &ReviewText) -> String {
        document.undo_step().unwrap().0.label()
    }

    #[test]
    fn replace_and_keep_undo_and_redo_one_step_each() {
        let text = "Ann Lee called Bob Hart. Ann Lee wrote to Bob Hart.";
        let mut document = document(
            text,
            &[
                ("Ann Lee", Category::Person),
                ("Bob Hart", Category::Person),
            ],
        );
        assert!(!document.can_undo() && !document.can_redo());
        assert!(!document.undo(), "nothing to undo");
        let start = shown(&mut document);
        let ann = range(text, "Ann Lee", 1);
        document.replace(ann.clone(), Scope::This).unwrap();
        assert_eq!(undo_label(&document), "Replace · Ann Lee");
        round_trip(&mut document, &start);
        // After Undo, Redo names the step and where it acts now.
        document.undo();
        let (step, focus) = document.redo_step().unwrap();
        assert_eq!(step.kind, StepKind::Replace);
        assert_eq!(focus.range, Some(ann));
        document.redo();
        // Undo names where it acted after: the alias's range.
        let alias = range(&document.text.clone(), "PERSON_1", 0);
        assert_eq!(document.undo_step().unwrap().1.range, Some(alias));

        let replaced = shown(&mut document);
        let bob = range(&document.text.clone(), "Bob Hart", 0);
        document.keep(bob, Scope::All).unwrap();
        assert_eq!(undo_label(&document), "Keep · Bob Hart");
        round_trip(&mut document, &replaced);

        // Keep of a replaced mention returns its original, one step.
        let kept = shown(&mut document);
        let alias = range(&document.text.clone(), "PERSON_1", 0);
        document.keep(alias, Scope::This).unwrap();
        assert_eq!(document.text, text);
        round_trip(&mut document, &kept);

        // Replace on a kept mention proposes it again and replaces it: one step.
        let before = shown(&mut document);
        document
            .replace(range(text, "Bob Hart", 1), Scope::All)
            .unwrap();
        assert_eq!(
            document.text,
            "Ann Lee called PERSON_2. Ann Lee wrote to PERSON_2."
        );
        round_trip(&mut document, &before);
    }
}
