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
    /// `share` of the way down the line `row`, `below` the view's top.
    Line {
        row: usize,
        share: f32,
        below: Pixels,
    },
}

fn place(editor: &EditorState, scroll: &gpui::ScrollHandle) -> Option<Place> {
    if scroll.offset().y >= px(0.) {
        return Some(Place::Start);
    }
    let (lines, text, view) = (
        editor.line_tops(),
        editor.painted_bounds()?,
        scroll.bounds(),
    );
    let top = view.top() - text.top();
    let next = lines.partition_point(|line| *line < top);
    if let Some(line) = (lines.get(next)).filter(|line| **line < top + view.size.height / 2.) {
        return Some(Place::Line {
            row: next,
            share: 0.,
            below: *line - top,
        });
    }
    let row = next.checked_sub(1)?;
    let end = lines.get(next).copied().unwrap_or(text.size.height);
    Some(Place::Line {
        row,
        share: ((top - lines[row]) / (end - lines[row]).max(px(1.))).clamp(0., 1.),
        below: px(0.),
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
            let Some(y) = offset_for(place, editor.read(cx), &scroll) else {
                return;
            };
            scroll.set_offset(gpui::point(scroll.offset().x, y));
            window.refresh();
        });
    });
}

/// The scroll offset that puts `place` back, from the last layout.
fn offset_for(place: Place, editor: &EditorState, scroll: &gpui::ScrollHandle) -> Option<Pixels> {
    let Place::Line { row, share, below } = place else {
        return Some(px(0.));
    };
    let (lines, text) = (editor.line_tops(), editor.painted_bounds()?);
    let start = *lines.get(row)?;
    let end = lines.get(row + 1).copied().unwrap_or(text.size.height);
    let at = text.top() + start + (end - start) * share;
    let offset = scroll.offset().y - (at - scroll.bounds().top() - below);
    Some(offset.clamp(-scroll.max_offset().y, px(0.)))
}

/// What to hold while panes open and close: the name being reviewed, else
/// the caret while typing, if it shows; else the first line.
fn anchor(editor: &EditorState, scroll: &gpui::ScrollHandle, typing: bool) -> Option<Place> {
    let (lines, text, view) = (
        editor.line_tops(),
        editor.painted_bounds()?,
        scroll.bounds(),
    );
    let shown = |at: gpui::Bounds<Pixels>| {
        (at.top() >= view.top() && at.bottom() <= view.bottom()).then_some(at.top())
    };
    let name = (editor.active_annotation()).and_then(|id| editor.annotation_bounds(id));
    let caret = || editor.caret_bounds().filter(|_| typing).and_then(shown);
    let Some(y) = name.and_then(shown).or_else(caret) else {
        return place(editor, scroll);
    };
    let top = y - text.top();
    let row = lines.partition_point(|line| *line <= top).checked_sub(1)?;
    let end = lines.get(row + 1).copied().unwrap_or(text.size.height);
    Some(Place::Line {
        row,
        share: ((top - lines[row]) / (end - lines[row]).max(px(1.))).clamp(0., 1.),
        below: y - view.top(),
    })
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
    if let Some(last) = last.filter(|last| last.width != width) {
        // A shorter text pulls the offset up with it: no scroll of the user's.
        let pulled = now.offset == -scroll.max_offset().y;
        let still = Moment {
            offset: if pulled { last.at.offset } else { now.offset },
            ..now
        };
        if still == last.at
            && let Some(offset) = offset_for(last.place, state, scroll)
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
    held.set(anchor(state, scroll, typing).map(|place| Held {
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
        place(editor.read(cx), scroll)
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

    /// The button beside the view switch, lit while a pair waits for room.
    /// `None` with nothing to compare or a window too narrow to.
    pub(super) fn compare_button(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let theme = self.theme.get();
        if self.pair().is_some() {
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
    pub(crate) fn pair_shown(&self, window: &Window) -> Option<Pair> {
        self.pair().filter(|_| self.room_to_compare(window))
    }
}
