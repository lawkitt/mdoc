//! Undo and redo: the line of states desktop's editor keeps
//! (`crates/mdoc-editor/src/input.rs`, 256 steps), each with its text and
//! the step that made it. Travelling sends `mdoc_pii::Review` the same
//! transaction an editor undo sends: a change with no edits, and every state
//! still reachable as retained.
use super::ReviewText;
use crate::CoreError;
use mdoc_history::{EditorTransaction, HistoryChange, SourceEdit};
use mdoc_pii::{
    names::NameRef,
    tracking::{Applied, ReplacementPlan},
};
use std::ops::Range;

/// As desktop's editor (`UNDO_LIMIT`).
pub(crate) const UNDO_LIMIT: usize = 256;

/// What a snapshot says when its names refused an Undo or Redo.
pub(crate) const REFUSED: &str =
    "Another document changed this name since. Its names stay as they are now.";

/// What one undo step did, for the toast that names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    /// Replace, of one mention or of an identity's.
    Replace,
    /// Keep, of one mention or of an identity's.
    Keep,
    /// Replace all: every proposal in the document.
    ReplaceAll,
    /// A selection marked as a proposal.
    Mark,
    /// Replace in selection: the proposals in a selection copied by hand
    /// ("Replace N and copy").
    ReplaceSelection,
    Rename,
    Category,
    /// Same as…: an identity, or one mention, linked to another identity.
    SameAs,
    /// A mention split off under an alias of its own.
    NewAlias,
    /// Belongs to…: a contact's owner set or cleared.
    Owner,
    /// A run of typing in edit mode, coalesced as desktop's
    /// editor coalesces it.
    Typing,
    /// One edit-mode command: a toolbar or formatting-keyboard
    /// button, a hardware shortcut or the link sheet.
    Formatting,
    /// Fix the words: a name's span moved, its new wording in
    /// the old one's place everywhere it fits.
    FixWords,
    /// Not a name: marks taken off, of one mention or of an
    /// identity's.
    NotAName,
}

impl StepKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Replace => "Replace",
            Self::Keep => "Keep",
            Self::ReplaceAll => "Replace all",
            Self::Mark => "Mark",
            Self::ReplaceSelection => "Replace in selection",
            Self::Rename => "Rename",
            Self::Category => "Category",
            Self::SameAs => "Same as",
            Self::NewAlias => "New alias",
            Self::Owner => "Belongs to",
            Self::Typing => "Typing",
            Self::Formatting => "Formatting",
            Self::FixWords => "Fix the words",
            Self::NotAName => "Not a name",
        }
    }
}

/// Where a step acted in one state's text: a mention, an identity or both.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Focus {
    pub range: Option<Range<usize>>,
    pub identity: Option<u64>,
}

/// One undo step: what it did and where, before and after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Step {
    pub kind: StepKind,
    /// What the toast names: a wording, an alias, a category or a count.
    pub subject: String,
    /// Where it acted, in the text before the step.
    pub before: Focus,
    /// Where it acted, in the text after it; left default, it is `before`
    /// carried through the step's edits.
    pub after: Focus,
}

impl Step {
    pub fn new(kind: StepKind, subject: impl Into<String>, before: Focus) -> Self {
        Self {
            kind,
            subject: subject.into(),
            before,
            after: Focus::default(),
        }
    }

    /// "Replace · Riverside Holdings"; the kind alone without a subject.
    pub fn label(&self) -> String {
        if self.subject.is_empty() {
            self.kind.label().to_owned()
        } else {
            format!("{} · {}", self.kind.label(), self.subject)
        }
    }
}

/// A state Undo or Redo reaches: the editor's snapshot.
pub(super) struct Saved {
    pub history: u64,
    pub text: String,
    /// The step that made this state; none for the first.
    pub step: Option<Step>,
    /// Its mentions' ids.
    pub ids: Vec<(Range<usize>, u64)>,
    pub text_revision: u64,
    /// The table revision its text was brought in line with (#1696).
    pub rendered: u64,
}

impl ReviewText {
    /// Run `change` as one undo step, however many transactions it sends;
    /// a change that sends none is no step and keeps Redo. The states in
    /// between are not retained, as an editor's coalesced typing.
    pub(super) fn step(
        &mut self,
        mut step: Step,
        change: impl FnOnce(&mut Self, &mut Step) -> Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        debug_assert!(self.base.is_none(), "steps never nest");
        self.refused = None;
        self.sync_ids();
        self.base = Some(Saved {
            history: self.history,
            text: self.text.clone(),
            step: self.step.clone(),
            ids: self.ids.saved(),
            text_revision: self.text_revision,
            rendered: self.rendered,
        });
        // Redo's states stay retained while the change runs, so one it
        // refuses finds them whole (round 2, P1-1 of the review on #1654).
        self.edits.clear();
        let result = change(self, &mut step);
        let base = self.base.take().expect("the step in progress");
        // Typing after any other step starts a step of its own.
        self.typing = super::typing::Run::None;
        if self.history == base.history {
            return result;
        }
        // A refused change makes no step: the text and the review go back
        // to where it started, and Redo stays (P2-7 of the review on #1654).
        if result.is_err() {
            let failed = self.history;
            self.text = base.text;
            self.ids.restore(base.ids);
            self.text_revision = base.text_revision;
            self.rendered = base.rendered;
            self.travel(failed, base.history);
            return result;
        }
        self.redo.clear();
        if step.after == Focus::default() {
            step.after = Focus {
                range: step
                    .before
                    .range
                    .as_ref()
                    .map(|range| self.edits.iter().fold(range.clone(), |r, e| moved(r, e))),
                identity: step.before.identity,
            };
        }
        self.undo.push(base);
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.step = Some(step);
        result
    }

    /// Every state the history still reaches, as `EditorTransaction`
    /// retains them: Undo's, the step in progress's start, Redo's, current.
    pub(super) fn retained(&self) -> Vec<u64> {
        let mut retained: Vec<_> = self
            .undo
            .iter()
            .chain(&self.base)
            .chain(&self.redo)
            .map(|s| s.history)
            .chain(std::iter::once(self.history))
            .collect();
        retained.sort_unstable();
        retained.dedup();
        retained
    }

    /// Undo the last step; false when there is none.
    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.sync_ids();
        let marked = self.review.marks();
        let (forgotten, from) = (self.review.forgotten_applied(), self.history);
        let current = Saved {
            history: self.history,
            text: std::mem::replace(&mut self.text, previous.text),
            step: std::mem::replace(&mut self.step, previous.step),
            ids: self.ids.saved(),
            text_revision: std::mem::replace(&mut self.text_revision, previous.text_revision),
            rendered: std::mem::replace(&mut self.rendered, previous.rendered),
        };
        self.ids.restore(previous.ids);
        let before = current.history;
        self.redo.push(current);
        self.travel(before, previous.history);
        self.reconcile(true);
        self.render_followed();
        self.keep_forgotten(&forgotten, from);
        // A known wording whose mark it took back is a proposal again
        // (#1955, decision 11).
        let text = self.text.clone();
        if self.review.propose_taken_back(&text, marked) > 0 {
            self.sync_ids();
        }
        true
    }

    /// Redo the last undone step; false when there is none.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.sync_ids();
        let (forgotten, from) = (self.review.forgotten_applied(), self.history);
        let current = Saved {
            history: self.history,
            text: std::mem::replace(&mut self.text, next.text),
            step: std::mem::replace(&mut self.step, next.step),
            ids: self.ids.saved(),
            text_revision: std::mem::replace(&mut self.text_revision, next.text_revision),
            rendered: std::mem::replace(&mut self.rendered, next.rendered),
        };
        self.ids.restore(next.ids);
        let before = current.history;
        self.undo.push(current);
        self.travel(before, next.history);
        self.reconcile(false);
        self.render_followed();
        self.keep_forgotten(&forgotten, from);
        true
    }

    /// After travel its names refused a step of (another document changed
    /// a name since, Decision 52): the text takes the names' aliases at
    /// once, and the snapshot says why (#1645, item 2).
    ///
    /// The correction is no step: it takes the place of the state Undo or
    /// Redo reached, so Undo goes on to the step before, and a travel after
    /// it finds nothing more to correct. The review follows one line of
    /// history, so Redo's states past a corrected one go: after a refusal
    /// they redo a retired step. Without one, a travel corrects only where
    /// no Redo would go (review of #1654, round 2, P2-3); elsewhere the
    /// text follows the names at the next sync, as it does between steps.
    /// `undone`: the travel was an Undo, whose step is now Redo's next.
    fn reconcile(&mut self, undone: bool) {
        let refused = !self.review.take_name_refusals().is_empty();
        self.refused = refused.then(|| REFUSED.to_owned());
        if !refused && !self.redo.is_empty() {
            return;
        }
        // A refused Undo's step is retired: Redo does not offer it again,
        // even when the text needs no correction (#1645, item 12). A
        // refused Redo's step left Redo already, and the steps after it
        // stay (#1671's review, finding 3).
        if refused && undone {
            self.redo.clear();
        }
        if (self.review.alias_corrections(&self.text)).is_ok_and(|plans| !plans.is_empty()) {
            self.redo.clear();
            self.correct_aliases();
        }
    }

    /// The text takes its names' aliases now, in place of this state: no
    /// step, so Undo goes on to the state before and Redo stays.
    pub(super) fn correct_aliases(&mut self) {
        let plans = (self.review.alias_corrections(&self.text)).unwrap_or_default();
        self.correct_in_place(&plans, None);
    }

    /// Each occurrence of a name forgotten since that the travel from
    /// state `from` took back (`before`: its replaced occurrences then)
    /// stays replaced, under that name's alias, pinned to it: Undo leaves
    /// it where it is (#1698, Decision 52). In place of this state.
    fn keep_forgotten(&mut self, before: &[Applied], from: u64) {
        if before.is_empty() {
            return;
        }
        let pins = self.review.forgotten_plans(before, from, &self.text);
        let (plans, names): (Vec<ReplacementPlan>, Vec<NameRef>) = pins.into_iter().unzip();
        self.correct_in_place(&plans, Some(names));
    }

    /// `plans` made in place of this state: no step, so Undo goes on to the
    /// state before and Redo stays. `names`: each plan pinned to that name.
    fn correct_in_place(&mut self, plans: &[ReplacementPlan], names: Option<Vec<NameRef>>) {
        if plans.is_empty() {
            return;
        }
        self.sync_ids();
        self.base = Some(Saved {
            history: self.history,
            text: self.text.clone(),
            step: self.step.clone(),
            ids: self.ids.saved(),
            text_revision: self.text_revision,
            rendered: self.rendered,
        });
        self.edits.clear();
        let _ = match names {
            None => self.commit_plans(plans, None),
            Some(names) => self.commit_pinned(plans, names),
        };
        self.base = None;
        // Undo's focus, in this state's text, and Redo's, in the text it
        // starts from, move with the correction (Codex on #1697, finding 5).
        let edits = std::mem::take(&mut self.edits);
        let follow = |focus: &mut Option<Range<usize>>| {
            if let Some(range) = focus.take() {
                *focus = Some(edits.iter().fold(range, |r, e| moved(r, e)));
            }
        };
        if let Some(step) = self.step.as_mut() {
            follow(&mut step.after.range);
        }
        if let Some(step) = self.redo.last_mut().and_then(|next| next.step.as_mut()) {
            follow(&mut step.before.range);
        }
        // Its own transaction leaves discovery owed, as any edit does.
        self.refresh();
    }

    /// The review follows the editor to state `after`, whose text is set.
    fn travel(&mut self, before: u64, after: u64) {
        self.typing = super::typing::Run::None;
        self.history = after;
        self.transaction += 1;
        let transaction = EditorTransaction {
            revision: self.transaction,
            changes: vec![HistoryChange {
                copies: vec![],
                before,
                after,
                edits: Vec::new(),
            }],
            retained: self.retained(),
        };
        self.review.on_transaction(&transaction, &self.text);
        // The state reached shows its names as the table groups them now,
        // as the desktop's render after travel does: a merge undone here
        // that the table also holds no longer shows the other's alias.
        self.review.regroup();
        // Desktop rediscovers proposals after travel (its `Changed`).
        self.refresh();
        let text = self.text.clone();
        if self.review.leave_shared(&text) > 0 {
            self.sync_ids();
        }
    }

    /// After its first save took it onto a table that lacks a name it
    /// made before (one the save did not store): Undo and Redo start over
    /// here, as at a reopen. The text and the review as they are now stay,
    /// and the next step can be undone. With no name lacking, the whole
    /// history stays.
    pub(super) fn start_over_if_a_name_is_lacking(&mut self) {
        if !self.review.lacks_a_name() {
            return;
        }
        self.undo.clear();
        self.redo.clear();
        self.step = None;
        self.refused = None;
        self.typing = super::typing::Run::None;
        self.review.start_history_at(self.history);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// The step Undo reverts, and where it acted in the current text.
    pub fn undo_step(&self) -> Option<(&Step, &Focus)> {
        let step = self.step.as_ref().filter(|_| self.can_undo())?;
        Some((step, &step.after))
    }

    /// The step Redo makes again, and where it acts in the current text.
    pub fn redo_step(&self) -> Option<(&Step, &Focus)> {
        let step = self.redo.last()?.step.as_ref()?;
        Some((step, &step.before))
    }
}

/// `range` carried through sorted edits in pre-edit coordinates: an edit
/// of exactly the range gives its new text; others before it shift it.
pub(super) fn moved(range: Range<usize>, edits: &[SourceEdit]) -> Range<usize> {
    let mut shift = 0isize;
    for edit in edits {
        if edit.range == range {
            let start = range.start.saturating_add_signed(shift);
            return start..start + edit.new_len;
        }
        if edit.range.end <= range.start {
            shift += edit.new_len as isize - edit.range.len() as isize;
        } else if edit.range.start >= range.end {
            break;
        }
    }
    range.start.saturating_add_signed(shift)..range.end.saturating_add_signed(shift)
}
