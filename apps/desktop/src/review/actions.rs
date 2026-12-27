//! What the review does on a tab: its lifecycle with the document, the
//! model's setup, opening and stepping through mentions, adding a name by
//! hand, Apply all and committing replacements as one undo step.
use super::{
    PiiAddCandidate, PiiApplyAll, PiiClosePopup, Popup, Pseudonymize, mapping, shown::Kind, text,
};
use crate::document::DocumentView;
use crate::review::decision_log::Decision;
use gpui::{App, Context, FocusHandle, Focusable, Window, px};
use mdoc_pii::Category;
use mdoc_store::settings;
use std::ops::Range;

impl DocumentView {
    /// The review starts over: another text or document comes next
    /// ([`Self::put_text`], [`Self::put_record`]).
    pub(crate) fn reset_pii(&mut self, cx: &mut Context<Self>) {
        self.pii.cancel();
        self.pii.typed.clear();
        self.pii.dismiss_popup();
        self.pii.error = None;
        self.pii.mapping = mapping::MappingUi::new(self.theme.clone(), cx);
        self.pii.decisions.clear();
    }
    pub(crate) fn pii_edited(&mut self, cx: &mut Context<Self>) {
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
        self.schedule_edit_scan(cx);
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
                self.pii.shown.asked(),
                self.pii.shown.count(Kind::Replaced),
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
    /// An AI notification's click (Milestone 2 item 9): scan where a search
    /// is due, and open the panel; it never closes it.
    pub(crate) fn open_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search_due() {
            return self.find_names(window, cx);
        }
        if self.inspector == crate::document::Inspector::Notes {
            self.inspector = crate::document::Inspector::Review;
        }
        self.show_replacements_panel(window, cx);
    }
    /// The header's Find names: scan, unless a scan runs, and open Review,
    /// where the scan and what it finds show.
    pub(crate) fn find_names(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.pii.scanning() {
            self.start_pii_scan(cx);
        }
        self.inspector = crate::document::Inspector::Review;
        self.show_replacements_panel(window, cx);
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
        // Of somebody forgotten nothing is left to decide.
        let available = (self.pii.shown.place(id)).is_some_and(|place| {
            place.words.is_some() && (self.pii.reviewing || place.kind == Kind::Replaced)
        });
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
    pub(crate) fn select_first_proposal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(start) = (self.pii.shown.all(Kind::Asked).next()).map(|place| place.range.start)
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
        let mentions: Vec<_> = (self.pii.shown.places.iter())
            .filter(|place| place.kind != Kind::Kept && place.words.is_some())
            .map(|place| (place.id, place.range.clone()))
            .collect();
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
        self.pii.reviewing || self.pii.open.was_scanned() || !self.pii.shown.is_empty()
    }
    /// The span a manual addition would replace for the editor selection.
    pub(super) fn manual_target(&self, cx: &App) -> Option<Result<Range<usize>, String>> {
        let editor = self.editor.read(cx);
        let selection = editor.selection();
        (!selection.is_empty()
            && self.has_pii_review()
            && !self.pii.scanning()
            && self.can_copy_markdown())
        .then(|| self.words_to_mark(selection, cx))
    }
    /// The words that a mark of `selection` takes. The editor may be a key
    /// ahead of the document.
    pub(super) fn words_to_mark(
        &self,
        selection: Range<usize>,
        cx: &App,
    ) -> Result<Range<usize>, String> {
        if self.pii.open.text() != self.editor.read(cx).text() {
            return Err(crate::i18n::t(text::DOCUMENT_CHANGED_TRY_AGAIN).into());
        }
        self.pii.open.words_to_mark(selection)
    }
    /// The category Replace gives `range`, and whether another can be
    /// picked: a proposed wording keeps its own (the popup corrects it),
    /// new wording takes a guess.
    pub(super) fn manual_category(&self, source: &str, range: Range<usize>) -> (Category, bool) {
        match (self.pii.shown.all(Kind::Asked)).find(|place| place.range == range) {
            Some(place) => (place.category, false),
            None => (self.pii.open.guess_category(source, range), true),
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
        let Some(Ok(range)) = self.manual_target(cx) else {
            return false;
        };
        self.pii.selection_menu = None;
        let source = self.editor.read(cx).text().to_owned();
        let (category, pickable) = self.manual_category(&source, range.clone());
        let category = picked.filter(|_| pickable).unwrap_or(category);
        let in_project = self.project.link().is_some();
        let real = self.pii.open.real(&range);
        let did = self.act(cx, |open, vault| match &spread {
            Spread::Repeats => open.point(vault, range.clone(), category),
            // A Project has no Keep (#1429): what this mark newly asks about
            // elsewhere stays asked about.
            Spread::Only => {
                open.point_at(vault, std::slice::from_ref(&range), category, !in_project)
            }
            Spread::All(places) => {
                let mut all = vec![range.clone()];
                all.extend(places.iter().filter(|one| **one != range).cloned());
                open.point_at(vault, &all, category, false)
            }
        });
        if !self.pii.mapping.open {
            // The Review panel also says why a mark was refused.
            self.pii.mapping.open_panel(window.focused(cx));
        }
        let Some(did) = did else {
            cx.notify();
            return false;
        };
        let original: std::sync::Arc<str> = source[range].into();
        let decision = Decision::Add {
            original: original.clone(),
            category,
        };
        self.record_decision(did.before, decision, cx);
        self.pii.reviewing = true;
        let history = self.editor.read(cx).history_id();
        self.pii.mapping.record_added(original, history);
        self.flash_notice(cx);
        self.sync_annotations(cx);
        let range = self.pii.open.shown(&real);
        self.editor
            .update(cx, |editor, cx| editor.set_cursor(range.start, cx));
        let marked = (self.pii.shown.all(Kind::Asked)).find(|place| place.range == range);
        if let Some(annotation) = marked.map(|place| place.id) {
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
        if self.only_by_hand() {
            self.pii.reviewing = true;
            self.review_first_pending(window, cx);
        } else {
            self.replace_all(window, cx);
        }
    }
    /// Only what the user decides alone is left to review.
    pub(crate) fn only_by_hand(&self) -> bool {
        self.pii.shown.asked() > 0 && self.pii.shown.for_all().next().is_none()
    }
    /// Replace all, and what shows after it. Whether it was done.
    pub(in crate::review) fn replace_all(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut done = false;
        if self.pii.reviewing && self.pii.shown.asked() > 0 {
            done = self.apply_replacements(cx);
            // The inspector moves to Replies.
            if self.pii.shown.asked() == 0 && self.has_applied_aliases() {
                // Replies unmounts Review's fields. Neither current focus nor a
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
            && (self.pii.shown.asked() == 0 || self.pii.for_ai)
        {
            self.close_pii_popup(&PiiClosePopup, window, cx);
        }
        done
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
            || self.pii.shown.asked() == 0
            || !self.review_settled()
            || !self.can_copy_markdown()
            || self.alias_draft_changed(cx)
        {
            return false;
        }
        self.apply_all_pii(&PiiApplyAll, window, cx);
        true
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
        self.pii.mapping.set_scope(mapping::Scope::All);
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
    /// kept as written.
    Only,
    /// Its wording everywhere, and these places too, each in its own
    /// spelling ("Acme  Ltd." beside "Acme Ltd."), in the one step.
    All(Vec<Range<usize>>),
}
