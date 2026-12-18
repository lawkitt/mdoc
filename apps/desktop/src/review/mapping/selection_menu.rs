//! The selection pill's category menu: "Replace · Person ▾" adds the
//! selection in a picked category.
use crate::{document::DocumentView, review::PiiAddCandidateAs};
use gpui::{AnyElement, Context, Focusable, SharedString, Window, point, prelude::*, px};
use mdoc_pii::Category;

/// Room the menu needs below the pill to open downward.
const MENU_HEIGHT: f32 = 340.;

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
        self.pii.selection_menu = Some(editor.selection());
        let row = self.selection_menu_row(guess, cx);
        window.focus(&row, cx);
        self.sync_selection_action(cx);
        cx.notify();
    }
    /// Close the menu, handing focus back to the editor if the menu held it.
    fn close_selection_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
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
    /// The open menu under (or, without room, over) the pill's "Person ▾" part:
    /// each category with the alias it would give, the guess ticked. It holds
    /// focus like the mention bar's category menu.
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
        let menu = crate::ui::panel("selection-category-menu", self.theme.get())
            .when(cfg!(test), |v| {
                v.debug_selector(|| "selection-category-menu".into())
            })
            .w(px(240.))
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
                [
                    super::popup_render::starts_group(category)
                        .then(|| crate::ui::menu_divider(self.theme.get()).into_any_element()),
                    Some(row.into_any_element()),
                ]
                .into_iter()
                .flatten()
            }));
        // Away from the selection, like the pill: below it, and over it
        // only when the window has no room below.
        let (corner, at) =
            if anchor.bottom() + px(4. + MENU_HEIGHT) <= window.viewport_size().height {
                (
                    gpui::Anchor::TopLeft,
                    point(anchor.left(), anchor.bottom() + px(4.)),
                )
            } else {
                (
                    gpui::Anchor::BottomLeft,
                    point(anchor.left(), anchor.top() - px(4.)),
                )
            };
        Some(
            crate::ui::popover(
                crate::ui::Placement {
                    corner: Some(corner),
                    position: Some(at),
                    margin: Some(px(8.)),
                },
                3,
                menu,
                cx,
            )
            .into_any_element(),
        )
    }
}

fn selection_row_id(category: Category) -> SharedString {
    format!("selection-category-{}", category.token()).into()
}
