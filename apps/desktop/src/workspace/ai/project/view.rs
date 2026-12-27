//! The AI project's view: the sidebar's indicator, the
//! share prompt, the Project page's AI line and its activity. It calls
//! the owner's methods, never the Vault.
use crate::ui::{self, style, tokens};
use crate::workspace::Workspace;
use crate::workspace::ai::text;
use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*, px};
use mdoc_vault::{AiActivity, AiEvent, Project};
use std::collections::HashMap;

/// The newest activity lines the Project page lists.
pub(in crate::workspace) const ACTIVITY_SHOWN: usize = 100;

pub(in crate::workspace) fn sharing_link(theme: style::Theme) -> gpui::Svg {
    gpui::svg()
        .data(ui::Icon::Link.data())
        .size(px(tokens::ICON))
        .flex_shrink_0()
        .text_color(theme.palette().sharing)
}

pub(in crate::workspace) fn sharing_label(name: &str) -> String {
    [crate::i18n::t(text::SHARED_WITH_AI_APPS), name].join(text::SEPARATOR)
}

impl Workspace {
    pub(in crate::workspace) fn shared_project(&self) -> Option<&Project> {
        self.projects.project(&self.ai_shared()?)
    }

    pub(in crate::workspace) fn ai_indicator(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let project = self.shared_project()?;
        let theme = self.window.theme.get();
        let open_project = || {
            let id = project.id.clone();
            cx.listener(move |this, _, window, cx| this.open_project(&id, window, cx))
        };
        let label = sharing_label(&text::open_project(&project.name));
        let open = ui::control("ai-project-open", "", theme, true)
            .when(cfg!(test), |v| {
                v.debug_selector(|| "ai-project-open".into())
            })
            .track_focus(&self.sidebar_controls.shared_focus)
            .aria_label(label.clone())
            .tooltip(style::tooltip(label.clone(), theme))
            .flex()
            .items_center()
            .pr_0()
            .gap_2()
            .min_w_0()
            .flex_1()
            .child(sharing_link(theme))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(project.name.clone()),
            )
            .on_click(open_project());
        let stop = [crate::i18n::t(text::STOP_SHARING), &project.name].join(text::SEPARATOR);
        let stop = ui::control("ai-stop-sharing", crate::i18n::t(text::STOP), theme, true)
            .track_focus(&self.sidebar_controls.stop_sharing_focus)
            .when(cfg!(test), |v| {
                v.debug_selector(|| "ai-stop-sharing".into())
            })
            .aria_label(stop.clone())
            .tooltip(style::tooltip(stop, theme))
            .text_size(tokens::text(tokens::TEXT_SMALL))
            .font_weight(gpui::FontWeight::MEDIUM)
            .whitespace_nowrap()
            .px_1()
            .min_h(px(tokens::SMALL_BUTTON))
            .rounded(px(tokens::RADIUS_ROW))
            .border_1()
            .border_color(theme.card_border())
            .on_click(cx.listener(|this, _, window, cx| {
                this.stop_sharing_with_ai(cx);
                if this.sidebar.temporary() {
                    this.sidebar.dismiss();
                }
                window.focus(&this.sidebar_controls.toggle_focus, cx);
            }));
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .id("ai-sharing-status")
                        .cursor_pointer()
                        .hover(move |s| s.underline())
                        .tooltip(style::tooltip(label, theme))
                        .on_click(open_project())
                        .px_2()
                        .truncate()
                        .text_size(tokens::text(tokens::TEXT_SMALL))
                        .text_color(theme.palette().sharing)
                        .child(crate::i18n::t(text::SHARED_WITH_AI_APPS)),
                )
                .child(div().flex().items_center().gap_1().child(open).child(stop))
                .into_any_element(),
        )
    }

    /// The share prompt: a card at the window's bottom left, over the
    /// sidebar's foot, also over Settings, where the connector is set up. It
    /// takes no focus. While a dialog or sheet is up it
    /// waits, and shows once that closes: it is drawn above the window's
    /// own layers. A system file picker is its own window: the card shows
    /// under it, so nothing need redraw when the picker closes.
    pub(in crate::workspace) fn ai_prompt_view(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.ai.connector.as_ref()?;
        let prompt = self.ai.project.prompt()?;
        if self.sheet_up(window) {
            return None;
        }
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let title = text::asked_for_documents(crate::ai::connector::display_name(&prompt.app));
        const GAP: f32 = 2.;
        let scroll = window
            .use_keyed_state("ai-share-scroll", cx, |_, _| gpui::ScrollHandle::new())
            .read(cx)
            .clone();
        let rows = (prompt.choices.iter().enumerate()).filter_map(|(index, id)| {
            let project = self.projects.project(id)?;
            let selected = index == prompt.chosen;
            let focus = self.menus.row(&format!("share {id}"), cx);
            Some(ui::reveal_focus(
                ui::control(
                    SharedString::from(format!("ai-share-choice-{index}")),
                    "",
                    theme,
                    true,
                )
                .when(cfg!(test), move |v| {
                    v.debug_selector(move || format!("ai-share-choice-{index}"))
                })
                .role(gpui::Role::RadioButton)
                .aria_label(project.name.clone())
                .aria_selected(selected)
                .h(px(ui::tokens::MENU_ROW_HEIGHT))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_shrink_0()
                        .size(px(14.))
                        .rounded_full()
                        .border_1()
                        .border_color(if selected { p.header_fg } else { p.border })
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(selected, |v| {
                            v.child(div().size(px(6.)).rounded_full().bg(p.header_fg))
                        }),
                )
                .child(style::project_icon(theme))
                .child(div().min_w_0().truncate().child(project.name.clone()))
                .track_focus(&focus)
                .on_click(cx.listener(move |this, _, _, cx| this.choose_ai_share(index, cx))),
                focus,
                scroll.clone(),
            ))
        });
        let card = ui::panel("ai-share-prompt", theme)
            .when(cfg!(test), |v| {
                v.debug_selector(|| "ai-share-prompt".into())
            })
            .role(gpui::Role::Group)
            .aria_label(title.clone())
            .w(px(320.))
            .max_w_full()
            .p_4()
            .rounded(px(crate::ui::tokens::RADIUS_CARD))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_LEAD))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(ui::card_text(crate::i18n::t(text::SHARE_A_PROJECT), theme))
            .child(
                div()
                    .id("ai-share-choices")
                    .when(cfg!(test), |v| {
                        v.debug_selector(|| "ai-share-choices".into())
                    })
                    .role(gpui::Role::RadioGroup)
                    .aria_label(crate::i18n::t(text::PROJECT_TO_SHARE))
                    .flex()
                    .flex_col()
                    .gap(px(GAP))
                    // Six and a half show, so a longer list is seen to scroll.
                    .max_h(px(6.5 * (ui::tokens::MENU_ROW_HEIGHT + GAP)))
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .children(rows),
            )
            .child(
                ui::card_actions()
                    .justify_end()
                    .child(
                        ui::action_control(
                            "ai-share-not-now",
                            crate::i18n::t(crate::ui::text::NOT_NOW),
                            theme,
                            true,
                        )
                        .when(cfg!(test), |v| {
                            v.debug_selector(|| "ai-share-not-now".into())
                        })
                        .on_click(cx.listener(|this, _, _, cx| this.ai_share_not_now(cx))),
                    )
                    .child(
                        ui::primary_button("ai-share", crate::i18n::t(text::SHARE), theme, true)
                            .when(cfg!(test), |v| v.debug_selector(|| "ai-share".into()))
                            .on_click(cx.listener(|this, _, _, cx| this.share_ai_choice(cx))),
                    ),
            );
        Some(
            gpui::deferred(div().absolute().bottom(px(16.)).left(px(16.)).child(card))
                .with_priority(1)
                .into_any_element(),
        )
    }

    /// Under the Project page's counts, while it is the AI project.
    pub(in crate::workspace) fn ai_project_chip(
        &self,
        project: &Project,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.ai_shared().as_deref() != Some(project.id.as_str()) {
            return None;
        }
        let theme = self.window.theme.get();
        let accent = theme.accent();
        Some(
            div()
                .id("project-page-ai")
                .when(cfg!(test), |v| {
                    v.debug_selector(|| "project-page-ai".into())
                })
                .flex()
                .items_center()
                .gap_2()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                .child(
                    div()
                        .px_2()
                        .py(px(1.))
                        .rounded_full()
                        .border_1()
                        .border_color(accent)
                        .text_color(accent)
                        .child(crate::i18n::t(text::SHARED_WITH_AI_APPS)),
                )
                .child(
                    self.page_control(
                        "project-page-stop-sharing",
                        crate::i18n::t(text::STOP_SHARING),
                        cx,
                    )
                    .text_color(accent)
                    .on_click(cx.listener(|this, _, _, cx| this.stop_sharing_with_ai(cx))),
                )
                .into_any_element(),
        )
    }

    /// The Project page's AI activity: which app read which document, and
    /// each delivery, newest first.
    pub(in crate::workspace) fn ai_activity_segment(
        &self,
        project: &Project,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.window.theme.get().pdf_style();
        let mut list = div()
            .id("project-activity")
            .when(cfg!(test), |v| {
                v.debug_selector(|| "project-activity".into())
            })
            .flex()
            .flex_col()
            .gap_1();
        let entries = match self.ai.project.activity(&project.id) {
            Some(Ok(entries)) => entries.as_slice(),
            Some(Err(error)) => {
                return list
                    .child(ui::card_error(
                        text::activity_unreadable(error),
                        self.window.theme.get(),
                    ))
                    .into_any_element();
            }
            None => &[],
        };
        if entries.is_empty() {
            return list
                .child(
                    div()
                        .py_2()
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                        .text_color(p.header_muted)
                        .child(crate::i18n::t(text::NO_ACTIVITY)),
                )
                .into_any_element();
        }
        let (documents, replies) = self.activity_titles(&project.id);
        let now = crate::workspace::home::now();
        // An app that reads one document again and again has one line for it,
        // whichever parts it reads.
        let lines: Vec<&[AiActivity]> = entries
            .chunk_by(|a, b| match (&a.event, &b.event) {
                (
                    AiEvent::Read { document, .. },
                    AiEvent::Read {
                        document: other, ..
                    },
                ) => a.app == b.app && document == other,
                _ => false,
            })
            .collect();
        let mut number = entries.len();
        for alike in lines.iter().take(ACTIVITY_SHOWN) {
            // Numbered from the oldest, so a row keeps its control (and
            // focus) as newer lines arrive above it.
            number -= alike.len();
            let mut newest = alike[0].clone();
            if let AiEvent::Read { part, .. } = &mut newest.event
                && alike.iter().any(|entry| entry.event != alike[0].event)
            {
                *part = None;
            }
            let mut line = activity_line(&newest, &documents, &replies, now);
            if alike.len() > 1 {
                line.detail = [line.detail, format!("×{}", alike.len())].join(text::SEPARATOR);
            }
            let target = line.opens.clone();
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .py_1()
                    .child(
                        self.page_control(
                            SharedString::from(format!("project-activity-{number}")),
                            line.text,
                            cx,
                        )
                        .truncate()
                        .when(target.is_none(), |v| v.cursor_default())
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.open_activity(target.as_ref(), window, cx)
                            },
                        )),
                    )
                    .child(
                        div()
                            .px_2()
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                            .text_color(p.header_muted)
                            .truncate()
                            .child(line.detail),
                    ),
            );
        }
        if lines.len() > ACTIVITY_SHOWN {
            list = list.child(
                div()
                    .py_2()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(p.header_muted)
                    .child(text::showing_newest(ACTIVITY_SHOWN, lines.len())),
            );
        }
        list.into_any_element()
    }
}

/// What a row of the AI activity opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Opens {
    Document(String),
    Reply(String),
}

/// One row of the AI activity as the page shows it.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::workspace) struct ActivityLine {
    pub(in crate::workspace) text: String,
    pub(in crate::workspace) detail: String,
    pub(in crate::workspace) opens: Option<Opens>,
}

/// `entry` in words: the app by its product's name, the documents and
/// replies by their titles in mdoc (`documents`, `replies`), and how long
/// ago at `now`.
pub(in crate::workspace) fn activity_line(
    entry: &AiActivity,
    documents: &HashMap<String, String>,
    replies: &HashMap<String, String>,
    now: u64,
) -> ActivityLine {
    let app = crate::ai::connector::display_name(&entry.app);
    let quoted = |title: &String| text::quoted(title);
    let document = |id: &str| documents.get(id).map(quoted);
    let age = crate::workspace::home::age(entry.at, now);
    match &entry.event {
        AiEvent::Read { document: id, part } => {
            let title = document(id);
            let part = part.map(text::part).unwrap_or_default();
            ActivityLine {
                text: text::read(
                    &app,
                    title
                        .clone()
                        .unwrap_or_else(|| crate::i18n::t(text::A_DELETED_DOCUMENT).into()),
                    part,
                ),
                detail: age,
                opens: title.map(|_| Opens::Document(id.clone())),
            }
        }
        AiEvent::Delivered {
            reply,
            document: delivered,
            read,
        } => {
            let (text, opens) = match delivered {
                Some(id) => match document(id) {
                    Some(title) => (
                        text::delivered_document(&app, title),
                        Some(Opens::Document(id.clone())),
                    ),
                    None => (text::delivered_deleted_document(&app), None::<Opens>),
                },
                None => match replies.get(reply) {
                    Some(title) => (
                        text::delivered_reply(&app, quoted(title)),
                        Some(Opens::Reply(reply.clone())),
                    ),
                    None => (text::delivered_deleted_reply(&app), None),
                },
            };
            let from = match read.as_slice() {
                [] => None,
                [first, rest @ ..] => {
                    let first = document(first)
                        .unwrap_or_else(|| crate::i18n::t(text::A_DELETED_DOCUMENT).into());
                    Some(text::from_documents(first, rest.len()))
                }
            };
            ActivityLine {
                text,
                detail: [Some(age), from]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(text::SEPARATOR),
                opens,
            }
        }
    }
}
