//! The Reply page's view: its title bar, the reply restored with its place
//! and where it came from, and its controls. It calls the owner's methods,
//! never the Vault.
use crate::i18n::t;
use crate::workspace::replies::text;
use crate::workspace::{Workspace, home};
use crate::{ui, ui::style};
use gpui::{AnyElement, Context, FocusHandle, SharedString, Window, div, prelude::*, px};
use mdoc_vault::{Reply, ReplyOwner};

impl Workspace {
    pub(in crate::workspace) fn reply_page_view(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = self.reply_page.as_ref().unwrap();
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let detached = self.window.title.detached.get();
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
        .child(t(text::AI_REPLY))
        .child(div().flex_1())
        .children(
            ui::notice_bell(&self.window.title, theme).map(|bell| ui::no_drag(div().child(bell))),
        );
        let header = ui::title_bar(bar, None, window, theme);
        let content = match &page.loaded {
            Ok(reply) => self.reply_content(reply, cx),
            Err(error) => div()
                .p_6()
                .text_color(p.header_muted)
                .child(text::cant_be_opened(error))
                .into_any_element(),
        };
        let body = div()
            .id("reply-page-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&page.scroll)
            .child(div().w_full().flex().justify_center().p_6().child(content));
        div()
            .id("reply-page")
            .when(cfg!(test), |v| v.debug_selector(|| "reply-page".into()))
            .track_focus(self.focus_regions.home())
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

    fn reply_content(&self, reply: &Reply, cx: &mut Context<Self>) -> AnyElement {
        let page = self.reply_page.as_ref().unwrap();
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let (titles, place) = self.reply_place(reply);
        let answers = reply.answers.as_ref().and_then(|id| {
            let title = titles.get(id)?;
            Some((mdoc_store::document_id::VaultId::parse(id)?, title.clone()))
        });
        let meta = [
            place.map(|place| match &reply.owner {
                ReplyOwner::Project(_) => text::in_project(place),
                ReplyOwner::Document(_) if place == text::UNFILED => place,
                ReplyOwner::Document(_) => text::in_project(place),
            }),
            Some(source_and_day(reply.source_app.as_deref(), reply.created)),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(text::SEPARATOR);
        let control = |id: &'static str, label: SharedString, focus: &FocusHandle| {
            ui::reveal_focus(
                ui::primary_button(id, label, theme, true)
                    .whitespace_nowrap()
                    .track_focus(focus)
                    .when(cfg!(test), move |v| v.debug_selector(move || id.into())),
                focus.clone(),
                page.scroll.clone(),
            )
        };
        let id = page.id.clone();
        let unresolved = !page.restored.unresolved.is_empty();
        // The sample's reply ends its guide (#1437): the next step is the
        // user's own document.
        let sample = matches!(&reply.owner, ReplyOwner::Project(project)
            if self.sample_projects().contains(project));
        let guide = sample.then(|| {
            let (strip, next) = ui::guide_strip(
                "sample-reply-guide",
                t(crate::workspace::sample::RESTORED),
                t(crate::workspace::sample::ADD_DOCUMENT),
                theme,
            );
            strip.mb_2().child(next.on_click(|_, window, cx| {
                window.dispatch_action(Box::new(crate::workspace::Open), cx)
            }))
        });
        div()
            .w_full()
            .max_w(px(680.))
            .flex()
            .flex_col()
            .gap_3()
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
            .children(guide)
            .child(
                div()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_DISPLAY))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(reply.title.clone()),
            )
            .child(
                div()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(p.header_muted)
                    .child(meta),
            )
            .children(answers.map(|(document, title)| {
                ui::link_button(
                    "reply-page-document",
                    text::from_document(title),
                    theme,
                    true,
                )
                .px_0()
                .max_w_full()
                .truncate()
                .when(cfg!(test), |v| {
                    v.debug_selector(|| "reply-page-document".into())
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_vault_document(document.clone(), window, cx)
                }))
            }))
            .child(
                div()
                    .id("reply-page-summary")
                    .when(cfg!(test), |v| {
                        v.debug_selector(|| "reply-page-summary".into())
                    })
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(p.header_muted)
                    // As in Share: an unrecognized alias reads as a caution.
                    .when(unresolved, |v| {
                        v.text_color(crate::ui::style::markdown_style(theme).alert_caution)
                    })
                    .child(page.summary()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        control(
                            "reply-page-copy",
                            t(ui::copy_label(page.copied.is_some(), text::COPY_REPLY)).into(),
                            &page.copy_focus,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.copy_saved_reply(cx))),
                    )
                    .child(
                        control(
                            "reply-page-promote",
                            t(text::PROMOTE_TO_DOCUMENT).into(),
                            &page.promote_focus,
                        )
                        .on_click(
                            cx.listener(|this, _, window, cx| this.promote_saved_reply(window, cx)),
                        ),
                    )
                    .child(
                        control(
                            "reply-page-delete",
                            t(text::DELETE_REPLY).into(),
                            &page.delete_focus,
                        )
                        .text_color(style::markdown_style(theme).popover_danger)
                        .on_click(cx.listener(
                            move |this, _, window, cx| this.confirm_delete_reply(&id, window, cx),
                        )),
                    )
                    // Last: it goes with the last choice, and no other
                    // button may move under the pointer.
                    .when(unresolved, |v| {
                        v.child(
                            control(
                                "reply-page-next",
                                t(text::NEXT_UNRECOGNIZED).into(),
                                &page.next_focus,
                            )
                            .on_click(
                                cx.listener(|this, _, _, cx| this.next_saved_unrecognised(cx)),
                            ),
                        )
                    }),
            )
            // Below the buttons: it goes with the first choice, too.
            .when(page.restored.values == 0, |v| {
                v.child(
                    div()
                        .id("reply-page-nothing")
                        .when(cfg!(test), |v| {
                            v.debug_selector(|| "reply-page-nothing".into())
                        })
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                        .child(text::nothing_restored(page.before_a_copy)),
                )
            })
            .child(
                ui::focus_ring("reply-page-text", theme)
                    .when(cfg!(test), |v| {
                        v.debug_selector(|| "reply-page-text".into())
                    })
                    .role(gpui::Role::Document)
                    .aria_label(reply.title.clone())
                    .track_focus(&page.text_focus)
                    .on_key_down(
                        cx.listener(|this, event, window, cx| {
                            this.page_text_key(event, window, cx)
                        }),
                    )
                    .mt_2()
                    .p_4()
                    .rounded(px(crate::ui::tokens::RADIUS_ROW))
                    .border_1()
                    .border_color(p.border)
                    .child(page.editor.clone()),
            )
            .into_any_element()
    }
}

/// "From “Lease.pdf” · Claude · 23 Nov": the app by its product's name,
/// as a delivered reply keeps the id the app gave itself ("claude-ai").
pub(in crate::workspace) fn reply_detail(
    owner: &ReplyOwner,
    source_app: Option<&str>,
    created: u64,
    titles: &std::collections::HashMap<String, String>,
) -> String {
    let title = match owner {
        ReplyOwner::Document(id) => titles.get(id).map(String::as_str),
        ReplyOwner::Project(_) => None,
    };
    format_detail(owner, title, source_app, created)
}

impl crate::review::SavedReplyRow {
    pub(crate) fn detail(&self) -> String {
        format_detail(
            &self.owner,
            self.document_title.as_deref(),
            self.source_app.as_deref(),
            self.created,
        )
    }
}

fn format_detail(
    owner: &ReplyOwner,
    title: Option<&str>,
    source_app: Option<&str>,
    created: u64,
) -> String {
    let from = match owner {
        ReplyOwner::Document(_) => {
            title.map_or_else(|| t(text::FROM_A_DOCUMENT).to_string(), text::from_document)
        }
        ReplyOwner::Project(_) => t(text::FROM_THE_PROJECT).to_string(),
    };
    [from, source_and_day(source_app, created)].join(text::SEPARATOR)
}

/// "Claude · 23 Nov".
fn source_and_day(source_app: Option<&str>, created: u64) -> String {
    let day = home::date_of(created, home::now());
    (source_app.map(crate::ai::connector::display_name))
        .into_iter()
        .chain([day])
        .collect::<Vec<_>>()
        .join(text::SEPARATOR)
}
