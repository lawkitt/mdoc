//! The Replacements panel's rows: group headers and mention rows.
use super::{
    DropTarget, PanelDrag, PanelMenu,
    panel::{PanelEntry, PanelItem, ROW_HEIGHT, ReplacementRow},
};
use crate::i18n::t;
use crate::review::{text, view::localized};
use crate::ui::MenuPanel;
use crate::{document::DocumentView, review::APPLIED_ID, ui, ui::style};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, HighlightStyle, Hsla, Pixels, SharedString,
    StyledText, Window, div, prelude::*, px,
};
use mdoc_pii::Category;
use std::{ops::Range, sync::Arc};

/// The drag ghost: the dragged original as a compact chip.
pub(super) struct DragGhost {
    pub label: Arc<str>,
    pub theme: crate::ui::style::Theme,
}
impl gpui::Render for DragGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
        use gpui::{ParentElement, Styled};
        let palette = self.theme.pdf_style();
        gpui::div()
            .px_2()
            .py_1()
            .rounded(px(crate::ui::tokens::RADIUS_ROW))
            .bg(palette.bg)
            .border_1()
            .border_color(self.theme.applied())
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
            .text_color(palette.header_fg)
            .shadow_md()
            .child(self.label.to_string())
    }
}
/// Starts a panel drag: remembers what is dragged and shows its ghost chip.
fn start_drag(
    weak: gpui::WeakEntity<DocumentView>,
    theme: crate::ui::style::Theme,
) -> impl Fn(&PanelDrag, gpui::Point<Pixels>, &mut Window, &mut App) -> Entity<DragGhost> + 'static
{
    move |drag, _, _, cx| {
        let _ = weak.update(cx, |this, _| {
            this.pii.mapping.dragging = Some(drag.clone());
            this.pii.mapping.drop_target = None;
            this.pii.mapping.drag_in_panel = false;
        });
        let label = match drag {
            PanelDrag::Mention { original, .. } | PanelDrag::Entity { original, .. } => {
                original.clone()
            }
        };
        cx.new(|_| DragGhost { label, theme })
    }
}

/// Both the tooltip and the spoken label use exactly the row's excerpt.
/// Keep the match in view by clipping the lead from the left.
#[derive(Clone, Default)]
pub(super) struct Excerpt {
    pub(super) cell: String,
    pub(super) before: String,
    pub(super) word: String,
    pub(super) after: String,
}

impl Excerpt {
    fn text(&self) -> String {
        let divider = if self.cell.is_empty() { "" } else { " · " };
        format!(
            "{}{divider}{}{}{}",
            self.cell, self.before, self.word, self.after
        )
    }

    pub(super) const MASK: &'static str = "•••";

    fn draw(self, color: Hsla) -> gpui::Div {
        // Keep the lead and match in one shaped run. Separate flex boxes
        // reserve space for the part of the lead that was clipped away.
        let table = !self.cell.is_empty();
        let limit = if table { 6 } else { 12 };
        let lead = if let Some((cut, ch)) = self.before.char_indices().rev().nth(limit) {
            self.before[cut..]
                .split_once(char::is_whitespace)
                .map_or(&self.before[cut + ch.len_utf8()..], |(_, tail)| tail)
        } else {
            &self.before
        };
        let start = lead.len();
        div()
            .min_w_0()
            .flex_1()
            .flex()
            .whitespace_nowrap()
            .when(table, |v| {
                v.child(
                    div()
                        .flex_shrink_0()
                        .max_w(gpui::relative(0.25))
                        .truncate()
                        .child(self.cell),
                )
                .child(div().flex_shrink_0().child(" · "))
            })
            .child(div().min_w_0().flex_1().truncate().child(
                StyledText::new(format!("{lead}{}{}", self.word, self.after)).with_highlights([(
                    start..start + self.word.len(),
                    HighlightStyle {
                        color: Some(color),
                        font_weight: Some(gpui::FontWeight::SEMIBOLD),
                        ..Default::default()
                    },
                )]),
            ))
    }
}

fn number(n: usize, theme: style::Theme) -> gpui::Div {
    div()
        .flex_shrink_0()
        .min_w(px(14.))
        .flex()
        .justify_end()
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
        .text_color(theme.pdf_style().header_muted)
        .child(n.to_string())
}

/// The header text's left edge; the guide sits on it and mention content
/// starts [`MENTION_INSET`] after (one indent level).
const ROW_INSET: f32 = 12.;
pub(super) const MENTION_INSET: f32 = ROW_INSET + 6.;
/// An entity row's mention count fits four digits; a longer one widens the
/// cell rather than squeezing the chevron beside it (#308).
pub(super) const COUNT_WIDTH: f32 = 28.;
pub(super) const CHEVRON_SIZE: f32 = 12.;

/// The vertical line left of a group's mention rows.
fn guide(color: Hsla) -> gpui::Div {
    div()
        .absolute()
        .left(px(ROW_INSET))
        .top_0()
        .bottom_0()
        .w(px(1.))
        .bg(color)
}

/// The ring round the list's current row, over it: as far before its
/// `content` whether that is a name or, past the guide, one of its places.
fn ring(content: f32, color: Hsla) -> gpui::Div {
    div()
        .absolute()
        .top(px(1.))
        .bottom(px(1.))
        .left(px(content - 8.))
        .right(px(4.))
        .rounded(px(crate::ui::tokens::RADIUS_ROW))
        .border_color(color)
        .border_2()
}

impl DocumentView {
    fn spoken(&self, value: &str) -> String {
        if !self.pii.for_ai || !value.contains(Excerpt::MASK) {
            return value.to_owned();
        }
        value
            .replace(Excerpt::MASK, &format!("{} ", t("Hidden name")))
            .trim_end()
            .to_owned()
    }

    pub(super) fn panel_row(
        &self,
        index: usize,
        (row, mention): PanelEntry,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = row.id;
        let muted = self.theme.get().pdf_style().header_muted;
        let hover = Hsla {
            a: 0.35,
            ..self.theme.get().pdf_style().placeholder_bg
        };
        let selected = matches!(mention, PanelItem::Mention(annotation, ..)
            if self.mention_selected(annotation));
        // The row the keys are on is ringed while the list has them.
        let keys = self.pii.mapping.focus.is_focused(window);
        let at = Self::cursor_of(&(row.clone(), mention.clone()))
            .is_some_and(|at| keys && self.pii.mapping.cursor == Some(at));
        let ring = at.then(|| {
            let content = match mention {
                PanelItem::Mention(..) => MENTION_INSET,
                _ => ROW_INSET,
            };
            ring(content, self.theme.get().focus_ring())
        });
        // Flat, full-width rows: the list cursor drives the keyboard.
        // GPUI retains an open tooltip by element id. A Text tip must
        // disappear when switching to For AI, even under a still pointer.
        let base = div()
            .id(SharedString::from(format!(
                "replacement-entry-{index}-{}-{}-{}",
                self.pii.for_ai,
                self.pii.review.revision(),
                self.editor.read(cx).revision()
            )))
            .role(gpui::Role::Button)
            .cursor_pointer()
            .when(!selected, |v| v.hover(move |s| s.bg(hover)))
            .w_full()
            .h(px(ROW_HEIGHT))
            .overflow_hidden()
            .relative()
            .flex()
            .items_center()
            .gap(px(5.))
            .children(ring)
            // Every row of a group accepts drops for that group.
            .drag_over::<PanelDrag>(move |s, drag, _, _| {
                if drag.identity() == id {
                    s
                } else {
                    s.border_1().border_color(muted)
                }
            })
            .on_drag_move::<PanelDrag>(cx.listener(
                move |this, e: &gpui::DragMoveEvent<PanelDrag>, _, cx| {
                    if e.bounds.contains(&e.event.position) {
                        this.drag_over_target(DropTarget::Entity(id), cx);
                    }
                },
            ))
            .on_drop(
                cx.listener(move |this, drag: &PanelDrag, _, cx| this.drop_on_entity(drag, id, cx)),
            );
        match mention {
            PanelItem::Category { entities, mentions } => {
                self.category_row(index, row.category, entities, mentions)
            }
            PanelItem::Mention(annotation, range, n) => {
                self.mention_row(base, &row, annotation, range, n, cx)
            }
            PanelItem::Header => self.header_row(base, &row, window, cx),
            PanelItem::Kept(range, n) => self.kept_row(base, &row, range, n, cx),
            PanelItem::Doubt(range, _) => self.doubt_row(base, range, cx),
            PanelItem::Hint(hint) => self.hint_row(index, hint, cx),
            PanelItem::KeepQuestion(places) => self.keep_question_row(index, places),
            PanelItem::KeepAnswers(places) => self.keep_answers_row(index, places, cx),
        }
    }

    /// A category label over its entities, "● Person 3 (7)": entities, then
    /// mentions. Inert: no hover, focus or drop.
    fn category_row(
        &self,
        index: usize,
        category: Category,
        entities: usize,
        mentions: usize,
    ) -> AnyElement {
        let theme = self.theme.get();
        let palette = theme.pdf_style();
        div()
            .id(SharedString::from(format!("replacement-entry-{index}")))
            .when(cfg!(test), |v| {
                v.debug_selector(move || format!("replacement-category-{}", category.token()))
            })
            .role(gpui::Role::Heading)
            .aria_label(localized(
                "{category}, {entities} names, {mentions} mentions",
                &[
                    ("category", &t(category.label())),
                    ("entities", &entities),
                    ("mentions", &mentions),
                ],
                || text::category_heading(t(category.label()), entities, mentions),
            ))
            .w_full()
            .h(px(ROW_HEIGHT))
            .px(px(ROW_INSET))
            .when(index > 0, |v| v.border_t_1().border_color(palette.border))
            .pb(px(6.))
            .flex()
            .items_end()
            .gap(px(6.))
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
            .text_color(palette.header_muted)
            .child(
                div()
                    .mb(px(5.))
                    .size(px(7.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(theme.category(category)),
            )
            // The group in plain words; each row carries its own count.
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(palette.header_fg)
                    .child(
                        crate::i18n::translation(category.label())
                            .unwrap_or_else(|| text::category_group(category)),
                    ),
            )
            .into_any_element()
    }

    /// A checkbox: ticked will be replaced, unticked keeps the original,
    /// dashed means some mentions are kept. `name` says what it
    /// replaces, so a screen reader tells the boxes apart.
    fn tick_box(
        &self,
        id: impl Into<gpui::ElementId>,
        name: String,
        tick: ui::Check,
        cx: &mut Context<Self>,
        toggle: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        let theme = self.theme.get();
        // In a Project nothing unticks a tick, as there is no Keep there
        // (#1429): its place stays, empty. A Keep left over still ticks.
        if tick == ui::Check::On && self.project.link().is_some() {
            let placeholder = ui::checkbox(ui::Check::On, theme);
            return div().id(id).flex_shrink_0().invisible().child(placeholder);
        }
        div()
            .id(id)
            .role(gpui::Role::CheckBox)
            .aria_label(name)
            .aria_toggled(tick.toggled())
            .flex_shrink_0()
            .child(ui::checkbox(tick, theme))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                window.focus(&this.pii.mapping.focus, cx);
                toggle(this, window, cx);
            }))
    }

    /// An entity row: checkbox, original, alias. A click jumps to its first
    /// mention; the chevron shows its mentions; the alias edits in place.
    fn header_row(
        &self,
        base: gpui::Stateful<gpui::Div>,
        row: &ReplacementRow,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = row.id;
        let theme = self.theme.get();
        let palette = theme.pdf_style();
        let mapping = &self.pii.mapping;
        let expanded = mapping.expanded.contains(&id);
        let tick = row.tick();
        let kept_only = tick == ui::Check::Off;
        // "Link to ALIAS" while another group's row is dragged here.
        let link_hint = (cx.has_active_drag() || mapping.key_moving)
            && mapping.drop_target == Some(DropTarget::Entity(id))
            && mapping
                .dragging
                .as_ref()
                .is_some_and(|d| d.identity() != id);
        let current = row.category;
        let menu = (mapping.panel_menu == Some(PanelMenu::Category(id)))
            .then(|| self.entity_category_menu(id, current, window, cx));
        // Right-click changes the entity's category; the menu hangs here.
        let category = div()
            .id(SharedString::from(format!("header-category-{id}")))
            .when(cfg!(test), |v| {
                v.debug_selector(move || format!("header-category-{id}"))
            })
            .w(px(0.))
            .h_full();
        let alias = if (mapping.header_edit.as_ref()).is_some_and(|(edited, _)| *edited == id) {
            div()
                .id(SharedString::from(format!("header-alias-edit-{id}")))
                .w(px(112.))
                .flex_shrink_0()
                .text_color(theme.applied())
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(|_, _, cx| cx.stop_propagation())
                .on_key_down(
                    cx.listener(move |this, e: &gpui::KeyDownEvent, window, cx| {
                        match e.keystroke.key.as_str() {
                            "enter" => this.commit_header_alias(id, window, cx),
                            "escape" => this.cancel_header_alias(window, cx),
                            _ => return,
                        }
                        cx.stop_propagation();
                    }),
                )
                .child(mapping.header_alias.clone())
                .into_any_element()
        } else if link_hint {
            div()
                .flex_shrink_0()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                .text_color(theme.applied())
                .child(text::link_to(&row.alias))
                .into_any_element()
        } else if kept_only {
            div()
                .flex_shrink_0()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                .text_color(palette.header_muted)
                .child(crate::i18n::translation("Kept").unwrap_or(text::KEPT_TAG))
                .into_any_element()
        } else {
            let alias = row.alias.clone();
            div()
                .id(SharedString::from(format!("header-alias-{id}")))
                .when(cfg!(test), |v| {
                    v.debug_selector(move || format!("header-alias-{id}"))
                })
                .flex_shrink_0()
                .max_w(gpui::relative(0.37))
                .truncate()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                .text_color(theme.applied())
                .tooltip(style::tooltip(row.alias.clone(), theme))
                .cursor(gpui::CursorStyle::IBeam)
                .child(row.alias.clone())
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.edit_header_alias(id, alias.clone(), window, cx);
                }))
                .into_any_element()
        };
        let total = row.mentions + row.kept;
        let chevron = div()
            .id(SharedString::from(format!("entity-expand-{id}")))
            .when(cfg!(test), |v| {
                v.debug_selector(move || format!("entity-expand-{id}"))
            })
            .aria_label(if expanded {
                t(text::HIDE_MENTIONS)
            } else {
                t(text::SHOW_MENTIONS)
            })
            .flex_shrink_0()
            .min_w(px(COUNT_WIDTH + 2. + CHEVRON_SIZE))
            .h(px(20.))
            .flex()
            .items_center()
            .justify_end()
            .gap(px(2.))
            .rounded(px(crate::ui::tokens::RADIUS_SMALL))
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
            .text_color(palette.header_muted)
            .hover(move |s| s.bg(palette.placeholder_bg))
            .when(total > 1, |v| {
                v.child(
                    div()
                        .when(cfg!(test), |v| {
                            v.debug_selector(move || format!("entity-count-{id}"))
                        })
                        .flex_shrink_0()
                        .min_w(px(COUNT_WIDTH))
                        .flex()
                        .justify_end()
                        .child(total.to_string()),
                )
            })
            .when(total > 0, |v| {
                v.child(
                    gpui::svg()
                        .when(cfg!(test), |v| {
                            v.debug_selector(move || format!("entity-chevron-{id}"))
                        })
                        .data(if expanded {
                            ui::Icon::ChevronDown.data()
                        } else {
                            ui::Icon::ChevronRight.data()
                        })
                        .flex_shrink_0()
                        .size(px(CHEVRON_SIZE))
                        .text_color(palette.header_muted),
                )
            })
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_group(id, cx);
            }));
        base.aria_label(localized(
            "{original} to {alias}, {mentions} mentions, {applied} applied, {kept} kept, {state}",
            &[
                ("original", &row.original),
                ("alias", &row.alias),
                ("mentions", &row.mentions),
                ("applied", &row.applied),
                ("kept", &row.kept),
                ("state", &t(if expanded { "expanded" } else { "collapsed" })),
            ],
            || {
                text::identity_row(
                    &row.original,
                    &row.alias,
                    row.mentions,
                    row.applied,
                    row.kept,
                    expanded,
                )
            },
        ))
        .when(cfg!(test), |v| {
            v.debug_selector(move || format!("identity-{id}"))
        })
        .px(px(ROW_INSET))
        .when(expanded, |v| {
            v.bg(Hsla {
                a: 0.48,
                ..palette.placeholder_bg
            })
        })
        .when(mapping.key_moving && link_hint, |v| {
            v.border_1().border_color(palette.header_muted)
        })
        .child(
            self.tick_box(
                SharedString::from(format!("entity-tick-{id}")),
                localized(
                    "Replace {original} with {alias}",
                    &[("original", &row.original), ("alias", &row.alias)],
                    || text::replace_with(&row.original, &row.alias),
                ),
                tick,
                cx,
                move |this, window, cx| this.toggle_entity(id, window, cx),
            )
            .when(cfg!(test), |v| {
                v.debug_selector(move || format!("entity-tick-{id}"))
            }),
        )
        .child(
            div()
                .when(cfg!(test), |v| {
                    v.debug_selector(move || format!("header-original-{id}"))
                })
                .min_w_0()
                .flex_1()
                .truncate()
                .when(kept_only, |v| v.text_color(palette.header_muted))
                .child(row.original.to_string()),
        )
        .child(self.with_dropdown(category, menu, Some(px(8.)), cx))
        .child(alias)
        .child(chevron)
        .on_mouse_down(
            gpui::MouseButton::Right,
            cx.listener(move |this, _, window, cx| {
                this.toggle_category_menu(id, current, window, cx)
            }),
        )
        // A click toggles the group: opening shows its mentions and the popup
        // on the first one; closing folds it away.
        .on_click(cx.listener(move |this, _, window, cx| this.toggle_identity_row(id, window, cx)))
        .on_drag(
            PanelDrag::Entity {
                identity: id,
                original: row.original.clone(),
            },
            start_drag(cx.entity().downgrade(), theme),
        )
        .into_any_element()
    }

    /// A kept mention under its entity: unticked, muted; ticking proposes it
    /// again, a click shows it in the text.
    fn kept_row(
        &self,
        base: gpui::Stateful<gpui::Div>,
        row: &ReplacementRow,
        range: Range<usize>,
        n: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = row.id;
        let theme = self.theme.get();
        let palette = theme.pdf_style();
        let excerpt = self.readable_mention(&range, cx);
        let word = self.spoken(&excerpt.text());
        let start = range.start;
        let tick_range = range.clone();
        base.aria_label(localized(
            "{word}: original kept",
            &[("word", &word)],
            || text::original_kept(&word),
        ))
        .when(cfg!(test), |v| {
            v.debug_selector(move || format!("kept-{start}"))
        })
        .pl(px(MENTION_INSET))
        .pr_3()
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
        .text_color(palette.header_muted)
        .child(guide(palette.border))
        .child(number(n, theme))
        .tooltip(style::tooltip(excerpt.text(), theme))
        .child(
            self.tick_box(
                SharedString::from(format!("kept-tick-{start}")),
                localized("Replace {word}", &[("word", &word)], || {
                    text::replace_word(&word)
                }),
                ui::Check::Off,
                cx,
                move |this, _, cx| this.retick_mention(id, tick_range.clone(), cx),
            )
            .when(cfg!(test), |v| {
                v.debug_selector(move || format!("kept-tick-{start}"))
            }),
        )
        .child(excerpt.draw(palette.header_fg))
        .on_click(cx.listener(move |this, _, window, cx| this.open_kept_row(start, window, cx)))
        .into_any_element()
    }

    /// A place that may be someone else (#1880): its snippet and where it
    /// is decided, without a checkbox; a click opens its card in Text, and
    /// shows the place in a view without cards.
    fn doubt_row(
        &self,
        base: gpui::Stateful<gpui::Div>,
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.get();
        let palette = theme.pdf_style();
        let excerpt = self.readable_mention(&range, cx);
        let shown = self.spoken(&excerpt.text());
        let start = range.start;
        base.aria_label(localized(
            "{word}: possible match, review on its card",
            &[("word", &shown)],
            || text::possible_match_of(&shown),
        ))
        .when(cfg!(test), |v| {
            v.debug_selector(move || format!("doubt-{start}"))
        })
        .pl(px(MENTION_INSET))
        .pr_3()
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
        .child(guide(palette.border))
        .tooltip(style::tooltip(excerpt.text(), theme))
        .child(excerpt.draw(theme.proposed()))
        .child(
            div()
                .flex_shrink_0()
                .max_w(gpui::relative(0.54))
                .truncate()
                .text_color(palette.header_muted)
                .child(t(text::POSSIBLE_MATCH_ROW)),
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            this.pii.dismiss_popup();
            if this.comparing_texts() || this.pii.for_ai {
                this.reveal_replacement_offset(start, cx);
                this.flash_in_for_ai(range.clone(), cx);
                cx.notify();
            } else {
                this.open_card_at(start, window, cx)
            }
        }))
        .into_any_element()
    }

    fn mention_selected(&self, annotation: u64) -> bool {
        self.active_annotation() == Some(annotation)
            && (self.pii.popup.is_some() || self.pii.mapping.panel_selected)
    }

    /// One mention under an expanded entity: indented, its checkbox and its
    /// snippet on one line.
    fn mention_row(
        &self,
        base: gpui::Stateful<gpui::Div>,
        row: &ReplacementRow,
        annotation: u64,
        range: Range<usize>,
        n: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.get();
        let applied = annotation & APPLIED_ID != 0;
        let current = self.mention_selected(annotation);
        let original = if applied {
            let review = &self.pii.review;
            review.applied_wording(review.applied_occurrence(annotation & !APPLIED_ID).unwrap())
        } else {
            let candidate = self.pii.review.candidate(annotation).unwrap();
            self.pii
                .review
                .variant(candidate.variant)
                .unwrap()
                .original
                .clone()
        };
        let excerpt = self.readable_mention(&range, cx);
        let shown = self.spoken(&excerpt.text());
        let palette = theme.pdf_style();
        let state = if applied {
            theme.applied()
        } else {
            theme.proposed()
        };
        base.aria_label(format!(
            "{n}. {shown}{}",
            if applied { t(text::COMMA_APPLIED) } else { "" }
        ))
        .tooltip(style::tooltip(excerpt.text(), theme))
        .when(cfg!(test), |v| {
            v.debug_selector(move || format!("mention-{annotation}"))
        })
        .pl(px(MENTION_INSET))
        .pr_3()
        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
        .when(current, |v| v.bg(palette.placeholder_bg))
        .child(guide(palette.border))
        .child(number(n, theme))
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            if this.pii.mapping.hover_mention(annotation, *hovered) {
                cx.notify();
            }
        }))
        .child(
            self.tick_box(
                SharedString::from(format!("mention-tick-{annotation}")),
                {
                    let word = self.spoken(&excerpt.word);
                    localized("Replace {word}", &[("word", &word)], || {
                        text::replace_word(&word)
                    })
                },
                ui::Check::On,
                cx,
                move |this, _, cx| this.toggle_mention(annotation, cx),
            )
            .when(cfg!(test), |v| {
                v.debug_selector(move || format!("mention-tick-{annotation}"))
            }),
        )
        .child(excerpt.draw(state))
        // A mention row opens the popup on that mention.
        .on_click(cx.listener(move |this, _, window, cx| {
            this.open_from_panel(annotation, window, cx);
        }))
        // Middle click keeps this original; ⌘ same text, ⇧⌘ all.
        .on_mouse_down(
            gpui::MouseButton::Middle,
            cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.middle_click_mention(annotation, e.modifiers, true, window, cx);
            }),
        )
        .on_drag(
            PanelDrag::Mention {
                identity: row.id,
                range: range.clone(),
                original,
            },
            start_drag(cx.entity().downgrade(), theme),
        )
        .into_any_element()
    }

    pub(super) fn panel_category_id(category: Category) -> SharedString {
        SharedString::from(format!("panel-category-{}", category.token()))
    }

    fn entity_category_menu(
        &self,
        id: u64,
        current: Category,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let enabled = !self.pii.scanning();
        let scroll = &self.pii.mapping.category_scroll;
        self.menu_surface("panel-category-menu")
            .role(gpui::Role::Menu)
            .max_h((window.viewport_size().height - px(20.)).max(px(0.)))
            .overflow_y_scroll()
            .track_scroll(scroll)
            .menu_focus(
                &self.pii.mapping.category_menu.menu_focus,
                "UiPanel UiMenu MenuList",
                cx,
                |this, window, cx| {
                    this.close_panel_menu(window, cx);
                    cx.stop_propagation();
                },
            )
            .menu_dismiss(cx, move |_, _, window, cx| {
                // Let the press focus its destination or open a different row.
                cx.defer_in(window, move |this, window, cx| {
                    if this.pii.mapping.panel_menu == Some(PanelMenu::Category(id)) {
                        this.close_panel_menu(window, cx);
                    }
                });
            })
            .children(Category::ALL.into_iter().map(|category| {
                let key = Self::panel_category_id(category);
                let row = self
                    .menu_row(
                        key.clone(),
                        t(category.label()),
                        "",
                        Some(category == current),
                        enabled,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.pick_identity_category(id, category, current, window, cx)
                    }));
                ui::reveal_focus(row, self.pii.popup_control_focus(key, cx), scroll.clone())
            }))
            // Not a name for the whole identity, last.
            .child(self.category_menu_divider())
            .child(ui::reveal_focus(
                self.menu_action_row("panel-not-a-name", t(text::NOT_A_NAME), "", enabled, cx)
                    .aria_label(t(text::NOT_A_NAME))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_category_for_change(window, cx);
                        this.not_a_name_identity(id, cx);
                    })),
                self.pii.popup_control_focus("panel-not-a-name", cx),
                scroll.clone(),
            ))
            .into_any_element()
    }
}
