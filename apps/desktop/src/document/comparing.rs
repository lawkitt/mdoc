//! Comparing (#1436): Text at the left with the Original's pages or the For
//! AI text at the right, opened only on purpose. The header's Compare button
//! opens a pair; while one shows, its name and × stand in for the view
//! switch. Without room for both, Text shows alone until there is.
use super::{DocumentView, ReadingView, SIDE_BY_SIDE_WIDTH};
use crate::i18n::t;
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
            Pair::Original => t(text::PAIR_ORIGINAL),
            Pair::ForAi => t(text::PAIR_FOR_AI),
        }
    }
}

/// The Compare menu, and the view × goes back to.
pub(crate) struct Comparing {
    pub(super) open: bool,
    button: FocusHandle,
    menu: FocusHandle,
    bounds: Rc<Cell<gpui::Bounds<Pixels>>>,
    from: ReadingView,
    held: Rc<Cell<Option<Held>>>,
}

/// What stays put while the text's width changes, and when it was noted.
#[derive(Clone, Copy)]
struct Held {
    place: Place,
    width: Pixels,
    at: Moment,
}

/// Anything here changing means the user moved on: a new place is noted.
#[derive(Clone, Copy, PartialEq)]
struct Moment {
    editor: gpui::EntityId,
    revision: u64,
    offset: Pixels,
    caret: usize,
    active: Option<u64>,
}

impl Comparing {
    pub(crate) fn new(cx: &mut App) -> Self {
        Self {
            open: false,
            button: cx.focus_handle().tab_stop(true),
            menu: cx.focus_handle(),
            bounds: Default::default(),
            from: ReadingView::Text,
            held: Default::default(),
        }
    }
}

/// What stays where it is in the view.
#[derive(Clone, Copy)]
enum Place {
    /// The document's very start.
    Start,
    /// The text at `at`, `below` the view's top; in another column, whose
    /// lines are the same, `share` of the way down the line `row`.
    Line {
        at: Option<(gpui::EntityId, usize)>,
        row: usize,
        share: f32,
        below: Pixels,
    },
}

/// The first line that shows, or the row of it that does.
fn place(editor: &Entity<EditorState>, scroll: &gpui::ScrollHandle, cx: &App) -> Option<Place> {
    if scroll.offset().y >= px(0.) {
        return Some(Place::Start);
    }
    let state = editor.read(cx);
    let (lines, text, view) = (state.line_tops(), state.painted_bounds()?, scroll.bounds());
    let top = view.top() - text.top();
    let next = lines.partition_point(|line| *line < top);
    if let Some(line) = (lines.get(next)).filter(|line| **line < top + view.size.height / 2.) {
        return Some(Place::Line {
            at: None,
            row: next,
            share: 0.,
            below: *line - top,
        });
    }
    let offset = state.offset_at(gpui::point(text.left(), view.top() + px(1.)));
    place_of(editor, offset, scroll, cx)
}

/// Where the text at `offset` stands in the view.
fn place_of(
    editor: &Entity<EditorState>,
    offset: usize,
    scroll: &gpui::ScrollHandle,
    cx: &App,
) -> Option<Place> {
    let state = editor.read(cx);
    let (lines, text) = (state.line_tops(), state.painted_bounds()?);
    let top = state.local_offset_bounds(offset)?.top();
    let row = lines.partition_point(|line| *line <= top).checked_sub(1)?;
    let end = lines.get(row + 1).copied().unwrap_or(text.size.height);
    Some(Place::Line {
        at: Some((editor.entity_id(), offset)),
        row,
        share: ((top - lines[row]) / (end - lines[row]).max(px(1.))).clamp(0., 1.),
        below: text.top() + top - scroll.bounds().top(),
    })
}

/// Once `editor` has laid out at its new width, scroll it back to `place`.
fn keep_place(
    editor: Entity<EditorState>,
    scroll: gpui::ScrollHandle,
    place: Place,
    window: &mut Window,
) {
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |window, cx| {
            let Some(y) = offset_for(place, &editor, &scroll, cx) else {
                return;
            };
            scroll.set_offset(gpui::point(scroll.offset().x, y));
            window.refresh();
        });
    });
}

/// The scroll offset that puts `place` back, from the last layout.
fn offset_for(
    place: Place,
    editor: &Entity<EditorState>,
    scroll: &gpui::ScrollHandle,
    cx: &App,
) -> Option<Pixels> {
    let Place::Line {
        at,
        row,
        share,
        below,
    } = place
    else {
        return Some(px(0.));
    };
    let state = editor.read(cx);
    let (lines, text) = (state.line_tops(), state.painted_bounds()?);
    let here = at
        .filter(|(id, _)| *id == editor.entity_id())
        .and_then(|(_, offset)| state.local_offset_bounds(offset));
    let y = match here {
        Some(bounds) => bounds.top(),
        None => {
            let start = *lines.get(row)?;
            let end = lines.get(row + 1).copied().unwrap_or(text.size.height);
            start + (end - start) * share
        }
    };
    let offset = scroll.offset().y - (text.top() + y - scroll.bounds().top() - below);
    Some(offset.clamp(-scroll.max_offset().y, px(0.)))
}

/// What to hold while panes open and close: the name being reviewed, else
/// the caret while typing, if it shows; else the first line.
fn anchor(
    editor: &Entity<EditorState>,
    scroll: &gpui::ScrollHandle,
    typing: bool,
    cx: &App,
) -> Option<Place> {
    let (state, view) = (editor.read(cx), scroll.bounds());
    let shown = |at: &gpui::Bounds<Pixels>| at.top() >= view.top() && at.bottom() <= view.bottom();
    let name = (state.active_annotation())
        .and_then(|id| state.annotation_bounds(id))
        .filter(shown)
        .map(|name| state.offset_at(gpui::point(name.left() + px(1.), name.center().y)));
    let caret = || {
        (typing && state.caret_bounds().as_ref().is_some_and(shown)).then(|| state.selection().end)
    };
    (name.or_else(caret))
        .and_then(|offset| place_of(editor, offset, scroll, cx))
        .or_else(|| place(editor, scroll, cx))
}

/// After each paint: where the text's width changed and the user did not
/// scroll, put back what was in view.
fn hold(
    held: &Cell<Option<Held>>,
    editor: &Entity<EditorState>,
    scroll: &gpui::ScrollHandle,
    window: &mut Window,
    cx: &mut App,
) {
    let state = editor.read(cx);
    let Some(width) = state.painted_bounds().map(|text| text.size.width) else {
        return;
    };
    let now = Moment {
        editor: editor.entity_id(),
        revision: state.revision(),
        offset: scroll.offset().y,
        caret: state.selection().end,
        active: state.active_annotation(),
    };
    let last = held.get();
    let other = |last: &Held| last.at.editor != now.editor;
    if let Some(last) = last.filter(|last| last.width != width || other(last)) {
        // A shorter text pulls the offset up with it: no scroll of the user's.
        let pulled = now.offset == -scroll.max_offset().y;
        // A panel closing lets go of the name it showed.
        let still = Moment {
            offset: if pulled { last.at.offset } else { now.offset },
            active: last.at.active,
            ..now
        };
        // Another column took over the text, at a scroll of its own.
        if (still == last.at || other(&last))
            && let Some(offset) = offset_for(last.place, editor, scroll, cx)
        {
            held.set(Some(Held {
                width,
                at: Moment { offset, ..now },
                ..last
            }));
            if offset != now.offset {
                scroll.set_offset(gpui::point(scroll.offset().x, offset));
                // A refresh while drawing asks for no new frame: after it.
                window.defer(cx, |window, _| window.refresh());
            }
            return;
        }
    } else if last.is_some_and(|last| last.at == now) {
        return;
    }
    let typing = gpui::Focusable::focus_handle(state, cx).is_focused(window);
    held.set(anchor(editor, scroll, typing, cx).map(|place| Held {
        place,
        width,
        at: now,
    }));
}

impl DocumentView {
    /// The pair asked for, shown or waiting for room.
    pub(crate) fn pair(&self) -> Option<Pair> {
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

    /// Space actually available to the page or pair in this layout.
    pub(super) fn reader_width(&self, window: &Window) -> f32 {
        (self.chrome_width(window) - f32::from(self.replacements_panel_width(window))).max(1.)
    }

    /// The panel fits beside an open pair, so a name clicked there may open
    /// it without the pair giving way. The sidebar folds for the three.
    pub(crate) fn panel_fits_pair(&self, window: &Window) -> bool {
        let width = f32::from(window.viewport_size().width);
        width - self.panel_width_at(width) >= SIDE_BY_SIDE_WIDTH
    }

    /// Opening a pair can fold the sidebar and close the Inspector. The
    /// current document bounds still exclude the space they will give up.
    fn could_compare(&self, window: &Window) -> bool {
        f32::from(window.viewport_size().width) >= SIDE_BY_SIDE_WIDTH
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
        // A pinned sidebar can put the Inspector aside while it still
        // reserves space. Leave an Inspector hidden by Focus alone when
        // the pair already fits.
        if self.replacements_open()
            && !self.panel_fits_pair(window)
            && (!self.panel_aside() || self.reader_width(window) < SIDE_BY_SIDE_WIDTH)
        {
            self.close_replacements(window, cx);
        }
        let place = self.place(cx);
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
        self.keep_place(place, window);
        cx.notify();
    }

    /// Back to the view the pair was opened from, at the same place.
    pub(crate) fn leave_pair(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pair().is_none() {
            return;
        }
        let place = self.place(cx);
        self.comparing.open = false;
        self.show_reading_view(self.comparing.from, window, cx);
        self.keep_place(place, window);
        cx.notify();
    }

    /// Where the text is read; For AI's column has the same lines.
    fn reading_column(&self) -> (&Entity<EditorState>, &gpui::ScrollHandle) {
        match self.compare.as_ref().filter(|_| self.comparing_texts()) {
            Some(state) => state.for_ai_column(),
            None => (&self.editor, &self.scroll),
        }
    }

    fn place(&self, cx: &App) -> Option<Place> {
        let (editor, scroll) = self.reading_column();
        place(editor, scroll, cx)
    }

    /// Painted over the view, empty: keeps the reading place as the
    /// sidebar, the side panel, the window or the zoom change its width.
    pub(super) fn place_holder(&self) -> impl IntoElement + use<> {
        let (editor, scroll) = self.reading_column();
        let (editor, scroll) = (editor.clone(), scroll.clone());
        let held = self.comparing.held.clone();
        gpui::canvas(
            |_, _, _| {},
            move |_, _, window, cx| hold(&held, &editor, &scroll, window, cx),
        )
        .absolute()
        .size_0()
    }

    fn keep_place(&self, place: Option<Place>, window: &mut Window) {
        let Some(place) = place else { return };
        match self.compare.as_ref() {
            Some(state) => {
                let (editor, scroll) = state.for_ai_column();
                keep_place(editor.clone(), scroll.clone(), place, window);
            }
            None => keep_place(self.editor.clone(), self.scroll.clone(), place, window),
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

    /// Under the header while a pair waits for room: what brings the other
    /// column back, and the way out.
    pub(super) fn waiting_line(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let pair = (self.pair()).filter(|_| self.pair_shown(window).is_none())?;
        let theme = self.theme.get();
        let palette = theme.pdf_style();
        let says = match (self.panel_drawn() && self.could_compare(window), pair) {
            (true, Pair::Original) => t(text::CLOSE_PANEL_FOR_ORIGINAL),
            (true, Pair::ForAi) => t(text::CLOSE_PANEL_FOR_AI),
            (false, Pair::Original) => t(text::WIDEN_FOR_ORIGINAL),
            (false, Pair::ForAi) => t(text::WIDEN_FOR_AI),
        };
        Some(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .px_6()
                .py(px(2.))
                .border_b_1()
                .border_color(palette.border)
                .text_size(ui::tokens::text(ui::tokens::TEXT_SMALL))
                .child(
                    ui::live_text("compare-waits", says)
                        .min_w_0()
                        .text_color(palette.header_muted)
                        .child(says),
                )
                .child(
                    ui::control("leave-compare", t(text::STOP_COMPARING), theme, true)
                        .text_size(ui::tokens::text(ui::tokens::TEXT_SMALL))
                        .track_focus(&self.comparing.button)
                        .on_click(cx.listener(|this, _, window, cx| this.leave_pair(window, cx))),
                )
                .into_any_element(),
        )
    }

    /// The button beside the view switch. `None` with nothing to compare, a
    /// window too narrow to, or a pair that waits (`waiting_line`).
    pub(super) fn compare_button(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let theme = self.theme.get();
        if self.pair().is_some() {
            return None;
        }
        if !self.could_compare(window) {
            return None;
        }
        let pairs = self.pairs();
        let only = match pairs[..] {
            [] => return None,
            [pair] => Some(pair),
            _ => None,
        };
        let button = ui::header_menu_icon(
            "header-compare",
            t(text::COMPARE),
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
            t(text::STOP_COMPARING),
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
        let open = !self.comparing.open;
        self.close_menus(window, cx);
        self.comparing.open = open;
        self.more_open = false;
        if open {
            window.focus(&self.comparing.menu, cx);
        }
        cx.notify();
    }

    /// The menu closes, focus back on its button.
    pub(super) fn close_compare_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.comparing.open = false;
        window.focus(&self.comparing.button, cx);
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
                    this.close_compare_menu(window, cx);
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
    pub(crate) fn pair_shown(&self, window: &Window) -> Option<Pair> {
        self.pair()
            .filter(|_| self.reader_width(window) >= SIDE_BY_SIDE_WIDTH)
    }
}
