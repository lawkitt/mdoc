//! The header's clock button and its What you did popover: one
//! line per pseudonymization decision; a click travels the undo history to
//! it. Keyboard reach and Esc follow the ⋯ menu.
use super::DocumentView;
use crate::document::text;
use crate::i18n::{phrase, t};
use crate::review::decision_log::EntryState;
use crate::ui;
use crate::ui::MenuPanel;
use gpui::{App, Context, FocusHandle, Window, div, prelude::*, px};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// The popover's view state: whether it is open, its button and its focus.
pub(crate) struct HistoryPopover {
    pub(crate) open: bool,
    /// The clock button, mounted only while history is open.
    pub(crate) button: FocusHandle,
    /// The open popover, which holds focus and Tab.
    pub(crate) menu: FocusHandle,
    /// The button's bounds, so a press on it is left to its toggle.
    bounds: Rc<Cell<gpui::Bounds<gpui::Pixels>>>,
    /// The list's scroll, so a row Tab reaches scrolls into view.
    pub(crate) scroll: gpui::ScrollHandle,
    /// One focus handle per row, by position in the list.
    pub(crate) rows: RefCell<Vec<FocusHandle>>,
}

impl HistoryPopover {
    pub(crate) fn new(cx: &mut App) -> Self {
        Self {
            open: false,
            button: cx.focus_handle().tab_stop(true),
            menu: cx.focus_handle(),
            bounds: Default::default(),
            scroll: gpui::ScrollHandle::new(),
            rows: Default::default(),
        }
    }
}

impl DocumentView {
    /// The palette's What you did, and the clock button: open the popover
    /// with focus in it.
    pub(crate) fn open_decision_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menus(window, cx);
        self.more_open = false;
        self.history.open = true;
        self.history.scroll.set_offset(gpui::Point::default());
        window.focus(&self.history.menu, cx);
        cx.notify();
    }
    /// The clock disappears on close. The ⋯ button remains in the header.
    pub(crate) fn close_decision_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.history.open = false;
        window.focus(&self.more_focus, cx);
        cx.notify();
    }
    pub(super) fn history_button(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = self.theme.get();
        let open = self.history.open;
        let popover = open.then(|| self.history_popover(cx));
        let bounds = self.history.bounds.clone();
        div()
            .relative()
            .child(
                gpui::canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .child(
                ui::header_menu_icon(
                    "header-history",
                    t(text::WHAT_YOU_DID),
                    ui::Icon::Clock,
                    theme,
                    open,
                )
                .track_focus(&self.history.button)
                .when(cfg!(test), |v| v.debug_selector(|| "header-history".into()))
                .on_click(cx.listener(|this, _, window, cx| {
                    if this.history.open {
                        this.close_decision_history(window, cx);
                    } else {
                        this.open_decision_history(window, cx);
                    }
                })),
            )
            .children(popover)
            .into_any_element()
    }

    fn history_popover(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = self.theme.get();
        let p = theme.pdf_style();
        let path = self.editor.read(cx).history_path();
        let rows: Vec<_> = self
            .pii
            .decisions()
            .rows(&path)
            .map(|(entry, state)| (history_label(entry), entry.time().to_owned(), state))
            .collect();
        let empty = rows.is_empty();
        let mut handles = self.history.rows.borrow_mut();
        while handles.len() < rows.len() {
            handles.push(cx.focus_handle());
        }
        let list = rows
            .into_iter()
            .enumerate()
            .map(|(i, (label, time, state))| {
                let undone = state == EntryState::Undone;
                // Past the undo limit: listed, disabled, no longer reached.
                let reachable = state != EntryState::PastLimit;
                let note = match state {
                    EntryState::Done => None,
                    EntryState::Undone => Some(t(text::UNDONE)),
                    EntryState::PastLimit => Some(t(text::PAST_LIMIT)),
                };
                let id = format!("decision-{i}");
                let focus = handles[i].clone().tab_stop(reachable);
                let row = ui::focus_ring(gpui::SharedString::from(id.clone()), theme)
                    .when(cfg!(test), move |v| v.debug_selector(move || id))
                    .role(gpui::Role::MenuItem)
                    .aria_label(match note {
                        Some(note) => format!("{label} · {time}, {}", note.to_lowercase()),
                        None => format!("{label} · {time}"),
                    })
                    .aria_description(match state {
                        EntryState::Done => t(text::UNDO_BACK_TO_HERE),
                        EntryState::Undone => t(text::REDO_UP_TO_HERE),
                        EntryState::PastLimit => t(text::PAST_LIMIT),
                    })
                    .key_context("UiControl")
                    .tab_index(0)
                    .tab_stop(reachable)
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .px_2()
                    .min_h(px(28.))
                    .rounded(px(crate::ui::tokens::RADIUS_ROW))
                    .when(reachable, |v| {
                        v.cursor_pointer()
                            .hover(move |s| s.bg(p.placeholder_bg))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.travel_to_decision(i, window, cx);
                                cx.notify();
                            }))
                    })
                    .when(!reachable, |v| v.opacity(0.45))
                    .text_color(if undone { p.header_muted } else { p.header_fg })
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .when_some(note, |v, note| {
                        v.child(
                            div()
                                .flex_shrink_0()
                                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                                .child(note),
                        )
                    })
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                            .text_color(p.header_muted)
                            // The dot separates the time from a note; alone,
                            // at the row's end, it read as a stray mark.
                            .child(match note {
                                Some(_) => format!("· {time}"),
                                None => time.to_string(),
                            }),
                    )
                    .track_focus(&focus);
                // Tab past the list's edge scrolls the row into view.
                ui::reveal_focus(row, focus, self.history.scroll.clone())
            })
            .collect::<Vec<_>>();
        drop(handles);
        ui::popover(
            ui::Placement {
                corner: Some(gpui::Anchor::TopRight),
                position: None,
                margin: Some(px(8.)),
            },
            1,
            ui::panel("decision-history", theme)
                .when(cfg!(test), |v| {
                    v.debug_selector(|| "decision-history".into())
                })
                .menu_focus(
                    &self.history.menu,
                    "UiPanel UiMenu",
                    cx,
                    |this, window, cx| {
                        this.close_decision_history(window, cx);
                        cx.stop_propagation();
                    },
                )
                .role(gpui::Role::Menu)
                .aria_label(t(text::WHAT_YOU_DID))
                .menu_dismiss(cx, |this, event, window, cx| {
                    // A press on the clock button is its toggle's.
                    if this.history.bounds.get().contains(&event.position) {
                        return;
                    }
                    this.history.open = false;
                    let menu = this.history.menu.clone();
                    let clock = this.history.button.clone();
                    let more = this.more_focus.clone();
                    window.defer(cx, move |window, cx| {
                        if clock.is_focused(window) || menu.contains_focused(window, cx) {
                            window.focus(&more, cx);
                        }
                    });
                    cx.notify();
                })
                .mt(px(32.))
                .w(px(340.))
                .p_1()
                .rounded(px(crate::ui::tokens::RADIUS_CONTROL))
                .flex()
                .flex_col()
                .child(
                    div()
                        .px(px(12.))
                        .pt_1()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .child(t(text::WHAT_YOU_DID)),
                )
                .when(empty, |v| {
                    v.child(
                        div()
                            .px(px(12.))
                            .pt_1()
                            .text_color(p.header_muted)
                            .child(t(text::NO_DECISIONS_YET)),
                    )
                })
                .child(
                    div()
                        .id("decision-history-list")
                        // Room for the rows' outside focus ring.
                        .p(px(gpui_pdf::FOCUS_RING_OUTSET))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .max_h(px(360.))
                        .overflow_y_scroll()
                        .track_scroll(&self.history.scroll)
                        .children(list),
                )
                .child(ui::menu_divider(theme))
                .child(
                    div()
                        .px(px(12.))
                        .pb_1()
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                        .text_color(p.header_muted)
                        .child(t(text::FOOTER)),
                ),
            cx,
        )
        .into_any_element()
    }
}

/// Render decision copy on the UI thread; the log retains its original data.
fn history_label(entry: &crate::review::decision_log::Entry) -> String {
    use crate::review::decision_log::{
        Decision as D,
        Mentions::{Many, One},
    };
    if crate::i18n::Language::active().tag() == "en" {
        return entry.label();
    }
    entry
        .decisions()
        .iter()
        .map(|decision| match decision {
            D::Apply(One(v)) => phrase("Applied “{original}”", &[("original", v)]),
            D::Apply(Many(n)) => phrase("Applied {count} replacements", &[("count", n)]),
            D::Keep(One(v)) => phrase("Kept “{original}”", &[("original", v)]),
            D::Keep(Many(n)) => phrase("Kept {count} originals", &[("count", n)]),
            D::Repropose(One(v)) => phrase("Proposed “{original}” again", &[("original", v)]),
            D::Repropose(Many(n)) => phrase("Proposed {count} mentions again", &[("count", n)]),
            D::UndoReplacement(One(v)) => {
                phrase("Undid replacement of “{original}”", &[("original", v)])
            }
            D::UndoReplacement(Many(n)) => phrase("Undid {count} replacements", &[("count", n)]),
            D::NotAName(One(v)) => phrase("“{original}” is not a name", &[("original", v)]),
            D::NotAName(Many(n)) => phrase("Took off {count} marks", &[("count", n)]),
            D::Rename { original, alias } => phrase(
                "Renamed “{original}” to {alias}",
                &[("original", original), ("alias", alias)],
            ),
            D::Category { original, category } => phrase(
                "Changed “{original}” to {category}",
                &[("original", original), ("category", &t(category.label()))],
            ),
            D::Give { from, into, places } => {
                crate::review::text::is_in_places(from, into, *places)
            }
            D::Merge { from, into } => phrase(
                "Merged “{from}” into “{into}”",
                &[("from", from), ("into", into)],
            ),
            D::Split {
                original,
                category: None,
            } => phrase("Separated “{original}”", &[("original", original)]),
            D::Split {
                original,
                category: Some(category),
            } => phrase(
                "Separated “{original}” as {category}",
                &[("original", original), ("category", &t(category.label()))],
            ),
            D::Add { original, .. } => phrase("Added “{original}”", &[("original", original)]),
        })
        .collect::<Vec<_>>()
        .join(" · ")
}
