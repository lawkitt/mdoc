//! The toast stack: what an action just did, at the bottom centre of the
//! reading area for 4 seconds, 6 with a way back, at most three at once (#1357,
//! decision 35). A notice, by contrast, waits behind the bell for
//! something only the user can do.

use crate::ui;
use crate::workspace::{TakeBack, Workspace, projects::MoveBack, projects::text};
use gpui::{
    AnyElement, Context, FocusHandle, Focusable, MouseButton, Task, Window, div, prelude::*, px,
};
use std::collections::VecDeque;
use std::time::Duration;

const SHOWN: Duration = Duration::from_secs(4);
const SHOWN_WITH_UNDO: Duration = Duration::from_secs(6);
/// A fourth toast pushes out the oldest.
const MOST: usize = 3;

/// What a toast's Undo reverses.
#[derive(Clone)]
pub(in crate::workspace) enum Undo {
    /// Move the document back; a Project the move created goes with it
    /// once empty.
    Move(MoveBack),
    /// What the user did to a name.
    Name(Named),
}

#[derive(Clone)]
pub(in crate::workspace) struct Named {
    tab: u64,
    /// The Project that the tab's document was in; its names are others in
    /// another.
    project: Option<String>,
    back: TakeBack,
}

struct Toast {
    id: u64,
    source: String,
    text: String,
    scroll: gpui::ScrollHandle,
    undo: Option<Undo>,
    timeout: Task<()>,
    // Clicking outside a temporary Library closes it on mouse-down. Keep
    // the left edge until the pointer leaves, so mouse-up still lands.
    hovered: Option<gpui::Pixels>,
    undo_focus: FocusHandle,
    close_focus: FocusHandle,
}

impl Toast {
    fn held(&self, window: &Window) -> bool {
        self.hovered.is_some() || self.focused(window)
    }

    fn focused(&self, window: &Window) -> bool {
        self.undo_focus.is_focused(window) || self.close_focus.is_focused(window)
    }
}

#[derive(Default)]
pub(in crate::workspace) struct Toasts {
    next: u64,
    /// Oldest first; the newest draws at the bottom.
    shown: VecDeque<Toast>,
}

impl Toasts {
    #[cfg(any(
        test,
        all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        )
    ))]
    pub(in crate::workspace) fn texts(&self) -> Vec<String> {
        self.shown.iter().map(|toast| toast.text.clone()).collect()
    }

    /// The newest toast that can undo a move, taken off the stack.
    #[cfg(any(
        test,
        all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        )
    ))]
    pub(in crate::workspace) fn take_move_undo(&mut self) -> Option<MoveBack> {
        let index = self
            .shown
            .iter()
            .rposition(|toast| matches!(toast.undo, Some(Undo::Move(_))))?;
        match self.shown.remove(index)?.undo? {
            Undo::Move(undo) => Some(undo),
            Undo::Name(_) => None,
        }
    }

    fn take(&mut self, id: u64) -> Option<Toast> {
        let index = self.shown.iter().position(|toast| toast.id == id)?;
        self.shown.remove(index)
    }
}

impl Workspace {
    /// `line` says what the user just did to a name in tab `tab`.
    pub(in crate::workspace) fn show_said(
        &mut self,
        line: String,
        tab: u64,
        back: TakeBack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let project = self.tab_project(tab, cx);
        let undo = Undo::Name(Named { tab, project, back });
        self.show_toast("name", line, Some(undo), window, cx);
    }

    fn tab_project(&self, tab: u64, cx: &gpui::App) -> Option<String> {
        let view = self.tab_view(tab)?;
        view.read(cx).project.link().map(|link| link.id.clone())
    }

    /// Whether what `done` says is so still, wherever it was changed.
    fn still_so(&self, done: &Named, cx: &gpui::App) -> bool {
        let view = self.tab_view(done.tab);
        let filed_there = || self.tab_project(done.tab, cx) == done.project;
        let there = |is: &dyn Fn(&crate::document::DocumentView) -> bool| {
            filed_there() && view.as_ref().is_some_and(|view| is(view.read(cx)))
        };
        match (&done.back, &done.project) {
            (TakeBack::Join { name, root }, Some(project)) => {
                (self.project_names(project)).is_some_and(|names| names.is_into(*name, *root))
                    && (!filed_there() || there(&|view| view.still_stands(*name)))
            }
            (TakeBack::Join { name, root }, None) => {
                there(&|view| view.is_combined(*name, *root) && view.still_stands(*name))
            }
            (TakeBack::Step(at), _) => there(&|view| view.last_step_is(*at, cx)),
            (TakeBack::Apart(name, others), _) => there(&|view| view.are_apart(name, others)),
        }
    }

    fn take_name_back(&mut self, done: Named, window: &mut Window, cx: &mut Context<Self>) {
        if !self.still_so(&done, cx) {
            return;
        }
        let view = self.tab_view(done.tab);
        match (done.back, done.project) {
            (TakeBack::Join { name, .. }, Some(project)) => {
                self.separate_project_name(&project, name, cx)
            }
            (TakeBack::Join { name, .. }, None) => {
                if let Some(view) = view {
                    view.update(cx, |view, cx| view.separate_name(name, cx));
                }
            }
            (TakeBack::Step(at), _) => {
                if let Some(view) = view {
                    view.update(cx, |view, cx| view.take_step_back(at, window, cx));
                }
            }
            (TakeBack::Apart(name, others), project) => {
                let Some(view) = view else {
                    return;
                };
                let pairs = view.update(cx, |view, cx| view.ask_about(&name, &others, cx));
                if let Some(project) = project.filter(|_| !pairs.is_empty()) {
                    self.set_pairs_apart(&project, pairs, false, cx);
                }
            }
        }
    }

    /// The button of toast `id`.
    fn take_back(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let toast = self.toasts.shown.iter().find(|toast| toast.id == id);
        if let Some(Undo::Name(done)) = toast.and_then(|toast| toast.undo.clone()) {
            // The toast goes once it is so no more; refused, it stays.
            self.take_name_back(done, window, cx);
            return cx.notify();
        }
        if let Some(Undo::Move(undo)) = self.close_toast(id, window, cx) {
            self.undo_move_with(undo, window, cx);
        }
    }

    /// Report what an action just did, with an Undo when it can be undone.
    pub(in crate::workspace) fn show_toast(
        &mut self,
        source: &str,
        text: String,
        undo: Option<Undo>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Titles aren't unique. Give a repeat a fresh status node and fade,
        // but leave separate Undo operations alone.
        if undo.is_none()
            && let Some(last) = self.toasts.shown.back()
            && last.undo.is_none()
            && last.source == source
            && last.text == text
        {
            self.close_toast(last.id, window, cx);
        }
        if self.toasts.shown.len() == MOST {
            self.close_toast(self.toasts.shown[0].id, window, cx);
        }
        let shown = if undo.is_some() {
            SHOWN_WITH_UNDO
        } else {
            SHOWN
        };
        let id = self.toasts.next;
        let timeout = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(shown).await;
            // Undo must expire even when the window isn't painting.
            let _ = this.update_in(cx, |this, window, cx| {
                this.toasts.shown.retain(|t| t.id != id || t.held(window));
                cx.notify();
            });
        });
        self.toasts.next += 1;
        self.toasts.shown.push_back(Toast {
            id,
            source: source.into(),
            text,
            scroll: Default::default(),
            undo,
            timeout,
            hovered: None,
            undo_focus: cx.focus_handle().tab_stop(true),
            close_focus: cx.focus_handle().tab_stop(true),
        });
        cx.notify();
    }

    /// Clear the stack.
    #[cfg(any(
        test,
        all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        )
    ))]
    pub(in crate::workspace) fn dismiss_toast(&mut self, cx: &mut Context<Self>) {
        self.toasts.shown.clear();
        cx.notify();
    }

    fn close_toast(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Undo> {
        let toast = self.toasts.take(id)?;
        if toast.focused(window) {
            if self.settings.read(cx).open {
                window.focus(&self.settings.focus_handle(cx), cx);
            } else if self.showing_overview(cx) {
                window.focus(&self.window.focus, cx);
            } else {
                self.focus_active(window, cx);
                // Compare can replace the editor that focus_active targets.
                if !window.focused(cx).is_some_and(|f| f.is_rendered(window)) {
                    window.focus(&self.window.focus, cx);
                }
            }
        }
        cx.notify();
        toast.undo
    }

    // Tab at the boundary of the toolbar and Library enters the editor.
    // Give the stack an F6 stop at the end of the page while it exists.
    pub(super) fn cycle_with_toasts(
        &mut self,
        backwards: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stack = &self.toasts.shown;
        let entry = if backwards {
            stack.back()
        } else {
            stack.front()
        };
        if let Some(toast) = entry
            && !self.modal_open(cx)
            && !self.context_menu_open()
        {
            let regions = self.regions(cx);
            let edge = if backwards { 0 } else { regions.len() - 1 };
            if self.region_index(&regions, window, cx) == Some(edge) {
                self.sidebar.dismiss();
                let target = if !backwards && toast.undo.is_some() {
                    &toast.undo_focus
                } else {
                    &toast.close_focus
                };
                window.focus(target, cx);
                cx.notify();
                return;
            }
        }
        self.cycle_region(backwards, window, cx);
    }

    pub(in crate::workspace) fn toasts_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let gone = |t: &Toast| {
            t.timeout.is_ready() && !t.held(window)
                || matches!(&t.undo, Some(Undo::Name(done)) if !self.still_so(done, cx))
        };
        let gone = self.toasts.shown.iter().filter(|t| gone(t)).map(|t| t.id);
        for id in gone.collect::<Vec<_>>() {
            self.close_toast(id, window, cx);
        }
        if self.toasts.shown.is_empty() {
            return None;
        }
        let viewport = window.viewport_size();
        let view = self
            .active_view()
            .filter(|_| !self.showing_overview(cx) && !self.settings.read(cx).open);
        let document = view.as_ref().map(|view| view.read(cx));
        let right = document.map_or(px(0.), |v| v.replacements_panel_width(window));
        let left = if self.sidebar.temporary() {
            px(self.sidebar.width())
        } else {
            self.toasts
                .shown
                .iter()
                .find_map(|t| t.hovered)
                .unwrap_or(px(self.sidebar.reserved()))
        };
        let bottom = document.map(|v| v.toast_bottom.clone());
        let width = (viewport.width - left - right - px(16.)).min(px(ui::tokens::TOAST_WIDTH));
        let count = self.toasts.shown.len() as f32;
        let height = (viewport.height - px(144.)) / count - px(24.);
        let theme = self.window.theme.get();
        let muted = theme.palette().secondary;
        let newest = self.toasts.shown.back().map(|toast| toast.id);
        let toasts = self.toasts.shown.iter().map(|toast| {
            let id = toast.id;
            // The newest keeps the names tests and renders reach it by.
            let newest = Some(id) == newest;
            let compact = toast.undo.is_some() && width < px(crate::workspace::MIN_TEXT);
            let actions = div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .when(width >= px(160.), |v| v.gap_2())
                .when_some(toast.undo.as_ref(), |v, undo| {
                    let back = match undo {
                        Undo::Name(Named {
                            back: TakeBack::Join { .. },
                            ..
                        }) => text::SEPARATE,
                        _ => crate::ui::text::UNDO,
                    };
                    v.child(
                        ui::control(("toast-undo", id), crate::i18n::t(back), theme, true)
                            .track_focus(&toast.undo_focus)
                            .on_mouse_down(MouseButton::Left, |_, window, _| {
                                window.prevent_default()
                            })
                            .when(width < px(160.), |v| v.px_1())
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .when(cfg!(test) && newest, |v| {
                                v.debug_selector(|| "move-toast-undo".into())
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.take_back(id, window, cx);
                            })),
                    )
                })
                .child(
                    ui::control(("toast-close", id), "×", theme, true)
                        .track_focus(&toast.close_focus)
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .aria_label(crate::i18n::t(crate::ui::text::DISMISS))
                        .text_color(muted)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.close_toast(id, window, cx);
                        })),
                );
            let toast = ui::toast(("toast", id), theme)
                .on_action(
                    cx.listener(move |this, _: &super::CloseNotices, window, cx| {
                        this.close_toast(id, window, cx);
                    }),
                )
                .when(cfg!(test) && newest, |v| {
                    v.debug_selector(|| "move-toast".into())
                })
                .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                    if let Some(toast) = this.toasts.shown.iter_mut().find(|t| t.id == id) {
                        toast.hovered = over.then_some(left);
                        cx.notify();
                    }
                }))
                .max_w(width)
                .when(compact, |v| v.flex_col().items_end().gap_1().pt_3().pl_3())
                .child(
                    div()
                        .relative()
                        .min_w_0()
                        .line_height(ui::tokens::text(ui::tokens::TEXT_BODY) * 1.4)
                        .child(
                            div()
                                .id(("toast-message", id))
                                .pr_2()
                                .max_h(
                                    (height - if compact { px(36.) } else { px(0.) }).max(px(42.)),
                                )
                                .overflow_y_scroll()
                                .track_scroll(&toast.scroll)
                                .child(toast.text.clone()),
                        )
                        .child(gpui_pdf::scrollbar::overlay_scrollbar(
                            "toast-scrollbar",
                            &toast.scroll,
                            false,
                            muted,
                            cx,
                        )),
                )
                .child(actions);
            ui::fade_in(("toast-fade", id), toast, cx)
        });
        let stack = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_end()
            .pb_6()
            .gap_2()
            .children(toasts);
        // Deferred prepaint runs after the document has measured this frame,
        // including in Original and on the first frame of a new refusal.
        let layer = gpui::canvas(
            move |bounds, window, cx| {
                let edge = bottom.map_or(bounds.bottom(), |bottom| bottom.get());
                let space = gpui::size(bounds.size.width, edge).map(gpui::AvailableSpace::Definite);
                let mut stack = stack.into_any_element();
                stack.prepaint_as_root(bounds.origin, space, window, cx);
                stack
            },
            |_, mut stack, window, cx| stack.paint(window, cx),
        )
        .absolute()
        .top_0()
        .bottom_0()
        .left(left)
        .right(right);
        // Over a name's card, under its menus.
        Some(gpui::deferred(layer).with_priority(2).into_any_element())
    }
}
