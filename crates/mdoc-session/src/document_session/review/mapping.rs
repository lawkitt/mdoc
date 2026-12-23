//! Identity changes (the identity tools): which mapping action
//! (`crate::review::MappingAction`) a tap is, by its mention and scope, and
//! the step it makes. This one is one mention, All the whole identity.
use super::{At, ReviewText, Scope};
use crate::{
    App, CoreError, ReviewError,
    review::{Applying, MappingAction, Reach, answer_doubt, asked_name, stage, stands},
};
use mdoc_pii::Category;
use std::ops::Range;

impl ReviewText {
    // ---- What the popup selects ---------------------------------------------

    /// The identity a mention belongs to (`selected_entity`).
    pub(crate) fn entity(&self, at: &At) -> Option<u64> {
        match at {
            At::Proposed { identity, .. } | At::Kept { identity } => *identity,
            At::Replaced { identity, .. } => Some(*identity),
        }
    }

    /// The mentions a scope covers (`scoped_ranges`): this one, or every
    /// pending and applied mention of its identity.
    fn scoped_ranges(&self, range: &Range<usize>, scope: Scope, id: u64) -> Vec<Range<usize>> {
        match scope {
            Scope::This => vec![range.clone()],
            Scope::All => {
                let review = &self.review;
                let mut ranges: Vec<_> = review
                    .candidates()
                    .iter()
                    .filter(|c| review.occurrence_identity(c.variant, &c.range) == Some(id))
                    .map(|c| c.range.clone())
                    .chain(
                        review
                            .applied()
                            .iter()
                            .filter(|a| a.step.identity == id)
                            .map(|a| a.range.clone()),
                    )
                    .collect();
                ranges.sort_by_key(|r| r.start);
                ranges
            }
        }
    }

    /// The scope covers every mention of `id` (`scope_is_whole_entity`).
    fn whole(&self, range: &Range<usize>, scope: Scope, id: u64) -> bool {
        self.scoped_ranges(range, scope, id).len() == self.review.identity_count(id)
    }

    /// The mention and its identity, or why there is none.
    fn selected(&self, range: &Range<usize>) -> Result<(At, u64), CoreError> {
        let at = self.mention(range)?;
        let id = self
            .entity(&at)
            .ok_or_else(|| CoreError::review("Identity is no longer available."))?;
        Ok((at, id))
    }

    /// Popup This one without an alias or category (`scoped_mapping_action`):
    /// the exact pending or applied mention, moved to `target` or to an
    /// identity of its own. A kept mention has no such action.
    fn assign_mention(
        &self,
        at: &At,
        range: &Range<usize>,
        target: Option<u64>,
    ) -> Option<MappingAction> {
        match at {
            At::Proposed { variant, .. } => Some(MappingAction::AssignCandidate(
                *variant,
                range.clone(),
                target,
            )),
            At::Replaced { id, .. } => Some(MappingAction::AssignApplied(*id, target)),
            At::Kept { .. } => None,
        }
    }

    /// The identity, other than the one at `range`, already called `alias`:
    /// Rename offers Same as instead (`confirm_alias`).
    pub fn identity_with_alias(&self, alias: &str) -> Option<u64> {
        let review = &self.review;
        review.active_identities().into_iter().find(|id| {
            review
                .identity(*id)
                .is_some_and(|i| i.alias == alias.trim())
        })
    }

    /// The name of its door that holds `alias`, now or earlier, when it is
    /// not identity `own`'s: a rename to it is refused (Decision 27), as
    /// the table refuses it.
    pub fn alias_held_by(&self, alias: &str, own: Option<u64>) -> Option<String> {
        let key = own
            .and_then(|id| self.review.identity(id))
            .map(|i| i.key.as_str());
        (self.door.names().alias_holder(alias.trim())).filter(|by| Some(by.as_str()) != key)
    }

    /// Why identity `id`, in `scope` of the mention at `range`, may not take
    /// `alias`. One it has it keeps, unless it was forgotten: its finds are
    /// someone new.
    pub fn rename_refusal(
        &self,
        range: &Range<usize>,
        scope: Scope,
        id: u64,
        alias: &str,
    ) -> Option<String> {
        let same = self.review.identity(id).is_some_and(|i| i.alias == alias);
        if same && !self.review.forgotten_here(id) {
            return None;
        }
        let split = !self.whole(range, scope, id);
        self.review.rename_refusal(id, alias, split)
    }

    /// The wording an identity's toast names: its primary original, else
    /// its alias.
    pub(super) fn wording(&self, id: u64) -> String {
        self.review
            .identity_wording(id)
            .map(|w| w.to_string())
            .or_else(|| self.review.identity(id).map(|i| i.alias.clone()))
            .unwrap_or_default()
    }

    // ---- The identity tools -------------------------------------------------

    /// Rename… (`confirm_alias`): the alias of every mention in scope. All
    /// renames the identity; This one splits the mention off under it. An
    /// alias another identity uses is refused: Same as is the way to it.
    pub fn rename(
        &mut self,
        range: Range<usize>,
        scope: Scope,
        alias: &str,
    ) -> Result<(), CoreError> {
        let (_, id) = self.selected(&range)?;
        let value = alias.trim().to_owned();
        if self.review.identity(id).is_some_and(|i| i.alias == value) {
            return Ok(());
        }
        if self
            .identity_with_alias(&value)
            .is_some_and(|other| other != id)
        {
            return Err(CoreError::review(
                "Choose the existing entity below to use its alias.",
            ));
        }
        let action = MappingAction::Scoped {
            identity: id,
            ranges: self.scoped_ranges(&range, scope, id),
            target: None,
            alias: Some(value.clone()),
            category: None,
            scope: reach(scope),
        };
        let step = self.mention_step(super::StepKind::Rename, value, &range, id);
        self.step(step, |document, _| document.change_mapping(action))
    }

    /// The category menu's rows (`category_choice_alias`): each category
    /// with the alias choosing it gives, `None` when the alias stays.
    pub fn category_choices(
        &self,
        range: Range<usize>,
        scope: Scope,
    ) -> Result<Vec<(Category, Option<String>)>, CoreError> {
        let (_, id) = self.selected(&range)?;
        let whole = self.whole(&range, scope, id);
        Ok(Category::ALL
            .iter()
            .map(|c| (*c, self.review.category_choice_alias(id, *c, whole)))
            .collect())
    }

    /// The category of every mention in scope (`correct_category`): the
    /// whole identity's, or the mentions split off in it.
    pub fn set_category(
        &mut self,
        range: Range<usize>,
        scope: Scope,
        category: Category,
    ) -> Result<(), CoreError> {
        let (_, id) = self.selected(&range)?;
        let action = if self.whole(&range, scope, id) {
            MappingAction::Category(id, category)
        } else {
            MappingAction::Scoped {
                identity: id,
                ranges: self.scoped_ranges(&range, scope, id),
                target: None,
                alias: None,
                category: Some(category),
                scope: reach(scope),
            }
        };
        let step = self.mention_step(super::StepKind::Category, category.label(), &range, id);
        self.step(step, |document, _| document.change_mapping(action))
    }

    /// Same as… (`link_to_entity`): All links the whole identity into
    /// `target`, which keeps its alias and restore wording; This one moves
    /// only this mention to it. Nothing is replaced by it.
    pub fn same_as(
        &mut self,
        range: Range<usize>,
        scope: Scope,
        target: u64,
    ) -> Result<(), CoreError> {
        let (at, id) = self.selected(&range)?;
        let action = match scope {
            Scope::All => MappingAction::Merge(id, target),
            Scope::This => match self.assign_mention(&at, &range, Some(target)) {
                Some(action) => action,
                None => return Ok(()),
            },
        };
        let mut step = self.mention_step(super::StepKind::SameAs, self.wording(target), &range, id);
        step.after.identity = Some(target);
        self.step(step, |document, step| {
            document.change_mapping(action)?;
            step.after.range = document.carried(&range);
            Ok(())
        })
    }

    /// New alias (`separate_with_new_alias`, This one): this mention split
    /// off as an identity of its own.
    pub fn new_alias(&mut self, range: Range<usize>) -> Result<(), CoreError> {
        let (at, id) = self.selected(&range)?;
        let Some(action) = self.assign_mention(&at, &range, None) else {
            return Ok(());
        };
        let step = self.mention_step(super::StepKind::NewAlias, String::new(), &range, id);
        self.step(step, |document, step| {
            document.change_mapping(action)?;
            let range = document.carried(&range);
            let identity = range
                .as_ref()
                .and_then(|r| document.at(r))
                .and_then(|at| document.entity(&at));
            step.subject = identity
                .and_then(|id| document.review.identity(id))
                .map(|i| i.alias.clone())
                .unwrap_or_default();
            step.after = super::Focus { range, identity };
            Ok(())
        })
    }

    /// The question of the mention in doubt at `range`, answered: its whole
    /// full name is the known person's (`same`), or a person's of its own.
    pub fn answer_doubt(&mut self, range: Range<usize>, same: bool) -> Result<(), ReviewError> {
        let doubt = (self.review.uncertain_mentions().into_iter())
            .find(|mention| mention.range == range)
            .ok_or_else(|| CoreError::review("This place changed. Open it again to decide."))?;
        if let Some(cause) = self.review.refuses_answer(&self.text, &doubt) {
            let wording = doubt.words;
            return Err(ReviewError::InText { wording, cause });
        }
        // With no one left to join, he is split off by either answer.
        let same = same && stands(&self.review, &self.text, doubt.identity);
        let (kind, subject) = match same {
            true => (
                super::StepKind::SameAs,
                asked_name(&self.review, doubt.identity),
            ),
            false => (super::StepKind::NewAlias, String::new()),
        };
        let step = self.mention_step(kind, subject, &range, doubt.identity);
        let answered = self.step(step, |document, step| {
            let source = document.text.clone();
            let variant = document
                .checkpoint_at(|review, at| answer_doubt(review, &source, &doubt, same, at))?
                .map_err(CoreError::review)?;
            document.refresh();
            let identity = document.review.variant_identity(variant);
            if !same {
                step.subject = (identity.and_then(|id| document.review.identity(id)))
                    .map(|i| i.alias.clone())
                    .unwrap_or_default();
            }
            step.after = super::Focus {
                range: Some(doubt.name.clone()),
                identity,
            };
            Ok(())
        });
        Ok(answered?)
    }

    /// Belongs to…: a contact's or identifier's owner, a person or an
    /// organization, or none.
    pub fn set_owner(&mut self, id: u64, owner: Option<u64>) -> Result<(), CoreError> {
        // The owner it has already: no step, and Redo stays. (`set_owner`
        // makes a new policy either way, so `change_mapping` cannot tell.)
        if self
            .review
            .identity(id)
            .is_some_and(|identity| identity.owner == owner)
        {
            return Ok(());
        }
        let subject = owner.map_or_else(|| "none".to_owned(), |o| self.wording(o));
        let focus = super::Focus {
            range: None,
            identity: Some(id),
        };
        let step = super::Step::new(super::StepKind::Owner, subject, focus);
        self.step(step, |document, _| {
            document.change_mapping(MappingAction::Owner(id, owner))
        })
    }

    /// Link identity `from` into `into`, which keeps its alias; `from`'s
    /// applied mentions take it (`change_mapping` with `MappingAction::Merge`).
    /// Linking is only ever this explicit action.
    pub fn link(&mut self, from: u64, into: u64) -> Result<(), CoreError> {
        let step = super::Step {
            kind: super::StepKind::SameAs,
            subject: self.wording(into),
            before: super::Focus {
                range: None,
                identity: Some(from),
            },
            after: super::Focus {
                range: None,
                identity: Some(into),
            },
        };
        self.step(step, |document, _| {
            document.change_mapping(MappingAction::Merge(from, into))
        })
    }

    /// A step acting on the mention at `range` of identity `id`.
    fn mention_step(
        &self,
        kind: super::StepKind,
        subject: impl Into<String>,
        range: &Range<usize>,
        id: u64,
    ) -> super::Step {
        super::Step::new(
            kind,
            subject,
            super::Focus {
                range: Some(range.clone()),
                identity: Some(id),
            },
        )
    }

    /// `range` carried through the step's edits so far.
    fn carried(&self, range: &Range<usize>) -> Option<Range<usize>> {
        Some(
            self.edits
                .iter()
                .fold(range.clone(), |r, edits| super::history::moved(r, edits)),
        )
    }

    /// One mapping change as one history step, replacing nothing else.
    pub(super) fn change_mapping(&mut self, action: MappingAction) -> Result<(), CoreError> {
        let nothing = Applying::Nothing;
        let staged = stage(
            App::Phone,
            &mut self.review,
            &self.text,
            &action,
            &nothing,
            &[],
        )
        .map_err(|error| CoreError::review(error.to_string()))?;
        if let Some(staged) = staged {
            self.commit_plans(&staged.plans, Some(staged.before.clone()))?;
            staged.settle(&mut self.review, self.history);
            self.refresh();
        }
        Ok(())
    }
}

/// How many mentions `scope` acts on.
fn reach(scope: Scope) -> Reach {
    match scope {
        Scope::This => Reach::Mention,
        Scope::All => Reach::Entity,
    }
}
