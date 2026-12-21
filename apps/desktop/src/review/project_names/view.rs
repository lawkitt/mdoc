//! How the Project's names draw under the Replacements panel: the names
//! this document doesn't mention, and the field that adds one.
use crate::i18n::t;
use crate::review::{text, view::localized};
use crate::{document::DocumentView, ui};
use gpui::{AnyElement, Context, SharedString, div, prelude::*, px};

impl DocumentView {
    /// The names its door holds, one per group: a name merged into another
    /// shows as that one, its wordings after the shown name's own. A group
    /// with no wording is none.
    pub(crate) fn name_groups(&self) -> Vec<mdoc_pii::names::NameView> {
        crate::names::groups(&self.pii.review.names().names())
    }

    /// Project names this document doesn't mention, folded under the panel
    /// footer, with a field to add a name to the Project.
    pub(crate) fn project_names_section(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let link = self.project.link()?;
        let theme = self.theme.get();
        let palette = theme.pdf_style();
        let absent: Vec<_> = (self.name_groups().into_iter())
            .filter(|c| !self.project_alias_is_present(&c.alias, cx))
            .collect();
        let unused = self.project.unused();
        let open = self.project_names_open;
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .on_action(cx.listener(
                    |this, _: &crate::workspace::ConfirmProjectName, window, cx| {
                        this.confirm_project_name(window, cx)
                    },
                ))
                .on_action(cx.listener(
                    |this, _: &crate::workspace::CancelProjectName, window, cx| {
                        this.cancel_project_name(window, cx)
                    },
                ))
                .child(
                    ui::control(
                        "project-names-toggle",
                        {
                            let mark = if open { "▾" } else { "▸" };
                            if absent.is_empty() {
                                localized(
                                    "{mark} Add a name to “{project}”",
                                    &[("mark", &mark), ("project", &link.name)],
                                    || text::add_a_name_to(mark, &link.name),
                                )
                            } else {
                                localized(
                                    "{mark} In “{project}”, not in this document ({n})",
                                    &[
                                        ("mark", &mark),
                                        ("project", &link.name),
                                        ("n", &absent.len()),
                                    ],
                                    || text::in_project_not_here(mark, &link.name, absent.len()),
                                )
                            }
                        },
                        theme,
                        true,
                    )
                    .when(cfg!(test), |v| {
                        v.debug_selector(|| "project-names-toggle".into())
                    })
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(palette.header_muted)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.toggle_project_names(window, cx)),
                    ),
                )
                .when(open, |v| {
                    v.when(!absent.is_empty(), |v| {
                        v.child(
                            div()
                                .id("project-names")
                                .when(cfg!(test), |v| v.debug_selector(|| "project-names".into()))
                                .max_h(px(160.))
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .children(absent.iter().map(|c| {
                                    div()
                                        .flex()
                                        .gap_2()
                                        .px_2()
                                        .text_size(crate::ui::tokens::text(
                                            crate::ui::tokens::TEXT_SMALL,
                                        ))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .child(c.wordings[0].1.to_string()),
                                        )
                                        .when(unused.contains(&c.id), |v| {
                                            v.child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "project-name-unused-{}",
                                                        c.alias
                                                    )))
                                                    .when(cfg!(test), {
                                                        let alias = c.alias.clone();
                                                        move |v| {
                                                            v.debug_selector(move || {
                                                                format!(
                                                                    "project-name-unused-{alias}"
                                                                )
                                                            })
                                                        }
                                                    })
                                                    .flex_shrink_0()
                                                    .text_color(palette.header_muted)
                                                    .child(t(text::UNUSED)),
                                            )
                                        })
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .text_color(theme.applied())
                                                .child(c.alias.clone()),
                                        )
                                })),
                        )
                    })
                    .children(self.project_term.clone().map(|input| {
                        div()
                            .mx_2()
                            .px_1()
                            .rounded(px(crate::ui::tokens::RADIUS_SMALL))
                            .border_1()
                            .border_color(palette.border)
                            .child(input)
                    }))
                })
                .into_any_element(),
        )
    }
}
