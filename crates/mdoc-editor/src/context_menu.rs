//! The editor's right-click menus, and the keys of every menu it opens:
//! ↓ ↑ Tab ⇧Tab move, Return or Space runs, → opens a flyout, ← and Esc
//! leave it, Esc closes the menu. The open menu holds the focus.
use super::*;
use crate::table_menu::{TableAction, TablePart};
use gpui::{AnyElement, Div, ElementId, KeyBinding, Role, Stateful, actions};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

actions!(
    mdoc_editor,
    [
        MenuNext,
        MenuPrevious,
        MenuInto,
        MenuBack,
        MenuChoose,
        MenuClose
    ]
);

const MENU: &str = "EditorMenu";

pub(crate) fn key_bindings() -> [KeyBinding; 9] {
    let ctx = Some(MENU);
    [
        KeyBinding::new("down", MenuNext, ctx),
        KeyBinding::new("tab", MenuNext, ctx),
        KeyBinding::new("up", MenuPrevious, ctx),
        KeyBinding::new("shift-tab", MenuPrevious, ctx),
        KeyBinding::new("right", MenuInto, ctx),
        KeyBinding::new("left", MenuBack, ctx),
        KeyBinding::new("enter", MenuChoose, ctx),
        KeyBinding::new("space", MenuChoose, ctx),
        KeyBinding::new("escape", MenuClose, ctx),
    ]
}

/// What holds the focus while a menu is open.
pub(crate) struct MenuFocus {
    /// The menu and its flyout.
    all: FocusHandle,
    menu: FocusHandle,
    flyout: FocusHandle,
    /// The formatting buttons: one stop, ← and → between them.
    formats: [FocusHandle; 5],
    rows: RefCell<HashMap<ElementId, FocusHandle>>,
    /// The keys moved: the row they are on scrolls into view.
    reveal: Rc<Cell<bool>>,
    /// The row the keys opened the flyout from.
    from: Option<FocusHandle>,
    /// Where the flyout was drawn.
    flyout_at: Rc<Cell<Bounds<Pixels>>>,
}

impl MenuFocus {
    pub(crate) fn new(cx: &mut App) -> Self {
        Self {
            all: cx.focus_handle(),
            menu: cx.focus_handle(),
            flyout: cx.focus_handle(),
            formats: std::array::from_fn(|i| cx.focus_handle().tab_index(0).tab_stop(i == 0)),
            rows: Default::default(),
            reveal: Default::default(),
            from: None,
            flyout_at: Default::default(),
        }
    }
}

impl EditorState {
    pub(crate) fn menu_open(&self) -> bool {
        self.menu.is_some() || self.table_menu.is_some() || self.image_menu.is_some()
    }

    /// An open menu takes the text's focus, and a closed one gives it back,
    /// however it closed.
    pub(crate) fn sync_menu_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu_open() {
            if self.focus_handle.is_focused(window) {
                window.focus(&self.menu_focus.all, cx);
            }
        } else if self.menu_focus.all.contains_focused(window, cx) {
            window.focus(&self.focus_handle, cx);
        }
    }

    fn step_menu(&self, backwards: bool, window: &mut Window, cx: &mut App) {
        let focus = &self.menu_focus;
        let flyout = focus.flyout.contains_focused(window, cx);
        let group = if flyout { &focus.flyout } else { &focus.menu };
        cycle_focus(window, cx, Some(group), backwards);
        focus.reveal.set(!flyout);
    }

    /// From the flyout back to its row, if the keys are in it.
    pub(crate) fn leave_flyout(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.menu_focus.flyout.contains_focused(window, cx) {
            return false;
        }
        if let Some(menu) = self.menu.as_mut() {
            menu.flyout = None;
        }
        let row = self.menu_focus.from.take();
        window.focus(row.as_ref().unwrap_or(&self.menu_focus.all), cx);
        cx.notify();
        true
    }

    /// `outer` with the menu's keys; it holds a [`Self::menu_box`].
    pub(crate) fn menu_keys(&self, outer: Div, cx: &mut Context<Self>) -> Div {
        outer
            .key_context(MENU)
            .track_focus(&self.menu_focus.all)
            .on_action(cx.listener(|editor, _: &MenuNext, window, cx| {
                editor.step_menu(false, window, cx);
            }))
            .on_action(cx.listener(|editor, _: &MenuPrevious, window, cx| {
                editor.step_menu(true, window, cx);
            }))
            .on_action(cx.listener(|editor, _: &MenuBack, window, cx| {
                editor.leave_flyout(window, cx);
            }))
            .on_action(cx.listener(|editor, _: &MenuClose, window, cx| {
                if !editor.leave_flyout(window, cx) {
                    editor.close_menus();
                    cx.notify();
                }
            }))
    }

    /// The surface of a menu; a press outside it and its flyout closes it.
    pub(crate) fn menu_box(&self, id: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        self.menu_surface(id)
            .track_focus(&self.menu_focus.menu)
            .on_mouse_down_out(cx.listener(|editor, event: &MouseDownEvent, _, cx| {
                let flyout = editor.menu.as_ref().is_some_and(|m| m.flyout.is_some());
                if !(flyout && editor.menu_focus.flyout_at.get().contains(&event.position)) {
                    editor.close_menus();
                    cx.notify();
                }
            }))
    }

    fn menu_surface(&self, id: &'static str) -> Stateful<Div> {
        let look = self.menu_look();
        div()
            .id(id)
            .occlude()
            .role(Role::Menu)
            // Not the text's I-beam.
            .cursor(CursorStyle::Arrow)
            .bg(look.bg)
            .border_1()
            .border_color(look.border)
            .rounded(px(6.))
            .shadow_md()
            .text_color(look.fg)
            .text_size(px(look.text))
            .flex()
            .flex_col()
    }

    /// A row of a menu: a click, Return or Space closes the menu and runs
    /// `run` with the text focused.
    pub(crate) fn menu_row(
        &self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let row = self.focus_row(id.into(), cx);
        self.menu_choice(row, label, cx, run)
    }

    /// Plain command rows share one translated name for display and accessibility.
    fn command_row(
        &self,
        id: &'static str,
        key: &'static str,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let label = self.ui_label(key);
        self.menu_row(id, label.clone(), cx, run).child(label)
    }

    /// A row the keys can stand on, outlined there and scrolled into view.
    fn focus_row(&self, id: ElementId, cx: &mut Context<Self>) -> Stateful<Div> {
        let look = self.menu_look();
        let focus = (self.menu_focus.rows.borrow_mut().entry(id.clone()))
            .or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
            .clone();
        div()
            .id(id)
            .role(Role::MenuItem)
            .track_focus(&focus)
            .relative()
            // The menu's height limit must not squeeze its rows.
            .flex_shrink_0()
            .px(px(9.))
            .py(px(2.))
            .border_1()
            .border_color(gpui::transparent_black())
            .hover(move |s| s.bg(look.hover))
            .focus_visible(move |s| s.bg(look.hover).border_color(look.keys()).rounded(px(4.)))
            .children(self.reveal_stops(vec![focus]))
    }

    /// Scrolls the menu to its parent once the keys reach one of `stops`.
    fn reveal_stops(&self, stops: Vec<FocusHandle>) -> Option<impl IntoElement + use<>> {
        let scroll = self.menu.as_ref()?.scroll.clone();
        let reveal = self.menu_focus.reveal.clone();
        let reveal = move |row: Bounds<Pixels>, window: &mut Window, _: &mut App| {
            if !stops.iter().any(|stop| stop.is_focused(window)) || !reveal.take() {
                return;
            }
            // With its border and the padding past the last row.
            let row = row.dilate(px(5.));
            let (view, at) = (scroll.bounds(), scroll.offset());
            let by =
                (view.top() - row.top()).max(px(0.)) + (view.bottom() - row.bottom()).min(px(0.));
            if by != px(0.) {
                scroll.set_offset(point(at.x, at.y + by));
                window.on_next_frame(|window, _| window.refresh());
            }
        };
        Some(gpui::canvas(reveal, |_, _, _, _| {}).absolute().inset_0())
    }

    fn menu_choice(
        &self,
        control: Stateful<Div>,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let choose = Rc::new(
            move |editor: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                cx.stop_propagation();
                editor.close_menus();
                window.focus(&editor.focus_handle, cx);
                run(editor, window, cx);
                cx.notify();
            },
        );
        let click = choose.clone();
        control
            .aria_label(label)
            .on_action(cx.listener(move |editor, _: &MenuChoose, window, cx| {
                choose(editor, window, cx);
            }))
            .on_click(cx.listener(move |editor, _, window, cx| click(editor, window, cx)))
    }

    /// A row that opens `to` beside the menu, under the pointer or by → and
    /// Return.
    fn flyout_row(
        &self,
        id: &'static str,
        label: &'static str,
        to: Flyout,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = self.menu_look();
        let open = self.menu.as_ref().is_some_and(|m| m.flyout == Some(to));
        let enter = move |editor: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            cx.stop_propagation();
            if let Some(menu) = editor.menu.as_mut() {
                menu.flyout = Some(to);
            }
            editor.menu_focus.from = window.focused(cx);
            window.focus(&editor.menu_focus.flyout, cx);
            // The next frame draws its rows, after this first callback.
            cx.on_next_frame(window, |_, window, cx| {
                cx.on_next_frame(window, |editor, window, cx| {
                    if editor.menu_focus.flyout.is_focused(window) {
                        editor.step_menu(false, window, cx);
                    }
                });
                cx.notify();
            });
            cx.notify();
        };
        let label = self.ui_label(label);
        self.focus_row(id.into(), cx)
            .aria_label(label.clone())
            .aria_expanded(open)
            .when(open, |s| s.bg(look.hover))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .child(label)
            .child(div().text_color(look.fg.opacity(0.6)).child("\u{203a}"))
            .on_action(cx.listener(move |editor, _: &MenuInto, window, cx| {
                enter(editor, window, cx);
            }))
            .on_action(cx.listener(move |editor, _: &MenuChoose, window, cx| {
                enter(editor, window, cx);
            }))
            .on_hover(cx.listener(move |editor, hovered: &bool, window, cx| {
                if *hovered
                    && let Some(menu) = editor.menu.as_mut()
                    && menu.flyout != Some(to)
                {
                    menu.flyout = Some(to);
                    // The row the keys were on goes with its flyout.
                    if editor.menu_focus.flyout.contains_focused(window, cx) {
                        window.focus(&editor.menu_focus.all, cx);
                    }
                    cx.notify();
                }
            }))
            .into_any_element()
    }

    /// The host's selection action as the first right-click item.
    fn selection_action_item(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let action = self.live_selection_action()?.clone();
        let label = self.ui_label(action.menu_label);
        let muted = self.menu_look().fg.opacity(0.55);
        let id = "menu-selection-action";
        let row = match action.disabled {
            None => self.menu_row(id, label.clone(), cx, |_, _, cx| {
                cx.emit(EditorEvent::SelectionAction);
            }),
            Some(_) => (div().id(id).flex_shrink_0())
                .px(px(10.))
                .py(px(3.))
                .text_color(muted),
        };
        Some(
            row.flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(16.))
                        .child(label)
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(muted)
                                .child(action.shortcut),
                        ),
                )
                .children(
                    action
                        .disabled
                        .map(|reason| div().text_size(px(11.)).child(self.ui_label(reason))),
                ),
        )
    }

    /// With a selection, B I U S <> across the menu's top, each toggling its
    /// marks on the selection.
    fn format_strip(&self, cx: &mut Context<Self>) -> Div {
        type Run = fn(&mut EditorState, &mut Window, &mut Context<EditorState>);
        let look = self.menu_look();
        let style = self.markdown_style.as_ref();
        let mono = style.map_or("monospace".into(), |s| s.mono.family.clone());
        let small = px(style.map_or(12., |s| (s.popover_text * 12. / 13.).round()));
        let formats: [(&'static str, &'static str, &'static str, bool, Run); 5] = [
            (
                "menu-fmt-bold",
                "B",
                "Bold",
                self.is_on(&Bold),
                |e, w, cx| e.bold(&Bold, w, cx),
            ),
            (
                "menu-fmt-italic",
                "I",
                "Italic",
                self.is_on(&Italic),
                |e, w, cx| e.italic(&Italic, w, cx),
            ),
            (
                "menu-fmt-underline",
                "U",
                "Underline",
                self.is_on(&Underline),
                |e, w, cx| e.underline(&Underline, w, cx),
            ),
            (
                "menu-fmt-strike",
                "S",
                "Strikethrough",
                self.is_on(&Strike),
                |e, w, cx| e.strike(&Strike, w, cx),
            ),
            (
                "menu-fmt-code",
                "<>",
                "Code",
                self.is_on(&Code),
                |e, w, cx| e.code(&Code, w, cx),
            ),
        ];
        let buttons: Vec<_> = (formats.into_iter().enumerate())
            .map(|(i, (id, sign, label, on, run))| {
                let label = self.ui_label(label);
                self.menu_choice(div().id(id).role(Role::Button), label, cx, run)
                    .track_focus(&self.menu_focus.formats[i])
                    .w(px(28.))
                    .h(px(24.))
                    .rounded(px(4.))
                    // The fill says the format is on; the keys draw a line.
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .focus_visible(move |s| s.border_color(look.keys()))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(on, |s| s.bg(look.hover))
                    .hover(move |s| s.bg(look.hover))
                    .map(|s| match i {
                        0 => s.font_weight(FontWeight::BOLD),
                        1 => s.italic(),
                        2 => s.underline(),
                        3 => s.line_through(),
                        _ => s.font_family(mono.clone()).text_size(small),
                    })
                    .child(sign)
            })
            .collect();
        let along = |by: usize| {
            move |editor: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                let formats = &editor.menu_focus.formats;
                if let Some(at) = formats.iter().position(|f| f.is_focused(window)) {
                    window.focus(&formats[(at + by) % formats.len()], cx);
                }
                cx.stop_propagation();
            }
        };
        let (next, last) = (along(1), along(4));
        div()
            .relative()
            .children(self.reveal_stops(self.menu_focus.formats.to_vec()))
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.))
            .px(px(6.))
            .py(px(4.))
            .on_action(cx.listener(move |editor, _: &MenuInto, w, cx| next(editor, w, cx)))
            .on_action(cx.listener(move |editor, _: &MenuBack, w, cx| last(editor, w, cx)))
            .children(buttons)
    }

    fn turn_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let now = self.block_kind_at(self.row_col(self.selected_range.start).0);
        (TurnKind::ALL.iter().enumerate())
            .map(|(i, &kind)| {
                let tick = if kind == now { "\u{2713}" } else { "" };
                let label = self.ui_label(kind.label());
                self.menu_row(("turn-kind", i), label.clone(), cx, move |editor, _, cx| {
                    editor.turn_into(kind, cx);
                })
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .child(div().w(px(12.)).flex_shrink_0().child(tick))
                .child(label)
                .into_any_element()
            })
            .collect()
    }

    /// The right-click menu: a flagged word's suggestions, the clipboard,
    /// and what the text under the pointer can become.
    pub(crate) fn context_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let DiagMenu {
            anchor,
            side,
            range,
            suggestions,
            suggesting,
            scroll,
            flyout,
            copy_action,
        } = self.menu.clone()?;
        let height = window.viewport_size().height;
        let (menu_corner, room) = match side {
            MenuSide::Pointer => (gpui::Anchor::TopLeft, height - EDGE),
            MenuSide::Caret(gpui::Anchor::BottomLeft) => (gpui::Anchor::BottomLeft, anchor.y),
            MenuSide::Caret(corner) => (corner, height - anchor.y),
        };
        let look = self.menu_look();
        let rule = || div().flex_shrink_0().h(px(1.)).bg(look.border);
        let group = || div().flex_shrink_0().flex().flex_col().py(px(4.));
        let edits = !self.read_only;
        let has_sel = !self.selected_range.is_empty();
        let count = suggestions.len();
        // A flagged word without rows yet says why: still looking, or none.
        let status = (count == 0 && !range.is_empty()).then_some(if suggesting {
            "Finding suggestions…"
        } else {
            "No suggestions"
        });
        // Host actions for the flagged word (Ignore, Add to dictionary).
        let word = self.content[range.clone()].to_string();
        let labels = match range.is_empty() {
            true => Vec::new(),
            false => self.diagnostic_actions.clone(),
        };
        let word_rows: Vec<_> = (labels.into_iter().enumerate())
            .map(|(i, label)| {
                let word = word.clone();
                let id = ("diagnostic-action", i);
                let label = self.ui_label(label);
                self.menu_row(id, label.clone(), cx, move |_, _, cx| {
                    cx.emit(EditorEvent::DiagnosticAction(i, word.clone()));
                })
                .child(label)
            })
            .collect();
        let rows: Vec<_> = (suggestions.into_iter().enumerate())
            .map(|(i, word)| {
                let (range, new) = (range.clone(), word.to_string());
                let id = ("suggestion-row", i);
                self.menu_row(id, word.clone(), cx, move |editor, window, cx| {
                    editor.apply_suggestion(range.clone(), &new, window, cx);
                })
                .child(word)
            })
            .collect();
        // A thin scrollbar thumb, shown when the window is too small for the
        // menu, so the scroll is visible.
        let (view_h, hidden) = (scroll.bounds().size.height, scroll.max_offset().y);
        let mut thumb_c =
            (self.markdown_style.as_ref()).map_or(rgba(0xffffff66).into(), |s| s.marker);
        thumb_c.a = 0.5;
        let thumb = (hidden > px(0.)).then(|| {
            let thumb_h = (view_h * (view_h / (view_h + hidden))).max(px(24.));
            div()
                .absolute()
                .top((view_h - thumb_h) * (-scroll.offset().y / hidden))
                .right(px(2.))
                .w(px(6.))
                .h(thumb_h)
                .rounded(px(3.))
                .bg(thumb_c)
        });
        // Cut and Copy need a selection; Paste always applies (the caret was
        // seated at the click when it landed outside the selection).
        let mut clipboard: Vec<Stateful<Div>> = Vec::new();
        if has_sel {
            if edits {
                let cut = |editor: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                    editor.cut(&Cut, window, cx)
                };
                clipboard.push(self.command_row("menu-cut", "Cut", cx, cut));
            }
            let copy = |editor: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                editor.copy(&Copy, window, cx)
            };
            clipboard.push(self.command_row("menu-copy", "Copy", cx, copy));
            // The host's copy item, e.g. "Replace 2 and Copy".
            if let Some(action) = copy_action {
                let label = action.label.clone();
                let run = move |editor: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                    // Only for the text and selection it was offered on.
                    if editor.revision() == action.revision
                        && editor.copy_selection_range() == action.range
                    {
                        cx.emit(EditorEvent::CopyAction {
                            range: action.range.clone(),
                            label: action.label.clone(),
                        });
                    }
                };
                clipboard.push(
                    self.menu_row("menu-copy-action", label.clone(), cx, run)
                        .debug_selector(|| "menu-copy-action".into())
                        .child(label),
                );
            }
            // Copy takes what shows; this, the marks and addresses. Text
            // shows names where the Markdown has their aliases: say so.
            let label = match self.shows_substitution_in(self.copy_range()) {
                true => "Copy Markdown with aliases",
                false => "Copy as Markdown",
            };
            let copy = |editor: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                editor.copy_markdown(window, cx)
            };
            clipboard.push(self.command_row("menu-copy-md", label, cx, copy));
        }
        if edits {
            let paste = |editor: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                editor.paste(&Paste, window, cx)
            };
            clipboard.push(self.command_row("menu-paste", "Paste", cx, paste));
            if self.selected_link().is_some() || (has_sel && self.can_link()) {
                let link = |_: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                    cx.emit(EditorEvent::EditLink)
                };
                clipboard.push(self.command_row("menu-link", "Link…", cx, link));
            }
        }
        // In a table its own commands stand where Turn into would. A
        // selection that runs over a table's edge gets neither: they would
        // act on one end of it.
        let cell = self.caret_table_cell_pos();
        let block_rows = match cell {
            _ if self.selection_leaves_table() => vec![],
            Some((row, col, _)) => {
                let (of_row, of_column) = (TablePart::Row(row), TablePart::Column(row, col));
                vec![
                    self.flyout_row("menu-row", "Row", Flyout::Table(of_row), cx),
                    self.flyout_row("menu-column", "Column", Flyout::Table(of_column), cx),
                    self.table_item(TableAction::CopyTable, cx),
                    self.table_item(TableAction::DeleteTable, cx),
                ]
            }
            None => vec![self.flyout_row("menu-turn-into", "Turn into", Flyout::TurnInto, cx)],
        };
        let host_item = self.selection_action_item(cx);
        let strip = (edits && has_sel).then(|| self.format_strip(cx));
        // Beside its row, on the side with room.
        let below = match flyout {
            Some(Flyout::Table(TablePart::Row(_))) => 3.,
            Some(Flyout::Table(TablePart::Column(..))) => 2.,
            _ => 0.,
        };
        let left = anchor.x + px(400.) > window.viewport_size().width;
        let flyout_rows = flyout.map(|flyout| match flyout {
            Flyout::TurnInto => self.turn_rows(cx),
            Flyout::Table(part) => self.table_items(part, cx),
        });
        let flyout = flyout_rows.map(|rows| {
            let at = self.menu_focus.flyout_at.clone();
            let surface = self
                .menu_surface("menu-flyout")
                .track_focus(&self.menu_focus.flyout)
                .min_w(px(140.))
                .py(px(4.))
                .children(rows)
                .child(
                    gpui::canvas(move |bounds, _, _| at.set(bounds), |_, _, _, _| {})
                        .absolute()
                        .inset_0(),
                );
            // From a point beside the clipped menu and out of flow, so it
            // can't grow the anchored bounds and move the menu from the
            // window's edge; itself kept in the window.
            let corner = match left {
                true => gpui::Anchor::BottomRight,
                false => gpui::Anchor::BottomLeft,
            };
            div()
                .absolute()
                .map(|beside| match left {
                    true => beside.right(gpui::relative(1.)).mr(px(2.)),
                    false => beside.left(gpui::relative(1.)).ml(px(2.)),
                })
                // Its row's place, less what is scrolled out below.
                .bottom(px(below * 24.) - scroll.max_offset().y - scroll.offset().y)
                .child(
                    gpui::anchored()
                        .anchor(corner)
                        .snap_to_window_with_margin(EDGE)
                        .child(surface),
                )
        });
        let has_host = host_item.is_some();
        let has_words = !word_rows.is_empty();
        let menu = self
            .menu_box("context-menu", cx)
            .relative()
            .min_w(px(150.))
            // Clip rows + thumb to the rounded box.
            .overflow_hidden()
            .child(
                div()
                    .id("context-menu-rows")
                    .max_h(room - EDGE - px(2.))
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .flex()
                    .flex_col()
                    .children(host_item.map(|item| group().child(item)))
                    .children(has_host.then(rule))
                    .children(strip)
                    .children((edits && has_sel).then(rule))
                    .children((count > 0).then(|| group().children(rows)))
                    .children(status.map(|label| {
                        div()
                            .flex_shrink_0()
                            .px(px(10.))
                            .py(px(7.))
                            .text_color(look.fg.opacity(0.55))
                            .child(self.ui_label(label))
                    }))
                    .children((count > 0 || status.is_some()).then(rule))
                    .children(has_words.then(|| group().children(word_rows)))
                    .children(has_words.then(rule))
                    .child(group().children(clipboard))
                    .children(edits.then(rule))
                    .children(edits.then(|| group().children(block_rows))),
            )
            .children(thumb);
        // On a window-space top layer that takes the pointer, so a scroll
        // over it doesn't scroll the page.
        Some(gpui::deferred(
            gpui::anchored()
                .anchor(menu_corner)
                .position(anchor)
                .snap_to_window_with_margin(EDGE)
                .child(
                    self.menu_keys(div(), cx)
                        .relative()
                        .children(flyout)
                        .child(menu),
                ),
        ))
    }

    /// An inline image's right-click menu: Delete, anchored at the click.
    pub(crate) fn image_menu_popup(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let (line, anchor) = self.image_menu?;
        let label = "Delete image";
        let delete = move |editor: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            editor.delete_image_row(line, cx)
        };
        let row = self.command_row("image-menu-delete", label, cx, delete);
        let menu = self
            .menu_box("image-menu", cx)
            .min_w(px(140.))
            .overflow_hidden()
            .py(px(4.))
            .child(row);
        Some(gpui::deferred(
            gpui::anchored()
                .position(anchor)
                .snap_to_window_with_margin(EDGE)
                .child(self.menu_keys(div(), cx).child(menu)),
        ))
    }
}
