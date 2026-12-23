//! Live occurrence provenance and a reversible metadata journal. A saved
//! review (`saved`) keeps the provenance, never the journal.
use super::Category;
use mdoc_history::{EditorTransaction, HistoryChange, SourceEdit, inverse_edits};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

#[derive(Clone, Debug)]
pub struct Step {
    pub identity: u64,
    pub before: Arc<str>,
    pub after: Arc<str>,
    pub category: Category,
    pub predecessor: Option<Arc<Step>>,
    /// The name whose wording `original` is, as the door numbered it when
    /// this step was taken: what a save by name restores it to, even once
    /// that name is forgotten.
    pub name: Option<crate::names::NameRef>,
    /// `name` is its pinned mention's, not its wording's: a later step
    /// carries it whatever its wording's name becomes (#1653).
    pub pinned: bool,
    /// Whose wording `original` is, when `name` is none: a form held apart
    /// has its words from the name that holds them (#2006), and none once
    /// that one is forgotten.
    pub lent: Option<crate::names::NameRef>,
}
impl Step {
    pub fn original(&self) -> &str {
        self.original_shared().as_ref()
    }
    pub fn original_shared(&self) -> &Arc<str> {
        self.predecessor
            .as_ref()
            .map_or(&self.before, |step| step.original_shared())
    }
    /// This step taken from another first wording: the same renames since
    /// (#1732).
    pub(crate) fn over(&self, original: Arc<str>) -> Arc<Self> {
        let mut step = self.clone();
        match &self.predecessor {
            Some(predecessor) => step.predecessor = Some(predecessor.over(original)),
            None => step.before = original,
        }
        Arc::new(step)
    }
}
#[derive(Clone, Debug)]
pub struct Assignment {
    pub id: u64,
    pub range: Range<usize>,
    pub identity: u64,
    /// The name its mention's wording took when it was pinned: what its
    /// occurrence is saved under once applied (#1653).
    pub name: Option<crate::names::NameRef>,
}
/// One replacement in a source-sorted batch: `before` is the current text at
/// `range`, `after` the alias recorded for `identity`.
#[derive(Clone, Debug)]
pub struct ReplacementPlan {
    pub range: Range<usize>,
    pub before: Arc<str>,
    pub after: Arc<str>,
    pub category: Category,
    pub identity: u64,
}
/// A step's `name`, `pinned` and `lent`, read before it is prepared.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct StepName {
    pub(crate) name: Option<crate::names::NameRef>,
    pub(crate) pinned: bool,
    pub(crate) lent: Option<crate::names::NameRef>,
}
type StepKey = (Arc<str>, Arc<str>, Category, usize, u64, StepName);
#[derive(Clone, Debug)]
pub struct Applied {
    pub id: u64,
    pub range: Range<usize>,
    pub step: Arc<Step>,
}
#[derive(Clone, Debug)]
pub(super) struct Exclusion {
    pub range: Range<usize>,
    pub original: Arc<str>,
    pub identity: Option<u64>,
    pub id: u64,
    /// Not a name: excluded like a Keep, but shown nowhere.
    pub silent: bool,
    /// What it was when it was saved, for one with no identity since.
    pub category: Option<Category>,
}
#[derive(Default)]
struct Delta {
    before: u64,
    edits: Vec<SourceEdit>,
    removed: Vec<Applied>,
    added: Vec<Applied>,
    removed_keeps: Vec<Exclusion>,
    added_keeps: Vec<Exclusion>,
    removed_assignments: Vec<Assignment>,
    added_assignments: Vec<Assignment>,
}
#[derive(Default)]
pub(crate) struct Tracking {
    pub applied: Vec<Applied>,
    pub assignments: Vec<Assignment>,
    pub(super) exclusions: Vec<Exclusion>,
    lookup: HashMap<u64, usize>,
    journal: HashMap<u64, Delta>,
    current: Option<u64>,
    next_id: u64,
    revision: u64,
    head: u64,
    oldest: u64,
}

// Input spans and edits are sorted. Insertions at start shift, at end preserve;
// every overlap and insertion strictly inside invalidates the span.
pub(super) fn rebase<T>(
    items: &mut Vec<T>,
    edits: &[SourceEdit],
    range: impl Fn(&mut T) -> &mut Range<usize>,
) -> Vec<T> {
    let mut removed = Vec::new();
    let mut kept = Vec::with_capacity(items.len());
    let mut index = 0;
    let mut delta = 0isize;
    for mut item in std::mem::take(items) {
        let span = range(&mut item);
        while let Some(edit) = edits.get(index).filter(|e| e.range.end <= span.start) {
            delta += edit.new_len as isize - edit.range.len() as isize;
            index += 1;
        }
        if edits.get(index).is_some_and(|e| e.range.start < span.end) {
            removed.push(item);
        } else {
            *span = span.start.saturating_add_signed(delta)..span.end.saturating_add_signed(delta);
            kept.push(item);
        }
    }
    *items = kept;
    removed
}
/// `range` across sorted `edits`: shifted by those before it, carried to
/// what replaced it by one of exactly it; inside a wider one, at the same
/// offset from its start, where its text may have stayed (the caller
/// checks it did, Codex on #1699); none when one cuts across it.
fn carry(range: Range<usize>, edits: &[SourceEdit]) -> Option<Range<usize>> {
    let mut delta = 0isize;
    for edit in edits {
        if edit.range == range {
            let start = range.start.saturating_add_signed(delta);
            return Some(start..start + edit.new_len);
        }
        if edit.range.end <= range.start {
            delta += edit.new_len as isize - edit.range.len() as isize;
        } else if edit.range.start <= range.start && range.end <= edit.range.end {
            let offset = range.start - edit.range.start;
            (offset + range.len() <= edit.new_len).then_some(())?;
            let start = edit.range.start.saturating_add_signed(delta) + offset;
            return Some(start..start + range.len());
        } else if edit.range.start < range.end {
            return None;
        } else {
            break;
        }
    }
    Some(range.start.saturating_add_signed(delta)..range.end.saturating_add_signed(delta))
}
/// What `items` hold whole inside a copied text, again where its copy is:
/// those an edit `moved` (their old place is gone) and those it doubled.
fn copied<T: Clone>(
    items: &[T],
    change: &HistoryChange,
    range: impl Fn(&mut T) -> &mut Range<usize>,
) -> (Vec<T>, Vec<T>) {
    let (mut moved, mut doubled) = (Vec::new(), Vec::new());
    for copy in &change.copies {
        for item in items {
            let mut item = item.clone();
            let span = range(&mut item);
            if copy.from.start <= span.start && span.end <= copy.from.end {
                let gone = (change.edits.iter())
                    .any(|e| e.range.start < span.end && span.start < e.range.end);
                let start = copy.to + (span.start - copy.from.start);
                *span = start..start + span.len();
                if gone { &mut moved } else { &mut doubled }.push(item);
            }
        }
    }
    (moved, doubled)
}
fn merge<T>(items: &mut Vec<T>, mut added: Vec<T>, key: impl Fn(&T) -> usize) {
    if added.is_empty() {
        return;
    }
    // A step that keeps or lifts twice has two runs of them.
    added.sort_by_key(&key);
    let mut left = std::mem::take(items).into_iter().peekable();
    let mut right = added.into_iter().peekable();
    let mut result = Vec::with_capacity(left.len() + right.len());
    while let (Some(a), Some(b)) = (left.peek(), right.peek()) {
        if key(a) <= key(b) {
            result.push(left.next().unwrap());
        } else {
            result.push(right.next().unwrap());
        }
    }
    result.extend(left);
    result.extend(right);
    *items = result;
}
// Squash adjacent edits in a coalesced undo unit. Disjoint/structural batches
// retain their exact paths; no intermediate identity still reachable by Undo
// may be removed. This covers ordinary typing/deletion and IME replacement.
fn compose_adjacent(first: &SourceEdit, next: &SourceEdit) -> Option<SourceEdit> {
    let destination_end = first.range.start + first.new_len;
    if next.range.start > destination_end || next.range.end < first.range.start {
        return None;
    }
    let start = first.range.start.min(next.range.start);
    let destination_len = destination_end.max(next.range.end) - start;
    Some(SourceEdit {
        range: start..first.range.end + next.range.end.saturating_sub(destination_end),
        new_len: destination_len - next.range.len() + next.new_len,
    })
}
impl Tracking {
    /// Whether identity `id` replaced text now or anywhere in undo history,
    /// or owns a mention by assignment.
    pub(crate) fn uses_identity(&self, id: u64) -> bool {
        let names = |applied: &Applied| {
            let mut step = Some(applied.step.as_ref());
            while let Some(current) = step {
                if current.identity == id {
                    return true;
                }
                step = current.predecessor.as_deref();
            }
            false
        };
        self.applied.iter().any(names)
            || self.assignments.iter().any(|a| a.identity == id)
            || self.journal.values().any(|delta| {
                delta.removed.iter().chain(&delta.added).any(names)
                    || delta
                        .removed_assignments
                        .iter()
                        .chain(&delta.added_assignments)
                        .any(|a| a.identity == id)
            })
    }
    /// What is kept or not a name names `id` no more, in every state: its
    /// name was forgotten. Its replaced occurrences and pins stay.
    pub(crate) fn disown(&mut self, id: u64) {
        let held = (self.journal.values_mut())
            .flat_map(|delta| (delta.removed_keeps.iter_mut()).chain(&mut delta.added_keeps));
        for kept in (self.exclusions.iter_mut().chain(held)).filter(|e| e.identity == Some(id)) {
            kept.identity = None;
        }
    }
    pub(crate) fn forget_identity(&mut self, id: u64) {
        let keep = |applied: &Applied| {
            let mut step = Some(applied.step.as_ref());
            while let Some(current) = step {
                if current.identity == id {
                    return false;
                }
                step = current.predecessor.as_deref();
            }
            true
        };
        self.applied.retain(keep);
        self.assignments
            .retain(|assignment| assignment.identity != id);
        self.exclusions
            .retain(|excluded| excluded.identity != Some(id));
        for delta in self.journal.values_mut() {
            delta.removed.retain(keep);
            delta.added.retain(keep);
            delta
                .removed_keeps
                .retain(|excluded| excluded.identity != Some(id));
            delta
                .added_keeps
                .retain(|excluded| excluded.identity != Some(id));
            delta
                .removed_assignments
                .retain(|assignment| assignment.identity != id);
            delta
                .added_assignments
                .retain(|assignment| assignment.identity != id);
        }
        self.index();
    }
    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }
    /// The last id handed out, which a saved review keeps (`saved`).
    pub(crate) fn last_id(&self) -> u64 {
        self.next_id
    }
    /// Provenance from a saved review at editor history state `history`, the
    /// current one: no journal, so Undo never reaches past it.
    pub(crate) fn restored(
        applied: Vec<Applied>,
        assignments: Vec<Assignment>,
        exclusions: Vec<Exclusion>,
        next_id: u64,
        history: u64,
    ) -> Self {
        let mut tracking = Self {
            applied,
            assignments,
            exclusions,
            next_id,
            current: Some(history),
            head: history,
            ..Default::default()
        };
        tracking.index();
        tracking
    }
    fn index(&mut self) {
        self.lookup.clear();
        self.lookup
            .extend(self.applied.iter().enumerate().map(|(i, o)| (o.id, i)));
    }
    /// The editor history state it follows now.
    pub(crate) fn current(&self) -> Option<u64> {
        self.current
    }
    pub fn matches_history(&self, history: u64) -> bool {
        self.current == Some(history)
    }
    pub(crate) fn get(&self, id: u64) -> Option<&Applied> {
        self.lookup.get(&id).map(|&i| &self.applied[i])
    }
    pub(crate) fn at(&self, range: &Range<usize>) -> Option<&Applied> {
        let i = self
            .applied
            .partition_point(|o| o.range.start < range.start);
        self.applied.get(i).filter(|o| o.range == *range)
    }
    pub fn keep(&mut self, range: Range<usize>, original: Arc<str>, identity: Option<u64>) {
        self.keep_many([(range, original, identity)]);
    }
    pub(crate) fn keep_many(
        &mut self,
        mentions: impl IntoIterator<Item = (Range<usize>, Arc<str>, Option<u64>)>,
    ) {
        self.exclude_many(mentions, false);
    }
    /// Keep these mentions, or with `silent` take them off as Not a name.
    pub(crate) fn exclude_many(
        &mut self,
        mentions: impl IntoIterator<Item = (Range<usize>, Arc<str>, Option<u64>)>,
        silent: bool,
    ) {
        let mut exclusions: Vec<_> = mentions
            .into_iter()
            .map(|(range, original, identity)| Exclusion {
                id: self.id(),
                range,
                original,
                identity,
                silent,
                category: None,
            })
            .collect();
        exclusions.sort_by_key(|e| e.range.start);
        if let Some(delta) = self.current.and_then(|id| self.journal.get_mut(&id)) {
            delta.added_keeps.extend(exclusions.iter().cloned());
        }
        merge(&mut self.exclusions, exclusions, |o| o.range.start);
        self.index();
    }
    /// Take away the occurrence pins `unpinned` names, as part of the
    /// current step.
    pub(crate) fn unpin(&mut self, unpinned: impl Fn(&Assignment) -> bool) {
        let mut removed = Vec::new();
        self.assignments.retain(|a| {
            if unpinned(a) {
                removed.push(a.clone());
                false
            } else {
                true
            }
        });
        if let Some(delta) = self.current.and_then(|id| self.journal.get_mut(&id)) {
            rebase(&mut removed, &inverse_edits(&delta.edits), |a| &mut a.range);
            delta.removed_assignments.extend(removed);
        }
    }
    pub(crate) fn remove_keeps_for(&mut self, original: &str) {
        let mut removed = Vec::new();
        self.exclusions.retain(|e| {
            if e.original.as_ref() == original {
                removed.push(e.clone());
                false
            } else {
                true
            }
        });
        self.note_lifted(removed);
    }
    /// `removed`, lifted by the current step, as Undo puts them back: where
    /// they stood before the step's own edits moved them (#2028, #2030).
    /// One the step itself put there is only gone.
    fn note_lifted(&mut self, mut removed: Vec<Exclusion>) {
        let Some(delta) = self.current.and_then(|id| self.journal.get_mut(&id)) else {
            return;
        };
        let lifted: HashSet<u64> = removed.iter().map(|e| e.id).collect();
        let added: HashSet<u64> = delta.added_keeps.iter().map(|e| e.id).collect();
        delta.added_keeps.retain(|e| !lifted.contains(&e.id));
        removed.retain(|e| !added.contains(&e.id));
        rebase(&mut removed, &inverse_edits(&delta.edits), |e| &mut e.range);
        delta.removed_keeps.extend(removed);
    }
    /// Turn these Keep decisions into Not a name, as part of the current
    /// step: each is lifted and excluded again, silently.
    pub(crate) fn silence(&mut self, ranges: &HashSet<(usize, usize)>) {
        let kept: Vec<_> = self
            .exclusions
            .iter()
            .filter(|e| !e.silent && ranges.contains(&(e.range.start, e.range.end)))
            .map(|e| (e.range.clone(), e.original.clone(), e.identity))
            .collect();
        if kept.is_empty() {
            return;
        }
        let lifted = kept.iter().map(|(r, _, _)| (r.start, r.end)).collect();
        self.unkeep(&lifted);
        self.exclude_many(kept, true);
    }
    /// Lift exactly these Keep decisions and nothing else, as part of the
    /// current step: Fix the words keeps them again as the new words.
    pub(crate) fn unkeep(&mut self, ranges: &HashSet<(usize, usize)>) {
        if ranges.is_empty() {
            return;
        }
        let mut removed = Vec::new();
        self.exclusions.retain(|e| {
            if ranges.contains(&(e.range.start, e.range.end)) {
                removed.push(e.clone());
                false
            } else {
                true
            }
        });
        self.note_lifted(removed);
    }
    /// Lift exactly these Keep decisions, retaining homonym assignments even
    /// when replacing/restoring their text invalidated the original assignment.
    pub(crate) fn propose_kept(&mut self, ranges: &HashSet<(usize, usize)>) -> Vec<Exclusion> {
        let mut removed = Vec::new();
        self.exclusions.retain(|e| {
            if ranges.contains(&(e.range.start, e.range.end)) {
                removed.push(e.clone());
                false
            } else {
                true
            }
        });
        self.note_lifted(removed.clone());
        for mention in &removed {
            if let Some(identity) = mention.identity {
                self.commit_assignment(
                    self.current.unwrap_or(0),
                    mention.range.clone(),
                    identity,
                    None,
                );
            }
        }
        removed
    }
    pub fn on_transaction(&mut self, transaction: &EditorTransaction) -> bool {
        if transaction.revision <= self.revision {
            return false;
        }
        self.revision = transaction.revision;
        let mut branch = false;
        for change in &transaction.changes {
            if self.current == Some(change.after) {
                continue;
            }
            if self.current.is_none() {
                self.current = Some(change.before);
            }
            if !change.edits.is_empty() {
                branch |= self.head != change.before;
                self.head = change.after;
                // What moved stays the same occurrence, for Undo and Forget
                // to know it by. A double is a new one, and a Keep is only
                // ever for its own occurrence: its double is asked about.
                let (mut added, doubled) = copied(&self.applied, change, |o| &mut o.range);
                for mut double in doubled {
                    double.id = self.id();
                    added.push(double);
                }
                added.sort_by_key(|o| o.range.start);
                let (mut added_assignments, doubled) =
                    copied(&self.assignments, change, |o| &mut o.range);
                for mut double in doubled {
                    double.id = self.id();
                    added_assignments.push(double);
                }
                added_assignments.sort_by_key(|o| o.range.start);
                let (mut added_keeps, _) = copied(&self.exclusions, change, |o| &mut o.range);
                added_keeps.sort_by_key(|o| o.range.start);
                let removed = rebase(&mut self.applied, &change.edits, |o| &mut o.range);
                let removed_keeps = rebase(&mut self.exclusions, &change.edits, |o| &mut o.range);
                let removed_assignments =
                    rebase(&mut self.assignments, &change.edits, |o| &mut o.range);
                merge(&mut self.applied, added.clone(), |o| o.range.start);
                merge(&mut self.exclusions, added_keeps.clone(), |o| o.range.start);
                merge(&mut self.assignments, added_assignments.clone(), |o| {
                    o.range.start
                });
                let mut delta = Delta {
                    removed_assignments,
                    before: change.before,
                    edits: change.edits.clone(),
                    removed,
                    removed_keeps,
                    added,
                    added_keeps,
                    added_assignments,
                };
                // A state another still leaves from (one Redo reaches,
                // after an edit outside Undo) stays: composing it away
                // would cut that state off (Codex on #1709, finding 1).
                let left = |journal: &HashMap<u64, Delta>| {
                    journal.values().any(|delta| delta.before == change.before)
                };
                if !transaction.retained.contains(&change.before)
                    && !left(&self.journal)
                    && let Some(previous) = self.journal.get(&change.before)
                    && previous.edits.len() == 1
                    && delta.edits.len() == 1
                    && previous.added.is_empty()
                    && previous.added_keeps.is_empty()
                    && previous.added_assignments.is_empty()
                    && let Some(composed) = compose_adjacent(&previous.edits[0], &delta.edits[0])
                {
                    let previous = self.journal.remove(&change.before).unwrap();
                    // Newly invalidated fields are in intermediate coordinates.
                    // Return them to the original undo-unit source before merging.
                    let inverse = inverse_edits(&previous.edits);
                    rebase(&mut delta.removed, &inverse, |o| &mut o.range);
                    rebase(&mut delta.removed_keeps, &inverse, |o| &mut o.range);
                    rebase(&mut delta.removed_assignments, &inverse, |o| &mut o.range);
                    merge(
                        &mut delta.removed_assignments,
                        previous.removed_assignments,
                        |o| o.range.start,
                    );
                    merge(&mut delta.removed, previous.removed, |o| o.range.start);
                    merge(&mut delta.removed_keeps, previous.removed_keeps, |o| {
                        o.range.start
                    });
                    delta.before = previous.before;
                    delta.edits = vec![composed];
                }
                self.journal.insert(change.after, delta);
                self.current = Some(change.after);
            } else {
                self.travel(change.after);
            }
        }
        let oldest = transaction.retained.first().copied().unwrap_or(0);
        if branch || oldest != self.oldest {
            self.prune(&transaction.retained);
            self.oldest = oldest;
        }
        self.index();
        true
    }
    fn travel(&mut self, target: u64) {
        let current = self.current.unwrap_or(target);
        // A state on another branch (a correction made in place of a state
        // Undo reached, #1697) is reached through the state both came
        // from: back to it, then forward.
        if let Some(common) = self.common_ancestor(current, target)
            && common != current
            && common != target
        {
            self.travel(common);
            self.travel(target);
            return;
        }
        let mut path = Vec::new();
        let mut at = current;
        while at != target {
            let Some(delta) = self.journal.get(&at) else {
                break;
            };
            path.push(at);
            at = delta.before;
        }
        if at == target {
            for id in path {
                let delta = &self.journal[&id];
                let added: HashSet<_> = delta.added.iter().map(|o| o.id).collect();
                let keeps: HashSet<_> = delta.added_keeps.iter().map(|o| o.id).collect();
                let assignments: HashSet<_> =
                    delta.added_assignments.iter().map(|o| o.id).collect();
                self.assignments.retain(|o| !assignments.contains(&o.id));
                rebase(&mut self.assignments, &inverse_edits(&delta.edits), |o| {
                    &mut o.range
                });
                merge(
                    &mut self.assignments,
                    delta.removed_assignments.clone(),
                    |o| o.range.start,
                );
                self.applied.retain(|o| !added.contains(&o.id));
                self.exclusions.retain(|o| !keeps.contains(&o.id));
                rebase(&mut self.applied, &inverse_edits(&delta.edits), |o| {
                    &mut o.range
                });
                rebase(&mut self.exclusions, &inverse_edits(&delta.edits), |o| {
                    &mut o.range
                });
                merge(&mut self.applied, delta.removed.clone(), |o| o.range.start);
                merge(&mut self.exclusions, delta.removed_keeps.clone(), |o| {
                    o.range.start
                });
                self.index();
            }
        } else {
            path.clear();
            at = target;
            while at != current {
                let Some(delta) = self.journal.get(&at) else {
                    break;
                };
                path.push(at);
                at = delta.before;
            }
            if at != current {
                // A host load/reset has no reversible metadata. Never invent provenance.
                self.applied.clear();
                self.assignments.clear();
                self.exclusions.clear();
            } else {
                for id in path.into_iter().rev() {
                    let delta = &self.journal[&id];
                    let removed_keeps: HashSet<_> =
                        delta.removed_keeps.iter().map(|e| e.id).collect();
                    self.exclusions.retain(|e| !removed_keeps.contains(&e.id));
                    let removed_assignments: HashSet<_> =
                        delta.removed_assignments.iter().map(|a| a.id).collect();
                    self.assignments
                        .retain(|a| !removed_assignments.contains(&a.id));
                    rebase(&mut self.assignments, &delta.edits, |o| &mut o.range);
                    merge(
                        &mut self.assignments,
                        delta.added_assignments.clone(),
                        |o| o.range.start,
                    );
                    rebase(&mut self.applied, &delta.edits, |o| &mut o.range);
                    rebase(&mut self.exclusions, &delta.edits, |o| &mut o.range);
                    merge(&mut self.applied, delta.added.clone(), |o| o.range.start);
                    merge(&mut self.exclusions, delta.added_keeps.clone(), |o| {
                        o.range.start
                    });
                    self.index();
                }
            }
        }
        self.current = Some(target);
    }
    /// `range` of state `from`'s text, where it lies in the current state's,
    /// through the state both came from; none once an edit cut into it or
    /// a line leaves the journal. An edit of exactly `range` carries it to
    /// what replaced it (#1698).
    pub(crate) fn carried(&self, from: u64, range: Range<usize>) -> Option<Range<usize>> {
        let to = self.current?;
        let common = self.common_ancestor(from, to)?;
        let mut range = range;
        let mut at = from;
        while at != common {
            let delta = self.journal.get(&at)?;
            range = carry(range, &inverse_edits(&delta.edits))?;
            at = delta.before;
        }
        let mut path = Vec::new();
        let mut at = to;
        while at != common {
            path.push(at);
            at = self.journal.get(&at)?.before;
        }
        for id in path.into_iter().rev() {
            range = carry(range, &self.journal.get(&id)?.edits)?;
        }
        Some(range)
    }
    /// The latest state `a` and `b` both came from, as the journal has
    /// them; none when either's line leaves it.
    fn common_ancestor(&self, a: u64, b: u64) -> Option<u64> {
        let line = |from: u64| {
            let mut line = vec![from];
            let mut at = from;
            while let Some(delta) = self.journal.get(&at) {
                if line.len() > self.journal.len() {
                    break;
                }
                at = delta.before;
                line.push(at);
            }
            line
        };
        let theirs: HashSet<u64> = line(a).into_iter().collect();
        line(b).into_iter().find(|at| theirs.contains(at))
    }
    /// The states its journal reaches, the current one included.
    pub(crate) fn states_kept(&self) -> usize {
        self.journal.len() + 1
    }
    /// History starts over at `history`, the current state: no journal.
    pub(crate) fn start_at(&mut self, history: u64) {
        self.journal.clear();
        self.oldest = history;
        self.head = history;
    }
    fn prune(&mut self, retained: &[u64]) {
        // Each retained state's line is kept down to the state they all
        // came from: on one line the oldest retained, across the branches
        // corrections make (#1697, #1698) one older still.
        let oldest = retained.iter().copied().min().unwrap_or(0);
        let shared = (retained.iter().copied())
            .try_fold(None::<u64>, |shared, id| match shared {
                None => Some(Some(id)),
                Some(at) => self.common_ancestor(at, id).map(Some),
            })
            .flatten()
            .filter(|shared| *shared <= oldest)
            .unwrap_or(oldest);
        let mut live = HashSet::new();
        for &id in retained {
            let mut at = id;
            while at != shared && live.insert(at) {
                let Some(delta) = self.journal.get(&at) else {
                    break;
                };
                at = delta.before;
            }
        }
        self.journal.retain(|id, _| live.contains(id));
    }
    /// Prepare before the text commit; captured predecessor is occurrence-specific.
    /// Each plan's step takes the name `names` holds at its index, none
    /// past its end.
    pub(crate) fn prepare(
        &mut self,
        plans: &[ReplacementPlan],
        names: &[StepName],
    ) -> Vec<Applied> {
        let mut delta = 0isize;
        let mut steps: HashMap<StepKey, Arc<Step>> = HashMap::new();
        plans
            .iter()
            .enumerate()
            .map(|(at, plan)| {
                let predecessor = self.at(&plan.range).map(|o| o.step.clone());
                let named = names.get(at).cloned().unwrap_or_default();
                let key = (
                    plan.before.clone(),
                    plan.after.clone(),
                    plan.category,
                    predecessor.as_ref().map_or(0, |s| Arc::as_ptr(s) as usize),
                    plan.identity,
                    named.clone(),
                );
                let step = steps
                    .entry(key)
                    .or_insert_with(|| {
                        Arc::new(Step {
                            identity: plan.identity,
                            before: plan.before.clone(),
                            after: plan.after.clone(),
                            category: plan.category,
                            predecessor,
                            name: named.name,
                            pinned: named.pinned,
                            lent: named.lent,
                        })
                    })
                    .clone();
                let id = self
                    .at(&plan.range)
                    .map(|o| o.id)
                    .unwrap_or_else(|| self.id());
                let start = plan.range.start.saturating_add_signed(delta);
                delta += plan.after.len() as isize - plan.range.len() as isize;
                Applied {
                    id,
                    range: start..start + plan.after.len(),
                    step,
                }
            })
            .collect()
    }
    /// Takes back the pin the current step gave `range`, as if never given:
    /// its Undo brings none back.
    pub(crate) fn take_back_pin(&mut self, range: &Range<usize>) {
        self.assignments.retain(|a| a.range != *range);
        if let Some(delta) = self.current.and_then(|id| self.journal.get_mut(&id)) {
            delta.added_assignments.retain(|a| a.range != *range);
        }
    }
    /// The pin of `range`, if any, saved under `name` from now on.
    pub(crate) fn name_pin(&mut self, range: &Range<usize>, name: Option<crate::names::NameRef>) {
        let index = self
            .assignments
            .partition_point(|a| a.range.start < range.start);
        if let Some(pin) = self
            .assignments
            .get_mut(index)
            .filter(|a| a.range == *range)
        {
            pin.name = name;
        }
    }
    pub(crate) fn assignment(&self, range: &Range<usize>) -> Option<&Assignment> {
        let index = self
            .assignments
            .partition_point(|a| a.range.start < range.start);
        self.assignments.get(index).filter(|a| a.range == *range)
    }
    pub fn commit_assignment(
        &mut self,
        history: u64,
        range: Range<usize>,
        identity: u64,
        name: Option<crate::names::NameRef>,
    ) {
        let mut removed = Vec::new();
        self.assignments.retain(|a| {
            if a.range == range {
                removed.push(a.clone());
                false
            } else {
                true
            }
        });
        let assignment = Assignment {
            id: self.id(),
            range,
            identity,
            name,
        };
        if let Some(delta) = self.journal.get_mut(&history) {
            delta.removed_assignments.extend(removed);
            delta.added_assignments.push(assignment.clone());
        }
        merge(&mut self.assignments, vec![assignment], |a| a.range.start);
    }
    /// The pin at `range` is of `identity`, named `name`, in every state that
    /// has it: its own name was forgotten.
    pub(crate) fn repin(
        &mut self,
        range: &Range<usize>,
        identity: u64,
        name: Option<crate::names::NameRef>,
    ) {
        let Some(id) = self.assignment(range).map(|pin| pin.id) else {
            return;
        };
        let held = (self.journal.values_mut()).flat_map(|delta| {
            (delta.removed_assignments.iter_mut()).chain(&mut delta.added_assignments)
        });
        for pin in (self.assignments.iter_mut().chain(held)).filter(|pin| pin.id == id) {
            (pin.identity, pin.name) = (identity, name.clone());
        }
    }
    /// Identity correction retains the original, rather than adding an alias as
    /// another restoration layer. Undo still retains the previous exact Step.
    pub(crate) fn prepare_corrections(
        &mut self,
        plans: &[ReplacementPlan],
        names: &[StepName],
    ) -> Vec<Applied> {
        type CorrectionKey = (Arc<str>, Arc<str>, Category, u64, StepName);
        let mut shared: HashMap<CorrectionKey, Arc<Step>> = HashMap::new();
        let added = self.prepare(plans, names);
        added
            .into_iter()
            .map(|mut a| {
                if let Some(old) = a.step.predecessor.as_ref() {
                    let before: Arc<str> = old.original().into();
                    let key = (
                        before.clone(),
                        a.step.after.clone(),
                        a.step.category,
                        a.step.identity,
                        StepName {
                            name: a.step.name.clone(),
                            pinned: a.step.pinned,
                            lent: a.step.lent.clone(),
                        },
                    );
                    a.step = shared
                        .entry(key)
                        .or_insert_with(|| {
                            Arc::new(Step {
                                identity: a.step.identity,
                                before,
                                after: a.step.after.clone(),
                                category: a.step.category,
                                predecessor: None,
                                name: a.step.name.clone(),
                                pinned: a.step.pinned,
                                lent: a.step.lent.clone(),
                            })
                        })
                        .clone();
                }
                a
            })
            .collect()
    }
    pub(crate) fn commit(&mut self, history: u64, added: Vec<Applied>) {
        if let Some(delta) = self.journal.get_mut(&history) {
            delta.added.extend(added.clone());
        }
        merge(&mut self.applied, added, |o| o.range.start);
        self.index();
    }
    /// Text edits returning exactly these applied occurrences to their prior values.
    pub(crate) fn reversion_plan(
        &self,
        source: &str,
        ids: &HashSet<u64>,
    ) -> Result<Vec<(Range<usize>, String)>, String> {
        self.reversion_plan_to(source, ids, false)
    }
    /// Text edits returning these applied occurrences to their prior values,
    /// or with `to_original` past every rename to the first original
    /// (Not a name).
    pub(crate) fn reversion_plan_to(
        &self,
        source: &str,
        ids: &HashSet<u64>,
        to_original: bool,
    ) -> Result<Vec<(Range<usize>, String)>, String> {
        let targets: Vec<_> = self
            .applied
            .iter()
            .filter(|o| ids.contains(&o.id))
            .collect();
        if targets.len() != ids.len() {
            return Err("Replacement is no longer available.".into());
        }
        if targets
            .iter()
            .any(|o| source.get(o.range.clone()) != Some(o.step.after.as_ref()))
        {
            return Err("Replacement changed. Review it again.".into());
        }
        Ok(targets
            .into_iter()
            .map(|o| {
                let value = if to_original {
                    o.step.original()
                } else {
                    o.step.before.as_ref()
                };
                (o.range.clone(), value.to_string())
            })
            .collect())
    }
    pub fn prepare_restore(
        &self,
        edits: &[(Range<usize>, String)],
    ) -> Vec<(Applied, Range<usize>)> {
        let mut delta = 0isize;
        edits
            .iter()
            .filter_map(|(range, value)| {
                let original = self.at(range)?.clone();
                let start = range.start.saturating_add_signed(delta);
                delta += value.len() as isize - range.len() as isize;
                Some((original, start..start + value.len()))
            })
            .collect()
    }
    /// Record reverted occurrences; `keep` also excludes them from
    /// rediscovery, shown as kept or, with `silent`, nowhere (Not a name).
    pub fn commit_restore(
        &mut self,
        history: u64,
        restored: Vec<(Applied, Range<usize>)>,
        keep: bool,
        silent: bool,
    ) {
        let mut added = Vec::new();
        let mut keeps = Vec::new();
        for (old, range) in restored {
            if keep {
                let id = self.id();
                keeps.push(Exclusion {
                    id,
                    range: range.clone(),
                    // Not a name went back past every rename.
                    original: if silent {
                        old.step.original_shared().clone()
                    } else {
                        old.step.before.clone()
                    },
                    identity: (old.step.identity != 0).then_some(old.step.identity),
                    silent,
                    category: None,
                });
            }
            if silent {
                continue;
            }
            if let Some(step) = old.step.predecessor.clone() {
                added.push(Applied {
                    id: old.id,
                    range,
                    step,
                });
            }
        }
        if let Some(delta) = self.journal.get_mut(&history) {
            delta.added_keeps.extend(keeps.clone());
        }
        merge(&mut self.exclusions, keeps, |o| o.range.start);
        self.commit(history, added);
    }
}

#[cfg(test)]
#[path = "tracking_tests.rs"]
mod tests;
