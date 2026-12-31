//! What the Replacements panel does: opening Settings for its model,
//! drops on an identity or a new one, undo and redo, expanding and
//! collapsing identities, and renaming one from its row.
use super::{DropTarget, PanelDrag, PanelItem, PanelMenu};
use crate::document::DocumentView;
use crate::review::mapping::{PanelCursor, Scope};
use gpui::{Context, Focusable, Window};
use mdoc_pii::Category;
use mdoc_session::open::Choice;
use mdoc_store::settings;

impl DocumentView {
    pub(super) fn show_pii_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = self
            .preferences
            .borrow()
            .snapshot()
            .map(|p| p.pseudonymization.model)
            .unwrap_or_default();
        self.model_panel.update(cx, |panel, cx| {
            panel.show_section(settings::Model::Pii(model), window, cx)
        });
    }

    /// A panel drop leaves the popup as it was: a mapping change otherwise
    /// reopens it on the previously active mention.
    fn after_drop(&mut self, had_popup: bool, cx: &mut Context<Self>) {
        if !had_popup && self.pii.popup.is_some() {
            self.pii.dismiss_popup();
            self.editor
                .update(cx, |e, cx| e.set_active_annotation(None, cx));
        }
    }
    /// Drop a dragged row on a group: link one mention, or merge an entity.
    pub(in crate::review::mapping) fn drop_on_entity(
        &mut self,
        drag: &PanelDrag,
        target: u64,
        cx: &mut Context<Self>,
    ) {
        self.pii.mapping.dragging = None;
        self.pii.mapping.drop_target = None;
        self.pii.mapping.drag_in_panel = false;
        let had_popup = self.pii.popup.is_some();
        let from = match *drag {
            PanelDrag::Mention { at, .. } => Some(Choice {
                at,
                reach: Scope::This,
            }),
            PanelDrag::Entity { identity, .. } => self.all_of(identity),
        };
        if let Some(from) = from.filter(|_| drag.identity() != target) {
            self.merge_names(from, target, cx);
        }
        self.after_drop(had_popup, cx);
        cx.notify();
    }
    /// Whether what is dragged could be one with a name of `category`: a
    /// mention alone may be anybody's.
    pub(in crate::review::mapping) fn may_be_one(
        &self,
        drag: &PanelDrag,
        category: mdoc_pii::Category,
    ) -> bool {
        match drag {
            PanelDrag::Mention { .. } => true,
            PanelDrag::Entity { identity, .. } => {
                (self.pii.shown.name(*identity)).is_some_and(|name| name.category == category)
            }
        }
    }
    /// Drop a dragged mention on "New entity": separate it with a new alias.
    pub(in crate::review::mapping) fn drop_as_new_entity(
        &mut self,
        drag: &PanelDrag,
        cx: &mut Context<Self>,
    ) {
        self.pii.mapping.dragging = None;
        self.pii.mapping.drop_target = None;
        self.pii.mapping.drag_in_panel = false;
        let had_popup = self.pii.popup.is_some();
        if let PanelDrag::Mention { identity, at, .. } = *drag
            && self.places_to_keep(identity) > 1
        {
            let choice = Choice {
                at,
                reach: Scope::This,
            };
            self.split_off(choice, None, cx);
        }
        self.after_drop(had_popup, cx);
        cx.notify();
    }
    /// Track the row under a drag so it can show "Link to ALIAS".
    pub(in crate::review::mapping) fn drag_over_target(
        &mut self,
        target: DropTarget,
        cx: &mut Context<Self>,
    ) {
        if self.pii.mapping.drop_target != Some(target) {
            self.pii.mapping.drop_target = Some(target);
            cx.notify();
        }
    }

    /// Document undo/redo without leaving the panel.
    pub(in crate::review::mapping) fn undo_last_step(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor.update(cx, |e, cx| e.undo_step(window, cx));
    }
    pub(in crate::review::mapping) fn redo_last_step(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor.update(cx, |e, cx| e.redo_step(window, cx));
    }

    /// Reveal a mention from the panel and open its popup there:
    /// the panel's own scroll lands it in view, then the popup anchors to it.
    pub(in crate::review::mapping) fn open_from_panel(
        &mut self,
        annotation: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_text_for_card(window, cx);
        self.panel_select_mention(annotation, cx);
        self.activate_annotation(annotation, window, cx);
    }

    /// A card stands in the text: a comparison over it closes, the keys
    /// staying where they were for the card to give back.
    fn show_text_for_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.comparing_texts() {
            let from = window.focused(cx);
            self.close_compare(window, cx);
            if let Some(from) = from {
                window.focus(&from, cx);
            }
        }
    }

    /// Expand or collapse every identity the panel lists. A mention under
    /// the keyboard cursor hands it to its identity's row when collapsing.
    pub(crate) fn set_all_identities_expanded(&mut self, expand: bool, cx: &mut Context<Self>) {
        let entries = self.replacement_entries(cx);
        if expand {
            let ids = entries
                .iter()
                .filter(|(_, item)| matches!(item, PanelItem::Header))
                .map(|(row, _)| row.id);
            self.pii.mapping.expanded.extend(ids);
        } else {
            if let Some(PanelCursor::Mention(annotation)) = self.pii.mapping.cursor
                && let Some((row, _)) = entries
                    .iter()
                    .find(|(_, item)| item.mention() == Some(annotation))
            {
                self.pii.mapping.cursor = Some(PanelCursor::Header(row.id));
            }
            self.pii.mapping.expanded.clear();
        }
        cx.notify();
    }

    /// Expand or collapse one group; nothing is selected.
    pub(in crate::review::mapping) fn toggle_group(&mut self, id: u64, cx: &mut Context<Self>) {
        let expanded = &mut self.pii.mapping.expanded;
        if !expanded.remove(&id) {
            expanded.insert(id);
        }
        cx.notify();
    }

    pub(in crate::review::mapping) fn edit_header_alias(
        &mut self,
        id: u64,
        alias: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.pii.mapping.header_alias.clone();
        input.update(cx, |input, cx| input.set_value(alias.clone(), cx));
        self.pii.mapping.header_edit = Some((id, alias));
        window.focus(&input.read(cx).focus_handle(cx), cx);
        cx.notify();
    }

    /// Rename the whole entity from its header; a rejected alias keeps
    /// editing. Nothing typed renames nothing: the name may have another
    /// alias since the field opened.
    pub(in crate::review::mapping) fn commit_header_alias(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = self
            .pii
            .mapping
            .header_alias
            .read(cx)
            .value()
            .trim()
            .to_owned();
        let typed =
            (self.pii.mapping.header_edit.as_ref()).is_none_or(|(_, given)| *given != value);
        if typed
            && (self.pii.shown.name(id)).is_some_and(|name| name.alias != value)
            && let Some(choice) = self.all_of(id)
            && !self.rename_in(choice, &value, cx)
        {
            // The list says why under itself.
            self.pii.error = self.pii.mapping.field_error.take();
            cx.notify();
            return;
        }
        self.cancel_header_alias(window, cx);
    }

    pub(in crate::review::mapping) fn cancel_header_alias(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pii.mapping.header_edit = None;
        window.focus(&self.pii.mapping.focus, cx);
        cx.notify();
    }

    /// A right-click on an identity's row: open or close its category menu.
    pub(in crate::review::mapping) fn toggle_category_menu(
        &mut self,
        id: u64,
        current: Category,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        if self.pii.mapping.panel_menu == Some(PanelMenu::Category(id)) {
            self.close_panel_menu(window, cx);
            return;
        }
        if self.pii.scanning() {
            return;
        }
        // Its Not a name says how many places it changes.
        self.read_questions(cx);
        // A second right-click can switch rows without closing the popup
        // underneath. Remember its focused control only on the first open.
        let mapping = &mut self.pii.mapping;
        if !matches!(mapping.panel_menu, Some(PanelMenu::Category(_))) {
            mapping.category_menu.menu_return = window
                .focused(cx)
                .filter(|_| self.pii.focus.contains_focused(window, cx));
        }
        mapping.cursor = Some(PanelCursor::Header(id));
        mapping.panel_menu = Some(PanelMenu::Category(id));
        mapping.category_scroll = gpui::ScrollHandle::new();
        let row = self
            .pii
            .popup_control_focus(Self::panel_category_id(current), cx);
        window.focus(&row, cx);
        cx.notify();
    }

    /// A click on an identity's row: open it on its first mention, or fold it.
    pub(in crate::review::mapping) fn toggle_identity_row(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pii.mapping.cursor = Some(PanelCursor::Header(id));
        if self.pii.mapping.expanded.remove(&id) {
            self.pii.dismiss_popup();
            self.pii.mapping.panel_selected = false;
            window.focus(&self.pii.mapping.focus, cx);
            cx.notify();
            return;
        }
        self.pii.mapping.expanded.insert(id);
        let first = self.pii.shown.of_name(id).next().map(|place| place.id);
        match first {
            Some(annotation) => {
                self.open_from_panel(annotation, window, cx);
                self.pii.mapping.cursor = Some(PanelCursor::Header(id));
            }
            None => window.focus(&self.pii.mapping.focus, cx),
        }
        cx.notify();
    }

    /// A pick in an identity's category menu: close it and change the category.
    pub(in crate::review::mapping) fn pick_identity_category(
        &mut self,
        id: u64,
        category: Category,
        current: Category,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        if category == current {
            self.close_panel_menu(window, cx);
        } else {
            self.close_category_for_change(window, cx);
            if let Some(choice) = self.all_of(id) {
                self.set_category_in(choice, category, cx);
            }
        }
        cx.notify();
    }
}
