//! The window's view: its render, with the content card beside the sidebar.
use super::{
    Back, Close, Forward, Import, PasteAiResponse, PseudonymizeClipboard, RESIZE_GRIP,
    RestoreClipboard, RetryDocument, SwitchDocument, SwitchDocumentBack, ToggleNotices, Workspace,
    activate_for_drop, home, notices, palette, text, window_title,
};
use crate::review::PiiApplyAll;
use crate::ui::MenuPanel;
use crate::ui::{self, style};
use gpui::{AnyElement, Context, Window, div, prelude::*, px};

impl Workspace {
    /// The active document, unless a page or Settings covers it.
    pub(super) fn shown_view(
        &self,
        cx: &gpui::App,
    ) -> Option<gpui::Entity<crate::document::DocumentView>> {
        if self.showing_overview(cx) || self.settings.read(cx).open || self.welcome.is_some() {
            return None;
        }
        self.active_view()
    }

    /// The document whose Replies button is available, including while
    /// the palette is choosing an action for it.
    pub(super) fn replies_view(
        &self,
        cx: &gpui::App,
    ) -> Option<gpui::Entity<crate::document::DocumentView>> {
        self.shown_view(cx)
            .filter(|view| view.read(cx).can_copy_markdown())
    }

    /// The sidebar and the side panel fold where both would squeeze the
    /// text; in a small window the one opened last shows. Returns whether
    /// the sidebar folded now.
    pub(super) fn fold_panes(&mut self, window: &Window, cx: &Context<Self>) -> bool {
        let view = self.active_view().filter(|_| !self.showing_overview(cx));
        let view = view.as_ref().map(|view| (view.entity_id(), view.read(cx)));
        let panel = view
            .as_ref()
            .filter(|(_, view)| !self.sidebar.focus() && view.panel_wanted());
        let settled = self.sidebar.settle(
            window.viewport_size().width / px(1.),
            view.as_ref().map(|(id, _)| *id),
            view.is_some_and(|(_, view)| view.pair().is_some()),
            self.page_width_wanted(),
            panel.map(|(_, view)| crate::workspace::sidebar::state::SidePanel {
                width: crate::document::DocumentView::panel_width_in,
                aside: view.panel_aside(),
            }),
            self.settings.read(cx).open,
        );
        if let Some((_, view)) = view {
            view.set_panel_width(settled.panel_width);
            if !self.settings.read(cx).open {
                view.set_panel_aside(settled.panel_aside);
            }
        }
        settled.collapsed
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Collapsed by a narrowing window, the list's focus moves to the
        // title row's toggle, as a collapse by the toggle does.
        let temporary = self.sidebar.temporary();
        let collapsed = self.fold_panes(window, cx);
        if !self.settings.read(cx).open && !self.sidebar.drag_reveal() {
            if (collapsed || (temporary && self.sidebar.visible()))
                && self.focus_regions.sidebar().contains_focused(window, cx)
            {
                window.focus(&self.sidebar_controls.toggle_focus, cx);
            }
            self.restore_rail_focus(window, cx);
        }
        if !self.sidebar.compact() || self.sidebar.temporary() {
            self.sidebar_controls.hovered = None;
        }
        self.sync_more_pressed(cx);
        // The move menu goes with the document it was opened for.
        if let Some(tab) = self.sidebar_controls.move_menu
            && (tab != self.tabs.active() || self.showing_overview(cx))
        {
            self.sidebar_controls.document_menu = None;
            self.sidebar_controls.move_menu = None;
        }
        // A finished edge drag saves the width it left.
        if !cx.has_active_drag() && self.sidebar.resizing() {
            self.end_sidebar_resize(window, cx);
        }
        if !cx.has_active_drag()
            && let Some(width) = self.sidebar.end_panel_resize()
        {
            let _ = self.update_general(move |general| general.panel_width = Some(width), cx);
        }
        self.note_region_focus(window, cx);
        // A finished or abandoned OS drag leaves no insertion line.
        if !cx.has_active_drag()
            && (self.sidebar.dragging() || self.sidebar_controls.hover_reveal.is_some())
        {
            self.clear_file_drag(cx);
        }
        let theme = self.window.theme.get();
        let palette = theme.pdf_style();
        let home = self.showing_overview(cx);
        let title = self
            .active_view()
            .filter(|_| !home)
            .map(|view| view.read(cx).window_title())
            .unwrap_or_else(|| "mdoc".into());
        let title = window_title(title, mdoc_store::app_paths::dev_profile().is_some());
        if title != self.window.window_title {
            window.set_window_title(&title);
            self.window.window_title = title;
        }
        // Keep the Window list current. A language change alone waits
        // for the picker to settle, including during first-run setup.
        let views = self.live_view_items(cx);
        let language = crate::i18n::Language::active();
        if views != self.window.live_view_menu
            || (self.window.menu_language != language
                && !self.settings.read(cx).changing_language())
        {
            self.window.menu_language = language;
            self.window.live_view_menu = views.clone();
            cx.defer(move |cx| crate::commands::menus::set_live_views(&views, cx));
        }
        if !cx.has_active_drag() && self.home.drop.is_some() && !self.home.drop_held() {
            self.home.drop = None;
        }
        // Notices wait behind the header's bell; a new one opens it, and so
        // does a locked or unavailable Vault. A Vault sealed with another key
        // waits behind it: Home asks for its recovery key.
        // Not while the welcome shows: it has no bell, and says itself what
        // a declined Keychain means (review of #1925, finding 3).
        if self.welcome.is_none() {
            let (locked, needed) = self.vault_notice();
            self.notices.set_recovery_nudge(self.recovery_nudge());
            let (notices, effect) = self.notices.count(locked, needed);
            if let Some(effect) = effect {
                self.carry_out_notices(effect);
            }
            self.window.title.notices.set(notices);
        }
        // A crash report says what the window showed (no text, no names).
        crate::app::crash::note_state(text::crash_state(
            (!home).then(|| {
                self.active_view()
                    .map(|v| v.read(cx).crash_state(cx))
                    .unwrap_or_default()
            }),
            self.tabs.len(),
            self.sidebar.choice().unwrap_or(true),
            theme,
            self.palette.palette.is_some(),
        ));
        // Leave 12 pt after navigation, even when a narrow Mac sidebar
        // doesn't cover the whole group. Headers already have 16 pt padding.
        self.window.title.detached.set(!self.sidebar.visible());
        self.window.title.outline.set(self.outline_shown(cx));
        // Move only the title clear of the temporary panel. Keep the
        // reader and the choice of toolbar rows at their original width.
        let left = style::TRAFFIC_LIGHT_INSET + style::WORKSPACE_NAV_WIDTH + 12.;
        let inset = (left - self.sidebar.reserved() - 16.).max(0.);
        let clear = inset.max(self.sidebar.width() - self.sidebar.reserved());
        self.window.title.inset.set(if self.sidebar.temporary() {
            clear
        } else {
            inset
        });
        self.window
            .title
            .toolbar_inset
            .set(if self.sidebar.focus() { inset } else { clear });
        div()
            .track_focus(&self.window.focus)
            .key_context("Workspace")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.window_ground())
            .map(|root| super::welcome::guard(root, cx))
            .child(self.navigation_mouse(cx))
            .when(
                self.outline_view(cx).is_some() && !self.modal_open(cx),
                |root| {
                    root.on_action(cx.listener(|this, _: &super::ToggleOutline, window, cx| {
                        this.toggle_outline(window, cx);
                    }))
                },
            )
            .on_action(cx.listener(|this, _: &Back, window, cx| {
                this.navigate(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Forward, window, cx| {
                this.navigate(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ui::NextRegion, window, cx| {
                this.cycle_with_toasts(false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ui::PreviousRegion, window, cx| {
                this.cycle_with_toasts(true, window, cx)
            }))
            // Replies is also available when focus is in the Library.
            .when_some(
                self.replies_view(cx).filter(|_| !self.modal_open(cx)),
                |root, view| {
                    root.on_action(move |_: &crate::document::ShowReplies, window, cx| {
                        view.update(cx, |view, cx| view.show_replies(window, cx));
                    })
                },
            )
            // From the Library, where no document hears it.
            .on_action(
                cx.listener(|this, _: &crate::document::GoToNames, window, cx| {
                    if !this.modal_open(cx)
                        && let Some(view) =
                            this.active_view().filter(|_| !this.showing_overview(cx))
                    {
                        view.update(cx, |view, cx| view.go_to_names(window, cx));
                    }
                }),
            )
            .on_action(cx.listener(|this, _: &ui::FocusEditor, window, cx| {
                this.escape_to_editor(window, cx)
            }))
            .on_action(cx.listener(|this, _: &notices::CloseNotices, window, cx| {
                if this.window.title.notices_open.get() {
                    this.close_notices(window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &ui::SidebarPrevious, window, cx| {
                this.tree_step(-1, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &ui::SidebarNext, window, cx| this.tree_step(1, window, cx)),
            )
            .on_action(cx.listener(|this, _: &ui::SidebarDelete, window, cx| {
                this.tree_delete_focused(window, cx)
            }))
            .on_action(cx.listener(|this, _: &ui::SidebarCollapse, window, cx| {
                this.tree_fold(false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ui::SidebarExpand, window, cx| {
                this.tree_fold(true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ui::SidebarExtendUp, window, cx| {
                this.tree_extend(-1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ui::SidebarExtendDown, window, cx| {
                this.tree_extend(1, window, cx)
            }))
            .text_color(palette.header_fg)
            .on_action(cx.listener(|this, _: &palette::OpenPalette, window, cx| {
                this.open_palette(window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &home::ShowHome, window, cx| this.show_home(window, cx)),
            )
            .on_action(cx.listener(
                |this, _: &palette::shortcuts_ui::ShowShortcuts, window, cx| {
                    this.toggle_shortcuts(window, cx)
                },
            ))
            .on_action(cx.listener(|this, _: &home::PasteAsNewTab, window, cx| {
                this.paste_as_new_tab(window, cx)
            }))
            .on_action(cx.listener(|this, _: &ToggleNotices, _, cx| {
                this.window
                    .title
                    .notices_open
                    .set(!this.window.title.notices_open.get());
                cx.notify();
            }))
            .on_action(cx.listener(|this, action: &PiiApplyAll, window, cx| {
                if let Some(view) = this.active_view().filter(|_| !this.showing_overview(cx)) {
                    view.update(cx, |view, cx| view.apply_all_pii(action, window, cx));
                }
            }))
            .on_action(cx.listener(|this, action: &mdoc_editor::Undo, window, cx| {
                if let Some(view) = this.history_document(window, cx) {
                    view.update(cx, |view, cx| {
                        view.editor
                            .update(cx, |editor, cx| editor.undo(action, window, cx));
                    });
                }
            }))
            .on_action(cx.listener(|this, action: &mdoc_editor::Redo, window, cx| {
                if let Some(view) = this.history_document(window, cx) {
                    view.update(cx, |view, cx| {
                        view.editor
                            .update(cx, |editor, cx| editor.redo(action, window, cx));
                    });
                }
            }))
            // Home's clipboard actions need a document; documents handle them first.
            .on_action(cx.listener(|this, action: &PasteAiResponse, window, cx| {
                if let Some(view) = this.clipboard_document(text::PASTE_AI_REPLY, window, cx) {
                    view.update(cx, |view, cx| view.paste_ai_response(action, window, cx));
                }
            }))
            .on_action(
                cx.listener(|this, action: &PseudonymizeClipboard, window, cx| {
                    if let Some(view) =
                        this.clipboard_document(text::PSEUDONYMIZE_CLIPBOARD, window, cx)
                    {
                        view.update(cx, |view, cx| {
                            view.pseudonymize_clipboard(action, window, cx)
                        });
                    }
                }),
            )
            .on_action(cx.listener(|this, action: &RestoreClipboard, window, cx| {
                if let Some(view) = this.clipboard_document(text::RESTORE_CLIPBOARD, window, cx) {
                    view.update(cx, |view, cx| view.restore_clipboard(action, window, cx));
                }
            }))
            .on_drag_move(cx.listener(
                |this, event: &gpui::DragMoveEvent<gpui::ExternalPaths>, _, cx| {
                    this.home_drag(event, cx)
                },
            ))
            // Nothing is open or closed: Close returns to Home, and the view
            // stays live for its undo and scroll.
            .on_action(cx.listener(|this, _: &Close, window, cx| {
                if !this.quit_flow.quitting() && !this.showing_home(cx) {
                    this.show_home(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Import, window, cx| {
                if let Some(view) = this.active_view() {
                    view.update(cx, |view, cx| view.import(&Import, window, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &SwitchDocument, window, cx| {
                this.switch_document(false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &SwitchDocumentBack, window, cx| {
                this.switch_document(true, window, cx)
            }))
            // Esc closes Notices first, wherever focus is: a drop's notice
            // opens while the document keeps focus.
            .capture_action(cx.listener(|this, _: &mdoc_editor::Dismiss, window, cx| {
                if this.window.title.notices_open.get() {
                    this.close_notices(window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|this, _: &ui::NextControl, window, cx| {
                this.tab_from_window(false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ui::PreviousControl, window, cx| {
                this.tab_from_window(true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &RetryDocument, window, cx| {
                if let Some(tab) = this.tabs.get(this.tabs.active())
                    && let Some(document) = tab.record().document()
                {
                    this.load_document(tab.id(), document, tab.record().clone(), window, cx);
                }
            }))
            .when_some(
                self.sidebar_controls.document_menu.clone(),
                |view, (id, position)| {
                    view.child(
                        // Above the sidebar reveal it was opened from.
                        ui::popover(
                            ui::Placement {
                                corner: (self.sidebar_controls.move_menu_right)
                                    .then_some(gpui::Anchor::TopRight),
                                position: Some(position),
                                margin: Some(px(8.)),
                            },
                            1,
                            ui::panel("document-context-menu", self.window.theme.get())
                                .when(cfg!(test), |v| {
                                    v.debug_selector(|| "document-context-menu".into())
                                })
                                .menu_focus(
                                    &self.menus.menu_focus,
                                    "UiPanel UiMenu MenuList",
                                    cx,
                                    |this, window, cx| this.close_document_menu(window, cx),
                                )
                                // A Project's name, typed, goes to its row.
                                .capture_key_down(cx.listener({
                                    let id = id.clone();
                                    move |this, event: &gpui::KeyDownEvent, window, cx| {
                                        this.type_move_row(&id, event, window, cx);
                                    }
                                }))
                                .tab_group()
                                .tab_stop(false)
                                .p_1()
                                .rounded(px(ui::tokens::RADIUS_CONTROL))
                                .menu_dismiss(cx, |this, _, _, cx| {
                                    this.sidebar_controls.document_menu = None;
                                    this.sidebar_controls.move_menu = None;
                                    cx.notify();
                                })
                                .children(self.document_menu_items(&id, window, cx)),
                            cx,
                        ),
                    )
                },
            )
            .children(self.project_list(cx))
            .children(self.switcher_view(cx))
            .children(self.toasts_view(window, cx))
            .children(self.ai_prompt_view(window, cx))
            .children(self.object_menu_view(cx))
            .children(self.alias_menu_view(window, cx))
            .children(self.project_ask_menu(cx))
            .children(self.same_as_menu_view(window, cx))
            .children(self.scan_settings_view(window, cx))
            .children(self.folder_sheet_view(window, cx))
            .children(self.new_project_view(window, cx))
            .children(self.keychain_explainer(window, cx))
            // The welcome takes the window's place: nothing under it is
            // drawn, so neither Tab nor VoiceOver reaches it (#1437).
            .map(|v| match self.welcome_view(window, cx) {
                Some(welcome) => v.child(welcome),
                None => v.child(
                    div()
                        .flex()
                        .flex_1()
                        .min_h_0()
                        .child(self.sidebar(window, cx))
                        .child(self.card(home, window, cx)),
                ),
            })
            .children(self.panel_grip(window, cx))
            .children(self.notices_view(window, cx))
            .children(self.palette_view(cx))
            .children(self.shortcuts_view(window, cx))
    }
}

/// A drag of the side panel's edge.
#[derive(Clone)]
struct PanelResize;

impl Render for PanelResize {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

impl Workspace {
    /// The side panel's edge, as the sidebar's: it drags the panel's width.
    fn panel_grip(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let view = self
            .active_view()
            .filter(|_| !self.showing_overview(cx) && self.welcome.is_none())?;
        let panel = view.read(cx).panel_bounds(window)?;
        let sliding = self.sidebar.sliding(std::time::Instant::now());
        (!sliding).then(move || {
            div()
                .id("panel-resize")
                .absolute()
                // Beside the text's scroll bar, not over it.
                .left(panel.left() - px(1.))
                .top(panel.top() + px(style::HEADER_HEIGHT))
                .bottom_0()
                .w(px(2. * RESIZE_GRIP))
                .cursor_col_resize()
                .on_drag(PanelResize, |drag, _, _, cx| {
                    cx.stop_propagation();
                    cx.new(|_| drag.clone())
                })
                .on_drag_move(cx.listener(
                    move |this, event: &gpui::DragMoveEvent<PanelResize>, window, cx| {
                        let Some(view) = this.active_view() else {
                            return;
                        };
                        let width = (panel.right() - event.event.position.x) / px(1.);
                        let view = view.read(cx).chrome_width(window);
                        // Beside the sidebar it stops where that would hide.
                        let width = match this.sidebar.visible() {
                            true => width.min((view - crate::workspace::MIN_TEXT).floor()),
                            false => width,
                        };
                        let width =
                            crate::document::DocumentView::panel_width_in(view, Some(width));
                        this.sidebar.resize_panel_to(width);
                        cx.notify();
                    },
                ))
        })
    }

    /// Settings as a page: the title bar, then the Panel, which lists its
    /// categories itself while the sidebar is collapsed (#1430).
    fn settings_page_view(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.window.theme.get();
        let detached = self.window.title.detached.get();
        let inline = !self.sidebar.visible();
        self.settings
            .update(cx, |panel, _| panel.inline_list = inline);
        let bar = ui::title_drag(
            div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .h(px(style::HEADER_HEIGHT))
                .pl(px(16. + self.window.title.inset.get()))
                .pr_2()
                .gap_2()
                .when(detached, |v| {
                    v.h(px(style::CARD_MARGIN + style::HEADER_HEIGHT))
                        .pt(px(style::CARD_MARGIN))
                })
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY)),
            self.window.title.armed.clone(),
        )
        // The sidebar's heading names the page; without it, the bar does.
        .when(inline, |v| {
            v.child(crate::i18n::t(crate::settings::SETTINGS_TITLE))
        })
        .child(div().flex_1())
        .children(
            ui::notice_bell(&self.window.title, theme).map(|bell| ui::no_drag(div().child(bell))),
        );
        let header = ui::title_bar(bar, None, window, theme);
        let body = div().flex_1().min_h_0().child(self.settings.clone());
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(if detached {
                ui::card_surface(
                    div().flex_1().min_h_0().flex().flex_col().child(body),
                    theme,
                )
                .into_any_element()
            } else {
                body.into_any_element()
            })
            .into_any_element()
    }
    /// The inset content card on the window ground: workspace bars,
    /// then Home or the active document.
    pub(super) fn card(
        &mut self,
        home: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.window.theme.get();
        let content = if self.settings.read(cx).open {
            self.settings_page_view(window, cx)
        } else if self.reply_page.is_some() {
            self.reply_page_view(window, cx)
        } else if self.project_ui.page.is_some() {
            self.project_page(window, cx)
        } else if home {
            self.home_view(window, cx)
        } else {
            match self.active_view() {
                // While the sidebar slides, the document beside it reuses its
                // last frame unless it changed itself: only a view
                // notified on its own redraws, so this holds only for the
                // slide, never as the document's steady state.
                Some(active)
                    if self.sidebar.sliding(std::time::Instant::now()) && !cx.reduce_motion() =>
                {
                    active
                        .cached(gpui::StyleRefinement::default().size_full())
                        .into_any_element()
                }
                Some(active) => active.into_any_element(),
                None => div().into_any_element(),
            }
        };
        // One flat surface, no frame inside a frame: beside the sidebar a
        // hairline divides them and the view's header lines up with the
        // sidebar's; collapsed, the view's header fills the title row.
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(theme.pdf_style().bg)
            .when(self.sidebar.visible(), |v| {
                v.pt(px(style::CARD_MARGIN))
                    .border_l_1()
                    .border_color(theme.card_border())
            })
            .child(
                div()
                    .id("content-card")
                    .size_full()
                    .flex()
                    .flex_col()
                    .when(home && self.project_ui.page.is_none(), |v| {
                        v.on_drop(
                            cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                                this.home.drop = None;
                                activate_for_drop(window, cx);
                                this.open_paths(paths.paths().to_vec(), window, cx);
                            }),
                        )
                    })
                    .child(div().flex_1().min_h_0().child(content)),
            )
            .into_any_element()
    }
}
