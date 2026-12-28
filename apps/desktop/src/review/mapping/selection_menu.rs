//! The selection pill's category menu: "Replace · Person ▾" adds the
//! selection in a picked category.
use crate::{document::DocumentView, review::PiiAddCandidateAs};
use gpui::{
    Anchor, AnyElement, Bounds, Context, Focusable, Pixels, SharedString, Window, point,
    prelude::*, px,
};
use mdoc_pii::Category;

const MENU_WIDTH: f32 = 240.;

/// Prefer opening below the category. If the full list fits neither above
/// nor below, try beside the pill before scrolling the longer side.
fn menu_placement(anchor: Bounds<Pixels>, window: &Window) -> (crate::ui::Placement, Pixels) {
    let viewport = window.viewport_size();
    let margin = px(8.);
    let gap = px(4.);
    let below = viewport.height - anchor.bottom() - gap - margin;
    let above = anchor.top() - gap - margin;
    // Estimate the full list only to choose a side. The available space
    // caps its actual height, including at larger interface sizes.
    let body = crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY);
    let row = body * 1.5 + px(10.);
    let height = row * Category::ALL.len() as f32 + px(35.); // padding and three dividers
    let fits_right = anchor.right() + px(MENU_WIDTH + 6.) + margin <= viewport.width;
    let (corner, position, room) = if above.max(below) < height && fits_right {
        (
            Anchor::TopLeft,
            point(anchor.right() + px(6.), anchor.center().y - height / 2.),
            viewport.height - margin * 2.,
        )
    } else if below < height && above > below {
        (
            Anchor::BottomLeft,
            // Leave the selected value to the left of the menu when possible.
            point(anchor.center().x, anchor.top() - gap),
            above,
        )
    } else {
        (
            Anchor::TopLeft,
            point(anchor.left(), anchor.bottom() + gap),
            below,
        )
    };
    (
        crate::ui::Placement {
            corner: Some(corner),
            position: Some(position),
            margin: Some(margin),
        },
        room,
    )
}

impl DocumentView {
    /// ⇧⌘⌥P, or the pill's ▾: open the category menu for the selection with
    /// focus on the category Replace would use; again closes it.
    pub(crate) fn add_pii_candidate_as(
        &mut self,
        _: &PiiAddCandidateAs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_selection_menu(window, cx);
    }
    pub(crate) fn toggle_selection_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_selection_menu(window, cx) {
            return;
        }
        let Some(Ok(range)) = self.manual_target(cx) else {
            return;
        };
        let editor = self.editor.read(cx);
        // A proposed wording keeps its category; the popup corrects it.
        let (guess, pickable) = self.manual_category(editor.text(), range);
        if !pickable {
            return;
        }
        let selection = editor.selection();
        self.close_menus(window, cx);
        self.pii.selection_menu = Some(selection);
        self.pii.selection_menu_scroll = gpui::ScrollHandle::new();
        let row = self.selection_menu_row(guess, cx);
        window.focus(&row, cx);
        self.sync_selection_action(cx);
        cx.notify();
    }
    /// Close the menu, handing focus back to the editor if the menu held it.
    pub(super) fn close_selection_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.pii.selection_menu.take().is_none() {
            return false;
        }
        if self.pii.selection_menu_focus.contains_focused(window, cx) {
            let editor = self.editor.read(cx).focus_handle(cx);
            window.focus(&editor, cx);
        }
        self.sync_selection_action(cx);
        cx.notify();
        true
    }
    fn selection_menu_row(&self, category: Category, cx: &gpui::App) -> gpui::FocusHandle {
        self.pii.popup_control_focus(selection_row_id(category), cx)
    }
    /// The pill's category list, with the current guess checked.
    pub(in crate::review) fn selection_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.pii.selection_menu.as_ref()?;
        let editor = self.editor.read(cx);
        let Some(anchor) = editor.selection_choice_bounds() else {
            // The pill is painted in this frame; place the menu in the next.
            window.request_animation_frame();
            return None;
        };
        let Some(Ok(range)) = self.manual_target(cx) else {
            return None;
        };
        let source = editor.text();
        let (guess, pickable) = self.manual_category(source, range);
        if !pickable {
            return None;
        }
        let enabled = !self.pii.scanning();
        let back = editor.focus_handle(cx);
        let (placement, room) = menu_placement(anchor, window);
        let scroll = &self.pii.selection_menu_scroll;
        let menu = crate::ui::panel("selection-category-menu", self.theme.get())
            .when(cfg!(test), |v| {
                v.debug_selector(|| "selection-category-menu".into())
            })
            .w(px(MENU_WIDTH))
            .max_h(room)
            .overflow_y_scroll()
            .track_scroll(scroll)
            .p_1()
            .flex()
            .flex_col()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let menu = self
            .focus_menu(
                menu,
                &self.pii.selection_menu_focus,
                &back,
                |this, window, cx| this.close_selection_menu(window, cx),
                cx,
            )
            .children(Category::ALL.into_iter().flat_map(|category| {
                let row = self
                    .category_choice_row(
                        selection_row_id(category),
                        category,
                        category == guess,
                        enabled,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        // The popup returns focus to the text, not to this
                        // menu, which closes now.
                        let editor = this.editor.read(cx).focus_handle(cx);
                        window.focus(&editor, cx);
                        this.add_manual_candidate(Some(category), window, cx);
                    }));
                let row = crate::ui::reveal_focus(
                    row,
                    self.selection_menu_row(category, cx),
                    scroll.clone(),
                );
                [
                    super::popup_render::starts_group(category).then(|| {
                        crate::ui::menu_divider(self.theme.get())
                            .flex_shrink_0()
                            .into_any_element()
                    }),
                    Some(row.into_any_element()),
                ]
                .into_iter()
                .flatten()
            }));
        Some(crate::ui::popover(placement, 3, menu, cx).into_any_element())
    }
}

fn selection_row_id(category: Category) -> SharedString {
    format!("selection-category-{}", category.token()).into()
}
