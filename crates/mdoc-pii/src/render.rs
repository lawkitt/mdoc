//! The text in line with its door's table, outside Undo
//! (docs/specs/names-actions.md), and the door's names it lacks proposed
//! (docs/specs/names-saved.md, "What a document may send written out").
//!
//! A host renders after a name action, a follow, and every Undo or Redo,
//! whose snapshot may show an alias its name no longer has. The edit is no
//! history step: the host's editor moves to a new history state with no
//! undo point and Redo untouched, and the review follows it as that state,
//! so Undo goes on to the state before the last step.
use super::{
    Applied, Category, Review, exact_boundary,
    names::{Held, NameRef, NameView, Named},
    overlaps,
    tracking::ReplacementPlan,
};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

/// The replacements one render makes, each an occurrence's alias as its
/// name shows now; with `names`, each pinned to that name (a name its door
/// holds forgotten, which no wording names).
#[derive(Clone, Debug, Default)]
pub struct Rendering {
    plans: Vec<ReplacementPlan>,
    names: Option<Vec<NameRef>>,
}

impl Rendering {
    /// No occurrence to change: the host makes no edit.
    pub fn is_empty(&self) -> bool {
        self.plans.is_empty()
    }
    /// The edits, sorted and apart, for the host's editor to make outside
    /// its Undo.
    pub fn edits(&self) -> Vec<(Range<usize>, String)> {
        (self.plans.iter())
            .map(|plan| (plan.range.clone(), plan.after.to_string()))
            .collect()
    }
}

/// A review's replaced occurrences of names its door holds forgotten, at
/// the history state it was at, collected before an Undo or Redo travels
/// (#1698).
#[derive(Clone, Debug, Default)]
pub struct Forgotten {
    applied: Vec<Applied>,
    from: u64,
}

impl Review {
    /// The render of `text`, this review's text now: each replaced
    /// occurrence takes the alias its name shows as in its door's table,
    /// which the review reads first, a rename, merge, Unmerge or Forget
    /// made elsewhere included (#1696). An error when an occurrence no
    /// longer holds the alias it was given.
    pub fn rendering(&mut self, text: &str) -> Result<Rendering, String> {
        self.refresh(text);
        self.regroup();
        Ok(Rendering {
            plans: self.alias_corrections(text)?,
            names: None,
        })
    }

    /// What [`Self::rendering_forgotten`] needs, read before an Undo or
    /// Redo travels.
    pub fn forgotten(&self) -> Forgotten {
        Forgotten {
            applied: self.forgotten_applied(),
            from: self.tracking.current().unwrap_or(0),
        }
    }

    /// After an Undo or Redo: each occurrence of a name forgotten since
    /// that the travel took back to its wording in `text`, replaced again
    /// with that name's alias, pinned to it. Undo leaves it where it is
    /// (#1698, Decision 52).
    pub fn rendering_forgotten(&self, forgotten: Forgotten, text: &str) -> Rendering {
        if forgotten.applied.is_empty() {
            return Rendering::default();
        }
        let (plans, names) = (self.forgotten_plans(&forgotten.applied, forgotten.from, text))
            .into_iter()
            .unzip();
        Rendering {
            plans,
            names: Some(names),
        }
    }

    /// The review follows its host's editor through `transaction`, which
    /// made `rendering`'s edits as a history state of its own outside
    /// Undo; `text` is the text after it. In place of `on_transaction` for
    /// that transaction. Aliases for aliases: a text that owed no scan
    /// owes none after.
    pub fn on_render(
        &mut self,
        rendering: Rendering,
        transaction: &mdoc_history::EditorTransaction,
        text: &str,
    ) {
        let owed = self.edits_unscanned();
        let added = match rendering.names {
            None => self.prepare_replacements(&rendering.plans),
            Some(names) => self.prepare_pinned(&rendering.plans, names),
        };
        self.on_transaction(transaction, text);
        let after = (transaction.changes.last()).map_or(0, |change| change.after);
        self.commit_replacements(after, added);
        if !owed {
            self.mark_scanned();
        }
        self.refresh(text);
    }

    /// The names its door holds that it lacks, proposed where `text`, its
    /// text now, holds their wordings: another document's, or those a
    /// review begun elsewhere joins. No step. Returns how many wordings it
    /// proposed, a mark put back included: none when its door refused them.
    pub fn propose_known(&mut self, text: &str) -> usize {
        self.propose_known_but(text, &[])
    }

    /// [`Self::propose_known`], but for the wordings `left_off` names: a
    /// mark Undo took back stays off until another document names it
    /// (#1527 Decision 55). A wording left off is excused in its own group
    /// only.
    ///
    /// Each name is read as its group, the name it shows as: a wording
    /// two groups hold is proposed under neither, and no name is made for
    /// it (Codex on #1709, finding 2); one its group holds twice is
    /// proposed once. A name in use here still has the wordings it gained
    /// since proposed (finding 3). One only lent to a name is proposed as a
    /// new one.
    pub fn propose_known_but(&mut self, text: &str, left_off: &[NameRef]) -> usize {
        let door = self.names.names.clone();
        let root = |id: &str| {
            door.shown(id)
                .map_or_else(|| id.to_string(), |view| view.id)
        };
        let off: Vec<(String, Arc<str>)> = (left_off.iter())
            .filter_map(|at| {
                let view = door.name(&at.name)?;
                let (_, wording) = view.wordings.iter().find(|(n, _)| *n == at.wording)?;
                Some((root(&at.name), wording.clone()))
            })
            .collect();
        let mut names: Vec<(String, NameView)> = (door.names().into_iter())
            .filter(|name| !name.forgotten)
            .map(|name| (root(&name.id), name))
            .collect();
        // The root first, so a wording its group holds twice is the root's.
        names.sort_by_key(|(group, name)| *group != name.id);
        let mut holders: HashMap<Arc<str>, HashSet<String>> = HashMap::new();
        // One lent is proposed as a name of its own where the text has it.
        let mut lent: Vec<(Category, Arc<str>)> = Vec::new();
        for (group, name) in &mut names {
            let lent_to: HashSet<String> = (name.held.iter())
                .filter(|(_, held)| *held == Held::Lent)
                .map(|(id, _)| id.clone())
                .collect();
            name.wordings
                .retain(|(id, wording)| match door.held(name.category, wording) {
                    Some(Named::One(at)) => at.name == name.id,
                    Some(Named::Several(_)) => true,
                    None => {
                        if lent_to.contains(id) {
                            lent.push((name.category, wording.clone()));
                        }
                        false
                    }
                });
            for (_, wording) in &name.wordings {
                holders
                    .entry(wording.clone())
                    .or_default()
                    .insert(group.clone());
            }
        }
        let known: HashSet<Arc<str>> = self.known_variants().map(|v| v.original.clone()).collect();
        // A longer wording takes no place whose words the user picked: they
        // stay as corrected, though another document has the old ones.
        let picked: Vec<Range<usize>> = (self.candidates().iter())
            .filter(|mention| self.marked_by_hand(mention.variant))
            .map(|mention| mention.range.clone())
            .collect();
        let picked_over = |wording: &str| {
            let mut places = (text.match_indices(wording))
                .map(|(at, _)| at..at + wording.len())
                .peekable();
            !picked.is_empty()
                && places.peek().is_some()
                && places.all(|place| picked.iter().any(|range| overlaps(range, &place)))
        };
        let mut taken: HashSet<Arc<str>> = HashSet::new();
        let lacking: Vec<NameView> = (names.into_iter())
            .filter_map(|(group, mut name)| {
                name.wordings.retain(|(_, wording)| {
                    holders.get(wording).is_some_and(|held| held.len() == 1)
                        && !off.iter().any(|(at, w)| *at == group && w == wording)
                        && !known.contains(wording)
                        && !picked_over(wording)
                        && taken.insert(wording.clone())
                });
                (!name.wordings.is_empty()).then_some(name)
            })
            .collect();
        lent.retain(|(_, wording)| {
            let whole = |(at, _)| exact_boundary(text, &(at..at + wording.len()), wording);
            !known.contains(wording)
                && !picked_over(wording)
                && !off.iter().any(|(_, w)| w == wording)
                && text.match_indices(wording.as_ref()).any(whole)
                && taken.insert(wording.clone())
        });
        if lacking.is_empty() && lent.is_empty() {
            return 0;
        }
        // Only what it proposed: a reseed its door refused is no change
        // (#1718's review, finding 2).
        let (_, mut proposed) = self.seed_proposing(&lacking, text);
        for (category, wording) in lent {
            proposed += usize::from(self.add_seed(&wording, category).is_ok());
        }
        // A name merged into another shows as its group (finding 4).
        self.regroup();
        self.refresh(text);
        proposed
    }
}

#[cfg(test)]
#[path = "render_tests.rs"]
mod tests;
