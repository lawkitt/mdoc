//! Keeping a tab in step with its Project: an undo that brings back an alias
//! the Project retired lines the tab up with it again, and alias or category
//! changes made in another member tab arrive as an edit in this tab's own
//! history.
mod view;
use super::text;
use crate::{document::DocumentView, document::markdown_search};
use gpui::{AppContext, Context, Focusable, Window};
use mdoc_pii::Category;
use mdoc_pii::restore::{ExportedIdentity, Linking, plan_join};
use std::sync::Arc;

/// What lining a tab up with its Project changed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct JoinSummary {
    pub renumbered: usize,
    pub proposed: usize,
}

impl DocumentView {
    /// Forget the Project identities `ids` (one and those merged into it)
    /// in this tab: every identity of this review with one of those ids,
    /// in its undo history too. An older scan may not re-seed them.
    pub(crate) fn forget_project_identity(
        &mut self,
        ids: &[String],
        aliases: &[&str],
        originals: &[String],
        identities: &[ExportedIdentity],
        cx: &mut Context<Self>,
    ) {
        self.pii.cancel();
        for id in ids {
            self.pii.review.forget_project_identity(id);
        }
        self.pii.mapping.forget_project_originals(originals);
        self.pii.review.reserve_aliases(
            &aliases
                .iter()
                .map(|alias| alias.to_string())
                .collect::<Vec<_>>(),
        );
        self.project.set_names(identities.to_vec());
        self.review_changed(cx);
        cx.notify();
    }
    /// The id of this tab's identity called `alias` (tests).
    #[cfg(test)]
    pub(crate) fn key_of(&self, alias: &str) -> String {
        let review = &self.pii.review;
        let id = review
            .identity_by_alias(alias)
            .expect("an identity has the alias");
        review.identity(id).unwrap().key.clone()
    }
    /// Retag identities and rewrite their applied aliases as one undo step.
    #[cfg(test)]
    pub(crate) fn retag_identities(
        &mut self,
        changes: &[(u64, String, Category, bool)],
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if changes.is_empty() {
            return Ok(());
        }
        let old = self.pii.review.identity_snapshot();
        self.follow_identities_since(old, changes, &[], &[], cx)
    }
    /// Retag `changes` as one undo step with what changed since `old`, the
    /// identities as they were before it, after merges (`merged`, from and
    /// into) and moves out of a group (`moved`, from and the group it left)
    /// already made in the policy: their applied mentions and pinned
    /// occurrences move with them, in the same step.
    fn follow_identities_since(
        &mut self,
        old: mdoc_pii::IdentitySnapshot,
        changes: &[(u64, String, Category, bool)],
        merged: &[(u64, u64)],
        moved: &[(u64, u64)],
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if let Err(error) = self.pii.review.reassign_aliases(changes) {
            self.pii.review.restore_identity_snapshot(old);
            return Err(error);
        }
        let text = self.editor.read(cx).text().to_owned();
        let mut plans = match self.pii.review.alias_corrections(&text) {
            Ok(plans) => plans,
            Err(error) => {
                self.pii.review.restore_identity_snapshot(old);
                return Err(error);
            }
        };
        let (merges, pins) = self.pii.review.merged_occurrences(merged);
        for plan in merges
            .into_iter()
            .chain(self.pii.review.moved_occurrences(moved))
        {
            plans.retain(|p| p.range != plan.range);
            plans.push(plan);
        }
        plans.sort_by_key(|p| p.range.start);
        let revision = self.editor.read(cx).revision();
        let Some(after) = self.commit_plans(revision, &plans, Some(old.clone()), cx) else {
            self.pii.review.restore_identity_snapshot(old);
            return Err(text::DOCUMENT_CHANGED_TRY_AGAIN.into());
        };
        // Pins after the rewrite: each range shifts with the edits before it.
        for (range, identity) in pins {
            let shift: isize = (plans.iter())
                .filter(|p| p.range.end <= range.start)
                .map(|p| p.after.len() as isize - p.range.len() as isize)
                .sum();
            let range =
                range.start.saturating_add_signed(shift)..range.end.saturating_add_signed(shift);
            self.pii.review.commit_assignment(after, range, identity);
        }
        Ok(())
    }
    /// Line this tab up with `Project`: names the Project knows take its aliases,
    /// colliding ones the next free number, and the Project's other names are
    /// proposed wherever they occur.
    pub(crate) fn join_project_identities(
        &mut self,
        identities: &[ExportedIdentity],
        reserved: &[String],
        cx: &mut Context<Self>,
    ) -> Result<JoinSummary, String> {
        // A forgotten name's alias stays its own: no identity here keeps it
        // as an earlier one, or each join would number that one again.
        self.pii.review.drop_retired_aliases(reserved);
        let document = self.pii.review.export_identities_with_ids();
        // A member: its identities are the Project's by id, or its own.
        // A merge the Project has is made here too, even one this tab's
        // Undo took back: the Project keeps it (#1527 Decision 19).
        let plan = plan_join(identities, &document, reserved, Linking::ById);
        self.pii.review.reserve_aliases(reserved);
        self.project.set_names(identities.to_vec());
        let history = self.editor.read(cx).history_id();
        let old = self.pii.review.identity_snapshot();
        // A merge another member made is made here too, and a name the
        // Project knows takes its id with its alias.
        for (from, into) in &plan.merges {
            self.pii.review.follow_merge(*from, *into)?;
        }
        for (id, key) in &plan.keys {
            self.pii.review.rekey(*id, key)?;
        }
        if !plan.changes.is_empty() || !plan.merges.is_empty() {
            self.follow_identities_since(old.clone(), &plan.changes, &plan.merges, &[], cx)?;
        }
        let before = self.pii.review.remaining();
        if !plan.unmatched.is_empty() {
            let text = self.editor.read(cx).text().to_owned();
            // A join that only proposes still makes its own undo point, so
            // What you did lists it.
            if plan.changes.is_empty() {
                self.checkpoint_review(cx, |_| ());
            }
            let after = self.editor.read(cx).history_id();
            if after == history {
                self.pii.review.seed(&plan.unmatched, &text);
            } else {
                // The proposals belong to the join's step: undoing it
                // withdraws them, and redo brings them back.
                self.pii.review.seed_on_step(&plan.unmatched, &text);
                self.pii
                    .review
                    .commit_identity_snapshot(history, after, old);
            }
        }
        let summary = JoinSummary {
            renumbered: plan.changes.len(),
            proposed: self.pii.review.remaining().saturating_sub(before),
        };
        if summary.proposed > 0 {
            self.pii.reviewing = true;
        }
        self.review_changed(cx);
        cx.notify();
        Ok(summary)
    }
    /// Before this tab's names are folded into its Project: a name of its
    /// own new to the Project takes in the one name of `identities` holding
    /// its wording that this tab never met, one another open member saved
    /// first, directly or through a linked record of `records` it took in
    /// (#1568, [`mdoc_pii::Review::join_arriving`]).
    pub(crate) fn join_arriving_names(
        &mut self,
        identities: &[ExportedIdentity],
        records: &mdoc_pii::Records,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if !self.pii.review.joins_arriving(identities, records) {
            return Ok(());
        }
        let old = self.pii.review.identity_snapshot();
        let joined = match self.pii.review.join_arriving(identities, records) {
            Ok(joined) => joined,
            Err(error) => {
                self.pii.review.restore_identity_snapshot(old);
                return Err(error);
            }
        };
        self.follow_identities_since(old, &joined.changes, &joined.merges, &[], cx)?;
        cx.notify();
        Ok(())
    }
    /// Follow what the Project changed, by id: `renames` are its
    /// identities whose alias or category changed, or that took in others
    /// by a merge, and this tab's identity of each id takes its alias; one
    /// it merged in is merged here too, even after this tab's Undo took it
    /// back, since the Project keeps it (#1527 Decision 19). A Project name
    /// this tab meets for the first time, or a linked record of `records`
    /// it never met, takes in its own new name of the same wording
    /// ([`mdoc_pii::Review::join_arriving`]); the others it lacks are
    /// added. Returns how many of the Project's merges it made here.
    pub(crate) fn sync_project_identities(
        &mut self,
        renames: &[ExportedIdentity],
        identities: &[ExportedIdentity],
        records: &mdoc_pii::Records,
        cx: &mut Context<Self>,
    ) -> usize {
        self.project.set_names(identities.to_vec());
        let source = self.editor.read(cx).text().to_owned();
        let old = self.pii.review.identity_snapshot();
        let joined = match self.pii.review.join_arriving(identities, records) {
            Ok(joined) => joined,
            Err(error) => {
                self.pii.review.restore_identity_snapshot(old.clone());
                self.pii.error = Some(text::could_not_follow(error));
                mdoc_pii::Joined::default()
            }
        };
        // A join's merge is no merge the Project made: it is not counted.
        let joins = joined.merges.len();
        let (mut merged, mut moved) = (joined.merges, Vec::new());
        for rename in renames {
            let mut into = self.pii.review.identity_by_key(&rename.id);
            for gone in &rename.absorbed {
                let review = &mut self.pii.review;
                // Merged here already: nothing to follow.
                if into.is_some_and(|into| review.absorbed_keys(into).contains(gone)) {
                    continue;
                }
                // Merged here into another group the Project never joined
                // it to: it goes where the Project holds it (review of the
                // last step of #1542, finding 1).
                if let Some(target) = into
                    && let Some(move_out) = review.move_merged(gone, target)
                {
                    moved.push(move_out);
                    continue;
                }
                let Some(from) = review
                    .identity_by_key(gone)
                    .filter(|from| Some(*from) != into)
                else {
                    continue;
                };
                let same = (review.identity(from)).is_some_and(|f| f.alias == rename.alias);
                match into {
                    Some(target) => {
                        if review.follow_merge(from, target).is_ok() {
                            merged.push((from, target));
                        }
                    }
                    // This tab knows the same name by the id it had: it
                    // takes the new one.
                    None if same => {
                        let _ = review.rekey(from, &rename.id);
                    }
                    // Merged into one this tab lacks: that one comes in,
                    // and this one keeps its own place in it.
                    None => {
                        let seeded = review.seed(std::slice::from_ref(rename), &source);
                        let Some(&target) = seeded.first() else {
                            continue;
                        };
                        if let Some(move_out) = review.move_merged(gone, target) {
                            moved.push(move_out);
                            into = Some(target);
                        } else if review.follow_merge(from, target).is_ok() {
                            merged.push((from, target));
                            into = Some(target);
                        }
                    }
                }
            }
        }
        let review = &self.pii.review;
        let mut changes: Vec<_> = renames
            .iter()
            .filter_map(|new| {
                let id = review.identity_by_key(&new.id)?;
                let identity = review.identity(id)?;
                (identity.alias != new.alias || identity.category != new.category)
                    .then(|| (id, new.alias.clone(), new.category, new.custom))
            })
            .collect();
        for join in joined.changes {
            if !changes.iter().any(|change| change.0 == join.0) {
                changes.push(join);
            }
        }
        let rekeyed = !Arc::ptr_eq(&old, &self.pii.review.identity_snapshot());
        if (rekeyed || !changes.is_empty())
            && let Err(error) = self.follow_identities_since(old, &changes, &merged, &moved, cx)
        {
            self.pii.error = Some(text::could_not_follow(error));
        }
        let missing: Vec<_> = identities
            .iter()
            .filter(|c| self.pii.review.lacks(c))
            .cloned()
            .collect();
        if !missing.is_empty() {
            let text = self.editor.read(cx).text().to_owned();
            self.pii.review.seed(&missing, &text);
            self.review_changed(cx);
        }
        cx.notify();
        merged.len() - joins
    }

    /// Enter in the Project-name field: add its name to the Project and empty it.
    fn confirm_project_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.project_term.clone() else {
            return;
        };
        let term = input.read(cx).value().trim().to_string();
        if !term.is_empty() {
            cx.emit(crate::workspace::TabEvent::Project(
                crate::workspace::ProjectEvent::AddTerm(term),
            ));
        }
        input.update(cx, |input, cx| input.reset(cx));
        window.focus(&input.read(cx).focus_handle(cx), cx);
    }

    /// Esc in the Project-name field: empty it and return to the text.
    fn cancel_project_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = &self.project_term {
            input.update(cx, |input, cx| input.reset(cx));
        }
        window.focus(&self.editor.read(cx).focus_handle(cx), cx);
    }

    /// The names section's toggle: open it with its field focused, or fold it.
    fn toggle_project_names(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.project_names_open = !self.project_names_open;
        if self.project_names_open && self.project_term.is_none() {
            self.project_term = Some(cx.new(|cx| {
                markdown_search::SearchInput::new(cx)
                    .with_theme(self.theme.clone())
                    .with_key_context("ProjectName")
                    .with_placeholder(text::ADD_A_NAME_TO_THE_PROJECT)
            }));
        }
        if let Some(input) = self
            .project_term
            .clone()
            .filter(|_| self.project_names_open)
        {
            window.focus(&input.read(cx).focus_handle(cx), cx);
        }
        cx.notify();
    }
}
