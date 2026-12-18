//! Comparing (#1436): Text at the left with the Original's pages or the For
//! AI text at the right, opened only on purpose. The header's Compare button
//! opens a pair; while one shows, its name and × stand in for the view
//! switch. Without room for both, Text shows alone until there is.
use super::{DocumentView, ReadingView, SIDE_BY_SIDE_WIDTH};
use crate::{commands::table, document::text, ui, ui::MenuPanel};
use gpui::{App, Context, Entity, FocusHandle, Pixels, Window, div, prelude::*, px};
use mdoc_editor::EditorState;
use std::{cell::Cell, rc::Rc};

/// What stands beside Text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pair {
    Original,
    ForAi,
}

impl Pair {
    fn label(self) -> &'static str {
        match self {
            Pair::Original => text::PAIR_ORIGINAL,
            Pair::ForAi => text::PAIR_FOR_AI,
        }
    }
}

/// The Compare menu, and the view × goes back to.
pub(crate) struct Comparing {
    open: bool,
    button: FocusHandle,
    menu: FocusHandle,
    bounds: Rc<Cell<gpui::Bounds<Pixels>>>,
    from: ReadingView,
}

impl Comparing {
    pub(crate) fn new(cx: &mut App) -> Self {
        Self {
            open: false,
            button: cx.focus_handle().tab_stop(true),
            menu: cx.focus_handle(),
            bounds: Default::default(),
            from: ReadingView::Text,
        }
    }
}

/// The first line on screen in `editor`, as its offset in the text, and how
/// far below the top of `scroll` it starts. `None` at the very top.
fn top_line(editor: &EditorState, scroll: &gpui::ScrollHandle) -> Option<(usize, Pixels)> {
    if scroll.offset().y >= px(0.) {
        return None;
    }
    let top = scroll.bounds().top();
    let starts = std::iter::once(0).chain(editor.text().match_indices('\n').map(|(i, _)| i + 1));
    starts
        .filter_map(|at| Some((at, editor.offset_screen_top(at)? - top)))
        .find(|(_, below)| *below >= px(0.))
}

/// Once `editor` has laid out at its new width, scroll its line `at` back to
/// where [`top_line`] found it.
fn keep_top_line(
    editor: Entity<EditorState>,
    scroll: gpui::ScrollHandle,
    (at, below): (usize, Pixels),
    window: &mut Window,
) {
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |window, cx| {
            if let Some(top) = editor.read(cx).offset_screen_top(at) {
                let mut offset = scroll.offset();
                offset.y = (offset.y - (top - scroll.bounds().top() - below))
                    .clamp(-scroll.max_offset().y, px(0.));
                scroll.set_offset(offset);
                window.refresh();
            }
        });
    });
}

impl DocumentView {
    /// The pair asked for, shown or waiting for room.
    fn pair(&self) -> Option<Pair> {
        if self.compare_side() {
            Some(Pair::ForAi)
        } else if self.compare.is_none()
            && self.preview.visible()
            && !self.original_selected
            && !self.lifecycle.source_only()
        {
            Some(Pair::Original)
        } else {
            None
        }
    }

    /// Room for two readable columns beside the panel, if it is open.
    fn room_to_compare(&self, window: &Window) -> bool {
        let panel = if self.replacements_open() && self.can_copy_markdown() {
            self.panel_width(window)
        } else {
            px(0.)
        };
        self.chrome_width(window) - f32::from(panel) >= SIDE_BY_SIDE_WIDTH
    }

    /// The panel fits beside an open pair, so a name clicked there may open
    /// it without the pair giving way.
    pub(crate) fn panel_fits_pair(&self, window: &Window) -> bool {
        self.chrome_width(window) - f32::from(self.panel_width(window)) >= SIDE_BY_SIDE_WIDTH
    }

    /// Room for them once the panel closes, as opening a pair does.
    fn could_compare(&self, window: &Window) -> bool {
        self.chrome_width(window) >= SIDE_BY_SIDE_WIDTH
    }

    fn has_pair(&self, pair: Pair) -> bool {
        match pair {
            Pair::Original => {
                self.preview.pdf().is_some()
                    || self.preview.source().is_some()
                    || self.preview.failed()
            }
            Pair::ForAi => self.has_applied_aliases(),
        }
    }

    fn pairs(&self) -> Vec<Pair> {
        if self.lifecycle.loading() || self.lifecycle.unavailable() || self.lifecycle.source_only()
        {
            return Vec::new();
        }
        ([Pair::Original, Pair::ForAi].into_iter())
            .filter(|pair| self.has_pair(*pair))
            .collect()
    }

    /// Open `pair`, or leave it when it is the one open.
    pub(crate) fn toggle_pair(&mut self, pair: Pair, window: &mut Window, cx: &mut Context<Self>) {
        if self.pair() == Some(pair) {
            self.leave_pair(window, cx);
        } else {
            self.show_pair(pair, window, cx);
        }
    }

    pub(crate) fn show_pair(&mut self, pair: Pair, window: &mut Window, cx: &mut Context<Self>) {
        self.comparing.open = false;
        if !self.pairs().contains(&pair) || !self.could_compare(window) {
            cx.notify();
            return;
        }
        if !self.room_to_compare(window) {
            self.close_replacements(window, cx);
        }
        let top = self.top_line(cx);
        if self.pair().is_none() {
            self.comparing.from = self.reading_view();
        }
        if self.compare.is_some() {
            self.close_compare(window, cx);
        }
        self.original_selected = false;
        match pair {
            Pair::Original => {
                self.show_for_ai(false, window, cx);
                if !self.preview.visible() {
                    self.toggle_preview(window, cx);
                }
                window.focus(&gpui::Focusable::focus_handle(self.editor.read(cx), cx), cx);
            }
            Pair::ForAi => {
                self.preview.hide();
                self.open_side(window, cx);
            }
        }
        self.keep_top_line(top, window);
        cx.notify();
    }

    /// Back to the view the pair was opened from, at the same place.
    pub(crate) fn leave_pair(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pair) = self.pair() else {
            return;
        };
        let top = self.top_line(cx);
        self.comparing.open = false;
        let from = self.comparing.from;
        if self.compare.is_some() {
            self.close_compare(window, cx);
        }
        // The text is already For AI's own when For AI left it open.
        if pair == Pair::Original || from == ReadingView::Original {
            self.show_reading_view(from, window, cx);
        }
        self.keep_top_line(top, window);
        cx.notify();
    }

    /// The text's first line on screen; For AI's column has the same text.
    fn top_line(&self, cx: &App) -> Option<(usize, Pixels)> {
        match self.compare.as_ref().filter(|_| self.comparing_texts()) {
            Some(state) => {
                let (editor, scroll) = state.for_ai_column();
                top_line(editor.read(cx), scroll)
            }
            None => top_line(self.editor.read(cx), &self.scroll),
        }
    }

    fn keep_top_line(&self, top: Option<(usize, Pixels)>, window: &mut Window) {
        let Some(top) = top else { return };
        match self.compare.as_ref() {
            Some(state) => {
                let (editor, scroll) = state.for_ai_column();
                keep_top_line(editor.clone(), scroll.clone(), top, window);
            }
            None => keep_top_line(self.editor.clone(), self.scroll.clone(), top, window),
        }
    }

    /// The Original filling the view gives way to Text, for something that
    /// shows in the text. Beside the text it stays.
    pub(crate) fn leave_original(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.reading_view() == ReadingView::Original && !self.lifecycle.source_only() {
            self.show_reading_view(ReadingView::Text, window, cx);
        }
        self.original_selected = false;
    }

    /// The button beside the view switch, lit while a pair waits for room.
    /// `None` with nothing to compare or a window too narrow to.
    pub(super) fn compare_button(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let theme = self.theme.get();
        if !self.could_compare(window) {
            self.pair()?;
            return Some(
                ui::header_icon(
                    "header-compare",
                    text::COMPARE_WAITS,
                    ui::Icon::Compare,
                    theme,
                    true,
                )
                .track_focus(&self.comparing.button)
                .on_click(cx.listener(|this, _, window, cx| this.leave_pair(window, cx)))
                .into_any_element(),
            );
        }
        let pairs = self.pairs();
        let only = match pairs[..] {
            [] => return None,
            [pair] => Some(pair),
            _ => None,
        };
        let button = ui::header_menu_icon(
            "header-compare",
            text::COMPARE,
            ui::Icon::Compare,
            theme,
            self.comparing.open,
        )
        .track_focus(&self.comparing.button)
        .when(cfg!(test), |v| v.debug_selector(|| "header-compare".into()))
        .on_click(cx.listener(move |this, _, window, cx| match only {
            Some(pair) => this.show_pair(pair, window, cx),
            None => this.toggle_compare_menu(window, cx),
        }));
        Some(self.compare_anchor(button, cx))
    }

    /// What is compared and the way out, in the view switch's place.
    pub(super) fn pair_control(&self, pair: Pair, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = self.theme.get();
        let more = self.pairs().len() > 1;
        let label = if more {
            format!("{} ▾", pair.label())
        } else {
            pair.label().to_string()
        };
        let name = ui::control("compare-pair", label, theme, true)
            .track_focus(&self.comparing.button)
            .when(cfg!(test), |v| v.debug_selector(|| "compare-pair".into()))
            .on_click(cx.listener(move |this, _, window, cx| {
                if more {
                    this.toggle_compare_menu(window, cx)
                }
            }));
        let close = ui::header_icon(
            "leave-compare",
            text::STOP_COMPARING,
            ui::Icon::Close,
            theme,
            false,
        )
        .when(cfg!(test), |v| v.debug_selector(|| "leave-compare".into()))
        .on_click(cx.listener(|this, _, window, cx| this.leave_pair(window, cx)));
        div()
            .mr_2()
            .flex()
            .items_center()
            .rounded(px(ui::tokens::RADIUS_CONTROL))
            .bg(theme.pdf_style().placeholder_bg)
            .child(self.compare_anchor(name, cx))
            .child(
                div()
                    .mx(px(3.))
                    .w(px(ui::tokens::RULE))
                    .h(px(14.))
                    .bg(theme.pdf_style().border),
            )
            .child(close)
            .into_any_element()
    }

    pub(crate) fn toggle_compare_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.comparing.open = !self.comparing.open;
        self.more_open = false;
        if self.comparing.open {
            window.focus(&self.comparing.menu, cx);
        }
        cx.notify();
    }

    /// `button` with the Compare menu under it while open.
    fn compare_anchor(&self, button: ui::Control, cx: &mut Context<Self>) -> gpui::AnyElement {
        let bounds = self.comparing.bounds.clone();
        let menu = self.comparing.open.then(|| self.compare_menu(cx));
        div()
            .relative()
            .child(
                gpui::canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .child(button)
            .children(menu.map(|menu| div().absolute().top_0().right_0().child(menu)))
            .into_any_element()
    }

    fn compare_menu(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = self.theme.get();
        let view = cx.weak_entity();
        let now = self.pair();
        let items = (self.pairs().into_iter())
            .map(|pair| {
                let (id, icon, command) = match pair {
                    Pair::Original => (
                        "compare-original",
                        ui::Icon::Source,
                        &table::COMPARE_ORIGINAL,
                    ),
                    Pair::ForAi => ("compare-for-ai", ui::Icon::Anonymous, &table::SIDE_BY_SIDE),
                };
                let view = view.clone();
                ui::MenuItem::new(id, icon, pair.label(), 0, move |window, cx| {
                    view.update(cx, |this, cx| this.show_pair(pair, window, cx))
                        .ok();
                })
                .shortcut(command.key())
                .when_here(now == Some(pair))
            })
            .collect();
        let panel = ui::panel("compare-menu", theme)
            .when(cfg!(test), |v| v.debug_selector(|| "compare-menu".into()))
            .role(gpui::Role::Menu)
            .menu_focus(
                &self.comparing.menu,
                "UiPanel UiMenu MenuList",
                cx,
                |this, window, cx| {
                    this.comparing.open = false;
                    window.focus(&this.comparing.button, cx);
                    cx.notify();
                    cx.stop_propagation();
                },
            )
            .tab_group()
            .tab_stop(false)
            .mt(px(32.))
            .p_1()
            .rounded(px(ui::tokens::RADIUS_CONTROL))
            .menu_dismiss(cx, |this, event, window, cx| {
                // A press on the button is its toggle's.
                if this.comparing.bounds.get().contains(&event.position) {
                    return;
                }
                this.comparing.open = false;
                let (menu, button) = (this.comparing.menu.clone(), this.comparing.button.clone());
                window.defer(cx, move |window, cx| {
                    if menu.contains_focused(window, cx) {
                        window.focus(&button, cx);
                    }
                });
                cx.notify();
            })
            .children(ui::menu(items, theme, |_, _| {}));
        ui::popover(
            ui::Placement {
                corner: Some(gpui::Anchor::TopRight),
                position: None,
                margin: Some(px(8.)),
            },
            1,
            panel,
            cx,
        )
        .into_any_element()
    }

    /// The pair on screen: asked for, with room for it as last drawn.
    pub(super) fn pair_shown(&self, window: &Window) -> Option<Pair> {
        self.pair().filter(|_| self.room_to_compare(window))
    }
}
