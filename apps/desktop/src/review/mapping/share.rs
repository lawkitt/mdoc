//! Inspector tabs, reply entry and saved answers.
use super::Selection;
use crate::i18n::{phrase, t};
use crate::review::text::{self, review_tab_label};
use crate::review::view::{counted, localized};
use crate::{
    document::{DocumentView, Inspector},
    review::{APPLIED_ID, KEPT_ID},
    ui,
    ui::style,
    ui::tokens,
};
use gpui::{AnyElement, App, Context, Focusable, Window, div, prelude::*, px};

impl DocumentView {
    /// Review | Replies | Notes, the Inspector's tabs.
    pub(crate) fn inspector_tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.get();
        let tabs = [
            ("inspector-review", Inspector::Review),
            ("inspector-share", Inspector::Share),
            ("inspector-notes", Inspector::Notes),
        ];
        let labels = [
            review_tab_label(self.pending_decision_count(cx)),
            t("Replies").into(),
            t(text::NOTES).into(),
        ];
        let tab = |(index, label): (usize, String)| {
            let (id, which) = tabs[index];
            let focus = self.share_focus(id.into(), true, cx);
            ui::text_tab(id, label, self.inspector == which, theme)
                .when(cfg!(test), move |v| v.debug_selector(move || id.into()))
                .track_focus(&focus)
                .flex_shrink_0()
                .on_key_down(
                    cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                        if event.keystroke.modifiers != gpui::Modifiers::none() {
                            return;
                        }
                        let next = match event.keystroke.key.as_str() {
                            "left" => (index + tabs.len() - 1) % tabs.len(),
                            "right" => (index + 1) % tabs.len(),
                            "down" if which == Inspector::Review && this.inspector == which => {
                                this.go_to_names(window, cx);
                                cx.stop_propagation();
                                return;
                            }
                            _ => return,
                        };
                        let (id, target) = tabs[next];
                        this.inspector = target;
                        window.focus(&this.share_focus(id.into(), true, cx), cx);
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.inspector = which;
                    window.focus(&focus, cx);
                    cx.notify();
                }))
        };

        ui::text_tabs("inspector-tabs", text::INSPECTOR, theme)
            .flex_shrink_0()
            .flex_wrap()
            .gap_x_3()
            .gap_y_1()
            .mx_3()
            .mt_2()
            .when(self.inspector == Inspector::Review, |row| row.mb_2())
            .children(labels.into_iter().enumerate().map(tab))
            .into_any_element()
    }

    // Scroll the outer pane on focus arrival. The reply editor keeps its
    // own inner scroll position and its existing single Tab stop.
    fn share_focus(&self, id: gpui::ElementId, enabled: bool, cx: &App) -> gpui::FocusHandle {
        self.pii
            .mapping
            .share_controls
            .borrow_mut()
            .entry(id)
            .or_insert_with(|| cx.focus_handle().tab_index(0))
            .clone()
            .tab_stop(enabled)
    }

    fn share_control(&self, control: ui::Control, enabled: bool, cx: &App) -> ui::Control {
        let id = gpui::Element::id(&control).expect("a Replies control has an id");
        let focus = self.share_focus(id, enabled, cx);
        ui::reveal_focus(
            control.track_focus(&focus),
            focus,
            self.pii.mapping.share_scroll.clone(),
        )
    }

    pub(super) fn share_panel(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.get();
        let aliases = self.has_applied_aliases();
        let link = self.project.link().cloned();
        ui::side_pane("identity-panel", theme)
            .when(cfg!(test), |v| v.debug_selector(|| "identity-panel".into()))
            .overflow_hidden()
            .key_context("IdentityPanel UiPanel UiMenu")
            .tab_group()
            .tab_stop(false)
            .track_focus(&self.pii.mapping.focus)
            .on_action(cx.listener(|this, _: &ui::CloseMenu, window, cx| {
                this.close_replacements(window, cx);
                cx.stop_propagation();
            }))
            .flex_shrink_0()
            .min_h_0()
            .flex()
            .flex_col()
            .text_size(tokens::text(tokens::TEXT_BODY))
            .w(self.replacements_panel_width(window))
            .child(self.inspector_tabs(cx))
            .child(
                div()
                    .id("share-body")
                    .track_scroll(&self.pii.mapping.share_scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_3()
                    .py_3()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .children(self.reply_guidance(aliases, cx))
                    .when(aliases || self.reply.exists(), |v| {
                        v.children(self.reply_section(window, cx))
                    })
                    .when(!self.saved_replies.is_empty(), |v| {
                        v.child(self.saved_answers(cx))
                    })
                    // The breadcrumb is plain text and can disappear at compact widths.
                    .when_some(link, |v, link| {
                        v.child(
                            ui::control("share-project-page", "", theme, true)
                                .map(|control| self.share_control(control, true, cx))
                                .when(cfg!(test), |v| {
                                    v.debug_selector(|| "share-project-page".into())
                                })
                                .aria_label(localized(
                                    "Open Project {name}",
                                    &[("name", &link.name)],
                                    || text::open_project(&link.name),
                                ))
                                .on_click(cx.listener(|_, _, _, cx| {
                                    cx.emit(crate::workspace::TabEvent::Project(
                                        crate::workspace::ProjectEvent::OpenPage,
                                    ))
                                }))
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(style::project_icon(theme))
                                .px_0()
                                .child(div().flex_1().min_w_0().child(phrase(
                                    "Replies are saved in “{name}”",
                                    &[("name", &link.name)],
                                )))
                                .flex_shrink_0(),
                        )
                    }),
            )
            .into_any_element()
    }

    /// A due whole-document scan may never run without a model. Only a
    /// completed search can clear this warning, even after replacements.
    fn reply_guidance(&self, aliases: bool, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let pending = self.pending_decision_count(cx);
        let applied = !self.pii.review.applied().is_empty();
        let scanning = self.pii.scanning();
        let scanned = self.names_searched();
        let unchecked = applied && !scanned;
        let left = if !applied {
            0
        } else if pending > 0 {
            pending
        } else {
            self.names_not_replaced(cx)
        };
        let warn = unchecked || left > 0;
        if aliases && !warn {
            return None;
        }
        let theme = self.theme.get();
        let help = if scanning {
            text::FINDING_NAMES
        } else if pending > 0 {
            text::CHOOSE_NAMES
        } else if !scanned {
            text::FIND_NAMES_FIRST
        } else {
            text::NO_REPLY_ALIASES
        };
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .items_start()
                .gap_1()
                .text_color(theme.pdf_style().header_muted)
                .when(unchecked, |v| {
                    v.child(
                        div()
                            .when(cfg!(test), |v| {
                                v.debug_selector(|| "replies-unchecked".into())
                            })
                            .child(t(text::UNCHECKED_DOCUMENT)),
                    )
                })
                .when(left > 0, |v| {
                    v.child(
                        div()
                            .when(cfg!(test), |v| {
                                v.debug_selector(|| "replies-written-out".into())
                            })
                            .child(counted(
                                "{n} names are still written out in the document.",
                                left,
                                text::not_replaced,
                            )),
                    )
                })
                .when(!aliases, |v| v.child(t(help)))
                .when(warn || (!scanning && (pending > 0 || !scanned)), |v| {
                    v.child(
                        ui::link_button(
                            "replies-review",
                            t(crate::commands::table::GO_TO_NAMES.label),
                            theme,
                            true,
                        )
                        .px_0()
                        .when(cfg!(test), |v| v.debug_selector(|| "replies-review".into()))
                        .map(|control| self.share_control(control, true, cx))
                        .on_click(cx.listener(|this, _, window, cx| this.go_to_names(window, cx))),
                    )
                }),
        )
    }

    fn saved_answers(&self, cx: &mut Context<Self>) -> gpui::Div {
        let theme = self.theme.get();
        div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_1()
            .pt_2()
            .child(
                div()
                    .text_size(tokens::text(tokens::TEXT_LEAD))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(t(text::SAVED_REPLIES_HEADING)),
            )
            .children(self.saved_replies.iter().enumerate().map(|(index, row)| {
                let id = row.id.clone();
                let key = format!("share-saved-reply-{index}");
                let detail = row.detail();
                ui::control(gpui::SharedString::from(key.clone()), "", theme, true)
                    .map(|control| self.share_control(control, true, cx))
                    .when(cfg!(test), move |v| v.debug_selector(move || key.clone()))
                    .aria_label(format!("{} · {detail}", row.title))
                    .flex()
                    .flex_col()
                    .items_start()
                    .py_1()
                    .px_0()
                    .child(div().w_full().truncate().child(row.title.clone()))
                    .child(
                        div()
                            .w_full()
                            .text_size(tokens::text(tokens::TEXT_SMALL))
                            .text_color(theme.pdf_style().header_muted)
                            .child(detail),
                    )
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(crate::workspace::TabEvent::Reply(
                            crate::workspace::ReplyEvent::Open(id.clone()),
                        ));
                    }))
            }))
    }

    fn reply_section(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let editor = self.reply_box()?.clone();
        let theme = self.theme.get();
        let p = theme.pdf_style();
        let focus = editor.read(cx).focus_handle(cx);
        let exists = self.reply.exists();
        let restorable = self.reply.restorable();
        let unresolved = self.reply.restored().unresolved.len();
        let copied = self.copy_feedback.is_some() && self.copied_reply;
        let muted = |text: String| {
            div()
                .text_size(tokens::text(tokens::TEXT_SMALL))
                .text_color(p.header_muted)
                .child(text)
        };
        let input = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(tokens::text(tokens::TEXT_TITLE))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(t(text::AI_REPLY_HEADING)),
            )
            .child(
                ui::focus_ring("share-reply-box", theme)
                    .ring_for(&focus)
                    .aria_label(t(text::AI_REPLY))
                    .when(cfg!(test), |v| {
                        v.debug_selector(|| "share-reply-box".into())
                    })
                    .key_context("ReplyBox")
                    .min_h(px(104.))
                    .max_h(px(if window.viewport_size().height <= px(520.) {
                        112.
                    } else {
                        180.
                    }))
                    .overflow_y_scroll()
                    .track_scroll(&self.reply_scroll)
                    .px_3()
                    .py_2()
                    .rounded(px(tokens::RADIUS_ROW))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.bg)
                    .text_size(tokens::text(tokens::TEXT_BODY))
                    .cursor_text()
                    .on_click(cx.listener(|this, _, window, cx| this.focus_reply_box(window, cx)))
                    .relative()
                    .when(editor.read(cx).text().is_empty(), |v| {
                        v.child(
                            div()
                                .absolute()
                                .top_2()
                                .left_3()
                                .right_3()
                                .text_color(p.header_muted)
                                .child(t(text::PASTE_THE_AIS_REPLY)),
                        )
                    })
                    .child(editor),
            );
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap_2()
                // Reveal the field without pushing document warnings out
                // of short windows just to show the hint below it.
                .child(ui::reveal_focus(
                    input,
                    focus,
                    self.pii.mapping.share_scroll.clone(),
                ))
                .when(!exists, |v| {
                    v.child(muted(t(text::PASTE_THE_AIS_ANSWER).into()))
                })
                .when(exists, |v| {
                    v.child(
                        div()
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap_1()
                            // An alias left unrecognized needs the user: the
                            // count reads as a caution, not a footnote.
                            .child(
                                muted(localized(
                                    "{restored} values restored · {unrecognized} unrecognized",
                                    &[
                                        ("restored", &self.reply.restored().values),
                                        ("unrecognized", &self.reply.unrecognised()),
                                    ],
                                    || crate::review::reply::summary(&self.reply),
                                ))
                                .when(unresolved > 0, |v| {
                                    v.text_color(
                                        crate::ui::style::markdown_style(self.theme.get())
                                            .alert_caution,
                                    )
                                })
                                .when(cfg!(test), |v| {
                                    v.debug_selector(|| "share-reply-summary".into())
                                }),
                            )
                            .when(!restorable, |v| {
                                v.child(
                                    muted(t(text::NOTHING_CAN_BE_RESTORED).into())
                                        .when(cfg!(test), |v| {
                                            v.debug_selector(|| "share-reply-nothing".into())
                                        }),
                                )
                            }),
                    )
                })
                .when(exists, |v| {
                    v.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                ui::primary_button(
                                    "share-copy-reply",
                                    t(ui::copy_label(copied, text::COPY_REPLY)),
                                    theme,
                                    restorable,
                                )
                                .px_2()
                                .whitespace_nowrap()
                                .map(|control| self.share_control(control, restorable, cx))
                                .when(cfg!(test), |v| {
                                    v.debug_selector(|| "share-copy-reply".into())
                                })
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        if restorable {
                                            this.copy_reply(cx)
                                        }
                                    },
                                )),
                            )
                            .child(
                                ui::primary_button(
                                    "share-open-reply",
                                    t(text::OPEN_REPLY),
                                    theme,
                                    restorable,
                                )
                                .px_2()
                                .whitespace_nowrap()
                                .map(|control| self.share_control(control, restorable, cx))
                                .when(cfg!(test), |v| {
                                    v.debug_selector(|| "share-open-reply".into())
                                })
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        if restorable {
                                            this.open_saved_reply(cx)
                                        }
                                    },
                                )),
                            )
                            // Bordered like its neighbors, not a bare text
                            // control beside them (U25).
                            .when(unresolved > 0, |v| {
                                v.child(
                                    ui::primary_button(
                                        "share-next-unrecognised",
                                        t(text::NEXT_UNRECOGNIZED),
                                        theme,
                                        true,
                                    )
                                    .px_2()
                                    .map(|control| self.share_control(control, true, cx))
                                    .when(cfg!(test), |v| {
                                        v.debug_selector(|| "share-next-unrecognised".into())
                                    })
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.next_unrecognised(window, cx),
                                    )),
                                )
                            }),
                    )
                })
                .into_any_element(),
        )
    }

    /// Hovering a replacement shows what it is; a click opens the mention
    /// bar.
    pub(crate) fn replacement_tip(&self, window: &Window, cx: &App) -> Option<AnyElement> {
        let editor = self.editor.read(cx);
        let annotation = editor.hovered_annotation()?;
        let bounds = editor.annotation_bounds(annotation)?;
        // The last hover can outlive the pointer or window focus.
        if self.pii.popup.is_some()
            || !window.is_window_active()
            || !bounds.contains(&window.mouse_position())
        {
            return None;
        }
        let review = &self.pii.review;
        let (category, label) = if annotation & KEPT_ID != 0 {
            let Some(Selection::Kept {
                identity, original, ..
            }) = self.kept_selection((annotation & !KEPT_ID) as usize)
            else {
                return None;
            };
            let category = review.identity(identity).map(|i| i.category).or_else(|| {
                self.pii
                    .mapping
                    .kept_names
                    .get(&original)
                    .map(|n| n.category)
            })?;
            (category, t(text::KEPT_AS_WRITTEN).to_owned())
        } else if annotation & APPLIED_ID != 0 {
            let occurrence = review.applied_occurrence(annotation & !APPLIED_ID)?;
            let identity = review.identity(occurrence.step.identity)?;
            if editor.text().get(occurrence.range.clone())? != occurrence.step.after.as_ref() {
                return None;
            }
            // For AI already shows the alias. Use this occurrence's current
            // wording, never a different spelling or a forgotten name.
            let label = if self.pii.for_ai() {
                // Only hovering the visible alias may reveal its wording.
                // A gutter marker can stand for several hidden names.
                if self.reading_view() != crate::document::ReadingView::ForAi
                    || window.last_input_was_keyboard()
                    || editor.is_selecting()
                    || editor.annotation_is_hidden(annotation)
                {
                    return None;
                }
                match review.split_wording(occurrence) {
                    Ok(original) if original.as_ref() != occurrence.step.after.as_ref() => {
                        phrase("Original: {original}", &[("original", &original)])
                    }
                    _ => t("Replaced").to_owned(),
                }
            } else {
                localized(
                    "Replaced with {alias}",
                    &[("alias", &identity.alias)],
                    || text::replaced_with(&identity.alias),
                )
            };
            (identity.category, label)
        } else {
            let candidate = review.candidate(annotation)?;
            let id = review.occurrence_identity(candidate.variant, &candidate.range)?;
            (
                review.identity(id)?.category,
                t(text::NEEDS_REVIEW).to_owned(),
            )
        };
        let theme = self.theme.get();
        let p = theme.palette();
        Some(
            gpui::deferred(
                gpui::anchored()
                    .position(gpui::point(bounds.left(), bounds.top() - px(6.)))
                    .anchor(gpui::Anchor::BottomLeft)
                    .snap_to_window_with_margin(px(8.))
                    .child(crate::ui::fade_in(
                        "menu-fade",
                        div()
                            .when(cfg!(test), |v| {
                                v.debug_selector(|| "replacement-tip".into())
                            })
                            .px_2()
                            .py_1()
                            .rounded(px(tokens::RADIUS_SMALL * 1.5))
                            .bg(p.floating)
                            .text_color(p.text)
                            .shadow(tokens::floating_shadow(theme))
                            .text_size(tokens::text(tokens::TEXT_SMALL))
                            .max_w((window.viewport_size().width - px(16.)).min(px(480.)))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .size(px(7.))
                                    .flex_shrink_0()
                                    .rounded_full()
                                    .bg(theme.category(category)),
                            )
                            .child(div().min_w_0().text_ellipsis().child(label)),
                        cx,
                    )),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}
