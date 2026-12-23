//! The Replacements panel's keys: moving and selecting in it, and the
//! decision keys it shares with the replacement popup.
use super::{DropTarget, PanelCursor, PanelDrag, PanelMenu, Scope, panel::PanelItem};
use crate::{
    document::DocumentView,
    review::{APPLIED_ID, KEPT_ID},
};
use gpui::{App, Context, Focusable, Window, prelude::*};

impl DocumentView {
    /// Select a mention from the panel: the editor scrolls to and outlines it,
    /// inline controls replace the popup.
    pub(in crate::review) fn panel_select_mention(
        &mut self,
        annotation: u64,
        cx: &mut Context<Self>,
    ) {
        let review = &self.pii.review;
        let start = if annotation & APPLIED_ID != 0 {
            review
                .applied_occurrence(annotation & !APPLIED_ID)
                .map(|a| a.range.start)
        } else {
            review.candidate(annotation).map(|c| c.range.start)
        };
        let Some(start) = start else {
            return;
        };
        self.pii.dismiss_popup();
        self.sync_replacement_annotation(annotation, cx);
        let mapping = &mut self.pii.mapping;
        mapping.panel_selected = true;
        mapping.cursor = Some(PanelCursor::Mention(annotation));
        self.editor
            .update(cx, |e, cx| e.set_active_annotation(Some(annotation), cx));
        self.reveal_replacement_offset(start, cx);
        self.remember_active_replacement(cx);
        self.sync_scope_outlines(cx);
        self.reveal_cursor_row(cx);
        cx.notify();
    }

    fn reveal_cursor_row(&self, cx: &App) {
        let Some(cursor) = self.pii.mapping.cursor else {
            return;
        };
        if let Some(index) = self
            .replacement_entries(cx)
            .iter()
            .position(|entry| Self::cursor_of(entry) == Some(cursor))
        {
            self.pii
                .mapping
                .list_scroll
                .scroll_to_item(index, gpui::ScrollStrategy::Nearest);
        }
    }

    pub(super) fn cursor_of((row, item): &super::panel::PanelEntry) -> Option<PanelCursor> {
        match item {
            PanelItem::Header => Some(PanelCursor::Header(row.id)),
            PanelItem::Mention(annotation, ..) => Some(PanelCursor::Mention(*annotation)),
            PanelItem::Category { .. }
            | PanelItem::KeepQuestion(_)
            | PanelItem::KeepAnswers(_)
            | PanelItem::Kept(..)
            | PanelItem::Doubt(..)
            | PanelItem::Hint(_) => None,
        }
    }

    /// Move the keyboard row; landing on a mention selects it (D15).
    fn move_cursor(
        &mut self,
        target: impl FnOnce(usize, usize) -> Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = self.names_rows(cx);
        if rows.is_empty() {
            return;
        }
        let current = self
            .pii
            .mapping
            .cursor
            .and_then(|c| rows.iter().position(|r| *r == c));
        let Some(next) = current.map_or(Some(0), |i| target(i, rows.len())) else {
            // Up from the first row returns to search.
            let search = self.pii.mapping.search.read(cx).focus_handle(cx);
            window.focus(&search, cx);
            cx.notify();
            return;
        };
        self.set_cursor(rows[next], cx);
    }

    /// The list's rows the keys can stand on.
    fn names_rows(&self, cx: &App) -> Vec<PanelCursor> {
        (self.replacement_entries(cx).iter())
            .filter_map(Self::cursor_of)
            .collect()
    }

    pub(super) fn cursor_place(&self, cx: &App) -> usize {
        let cursor = self.pii.mapping.cursor;
        (self.names_rows(cx).iter())
            .position(|row| Some(*row) == cursor)
            .unwrap_or(0)
    }

    /// A list that has the keys has them on a row it shows: a scan may still
    /// be finding the first, and a filter or a fold may hide the one they
    /// were on, which no key may then decide.
    pub(crate) fn land_in_names(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.withdraw_list_keep(window, cx);
        if !self.pii.mapping.focus.is_focused(window) {
            self.pii.mapping.landing = None;
            return;
        }
        let rows = self.names_rows(cx);
        let cursor = self.pii.mapping.cursor;
        if cursor.is_some_and(|row| rows.contains(&row)) {
            if self.pii.mapping.landing.take().is_some() {
                self.reveal_cursor_row(cx);
            }
            return;
        }
        self.pii.mapping.cursor = None;
        let Some(last) = rows.len().checked_sub(1) else {
            return;
        };
        let place = self.pii.mapping.landing.take();
        // A folded name's place hands the keys to the name.
        let name = (cursor.filter(|_| place.is_none()))
            .and(self.selected_entity())
            .map(PanelCursor::Header)
            .filter(|row| rows.contains(row));
        self.set_cursor(
            name.unwrap_or(rows[place.unwrap_or_default().min(last)]),
            cx,
        );
    }

    /// Esc in the panel: an open menu or a keyboard move ends first, then a
    /// search is cleared; else back to the text, the panel still open.
    pub(super) fn panel_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if self.close_panel_menu(window, cx) || self.close_list_keep(window, cx) {
            return;
        }
        let mapping = &mut self.pii.mapping;
        if mapping.key_moving {
            mapping.key_moving = false;
            mapping.dragging = None;
            mapping.drop_target = None;
            cx.notify();
            return;
        }
        let search = mapping.search.clone();
        if search.read(cx).focus_handle(cx).is_focused(window)
            && !search.read(cx).value().is_empty()
        {
            search.update(cx, |search, cx| search.set_value(String::new(), cx));
        } else {
            window.focus(&self.editor.read(cx).focus_handle(cx), cx);
        }
        cx.notify();
    }

    /// The card opened from the list closes: the keys return to its place's
    /// row, or its name's when that is folded.
    pub(in crate::review) fn keep_names_row(&mut self, name: Option<u64>, cx: &mut Context<Self>) {
        let rows = self.names_rows(cx);
        let mapping = &mut self.pii.mapping;
        if !mapping.cursor.is_some_and(|row| rows.contains(&row)) {
            mapping.cursor = name.map(PanelCursor::Header);
        }
        mapping.landing = Some(0);
    }

    fn set_cursor(&mut self, cursor: PanelCursor, cx: &mut Context<Self>) {
        match cursor {
            PanelCursor::Mention(annotation) => self.panel_select_mention(annotation, cx),
            PanelCursor::Header(_) => {
                self.pii.mapping.cursor = Some(cursor);
                self.reveal_cursor_row(cx);
                cx.notify();
            }
        }
    }

    /// Keep the active mention in `scope`, as one undo step; an applied one
    /// goes back to proposed. Shared by
    /// the panel and the popup (D12, D13).
    pub(in crate::review) fn decide(
        &mut self,
        scope: Scope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(annotation) = self.active_annotation() else {
            return false;
        };
        if annotation & KEPT_ID != 0 {
            return false;
        }
        let previous = self.pii.mapping.scope;
        self.pii.mapping.set_scope(scope);
        if annotation & APPLIED_ID != 0 {
            let (_, applied) = self.scoped_mentions();
            self.undo_replacements(applied.into_iter().collect(), cx);
        } else {
            self.keep_originals(window, cx);
        }
        // The key names its own scope; the segment keeps showing the chosen
        // one.
        self.pii.mapping.set_scope(previous);
        true
    }

    /// A Keep key in the card: a replaced name goes back to review as
    /// before; a proposal keeps through the card's question (#1432 review).
    fn popup_keep_key(&mut self, scope: Scope, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .active_annotation()
            .is_some_and(|a| a & APPLIED_ID != 0)
        {
            self.decide(scope, window, cx);
        } else {
            self.keep_asking(scope, window, cx);
        }
    }
    /// Close the popup's picker; a panel menu opened over it goes first (#92).
    pub(super) fn close_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        !self.close_panel_menu(window, cx) && {
            self.pii.mapping.close_pickers();
            true
        }
    }
    /// A mapping change can rebuild the card without its previous picker.
    pub(super) fn close_category_for_change(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pii.mapping.category_menu.menu_return.is_some() {
            self.pii.mapping.category_menu.menu_return = Some(self.pii.focus.clone());
        }
        self.close_panel_menu(window, cx);
    }

    /// Escape closes an open row or filter menu before anything else (#92).
    /// Return a category menu to the popup or list. An outside click
    /// that already focused another control keeps that focus.
    pub(super) fn close_panel_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(menu) = self.pii.mapping.panel_menu.take() else {
            return false;
        };
        if let PanelMenu::Category(_) = menu {
            let category = &mut self.pii.mapping.category_menu;
            let back = category
                .menu_return
                .take()
                .filter(|_| self.pii.popup.is_some());
            let unmounted = !category.menu_focus.is_rendered(window);
            if category.menu_focus.contains_focused(window, cx)
                || (unmounted
                    && window
                        .focused(cx)
                        .is_some_and(|focus| !focus.is_rendered(window)))
            {
                // A focus-only alias dropdown can disappear when we open.
                match &back {
                    Some(row) if row.is_rendered(window) => window.focus(row, cx),
                    Some(_) if self.pii.focus.is_rendered(window) => {
                        window.focus(&self.pii.focus, cx)
                    }
                    _ if self.pii.mapping.focus.is_rendered(window) => {
                        // A shorter list can lose both the anchor and the keyboard row.
                        if unmounted {
                            self.pii.mapping.landing.get_or_insert(0);
                        }
                        window.focus(&self.pii.mapping.focus, cx);
                    }
                    _ => window.focus(&self.editor.read(cx).focus_handle(cx), cx),
                }
            }
            cx.notify();
            return true;
        }
        let search = self.pii.mapping.search.read(cx).focus_handle(cx);
        let popup = &self.pii.focus;
        if !(search.is_focused(window)
            || self.pii.mapping.focus.is_focused(window)
            || popup.is_focused(window)
            || popup.contains_focused(window, cx))
        {
            window.focus(&self.pii.mapping.focus, cx);
        }
        cx.notify();
        true
    }
    /// A decision on the panel's keyboard row. The selection stays on the
    /// mention acted on; a kept mention leaves the list, so its group header
    /// takes the cursor.
    pub(super) fn panel_decide(
        &mut self,
        scope: Scope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = self.cursor_place(cx);
        let (identity, on_header) = match self.pii.mapping.cursor {
            Some(PanelCursor::Mention(annotation)) => {
                if self.active_annotation() != Some(annotation) {
                    self.panel_select_mention(annotation, cx);
                }
                let Some(identity) = self.selected_entity() else {
                    return;
                };
                (identity, false)
            }
            // A header takes only the whole-entity keys.
            Some(PanelCursor::Header(id)) if scope == Scope::Entity => {
                let Some((annotation, _)) = self.identity_occurrences(id).into_iter().next() else {
                    return;
                };
                self.panel_select_mention(annotation, cx);
                self.pii.mapping.cursor = Some(PanelCursor::Header(id));
                (id, true)
            }
            _ => return,
        };
        let before = self.identity_occurrences(identity);
        let Some(annotation) = self.active_annotation() else {
            return;
        };
        let index = before.iter().position(|(a, _)| *a == annotation);
        let kept = annotation & APPLIED_ID == 0;
        if !self.decide(scope, window, cx) {
            return;
        }
        // Keep hands focus to the editor for the popup; the panel keeps it.
        window.focus(&self.pii.mapping.focus, cx);
        let after = self.identity_occurrences(identity);
        // Only rows the panel's filter still shows can hold the cursor.
        let shown = self.names_rows(cx);
        match index.and_then(|i| after.get(i)) {
            // Apply and Undo leave the mention in place under a new id.
            Some((annotation, _))
                if !kept && !on_header && shown.contains(&PanelCursor::Mention(*annotation)) =>
            {
                self.panel_select_mention(*annotation, cx)
            }
            _ if !after.is_empty() && shown.contains(&PanelCursor::Header(identity)) => {
                self.pii.mapping.expanded.insert(identity);
                self.pii.mapping.cursor = Some(PanelCursor::Header(identity));
                self.pii.mapping.panel_selected = false;
                cx.notify();
            }
            _ => {
                self.pii.mapping.cursor = None;
                self.pii.mapping.landing = Some(place);
                self.pii.mapping.panel_selected = false;
                cx.notify();
            }
        }
    }

    /// Space (or ⌫ to only untick) on the keyboard row: an entity's or a
    /// mention's checkbox. The cursor stays on the row.
    fn panel_toggle(&mut self, keep_only: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.pii.mapping.landing = Some(self.cursor_place(cx));
        // First: the list's question takes the focus to its Cancel.
        window.focus(&self.pii.mapping.focus, cx);
        match self.pii.mapping.cursor {
            Some(PanelCursor::Header(id)) => {
                if !keep_only || self.entity_tick(id) != crate::ui::Check::Off {
                    if keep_only {
                        self.untick_asking(id, window, cx);
                    } else {
                        self.toggle_entity(id, window, cx);
                    }
                }
            }
            Some(PanelCursor::Mention(annotation)) => {
                let entity = self.selected_entity();
                self.toggle_mention(annotation, cx);
                if let Some(id) = entity {
                    self.pii.mapping.cursor = Some(PanelCursor::Header(id));
                    self.pii.mapping.panel_selected = false;
                }
            }
            None => {}
        }
        cx.notify();
    }

    /// The panel list's keyboard and the shared decision keys.
    pub(super) fn panel_actions(
        &self,
        panel: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        panel
            .on_action(
                cx.listener(|this, _: &crate::review::PanelDown, window, cx| {
                    this.move_cursor(|i, n| Some((i + 1).min(n - 1)), window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &crate::review::PanelUp, window, cx| {
                this.move_cursor(|i, _| i.checked_sub(1), window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &crate::review::PanelFirst, window, cx| {
                    this.move_cursor(|_, _| Some(0), window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::review::PanelLast, window, cx| {
                    this.move_cursor(|_, n| Some(n - 1), window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::review::PanelEnterList, window, cx| {
                    window.focus(&this.pii.mapping.focus, cx);
                    this.pii.mapping.landing = Some(0);
                    cx.notify();
                }),
            )
            .on_action(cx.listener(|this, _: &crate::review::PanelMoveUp, _, cx| {
                this.step_key_move(false, cx)
            }))
            .on_action(
                cx.listener(|this, _: &crate::review::PanelMoveDown, _, cx| {
                    this.step_key_move(true, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::review::PanelEscape, window, cx| {
                    this.panel_escape(window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::review::PanelToggle, window, cx| {
                    this.panel_toggle(false, window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::review::PanelKeep, window, cx| {
                    this.panel_toggle(true, window, cx)
                }),
            )
            // Enter opens the name's card, as a click on the row does; Esc
            // there comes back to the row.
            .on_action(
                cx.listener(|this, _: &crate::review::PanelOpen, window, cx| {
                    let cursor = this.pii.mapping.cursor;
                    let place = match cursor {
                        Some(PanelCursor::Header(id)) => {
                            // The place last shown, else the first.
                            let places = this.identity_occurrences(id);
                            let last = this.pii.mapping.remembered.get(&id);
                            (places.iter().find(|(_, range)| Some(&range.start) == last))
                                .or(places.first())
                                .map(|(annotation, _)| *annotation)
                        }
                        Some(PanelCursor::Mention(annotation)) => Some(annotation),
                        None => None,
                    };
                    if let Some(annotation) = place {
                        this.open_from_panel(annotation, window, cx);
                    } else if let Some(PanelCursor::Header(id)) = cursor
                        && let Some((range, _)) = this.kept_of(id).into_iter().next()
                    {
                        this.open_kept_row(range.start, window, cx);
                    }
                    this.pii.mapping.cursor = cursor;
                    cx.notify();
                }),
            )
            .on_action(cx.listener(|this, _: &crate::review::PanelExpand, _, cx| {
                if let Some(PanelCursor::Header(id)) = this.pii.mapping.cursor {
                    this.pii.mapping.expanded.insert(id);
                    cx.notify();
                }
            }))
            .on_action(
                cx.listener(|this, _: &crate::review::PanelCollapse, _, cx| {
                    let id = match this.pii.mapping.cursor {
                        Some(PanelCursor::Header(id)) => Some(id),
                        Some(PanelCursor::Mention(_)) => this.selected_entity(),
                        None => None,
                    };
                    if let Some(id) = id {
                        this.pii.mapping.expanded.remove(&id);
                        this.pii.mapping.cursor = Some(PanelCursor::Header(id));
                        this.pii.mapping.panel_selected = false;
                        cx.notify();
                    }
                }),
            )
    }

    /// The same decision keys in the popup, on its mention.
    pub(super) fn popup_decision_actions(
        &self,
        popup: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        popup
            // Enter applies in the shown scope and moves on.
            .on_action(
                cx.listener(|this, _: &crate::review::ApplyThis, window, cx| {
                    this.apply_and_advance(window, cx);
                    cx.stop_propagation();
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::review::KeepThis, window, cx| {
                    this.popup_keep_key(Scope::Mention, window, cx);
                    cx.stop_propagation();
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::review::KeepSame, window, cx| {
                    this.popup_keep_key(Scope::Wording, window, cx);
                    cx.stop_propagation();
                }),
            )
            .on_action(cx.listener(|this, _: &crate::review::KeepAll, window, cx| {
                this.popup_keep_key(Scope::Entity, window, cx);
                cx.stop_propagation();
            }))
            // Space toggles the bar's ☑ Replace, in the selected scope.
            .on_action(
                cx.listener(|this, _: &crate::review::PanelKeep, window, cx| {
                    // Space keeps through the same question as the button;
                    // on a kept name it reviews again.
                    if this.active_is_kept() {
                        this.toggle_replace(window, cx);
                    } else {
                        this.keep_asking(this.pii.mapping.scope, window, cx);
                    }
                    cx.stop_propagation();
                }),
            )
    }

    /// What a keyboard move of the current row carries: a mention, or the
    /// whole entity for a header.
    fn cursor_drag(&self, cx: &App) -> Option<PanelDrag> {
        match self.pii.mapping.cursor? {
            PanelCursor::Header(id) => {
                let original = self
                    .replacement_entries(cx)
                    .iter()
                    .find(|(row, _)| row.id == id)?
                    .0
                    .original
                    .clone();
                Some(PanelDrag::Entity {
                    identity: id,
                    original,
                })
            }
            PanelCursor::Mention(annotation) => {
                let review = &self.pii.review;
                let (identity, range, original) = if annotation & APPLIED_ID != 0 {
                    let a = review.applied_occurrence(annotation & !APPLIED_ID)?;
                    (a.step.identity, a.range.clone(), review.applied_wording(a))
                } else {
                    let c = review.candidate(annotation)?;
                    (
                        review.occurrence_identity(c.variant, &c.range)?,
                        c.range.clone(),
                        review.variant(c.variant)?.original.clone(),
                    )
                };
                Some(PanelDrag::Mention {
                    identity,
                    range,
                    original,
                })
            }
        }
    }

    /// ⌥↑/↓: start a keyboard move on the current row, or step its target
    /// through the groups, then "New alias" for a mention of a multi-mention
    /// entity. The ends stop rather than wrap.
    fn step_key_move(&mut self, down: bool, cx: &mut Context<Self>) {
        if !self.pii.mapping.key_moving {
            let Some(drag) = self.cursor_drag(cx) else {
                return;
            };
            let mapping = &mut self.pii.mapping;
            mapping.drop_target = Some(DropTarget::Entity(drag.identity()));
            mapping.dragging = Some(drag);
            mapping.key_moving = true;
        }
        let Some(drag) = self.pii.mapping.dragging.clone() else {
            return;
        };
        let entries = self.replacement_entries(cx);
        let mut targets: Vec<(DropTarget, Option<usize>)> = entries
            .iter()
            .enumerate()
            .filter(|(_, (_, item))| matches!(item, PanelItem::Header))
            .map(|(index, (row, _))| (DropTarget::Entity(row.id), Some(index)))
            .collect();
        if matches!(drag, PanelDrag::Mention { .. })
            && self.pii.review.identity_count(drag.identity()) > 1
        {
            targets.push((DropTarget::NewEntity, None));
        }
        let current = targets
            .iter()
            .position(|(t, _)| Some(*t) == self.pii.mapping.drop_target)
            .unwrap_or(0);
        let next = if down {
            (current + 1).min(targets.len() - 1)
        } else {
            current.saturating_sub(1)
        };
        let (target, index) = targets[next];
        self.pii.mapping.drop_target = Some(target);
        if let Some(index) = index {
            self.pii
                .mapping
                .list_scroll
                .scroll_to_item(index, gpui::ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    /// Releasing ⌥ drops the keyboard move like a mouse drop, as one step.
    pub(super) fn finish_key_move(&mut self, cx: &mut Context<Self>) {
        let mapping = &mut self.pii.mapping;
        mapping.key_moving = false;
        let (Some(drag), Some(target)) = (mapping.dragging.take(), mapping.drop_target.take())
        else {
            cx.notify();
            return;
        };
        match target {
            DropTarget::Entity(id) => self.drop_on_entity(&drag, id, cx),
            DropTarget::NewEntity => self.drop_as_new_entity(&drag, cx),
        }
    }

    /// Middle click: keep the original of `annotation` (⌘ same text, ⇧⌘ all;
    /// Undo when applied). From the panel it is a triage decision.
    pub(crate) fn middle_click_mention(
        &mut self,
        annotation: u64,
        modifiers: gpui::Modifiers,
        panel: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scope = match (modifiers.secondary(cx), modifiers.shift) {
            (true, true) => Scope::Entity,
            (true, false) => Scope::Wording,
            _ => Scope::Mention,
        };
        let at_once = annotation & APPLIED_ID != 0 || scope == Scope::Mention;
        if panel && at_once {
            self.panel_select_mention(annotation, cx);
            self.panel_decide(scope, window, cx);
        } else if at_once {
            self.pii.dismiss_popup();
            self.sync_replacement_annotation(annotation, cx);
            self.decide(scope, window, cx);
        } else {
            // A Keep beyond one place asks on the name's card first, as the
            // card's own Keep does (#1432 review).
            // From the list, a comparison over the text closes for the card.
            if panel {
                self.open_from_panel(annotation, window, cx);
            } else {
                self.activate_annotation(annotation, window, cx);
            }
            self.keep_asking(scope, window, cx);
            if self.pii.mapping.confirm_keep.is_none() {
                self.pii.dismiss_popup();
            }
        }
    }

    /// Over the list, a mouse wheel (line deltas) steps the keyboard row one
    /// notch at a time; trackpads (pixel deltas) scroll as usual.
    pub(super) fn wheel_steps(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.entity().downgrade();
        gpui::canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let weak = weak.clone();
                window.on_mouse_event(move |e: &gpui::ScrollEvent, phase, window, cx| {
                    if phase != gpui::DispatchPhase::Capture || !bounds.contains(&e.position) {
                        return;
                    }
                    let _ = weak.update(cx, |this, cx| {
                        let mapping = &this.pii.mapping;
                        if matches!(mapping.panel_menu, Some(PanelMenu::Category(_))) {
                            // Let the menu scroll. Outside it, dismiss before the
                            // virtual list can unmount the row that owns it.
                            if !mapping.category_scroll.bounds().contains(&e.position) {
                                this.close_panel_menu(window, cx);
                            }
                            return;
                        }
                        let gpui::ScrollDelta::Lines(delta) = e.delta else {
                            return;
                        };
                        if delta.y == 0. {
                            return;
                        }
                        cx.stop_propagation();
                        window.focus(&this.pii.mapping.focus, cx);
                        // Positive deltas scroll toward the top.
                        if delta.y > 0. {
                            this.move_cursor(|i, _| Some(i.saturating_sub(1)), window, cx);
                        } else {
                            this.move_cursor(|i, n| Some((i + 1).min(n - 1)), window, cx);
                        }
                    });
                });
            },
        )
        .absolute()
        .inset_0()
    }
}
