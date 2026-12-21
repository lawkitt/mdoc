//! What the identity review does on a tab: opening the Inspector,
//! selecting mentions, and every mapping change, applied as one undo step.
use super::{Applying, MappingAction, MappingChange, Popup, Scope, Selection};
use crate::document::DocumentView;
use crate::review::{APPLIED_ID, KEPT_ID, card_place, text};
use gpui::{App, Context, Focusable, Pixels, Size, Window, px};
use mdoc_pii::{Category, decisions::Decision};
use mdoc_pii::{decisions::Mentions, tracking::ReplacementPlan};
use std::sync::Arc;

impl DocumentView {
    /// Whether the Replacements panel has anything to show: a review is
    /// under way or names were found or applied (the toolbar's panel button).
    pub(crate) fn can_show_replacements(&self) -> bool {
        !self.lifecycle.source_only()
            && (self.pii.reviewing()
                || self.replacements_open()
                || !self.pii.review().variants().is_empty()
                || !self.pii.review().applied().is_empty())
    }
    /// View › Go to Names: the Names list, opened if needed, takes the keys
    /// on the row it was on, else its first; wherever they were.
    pub(crate) fn go_to_names(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_original(window, cx);
        self.set_panel_aside(false);
        if !self.can_show_replacements() {
            return;
        }
        self.inspector = crate::document::Inspector::Review;
        if !self.replacements_open() {
            self.toggle_replacements_panel(window, cx);
        }
        self.pii.dismiss_popup();
        self.pii.mapping.landing.get_or_insert(0);
        window.focus(&self.pii.mapping.focus, cx);
        cx.notify();
    }
    pub(crate) fn toggle_replacements_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Hidden behind the Original or the sidebar, an open panel only
        // needs the text.
        let hidden = self.replacements_open() && !self.panel_drawn();
        self.set_panel_aside(false);
        self.leave_original(window, cx);
        if hidden && self.panel_drawn() {
            return;
        }
        if self.pii.mapping.open {
            self.close_replacements(window, cx);
        } else {
            self.pii.mapping.open_panel(window.focused(cx));
            self.pii.reviewing = true;
            self.sync_annotations(cx);
            // The search is drawn on Names alone; on Share or Notes the
            // panel takes focus, so Tab goes on from something shown.
            let focus = match self.inspector {
                crate::document::Inspector::Review => {
                    self.pii.mapping.search.read(cx).focus_handle(cx)
                }
                _ => self.pii.mapping.focus.clone(),
            };
            window.focus(&focus, cx);
        }
        cx.notify();
    }
    /// Focus puts the panel away and brings it back without changing the
    /// view: behind the Original it only stops, or goes on, waiting.
    pub(crate) fn set_panel_open(
        &mut self,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.replacements_open() == open {
            return;
        }
        // Waiting for room, it goes on waiting when it opens again.
        if self.reading_view() != crate::document::ReadingView::Original && !self.panel_aside() {
            self.toggle_replacements_panel(window, cx);
        } else if open {
            self.pii.mapping.open_panel(None);
        } else {
            self.pii.mapping.close_panel();
        }
        cx.notify();
    }
    /// Open the Inspector without starting a review: its Notes tab needs
    /// none, and Pseudonymize still scans on its first click.
    pub(crate) fn open_inspector(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_original(window, cx);
        self.set_panel_aside(false);
        if !self.pii.mapping.open {
            self.pii.mapping.open_panel(window.focused(cx));
        }
        cx.notify();
    }
    /// Stop the running scan. With nothing found or applied yet, also leave
    /// review, so Pseudonymize starts afresh next time.
    pub(in crate::review) fn stop_pii_scan(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pii.cancel();
        let review = &self.pii.review;
        if review.variants().is_empty() && review.applied().is_empty() {
            self.pii.reviewing = false;
            self.close_replacements(window, cx);
        }
        cx.notify();
    }
    pub(crate) fn close_replacements(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pii.setup = false;
        self.set_panel_aside(false);
        let previous = self.pii.mapping.close_panel();
        self.pii.dismiss_popup();
        self.editor
            .update(cx, |e, cx| e.set_active_annotation(None, cx));
        if let Some(focus) = previous {
            if !self.pii.mapping.focus.contains_focused(window, cx) {
                window.focus(&self.editor.read(cx).focus_handle(cx), cx);
            } else {
                window.focus(&focus, cx);
            }
        } else {
            window.focus(&self.editor.read(cx).focus_handle(cx), cx);
        }
        cx.notify();
    }
    pub(in crate::review) fn selected_entity(&self) -> Option<u64> {
        match self.pii.mapping.selected.as_ref()? {
            Selection::Entity(id) => Some(*id),
            Selection::Candidate {
                variant: group,
                range,
            } => self.pii.review.occurrence_identity(*group, range),
            Selection::Applied(id) => self
                .pii
                .review
                .applied_occurrence(*id)
                .map(|a| a.step.identity),
            Selection::Kept { identity, .. } => Some(*identity),
        }
    }
    pub(super) fn reveal_replacement_offset(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.editor.update(cx, |e, cx| e.set_cursor(offset, cx));
        if self.comparing_texts() {
            self.reveal_in_compare(offset, cx);
            return;
        }
        if let Some(top) = self.editor.read(cx).offset_screen_top(offset) {
            let delta = top - self.scroll.bounds().top() - px(24.);
            let mut scroll = self.scroll.offset();
            scroll.y = (scroll.y - delta).clamp(-self.scroll.max_offset().y, px(0.));
            self.scroll.set_offset(scroll);
        }
    }
    pub(in crate::review) fn select_occurrence(
        &mut self,
        selected: Selection,
        cx: &mut Context<Self>,
    ) {
        let previous = self.selected_entity();
        self.pii.mapping.select(selected);
        // A newly selected entity's group opens and the scope returns to the
        // whole entity; within an entity the chosen scope stays.
        if let Some(id) = self.selected_entity().filter(|id| previous != Some(*id)) {
            self.pii.mapping.expanded.insert(id);
            self.pii.mapping.set_scope(Scope::Entity);
        }
        if let Some((alias, _)) = self.selected_name() {
            self.pii
                .mapping
                .alias
                .update(cx, |input, cx| input.set_value(alias, cx));
        }
        cx.notify();
    }
    /// The selected entity's alias and category; a fully kept entity no
    /// longer in the review answers from its untick-time record.
    pub(in crate::review) fn selected_name(&self) -> Option<(String, Category)> {
        let id = self.selected_entity()?;
        if let Some(identity) = self.pii.review.identity(id) {
            return Some((identity.alias.clone(), identity.category));
        }
        let original = self.active_original()?;
        let name = self.pii.mapping.kept_names.get(&original)?;
        Some((name.alias.clone(), name.category))
    }
    /// The kept mention starting at `start`, as a selection.
    pub(in crate::review) fn kept_selection(&self, start: usize) -> Option<Selection> {
        self.kept_entries()
            .into_iter()
            .find(|(range, _, _)| range.start == start)
            .and_then(|(range, original, identity)| {
                Some(Selection::Kept {
                    identity: identity?,
                    range,
                    original,
                })
            })
    }
    pub(in crate::review) fn sync_replacement_annotation(
        &mut self,
        annotation: u64,
        cx: &mut Context<Self>,
    ) {
        // The name card decides; the Inspector stays as the user left it,
        // its row following along when it is open.
        let review = &self.pii.review;
        let selection = if annotation & KEPT_ID != 0 {
            self.kept_selection((annotation & !KEPT_ID) as usize)
        } else if annotation & APPLIED_ID != 0 {
            review
                .applied_occurrence(annotation & !APPLIED_ID)
                .map(|_| Selection::Applied(annotation & !APPLIED_ID))
        } else {
            review.candidate(annotation).map(|c| Selection::Candidate {
                variant: c.variant,
                range: c.range.clone(),
            })
        };
        if let Some(selection) = selection {
            self.select_occurrence(selection, cx);
        }
    }
    pub(in crate::review) fn sync_identity_selection_after_history(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        // An undo or redo can turn the popup's mention kept or live again:
        // follow it by its place among the entity's mentions.
        if let (Some((id, index)), Some(_)) = (self.pii.mapping.active_place, &self.pii.popup) {
            let mentions = self.popup_occurrences(id);
            let current = self
                .active_annotation()
                .is_some_and(|a| mentions.iter().any(|(m, _)| *m == a));
            if !current && let Some(&(annotation, _)) = mentions.get(index) {
                self.sync_replacement_annotation(annotation, cx);
                self.pii.keep_selection_popup();
                self.remember_active_replacement(cx);
                return;
            }
        }
        if let Some(selected) = self.pii.mapping.selected.clone() {
            if self.selected_entity().is_some() {
                self.select_occurrence(selected, cx);
            } else {
                self.pii.mapping.deselect();
            }
        }
    }
    /// Merge `from` into `into` as the mapping panel does (tests).
    #[cfg(test)]
    pub(crate) fn merge_identities(&mut self, from: u64, into: u64, cx: &mut Context<Self>) {
        self.change_mapping(MappingAction::Merge(from, into), cx);
    }
    /// Rename `id` to `alias` as the mapping panel does (tests); `Err` with
    /// the panel's message when refused.
    #[cfg(test)]
    pub(crate) fn rename_identity(
        &mut self,
        id: u64,
        alias: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.change_mapping(MappingAction::Rename(id, alias.to_string()), cx);
        self.pii.error.take().map_or(Ok(()), Err)
    }
    /// Same as `target` on every proposed mention of `wording`, as the card
    /// does (tests).
    #[cfg(test)]
    pub(crate) fn assign_wording(&mut self, wording: &str, target: u64, cx: &mut Context<Self>) {
        let review = &self.pii.review;
        let of = |c: &&mdoc_pii::Candidate| {
            (review.variant(c.variant)).is_some_and(|v| &*v.original == wording)
        };
        let found: Vec<_> = review.candidates().iter().filter(of).collect();
        let action = MappingAction::Scoped {
            identity: (review.occurrence_identity(found[0].variant, &found[0].range)).unwrap(),
            ranges: found.iter().map(|c| c.range.clone()).collect(),
            target: Some(target),
            alias: None,
            category: None,
            scope: Scope::Wording,
        };
        self.change_mapping(action, cx);
    }
    /// Same as `target` on the replaced mention `applied`, this mention
    /// only, as the card does, or New alias with none (tests); `Err` with
    /// its message when refused.
    #[cfg(test)]
    pub(crate) fn assign_mention(
        &mut self,
        applied: u64,
        target: Option<u64>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.change_mapping(MappingAction::AssignApplied(applied, target), cx);
        self.pii.error.take().map_or(Ok(()), Err)
    }
    /// Tests: give the pending mention at `range` an identity of its own,
    /// as the popup's assignment to a new identity does.
    #[cfg(test)]
    pub(crate) fn split_mention(&mut self, range: std::ops::Range<usize>, cx: &mut Context<Self>) {
        let variant = (self.pii.review.candidates().iter())
            .find(|c| c.range == range)
            .map(|c| c.variant)
            .expect("a pending mention there");
        self.change_mapping(MappingAction::AssignCandidate(variant, range, None), cx);
    }
    pub(super) fn change_mapping(&mut self, action: MappingAction, cx: &mut Context<Self>) {
        self.change_mapping_with_apply(action, Applying::Nothing, cx);
    }
    pub(super) fn change_mapping_with_apply(
        &mut self,
        action: MappingAction,
        apply: Applying,
        cx: &mut Context<Self>,
    ) {
        if !self.can_copy_markdown() || self.pii.scanning() {
            return;
        }
        // The action is on what this window shows: what changed elsewhere
        // since, every window follows after the action, done or refused.
        let Some(changed) = self.read_names(cx) else {
            return;
        };
        if changed {
            cx.emit(crate::workspace::TabEvent::NamesReloaded);
        }
        // Refused before anything waiting is named: it changes no name.
        if let Some(refused) = self.rename_refused(&action) {
            self.pii.error = Some(refused);
            cx.notify();
            return;
        }
        // A name forgotten since, still to decide here, is someone new: the
        // action is tried again on them.
        match self.pii.review.bring_up() {
            Ok(false) => {}
            named => {
                self.pii.error = named
                    .err()
                    .or(Some(text::DOCUMENT_CHANGED_TRY_AGAIN.into()));
                self.review_changed(cx);
                return;
            }
        }
        self.change_read_mapping(action, apply, cx);
    }
    /// Why the alias `action` gives is refused, as the names stand.
    fn rename_refused(&self, action: &MappingAction) -> Option<String> {
        let review = &self.pii.review;
        let (id, alias, split) = match action {
            MappingAction::Rename(id, alias) => (*id, alias, false),
            MappingAction::Scoped {
                identity,
                ranges,
                target: None,
                alias: Some(alias),
                ..
            } => {
                let all = ranges.len() == review.identity_count(*identity);
                (*identity, alias, !all)
            }
            _ => return None,
        };
        (review.rename_refusal(id, alias, split)).map(|why| text::held_or(why, alias))
    }
    fn change_read_mapping(
        &mut self,
        action: MappingAction,
        apply: Applying,
        cx: &mut Context<Self>,
    ) {
        let active = self.active_replacement_range();
        let revision = self.editor.read(cx).revision();
        let history = self.editor.read(cx).history_id();
        let source = self.editor.read(cx).text().to_owned();
        // Named before the change: a merge or split renames what it names.
        let decision = self.mapping_decision(&action);
        let mut applying = Vec::new();
        let old = self.pii.review.identity_snapshot();
        let result = self.prepare_mapping_change(&action, &source);
        let MappingChange {
            mut plans,
            assignments,
        } = match result {
            Ok(result) => result,
            Err(error) => {
                self.pii.review.restore_identity_snapshot(old);
                self.pii.error = Some(error);
                cx.notify();
                return;
            }
        };
        let selected_after = match &action {
            MappingAction::Rename(id, _)
            | MappingAction::Category(id, _)
            | MappingAction::Owner(id, _) => Some(*id),
            MappingAction::Merge(_, target) => Some(*target),
            MappingAction::AssignCandidate(_, range, _) => assignments
                .iter()
                .find(|(r, _)| r == range)
                .map(|(_, id)| *id),
            MappingAction::Scoped { target, ranges, .. } => target
                .or_else(|| {
                    assignments
                        .iter()
                        .find(|(r, _)| ranges.contains(r))
                        .map(|(_, id)| *id)
                })
                .or_else(|| plans.first().map(|p| p.identity)),
            MappingAction::AssignApplied(id, _) => self
                .pii
                .review
                .applied_occurrence(*id)
                .and_then(|a| plans.iter().find(|p| p.range == a.range))
                .map(|p| p.identity),
        };
        if !matches!(apply, Applying::Nothing) {
            let assigned: std::collections::HashMap<_, _> = assignments
                .iter()
                .map(|(r, id)| ((r.start, r.end), *id))
                .collect();
            match self.pii.review.pending_plans(&source, &assigned) {
                Ok(pending) => {
                    let pending: Vec<_> = pending
                        .into_iter()
                        .filter(|p| match &apply {
                            Applying::Ranges(ranges) => {
                                ranges.contains(&(p.range.start, p.range.end))
                            }
                            _ => true,
                        })
                        .collect();
                    applying.extend(pending.iter().map(|p| p.before.clone()));
                    plans.extend(pending);
                }
                Err(error) => {
                    self.pii.review.restore_identity_snapshot(old);
                    self.pii.error = Some(error);
                    return;
                }
            }
            plans.sort_by_key(|p| p.range.start);
        }
        // Re-choosing what is already so (the current category) changes
        // nothing: no undo step and no entry in What you did. An
        // applied mention always gets a plan, so a plan that rewrites it to
        // its own alias, category and identity counts as nothing too.
        let unchanged = |p: &ReplacementPlan| {
            self.pii.review.applied().iter().any(|a| {
                a.range == p.range
                    && a.step.after == p.after
                    && a.step.category == p.category
                    && a.step.identity == p.identity
            })
        };
        if plans.iter().all(unchanged)
            && assignments.is_empty()
            && Arc::ptr_eq(&old, &self.pii.review.identity_snapshot())
        {
            self.pii.mapping.close_pickers();
            self.pii.error = None;
            cx.notify();
            return;
        }
        let edits: Vec<_> = plans
            .iter()
            .map(|p| (p.range.clone(), p.after.to_string()))
            .collect();
        // A mention moved to another name brings that name its words first,
        // or nothing changes (#1971; #1670's review, finding 4).
        let every_wording = matches!(
            action,
            MappingAction::Scoped {
                scope: Scope::Wording,
                category: None,
                ..
            }
        );
        let review = &mut self.pii.review;
        let given = review
            .give_moved(&plans, &assignments)
            .and_then(|()| match every_wording {
                true => review.choose_moved(&plans, &assignments),
                false => Ok(()),
            });
        if let Err(error) = given {
            if !Arc::ptr_eq(&old, &self.pii.review.identity_snapshot()) {
                self.pii.review.restore_identity_snapshot(old);
            }
            self.pii.error = Some(error);
            cx.notify();
            return;
        }
        let Some(after) = self.commit_plans(revision, &plans, Some(old), cx) else {
            self.pii.error = Some(text::REVIEW_THE_MAPPING_AGAIN.into());
            cx.notify();
            return;
        };
        // One undo point, one entry: an alias confirmed with Apply lists
        // both ("Renamed … · applied 4 replacements").
        if let Some(decision) = decision {
            self.record_decision(history, decision, cx);
        }
        if !applying.is_empty() {
            self.record_decision(history, Decision::Apply(Mentions::of(applying)), cx);
        }
        let edited: std::collections::HashSet<_> =
            edits.iter().map(|(r, _)| (r.start, r.end)).collect();
        let mut assignments = assignments;
        assignments.sort_by_key(|(range, _)| range.start);
        assignments.dedup_by(|a, b| a.0 == b.0);
        let mut index = 0;
        let mut shift = 0isize;
        for (range, identity) in assignments {
            if !matches!(apply, Applying::Nothing) && edited.contains(&(range.start, range.end)) {
                continue;
            }
            while index < edits.len() && edits[index].0.end <= range.start {
                shift += edits[index].1.len() as isize - edits[index].0.len() as isize;
                index += 1;
            }
            let range =
                range.start.saturating_add_signed(shift)..range.end.saturating_add_signed(shift);
            self.pii.review.commit_assignment(after, range, identity);
        }
        self.pii.review.refresh(self.editor.read(cx).text());
        self.pii.error = None;
        self.pii.dismiss_popup();
        if let Some(id) = selected_after {
            self.select_occurrence(Selection::Entity(id), cx);
        }
        self.review_changed(cx);
        self.restore_active_replacement(active, &edits, cx);
        cx.notify();
    }
    fn prepare_mapping_change(
        &mut self,
        action: &MappingAction,
        source: &str,
    ) -> Result<MappingChange, String> {
        // A tab out of its Project refuses only what its own mapping holds.
        let names = match self.project.link() {
            Some(_) => self.pii.review.names().names(),
            None => Vec::new(),
        };
        let names = names.as_slice();
        let review = &mut self.pii.review;
        let mut assignments = Vec::new();
        let mut changed: std::collections::HashMap<u64, u64> = Default::default();
        match *action {
            MappingAction::Scoped {
                identity,
                ref ranges,
                target,
                ref alias,
                category,
                scope,
            } => {
                let ranges: std::collections::HashSet<_> =
                    ranges.iter().map(|r| (r.start, r.end)).collect();
                let current = review
                    .identity(identity)
                    .ok_or(text::ENTITY_NO_LONGER_AVAILABLE)?
                    .clone();
                let target = if let Some(target) = target {
                    review
                        .identity(target)
                        .ok_or(text::ENTITY_NO_LONGER_AVAILABLE)?;
                    target
                } else if ranges.len() == review.identity_count(identity) && alias.is_some() {
                    identity
                } else {
                    // Split off: a new name holding the mentions' wording.
                    let wording = (ranges.iter())
                        .find_map(|(start, end)| review.mention_wording(&(*start..*end)))
                        .ok_or(text::ENTITY_NO_LONGER_AVAILABLE)??;
                    review.split_identity(
                        category.unwrap_or(current.category),
                        &wording,
                        alias.as_deref(),
                    )?
                };
                if let Some(category) = category {
                    review.recategorize_identity(target, category)?;
                }
                if let Some(alias) = alias {
                    refuse_held(names, review, target, alias)?;
                    (review.rename_mentions(target, alias, scope == Scope::Mention))
                        .map_err(|e| text::held_or(e, alias))?;
                }
                // An uncertain mention waits for its own Same or Different
                // person, which a change made for the name doesn't give it
                // (#1891 item 1).
                let uncertain: Vec<_> = (review.uncertain_mentions().into_iter())
                    .map(|m| m.range)
                    .collect();
                for c in review.candidates() {
                    if ranges.contains(&(c.range.start, c.range.end))
                        && !uncertain.contains(&c.range)
                        && review.occurrence_identity(c.variant, &c.range) == Some(identity)
                    {
                        if source.get(c.range.clone())
                            != review.variant(c.variant).map(|g| g.original.as_ref())
                        {
                            return Err(text::CANDIDATE_CHANGED.into());
                        }
                        // One that stays the name it shows as keeps its own
                        // (#1980): a pin would give it the group's.
                        if target != identity {
                            assignments.push((c.range.clone(), target));
                        }
                    }
                }
                for a in review.applied() {
                    if ranges.contains(&(a.range.start, a.range.end)) && a.step.identity == identity
                    {
                        changed.insert(a.id | APPLIED_ID, target);
                    }
                }
            }
            MappingAction::Rename(id, ref alias) => {
                refuse_held(names, review, id, alias)?;
                review
                    .rename_identity(id, alias)
                    .map_err(|e| text::held_or(e, alias))?;
                changed.insert(id, id);
            }
            MappingAction::Category(id, category) => {
                // Each name of the group shows anew (round 2, finding 5).
                for moved in review.recategorize_identity(id, category)? {
                    changed.insert(moved, moved);
                }
                changed.insert(id, id);
            }
            MappingAction::Owner(id, owner) => {
                review.set_owner(id, owner)?;
            }
            MappingAction::Merge(from, target) => {
                review.merge_identity(from, target)?;
                changed.insert(from, target);
            }
            MappingAction::AssignCandidate(group, ref range, target) => {
                if !review.variant(group).is_some_and(|g| {
                    g.mentions.contains(range)
                        && source.get(range.clone()) == Some(g.original.as_ref())
                }) {
                    return Err(text::CANDIDATE_CHANGED.into());
                }
                let target = match target {
                    Some(target) => target,
                    None => {
                        let variant = review.variant(group).unwrap();
                        let (category, wording) = (variant.category, variant.original.clone());
                        review.split_identity(category, &wording, None)?
                    }
                };
                review
                    .identity(target)
                    .ok_or(text::IDENTITY_NO_LONGER_AVAILABLE)?;
                assignments.push((range.clone(), target));
            }
            MappingAction::AssignApplied(id, target) => {
                let selected = review
                    .applied_occurrence(id)
                    .ok_or(text::REPLACEMENT_NO_LONGER_AVAILABLE)?
                    .clone();
                let target = match target {
                    Some(target) => target,
                    None => {
                        let wording = review.split_wording(&selected)?;
                        review.split_identity(selected.step.category, &wording, None)?
                    }
                };
                review
                    .identity(target)
                    .ok_or(text::IDENTITY_NO_LONGER_AVAILABLE)?;
                changed.insert(id | APPLIED_ID, target);
            }
        }
        let mut plans = Vec::new();
        for a in review.applied() {
            let Some(target) = changed
                .get(&(a.id | APPLIED_ID))
                .or_else(|| changed.get(&a.step.identity))
                .copied()
            else {
                continue;
            };
            if source.get(a.range.clone()) != Some(a.step.after.as_ref()) {
                return Err(text::REPLACEMENT_CHANGED.into());
            }
            let identity = review
                .identity(target)
                .ok_or(text::IDENTITY_NO_LONGER_AVAILABLE)?;
            // An equal visible alias can still need a different identity/category.
            plans.push(ReplacementPlan {
                range: a.range.clone(),
                before: a.step.after.clone(),
                after: identity.alias.as_str().into(),
                category: identity.category,
                identity: target,
            });
        }
        plans.sort_by_key(|p| p.range.start);
        Ok(MappingChange { plans, assignments })
    }
    pub(super) fn apply_aliases(&mut self, cx: &mut Context<Self>) {
        if self.pii.scanning() || !self.can_copy_markdown() || !self.follow_stored(cx) {
            return;
        }
        let source = self.editor.read(cx).text().to_owned();
        let revision = self.editor.read(cx).revision();
        let review = &self.pii.review;
        let mut plans = match review.alias_corrections(&source) {
            Ok(plans) => plans,
            Err(error) => {
                self.pii.error = Some(error);
                cx.notify();
                return;
            }
        };
        let Ok(pending) = review.pending_plans(&source, &Default::default()) else {
            return;
        };
        plans.extend(pending);
        plans.sort_by_key(|p| p.range.start);
        if plans.windows(2).any(|p| p[0].range.end > p[1].range.start) {
            self.pii.error = Some(text::CANDIDATES_OVERLAP.into());
            cx.notify();
            return;
        }
        if !plans.is_empty() && self.commit_plans(revision, &plans, None, cx).is_none() {
            return;
        }
        self.pii.reviewing = true;
        self.pii.review.refresh(self.editor.read(cx).text());
        self.pii.dismiss_popup();
        self.review_changed(cx);
        cx.notify();
    }
    pub(super) fn assign_selected_identity(&mut self, target: u64, cx: &mut Context<Self>) {
        if self.pii.mapping.scope == Scope::Entity {
            if let Some(from) = self.selected_entity() {
                self.change_mapping(MappingAction::Merge(from, target), cx);
            }
        } else if let Some(action) = self.scoped_mapping_action(Some(target), None, None) {
            self.change_mapping(action, cx);
        }
    }
    pub(super) fn separate_selected_identity(&mut self, cx: &mut Context<Self>) {
        if let Some(action) = self.scoped_mapping_action(None, None, None) {
            self.change_mapping(action, cx);
        }
    }
    pub(in crate::review) fn navigate_identity_mention(
        &mut self,
        annotation: u64,
        offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_original(window, cx);
        self.editor.update(cx, |e, cx| e.set_cursor(offset, cx));
        self.activate_annotation(annotation, window, cx);
    }

    /// Show the active `annotation` at `offset` with its popup, as
    /// [`Self::navigate_identity_mention`] does once it is active: a mark
    /// just made is shown without activating it again, so its popup keeps
    /// what the mark set (Enter applies).
    pub(in crate::review) fn reveal_identity_mention(
        &mut self,
        annotation: u64,
        offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.remember_active_replacement(cx);
        window.focus(&self.pii.focus, cx);
        let revision = self.editor.read(cx).revision();
        (self.editor).update(cx, |editor, cx| {
            editor.reveal_in_table(annotation, offset, window, cx)
        });
        self.reveal_until_settled((annotation, offset, revision), None, 8, window, cx);
    }

    /// Again on the next frames, until one lays the card and the view out as
    /// the one before: an edit's new text, the card's own rows and a panel
    /// that opens with it each take a frame. Then the scrolling is the
    /// reader's.
    fn reveal_until_settled(
        &self,
        mention: (u64, usize, u64),
        last: Option<[Size<Pixels>; 2]>,
        tries: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (annotation, offset, revision) = mention;
        cx.on_next_frame(window, move |this, window, cx| {
            if this.editor.read(cx).revision() != revision
                || this.active_annotation() != Some(annotation)
                || this.pii.popup.is_none()
            {
                return;
            }
            if this.comparing_texts() {
                this.reveal_in_compare(offset, cx);
            } else {
                (this.editor).update(cx, |editor, cx| {
                    editor.reveal_in_table(annotation, offset, window, cx)
                });
                // Not before the first draw: the card's size is then still
                // the one before it.
                if last.is_some() {
                    this.reveal_popup_mention(annotation, offset, revision, window, cx);
                }
            }
            cx.notify();
            let now = [this.pii.card_size(), this.scroll.bounds().size];
            if last != Some(now) && tries > 0 {
                this.reveal_until_settled(mention, Some(now), tries - 1, window, cx);
            }
        });
    }

    /// Fit the mention and its bar on whichever side needs the least scroll.
    fn reveal_popup_mention(
        &self,
        annotation: u64,
        offset: usize,
        revision: u64,
        window: &mut Window,
        cx: &App,
    ) {
        let editor = self.editor.read(cx);
        if editor.revision() != revision
            || self.active_annotation() != Some(annotation)
            || !matches!(self.pii.popup, Some(Popup::Selection))
            || self.comparing_texts()
        {
            return;
        }
        // In a table the name's own rows, which a tall cell may not have
        // painted yet.
        let Some(anchor) = (editor.table_text_bounds(annotation, offset, window))
            .or_else(|| Some(editor.annotation_surroundings(annotation, offset)?.0))
        else {
            // Unlike offset_screen_top, this rejects a layout from before an
            // edit. Enter's rebased byte offset must use the new layout.
            return;
        };
        let Some((layer, painted_scroll)) = self.pii.popup_layer.get() else {
            return;
        };
        // Window-space coordinates from the last paint become stale as soon
        // as we set the scroll offset. Use content coordinates, just as the
        // popup does, so a second reveal cannot apply the same delta again.
        let current = self.scroll.offset();
        let origin = layer + (current - painted_scroll);
        let top = origin.y + anchor.top();
        let bottom = origin.y + anchor.bottom();
        let view = self.scroll.bounds();
        let line = editor.base_line_height().max(px(12.));
        let gap = (line * 0.25).max(px(8.));
        let bar = self.pii.card_size().height;
        let low = view.top();
        let high = view.bottom();
        // The whole card has a place where the name stands: nothing moves.
        let local = gpui::Bounds::new(view.origin - origin, view.size);
        if top >= low && bottom <= high {
            let around = (editor.annotation_surroundings(annotation, offset))
                .map_or(anchor, |(_, around)| around);
            let card = self.pii.card_size();
            let place = card_place::place(anchor, around, local, card, gap, None);
            if place.room >= card.height {
                return;
            }
        }
        // What the document can still scroll either way.
        let (up, down) = (-self.scroll.max_offset().y - current.y, -current.y);
        // Valid shifts for placing the bar below / above. Zero wins when
        // already visible.
        let shift = |gap: Pixels, margin: Pixels| {
            [
                (low - top, high - margin - gap - bar - bottom),
                (low + margin + gap + bar - top, high - bottom),
            ]
            .into_iter()
            .map(|(min, max)| (min.max(up), max.min(down)))
            .filter(|(min, max)| min <= max)
            .map(|(min, max)| px(0.).clamp(min, max))
            .min_by(|a, b| f32::from(*a).abs().total_cmp(&f32::from(*b).abs()))
        };
        // With the neighbouring line clear, else as close as the card goes.
        let shift = shift(line * 1.25, card_place::MARGIN)
            .or_else(|| shift(gap, card_place::MARGIN))
            // An unusually tall mention cannot fit with its bar: show its
            // start.
            .unwrap_or(low - top);
        if shift != px(0.) {
            self.scroll.set_offset(gpui::point(
                current.x,
                (current.y + shift).clamp(-self.scroll.max_offset().y, px(0.)),
            ));
        }
    }

    /// Show the footer's "… · Undo" notice for a few seconds.
    pub(in crate::review) fn flash_notice(&mut self, cx: &mut Context<Self>) {
        self.pii.mapping.notice = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(6))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.pii.mapping.notice = None;
                cx.notify();
            });
        }));
        cx.notify();
    }
}

/// Decision 27: an alias another of the Project's names holds, or held
/// before, stays its own; a rename to it is refused with the reason. The
/// name's own alias, or one it held before, is not refused.
fn refuse_held(
    names: &[mdoc_pii::names::NameView],
    review: &mdoc_pii::Review,
    id: u64,
    alias: &str,
) -> Result<(), String> {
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
        true => Err(text::alias_held(alias)),
        false => Ok(()),
    }
}
