//! Document title, outbound actions and Replies, the reading and review
//! controls, and the tab's F6 regions.
use super::DocumentView;
use crate::commands::table;
use crate::document::text;
use crate::document::{Inspector, ReadingView};
use crate::i18n::t;
use crate::review::shown::Kind;
use crate::{
    document::spelling::ToggleDocumentSpelling,
    review::PiiApplyAll,
    ui,
    ui::{style, tokens},
    workspace::{
        self, CancelProjectName, ConfirmProjectName, Import, Open, ProjectEvent, TabEvent,
        ToggleTheme,
    },
};
use gpui::{App, Context, Focusable, Window, div, prelude::*, px};

/// A press on Replace so soon after it took another button's place.
const TOO_SOON: std::time::Duration = std::time::Duration::from_millis(500);

/// The next review action or progress beside the reading controls.
enum Primary {
    None,
    Convert,
    Pseudonymize,
    Scanning,
    Apply(usize),
    Replaced,
}

impl DocumentView {
    pub(crate) fn chrome_width(&self, window: &Window) -> f32 {
        let width = f32::from(self.view_bounds.get().size.width);
        if width > 0. {
            width
        } else {
            f32::from(window.viewport_size().width) - 40.
        }
    }

    /// The centered start view over an empty Markdown tab. It has no
    /// hitbox of its own, so clicks outside the button reach the editor.
    pub(super) fn empty_page(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = self.theme.get();
        let p = theme.pdf_style();
        let accent = theme.accent();
        let shortcut = if cfg!(target_os = "macos") {
            "⌘O"
        } else {
            "Ctrl+O"
        };
        let body = match self.file_drag {
            Some(true) => div()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_TITLE))
                .text_color(accent)
                .child(t(text::DROP_TO_OPEN))
                .into_any_element(),
            Some(false) => div()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_TITLE))
                .text_color(p.header_muted)
                .child(t(text::NO_SUPPORTED_FILES))
                .into_any_element(),
            None => div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .child(
                    ui::primary_button("empty-page-open", t(text::OPEN_FILES), theme, true)
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_4()
                        .py_2()
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_LEAD))
                        .child(div().opacity(0.7).child(shortcut))
                        .when(cfg!(test), |v| {
                            v.debug_selector(|| "empty-page-open".into())
                        })
                        .on_click(cx.listener(|this, _, window, cx| this.open(&Open, window, cx))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .text_center()
                        .px_4()
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                        .text_color(p.header_muted)
                        .child(mdoc_import::import::supported_formats())
                        .child(t(text::SELECT_SEVERAL)),
                )
                .child(
                    div()
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                        .text_color(p.header_muted)
                        .child(t(text::OR_JUST_START_TYPING)),
                )
                .child(local_note(theme))
                .into_any_element(),
        };
        div()
            .absolute()
            .inset_0()
            .m_2()
            .rounded(px(crate::ui::tokens::RADIUS_CARD))
            .flex()
            .items_center()
            .justify_center()
            .when(cfg!(test), |v| v.debug_selector(|| "empty-page".into()))
            .when(self.file_drag == Some(true), |v| {
                v.border_2().border_dashed().border_color(accent)
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .max_w(px(420.))
                    .px_4()
                    .text_center()
                    .child(
                        gpui::svg()
                            .data(include_bytes!("../../resources/ui/document.svg"))
                            .size(px(40.))
                            .text_color(if self.file_drag == Some(true) {
                                accent
                            } else {
                                p.header_muted
                            }),
                    )
                    .child(body),
            )
            .into_any_element()
    }

    /// The header's state-driven primary action.
    fn primary(&self, cx: &App) -> Primary {
        if self.lifecycle.source_only() {
            return if self.import.ocr_required().is_none()
                && self.import.password_prompt().is_none()
                && !self.import.auto_pending()
                && !self.import.busy()
            {
                Primary::Convert
            } else {
                Primary::None
            };
        }
        if !self.can_copy_markdown() {
            return Primary::None;
        }
        if self.pii.scanning() {
            return Primary::Scanning;
        }
        let empty = self.editor.read(cx).text().trim().is_empty();
        if self.search_due() && !empty {
            return Primary::Pseudonymize;
        }
        if self.pii.reviewing() && self.pii.shown().asked() > 0 {
            // Names, as the Review tab counts, never the places (#1314).
            return Primary::Apply(self.pending_name_count(cx));
        }
        if self.has_applied_aliases() {
            return Primary::Replaced;
        }
        if empty {
            return Primary::None;
        }
        Primary::Pseudonymize
    }

    fn find_from_toolbar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_names(window, cx);
        // The click removes the focused button, and the setup card has no
        // search field to focus.
        window.focus(&self.toolbar_region, cx);
    }

    fn apply_from_toolbar(
        &mut self,
        action: &PiiApplyAll,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.only_by_hand() {
            // Esc in the card goes back to the text.
            window.focus(&self.editor.read(cx).focus_handle(cx), cx);
        } else {
            // The shortcut and the click can both remove the focused button.
            window.focus(&self.toolbar_region, cx);
        }
        self.apply_all_pii(action, window, cx);
    }

    fn review_control(&self, narrow: bool, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let theme = self.theme.get();
        let modifier = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl+"
        };
        let primary = self.primary(cx);
        let since = &self.replace_since;
        match primary {
            Primary::Apply(_) if since.get().is_some() => {}
            Primary::Apply(_) => since.set(Some(cx.background_executor().now())),
            _ => since.set(None),
        }
        Some(match primary {
            Primary::None => return None,
            Primary::Scanning => self.scan_status(cx)?,
            Primary::Convert => {
                // After a failed conversion the same action is a retry; say so,
                // since a click that fails again changes nothing on screen.
                let label = if self.error.is_some() {
                    t(text::TRY_AGAIN)
                } else {
                    t(text::CONVERT_TO_MARKDOWN)
                };
                ui::filled_button("primary-convert", label, theme, true)
                    .whitespace_nowrap()
                    .when(cfg!(test), |v| {
                        v.debug_selector(|| "primary-convert".into())
                    })
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(Import), cx))
                    .into_any_element()
            }
            Primary::Pseudonymize => {
                ui::primary_button("primary-find", t(text::FIND_NAMES), theme, true)
                    .whitespace_nowrap()
                    .tooltip(crate::ui::style::tooltip(
                        crate::commands::shortcuts::tip(
                            t(text::FIND_NAMES_TO_REPLACE),
                            &crate::review::Pseudonymize,
                        ),
                        theme,
                    ))
                    .when(cfg!(test), |v| v.debug_selector(|| "Pseudonymize".into()))
                    .on_click(cx.listener(|this, _, window, cx| this.find_from_toolbar(window, cx)))
                    .into_any_element()
            }
            Primary::Apply(n) => {
                let label = match self.only_by_hand() {
                    true => text::review_names_label(self.pending_place_count()),
                    false => text::replace_names_label(n, self.pending_place_count()),
                };
                ui::control("primary-replace", "", theme, true)
                    .aria_label(label.clone())
                    .tooltip(style::tooltip(
                        crate::commands::shortcuts::tip(label.clone(), &PiiApplyAll),
                        theme,
                    ))
                    .flex()
                    .items_center()
                    .gap_1()
                    .flex_shrink(1.)
                    .min_w_0()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .border_1()
                    .border_color(theme.pdf_style().border)
                    .text_color(theme.proposed())
                    .child(
                        gpui::svg()
                            .data(ui::Icon::Attention.data())
                            .size(px(tokens::ICON))
                            .flex_shrink_0()
                            .text_color(theme.proposed()),
                    )
                    .child(div().min_w_0().truncate().child(label))
                    .when(cfg!(test), |v| v.debug_selector(|| "primary-apply".into()))
                    .when(!narrow, |v| v.child(ui::key_hint(format!("{modifier}↩"))))
                    .on_action(cx.listener(Self::apply_from_toolbar))
                    .on_click(cx.listener(|this, _, window, cx| {
                        // Meant for what stood here before.
                        let now = cx.background_executor().now();
                        let since = this.replace_since.get();
                        if since.is_none_or(|since| now.duration_since(since) < TOO_SOON) {
                            return;
                        }
                        this.apply_from_toolbar(&PiiApplyAll, window, cx)
                    }))
                    .into_any_element()
            }
            Primary::Replaced => {
                let names = self.applied_name_count(cx);
                let places = self.pii.shown().count(Kind::Replaced);
                let count = crate::i18n::localized(
                    "{names} names in {places} places",
                    &[("names", &names), ("places", &places)],
                    || match (names, places) {
                        (1, 1) => "1 name in 1 place".into(),
                        (1, _) => format!("1 name in {places} places"),
                        _ => format!("{names} names in {places} places"),
                    },
                );
                div()
                    .text_size(tokens::text(tokens::TEXT_SMALL))
                    .text_color(theme.pdf_style().header_muted)
                    .truncate()
                    .child(count)
                    .into_any_element()
            }
        })
    }

    /// Opening the destination never invokes Paste.
    pub(crate) fn show_replies(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menus(window, cx);
        self.inspector = Inspector::Share;
        self.open_inspector(window, cx);
        self.pii.dismiss_popup();
        let panel = self.replacements_focus();
        window.focus(&panel, cx);
    }

    pub(crate) fn can_outline(&self) -> bool {
        !self.lifecycle.source_only() && !self.lifecycle.unavailable() && !self.lifecycle.loading()
    }

    fn outline_button(&self, labeled: bool) -> ui::Control {
        let theme = self.theme.get();
        let active = self.title.outline.get();
        let label = t(table::OUTLINE.label);
        ui::header_icon_untipped("document-outline", label, ui::Icon::List, theme, active)
            .aria_toggled(active.into())
            .tooltip(style::tooltip(
                crate::commands::shortcuts::tip(label, &workspace::ToggleOutline),
                theme,
            ))
            .when(labeled, |button| {
                button
                    .w_auto()
                    .px_2()
                    .gap_1()
                    .whitespace_nowrap()
                    .child(label)
            })
            .on_click(|_, window, cx| {
                window.dispatch_action(Box::new(workspace::ToggleOutline), cx)
            })
    }

    /// Title and actions share the drag row until even the compact menu
    /// would crowd out the title. Reading controls have their own row.
    pub(super) fn header(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let theme = self.theme.get();
        let p = theme.pdf_style();
        // A source that didn't open still has its pane, which says why.
        let has_preview = self.preview.pdf().is_some()
            || self.preview.source().is_some()
            || self.preview.failed();
        let reviewable = self.can_show_replacements();
        let panel = if self.panel_drawn() {
            t(text::HIDE_REPLACEMENTS)
        } else {
            t(text::SHOW_REPLACEMENTS)
        };
        let name = self.title_in_view();
        // The traffic lights and navigation are in the inset when the sidebar
        // is hidden. Windows paints three caption buttons alongside this row.
        let captions = if cfg!(target_os = "windows") {
            3. * ui::tokens::CAPTION_BUTTON_WIDTH
        } else {
            0.
        };
        let room = self.chrome_width(window) - self.title.toolbar_inset.get() - captions;
        let document = self.can_copy_markdown();
        let ask = self.ask_shown();
        let show_panel = reviewable && self.reading_view() != ReadingView::Original;
        let width = |label: &'static str| {
            let mut run = window.text_style().to_run(label.len());
            run.font.weight = gpui::FontWeight::MEDIUM;
            f32::from(
                window
                    .text_system()
                    .shape_line(label.into(), tokens::text(tokens::TEXT_BODY), &[run], None)
                    .width,
            )
        };
        // Reserve the row padding, a draggable gap, Outline and enough of
        // the breadcrumb to recognise the document even in Large text.
        let icons = 1
            + usize::from(show_panel)
            + usize::from(self.title.notices.get() > 0)
            + usize::from(self.history.open);
        let title_room = if self.project_name_field.is_some() {
            212.
        } else {
            // Only borrow space actually left free by the temporary
            // Library reservation. In Focus the two insets are equal.
            let spare = self.title.toolbar_inset.get() - self.title.inset.get();
            128. - spare.clamp(0., 32.)
        };
        let icon_label = |label| width(label) + tokens::ICON + 24.;
        let menu_label = |label| width(label) + tokens::ICON_SMALL + 24.;
        let available = room
            - title_room
            - icons as f32 * (tokens::TOOL_HEIGHT + 4.)
            - icon_label(t(table::REPLIES.label));
        let copy = icon_label(t(table::COPY_FOR_AI.label));
        let compact = ask.is_some() && available < copy + menu_label(t("Ask AI"));
        let minimum = if compact {
            menu_label(t("Use with AI"))
        } else {
            copy
        };
        let stacked = document && available < minimum;
        let labeled = room >= 720.;
        // Right after Move to New Project the Project's name is ready to
        // edit here (#1313): Enter, Tab or a click away saves, Esc keeps it.
        let project =
            self.project
                .link()
                .cloned()
                .map(|link| match self.project_name_field.clone() {
                    Some(input) => ui::no_drag(
                        div()
                            .when(cfg!(test), |v| {
                                v.debug_selector(|| "header-project-name".into())
                            })
                            .flex()
                            .flex_shrink(1.)
                            .min_w(px(80.))
                            .w(px(200.))
                            .px_1()
                            .border_1()
                            .border_color(p.border)
                            .rounded(px(crate::ui::tokens::RADIUS_SMALL))
                            .bg(p.bg)
                            .text_color(p.header_fg)
                            .on_action(cx.listener(|_, _: &ConfirmProjectName, _, cx| {
                                cx.emit(TabEvent::Project(ProjectEvent::FinishRename {
                                    save: true,
                                }));
                                cx.stop_propagation();
                            }))
                            .on_action(cx.listener(|_, _: &CancelProjectName, _, cx| {
                                cx.emit(TabEvent::Project(ProjectEvent::FinishRename {
                                    save: false,
                                }));
                                cx.stop_propagation();
                            }))
                            .on_mouse_down_out(cx.listener(|_, _, _, cx| {
                                cx.emit(TabEvent::Project(ProjectEvent::FinishRename {
                                    save: true,
                                }));
                            }))
                            .child(input),
                    )
                    .into_any_element(),
                    None => div()
                        .flex_shrink(1.)
                        .min_w(px(24.))
                        .truncate()
                        .text_color(p.header_muted)
                        .child(link.name.clone())
                        .into_any_element(),
                });
        // Keep a long breadcrumb inside the space left by the toolbar.
        let crumb = div()
            .flex()
            // The title clips long names, but the Outline focus ring paints
            // outside its button, including at the end of a truncated title.
            .when(self.can_outline(), |v| {
                v.py(px(gpui_pdf::FOCUS_RING_OUTSET))
                    .pr(px(gpui_pdf::FOCUS_RING_OUTSET))
            })
            .when(self.project_name_field.is_none(), |v| v.overflow_hidden())
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .flex_shrink(1.)
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
            .when_some(
                project.filter(|_| self.project_name_field.is_some() || labeled),
                |v, project_name| {
                    v.child(project_name).child(
                        gpui::svg()
                            .data(ui::Icon::ChevronRight.data())
                            .size(px(12.))
                            .flex_shrink_0()
                            .text_color(p.header_muted),
                    )
                },
            )
            .child({
                // A long file name keeps its extension; hover shows it whole.
                let extension = extension(&name);
                div()
                    .id("document-name")
                    .min_w_0()
                    .truncate()
                    .when(!extension.is_empty(), |v| {
                        v.text_overflow(gpui::TextOverflow::Truncate(
                            format!("…\u{2009}{extension}").into(),
                        ))
                    })
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .tooltip(crate::ui::style::tooltip(name.to_string(), theme))
                    .child(name.to_string())
            })
            .when(self.can_outline(), |v| {
                v.child(ui::no_drag(
                    div().flex_shrink_0().child(self.outline_button(labeled)),
                ))
            })
            .when_some(self.left_out(), |v, line| {
                // The left-out line: quiet counts, never a warning.
                v.child(
                    div()
                        .id("left-out")
                        .when(cfg!(test), |v| v.debug_selector(|| "left-out".into()))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .min_w(px(16.))
                        .flex_shrink(2.)
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                        .text_color(p.header_muted)
                        // Without a role the label never reaches the
                        // accessibility tree, and the line truncates at the
                        // minimum window width (#948).
                        .role(gpui::Role::Label)
                        .aria_label(text::left_out(&line))
                        .child(div().flex_shrink_0().child("ⓘ"))
                        .child(div().min_w_0().truncate().child(line.clone()))
                        .tooltip(crate::ui::style::tooltip(line, theme)),
                )
            })
            // A control in the drag row takes its own clicks.
            .children(
                (self.reply_origin_line(cx))
                    .map(|line| ui::no_drag(div().flex_shrink_0().child(line))),
            );
        let controls =
            div()
                .flex()
                .items_center()
                .gap_1()
                .flex_shrink_0()
                .justify_end()
                .children(ui::notice_bell(&self.title, theme))
                .when(self.history.open, |v| v.child(self.history_button(cx)))
                .when(document, |v| {
                    let active = self.panel_drawn() && self.inspector == Inspector::Share;
                    v.child(self.outbound(ask, compact, minimum, window, cx))
                        .child(
                            ui::header_icon_untipped(
                                "header-replies",
                                t(table::REPLIES.label),
                                ui::Icon::Reply,
                                theme,
                                active,
                            )
                            .w_auto()
                            .px_2()
                            .gap_1()
                            .whitespace_nowrap()
                            .child(t(table::REPLIES.label))
                            .on_click(|_, window, cx| {
                                window.dispatch_action(table::REPLIES.action(), cx)
                            }),
                        )
                })
                .when(show_panel, |v| {
                    v.child(
                        ui::header_icon_untipped(
                            "header-panel",
                            panel,
                            ui::Icon::PanelRight,
                            theme,
                            self.panel_drawn(),
                        )
                        .tooltip(crate::ui::style::tooltip(
                            if self.panel_drawn() {
                                panel.into()
                            } else {
                                crate::commands::shortcuts::tip(panel, &crate::document::GoToNames)
                            },
                            theme,
                        ))
                        .when(cfg!(test), |v| v.debug_selector(|| "header-panel".into()))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_replacements_panel(window, cx)
                        })),
                    )
                })
                .child(self.more_button(cx));
        let detached = self.title.detached.get();
        let bar = ui::title_drag(
            div()
                .when(cfg!(test), |v| {
                    v.debug_selector(|| "document-toolbar".into())
                })
                .flex()
                .items_center()
                .gap_2()
                .min_h(px(style::HEADER_HEIGHT))
                .flex_shrink_0()
                .pl(px(16. + self.title.inset.get()))
                .pr_2()
                // In the title row (sidebar collapsed) it sits on the window
                // ground, level with the traffic lights; in the card it has a rule.
                .when(detached, |v| {
                    v.min_h(px(style::CARD_MARGIN + style::HEADER_HEIGHT))
                        .pt(px(style::CARD_MARGIN))
                })
                .when(!detached && !stacked, |v| {
                    v.border_b_1().border_color(p.border)
                }),
            self.title.armed.clone(),
        )
        .child(crumb.flex_1().min_w_0());
        let rule = (!detached).then_some(p.border);
        let mut header = div().flex().flex_col().flex_shrink_0();
        if stacked {
            header = header.child(ui::title_bar(bar, None, window, theme)).child(
                controls
                    .flex_wrap()
                    .mx_2()
                    .pb_2()
                    .when_some(rule, |v, color| v.border_b_1().border_color(color)),
            );
        } else {
            header = header.child(ui::title_bar(
                bar.child(ui::no_drag(controls)),
                rule,
                window,
                theme,
            ));
        }
        let narrow = self.chrome_width(window) < 640.;
        let review = self.review_control(narrow, cx);
        if document || review.is_some() {
            header = header.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_4()
                    .min_h(px(style::HEADER_HEIGHT))
                    .border_b_1()
                    .border_color(p.border)
                    .map(|v| match self.pair_shown(window) {
                        Some(pair) => v.child(self.pair_control(pair, cx)),
                        None => v
                            .children(self.view_switch(has_preview, narrow && has_preview, cx))
                            .children(self.compare_button(window, cx)),
                    })
                    .child(div().flex_1())
                    .children(review),
            );
        }
        header.into_any_element()
    }

    /// Text · Original · For AI: one radio group in the header. Original
    /// shows the file's pages in place of the text; For AI the text as it
    /// leaves, read-only. Narrow, it shows the chosen view alone.
    fn view_switch(
        &self,
        has_preview: bool,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if self.lifecycle.loading() || self.lifecycle.unavailable() || self.lifecycle.source_only()
        {
            return None;
        }
        let theme = self.theme.get();
        let current = self.reading_view();
        let views = [
            (ReadingView::Text, text::VIEW_TEXT),
            (ReadingView::Original, text::VIEW_ORIGINAL),
            (ReadingView::ForAi, text::VIEW_FOR_AI),
        ];
        let segment =
            |view: ReadingView, label: &'static str, cx: &mut Context<Self>| {
                ui::segment(label, view == current, theme)
                    .when(cfg!(test), |v| {
                        v.debug_selector(move || format!("view-{label}"))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.show_reading_view(view, window, cx)
                    }))
            };
        let shown: Vec<_> = views
            .into_iter()
            .filter(|(view, _)| *view != ReadingView::Original || has_preview)
            .collect();
        if narrow {
            // One compact control: the chosen view's name; a click moves on.
            let (next, _) = shown
                .iter()
                .cycle()
                .skip_while(|(view, _)| *view != current)
                .nth(1)
                .copied()
                .unwrap_or((ReadingView::Text, text::VIEW_TEXT));
            let label = shown
                .iter()
                .find(|(view, _)| *view == current)
                .map_or(text::VIEW_TEXT, |(_, label)| *label);
            return Some(
                ui::control(
                    "view-switch-compact",
                    format!("{} ▾", t(label)),
                    theme,
                    true,
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.show_reading_view(next, window, cx)
                    }),
                )
                .into_any_element(),
            );
        }
        Some(
            ui::segmented("view-switch", t(text::VIEW), theme)
                .mr_2()
                .children(
                    shown
                        .into_iter()
                        .map(|(view, label)| segment(view, label, cx)),
                )
                .into_any_element(),
        )
    }

    fn more_button(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = self.theme.get();
        let open = self.more_open;
        let bounds = self.more_bounds.clone();
        div()
            .relative()
            .child(
                gpui::canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .child(
                ui::header_menu_icon(
                    "header-more",
                    t(text::MORE_ACTIONS),
                    ui::Icon::More,
                    theme,
                    open,
                )
                .track_focus(&self.more_focus)
                .when(cfg!(test), |v| v.debug_selector(|| "header-more".into()))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.history.open = false;
                    this.ask.open = false;
                    this.ask.unfiled = None;
                    // The window draws the menu, the same one the sidebar
                    // row's right-click opens (#1431); a second press closes it.
                    let bounds = this.more_bounds.get();
                    cx.emit(TabEvent::Menu(gpui::point(bounds.right(), bounds.bottom())));
                    cx.notify();
                })),
            )
            .into_any_element()
    }

    /// Why Copy for AI and Paste AI reply are off, or `None` when they
    /// work. The menu shows it and screen readers hear it.
    pub(crate) fn alias_actions_reason(&self) -> Option<&'static str> {
        if self.lifecycle.source_only() {
            Some(t(text::CONVERT_FIRST))
        } else if !self.can_copy_markdown() {
            Some(t(text::AVAILABLE_ONCE_LOADED))
        } else if self.has_applied_aliases() {
            None
        } else if self.pii.shown().is_empty() {
            Some(t(text::PSEUDONYMIZE_FIRST))
        } else if self.pii.shown().asked() > 0 {
            Some(t(text::APPLY_REPLACEMENTS_FIRST))
        } else {
            // Every proposal was kept as the original.
            Some(t(text::NO_NAMES_REPLACED))
        }
    }

    /// Why Copy for AI is off, if it is: as for the alias actions, but a
    /// document scanned with nothing to replace may leave too, once the
    /// Vault's check passes.
    pub(crate) fn copy_for_ai_reason(&self) -> Option<&'static str> {
        let reason = self.alias_actions_reason()?;
        let scanned = self.pii.open().was_scanned();
        (self.lifecycle.source_only() || !self.can_copy_markdown() || !scanned).then_some(reason)
    }

    /// A refusal with a recovery step stays actionable. Paste requires
    /// aliases even when a scan made a zero-replacement copy eligible.
    pub(super) fn copy_disabled(&self, cx: &App) -> Option<&'static str> {
        self.copy_for_ai_reason()
            .filter(|_| self.copy_step(cx).is_none())
    }

    /// The shown document's own rows of its menu (#1431): what acts on its
    /// text. The window adds Move to… and Delete…, and draws the one menu
    /// its ⋯ and its sidebar row's right-click both open.
    pub(crate) fn menu_items(&self, view: gpui::WeakEntity<Self>, cx: &App) -> Vec<ui::MenuItem> {
        use ui::{Icon, MenuItem};
        let copy = self.can_copy_markdown() && !self.lifecycle.source_only();
        let has_text = copy && !self.editor.read(cx).text().is_empty();
        let alias_reason = self.alias_actions_reason();
        let aliases = copy && alias_reason.is_none();
        let copy_reason = self.copy_disabled(cx);
        // Notes live in the Inspector, beside the text.
        let notes = copy && self.notes_available();
        let spelling = !self.spelling_control_off();
        let spelling_on = spelling && !self.spelling.off_here();
        let misspelled = self.editor.read(cx).diagnostics().len();
        let on = |f: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let view = view.clone();
            move |window: &mut Window, cx: &mut App| {
                view.update(cx, |this, cx| f(this, window, cx)).ok();
            }
        };
        // A menu choice hands focus back to the document first, so the
        // action and the keys after it land there.
        let dispatch = |make: fn() -> Box<dyn gpui::Action>| {
            let view = view.clone();
            move |window: &mut Window, cx: &mut App| {
                view.update(cx, |this, cx| {
                    this.focus_text(window, cx);
                    window.dispatch_action(make(), cx);
                    cx.notify();
                })
                .ok();
            }
        };
        let mut items = vec![
            MenuItem::new(
                "more-copy-for-ai",
                Icon::Anonymous,
                t(table::COPY_FOR_AI.label),
                0,
                dispatch(table::COPY_FOR_AI.make),
            )
            .shortcut(table::COPY_FOR_AI.key())
            .enabled(copy_reason.is_none(), copy_reason),
            MenuItem::new(
                "more-paste-reply",
                Icon::Reply,
                t(table::PASTE_AI_REPLY.label),
                0,
                dispatch(table::PASTE_AI_REPLY.make),
            )
            .shortcut(table::PASTE_AI_REPLY.key())
            .enabled(aliases, alias_reason),
            MenuItem::new(
                "more-copy-markdown",
                Icon::Copy,
                t(table::COPY_MARKDOWN.label),
                1,
                dispatch(table::COPY_MARKDOWN.make),
            )
            .shortcut(table::COPY_MARKDOWN.key())
            .enabled(has_text, None),
            MenuItem::new(
                "more-export",
                Icon::Share,
                t(table::EXPORT_MARKDOWN.label),
                1,
                dispatch(table::EXPORT_MARKDOWN.make),
            )
            .shortcut(table::EXPORT_MARKDOWN.key())
            .enabled(copy, None),
            MenuItem::new(
                "more-notes",
                Icon::StickyNote,
                t(table::NOTES.label),
                2,
                on(|this, window, cx| this.show_notes(window, cx)),
            )
            .enabled(notes, None),
            MenuItem::new(
                "more-history",
                Icon::History,
                t(text::WHAT_YOU_DID),
                2,
                on(|this, window, cx| this.open_decision_history(window, cx)),
            ),
            MenuItem::new(
                "more-spelling",
                Icon::SpellCheck,
                if spelling_on && misspelled > 0 {
                    text::spelling_count(misspelled)
                } else {
                    t(text::SPELLING).into()
                },
                2,
                dispatch(|| Box::new(ToggleDocumentSpelling)),
            )
            .checked(spelling_on)
            .enabled(spelling, None),
            MenuItem::new(
                "more-rescan",
                Icon::Refresh,
                t(text::RESCAN),
                2,
                on(|this, window, cx| {
                    this.focus_text(window, cx);
                    this.start_pii_scan(cx);
                    window.refresh();
                }),
            )
            .enabled(copy && !self.pii.scanning(), None),
            MenuItem::new(
                "more-close",
                Icon::Close,
                t(table::CLOSE.label),
                3,
                dispatch(table::CLOSE.make),
            )
            .shortcut(table::CLOSE.key()),
        ];
        // Before the first scan the header's Find names is this action:
        // the menu doesn't offer it twice.
        if !self.names_looked_for() {
            items.retain(|item| item.id != "more-rescan");
        }
        items
    }

    /// Where keys go in an open document: its text, or the Original while it
    /// shows alone, because a hidden editor takes no key.
    pub(crate) fn text_focus(&self, cx: &App) -> gpui::FocusHandle {
        if self.reading_view() == crate::document::ReadingView::Original {
            self.preview_region.clone()
        } else {
            self.editor.read(cx).focus_handle(cx)
        }
    }

    /// Focus on the text, or on the document while only its source shows.
    pub(crate) fn focus_text(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.lifecycle.source_only() {
            window.focus(&self.focus, cx);
        } else {
            window.focus(&self.text_focus(cx), cx);
        }
    }

    /// Why this document can't move now, if it can't: what Move to… says.
    pub(crate) fn move_reason(&self) -> Option<&'static str> {
        if self.session.document.vault.is_none() {
            Some(t(text::ONLY_VAULT_DOCUMENTS_MOVE))
        } else if self.lifecycle.source_only() {
            Some(t(text::CONVERT_FIRST))
        } else if !self.lifecycle.ready() || self.lifecycle.loading() {
            Some(t(text::AVAILABLE_ONCE_LOADED))
        } else {
            None
        }
    }
}

/// Where the document is processed, explained on hover.
fn local_note(theme: crate::ui::style::Theme) -> impl IntoElement {
    let p = theme.pdf_style();
    let machine = if cfg!(target_os = "macos") {
        t(text::THIS_MAC)
    } else {
        t(text::THIS_COMPUTER)
    };
    let detail = text::runs_on(machine);
    div()
        .id("empty-page-local")
        .when(cfg!(test), |v| {
            v.debug_selector(|| "empty-page-local".into())
        })
        .mt_3()
        .flex()
        .items_center()
        .gap_1()
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
        .text_color(p.header_muted)
        .aria_label(text::stay_on_detail(machine, &detail))
        .tooltip(crate::ui::style::tooltip(detail, theme))
        .child(
            gpui::svg()
                .data(include_bytes!("../../resources/ui/lock.svg"))
                .size(px(13.))
                .text_color(p.header_muted),
        )
        .child(text::stay_on(machine))
}

impl DocumentView {
    pub(super) fn toggle_theme(&mut self, _: &ToggleTheme, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(workspace::TabEvent::ToggleTheme);
    }

    /// A Markdown tab with no content and no source shows the empty page.
    pub(super) fn shows_empty_page(&self, cx: &App) -> bool {
        !self.lifecycle.loading()
            && !self.lifecycle.unavailable()
            && !self.lifecycle.source_only()
            && self.session.source.is_none()
            && self.preview.source().is_none()
            && self.preview.attachment().is_none()
            && self.editor.read(cx).text().is_empty()
    }

    /// Zoom the Markdown text between 50% and 200% in 5% steps.
    pub(crate) fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        let zoom = ((zoom * 20.).round() / 20.).clamp(0.5, 2.);
        // Show the pill so keyboard zoom reports its level.
        if zoom != self.zoom {
            self.zoom = zoom;
            cx.notify();
        }
    }

    /// A plain click beside the text or below its last line: the caret goes to
    /// that line, or to the end, and the editor has the keyboard. Clicks on
    /// the text itself are the editor's own.
    pub(super) fn click_around_text(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(bounds) = self.editor.read(cx).painted_bounds() else {
            return;
        };
        let at = event.position;
        if at.y < bounds.top()
            || bounds.contains(&at)
            || event.modifiers.modified()
            || event.click_count > 1
        {
            return;
        }
        self.editor.update(cx, |editor, cx| {
            if at.y > bounds.bottom() {
                editor.set_cursor(editor.text().len(), cx);
            } else {
                editor.set_cursor_beside(at, window, cx);
            }
            editor.focus(window, cx);
        });
        // Ancestors that track focus would take it back on this same press.
        window.prevent_default();
    }

    /// Focus handles outside the toolbar whose controls count as the
    /// toolbar's region.
    pub(crate) fn toolbar_members(&self) -> [&gpui::FocusHandle; 3] {
        [
            &self.controls_region,
            &self.find_region,
            &self.switcher_region,
        ]
    }

    /// The document's F6 regions in order, each with whether it is a single
    /// focus target (the editor) rather than a group of controls.
    pub(crate) fn focus_regions(&self, cx: &App) -> Vec<(gpui::FocusHandle, bool)> {
        let (markdown, original) = self.panes_drawn.get();
        let mut regions = vec![(self.toolbar_region.clone(), false)];
        if markdown
            && !self.lifecycle.source_only()
            && !self.lifecycle.loading()
            && !self.lifecycle.unavailable()
            && !self.comparing_texts()
        {
            regions.push((self.editor.read(cx).focus_handle(cx), true));
        }
        if self.panel_drawn() {
            regions.push((self.replacements_focus(), false));
        }
        if self.preview.visible() && original {
            regions.push((self.preview_region.clone(), false));
            if self.preview.comments_shown(cx) {
                regions.push((self.comments_region.clone(), false));
            }
        }
        regions
    }
}

/// Preserve the extension as part of the ellipsis, in the same text run.
fn extension(name: &str) -> &str {
    (name.rfind('.'))
        .filter(|&dot| {
            let extension = &name[dot + 1..];
            dot > 0
                && (2..=5).contains(&extension.len())
                && extension.bytes().all(|b| b.is_ascii_alphanumeric())
        })
        .map_or("", |dot| &name[dot..])
}
