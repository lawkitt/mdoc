//! The Inspector's Share tab: everything that takes the
//! pseudonymized document out, and an AI reply box that restores in place
//! with Copy reply and Open as tab.
use super::Selection;
use crate::i18n::{Language, phrase, t};
use crate::review::text::{self, review_tab_label, share_status};
use crate::review::view::{counted, localized};
use crate::{
    document::{DocumentView, Inspector},
    review::refusal::Step,
    review::{APPLIED_ID, KEPT_ID},
    ui,
    ui::style,
};
use gpui::{AnyElement, App, Context, Focusable, Window, div, prelude::*, px};

impl DocumentView {
    /// Review | Share | Notes, the Inspector's tabs.
    pub(crate) fn inspector_tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.get();
        let tab = |id: &'static str, label: String, which: Inspector| {
            ui::text_tab(id, label, self.inspector == which, theme)
                .when(cfg!(test), move |v| v.debug_selector(move || id.into()))
                .tab_index(0)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.inspector = which;
                    window.focus(&this.pii.mapping.focus, cx);
                    cx.notify();
                }))
        };
        // Quiet text tabs, as the sidebar's Library | Outline.
        let pending = self.pending_decision_count(cx);
        let names = if pending == 0 {
            t("Names").to_string()
        } else {
            counted("Names · {n}", pending, review_tab_label)
        };
        ui::text_tabs("inspector-tabs", t(text::INSPECTOR), theme)
            .flex_shrink_0()
            .mx_4()
            .mt_3()
            .mb_2()
            .child(tab("inspector-review", names, Inspector::Review))
            .child(tab(
                "inspector-share",
                t(text::SHARE).into(),
                Inspector::Share,
            ))
            .child(tab(
                "inspector-notes",
                t(text::NOTES).into(),
                Inspector::Notes,
            ))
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
        let id = gpui::Element::id(&control).expect("a Share control has an id");
        let focus = self.share_focus(id, enabled, cx);
        ui::reveal_focus(
            control.track_focus(&focus),
            focus,
            self.pii.mapping.share_scroll.clone(),
        )
    }

    pub(super) fn share_panel(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.get();
        let p = theme.pdf_style();
        let aliases = self.has_applied_aliases();
        // A document scanned with nothing to replace may leave too.
        let copy_for_ai = self.copy_for_ai_reason().is_none();
        // What Copy for AI needs first shows on the button, the count with
        // it, before the click.
        let step = self.copy_step(cx);
        let copy_enabled = copy_for_ai || step.is_some();
        let copied = self.copy_feedback.is_some();
        let section = |title: &'static str| {
            div()
                .pt_3()
                .pb_1()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(p.header_muted)
                .child(title.to_uppercase())
        };
        let note = |text: String| {
            div()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                .text_color(p.header_muted)
                .child(text)
        };
        let status = self.share_status(cx);
        let link = self.project.link().cloned();
        // Only a document in the Vault can move into a Project.
        let movable = self.session.document.vault.is_some();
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
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
            .w(self.replacements_panel_width(window))
            .child(self.inspector_tabs(cx))
            .child(div().h(px(1.)).flex_shrink_0().bg(p.border))
            .child(
                div()
                    .id("share-body")
                    .track_scroll(&self.pii.mapping.share_scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_3()
                    .pb_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(section(t(text::SEND_TO_AN_AI)))
                    .child(
                        div()
                            .when(cfg!(test), |v| v.debug_selector(|| "share-status".into()))
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
                            .child(status),
                    )
                    .child(
                        // The header has the filled one.
                        ui::primary_button(
                            "share-copy-for-ai",
                            self.share_copy_label(step, copied, cx),
                            theme,
                            copy_enabled,
                        )
                        .map(|control| self.share_control(control, copy_enabled, cx))
                        .when(cfg!(test), |v| {
                            v.debug_selector(|| "share-copy-for-ai".into())
                        })
                        .min_h(px(32.))
                        .justify_center()
                        // A short window scrolls the tab; it never squeezes
                        // the button.
                        .flex_shrink_0()
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.share_copy(step, copy_for_ai, window, cx)
                            },
                        )),
                    )
                    .child(note(t(text::ADDS_A_SHORT_NOTE).into()))
                    // Only checked exits: Copy Markdown and Export Markdown
                    // hand the text out as it is, so they stay in the
                    // header's ⋯ menu, the File menu, their shortcuts and
                    // the palette (Vault & Projects item 29).
                    .when(aliases || self.reply.exists(), |v| {
                        v.children(self.reply_section(cx))
                    })
                    .child(section(t(text::PROJECT)))
                    .child(match &link {
                        Some(link) => ui::control("share-project-page", "", theme, true)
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
                            .child(div().flex_1().truncate().child(link.name.clone()))
                            .into_any_element(),
                        None if !movable => {
                            note(t(text::KEPT_WITH_THE_DOCUMENT).into()).into_any_element()
                        }
                        None => note(t(text::UNFILED_NAMES_KEPT).into()).into_any_element(),
                    })
                    // A row, so the buttons keep their label width like Copy
                    // Markdown instead of stretching into a field. Move to
                    // Project… shows once another Project exists (#1312).
                    .when(movable, |v| {
                        let others = self
                            .projects
                            .get()
                            .saturating_sub(usize::from(link.is_some()));
                        let bounds = self.share_move_bounds.clone();
                        v.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_2()
                                .when(others > 0, |row| {
                                    row.child(
                                        div()
                                            .relative()
                                            .child(
                                                gpui::canvas(
                                                    move |b, _, _| bounds.set(b),
                                                    |_, _, _, _| {},
                                                )
                                                .absolute()
                                                .inset_0(),
                                            )
                                            .child(
                                                ui::action_control(
                                                    "share-move-to-project",
                                                    t(text::MOVE_TO_PROJECT),
                                                    theme,
                                                    true,
                                                )
                                                .map(|control| {
                                                    self.share_control(control, true, cx)
                                                })
                                                .when(cfg!(test), |v| {
                                                    v.debug_selector(|| {
                                                        "share-move-to-project".into()
                                                    })
                                                })
                                                .rounded(px(crate::ui::tokens::RADIUS_CONTROL))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    window.focus(&this.pii.mapping.focus, cx);
                                                    let at =
                                                        this.share_move_bounds.get().bottom_left();
                                                    cx.emit(crate::workspace::TabEvent::Project(
                                                        crate::workspace::ProjectEvent::MoveMenu(
                                                            at,
                                                        ),
                                                    ));
                                                })),
                                            ),
                                    )
                                })
                                .child(
                                    ui::primary_button(
                                        "share-new-project",
                                        t(text::MOVE_TO_NEW_PROJECT),
                                        theme,
                                        true,
                                    )
                                    .map(|control| self.share_control(control, true, cx))
                                    .when(cfg!(test), |v| {
                                        v.debug_selector(|| "share-new-project".into())
                                    })
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            // The button leaves with the click; the panel
                                            // stays in every view, so shortcuts keep a
                                            // focused target (#79).
                                            window.focus(&this.pii.mapping.focus, cx);
                                            cx.emit(crate::workspace::TabEvent::Project(
                                                crate::workspace::ProjectEvent::MoveToNew,
                                            ));
                                        },
                                    )),
                                ),
                        )
                    }),
            )
            .into_any_element()
    }
}

impl DocumentView {
    /// The Share tab's copy button: Copy for AI, or the step it needs
    /// first. "Replace N names and copy" counts names, as the status above
    /// it and the header's Apply do (#1314); the step keeps the places, so
    /// a button drawn for another count still replaces nothing.
    pub(in crate::review) fn share_copy_label(
        &self,
        step: Option<Step>,
        copied: bool,
        cx: &App,
    ) -> String {
        match step {
            Some(Step::ReplaceAndCopy(_)) => counted(
                "Replace {n} names and copy",
                self.pending_name_count(cx),
                text::replace_names_and_copy,
            ),
            Some(Step::FindNames) => t("Find names").into(),
            Some(Step::Review) => t("Review").into(),
            None => t(ui::copy_label(
                copied && self.copied_for_ai,
                text::COPY_FOR_AI,
            ))
            .into(),
        }
    }

    /// The Share tab's status line. It says the names are aliases only
    /// while readiness finds none left as written (#301), after a scan
    /// (#1821).
    pub(in crate::review) fn share_status(&self, cx: &App) -> String {
        // Only possible matches left: a question to answer, not a
        // replacement to apply.
        if self.only_uncertain_left() {
            return counted(
                "{n} names still need a decision. Review them first.",
                self.pending_decision_count(cx),
                text::decide_first,
            );
        }
        let pending = self.pii.review.remaining();
        let applied = self.pii.review.applied().len();
        let left = if pending == 0 && applied > 0 {
            self.names_not_replaced(cx)
        } else {
            0
        };
        let names = if pending > 0 {
            self.pending_decision_count(cx)
        } else {
            self.applied_name_count(cx)
        };
        let kept = self.kept_mention_count(cx);
        let scanned = self.names_searched();
        if Language::active() == Language::default() {
            return share_status(names, pending, applied, kept, left, scanned);
        }
        if pending > 0 {
            let key = if names == pending {
                "{n} names still to replace. Replace them first."
            } else {
                "{n} names in {places} places still to replace. Replace them first."
            };
            return phrase(key, &[("n", &names), ("places", &pending)]);
        }
        if applied == 0 {
            return t("Nothing is replaced yet.").into();
        }
        // A scan and no names left written out are both needed before
        // describing the copy as using aliases. Keep both warnings otherwise.
        let mut parts = vec![phrase("{n} names replaced", &[("n", &names)])];
        if kept > 0 {
            parts.push(phrase("{n} kept", &[("n", &kept)]));
        }
        if left > 0 {
            parts.push(phrase("{n} names not replaced.", &[("n", &left)]));
        }
        if !scanned {
            parts.push(t("This document hasn't been checked for other names.").into());
        } else if left == 0 {
            parts.push(
                t("Copy for AI uses the aliases. Text shows the real names so you can read.")
                    .into(),
            );
        }
        parts.join(" · ")
    }

    /// The "AI reply" box under Copy for AI: pasting restores at
    /// once into the Reply view; the summary counts what came back.
    fn reply_section(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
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
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                .text_color(p.header_muted)
                .child(text)
        };
        let input = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .pt_3()
                    .pb_1()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(p.header_muted)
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
                    .min_h(px(72.))
                    .max_h(px(180.))
                    .overflow_y_scroll()
                    .track_scroll(&self.reply_scroll)
                    .px_2()
                    .py_1()
                    .rounded(px(crate::ui::tokens::RADIUS_ROW))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.bg)
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
                    .cursor_text()
                    .on_click(cx.listener(|this, _, window, cx| this.focus_reply_box(window, cx)))
                    .child(editor),
            )
            .when(!exists, |v| {
                v.child(muted(t(text::PASTE_THE_AIS_ANSWER).into()))
            });
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(ui::reveal_focus(
                    input,
                    focus,
                    self.pii.mapping.share_scroll.clone(),
                ))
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
                .child(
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
                        .when(exists && unresolved > 0, |v| {
                            v.child(
                                ui::primary_button(
                                    "share-next-unrecognised",
                                    t(text::NEXT_UNRECOGNIZED),
                                    theme,
                                    true,
                                )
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
                // Saved replies: the Project's, or this document's own while
                // Unfiled; each opens on its Reply page.
                .when(!self.saved_replies.is_empty(), |v| {
                    v.child(
                        div()
                            .pt_3()
                            .pb_1()
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(p.header_muted)
                            .child(t(text::SAVED_REPLIES_HEADING)),
                    )
                    .children(self.saved_replies.iter().enumerate().map(|(index, row)| {
                        let id = row.id.clone();
                        let key = format!("share-saved-reply-{index}");
                        let focus = self.share_focus(
                            gpui::SharedString::from(key.clone()).into(),
                            true,
                            cx,
                        );
                        let row = div()
                            .flex()
                            .flex_col()
                            .child(
                                ui::control(
                                    gpui::SharedString::from(key.clone()),
                                    row.title.clone(),
                                    theme,
                                    true,
                                )
                                .track_focus(&focus)
                                .when(cfg!(test), move |v| v.debug_selector(move || key.clone()))
                                .truncate()
                                .on_click(cx.listener(
                                    move |_, _, _, cx| {
                                        cx.emit(crate::workspace::TabEvent::Reply(
                                            crate::workspace::ReplyEvent::Open(id.clone()),
                                        ));
                                    },
                                )),
                            )
                            .child(
                                div()
                                    .px_2()
                                    .text_size(crate::ui::tokens::text(
                                        crate::ui::tokens::TEXT_CAPTION,
                                    ))
                                    .text_color(p.header_muted)
                                    .truncate()
                                    .child(row.detail.clone()),
                            );
                        ui::reveal_focus(row, focus, self.pii.mapping.share_scroll.clone())
                    }))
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
                            .rounded(px(crate::ui::tokens::RADIUS_SMALL * 1.5))
                            .bg(p.floating)
                            .text_color(p.text)
                            .shadow(crate::ui::tokens::floating_shadow(theme))
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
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
