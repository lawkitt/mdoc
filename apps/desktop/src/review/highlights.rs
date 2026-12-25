//! The review's highlights in the editor: a dotted line for what needs
//! review, one blue hairline for a replacement, nothing for a kept
//! original, and how they flash, roll and fade as a decision lands.
use super::shown::{Kind, Shown};
use crate::document::DocumentView;
use gpui::{Context, Hsla};
use std::{collections::HashSet, ops::Range};

impl DocumentView {
    pub(crate) fn sync_pii_theme(&mut self, cx: &mut Context<Self>) {
        self.sync_annotations(cx);
    }

    /// Paint only: opening a panel or changing theme must not schedule work.
    pub(super) fn sync_annotations(&mut self, cx: &mut Context<Self>) {
        // Proposals take their category's colour; applied replacements share
        // the alias blue.
        let theme = self.theme.get();
        let accent = theme.proposed();
        let muted = theme.pdf_style().header_muted;
        let shown = self.pii.shown.places.iter();
        let shown = shown.filter(|place| self.pii.reviewing || place.kind == Kind::Replaced);
        let annotations = shown
            .map(|place| {
                let range = place.range.clone();
                let (active, underline) = match place.kind {
                    Kind::Replaced => {
                        return replaced_mark(place.id, range, self.pii.for_ai, theme);
                    }
                    // Needs review: dotted, in the one proposal colour (#1432);
                    // the category's colour is the card's and the menu's dots. A
                    // fill only while hovered or chosen; the glyphs keep their
                    // colour.
                    Kind::Asked => {
                        let tint = theme.category(place.category);
                        (Hsla { a: 0.2, ..tint }, Some(accent))
                    }
                    // Kept originals carry no line: they read as plain text.
                    // Hovered or chosen they tint, and a click reopens their
                    // card.
                    Kind::Kept => (Hsla { a: 0.14, ..muted }, None),
                };
                mdoc_editor::SourceAnnotation {
                    id: place.id,
                    range,
                    color: gpui::transparent_black(),
                    active_color: active,
                    border: gpui::transparent_black(),
                    text_color: None,
                    underline,
                    line: mdoc_editor::UnderlineLine::Dotted,
                }
            })
            .collect();
        let spans = self.name_spans(self.editor.read(cx).text());
        self.editor.update(cx, |editor, cx| {
            editor.set_name_spans(editor.revision(), spans, cx);
            editor.set_annotations(editor.revision(), annotations, cx)
        });
        self.sync_selection_action(cx);
    }

    /// Shows what was just decided, where the places were as in `before`.
    pub(super) fn flash_decided(&mut self, before: &Shown, cx: &mut Context<Self>) {
        let (mut applied, mut asked, mut kept) = (HashSet::new(), HashSet::new(), Vec::new());
        for place in &self.pii.shown.places {
            let was = before.at(place.at).map(|place| place.kind);
            match (was, place.kind) {
                (Some(Kind::Replaced), Kind::Asked) => {
                    asked.insert(place.id);
                }
                (Some(was @ (Kind::Asked | Kind::Replaced)), Kind::Kept) => {
                    kept.push((place.range.clone(), was == Kind::Replaced));
                }
                (was, Kind::Replaced) if was != Some(Kind::Replaced) => {
                    applied.insert(place.id);
                }
                _ => {}
            }
        }
        if !applied.is_empty() {
            self.flash_applied(applied, cx);
        }
        if !asked.is_empty() {
            self.flash_unapplied(asked, cx);
        }
        if !kept.is_empty() {
            self.fade_out_kept(kept, cx);
        }
    }

    /// Replacement motion: a just-applied chip eases from the
    /// proposal gold through a soft blue glow to rest.
    fn flash_applied(&mut self, ids: HashSet<u64>, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            return;
        }
        let gold = self.theme.get().proposed();
        let blue = self.theme.get().applied();
        self.editor.update(cx, |editor, cx| {
            editor.flash_annotations(
                mdoc_editor::AnnotationFlash {
                    ids,
                    from: (Hsla { a: 0.22, ..gold }, Hsla { a: 0.6, ..gold }),
                    peak: (Hsla { a: 0.3, ..blue }, Hsla { a: 0.85, ..blue }),
                    duration: std::time::Duration::from_millis(700),
                    mark: None,
                },
                cx,
            )
        });
    }
    /// Roll each replaced span's words inside its chip. `edits`
    /// are (range in `before`, new text), applied to `before` just now.
    pub(super) fn roll_replaced(
        &mut self,
        edits: &[(Range<usize>, String)],
        before: &str,
        cx: &mut Context<Self>,
    ) {
        // Text keeps drawing the real wording, so nothing visible rolls.
        if cx.reduce_motion() || edits.is_empty() || !self.pii.for_ai {
            return;
        }
        let mut sorted: Vec<_> = edits.iter().collect();
        sorted.sort_by_key(|(r, _)| r.start);
        let mut shift = 0isize;
        let items = sorted
            .into_iter()
            .filter_map(|(r, text)| {
                let start = r.start.saturating_add_signed(shift);
                shift += text.len() as isize - r.len() as isize;
                let previous = before.get(r.clone())?;
                (previous != text).then(|| (start..start + text.len(), previous.to_string().into()))
            })
            .collect();
        let surface = self.theme.get().pdf_style().bg;
        self.editor.update(cx, |editor, cx| {
            let revision = editor.revision();
            editor.roll_text(
                mdoc_editor::TextRoll {
                    revision,
                    items,
                    surface,
                    duration: std::time::Duration::from_millis(600),
                },
                cx,
            )
        });
    }
    /// Undo replacement: the restored proposal eases from blue back to gold.
    fn flash_unapplied(&mut self, ids: HashSet<u64>, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            return;
        }
        let gold = self.theme.get().proposed();
        let blue = self.theme.get().applied();
        self.editor.update(cx, |editor, cx| {
            editor.flash_annotations(
                mdoc_editor::AnnotationFlash {
                    ids,
                    from: (Hsla { a: 0.22, ..blue }, Hsla { a: 0.6, ..blue }),
                    peak: (Hsla { a: 0.28, ..gold }, Hsla { a: 0.85, ..gold }),
                    duration: std::time::Duration::from_millis(650),
                    mark: None,
                },
                cx,
            )
        });
    }
    /// Keep original: the text loses its chip, so a ghost of the chip (blue
    /// for a reverted replacement, gold for a declined proposal) fades out.
    fn fade_out_kept(&mut self, ranges: Vec<(Range<usize>, bool)>, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            return;
        }
        let gold = self.theme.get().proposed();
        let blue = self.theme.get().applied();
        let ranges = ranges
            .into_iter()
            .map(|(range, applied)| {
                let c = if applied { blue } else { gold };
                (range, Hsla { a: 0.22, ..c }, Hsla { a: 0.7, ..c })
            })
            .collect();
        self.editor.update(cx, |editor, cx| {
            let revision = editor.revision();
            editor.flash_ranges(
                mdoc_editor::RangeFlash {
                    revision,
                    ranges,
                    duration: std::time::Duration::from_millis(700),
                },
                cx,
            )
        });
    }
    /// Scan results fade in together as the sweep stops.
    pub(super) fn fade_in_candidates(&mut self, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            return;
        }
        let gold = self.theme.get().proposed();
        let asked = self.pii.shown.all(Kind::Asked);
        let ids = asked.map(|place| place.id).collect();
        let clear = Hsla { a: 0., ..gold };
        self.editor.update(cx, |editor, cx| {
            editor.flash_annotations(
                mdoc_editor::AnnotationFlash {
                    ids,
                    from: (clear, clear),
                    peak: (Hsla { a: 0.1, ..gold }, Hsla { a: 0.35, ..gold }),
                    duration: std::time::Duration::from_millis(250),
                    mark: None,
                },
                cx,
            )
        });
    }
}

/// A replaced name's mark. In Text the real wording stands over one quiet
/// blue hairline; in For AI the alias itself is blue, as it leaves, no line.
pub(super) fn replaced_mark(
    id: u64,
    range: Range<usize>,
    for_ai: bool,
    theme: crate::ui::style::Theme,
) -> mdoc_editor::SourceAnnotation {
    let accent = name_underline(theme);
    mdoc_editor::SourceAnnotation {
        id,
        range,
        color: gpui::transparent_black(),
        active_color: Hsla { a: 0.14, ..accent },
        border: gpui::transparent_black(),
        text_color: for_ai.then(|| theme.applied()),
        underline: (!for_ai).then_some(accent),
        line: mdoc_editor::UnderlineLine::Hairline,
    }
}

/// The double underline under a name drawn over its alias: in Dark, a step
/// quieter than the alias blue, since it runs under whole sentences of
/// names and the eye should stay on the words.
pub(crate) fn name_underline(theme: crate::ui::style::Theme) -> Hsla {
    let blue = theme.applied();
    match theme {
        crate::ui::style::Theme::Dark => Hsla {
            s: blue.s * 0.85,
            ..blue
        },
        // Light: quieter at rest, so a page of names doesn't read as
        // links; hover and the card bring the full blue back.
        crate::ui::style::Theme::Light => Hsla { a: 0.62, ..blue },
    }
}
