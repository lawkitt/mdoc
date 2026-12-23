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
mod name_ids;
mod selection;
mod typing;
pub(crate) mod words;

pub(crate) use door::ReviewDoor;

use crate::{
    App, CoreError,
    kept_exits::KeptExits,
    review::{
        PlanError, Replacing, Reverted, Reverting, apply_all_plans, doubtful, keep_shifted,
        mark_target, marked_category, not_a_name_shifted, occurrences,
    },
};
pub use history::StepKind;
pub(crate) use history::{Focus, Step};
use mdoc_history::{EditorTransaction, HistoryChange, SourceEdit};
use mdoc_pii::{
    Category, Detection, IdentitySnapshot, Review,
    merge_hints::MergeHint,
    names::{NameId, NameRef},
    saved::SavedReview,
    tracking::ReplacementPlan,
};
use mdoc_vault::names::Incoming;
pub(crate) use name_ids::{NameIds, is_session_key};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};
pub use typing::Typed;

/// Where a decision or an identity change reaches (the review sheet's
/// scope chip).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Just this mention.
    This,
    /// Every mention of its identity.
    All,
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
    /// The session keys given out for its identities with no name: a review
    /// opened in place of this one numbers its own, so it starts with none.
    session_keys: name_ids::SessionKeys,
    /// The text's hash, taken when it changes: an app keeps what it built
    /// from the text while this stays.
    pub text_revision: u64,
    /// The run of typing the next typed edit may join (`typing`).
    typing: typing::Run,
    /// Where the review's names live: its owner's table, or a stand-in
    /// until it has one. A review that replaces this one asks it too.
    door: ReviewDoor,
    /// What a Replace left as it was, and why ([`Self::say_run_on`]), or the
    /// last Undo or Redo its names refused: another document changed
    /// a name since (#1645). Until the next step.
    pub(super) refused: Option<String>,
    /// Its door's revision when it last followed its table (#1696).
    followed: u64,
    /// The `followed` its text was brought in line with: a state Undo or
    /// Redo reaches from before a follow is brought in line on arrival.
    rendered: u64,
    /// The aliases each exit carried before its first save, read over its
    /// stand-in: that save records them under the table it joins.
    unsaved_exits: KeptExits,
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

    /// The review as the document keeps it: by name in its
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
        admit: impl FnOnce(&Incoming) -> Result<(), CoreError>,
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
        // A name an exit before this save carried comes: its record names it.
        used.extend(self.unsaved_exits.names().cloned());
        let table = local.table();
        let all = &table.names;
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
        let comes = |id: &str| used.iter().any(|name| name == id);
        let incoming = Incoming::bring(&table, &self.text, &comes, &|_, _| true, &|_| false);
        // No name to bring: the review goes on over the table as it
        // is, the scan and discovery it owes with it, and its Undo unless
        // a name it made is lacking.
        if incoming.names.is_empty() {
            self.set_door(door);
            self.start_over_if_a_name_is_lacking();
            if held {
                self.propose_door_names();
            }
            return Ok(());
        }
        admit(&incoming)?;
        self.set_door(door);
        // Its names show as they did (an Unfiled first save): the review
        // goes on over the table as it is, the discovery it owes with it,
        // and its Undo unless a name it made is lacking.
        if !self.review.render(&self.text).is_empty() {
            // Rebuilt: a scan of edited text it owed is owed still.
            let owed = self.review.edits_unscanned();
            self.reopen_now(saved)?;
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

    /// `saved` in place of the review here, over its door as it is now:
    /// each replaced occurrence takes the alias its name shows as now
    /// (Decision 54), the text with it, every reference kept, and Undo
    /// starts afresh.
    pub(crate) fn reopen_now(&mut self, saved: SavedReview) -> Result<(), CoreError> {
        // It opens over the text as stored, or not at all: a range over more
        // than an alias would pass once edited to one (Codex on #1693,
        // finding 2; on #1731, P2 5; on #1739).
        (saved.check_stored(&self.text)).map_err(|error| CoreError::review(error.to_string()))?;
        let door = self.door.clone();
        let names = door.names();
        let alias = |id: &str| names.shown(id).map(|name| name.alias);
        let (saved, text) = saved.rendered(&self.text, &NameRef::clone, &alias);
        if text != self.text {
            let dismissed = std::mem::take(&mut self.dismissed);
            // Exits before the first save stay for it, each alias as it
            // left and the name id it stood for, whatever alias that name
            // shows as now (reader R on #2014, R1).
            let exits = std::mem::take(&mut self.unsaved_exits);
            *self = Self::new(text);
            self.dismissed = dismissed;
            self.unsaved_exits = exits;
            self.set_door(door);
        }
        self.reopen(saved)?;
        // Its proposals too: a merge taken back while it was closed leaves
        // the surname to neither (#2093).
        self.follow_table();
        self.sync_ids();
        Ok(())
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
        reopened.unsaved_exits = std::mem::take(&mut self.unsaved_exits);
        *self = reopened;
        self.sync_ids();
        Ok(())
    }

    /// Its stand-in's new names take `counter`'s numbers.
    pub(crate) fn draw_from(&self, counter: std::sync::Arc<dyn mdoc_pii::names::Counter>) {
        if let ReviewDoor::StandIn(local) = &self.door {
            local.draw_from(counter);
        }
    }

    /// Whether its names are still its stand-in's, not yet a table's.
    pub(crate) fn stands_in(&self) -> bool {
        matches!(self.door, ReviewDoor::StandIn(_))
    }

    /// `text`, taken before the first save: the aliases it carries over the
    /// stand-in. `None` once it has a table: the Vault reads it then.
    pub(crate) fn read_unsaved(&self, text: &str) -> Option<mdoc_vault::exits::Unsaved> {
        match &self.door {
            ReviewDoor::StandIn(local) => Some(self.read_unsaved_over(None, &local.table(), text)),
            _ => None,
        }
    }

    /// [`Self::read_unsaved`] over `table`: that of `project`, which it
    /// joined and is not saved in yet, or its stand-in.
    pub(crate) fn read_unsaved_over(
        &self,
        project: Option<String>,
        table: &mdoc_vault::names::NamesTable,
        text: &str,
    ) -> mdoc_vault::exits::Unsaved {
        let placed = self.review.placed_aliases();
        self.unsaved_exits.read(project, table, text, &placed)
    }

    /// `exit` left: kept for the first save.
    pub(crate) fn keep_exit(&mut self, exit: mdoc_vault::exits::Unsaved) {
        self.unsaved_exits.keep(exit);
    }

    /// The exits kept for the first save recorded by `record`, which keeps
    /// them for the next save when it fails.
    pub(crate) fn record_unsaved_exits<E>(
        &mut self,
        record: impl FnOnce(&[mdoc_vault::exits::Unsaved]) -> Result<(), E>,
    ) -> Result<(), E> {
        self.unsaved_exits.record(record)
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
    /// its edits and Undo stay, and a state Undo or Redo
    /// reaches later is brought in line too. False when its door has not
    /// changed since it last followed.
    pub(crate) fn follow(&mut self) -> Result<bool, CoreError> {
        self.read_names()?;
        let revision = self.door.names().revision();
        if revision == self.followed {
            return Ok(false);
        }
        self.followed = revision;
        self.follow_table();
        self.render_followed();
        self.sync_ids();
        Ok(true)
    }

    /// The review as the table last read is, before what reads its names:
    /// its text follows in [`Self::follow`].
    pub(crate) fn follow_table(&mut self) {
        let text = self.text.clone();
        self.review.follow_table(&text);
    }

    /// Its door's table read as stored, and whether that changed it; the
    /// review follows it in [`Self::follow`].
    pub(crate) fn read_names(&self) -> Result<bool, CoreError> {
        (self.door.names().reload()).map_err(|error| CoreError::review(error.to_string()))
    }

    /// This state's text in line with the table it last followed, if it
    /// was written before.
    pub(super) fn render_followed(&mut self) {
        if self.rendered != self.followed {
            self.correct_aliases();
            self.rendered = self.followed;
        }
    }

    /// The wordings Fix the words set aside, proposed again at an open.
    /// No step.
    pub(crate) fn propose_set_aside(&mut self) {
        if self.review.propose_set_aside() {
            self.refresh();
            self.sync_ids();
        }
    }

    /// The names its door holds that it lacks, proposed: another
    /// document's, those a review begun elsewhere joins, or a wording
    /// whose mark here Undo took back (#1955, decision 11). No step.
    pub(crate) fn propose_door_names(&mut self) {
        let text = self.text.clone();
        if self.review.propose_known(&text) > 0 {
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

    /// The ids the apps hold its identities by.
    pub fn name_ids(&self) -> NameIds<'_> {
        NameIds::of(&self.review, &self.session_keys)
    }

    /// The identity an app holds by `id`, while the review has it.
    pub fn identity_named(&self, id: &str) -> Option<u64> {
        (self.name_ids().identity(id)).filter(|id| self.review.identity(*id).is_some())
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
        self.checkpoint_at(|review, _| change(review))
    }

    /// `checkpoint`, told the state it makes.
    fn checkpoint_at<R>(
        &mut self,
        change: impl FnOnce(&mut Review, u64) -> R,
    ) -> Result<R, CoreError> {
        let old = self.review.identity_snapshot();
        let before = self.history;
        self.commit_edits(&[])?;
        let result = change(&mut self.review, self.history);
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
        let replacing = Replacing::new(&mut self.review, plans, policy_before);
        let edits: Vec<_> = plans
            .iter()
            .map(|p| (p.range.clone(), p.after.to_string()))
            .collect();
        if let Err(error) = self.commit_edits(&edits) {
            replacing.abandon(&mut self.review);
            return Err(error);
        }
        replacing.settle(&mut self.review, before, self.history);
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
        let reverting = Reverting::new(&mut self.review, &self.text, ids, reverted)
            .map_err(CoreError::review)?;
        self.commit_edits(reverting.edits())?;
        let edits = reverting.settle(&mut self.review, self.history);
        self.refresh();
        Ok(edits)
    }

    fn refresh(&mut self) {
        let text = self.text.clone();
        self.review.refresh(&text);
    }

    /// Copy for AI's text: the note naming the first applied aliases,
    /// then the text, built by `mdoc_pii::handoff` as desktop builds it.
    #[cfg(any(test, feature = "bindings"))]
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
        occurrences(&self.review, identity)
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
    pub fn dismiss_hint(&mut self, from: &str, into: &str) -> Result<(), CoreError> {
        let ids = (self.identity_named(from)).zip(self.identity_named(into));
        let hint = self
            .merge_hints()
            .into_iter()
            .find(|hint| Some((hint.from, hint.into)) == ids)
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
        let source = self.text.clone();
        if source.get(range.clone()).is_none() {
            return Err(CoreError::invalid("The selection is not in the text."));
        }
        // Checked first, so a refused selection makes no step.
        let range =
            mark_target(App::Phone, &self.review, &source, range).map_err(CoreError::review)?;
        let wording = &source[range.clone()];
        let category = marked_category(App::Phone, &self.review, &source, range.clone(), picked);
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
        self.name_finds()?;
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
            // Proposed again, a mention has an identity: someone new when its
            // name was forgotten (#2005).
            self.name_finds()?;
            if let Some(At::Proposed { identity: now, .. }) = self.at(&range) {
                identity = now.or(identity);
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
        self.say_run_on(|r| ranges.contains(&(r.start, r.end)));
        if plans.is_empty() {
            // One in doubt is replaced once the user said whose it is: kept
            // until now, it asks that again.
            return match doubtful(&self.review).contains(&range) {
                true if matches!(at, At::Kept { .. }) => Ok(()),
                true => Err(CoreError::review(
                    "This may be another person. Say whose name it is first.",
                )),
                false => Ok(()),
            };
        }
        self.commit_plans(&plans, None)?;
        self.replaced();
        Ok(())
    }

    /// After a Replace: what it let an alias stand for is proposed now, as
    /// the next open would, whose save would refuse this review's.
    pub(super) fn replaced(&mut self) {
        self.refresh();
        self.review.propose_unmarked(&self.text);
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

    /// Its proposals under the names as last read, before they are
    /// replaced.
    fn name_finds(&mut self) -> Result<(), CoreError> {
        self.follow_table();
        (self.review.bring_up()).map_err(CoreError::review)?;
        Ok(())
    }

    /// Says why this step leaves a proposal among `these` as it is.
    pub(super) fn say_run_on(&mut self, these: impl Fn(&Range<usize>) -> bool) {
        let left = self.review.run_on(&self.text, these);
        self.refused = left.map(mdoc_pii::selection::runs_on_reason);
    }

    fn replace_all_now(&mut self) -> Result<(), CoreError> {
        self.name_finds()?;
        self.say_run_on(|_| true);
        let plans = apply_all_plans(&self.review, &self.text).map_err(|error| match error {
            PlanError::Overlap => CoreError::review("Candidates overlap. Review them again."),
            PlanError::Refused(why) | PlanError::Pending(why) => CoreError::review(why),
        })?;
        if plans.is_empty() {
            self.refresh();
            return Ok(());
        }
        self.commit_plans(&plans, None)?;
        self.replaced();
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
        not_a_name_shifted(&mut self.review, pending, &kept, &edits);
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
        keep_shifted(&mut self.review, pending, &edits);
        Ok(())
    }
}

/// Every name `saved` refers to: its wordings', seeds' and owns', its
/// replaced occurrences', assignments', exclusions', owner pairs' and
/// left-off references'.
fn referred(saved: &SavedReview) -> HashSet<String> {
    (saved.wordings.iter())
        .flat_map(|w| (w.name.iter()).map(|r| r.name.clone()).chain(w.own.clone()))
        .chain(saved.wordings.iter().filter_map(|w| w.form_of.clone()))
        .chain(saved.applied.iter().map(|a| a.name.name.clone()))
        .chain(saved.applied.iter().filter_map(|a| a.form_of.clone()))
        .chain(saved.assignments.iter().map(|a| a.name.clone()))
        .chain(saved.exclusions.iter().filter_map(|e| e.name.clone()))
        .chain(
            saved
                .owners
                .iter()
                .flat_map(|(a, b)| [a.clone(), b.clone()]),
        )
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
