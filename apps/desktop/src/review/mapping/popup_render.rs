//! How the replacement popup draws, anchored at its word: its alias field,
//! its menus and its scope control.
use super::{
    Marked, Scope,
    panel_rows::Excerpt,
    popup::{self, Step},
};
use crate::i18n::t;
use crate::review::shown::number_of;
use crate::review::text;
use crate::review::view::{counted, localized};
use crate::ui::MenuPanel;
use crate::{
    document::DocumentView,
    review::{
        PiiClosePopup, PiiConfirm, Popup,
        shown::{Kind, Name},
    },
    ui::style,
};
use gpui::{
    Animation, AnimationExt, AnyElement, App, Context, Focusable, Hsla, SharedString, Window,
    anchored, deferred, div, prelude::*, px, uniform_list,
};
use mdoc_pii::Category;
use mdoc_session::open::{Choice, Who};
use std::{ops::Range, sync::Arc, time::Duration};

/// The name card's padding above its rows and under its decision.
const CARD_PAD: gpui::Pixels = px(12.);
/// Between the card's rows.
const CARD_GAP: gpui::Pixels = px(6.);

fn replace_label(n: usize) -> String {
    if n == 1 {
        t("Replace here").to_owned()
    } else {
        counted("Replace in {n} places", n, text::replace_in)
    }
}

/// The quiet button look: a thin border, regular weight.
fn secondary(v: crate::ui::Control, theme: crate::ui::style::Theme) -> crate::ui::Control {
    v.px_3()
        .py_1()
        .rounded(px(crate::ui::tokens::RADIUS_ROW))
        .border_1()
        .border_color(theme.pdf_style().border)
}
/// The alias cue: one soft accent glow, `delay` ms after the popup opens.
fn cue_glow(delta: f32, delay: f32, accent: Hsla) -> Hsla {
    const TOTAL: f32 = 850.;
    let local = ((delta * TOTAL - delay) / 700.).clamp(0., 1.);
    Hsla {
        a: 0.24 * (local * std::f32::consts::PI).sin(),
        ..accent
    }
}
impl DocumentView {
    pub(super) fn readable_mention(&self, range: &Range<usize>, cx: &App) -> Excerpt {
        let editor = self.editor.read(cx);
        let source = editor.text();
        if source.get(range.clone()).is_none() {
            return Default::default();
        }
        // Text uses the editor's substitutions. For AI must never restore
        // one, even during a view switch. Omit any pending, ambiguous or
        // kept wording in the match, adjacent context and table label.
        let projection = self.replacement_projection(cx);
        let key = (range.clone(), self.pii.for_ai);
        if let Some(excerpt) = projection.excerpts.lock().unwrap().get(&key) {
            return excerpt.clone();
        }
        let (mut start, mut end) = snippet_bounds(source, range);
        // Its own line, unless the name is all it says; a table row always.
        let line = source[..range.start].rfind('\n').map_or(0, |at| at + 1)
            ..(source[range.end..].find('\n')).map_or(source.len(), |at| range.end + at);
        let in_table = source[line.start..].trim_start().starts_with('|');
        let says = |text: &str| text.chars().any(char::is_alphabetic);
        if in_table || says(&source[line.start..range.start]) || says(&source[range.end..line.end])
        {
            (start, end) = (start.max(line.start), end.min(line.end));
        }
        // The editor hides a complete image atom, but a cut through
        // its alt text can expose the file name. Hide the syntax on both
        // sides even when a name or the excerpt edge splits the image.
        let mut cuts = Vec::new();
        let from = source[..start.min(line.start)]
            .rfind('\n')
            .map_or(0, |i| i + 1);
        let to = source[end.max(line.end)..]
            .find('\n')
            .map_or(source.len(), |i| end.max(line.end) + i);
        let mut offset = from;
        for row in source[from..to].split('\n') {
            for (image, target) in mdoc_markdown::spans::inline_image_spans(row) {
                cuts.push(offset + image.start..offset + image.start + 2);
                cuts.push(offset + target.start - 2..offset + image.end);
            }
            offset += row.len() + 1;
        }
        let visible = |span: Range<usize>| {
            let mut at = span.start;
            let mut out = String::new();
            for cut in &cuts {
                if cut.end <= at {
                    continue;
                }
                if cut.start >= span.end {
                    break;
                }
                if at < cut.start {
                    out.push_str(&editor.visible_text(at..cut.start));
                }
                at = cut.end;
            }
            if at < span.end {
                out.push_str(&editor.visible_text(at..span.end));
            }
            out
        };
        let read = |span: Range<usize>| {
            if !self.pii.for_ai {
                return visible(span);
            }
            if editor.shows_substitution_in(span.clone()) {
                return Excerpt::MASK.into();
            }
            let mut out = String::new();
            let mut at = span.start;
            let first = projection
                .unreplaced
                .partition_point(|hidden| hidden.end <= at);
            for hidden in &projection.unreplaced[first..] {
                if hidden.start >= span.end {
                    break;
                }
                if hidden.start > at {
                    out.push_str(&visible(at..hidden.start));
                }
                out.push_str(Excerpt::MASK);
                at = hidden.end;
            }
            if at < span.end {
                out.push_str(&visible(at..span.end));
            }
            out
        };
        if !in_table && start >= line.start {
            let row = &source[line.clone()];
            if let Some(len) = mdoc_markdown::lines::task_prefix(row)
                .map(|(len, ..)| len)
                .or_else(|| mdoc_markdown::lines::list_prefix(row).map(|(len, ..)| len))
            {
                start = start.max((line.start + len).min(range.start));
            }
        }
        // In a table, its cell after the row's first one, which says whose
        // row it is; in the first cell, what follows it.
        let mut label = String::new();
        if in_table {
            let bars = |range: Range<usize>| -> Vec<usize> {
                (source[range.clone()].match_indices('|'))
                    .map(|(at, _)| range.start + at)
                    .filter(|&at| !source[..at].ends_with('\\'))
                    .collect()
            };
            let cells = bars(line.start..range.start);
            if let (Some(&first), Some(&second), Some(&own)) =
                (cells.first(), cells.get(1), cells.last())
            {
                label = read(first + 1..second);
                start = start.max(own + 1);
                let next = bars(range.end..line.end).first().copied();
                end = end.min(next.unwrap_or(line.end));
            }
        }
        // Keep the spaces around the mark after removing Markdown.
        // In particular, the source immediately beside it may be "**".
        let clean = |value: String| {
            let mut out = String::new();
            for ch in value.chars() {
                if ch == '\t' {
                    out.push_str(" · ");
                } else if !ch.is_whitespace() {
                    out.push(ch);
                } else if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            out
        };
        let cell = clean(label);
        let cell = cell.trim_matches([' ', '·']);
        // A destination is invisible in the editor, but it can itself
        // be the selected place. Never fall back to source text in For AI.
        let mut word = clean(read(range.clone()));
        if word.trim().is_empty() {
            word = if self.pii.for_ai {
                (self.pii.shown.places.iter())
                    .find(|one| one.range == *range && one.kind == Kind::Replaced)
                    .map_or_else(|| Excerpt::MASK.to_owned(), |one| one.alias.clone())
            } else {
                editor.display_text(range.clone())
            };
        }
        let mut before = clean(read(start..range.start))
            .trim_start_matches([' ', '·'])
            .to_owned();
        if !before.is_empty()
            && source[line.start..range.start].contains("](")
            && visible(range.clone()).is_empty()
        {
            before.push_str(" · ");
        }
        let excerpt = Excerpt {
            cell: cell.into(),
            before,
            word,
            after: clean(read(range.end..end))
                .trim_end_matches([' ', '·'])
                .into(),
        };
        projection
            .excerpts
            .lock()
            .unwrap()
            .insert(key, excerpt.clone());
        excerpt
    }
    pub(super) fn popup_control(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        enabled: bool,
        cx: &App,
    ) -> crate::ui::Control {
        let id = id.into();
        let debug = id.to_string();
        self.pii.reveal_popup_control(
            id.clone(),
            crate::ui::control(id, label, self.theme.get(), enabled)
                .when(cfg!(test), |v| v.debug_selector(move || debug.clone())),
            cx,
        )
    }
    /// A floating-menu row.
    pub(super) fn menu_control(
        &self,
        id: impl Into<gpui::ElementId>,
        enabled: bool,
        cx: &App,
    ) -> crate::ui::Control {
        self.fixed_control(id, "", enabled, cx)
    }
    /// A control outside the card's scrolling rows: focusing it must not
    /// scroll them (and shift it between press and release, dropping the
    /// click).
    pub(super) fn fixed_control(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        enabled: bool,
        cx: &App,
    ) -> crate::ui::Control {
        let id = id.into();
        let debug = id.to_string();
        let focus = self.pii.popup_control_focus(id.clone(), cx);
        crate::ui::control(id, label, self.theme.get(), enabled)
            .when(cfg!(test), |v| v.debug_selector(move || debug.clone()))
            .track_focus(&focus)
    }
    /// The mention bar, placed in the scrolled content
    /// beside the editor so it moves with its mention in the same frame.
    pub(in crate::review) fn replacement_popup(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !matches!(self.pii.popup, Some(Popup::Selection)) {
            return None;
        }
        let annotation = self.active_annotation()?;
        let id = self.selected_entity()?;
        let (alias, category) = self.selected_name()?;
        let range = self.active_replacement_range()?;
        let original = self.active_original()?;
        let kept = self.active_is_kept();
        // A kept mention shows its name read-only; Review again brings the
        // alias and category controls back.
        let identity = self.active_name().filter(|_| !kept);
        let blocked = self.active_place().and_then(|place| place.blocked);
        let mapping = &self.pii.mapping;
        let theme = self.theme.get();
        let palette = theme.pdf_style();
        let enabled = !self.pii.scanning();
        let applied = !kept && !self.active_is_asked();
        // Cancel addition while this mention's addition is the latest step.
        // Once replaced it is a name as any other: taken back here, it would
        // stand bare in the text (#2328).
        let cancel = self.active_is_asked()
            && mapping
                .added_at(self.editor.read(cx).history_id())
                .is_some_and(|(added, steps)| steps == 1 && added.original == original);
        let mentions = self.popup_occurrences(id);
        let index = mentions
            .iter()
            .position(|(a, _)| *a == annotation)
            .unwrap_or(0);
        let pending = self.scoped_count(mapping.scope, Kind::Asked);
        let replaced = self.scoped_count(mapping.scope, Kind::Replaced);
        let draft = mapping.alias.read(cx).value().trim().to_string();
        let changed = draft != alias;
        let renamed = (self
            .selected_choice()
            .filter(|_| changed && !draft.is_empty()))
        .and_then(|choice| self.renamed(choice, &draft));
        let input_focused = mapping.alias.read(cx).focus_handle(cx).is_focused(window);
        // Its menu opens by a click, an arrow key or what is typed: Tab goes
        // through the field.
        let choices = identity.is_some()
            && (mapping.pickers.alias
                || (input_focused && changed)
                || mapping.alias_menu_focus.contains_focused(window, cx));
        let query = if changed {
            draft.to_lowercase()
        } else {
            String::new()
        };
        let targets: Arc<[_]> = if choices {
            self.alias_targets(&query, false).into()
        } else {
            Vec::new().into()
        };
        // Contacts and identifiers can belong to a person or organization;
        // the category menu holds that choice. A case number
        // belongs to the dispute, not to one party. Only names have an owner.
        let ownable = identity.is_some_and(|name| {
            name.number().is_some()
                && (name.belongs.is_some()
                    || !matches!(
                        name.category,
                        Category::Person
                            | Category::Organization
                            | Category::Date
                            | Category::CaseNumber
                            | Category::Other
                    ))
        });
        let owner = identity
            .and_then(|name| name.belongs)
            .and_then(|owner| self.pii.open.names().alias(owner));
        // The alias stands for another wording too: say whose, by its
        // fullest wording.
        let same_as = (identity.map(Name::words)).filter(|name| *name != original);

        // Geometry, in the editor's own coordinates. The card leaves its
        // name's cell or lines readable where there is room (`card_place`),
        // and hides (keeping its state) while the name is scrolled out of
        // view.
        let editor = self.editor.read(cx);
        let line = (editor.base_line_height() * 0.25).max(px(8.));
        let hidden = editor.annotation_is_hidden(annotation);
        let local = editor.annotation_surroundings(annotation, range.start);
        if local.is_some() {
            self.pii.popup_anchor.set(local);
        }
        let layer = self.pii.popup_layer.get();
        if local.is_none() || layer.is_none() {
            // Not painted yet (new text or first frame): look again next frame.
            window.request_animation_frame();
        }
        // Until both are known the bar stays in the tree (it holds focus and
        // the keys) but invisible, never drawn at a guessed spot.
        let placed = local.or(self.pii.popup_anchor.get()).zip(layer);
        let (anchor, (layer, scrolled)) = placed.unwrap_or_default();
        let origin = layer + (self.scroll.offset() - scrolled);
        let view = self.scroll.bounds();
        let view = gpui::Bounds::new(view.origin - origin, view.size);
        let (name, around) = anchor;
        let offscreen =
            placed.is_none() || name.bottom() < view.top() || name.top() > view.bottom();
        // The card fits its content, capped at the view.
        let max_width = (view.size.width - px(16.)).max(px(120.));
        let size = self.pii.card_size();
        let size = gpui::size(size.width.min(max_width), size.height);
        let last = (self.pii.popup_side.get())
            .filter(|(_, size)| *size == view.size)
            .map(|(side, _)| side);
        let place = crate::review::card_place::place(name, around, view, size, line, last);
        if !offscreen {
            (self.pii.popup_side).set(place.side.map(|side| (side, view.size)));
        }
        let height = place.room;
        let (corner, x, y) = if offscreen {
            // Out of the window entirely, so its hitbox covers nothing.
            (gpui::Anchor::TopLeft, place.at.x, px(-100_000.))
        } else if place.up {
            (gpui::Anchor::BottomLeft, place.at.x, place.at.y)
        } else {
            (gpui::Anchor::TopLeft, place.at.x, place.at.y)
        };
        // Re-recorded by whichever menu paints this frame.
        mapping.menu_bounds.set(None);
        let panel = crate::ui::panel("direct-replacement-popup", theme)
            .when(cfg!(test), |v| {
                v.debug_selector(|| "pseudonym-popup".into())
            })
            .key_context(if choices || input_focused {
                "PseudonymReview UiPanel PiiChooser"
            } else {
                "PseudonymReview UiPanel"
            })
            .tab_group()
            .tab_stop(false)
            .track_focus(&self.pii.focus)
            .map(|v| self.popup_decision_actions(v, cx))
            .child(self.typing_past_card(cx))
            // A card a name's decision fits in, narrower in a narrow view.
            .w(px(336.).min(max_width))
            // The floating surface: in Dark a step above the page, so the
            // card doesn't sink into it.
            .bg(theme.palette().floating)
            .max_h(height)
            .rounded(px(crate::ui::tokens::RADIUS_CARD))
            .border_color(theme.popup_border())
            .shadow(crate::ui::tokens::floating_shadow(theme))
            .flex()
            .flex_col()
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
            // Hidden by opacity, not visibility: a hidden element skips paint,
            // where its key and action listeners register.
            .when(offscreen, |v| v.opacity(0.))
            .on_action(cx.listener(|this, _: &crate::ui::NextControl, window, cx| {
                crate::ui::cycle(window, cx, Some(&this.pii.focus), false);
                cx.stop_propagation();
            }))
            .on_action(
                cx.listener(|this, _: &crate::ui::PreviousControl, window, cx| {
                    crate::ui::cycle(window, cx, Some(&this.pii.focus), true);
                    cx.stop_propagation();
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::review::PiiNextChoice, _, cx| {
                    this.step_alias_choice(false, cx);
                    cx.stop_propagation();
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::review::PiiPreviousChoice, _, cx| {
                    this.step_alias_choice(true, cx);
                    cx.stop_propagation();
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::review::PiiOpenChoice, window, cx| {
                    this.open_alias_choice(window, cx);
                    cx.stop_propagation();
                }),
            )
            .on_action(cx.listener(|this, _: &PiiClosePopup, window, cx| {
                this.escape_popup(window, cx);
                cx.stop_propagation();
            }))
            // Document undo from the popup, which keeps focus after a keep.
            .on_action(cx.listener(|this, _: &mdoc_editor::Undo, window, cx| {
                this.undo_last_step(window, cx);
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|this, _: &mdoc_editor::Redo, window, cx| {
                this.redo_last_step(window, cx);
                cx.stop_propagation();
            }))
            .on_action(cx.listener(
                |this, _: &crate::review::PopupPreviousMention, window, cx| {
                    this.step_identity_occurrence(Step::Previous, window, cx);
                    cx.stop_propagation();
                },
            ))
            .on_action(
                cx.listener(|this, _: &crate::review::PopupNextMention, window, cx| {
                    this.step_identity_occurrence(Step::Next, window, cx);
                    cx.stop_propagation();
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::review::PopupFirstMention, window, cx| {
                    this.step_identity_occurrence(Step::First, window, cx);
                    cx.stop_propagation();
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::review::PopupLastMention, window, cx| {
                    this.step_identity_occurrence(Step::Last, window, cx);
                    cx.stop_propagation();
                }),
            )
            .on_action(
                cx.listener(|this, _: &PiiConfirm, window, cx| this.confirm_popup(window, cx)),
            )
            // The second press of a double click on an answer.
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| {
                if this.still_answering(cx) {
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down_out(
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    let mapping = &this.pii.mapping;
                    if [&mapping.bounds, &mapping.menu_bounds]
                        .iter()
                        .any(|b| b.get().is_some_and(|b| b.contains(&event.position)))
                    {
                        return;
                    }
                    this.close_pii_popup(&PiiClosePopup, window, cx);
                }),
            );
        // Its place among this name's places, to step through them.
        let stepper = (mentions.len() > 1).then(|| {
            let step = |id: &'static str, sign: &'static str, label, tip: String, step: Step| {
                self.popup_control(id, sign, true, cx)
                    .size(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .aria_label(label)
                    .tooltip(crate::ui::style::tooltip(tip, theme))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.step_identity_occurrence(step, window, cx)
                    }))
            };
            let (previous, next) = (
                localized(
                    "Previous mention of {alias} (←)",
                    &[("alias", &alias)],
                    || text::previous_mention_of(&alias),
                ),
                localized(
                    "Next mention of {alias} (→)",
                    &[("alias", &alias)],
                    || text::next_mention_of(&alias),
                ),
            );
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .h(px(24.))
                .gap(px(2.))
                .child(step(
                    "direct-prev",
                    "‹",
                    t(text::PREVIOUS_MENTION),
                    previous,
                    Step::Previous,
                ))
                .child(
                    crate::ui::live_text(
                        "direct-position",
                        localized(
                            "Mention {at} of {of}",
                            &[("at", &(index + 1)), ("of", &mentions.len())],
                            || {
                                crate::ui::text::position_of(
                                    text::MENTION,
                                    index + 1,
                                    mentions.len(),
                                )
                            },
                        ),
                    )
                    .when(cfg!(test), |v| {
                        v.debug_selector(|| "direct-position".into())
                    })
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(palette.header_muted)
                    .child(localized(
                        "{at} of {of}",
                        &[("at", &(index + 1)), ("of", &mentions.len())],
                        || text::place_of(index + 1, mentions.len()),
                    )),
                )
                .child(step(
                    "direct-next",
                    "›",
                    t(text::NEXT_MENTION),
                    next,
                    Step::Next,
                ))
        });
        // The name card, top to bottom (#1432): the wording, whole, its
        // place among the name's places, and ×; its category and state; where
        // a decision applies; what AI sees. Without room these scroll.
        let rows = div()
            .id("name-card-rows")
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.pii.popup_scroll)
            .px(px(14.))
            .pt(CARD_PAD)
            .pb(CARD_GAP)
            .flex()
            .flex_col()
            .gap(CARD_GAP)
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_start()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_wrap()
                            .gap_x(px(8.))
                    .child(
                        div()
                            .id("direct-original")
                            .when(cfg!(test), |v| {
                                v.debug_selector(|| "pseudonym-original".into())
                            })
                            .flex_grow(1.)
                            .max_w_full()
                            .pt(px(2.))
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_TITLE))
                            .line_height(px(21.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(palette.header_fg)
                            // Wrapped, never cut: the wording is what is decided.
                            .child(original.to_string()),
                    )
                            // Beside the name; under one that needs the width.
                            .children(stepper),
                    )
                    .child(
                        self.popup_control("direct-close", "×", true, cx)
                            .flex_shrink_0()
                            .size(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .aria_label(t(text::CLOSE_REPLACEMENT_POPUP))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_pii_popup(&PiiClosePopup, window, cx)
                            })),
                    ),
            )
            .map(|v| {
                v.child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            self.with_dropdown(
                                self.popup_control(
                                    "direct-category",
                                    "",
                                    enabled && (identity.is_some() || kept),
                                    cx,
                                )
                                .flex()
                                .items_center()
                                .gap(px(5.))
                                .px(px(6.))
                                .ml(px(-6.))
                                .text_color(palette.header_fg)
                                .child(
                                    div()
                                        .size(px(7.))
                                        .rounded_full()
                                        .bg(theme.category(category)),
                                )
                                // A kept mention's menu holds only Not a name.
                                .child(match (&owner, identity.is_some() || kept) {
                                    (Some(owner), _) => format!("{} · {owner} ▾", t(category.label())),
                                    (None, true) => format!("{} ▾", t(category.label())),
                                    (None, false) => t(category.label()).to_string(),
                                })
                                .aria_label(format!("{} · {}", t(category.label()), t(text::CORRECT_CATEGORY)))
                                .when(identity.is_some() || kept, |v| {
                                    v.on_click(cx.listener(|this, _, window, cx| {
                                        // Its Not a name says how many places it changes.
                                        this.read_questions(cx);
                                        if this.pii.popup.is_none() {
                                            return;
                                        }
                                        this.pii.mapping.toggle_category_picker();
                                        // The menu takes focus.
                                        if this.pii.mapping.pickers.category.is_some() {
                                            this.focus_category_menu(window, cx);
                                        }
                                        cx.notify();
                                    }))
                                })
                                .map(|v| match mapping.cue {
                                    Some((generation, true)) => {
                                        let accent = theme.applied();
                                        v.with_animation(
                                            SharedString::from(format!(
                                                "category-cue-{generation}"
                                            )),
                                            Animation::new(Duration::from_millis(850))
                                                .with_easing(gpui::ease_in_out),
                                            move |v, delta| v.bg(cue_glow(delta, 150., accent)),
                                        )
                                        .into_any_element()
                                    }
                                    _ => v.into_any_element(),
                                }),
                                mapping.pickers.category.as_ref()
                                    .filter(|_| identity.is_some() || kept)
                                    .map(|scroll| {
                                        self.category_menu(
                                            window,
                                            scroll,
                                            identity,
                                            ownable.then(|| owner.clone()),
                                            enabled,
                                            cx,
                                        )
                                    })
                                    .or_else(|| {
                                        identity.filter(|_| mapping.pickers.owner).map(|identity| {
                                            self.owner_menu(identity, id, enabled, cx)
                                        })
                                    }),
                                mapping.pickers.category.as_ref().map(|_| px(8.)),
                                cx,
                            ),
                        )
                        .child(div().flex_1())
                        .child(
                            div()
                                .id("direct-state")
                                .when(cfg!(test), |v| v.debug_selector(|| "direct-state".into()))
                                .flex_shrink_0()
                                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(if kept || applied { palette.header_muted } else { theme.proposed() })
                                .child(if kept {
                                    t(text::KEPT_AS_WRITTEN)
                                } else if applied {
                                    t(text::REPLACED)
                                } else {
                                    t(text::NEEDS_REVIEW)
                                }),
                        ),
                )
            })
            // Where a decision applies, beside where it is, and above the
            // alias so its menu never hides it. A fresh addition keeps its
            // scope too.
            .when(mentions.len() > 1, |v| {
                v.child(self.scope_control(mentions.len(), &alias, enabled, cx))
            })
            // What AI sees: the alias, a button to rename or choose another,
            // and whose name it already stands for; a kept name says so.
            .map(|v| {
                v.child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_start()
                        .gap(px(8.))
                        .child(
                            div()
                                .w(px(78.))
                                .min_h(px(28.))
                                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .text_color(palette.header_muted)
                                .child(if identity.is_some() && !applied {
                                    t(text::SUGGESTED)
                                } else {
                                    t(text::FOR_AI)
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    self.with_field_menu(
                                        div()
                                            .min_h(px(28.))
                                            .flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
                                            .map(|v| {
                                                if identity.is_some() {
                                                    // Tab from the field steps into its
                                                    // menu, which then holds focus.
                                                    let first = if changed
                                                        && !draft.is_empty()
                                                        && !matches!(renamed, Some(Err(_)))
                                                    {
                                                        "direct-use-alias"
                                                    } else {
                                                        "direct-new-alias"
                                                    };
                                                    v.child(
                                                        div()
                                                            .when(choices, |v| {
                                                                v.on_action(cx.listener(
                                                                    move |this,
                                                                          _: &crate::ui::NextControl,
                                                                          window,
                                                                          cx| {
                                                                        let row = this
                                                                            .pii
                                                                            .popup_control_focus(first, cx);
                                                                        window.focus(&row, cx);
                                                                        cx.stop_propagation();
                                                                    },
                                                                ))
                                                            })
                                                            .child(self.alias_field(theme.applied(), cx)),
                                                    )
                                                } else {
                                                    v.child(
                                                        div()
                                                            .id("direct-alias-kept")
                                                            .when(cfg!(test), |v| {
                                                                v.debug_selector(|| {
                                                                    "direct-alias-kept".into()
                                                                })
                                                            })
                                                            .min_w_0()
                                                            .text_color(palette.header_fg)
                                                            .child(original.to_string())
                                                            .tooltip(crate::ui::style::tooltip(
                                                                text::kept_as_written(&original),
                                                                theme,
                                                            )),
                                                    )
                                                }
                                            }),
                                        identity.filter(|_| choices).map(|identity| {
                                            self.alias_menu(
                                                identity,
                                                &draft,
                                                changed,
                                                renamed.clone(),
                                                pending + replaced,
                                                targets,
                                                enabled,
                                                cx,
                                            )
                                        }),
                                        None,
                                        cx,
                                    ),
                                )
                                .when(kept, |v| {
                                    v.child(
                                        div()
                                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                                            .text_color(palette.header_muted)
                                            .child(t(text::VISIBLE_IN_AI_COPY)),
                                    )
                                })
                                .when_some(same_as, |v, name| {
                                    v.child(
                                        div()
                                            .id("direct-same-as")
                                            .when(cfg!(test), |v| {
                                                v.debug_selector(|| "direct-same-as".into())
                                            })
                                            .px(px(7.))
                                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                                            .text_color(palette.header_muted)
                                            .child(localized("Same as {name}", &[("name",&name)], ||text::same_as_name(&name))),
                                    )
                                }),
                        ),
                )
            })
            .when_some(blocked, |v, cause| {
                v.child(
                    div()
                        .flex_shrink_0()
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                        .text_color(style::markdown_style(theme).alert_warning)
                        .child(text::change_in_text(&original, cause)),
                )
            })
            .children(identity.and_then(|_| self.may_be_in_card(id, category, enabled, cx)));
        // The decision, always in reach.
        let foot = div()
            .flex_shrink_0()
            .px(px(14.))
            .pb(CARD_PAD)
            .flex()
            .flex_col()
            .gap(CARD_GAP)
            .children(identity.and_then(|_| self.may_be_none(id, enabled, cx)))
            .map(|v| {
                v.child({
                    // The decision, one per state (#1432): to decide, Keep or
                    // Replace; replaced, Review again or Keep; kept, Review
                    // again or Replace. Replace, filled, is always on the
                    // right; the places a choice reaches are the radios'.
                    let kept_here = self.scoped_count(mapping.scope, Kind::Kept);
                    // The row never overflows the card: the long primary
                    // shrinks, its label cut short as a last resort.
                    let primary = |id: &'static str, label: String, on: bool| {
                        crate::ui::filled_button(id, "", theme, on)
                            .aria_label(label)
                            // On the right also where a long Keep takes the
                            // line above.
                            .ml_auto()
                            .min_w_0()
                            .child(div().min_w_0().truncate().child(t(text::REPLACE)))
                            // Return does it from the card, which has the focus.
                            .when(self.active_is_asked(), |v| {
                                v.child(crate::ui::key_hint("↩"))
                            })
                            .when(cfg!(test), move |v| v.debug_selector(move || id.into()))
                            .track_focus(&self.pii.popup_control_focus(id, cx))
                    };
                    // A way back: plain text in the ink, a button by its
                    // height and the control's own hover fill. Its words stay on
                    // one line: beside a long Keep the row wraps.
                    let quiet = |control: crate::ui::Control| {
                        control
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .h(px(30.))
                            .px_2()
                            .ml(px(-8.))
                            .rounded(px(crate::ui::tokens::RADIUS_CONTROL))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(palette.header_fg)
                    };
                    // Unfiled, Keep lets the text leave as written; a
                    // Project has no Keep, and Not a name takes its place
                    // (#1429).
                    let in_project = self.project.link().is_some();
                    let leaves = (self.selected_choice()).map(|choice| self.leaves(choice));
                    let leaves = leaves.unwrap_or_default();
                    let keep = if in_project {
                        secondary(
                            self.fixed_control(
                                "direct-not-a-name-button",
                                text::not_a_name(leaves),
                                enabled && pending > 0,
                                cx,
                            ),
                            theme,
                        )
                        .flex_shrink_0()
                        .on_click(cx.listener(|this, _, window, cx| this.not_a_name(window, cx)))
                    } else {
                        secondary(
                            self.fixed_control(
                                "direct-keep",
                                text::keep_label(leaves),
                                enabled && pending + replaced > 0,
                                cx,
                            ),
                            theme,
                        )
                        .flex_shrink_0()
                        .aria_label(counted(
                            "Keep as written in {n} places",
                            leaves.places,
                            text::keep_in,
                        ))
                        .tooltip(crate::ui::style::tooltip(
                            t(text::KEEP_SHARES_AS_WRITTEN).to_string(),
                            theme,
                        ))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.keep_asking(this.pii.mapping.scope, window, cx)
                        }))
                    };
                    let asked = mapping
                        .confirm_keep
                        .filter(|ask| ask.annotation == annotation);
                    let confirming = asked.is_some();
                    let leaves = asked.map_or(leaves, |ask| ask.leaves);
                    div()
                        .flex_shrink_0()
                        .mt(px(4.))
                        .pt(px(12.))
                        .border_t_1()
                        .border_color(palette.border)
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.))
                        .map(|v| {
                            if confirming {
                                // Keeping in several places: what leaves, then
                                // Cancel (focused) or Keep, never filled.
                                v.child(
                                    div()
                                        .w_full()
                                        .pb(px(4.))
                                        .text_color(palette.header_fg)
                                        .child(text::keep_question(&original, leaves)),
                                )
                                .child(
                                    quiet(self.fixed_control(
                                        "direct-keep-cancel",
                                        t(crate::ui::text::CANCEL),
                                        true,
                                        cx,
                                    ))
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.cancel_keep(window, cx),
                                    )),
                                )
                                .child(div().flex_1())
                                .child(
                                    secondary(
                                        self.fixed_control(
                                            "direct-keep-confirm",
                                            text::keep_answer(leaves),
                                            enabled,
                                            cx,
                                        ),
                                        theme,
                                    )
                                    .flex_shrink_0()
                                    .aria_label(counted(
                                        "Keep as written in {n} places",
                                        leaves.places,
                                        text::keep_in,
                                    ))
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.confirm_keep(window, cx),
                                    )),
                                )
                            } else if cancel {
                                // A just-made selection is backed out, not kept.
                                v.child(
                                    quiet(self.fixed_control(
                                        "direct-cancel-addition",
                                        t(crate::ui::text::CANCEL),
                                        enabled,
                                        cx,
                                    ))
                                    .aria_label(t(text::CANCEL_ADDITION))
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.cancel_addition(window, cx),
                                    )),
                                )
                                .child(div().flex_1())
                                .child(
                                    primary(
                                        "direct-apply",
                                        replace_label(self.replace_count()),
                                        enabled,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, window, cx| {
                                            this.apply_scope(cx);
                                            this.focus_card(window, cx)
                                        },
                                    )),
                                )
                            } else if kept {
                                v.child(
                                    quiet(self.fixed_control(
                                        "direct-keep",
                                        t(text::REVIEW_AGAIN),
                                        enabled && kept_here > 0,
                                        cx,
                                    ))
                                    .aria_label(counted(
                                        "Review again in {n} places",
                                        kept_here,
                                        text::review_again_in,
                                    ))
                                    .on_click(cx.listener(
                                        |this, _, window, cx| {
                                            this.toggle_replace(window, cx);
                                            this.focus_card(window, cx)
                                        },
                                    )),
                                )
                                .child(div().flex_1())
                                .child(
                                    primary(
                                        "direct-replace-kept",
                                        replace_label(kept_here),
                                        enabled && kept_here > 0,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, window, cx| {
                                            this.apply_scope(cx);
                                            this.focus_card(window, cx)
                                        },
                                    )),
                                )
                            } else if replaced > 0 && pending == 0 {
                                v.child(
                                    quiet(self.fixed_control(
                                        "direct-undo",
                                        t(text::REVIEW_AGAIN),
                                        enabled,
                                        cx,
                                    ))
                                    .tooltip(crate::ui::style::tooltip(
                                        counted(
                                            "Undo replacement in {n} places",
                                            replaced,
                                            text::undo_replacement_in,
                                        ),
                                        theme,
                                    ))
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            if let Some(choice) = this.selected_choice() {
                                                this.ask_again(choice, cx);
                                            }
                                            this.focus_card(window, cx)
                                        },
                                    )),
                                )
                                .child(div().flex_1())
                                .when(!in_project, |v| v.child(keep.ml_auto()))
                            } else {
                                v.child(keep).child(div().flex_1()).child(
                                    primary(
                                        "direct-apply",
                                        replace_label(self.replace_count()),
                                        enabled,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, window, cx| {
                                            this.apply_scope(cx);
                                            this.focus_card(window, cx)
                                        },
                                    )),
                                )
                            }
                        })
                })
            })
            .when(hidden, |v| {
                v.child(
                    div()
                        .flex_shrink_0()
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                        .text_color(palette.header_muted)
                        .child(t(text::HIDDEN_SOURCE_VALUE)),
                )
            })
            .when_some(
                // The open alias menu says itself why a label can't be one.
                (mapping.field_error.clone())
                    .filter(|_| !(choices && matches!(renamed, Some(Err(_)))))
                    .or(self.pii.error.clone()),
                |v, error| {
                    v.child(
                        div()
                            .flex_shrink_0()
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                            .text_color(style::markdown_style(theme).alert_warning)
                            .child(crate::i18n::message(error)),
                    )
                },
            );
        // The editor records geometry during paint, after this popup is
        // rendered. Reconcile once on the next frame so Apply, resize,
        // stepping and a moved editor (For AI's note, Original beside it,
        // another view) do not keep a stale anchor.
        let weak = cx.entity().downgrade();
        let measured = self.pii.popup_size.clone();
        let panel = panel.relative().child(rows).child(foot).child(
            gpui::canvas(
                move |bounds, window, _| {
                    let resized = measured.replace(bounds.size) != bounds.size;
                    let weak = weak.clone();
                    window.on_next_frame(move |_, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            let editor = this.editor.read(cx);
                            let moved =
                                this.pii.popup_layer.get().is_some_and(|(layer, painted)| {
                                    layer + (this.scroll.offset() - painted) != origin
                                });
                            if this.active_annotation() == Some(annotation)
                                && (resized
                                    || moved
                                    || editor.annotation_surroundings(annotation, range.start)
                                        != Some(anchor))
                            {
                                cx.notify();
                            }
                        });
                    });
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        );
        Some(
            deferred(
                anchored()
                    .anchor(corner)
                    .position(gpui::point(x, y))
                    .position_mode(gpui::AnchoredPositionMode::Local)
                    // Kept inside the window, except when parked off it.
                    .when(!offscreen, |v| v.snap_to_window_with_margin(px(4.)))
                    // No tail: the highlight on the word ties the card to it.
                    .child(crate::ui::fade_in("menu-fade", div().child(panel), cx)),
            )
            // Under a message, which may say what the card just did.
            .with_priority(1)
            .into_any_element(),
        )
    }

    /// `anchor` with `menu` floating just below it, above the popup card.
    pub(super) fn with_dropdown(
        &self,
        anchor: impl IntoElement,
        menu: Option<AnyElement>,
        margin: Option<gpui::Pixels>,
        cx: &gpui::App,
    ) -> gpui::Div {
        let menu = menu.map(|menu| {
            let placement = crate::ui::Placement {
                corner: None,
                position: None,
                margin,
            };
            crate::ui::popover(placement, 3, self.dropdown(menu), cx)
        });
        Self::under(anchor, menu)
    }
    /// The alias `field` with its `menu`, which never covers it.
    pub(super) fn with_field_menu(
        &self,
        field: impl IntoElement,
        menu: Option<AnyElement>,
        margin: Option<gpui::Pixels>,
        cx: &gpui::App,
    ) -> gpui::Div {
        // The field at the largest interface size, and a gap.
        let height = px(36.);
        let menu = menu
            .map(|menu| crate::ui::popover_of_field(height, margin, 3, self.dropdown(menu), cx));
        Self::under(field, menu)
    }
    fn dropdown(&self, menu: AnyElement) -> gpui::Div {
        // Track the stationary viewport, not a child that scrolls with
        // the rows. A press on the overhang is still inside the card.
        let menu_bounds = self.pii.mapping.menu_bounds.clone();
        let bounds = gpui::canvas(move |b, _, _| menu_bounds.set(Some(b)), |_, _, _, _| {})
            .absolute()
            .inset_0();
        div()
            .pt_1()
            .child(div().relative().child(menu).child(bounds))
    }
    fn under(anchor: impl IntoElement, menu: Option<gpui::Deferred>) -> gpui::Div {
        div()
            .flex_shrink_0()
            .relative()
            .child(anchor)
            // A zero-size point at the anchor's bottom-left places the menu.
            .children(menu.map(|menu| div().absolute().top_full().left_0().child(menu)))
    }
    /// The surface shared by the popup's floating menus. A press inside it
    /// must not reach the popup's outside-click handler.
    pub(super) fn menu_surface(&self, id: &'static str) -> gpui::Stateful<gpui::Div> {
        crate::ui::panel(id, self.theme.get())
            .when(cfg!(test), move |v| v.debug_selector(move || id.into()))
            .w(px(300.))
            .p_1()
            .flex()
            .flex_col()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }
    /// A menu that holds focus while open: Tab, ⇧Tab, ↑ and ↓
    /// stay in its rows, and Esc closes it and hands focus back to `back`.
    /// `close` says whether it closed this menu rather than one on top.
    pub(super) fn focus_menu(
        &self,
        menu: gpui::Stateful<gpui::Div>,
        group: &gpui::FocusHandle,
        back: &gpui::FocusHandle,
        close: fn(&mut Self, &mut Window, &mut Context<Self>) -> bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let out = group.clone();
        let (escape, outside) = (back.clone(), back.clone());
        menu.menu_focus(
            group,
            "UiPanel UiMenu MenuList",
            cx,
            move |this, window, cx| {
                if close(this, window, cx) {
                    window.focus(&escape, cx);
                }
                cx.notify();
                cx.stop_propagation();
            },
        )
        // A click outside closes the menu, so keys never reach what is
        // behind it while it shows; a click on its own button
        // is that button's toggle. A right-click opens a menu on top and
        // leaves this one under it (#92).
        .menu_dismiss(cx, move |_, e, window, cx| {
            if e.button != gpui::MouseButton::Left {
                return;
            }
            let (menu, back) = (out.clone(), outside.clone());
            let view = cx.entity().downgrade();
            window.defer(cx, move |window, cx| {
                if back.is_focused(window) {
                    return;
                }
                let had_focus = menu.contains_focused(window, cx);
                let _ = view.update(cx, |this, cx| {
                    close(this, window, cx);
                    cx.notify();
                });
                if had_focus {
                    window.focus(&back, cx);
                }
            });
        })
    }
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(crate) fn render_only_here(
        &mut self,
        here: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pii.mapping.close_pickers();
        self.focus_card(window, cx);
        self.pii
            .mapping
            .set_scope(if here { Scope::This } else { Scope::All });
        cx.notify();
    }

    /// Stage either category menu on its last choice for the short-window renders.
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(crate) fn render_category_menu_end(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::FocusHandle {
        let id = if self.pii.mapping.panel_menu.is_some() {
            "panel-not-a-name"
        } else {
            self.pii.mapping.toggle_category_picker();
            cx.notify();
            "direct-not-a-name"
        };
        let focus = self.pii.popup_control_focus(id, cx);
        window.focus(&focus, cx);
        focus
    }

    /// The open category menu's row for the current category, which takes
    /// focus when the menu opens.
    fn focus_category_menu(&self, window: &mut Window, cx: &mut Context<Self>) {
        let id = if self.active_is_kept() {
            SharedString::from("direct-not-a-name")
        } else {
            let current = (self.selected_name()).map_or(Category::ALL[0], |(_, category)| category);
            SharedString::from(format!("direct-category-{}", current.token()))
        };
        window.focus(&self.pii.popup_control_focus(id, cx), cx);
    }
    /// A menu row: label left, a muted detail right. `checked` reserves a ✓
    /// column in menus that mark the current choice.
    pub(super) fn menu_row(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        detail: impl Into<SharedString>,
        checked: Option<bool>,
        enabled: bool,
        cx: &App,
    ) -> crate::ui::Control {
        self.menu_row_in(id, label, detail, checked, checked.is_some(), enabled, cx)
    }
    /// An action row in a menu that ticks a row elsewhere: blank where the
    /// tick goes, so every label starts on one line.
    pub(super) fn menu_action_row(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        detail: impl Into<SharedString>,
        enabled: bool,
        cx: &App,
    ) -> crate::ui::Control {
        self.menu_row_in(id, label, detail, None, true, enabled, cx)
    }
    #[allow(clippy::too_many_arguments)]
    fn menu_row_in(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        detail: impl Into<SharedString>,
        checked: Option<bool>,
        gutter: bool,
        enabled: bool,
        cx: &App,
    ) -> crate::ui::Control {
        let palette = self.theme.get().pdf_style();
        let label = label.into();
        self.menu_control(id, enabled, cx)
            .aria_label(label.clone())
            .when_some(checked, |v, checked| v.aria_toggled(checked.into()))
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .when(gutter, |v| {
                v.child(
                    div()
                        .w(px(12.))
                        .flex_shrink_0()
                        .child(if checked == Some(true) { "✓" } else { "" }),
                )
            })
            .child(div().flex_1().min_w_0().text_ellipsis().child(label))
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(palette.header_muted)
                    .child(detail.into()),
            )
    }
    /// A category menu's row: a tick for the current one, the category's
    /// dot and its name; no alias, so choosing reads as naming a kind,
    /// not an identity (#1432).
    pub(super) fn category_choice_row(
        &self,
        id: impl Into<gpui::ElementId>,
        category: Category,
        checked: bool,
        enabled: bool,
        cx: &App,
    ) -> crate::ui::Control {
        let theme = self.theme.get();
        self.menu_control(id, enabled, cx)
            .aria_label(t(category.label()))
            .aria_toggled(checked.into())
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .w(px(12.))
                    .flex_shrink_0()
                    .child(if checked { "✓" } else { "" }),
            )
            .child(
                div()
                    .size(px(7.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(theme.category(category)),
            )
            .child(div().flex_1().min_w_0().child(t(category.label())))
    }
    /// "In 3 documents", where `who` stands in others too. It says no more: a
    /// later one may ask again.
    pub(super) fn everywhere(&self, who: &Who) -> Option<String> {
        let elsewhere = self.pii.open.elsewhere(who);
        (elsewhere > 0).then(|| text::in_documents(elsewhere + 1))
    }
    /// What the choices of the alias menu are for, where the card doesn't ask or
    /// may be covered: a name with one place here and more in others is asked
    /// about here alone. Each row of the menu says how far it goes itself.
    fn reach_heading(
        &self,
        name: &Name,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let everywhere = self.everywhere(&name.who);
        let only_here = t(text::ONLY_HERE).to_string();
        if let Some(everywhere) = everywhere.clone().filter(|_| name.places() == 1) {
            let radios = [(Scope::All, everywhere), (Scope::This, only_here)];
            let radios =
                radios.map(|(scope, label)| self.scope_radio(scope, label, None, enabled, cx));
            return Some(
                div()
                    .child(
                        div()
                            .id("direct-reach")
                            .role(gpui::Role::RadioGroup)
                            .aria_label(t(text::SAME_AS))
                            .px_1()
                            .children(radios),
                    )
                    .child(crate::ui::menu_divider(self.theme.get()))
                    .into_any_element(),
            );
        }
        // A menu shifted up to fit the window can cover the card's radios.
        let here = self.pii.mapping.scope == Scope::This;
        here.then(|| self.menu_heading(only_here).into_any_element())
    }
    fn menu_heading(&self, text: impl Into<SharedString>) -> gpui::Div {
        div()
            .px_2()
            .pt_1()
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
            .text_color(self.theme.get().pdf_style().header_muted)
            .child(text.into())
    }
    /// Keep the divider clear of the focus outline even in a capped menu.
    pub(super) fn category_menu_divider(&self) -> gpui::Div {
        crate::ui::menu_divider(self.theme.get())
            .my(px(6.))
            .flex_shrink_0()
    }

    /// Takes what is typed while the card itself has the keys.
    fn typing_past_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (view, focus) = (cx.entity(), self.pii.focus.clone());
        gpui::canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                let input = gpui::ElementInputHandler::new(bounds, view);
                window.handle_input(&focus, input, cx);
            },
        )
        .absolute()
        .size_full()
    }

    /// Category correction: each category with the alias choosing it gives,
    /// or none where the alias stays (#179); last, Not a name,
    /// alone for a kept mention.
    fn category_menu(
        &self,
        window: &Window,
        scroll: &gpui::ScrollHandle,
        identity: Option<&Name>,
        owner: Option<Option<String>>,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let back = self.pii.popup_control_focus("direct-category", cx);
        let all = identity.filter(|_| self.pii.mapping.scope == Scope::All);
        let everywhere = all.and_then(|name| self.everywhere(&name.who));
        let these = (all.filter(|_| everywhere.is_some()))
            .map_or(String::new(), |name| text::these_places(name.places()));
        let leaves = (self.selected_choice()).map(|choice| self.leaves(choice));
        let leaves = leaves.unwrap_or_default();
        // Leave the dropdown gap and the window inset on both sides.
        let menu = self
            .menu_surface("direct-category-menu")
            .max_h((window.viewport_size().height - px(20.)).max(px(0.)))
            .overflow_y_scroll()
            .track_scroll(scroll);
        self.focus_menu(
            menu,
            &self.pii.mapping.popup_menu_focus,
            &back,
            Self::close_picker,
            cx,
        )
        // A category is a name's own; what is no name is said of places.
        .children(everywhere.map(|everywhere| self.menu_heading(everywhere)))
        .children(
            identity
                .into_iter()
                .flat_map(|identity| {
                    Category::ALL
                        .into_iter()
                        .map(move |category| (identity, category))
                })
                .flat_map(|(identity, category)| {
                    let current = identity.category == category;
                    let id = SharedString::from(format!("direct-category-{}", category.token()));
                    let row = self
                        .category_choice_row(id.clone(), category, current, enabled, cx)
                        // A choice hands focus back to the popup, where its keys work.
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.correct_category(category, cx);
                            window.focus(&this.pii.focus, cx);
                        }));
                    [
                        starts_group(category).then(|| {
                            crate::ui::menu_divider(self.theme.get())
                                .flex_shrink_0()
                                .into_any_element()
                        }),
                        Some(
                            crate::ui::reveal_focus(
                                row,
                                self.pii.popup_control_focus(id, cx),
                                scroll.clone(),
                            )
                            .into_any_element(),
                        ),
                    ]
                    .into_iter()
                    .flatten()
                }),
        )
        // Ownership opens in the menu's place.
        .when_some(owner, |v, owner| {
            let owner = owner.unwrap_or_else(|| t(text::NOBODY_OWNER).into());
            // Kept in this document alone.
            let owner = match these.as_str() {
                "" => owner,
                these => format!("{owner} · {these}"),
            };
            v.child(self.category_menu_divider())
                .child(crate::ui::reveal_focus(
                    self.menu_action_row(
                        "direct-owner",
                        t(text::BELONGS_TO_MENU),
                        owner,
                        enabled,
                        cx,
                    )
                    .aria_label(t(text::BELONGS_TO))
                    // The owner menu opens with focus in its search.
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.pii.mapping.toggle_owner_picker();
                        let search = this.pii.mapping.target.read(cx).focus_handle(cx);
                        window.focus(&search, cx);
                        cx.notify();
                    })),
                    self.pii.popup_control_focus("direct-owner", cx),
                    scroll.clone(),
                ))
        })
        // No category at all: ends the menu. Undo takes it back, so it
        // isn't styled as destructive.
        .when(identity.is_some(), |v| {
            v.child(self.category_menu_divider())
        })
        .child(crate::ui::reveal_focus(
            self.menu_action_row(
                "direct-not-a-name",
                t(text::NOT_A_NAME),
                match leaves.fewer {
                    true => text::only_in(leaves.places),
                    false => these,
                },
                enabled,
                cx,
            )
            .aria_label(text::not_a_name(leaves))
            .on_click(cx.listener(|this, _, window, cx| {
                this.pii.mapping.close_pickers();
                this.not_a_name(window, cx);
            })),
            self.pii.popup_control_focus("direct-not-a-name", cx),
            scroll.clone(),
        ))
        .into_any_element()
    }
    /// The alias in its mention's colour (the category's while proposed, the
    /// applied blue once applied). The shared input draws the focus ring.
    fn alias_field(&self, accent: Hsla, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.get();
        let palette = theme.pdf_style();
        let mapping = &self.pii.mapping;
        // Sized to the alias, with room for the pencil.
        let chars = mapping.alias.read(cx).value().chars().count() as f32;
        let width = px((chars * 8.2 + 34.).clamp(128., 232.));
        div()
            .id("direct-alias")
            .when(cfg!(test), |v| v.debug_selector(|| "direct-alias".into()))
            .w(width)
            .max_w_full()
            .relative()
            .group("direct-alias")
            .cursor(gpui::CursorStyle::IBeam)
            .pl(px(7.))
            .pr(px(20.))
            .py(px(3.))
            .rounded(px(crate::ui::tokens::RADIUS_ROW))
            // A button at rest: a hairline and a chevron say it opens.
            .border_1()
            .border_color(palette.border)
            .text_color(accent)
            .font_weight(gpui::FontWeight::MEDIUM)
            .hover(move |s| s.bg(palette.placeholder_bg))
            .tooltip(crate::ui::style::tooltip(
                t(text::RENAME_ALIAS).into(),
                theme,
            ))
            .child(mapping.alias.clone())
            .child(
                div()
                    .absolute()
                    .right(px(7.))
                    .top_0()
                    .bottom_0()
                    .flex()
                    .items_center()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                    .text_color(palette.header_muted)
                    .child("▾"),
            )
            .map(|v| {
                if !matches!(mapping.marked, Marked::Name(_)) {
                    crate::ui::reveal_focus(
                        v,
                        mapping.alias.read(cx).focus_handle(cx),
                        self.pii.popup_scroll.clone(),
                    )
                } else {
                    v
                }
            })
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    // A visible caret shows the alias is editable. A press on
                    // the text already placed it; one on the padding puts it
                    // at the end.
                    this.pii.mapping.show_alias_choices();
                    let alias = this.pii.mapping.alias.clone();
                    let focus = alias.read(cx).focus_handle(cx);
                    if !focus.is_focused(window) {
                        window.focus(&focus, cx);
                        alias.update(cx, |input, cx| input.move_to_end(cx));
                    }
                    // Keep the card's own focus-on-press from taking it back.
                    window.prevent_default();
                    cx.notify();
                }),
            )
            .map(|v| match mapping.cue {
                Some((generation, _)) => {
                    let accent = theme.applied();
                    v.with_animation(
                        SharedString::from(format!("alias-cue-{generation}")),
                        Animation::new(Duration::from_millis(850)).with_easing(gpui::ease_in_out),
                        move |v, delta| v.bg(cue_glow(delta, 0., accent)),
                    )
                    .into_any_element()
                }
                None => v.into_any_element(),
            })
    }
    /// Why the label typed can't be one, read out as it changes; `asked`: the
    /// user tried it.
    fn refused_label(&self, id: &'static str, why: &str, asked: bool) -> AnyElement {
        let theme = self.theme.get();
        let why = crate::i18n::message(why.to_owned());
        crate::ui::live_text(id, why.clone())
            .when(cfg!(test), |v| v.debug_selector(|| id.into()))
            .px_2()
            .py_1()
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
            .text_color(match asked {
                true => style::markdown_style(theme).alert_warning,
                false => theme.pdf_style().header_muted,
            })
            .child(why)
            .into_any_element()
    }
    /// The alias in full, with how far it goes below it where both don't fit, read
    /// out as it changes.
    fn rename_row(
        &self,
        alias: &str,
        reach: String,
        enabled: bool,
        cx: &App,
    ) -> crate::ui::Control {
        let label = text::rename_label(alias);
        let spoken = format!("{label}, {reach}");
        let says = crate::ui::live_text("direct-alias-renamed", spoken.clone());
        self.whole_row("direct-use-alias", says, label, reach, enabled, cx)
            .aria_label(spoken)
    }
    /// A row whose words show whole: how far it goes wraps under them where
    /// the menu is too narrow for both.
    fn whole_row(
        &self,
        id: &'static str,
        says: gpui::Stateful<gpui::Div>,
        label: String,
        reach: String,
        enabled: bool,
        cx: &App,
    ) -> crate::ui::Control {
        self.menu_control(id, enabled, cx)
            .w_full()
            .flex()
            .gap_2()
            .child(div().w(px(12.)).flex_shrink_0())
            .child(
                says.flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_x_2()
                    .child(div().max_w_full().child(label))
                    .child(
                        div()
                            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                            .text_color(self.theme.get().pdf_style().header_muted)
                            .child(reach),
                    ),
            )
    }
    /// Under the side panel's Rename: the alias that `draft` gives in
    /// `choice`, or why it gives none.
    pub(super) fn renamed_note(&self, choice: Choice, draft: &str) -> Option<AnyElement> {
        let note = match self.renamed(choice, draft)? {
            Ok(alias) => crate::ui::live_text("header-renamed", text::rename_label(&alias))
                .px_2()
                .py_1()
                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                .child(text::rename_label(&alias))
                .into_any_element(),
            Err(why) => self.refused_label("header-renamed", &why, self.pii.error.is_some()),
        };
        Some(
            self.menu_surface("header-renamed-note")
                .child(note)
                .into_any_element(),
        )
    }
    /// The alias combobox: rename in scope, link to an existing entity, or
    /// split off with a new alias.
    #[allow(clippy::too_many_arguments)]
    fn alias_menu(
        &self,
        identity: &Name,
        draft: &str,
        changed: bool,
        renamed: Option<Result<String, String>>,
        selected_count: usize,
        targets: Arc<[popup::AliasTarget]>,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = targets.len();
        let marked = self.marked_target(&targets, &self.alias_query(cx));
        let is_alias = targets.iter().any(|target| target.is_alias(draft));
        let others = if draft.is_empty() || !changed {
            self.other_category_targets()
        } else {
            0
        };
        let here = self.pii.mapping.scope == Scope::This;
        let everywhere = self.everywhere(&identity.who).filter(|_| !here);
        // Somebody new has only places of this document.
        let these = match &everywhere {
            Some(_) => text::these_places(identity.places()),
            None => String::new(),
        };
        let own = identity.id;
        // It may go as far as each row below says.
        let each_says = (number_of(own).filter(|_| everywhere.is_some()))
            .filter(|own| (self.known_names().only_here).any(*own, identity.category));
        let same_reach = everywhere.clone().filter(|_| each_says.is_none());
        // One that can't have an alias stays as it is.
        let places = self.places_to_give(own).count();
        let rename_reach = (everywhere.clone())
            .unwrap_or_else(|| counted("{n} mentions", selected_count, text::mentions));
        let documents = self.pii.open.elsewhere(&identity.who) + 1;
        let field = self.pii.mapping.alias.read(cx).focus_handle(cx);
        self.focus_menu(
            // Room for a whole name beside its alias and how far it goes.
            self.menu_surface("direct-alias-menu").w(px(340.)),
            &self.pii.mapping.alias_menu_focus,
            &field,
            Self::close_picker,
            cx,
        )
        .children(self.reach_heading(identity, enabled, cx))
        // What the label typed becomes, or why it can't be one: it may still
        // be a search for a name below, and another name's whole alias is
        // that name.
        .when(
            changed && !draft.is_empty() && !is_alias,
            |v| match &renamed {
                Some(Err(why)) => v.child(self.refused_label(
                    "direct-alias-refused",
                    why,
                    self.pii.mapping.field_error.is_some(),
                )),
                says => {
                    let alias = says.as_ref().and_then(|says| says.as_deref().ok());
                    v.child(
                        self.rename_row(alias.unwrap_or(draft), rename_reach, enabled, cx)
                            .when(marked.is_none(), |v| {
                                v.bg(self.theme.get().pdf_style().placeholder_bg)
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.pii.mapping.marked = Marked::Alias;
                                this.confirm_alias(cx);
                                window.focus(&this.pii.focus, cx);
                            })),
                    )
                }
            },
        )
        .child(
            self.menu_action_row(
                "direct-new-alias",
                t(text::NEW_ALIAS),
                these.clone(),
                enabled,
                cx,
            )
            .when(!these.is_empty(), |v| {
                v.aria_label(format!("{} · {these}", t(text::NEW_ALIAS)))
            })
            .on_click(cx.listener(|this, _, window, cx| {
                this.separate_with_new_alias(cx);
                window.focus(&this.pii.focus, cx);
            })),
        )
        // It separates the two wherever the first stands, never here alone.
        .when_some(self.joined_here().filter(|_| !here), |v, join| {
            let says = text::separate(&join.words, &join.into);
            let reach = match join.documents {
                1 => String::new(),
                documents => text::in_documents(documents),
            };
            v.child(
                self.whole_row(
                    "direct-separate",
                    div().id("direct-separate-says"),
                    says.clone(),
                    reach.clone(),
                    enabled,
                    cx,
                )
                .aria_label(match reach.as_str() {
                    "" => says,
                    reach => format!("{says} · {reach}"),
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.pii.mapping.close_pickers();
                    this.separate_name(join.name, cx);
                    window.focus(&this.pii.focus, cx);
                })),
            )
        })
        // The name it stands for now, ticked, before the others.
        .child(crate::ui::menu_divider(self.theme.get()))
        .child(self.menu_heading(match same_reach {
            None => t(text::SAME_AS).to_owned(),
            Some(reach) => format!("{} · {reach}", t(text::SAME_AS)),
        }))
        .children(self.selected_entity().map(|current| {
            self.menu_row(
                "direct-current-alias",
                identity.words().to_string(),
                identity.alias.clone(),
                Some(true),
                enabled,
                cx,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                // Its own alias back in the field: a search typed there
                // must not become the alias (#1432 review).
                if let Some(alias) = this.pii.shown.name(current).map(|name| name.alias.clone()) {
                    this.pii
                        .mapping
                        .alias
                        .update(cx, |input, cx| input.set_value(alias, cx));
                }
                this.pii.mapping.set_field_error(None);
                this.pii.mapping.close_pickers();
                window.focus(&this.pii.focus, cx);
                cx.notify();
            }))
        }))
        .when(count > 0, |v| {
            v.child(
                uniform_list(
                    "direct-alias-targets",
                    count,
                    cx.processor(move |this, indices: Range<usize>, _, cx| {
                        indices
                            .map(|index| {
                                let popup::AliasTarget {
                                    id: target,
                                    alias,
                                    original,
                                    category,
                                    ..
                                } = targets[index].clone();
                                let palette = this.theme.get().pdf_style();
                                let only_here = |own| {
                                    let whom = this.who_is(target)?;
                                    Some(this.known_names().only_here.has(own, &whom))
                                };
                                let alias = match each_says.map(only_here) {
                                    None => alias,
                                    Some(Some(true)) => {
                                        format!("{alias} · {}", text::only_in(places))
                                    }
                                    Some(_) => format!("{alias} · {}", text::documents(documents)),
                                };
                                this.menu_control(
                                    SharedString::from(format!("direct-target-{target}")),
                                    !this.pii.scanning(),
                                    cx,
                                )
                                .when(cfg!(test), |v| {
                                    v.debug_selector(move || format!("target-{target}"))
                                })
                                .aria_label(text::use_alias(&alias, &original, t(category.label())))
                                .w_full()
                                .h(px(30.))
                                .flex()
                                .items_center()
                                .gap_2()
                                .when(marked == Some(index), |v| v.bg(palette.placeholder_bg))
                                // The name first, as the reader knows it, on
                                // the ticked row's line; its alias after.
                                .child(div().w(px(12.)).flex_shrink_0())
                                .child(div().flex_1().min_w_0().text_ellipsis().child(original))
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .text_size(crate::ui::tokens::text(
                                            crate::ui::tokens::TEXT_SMALL,
                                        ))
                                        .text_color(palette.header_muted)
                                        .child(alias),
                                )
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        this.link_to_entity(target, cx);
                                        window.focus(&this.pii.focus, cx);
                                    },
                                ))
                            })
                            .collect()
                    }),
                )
                // Half of the seventh shows that the rest scroll.
                .h(px((count as f32).min(6.5) * 30.))
                .flex_shrink_0()
                .track_scroll(&self.pii.mapping.target_scroll),
            )
        })
        .when(others > 0, |v| {
            v.child(
                self.menu_action_row(
                    "direct-other-categories",
                    t(text::OTHER_CATEGORIES),
                    "›",
                    enabled,
                    cx,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    // The row goes as the names it held back show: focus
                    // goes back to the field, the menu stays open.
                    this.pii.mapping.pickers.others = true;
                    this.pii.mapping.pickers.alias = true;
                    let field = this.pii.mapping.alias.read(cx).focus_handle(cx);
                    window.focus(&field, cx);
                    cx.notify();
                })),
            )
        })
        .into_any_element()
    }
    /// `Belongs to PERSON_1 ▾` for contacts and identifiers, or whenever an
    /// owner is set.
    /// The owner picker, opened from the category menu's "Belongs to…".
    fn owner_menu(
        &self,
        identity: &Name,
        id: u64,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mapping = &self.pii.mapping;
        let query = mapping.target.read(cx).value().trim().to_lowercase();
        let owners: Arc<[_]> = self.alias_targets(&query, true).into();
        let count = owners.len();
        let back = self.pii.popup_control_focus("direct-category", cx);
        let menu = self.menu_surface("direct-owner-menu");
        self.focus_menu(
            menu,
            &mapping.popup_menu_focus,
            &back,
            Self::close_picker,
            cx,
        )
        .child(self.menu_heading(t(text::BELONGS_TO)))
        .child(div().px_1().pb_1().child(mapping.target.clone()))
        .child(
            self.menu_row(
                "direct-owner-none",
                t(text::NOBODY),
                "",
                Some(identity.belongs.is_none()),
                enabled,
                cx,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.set_owner(id, None, cx);
                window.focus(&this.pii.focus, cx);
            })),
        )
        .child(
            uniform_list(
                "direct-owners",
                count,
                cx.processor(move |this, indices: Range<usize>, _, cx| {
                    indices
                        .map(|index| {
                            let popup::AliasTarget {
                                id: target_id,
                                alias,
                                original,
                                ..
                            } = owners[index].clone();
                            let current = (this.pii.shown.name(id))
                                .is_some_and(|name| name.belongs == Some(target_id));
                            this.menu_row(
                                SharedString::from(format!("direct-owner-{target_id}")),
                                alias,
                                original,
                                Some(current),
                                !this.pii.scanning(),
                                cx,
                            )
                            .h(px(30.))
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.set_owner(id, Some(target_id), cx);
                                    window.focus(&this.pii.focus, cx);
                                },
                            ))
                        })
                        .collect()
                }),
            )
            .h(px((count as f32 * 30.).clamp(0., 150.)))
            .flex_shrink_0(),
        )
        .into_any_element()
    }
    /// `( This one | All N )`: the popup's one scope, and the only place its
    /// count appears. All, the whole entity, is the default.
    fn scope_control(
        &self,
        mentions: usize,
        alias: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let palette = self.theme.get().pdf_style();
        let name = self.active_name();
        let elsewhere = name.is_some_and(|name| self.pii.open.elsewhere(&name.who) > 0);
        // Two radios, the wider scope first: all of this name's places, or
        // only the one clicked.
        div()
            .id("direct-scope")
            .flex_shrink_0()
            .flex()
            .flex_wrap()
            .gap_x(px(12.))
            .gap_y(px(2.))
            .pt(CARD_GAP)
            .border_t_1()
            .border_color(palette.border)
            .role(gpui::Role::RadioGroup)
            .aria_label(t(text::WHERE_TO_REPLACE))
            // Here the arrows choose, and don't step to another place.
            .on_action(cx.listener(
                |this, _: &crate::review::PopupPreviousMention, window, cx| {
                    this.choose_other_scope(window, cx)
                },
            ))
            .on_action(
                cx.listener(|this, _: &crate::review::PopupNextMention, window, cx| {
                    this.choose_other_scope(window, cx)
                }),
            )
            .child(
                div()
                    .w_full()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .text_color(palette.header_muted)
                    .child(t(text::WHERE_TO_REPLACE)),
            )
            .children([Scope::All, Scope::This].into_iter().map(|scope| {
                let (label, tip) = match scope {
                    Scope::This => (
                        t(text::ONLY_HERE).to_string(),
                        t(text::ONLY_THIS_MENTION).to_string(),
                    ),
                    _ => (
                        match elsewhere {
                            true => counted(
                                "All {n} places in this document",
                                mentions,
                                text::all_places_here,
                            ),
                            false => counted("All {n} places", mentions, text::all_places),
                        },
                        localized(
                            "All {n} mentions of {alias}, in every spelling",
                            &[("n", &mentions), ("alias", &alias)],
                            || text::all_mentions_of(mentions, alias),
                        ),
                    ),
                };
                self.scope_radio(scope, label, Some(tip), enabled, cx)
                    .key_context("UiControl PiiScope")
            }))
    }
    fn choose_other_scope(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let scope = match self.pii.mapping.scope {
            Scope::This => Scope::All,
            _ => Scope::This,
        };
        self.pii.mapping.set_scope(scope);
        let radio = SharedString::from(format!("scope-{}", scope as u8));
        let radio = self.pii.popup_control_focus(radio, cx);
        window.focus(&radio, cx);
        cx.stop_propagation();
        cx.notify();
    }
    /// One radio of the choice between a whole name and one place.
    fn scope_radio(
        &self,
        scope: Scope,
        label: String,
        tip: Option<String>,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> crate::ui::Control {
        let theme = self.theme.get();
        let palette = theme.pdf_style();
        let on = self.pii.mapping.scope == scope;
        self.popup_control(
            SharedString::from(format!("scope-{}", scope as u8)),
            "",
            enabled,
            cx,
        )
        .role(gpui::Role::RadioButton)
        .aria_label(match &tip {
            Some(tip) => format!("{label} · {tip}"),
            None => label.clone(),
        })
        .aria_toggled(on.into())
        .flex_shrink_0()
        .min_h(px(24.))
        .when(on, |v| v.font_weight(gpui::FontWeight::MEDIUM))
        .flex()
        .items_center()
        .gap(px(8.))
        .px_1()
        .text_color(if on {
            palette.header_fg
        } else {
            palette.header_muted
        })
        .child(
            div()
                .size(px(14.))
                .flex_shrink_0()
                .rounded_full()
                .border_1()
                .border_color(if on {
                    palette.header_fg
                } else {
                    palette.header_muted
                })
                .flex()
                .items_center()
                .justify_center()
                .when(on, |v| {
                    v.child(div().size(px(6.)).rounded_full().bg(palette.header_fg))
                }),
        )
        .child(label)
        .when_some(tip, |v, tip| {
            v.tooltip(crate::ui::style::tooltip(tip, theme))
        })
        // Hovering previews the scope's outline in the text.
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            let mapping = &mut this.pii.mapping;
            if *hovered {
                mapping.scope_hover = Some(scope);
            } else if mapping.scope_hover == Some(scope) {
                mapping.scope_hover = None;
            }
            cx.notify();
        }))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.pii.mapping.set_scope(scope);
            cx.notify();
        }))
    }
}

/// The context shown around a mention: about 30 characters before it and 45
/// after. A cut that would split a word moves to the nearest space inside
/// that span instead, so a snippet never starts or ends mid-word.
/// Whether a hairline comes before `category` in a category menu, whose
/// groups are people and organizations; contact and address; dates and
/// identifiers; other (#1357, decision 32).
pub(super) fn starts_group(category: Category) -> bool {
    matches!(category, Category::Email | Category::Date | Category::Other)
}

pub(super) fn snippet_bounds(source: &str, range: &Range<usize>) -> (usize, usize) {
    // Inside an unclosed HTML tag such as `<span style=…>`: the cleanup
    // can't remove half a tag. Looks back at most 256 bytes.
    let in_tag = |at: usize| {
        let mut from = at.saturating_sub(256);
        while !source.is_char_boundary(from) {
            from -= 1;
        }
        let before = &source[from..at];
        before
            .rfind('<')
            .is_some_and(|open| before.rfind('>').is_none_or(|close| close < open))
    };
    // Prefer whitespace outside tags. Keep a bounded lead even in
    // scripts without spaces between words.
    let start_ok =
        |at: usize| at == 0 || (source[..at].ends_with(char::is_whitespace) && !in_tag(at));
    let end_ok = |at: usize| {
        at == source.len() || (source[at..].starts_with(char::is_whitespace) && !in_tag(at))
    };
    let mut start = source[..range.start]
        .char_indices()
        .rev()
        .nth(30)
        .map_or(0, |(i, _)| i);
    if !start_ok(start) {
        start = source[start..range.start]
            .char_indices()
            .map(|(i, c)| start + i + c.len_utf8())
            .find(|&at| start_ok(at))
            .unwrap_or_else(|| if in_tag(start) { range.start } else { start });
    }
    let mut end = source[range.end..]
        .char_indices()
        .nth(45)
        .map_or(source.len(), |(i, _)| range.end + i);
    if !end_ok(end) {
        end = source[range.end..end]
            .char_indices()
            .rev()
            .map(|(i, _)| range.end + i)
            .find(|&at| end_ok(at))
            .unwrap_or(range.end);
    }
    (start, end)
}
