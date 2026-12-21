//! What the review does on a tab: its lifecycle with the document, the
//! model's setup, opening and stepping through mentions, adding a name by
//! hand, Apply all and committing replacements as one undo step.
use super::{
    APPLIED_ID, KEPT_ID, PiiAddCandidate, PiiApplyAll, PiiClosePopup, Popup, Pseudonymize, mapping,
    text,
};
use crate::document::DocumentView;
use gpui::{App, Context, FocusHandle, Focusable, Window, px};
use mdoc_pii::{Category, IdentitySnapshot, Review, tracking::ReplacementPlan};
use mdoc_store::settings;
use std::ops::Range;

impl DocumentView {
    /// The review as its document keeps it, over the text it last read, or
    /// why it cannot be kept by name; `None` while it holds nothing.
    pub(crate) fn saved_review(&self) -> Option<mdoc_store::document::Review> {
        let review = &self.pii.review;
        let saved = review.save_names(review.source());
        (saved != Ok(mdoc_pii::saved::SavedReview::default())).then_some(saved)
    }

    /// A Vault document's stored review, back over the text it
    /// was saved with, its names read through its door, its owner's table.
    /// It is the review as last written, so it is no edit to save unless its
    /// names show otherwise in the table now. A review
    /// that does not open (it no longer fits the text, names what the
    /// table lacks, or has no Vault door) opens nothing, and no save
    /// replaces it (names-saved.md, `restore`).
    pub(crate) fn restore_stored_review(
        &mut self,
        saved: mdoc_pii::saved::SavedReview,
        cx: &mut Context<Self>,
    ) {
        let editor = self.editor.read(cx);
        let stored = saved.clone();
        let restored = (self.pii.vault_names()).and_then(|names| {
            let table = names.revision();
            let review =
                Review::restore_names(saved, editor.text(), names.clone(), editor.history_id());
            Some((review.ok()?, names.revision() != table))
        });
        let Some((review, named)) = restored else {
            self.pii.unopened = true;
            return;
        };
        self.pii.replace_review(review);
        self.pii.reviewing = true;
        // Its names as its owner's table shows them now, a Project's member
        // or Unfiled; a changed text saves as an edit does (#1731's review,
        // finding 6).
        self.render_names(cx);
        self.review_changed(cx);
        // A name the open gave is its document's to keep: else the next open
        // gives another.
        self.session.document.review = match named {
            true => Some(Ok(stored)),
            false => self.saved_review(),
        };
    }

    /// Its document `id` was just made, Unfiled: its review names in that
    /// document's table from now on (docs/specs/names-commit.md, "Before
    /// the Vault"). One that named nothing takes the table as it is
    /// (Decision 24); one that named something first brings its names
    /// there, its review moving with them, before its text is written.
    pub(crate) fn join_vault(
        &mut self,
        vault: &mdoc_vault::Vault,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.pii.memory_names().is_none() {
            return Ok(());
        }
        // The exits before this save stay kept until they are recorded: a
        // join that fails keeps them for the next (reader R on #2014, R1).
        let exits = self.pii.take_unsaved_exits();
        let joined = self.join_names(vault, id, &exits, cx);
        if joined.is_err() {
            for exit in exits {
                self.pii.keep_exit(exit.aliases);
            }
        }
        joined
    }

    fn join_names(
        &mut self,
        vault: &mdoc_vault::Vault,
        id: &str,
        exits: &[mdoc_vault::exits::Unsaved],
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        use mdoc_pii::names::{NameId, NameRef};
        use mdoc_vault::names::{Incoming, Uses};
        let Some(memory) = self.pii.memory_names() else {
            return Ok(());
        };
        let owner = mdoc_vault::Owner::Document(id.to_string());
        let names = vault.names_of(id, &owner).map_err(|e| e.to_string())?;
        if mdoc_pii::names::Names::names(memory.as_ref()).is_empty() {
            (vault.record_unsaved(id, exits)).map_err(|e| e.to_string())?;
            self.pii
                .set_door(crate::review::ReviewDoor::Vault(names, None));
            return Ok(());
        }
        let editor = self.editor.read(cx);
        let (text, history) = (editor.text().to_string(), editor.history_id());
        let saved = (self.pii.review.save_names(&text)).map_err(|e| e.to_string())?;
        let pins = (saved.assignments.iter()).filter_map(|pin| {
            Some(NameRef {
                name: pin.name.clone(),
                wording: pin.wording.clone()?,
            })
        });
        let refs: Vec<NameRef> = (saved.wordings.iter())
            .filter_map(|wording| wording.name.as_ref())
            .chain(saved.applied.iter().map(|applied| &applied.name))
            .cloned()
            .chain(pins)
            .collect();
        let own = (saved.wordings.iter()).filter_map(|wording| wording.own.as_ref());
        let assigned: Vec<NameId> = (saved.assignments.iter())
            .map(|pin| &pin.name)
            .chain(own)
            .cloned()
            .collect();
        // A name an exit carried comes, as a reply's does: its record
        // names it.
        let carried: Vec<NameId> = (exits.iter().flat_map(|exit| &exit.aliases))
            .filter_map(|handed| handed.name.clone())
            .collect();
        let uses = Uses {
            refs: &refs,
            assigned: &assigned,
            replies: &carried,
            lost: &[],
            text: &text,
        };
        let table = (vault.names(&owner)).map_err(|e| e.to_string())?.table();
        let incoming = Incoming::of(&memory.table(), &uses, &table);
        (vault.admit_new(&owner, &incoming)).map_err(|e| e.to_string())?;
        // The exits before this save, under the ids it kept.
        (vault.record_unsaved(id, exits)).map_err(|e| e.to_string())?;
        let shown = |id: &str| names.shown(id).map(|name| name.alias);
        let (saved, moved) = saved.rendered(&text, &NameRef::clone, &shown);
        // A new document's table held nothing an alias could clash with.
        if moved != text {
            return Err(super::text::names_not_in_vault(
                super::text::ALIASES_CHANGED,
            ));
        }
        let review = Review::restore_names(saved, &text, names.clone(), history)
            .map_err(|e| format!("{e:?}"))?;
        self.pii
            .set_door(crate::review::ReviewDoor::Vault(names, None));
        self.pii.replace_review(review);
        self.review_changed(cx);
        Ok(())
    }

    pub(crate) fn reset_pii(&mut self, cx: &mut Context<Self>) {
        self.pii.cancel();
        self.pii.replace_review(Review::default());
        self.pii.scans.clear();
        self.pii.dismiss_popup();
        self.pii.error = None;
        self.pii.unopened = false;
        self.pii.mapping = mapping::MappingUi::new(self.theme.clone(), cx);
        self.pii.decisions.clear();
        // The new review lists nothing; what the old one put on the Project's
        // lists stays there.
        self.project.forget_listed();
        self.review_changed(cx);
    }
    pub(crate) fn pii_edited(&mut self, cx: &mut Context<Self>) {
        if !self.pii.reviewing && self.pii.review.variants().is_empty() && !self.pii.scanning() {
            return;
        }
        let was_scanning = self.pii.scanning();
        self.pii.cancel();
        if self.pii.mapping.popup_revision != Some(self.editor.read(cx).revision()) {
            self.pii.dismiss_popup();
            self.pii.mapping.invalidate_source_edit(cx);
            self.editor
                .update(cx, |e, cx| e.set_active_annotation(None, cx));
        }
        if was_scanning {
            self.pii.error = Some(text::SCAN_CANCELLED.into());
        }
        self.schedule_pii_discovery(cx);
        self.schedule_edit_scan(cx);
    }
    /// Names may still be found, or a write of them is due: a Copy for AI
    /// asked now waits for them.
    pub(crate) fn finding_names(&self) -> bool {
        self.pii.finding_names() || self.save_scheduled()
    }

    /// Domain changes schedule spellcheck and reach the Project. Derived review data
    /// needs no bump here: it follows `Review::revision`.
    pub(crate) fn review_changed(&mut self, cx: &mut Context<Self>) {
        self.refresh_review_exclusions(cx);
        self.mapping_changed(cx);
    }
    pub(super) fn refresh_review_exclusions(&mut self, cx: &mut Context<Self>) {
        self.sync_annotations(cx);
        self.schedule_spellcheck(false, cx);
    }

    pub(crate) fn pseudonymize(
        &mut self,
        _: &Pseudonymize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start_pii_scan(cx);
        // Asked for by key, menu or palette: the keys go where the names
        // come, once, so a scan never takes them from the text later.
        if self.replacements_open() {
            self.go_to_names(window, cx);
        }
    }
    /// The toolbar scans once, then shows or hides the existing review.
    /// What this document shows, for a crash report: words and numbers only,
    /// never its text or name.
    pub(crate) fn crash_state(&self, cx: &App) -> String {
        let kind = if self.lifecycle.source_only() {
            text::SOURCE_ONLY
        } else if self.preview.pdf().is_some() {
            text::PDF
        } else if self.preview.source().is_some() {
            text::CONVERTED
        } else {
            text::MARKDOWN
        };
        let mut parts = vec![text::crash_kind(
            kind,
            self.editor.read(cx).text().len(),
            (self.zoom * 100.).round() as i32,
        )];
        if self.preview.visible() {
            parts.push(text::SOURCE_SHOWN.into());
        }
        if self.pii.mapping.open {
            parts.push(
                match self.inspector {
                    crate::document::Inspector::Review => text::REVIEW_TAB,
                    crate::document::Inspector::Share => text::SHARE_TAB,
                    crate::document::Inspector::Notes => text::NOTES_TAB,
                }
                .into(),
            );
            parts.push(text::crash_counts(
                self.pii.review.remaining(),
                self.pii.review.applied().len(),
            ));
        }
        if self.pii.popup.is_some() {
            parts.push(text::POPUP_OPEN.into());
        }
        if self.compare.is_some() {
            parts.push(text::BEFORE_AFTER_VIEW.into());
        }
        if self.search.open() {
            parts.push(text::FIND_OPEN.into());
        }
        parts.join(", ")
    }
    /// Whether the replacements panel is open.
    /// Pseudonymize's click, and an AI notification's (Milestone 2 item
    /// 9): scan once, unless a scan runs, and open the Review panel; it
    /// never closes it.
    pub(crate) fn open_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let review = &self.pii.review();
        let fresh = !self.pii.reviewing()
            && !self.pii.scanning()
            && review.variants().is_empty()
            && review.applied().is_empty();
        if fresh {
            self.start_pii_scan(cx);
        }
        // A scan is reviewed in Review, not beside Notes.
        if self.inspector == crate::document::Inspector::Notes {
            self.inspector = crate::document::Inspector::Review;
        }
        self.set_panel_aside(false);
        if !self.replacements_open() {
            self.toggle_replacements_panel(window, cx);
        }
    }
    pub(crate) fn replacements_open(&self) -> bool {
        self.pii.mapping.open
    }
    /// The replacements panel's focus group, an F6 region.
    pub(crate) fn replacements_focus(&self) -> FocusHandle {
        self.pii.mapping.focus.clone()
    }
    /// Download the selected model, then scan this document once if it is
    /// still the same document. Settings stays closed.
    pub(super) fn setup_pii_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !mdoc_detect::SUPPORTED {
            return;
        }
        let config = match self.preferences.borrow().snapshot() {
            Ok(p) => p.pseudonymization,
            Err(e) => {
                self.pii.error = Some(e.to_string());
                cx.notify();
                return;
            }
        };
        let model = settings::Model::Pii(config.model);
        self.pii.error = None;
        let started = self.model_panel.update(cx, |panel, cx| {
            panel.setup(model, false, cx);
            panel.working == Some(model)
        });
        if !started {
            self.pii.error = Some(text::ANOTHER_MODEL_JOB.into());
            cx.notify();
            return;
        }
        self.watch_pii_setup(model, window, cx);
        cx.notify();
    }
    /// Scan once when `model`'s setup succeeds, only for the same document.
    pub(super) fn watch_pii_setup(
        &mut self,
        model: settings::Model,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let identity = self.session.generation;
        self.pii.setup_subscription = Some(cx.subscribe_in(
            &self.model_panel.clone(),
            window,
            move |this, _, event, _, cx| {
                let crate::settings::Event::Finished(finished, result) = event else {
                    return;
                };
                if *finished != model {
                    return;
                }
                this.pii.setup_subscription = None;
                match result {
                    Ok(_) if this.pii.setup && this.session.generation == identity => {
                        this.pii.setup = false;
                        this.start_pii_scan(cx);
                    }
                    Ok(_) => {}
                    Err(e) => this.pii.error = Some(e.clone()),
                }
                cx.notify();
            },
        ));
    }

    pub(crate) fn activate_annotation(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let review = &self.pii.review;
        let available = if id & KEPT_ID != 0 {
            self.pii.reviewing && self.kept_selection((id & !KEPT_ID) as usize).is_some()
        } else if id & APPLIED_ID != 0 {
            review.applied_occurrence(id & !APPLIED_ID).is_some()
        } else {
            self.pii.reviewing && review.candidate(id).is_some()
        };
        if !available {
            return;
        }
        self.sync_replacement_annotation(id, cx);
        // Editor selections use the popup; the panel row follows.
        self.pii.mapping.panel_selected = false;
        self.pii.mapping.cursor = Some(mapping::PanelCursor::Mention(id));
        if !std::mem::take(&mut self.pii.manual_activation) {
            self.pii.mapping.request_cue(false, false);
        }
        self.pii.error = None;
        self.pii.show_popup(Popup::Selection, window.focused(cx));
        self.pii
            .popup_scroll
            .set_offset(gpui::point(px(0.), px(0.)));
        self.remember_active_replacement(cx);
        window.focus(&self.pii.focus, cx);
        // Room for the whole card beside its name.
        if let Some(name) = self.active_replacement_range() {
            self.reveal_identity_mention(id, name.start, window, cx);
        }
        cx.notify();
    }
    /// Show the document's earliest pending proposal, as a shelf click on a
    /// document that is not ready does. Returns whether there
    /// was one.
    /// Every name still to decide is an uncertain mention (#1880): Apply
    /// leaves those, so only their cards move the review on.
    pub(crate) fn only_uncertain_left(&self) -> bool {
        let left = self.pii.review.remaining();
        left > 0 && left == self.pii.review.uncertain_mentions().len()
    }
    /// Settle an uncertain mention from its card: the known person's
    /// (`same`), pinned to them, or a person of its own, its full name
    /// marked. One undo step either way; the card then shows the name it
    /// became.
    pub(in crate::review) fn settle_uncertain(
        &mut self,
        mention: mdoc_pii::UncertainMention,
        same: bool,
        drawn: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let source = self.editor.read(cx).text().to_owned();
        // A card drawn before an edit (even one that keeps every range,
        // "Daniel" to "Donald") or another choice settles nothing, and
        // takes no undo step.
        if self.editor.read(cx).revision() != drawn
            || !self.pii.review.uncertain_mentions().contains(&mention)
        {
            self.pii.mapping.field_error = Some(text::NO_LONGER_IN_DOUBT.into());
            cx.notify();
            return;
        }
        // Either way the whole full name is decided, so no part of it
        // ("Daniel") stays as written: a person of its own, or joined to
        // the known one.
        // The known person's other places stay theirs: marking the other
        // full name makes a shared form ("Ms Bennett") ambiguous, and
        // discovery would move it to a person of its own.
        // Another open question ("Clara Bennett") is not theirs to keep:
        // it stays a question of its own.
        let review = &self.pii.review;
        let open: Vec<_> = (review.uncertain_mentions().into_iter())
            .map(|m| m.range)
            .collect();
        let theirs: Vec<_> = (review.candidates().iter())
            .filter(|c| c.range != mention.range && !open.contains(&c.range))
            .filter(|c| review.occurrence_identity(c.variant, &c.range) == Some(mention.identity))
            .map(|c| c.range.clone())
            .collect();
        let settled = self.checkpoint_review_at(cx, |review, at| {
            let variant = review.separate_uncertain(&source, &mention)?;
            if same {
                // The whole new person joins the known one, with any form
                // its mark took over ("Ms Bennett" before Apply).
                let separate = (review.variant_identity(variant))
                    .ok_or_else(|| text::NO_LONGER_IN_DOUBT.to_string())?;
                if separate != mention.identity {
                    review.merge_identity(separate, mention.identity)?;
                }
            }
            for range in theirs {
                let moved = (review.candidates().iter()).any(|c| {
                    c.range == range
                        && review.occurrence_identity(c.variant, &c.range) != Some(mention.identity)
                });
                if moved {
                    review.commit_assignment(at, range, mention.identity);
                }
            }
            Ok::<_, String>(variant)
        });
        match settled {
            None => return,
            Some(Err(error)) => {
                self.pii.mapping.field_error = Some(error);
                cx.notify();
                return;
            }
            Some(Ok(_)) => {}
        }
        self.pii.review.refresh(&source);
        self.pii.mapping.field_error = None;
        self.pii.dismiss_popup();
        self.review_changed(cx);
        self.open_card_at(mention.name.start, window, cx);
    }
    pub(crate) fn select_first_proposal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(start) = self
            .pii
            .review
            .candidates()
            .iter()
            .map(|candidate| candidate.range.start)
            .min()
        else {
            return false;
        };
        self.pii.reviewing = true;
        self.editor
            .update(cx, |editor, cx| editor.set_cursor(start, cx));
        self.step_pii_highlight(false, true, window, cx);
        true
    }
    pub(crate) fn step_pii_highlight(
        &mut self,
        backwards: bool,
        at_caret: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // From the name an open card shows, wherever in it the caret is.
        let cursor = (matches!(self.pii.popup, Some(Popup::Selection)))
            .then(|| self.active_replacement_range())
            .flatten()
            .map_or_else(|| self.editor.read(cx).cursor(), |name| name.start);
        let mut mentions: Vec<_> = self
            .pii
            .review
            .candidates()
            .iter()
            .map(|o| (o.id, o.range.clone()))
            .collect();
        mentions.extend(
            self.pii
                .review
                .applied()
                .iter()
                .map(|o| (APPLIED_ID | o.id, o.range.clone())),
        );
        mentions.sort_by_key(|(_, range)| range.start);
        let choice = if at_caret {
            mentions
                .iter()
                .find(|(_, range)| range.start <= cursor && cursor < range.end)
        } else if backwards {
            mentions
                .iter()
                .rev()
                .find(|(_, range)| range.start < cursor)
                .or(mentions.last())
        } else {
            mentions
                .iter()
                .find(|(_, range)| range.start > cursor)
                .or(mentions.first())
        };
        if let Some((id, range)) = choice {
            let (id, offset) = (*id, range.start);
            self.editor
                .update(cx, |editor, cx| editor.set_cursor(offset, cx));
            self.activate_annotation(id, window, cx);
        }
    }
    /// Pseudonymize has run in this tab, so manual additions are offered. A
    /// review opened without a finished scan counts too: where scanning is
    /// unavailable or failed, marking names by hand is the way in.
    pub(super) fn has_pii_review(&self) -> bool {
        let review = &self.pii.review;
        self.pii.reviewing
            || !self.pii.scans.is_empty()
            || !review.variants().is_empty()
            || !review.applied().is_empty()
    }
    /// The span a manual addition would replace for the editor selection.
    pub(super) fn manual_target(&self, cx: &App) -> Option<Result<Range<usize>, String>> {
        let editor = self.editor.read(cx);
        let selection = editor.selection();
        (!selection.is_empty()
            && self.has_pii_review()
            && !self.pii.scanning()
            && self.can_copy_markdown())
        .then(|| self.pii.review.manual_target(editor.text(), selection))
    }
    /// The category Replace gives `range`, and whether another can be
    /// picked: a proposed wording keeps its own (the popup corrects it),
    /// new wording takes a guess.
    pub(super) fn manual_category(&self, source: &str, range: Range<usize>) -> (Category, bool) {
        match self
            .pii
            .review
            .proposed_wording_category(&source[range.clone()])
        {
            Some(category) => (category, false),
            None => (mdoc_detect::guess_category(source, range), true),
        }
    }
    /// Offer "Replace · Person ▾" beside the settled editor selection.
    pub(crate) fn sync_selection_action(&mut self, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        // The editor hides the pill while the popup holds focus.
        let target = (!editor.is_selecting())
            .then(|| self.manual_target(cx))
            .flatten();
        let selection = editor.selection();
        let (category, pickable) = match &target {
            Some(Ok(range)) => {
                let (category, pickable) = self.manual_category(editor.text(), range.clone());
                (Some(category), pickable)
            }
            _ => (None, false),
        };
        // The menu belongs to the selection it opened for.
        if !pickable || self.pii.selection_menu.as_ref() != Some(&selection) {
            self.pii.selection_menu = None;
        }
        let theme = self.theme.get();
        let open = self.pii.selection_menu.is_some();
        let action = target.map(|target| mdoc_editor::SelectionAction {
            range: selection,
            label: text::REPLACE.into(),
            menu_label: text::REPLACE_WITH_ALIAS.into(),
            shortcut: if cfg!(target_os = "macos") {
                "⌘⌥P"
            } else {
                "Ctrl+Alt+P"
            }
            .into(),
            disabled: target.err().map(Into::into),
            accent: category.map_or(theme.proposed(), |c| theme.category(c)),
            choice: category
                .filter(|_| pickable)
                .map(|category| mdoc_editor::SelectionChoice {
                    label: category.label().into(),
                    accent: theme.category(category),
                    open,
                }),
        });
        self.editor
            .update(cx, |editor, cx| editor.set_selection_action(action, cx));
    }
    /// Turn the editor selection into proposed replacements of every exact
    /// repeat, with a guessed category, and open the popup on it.
    pub(crate) fn add_pii_candidate(
        &mut self,
        _: &PiiAddCandidate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.add_manual_candidate(None, window, cx);
    }
    /// Add the editor selection in `picked`, or the guessed category, and
    /// open the popup on it as one undo step. A proposed wording
    /// keeps its own category, so only new wording takes a pick.
    pub(crate) fn add_manual_candidate(
        &mut self,
        picked: Option<Category>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let _ = self.mark_selection(picked, Spread::Repeats, window, cx);
    }
    /// [`Self::add_manual_candidate`], spreading as `spread` says, in one
    /// undo step. Whether it marked.
    pub(super) fn mark_selection(
        &mut self,
        picked: Option<Category>,
        spread: Spread,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Other places are in the text as shown; the selection moves with it.
        let followed = match spread {
            Spread::All(_) => self.follow_stored_in_place(cx),
            Spread::Only | Spread::Repeats => self.follow_stored(cx),
        };
        if !followed {
            return false;
        }
        let Some(Ok(range)) = self.manual_target(cx) else {
            return false;
        };
        self.pii.selection_menu = None;
        let source = self.editor.read(cx).text().to_owned();
        let guess = mdoc_detect::guess_category(&source, range.clone());
        let (_, pickable) = self.manual_category(&source, range.clone());
        let picked = picked.filter(|_| pickable);
        let category = picked.unwrap_or(guess);
        let before = self.editor.read(cx).history_id();
        let overlaps = |a: &Range<usize>, b: &Range<usize>| a.start < b.end && b.start < a.end;
        // The proposals outside the place, each where it stands and whose
        // it is.
        let outside = |review: &mdoc_pii::Review| {
            let mut found: Vec<_> = (review.candidates().iter())
                .filter(|c| !overlaps(&c.range, &range))
                .map(|c| {
                    let identity = review.occurrence_identity(c.variant, &c.range);
                    (c.range.start, c.range.end, identity)
                })
                .collect();
            found.sort_unstable();
            found
        };
        let was = outside(&self.pii.review);
        let in_project = self.project.link().is_some();
        let Some(marked) = self.checkpoint_review(cx, |review| {
            let id = review.add_manual(&source, range.clone(), category)?;
            match &spread {
                // A Project has no Keep (#1429): what this mark newly
                // proposed elsewhere stays proposed, for review.
                Spread::Repeats => {}
                Spread::Only if in_project => {}
                Spread::Only => {
                    // What this mark newly proposed elsewhere, its name's
                    // other forms included, stays as written; proposals
                    // there before stay as they were.
                    let others: Vec<_> = (review.candidates().iter())
                        .filter(|c| {
                            !overlaps(&c.range, &range)
                                && !was.iter().any(|&(start, end, _)| c.range == (start..end))
                        })
                        .map(|c| (c.variant, c.range.clone()))
                        .collect();
                    review.keep_mentions(others);
                }
                Spread::All(places) => {
                    // Each spelling its repeats don't reach yet.
                    for place in places {
                        let held = (review.candidates().iter()).any(|c| c.range == *place);
                        if !held && !overlaps(place, &range) {
                            review.add_manual(&source, place.clone(), category)?;
                        }
                    }
                }
            }
            Ok(id)
        }) else {
            return false;
        };
        // Marking this place alone changed a proposal elsewhere: a kept
        // mention holds what is inside it (#1277), so a name this one
        // supersedes there can't stay proposed as it was. Taken back
        // whole, so the review is as it was.
        if matches!(spread, Spread::Only) && marked.is_ok() && outside(&self.pii.review) != was {
            self.editor
                .update(cx, |editor, cx| editor.undo_step(window, cx));
            // Past the Undo, a step of its own, so no Redo brings the mark
            // back; as a refused mark leaves one.
            cx.defer_in(window, |this, _, cx| {
                this.checkpoint_review(cx, |_| ());
            });
            self.pii.error = Some(text::SOURCE_ONLY_REFUSED.into());
            if !self.pii.mapping.open {
                self.pii.mapping.open_panel(window.focused(cx));
            }
            cx.notify();
            return false;
        }
        // The selection is valid, so only its names refuse the mark: the
        // review is as it was, and the refusal shows (#1645, item 9).
        let id = match marked {
            Ok(id) => id,
            Err(refused) => {
                self.pii.error = Some(refused);
                // The Review panel says why, so it opens (#1671's review,
                // finding 4).
                if !self.pii.mapping.open {
                    self.pii.mapping.open_panel(window.focused(cx));
                }
                self.review_changed(cx);
                cx.notify();
                return false;
            }
        };
        let original = source[range.clone()].into();
        self.record_decision(
            before,
            mdoc_pii::decisions::Decision::Add { original, category },
            cx,
        );
        self.pii.reviewing = true;
        if !self.pii.mapping.open {
            self.pii.mapping.open_panel(window.focused(cx));
        }
        let history = self.editor.read(cx).history_id();
        self.pii
            .mapping
            .record_added(source[range.clone()].into(), history);
        self.flash_notice(cx);
        self.pii.error = None;
        self.review_changed(cx);
        self.editor
            .update(cx, |editor, cx| editor.set_cursor(range.start, cx));
        if let Some(annotation) = self.pii.review.annotation_id(id, &range) {
            self.pii.manual_activation = true;
            self.activate_annotation(annotation, window, cx);
            self.pii.manual_activation = false;
            self.pii.enter_applies = self.pii.popup.is_some();
            // A fallback guess also cues the category chip; a pick does not.
            self.pii.mapping.request_cue(
                true,
                picked.is_none() && matches!(category, Category::Person | Category::Other),
            );
        }
        self.sync_selection_action(cx);
        cx.notify();
        true
    }
    pub(crate) fn apply_all_pii(
        &mut self,
        _: &PiiApplyAll,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pii.reviewing && self.only_uncertain_left() {
            // Nothing Apply may replace: the doubt left is the user's to
            // settle, in its card (#1891 item 7).
            self.review_first_pending(window, cx);
            return;
        }
        if self.pii.reviewing && self.pii.review.remaining() > 0 {
            self.apply_replacements(cx);
            // Inspector: next comes sharing.
            if self.pii.review.remaining() == 0 && self.has_applied_aliases() {
                // Share unmounts Review's fields. Neither current focus nor a
                // closing popup's return target may stay on those controls.
                let panel = &self.pii.mapping.focus;
                if self
                    .pii
                    .popup_previous
                    .as_ref()
                    .is_some_and(|previous| panel.contains(previous, window))
                {
                    self.pii.popup_previous = Some(panel.clone());
                }
                if panel.contains_focused(window, cx) {
                    window.focus(panel, cx);
                }
                self.inspector = crate::document::Inspector::Share;
            }
        }
        // Nothing is left to review, so the popup closes; nor is a card
        // decided in For AI, which is read-only: its note leads to Text.
        if self.pii.reviewing
            && self.pii.popup.is_some()
            && (self.pii.review.remaining() == 0 || self.pii.for_ai)
        {
            self.close_pii_popup(&PiiClosePopup, window, cx);
        }
    }
    /// The review is settled for the companion's Replace all (Milestone 2
    /// item 16): loaded, no scan or name finding running that may still
    /// add proposals.
    pub(crate) fn review_settled(&self) -> bool {
        self.lifecycle.ready() && !self.pii.scanning() && !self.pii.finding_names()
    }

    /// The companion's Replace all: this review's own Replace all, run as
    /// its button runs it, when it would replace every pending proposal
    /// and nothing else. `false`, with nothing changed, when only this
    /// window can go on: nothing is pending, a scan runs, or an alias the
    /// popup shows is not confirmed yet.
    pub(crate) fn replace_all_from_companion(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.pii.reviewing
            || self.pii.review.remaining() == 0
            || !self.review_settled()
            || !self.can_copy_markdown()
            || self.alias_draft_changed(cx)
        {
            return false;
        }
        self.apply_all_pii(&PiiApplyAll, window, cx);
        true
    }
    /// Record a metadata-only review change as its own undo step. The checkpoint
    /// commits first so Keep exclusions join the new step's journal entry.
    pub(super) fn checkpoint_review<R>(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Review) -> R,
    ) -> Option<R> {
        self.checkpoint_review_at(cx, |review, _| change(review))
    }
    /// [`Self::checkpoint_review`], handing the change its undo step's
    /// history id, for a pin made there.
    pub(super) fn checkpoint_review_at<R>(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Review, u64) -> R,
    ) -> Option<R> {
        let old = self.pii.review.identity_snapshot();
        let before = self.editor.read(cx).history_id();
        let revision = self.editor.read(cx).revision();
        if !self
            .editor
            .update(cx, |e, cx| e.checkpoint_metadata(revision, cx))
        {
            return None;
        }
        let tx = self.editor.read(cx).last_transaction().cloned().unwrap();
        self.pii_transaction(&tx, cx);
        let at = self.editor.read(cx).history_id();
        let result = change(&mut self.pii.review, at);
        let after = self.editor.read(cx).history_id();
        self.pii.review.commit_identity_snapshot(before, after, old);
        Some(result)
    }
    /// Commit planned replacements as one undo step, or a metadata checkpoint when
    /// there are none. `policy_before` is the identity policy preceding staged
    /// mapping changes; Undo returns to it. Returns the new history id.
    pub(super) fn commit_plans(
        &mut self,
        revision: u64,
        plans: &[ReplacementPlan],
        policy_before: Option<IdentitySnapshot>,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        let before = self.editor.read(cx).history_id();
        let review = &mut self.pii.review;
        // Staged without asking the door again: it did the action once,
        // and keeps it (#1632's review, round 2, finding 2).
        let staged = policy_before.as_ref().map(|old| {
            let next = review.identity_snapshot();
            review.stage_identity_snapshot(old.clone());
            next
        });
        let added = review.prepare_replacements(plans);
        let flash: std::collections::HashSet<_> = added.iter().map(|a| APPLIED_ID | a.id).collect();
        let edits: Vec<_> = plans
            .iter()
            .map(|p| (p.range.clone(), p.after.to_string()))
            .collect();
        let source = self.editor.read(cx).text().to_owned();
        let committed = self.editor.update(cx, |e, cx| {
            if edits.is_empty() {
                e.checkpoint_metadata(revision, cx)
            } else {
                e.replace_ranges(revision, &edits, cx)
            }
        });
        if !committed {
            // Not committed: the door takes the action back.
            if let (Some(old), Some(next)) = (policy_before, staged) {
                self.pii.review.stage_identity_snapshot(next);
                self.pii.review.restore_identity_snapshot(old);
            }
            return None;
        }
        let transaction = self.editor.read(cx).last_transaction().cloned().unwrap();
        self.pii_transaction(&transaction, cx);
        let after = self.editor.read(cx).history_id();
        let review = &mut self.pii.review;
        if let (Some(old), Some(next)) = (policy_before, staged) {
            review.stage_identity_snapshot(next);
            review.commit_identity_snapshot(before, after, old);
        }
        review.commit_replacements(after, added);
        self.flash_applied(flash, cx);
        self.roll_replaced(&edits, &source, cx);
        Some(after)
    }

    pub(crate) fn pii_transaction(
        &mut self,
        transaction: &mdoc_editor::EditorTransaction,
        cx: &mut Context<Self>,
    ) {
        let path = self.editor.read(cx).history_path();
        // An Undo travels to a state its Redo reaches back from: a known
        // wording whose mark it took back is a proposal again (#1955,
        // decision 11).
        let undone = (transaction.changes.iter()).any(|change| {
            change.edits.is_empty() && path.steps_to(change.before).is_some_and(|steps| steps > 0)
        });
        let marks = undone.then(|| self.pii.review.marks());
        // Before the review follows the travel: the occurrences of names
        // forgotten since that it takes back are replaced again (#1698).
        let travel = (transaction.changes.iter()).any(|change| change.edits.is_empty());
        let forgotten = travel.then(|| self.pii.review.forgotten());
        self.pii
            .review
            .on_transaction(transaction, self.editor.read(cx).text());
        self.pii.decisions.follow(&path);
        if transaction
            .changes
            .iter()
            .any(|change| change.edits.is_empty())
        {
            // Text history travel leaves proposals awaiting discovery. The
            // open popup needs them now to follow its restored occurrence
            // before Changed treats it as a stale source-edit popup (#178).
            if self.pii.popup.is_some() {
                self.pii.review.refresh(self.editor.read(cx).text());
            }
            self.sync_identity_selection_after_history(cx);
        }
        if let Some(marks) = marks {
            let text = self.editor.read(cx).text().to_owned();
            self.pii.review.propose_taken_back(&text, marks);
        }
        self.sync_annotations(cx);
        // The text a travel brings back shows its names as the table does
        // now: rendered outside Undo (names-saved.md).
        if let Some(forgotten) = forgotten {
            self.render_after_travel(forgotten, cx);
        }
        // Text changes emit Changed next and get its one debounced request.
        if transaction.changes.iter().all(|change| {
            change.edits.is_empty()
                || change
                    .edits
                    .iter()
                    .all(|edit| edit.range.is_empty() && edit.new_len == 0)
        }) {
            self.schedule_spellcheck(false, cx);
            self.mapping_changed(cx);
        }
        cx.notify();
    }
    /// A popup closed by an edit (an undo, a scan, Apply elsewhere) would
    /// leave focus on its unrendered card, where shortcuts reach nothing.
    /// Focus returns as Escape returns it (#79). Called while rendering.
    pub(crate) fn release_closed_popup_focus(&mut self, window: &mut Window, cx: &mut App) {
        if self.pii.popup.is_some()
            || !(self.pii.focus.is_focused(window) || self.pii.focus.contains_focused(window, cx))
        {
            return;
        }
        match self.pii.popup_previous.take() {
            Some(focus) => window.focus(&focus, cx),
            None => window.focus(&self.editor.read(cx).focus_handle(cx), cx),
        }
    }
    pub(crate) fn close_pii_popup(
        &mut self,
        _: &PiiClosePopup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self.selected_entity();
        let previous = self.pii.close_popup();
        // The next popup starts on the whole entity again.
        self.pii.mapping.set_scope(mapping::Scope::Entity);
        self.editor
            .update(cx, |e, cx| e.set_active_annotation(None, cx));
        if let Some(focus) = previous {
            if focus == self.pii.mapping.focus {
                self.keep_names_row(name, cx);
            }
            window.focus(&focus, cx);
        } else {
            window.focus(&self.editor.read(cx).focus_handle(cx), cx);
        }
        cx.notify();
    }
}

/// How far a manual mark reaches (#1562).
pub(super) enum Spread {
    /// Its wording everywhere, spacing aside, as Replace marks it.
    Repeats,
    /// The selected place alone: what it would newly propose elsewhere is
    /// kept as written, and a mark that would change a proposal anywhere
    /// else is refused.
    Only,
    /// Its wording everywhere, and these places too, each in its own
    /// spelling ("Acme  Ltd." beside "Acme Ltd."), in the one step.
    All(Vec<Range<usize>>),
}
