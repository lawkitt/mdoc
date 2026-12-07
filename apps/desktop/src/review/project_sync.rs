//! Keeping a tab in step with its Project: an undo that brings back an alias
//! the Project retired lines the tab up with it again, and alias or category
//! changes made in another member tab arrive as an edit in this tab's own
//! history.
mod view;
use super::text;
use crate::{document::DocumentView, document::markdown_search};
use gpui::{AppContext, Context, Focusable, Window};
use mdoc_pii::Category;
use mdoc_pii::restore::ExportedIdentity;
use std::sync::Arc;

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
        let aliases: Vec<String> = aliases.iter().map(|alias| alias.to_string()).collect();
        self.pii.review.reserve_aliases(&aliases);
        // A survivor a forgotten name was merged into keeps its alias no
        // more as an earlier one: it restores no one (#1533).
        self.pii.review.drop_retired_aliases(&aliases);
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
    /// Follow what the Project changed, by id: `renames` are its
    /// identities whose alias or category changed, or that took in others
    /// by a merge, and this tab's identity of each id takes its alias; one
    /// it merged in is merged here too. Project names this tab lacks are
    /// added.
    pub(crate) fn sync_project_identities(
        &mut self,
        renames: &[ExportedIdentity],
        identities: &[ExportedIdentity],
        cx: &mut Context<Self>,
    ) {
        self.project.set_names(identities.to_vec());
        let source = self.editor.read(cx).text().to_owned();
        let old = self.pii.review.identity_snapshot();
        let (mut merged, mut moved) = (Vec::new(), Vec::new());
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
        // A merge followed here that the Project undid comes apart here.
        moved.extend(self.pii.review.split_unlinked());
        let review = &self.pii.review;
        let changes: Vec<_> = renames
            .iter()
            .filter_map(|new| {
                let id = review.identity_by_key(&new.id)?;
                let identity = review.identity(id)?;
                (identity.alias != new.alias || identity.category != new.category)
                    .then(|| (id, new.alias.clone(), new.category, new.custom))
            })
            .collect();
        let rekeyed = !Arc::ptr_eq(&old, &self.pii.review.identity_snapshot());
        // A shared door shows another member's rename at once: the text
        // follows all the same.
        let behind = (self.pii.review.alias_corrections(&source)).is_ok_and(|p| !p.is_empty());
        if (rekeyed || behind || !changes.is_empty())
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
