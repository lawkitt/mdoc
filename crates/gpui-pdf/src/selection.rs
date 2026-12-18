//! **Text selection and Copy over the pages.** A drag selects glyphs (with
//! auto-scroll past the top or bottom edge), a double-click a word, a
//! triple-click a line, Shift-click extends across pages, Select All takes
//! the document, and a click elsewhere clears.
//!
//! Every path reads the pages' text layers (`text`), which hold only the
//! glyphs a reader can see: covered words are never selected, highlighted or
//! copied, and nothing here can reach them. An end is kept as a point on its
//! page and found in that page's text whenever it is read, so a page whose
//! text is still loading highlights once it arrives.
//!
//! Copy never writes the clipboard: it hands the host the text
//! ([`PdfEvent::Copy`]), which decides how it goes on the clipboard. The text
//! is in draw order, with pages joined by one blank line, and comes with the
//! text of every page joined the same way, so the host can tell how often
//! the document holds it. Copy waits in the background for every page's
//! text, joins it there with no cap on its size, copies what was selected
//! when it was asked, and gives up if another command or a press comes
//! first. It also
//! tells the host when Copy was asked for ([`PdfEvent::CopyRequested`]), so
//! the host drops a copy that finishes after any clipboard write: a late
//! copy never replaces what the user copied since.
//!
//! A page that could not be judged ([`crate::PageText::is_uncertain`]) keeps
//! its text, as the Markdown does; a copy that touches it says so, and the
//! host conceals it.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, Context, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    SharedString, WeakEntity, Window, point, px,
};

use crate::{NormPoint, PageText, PdfEvent, PdfView, TextSlot};

/// The longest selection, in glyphs, the host is asked for items on: what
/// they act on is a wording, never a page.
const MOST_ITEM_GLYPHS: usize = 1_000;

/// What a click selects from where it lands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Unit {
    Glyph,
    Word,
    Line,
}

/// One end of a selection: a point on a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct End {
    page: usize,
    at: NormPoint,
}

/// The selected text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Selection {
    /// From where the press landed to where the pointer is, by `unit`.
    Range { anchor: End, head: End, unit: Unit },
    /// The whole document.
    All,
}

/// What a Copy hands the host ([`PdfEvent::Copy`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceCopy {
    /// The selected text as the pages draw it.
    pub text: String,
    /// The text of every page, joined as `text` joins its pages: where the
    /// host counts how often the document holds `text`.
    pub document: String,
    /// A page it covers could not be fully judged (see
    /// [`crate::PageText::is_uncertain`]) or its text could not be read: the
    /// copy is not known clean.
    pub uncertain: bool,
}

/// What a host's menu item does when chosen.
pub type SelectionRun = Rc<dyn Fn(&mut Window, &mut App)>;

/// An item the host adds to the selection's right-click menu, under Copy.
#[derive(Clone)]
pub struct SelectionItem {
    pub label: SharedString,
    pub run: SelectionRun,
}

/// What the host offers for the selected text
/// ([`PdfView::set_selection_items`]).
pub type SelectionItemsFn = Rc<dyn Fn(&str, &App) -> Vec<SelectionItem>>;

/// The selection and what is in progress on it.
#[derive(Default)]
pub(crate) struct SelectState {
    selection: Option<Selection>,
    /// The left button is down after a press on the pages.
    dragging: bool,
    /// The pointer during a drag, in window space.
    pointer: Option<Point<Pixels>>,
    /// The loop scrolling while a drag is past the top or bottom edge.
    autoscroll: Option<gpui::Task<()>>,
    /// A Copy waits for the text of the pages it covers: what was selected
    /// when it was asked.
    pending_copy: Option<Selection>,
    /// Ends the wait when another command runs first.
    copy_watch: Option<gpui::Subscription>,
    /// Joins a Copy's text in the background; dropped, it gives up.
    copy_task: Option<gpui::Task<()>>,
    /// The press has dragged the selection's head off its anchor, or with
    /// Shift extended the selection, so it is a selection and not a click on
    /// a link, field or mark.
    moved: bool,
    /// The right-click menu, open at this window point.
    pub(crate) menu: Option<Point<Pixels>>,
    /// The host's items in the open menu.
    pub(crate) menu_items: Vec<SelectionItem>,
    /// What the host offers for a selection.
    items: Option<SelectionItemsFn>,
}

/// How far past the edge, at most, counts toward scroll speed, and the
/// fastest scroll in pixels per tick.
const AUTOSCROLL_REACH: f32 = 120.;
const AUTOSCROLL_MAX: f32 = 40.;
const AUTOSCROLL_TICK: Duration = Duration::from_millis(16);

impl PdfView {
    /// Let the host add items to the selection's right-click menu: `items`
    /// gets the selected text once its pages are read.
    pub fn set_selection_items(&mut self, items: SelectionItemsFn) {
        self.select.items = Some(items);
    }

    /// The host's items for the selection as it stands; none while a page
    /// it covers is still being read, and none past [`MOST_ITEM_GLYPHS`], so
    /// a long selection (Select All) is never joined on the UI thread.
    pub fn selection_items(&self, cx: &App) -> Vec<SelectionItem> {
        let (Some(items), Some(selection)) = (&self.select.items, self.select.selection) else {
            return Vec::new();
        };
        let glyphs: usize = (self.pages_of(selection))
            .filter_map(|page| self.range_of(selection, page))
            .map(|range| range.len())
            .sum();
        if glyphs > MOST_ITEM_GLYPHS {
            return Vec::new();
        }
        match self.text_of(selection) {
            Some(text) if !text.is_empty() => items(&text, cx),
            _ => Vec::new(),
        }
    }

    /// Select the whole document; pages highlight as their text loads.
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.select.selection = Some(Selection::All);
        self.select.menu = None;
        for page in 0..self.dims.len() {
            self.ensure_page_text(page, cx);
        }
        cx.notify();
    }

    /// Clear the selection.
    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.cancel_copy();
        if self.select.selection.take().is_some() {
            cx.notify();
        }
    }

    /// Copy the selection: once the text of every page it covers is read, the
    /// host gets it as [`PdfEvent::Copy`]. Nothing selected: nothing happens.
    pub fn copy(&mut self, cx: &mut Context<Self>) {
        self.select.menu = None;
        let Some(selection) = self.select.selection else {
            return;
        };
        self.select.copy_task = None;
        // Every page: the copy comes with the document's whole text.
        for page in 0..self.dims.len() {
            self.ensure_page_text(page, cx);
        }
        self.select.pending_copy = Some(selection);
        cx.emit(PdfEvent::CopyRequested);
        // Any other command first (Copy for AI, say) supersedes this copy.
        self.select.copy_watch = Some(cx.observe_keystrokes(|this, event, _, _| {
            let ours = (event.action.as_ref()).is_some_and(|a| {
                a.as_any().is::<crate::Copy>() || a.as_any().is::<crate::SelectAll>()
            });
            if event.action.is_some() && !ours {
                this.cancel_copy();
            }
        }));
        self.finish_copy(cx);
    }

    /// Give up a Copy still waiting for its pages.
    pub(crate) fn cancel_copy(&mut self) {
        self.select.pending_copy = None;
        self.select.copy_task = None;
    }

    /// The pages `selection` covers.
    fn pages_of(&self, selection: Selection) -> Range<usize> {
        match selection {
            Selection::All => 0..self.dims.len(),
            Selection::Range { anchor, head, .. } => {
                anchor.page.min(head.page)..anchor.page.max(head.page) + 1
            }
        }
    }

    /// Read the text of every page `selection` covers, in the background.
    fn ensure_pages(&mut self, selection: Selection, cx: &mut Context<Self>) {
        for page in self.pages_of(selection) {
            self.ensure_page_text(page, cx);
        }
    }

    /// Hand the host a pending copy once every page is read (called again as
    /// each page's text arrives), its text joined in the background.
    pub(crate) fn finish_copy(&mut self, cx: &mut Context<Self>) {
        let Some(selection) = self.select.pending_copy else {
            return;
        };
        if (0..self.dims.len())
            .any(|p| matches!(self.page_text.get(&p), None | Some(TextSlot::Loading)))
        {
            return;
        }
        self.select.pending_copy = None;
        let covered = self.pages_of(selection);
        let pages: Vec<_> = (0..self.dims.len())
            .map(|page| match self.page_text.get(&page) {
                Some(TextSlot::Ready(text)) => Some((text.clone(), self.range_of(selection, page))),
                _ => None,
            })
            .collect();
        self.select.copy_task = Some(cx.spawn(async move |this, cx| {
            let copy = (cx.background_executor())
                .spawn(async move { join_copy(&pages, covered) })
                .await;
            this.update(cx, |this, cx| {
                this.select.copy_task = None;
                this.select.copy_watch = None;
                if let Some(copy) = copy {
                    cx.emit(PdfEvent::Copy(copy));
                }
            })
            .ok();
        }));
    }

    /// The text `selection` holds, once every page it covers is read.
    fn text_of(&self, selection: Selection) -> Option<String> {
        let pages = self.pages_of(selection);
        if pages
            .clone()
            .any(|p| matches!(self.page_text.get(&p), None | Some(TextSlot::Loading)))
        {
            return None;
        }
        let parts: Vec<String> = pages
            .filter_map(|page| {
                let Some(TextSlot::Ready(text)) = self.page_text.get(&page) else {
                    return None;
                };
                let part = text.text_in(self.range_of(selection, page)?);
                (!part.is_empty()).then_some(part)
            })
            .collect();
        Some(parts.join("\n\n"))
    }

    /// The runs of `page` the selection holds, once the page's text is read;
    /// `None` when it holds none there.
    pub(crate) fn page_range(&self, page: usize) -> Option<Range<usize>> {
        self.range_of(self.select.selection?, page)
    }

    /// The runs of `page` that `selection` holds.
    fn range_of(&self, selection: Selection, page: usize) -> Option<Range<usize>> {
        let Some(TextSlot::Ready(text)) = self.page_text.get(&page) else {
            return None;
        };
        let range = match selection {
            Selection::All => 0..text.len(),
            Selection::Range { anchor, head, unit } => {
                let (lo, hi) = if (anchor.page, anchor.at.y, anchor.at.x)
                    <= (head.page, head.at.y, head.at.x)
                {
                    (anchor, head)
                } else {
                    (head, anchor)
                };
                if page < lo.page || page > hi.page {
                    return None;
                }
                // A word or line is the one holding the glyph hit; a drag's
                // end falls between glyphs.
                let span = |end: End| match unit {
                    Unit::Glyph => {
                        let at = text.offset_at(end.at);
                        at..at
                    }
                    Unit::Word => text.word_at(text.run_at(end.at)),
                    Unit::Line => text.line_at(text.run_at(end.at)),
                };
                match (page == lo.page, page == hi.page) {
                    (true, true) => {
                        let (a, b) = (span(lo), span(hi));
                        a.start.min(b.start)..a.end.max(b.end)
                    }
                    (true, false) => span(lo).start..text.len(),
                    (false, true) => 0..span(hi).end,
                    (false, false) => 0..text.len(),
                }
            }
        };
        (range.start < range.end).then_some(range)
    }

    /// The page under window point `pos`, and where on it; between pages or
    /// past the ends, the nearest page's nearest edge.
    fn point_to_page(&self, pos: Point<Pixels>) -> Option<(usize, NormPoint)> {
        self.locate(pos).map(|(page, at, _)| (page, at))
    }

    /// [`Self::point_to_page`], and whether `pos` lies on that page.
    fn locate(&self, pos: Point<Pixels>) -> Option<(usize, NormPoint, bool)> {
        let offset = self.scroll.offset();
        let mut best: Option<(f32, usize, NormPoint, bool)> = None;
        for i in 0..self.dims.len() {
            let Some(cb) = self.scroll.bounds_for_item(i) else {
                continue;
            };
            let (left, top) = (
                f32::from(cb.origin.x + offset.x),
                f32::from(cb.origin.y + offset.y),
            );
            let (w, h) = (
                f32::from(cb.size.width).max(1.),
                f32::from(cb.size.height).max(1.),
            );
            let (x, y) = (f32::from(pos.x), f32::from(pos.y));
            let distance = (top - y).max(y - (top + h)).max(0.);
            let inside = distance == 0. && x >= left && x <= left + w;
            let at = NormPoint {
                x: ((x - left) / w).clamp(0., 1.),
                y: ((y - top) / h).clamp(0., 1.),
            };
            if best.is_none_or(|(d, ..)| distance < d) {
                best = Some((distance, i, at, inside));
            }
        }
        best.map(|(_, page, at, inside)| (page, at, inside))
    }

    /// A left press on a page: start a selection there by `click_count`, or
    /// with Shift extend the one there is. A press beside the pages (the
    /// gaps, a host's cards) leaves it.
    pub(crate) fn press(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        // A press on the pages leaves the page field: ⌘A and ⌘C act on the
        // document again.
        self.page_input = None;
        self.page_selected = false;
        self.select.menu = None;
        self.select.moved = false;
        let Some((page, at, true)) = self.locate(event.position) else {
            return;
        };
        self.ensure_page_text(page, cx);
        let head = End { page, at };
        self.select.selection = Some(match self.select.selection {
            Some(Selection::Range { anchor, unit, .. }) if event.modifiers.shift => {
                self.select.moved = true;
                Selection::Range { anchor, head, unit }
            }
            _ => Selection::Range {
                anchor: head,
                head,
                unit: match event.click_count {
                    0 | 1 => Unit::Glyph,
                    2 => Unit::Word,
                    _ => Unit::Line,
                },
            },
        });
        self.select.dragging = true;
        self.select.pointer = Some(event.position);
        if let Some(selection) = self.select.selection {
            self.ensure_pages(selection, cx);
        }
        cx.notify();
    }

    /// The pointer moved while the button is down: move the head there, and
    /// scroll while it is past the top or bottom edge.
    pub(crate) fn drag(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.select.dragging || event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        self.select.pointer = Some(event.position);
        self.move_head(cx);
        if self.autoscroll_speed() != 0. && self.select.autoscroll.is_none() {
            self.select.autoscroll = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(AUTOSCROLL_TICK).await;
                    let more = this
                        .update(cx, |this, cx| {
                            let speed = this.autoscroll_speed();
                            if !this.select.dragging || speed == 0. {
                                this.select.autoscroll = None;
                                return false;
                            }
                            let offset = this.scroll.offset();
                            this.scroll
                                .set_offset(point(offset.x, offset.y - px(speed)));
                            this.move_head(cx);
                            true
                        })
                        .unwrap_or(false);
                    if !more {
                        break;
                    }
                }
            }));
        }
    }

    /// The press ended: a click that selected nothing clears.
    pub(crate) fn end_press(&mut self, _: &MouseUpEvent, cx: &mut Context<Self>) {
        if !self.select.dragging {
            return;
        }
        self.select.dragging = false;
        self.select.autoscroll = None;
        if let Some(Selection::Range {
            anchor,
            head,
            unit: Unit::Glyph,
        }) = self.select.selection
            && anchor == head
        {
            self.select.selection = None;
        }
        cx.notify();
    }

    /// Open the Copy menu at `pos` when the press is on a selection.
    pub(crate) fn context_menu(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let on_selection = self.point_to_page(pos).is_some_and(|(page, at)| {
            self.page_range(page).is_some_and(|range| {
                let Some(TextSlot::Ready(text)) = self.page_text.get(&page) else {
                    return false;
                };
                text.rects(range)
                    .iter()
                    .any(|r| at.x >= r.x && at.x <= r.x + r.w && at.y >= r.y && at.y <= r.y + r.h)
            })
        });
        self.select.menu = on_selection.then_some(pos);
        self.select.menu_items = if on_selection {
            self.selection_items(cx)
        } else {
            Vec::new()
        };
        cx.notify();
    }

    fn move_head(&mut self, cx: &mut Context<Self>) {
        let Some(pos) = self.select.pointer else {
            return;
        };
        let Some((page, at)) = self.point_to_page(pos) else {
            return;
        };
        self.ensure_page_text(page, cx);
        if let Some(Selection::Range { anchor, unit, .. }) = self.select.selection {
            let selection = Selection::Range {
                anchor,
                head: End { page, at },
                unit,
            };
            self.select.moved |= anchor != (End { page, at });
            self.select.selection = Some(selection);
            self.ensure_pages(selection, cx);
            cx.notify();
        }
    }

    /// Pixels to scroll per tick for the pointer's place: up past the top
    /// edge (negative), down past the bottom, faster the further out.
    fn autoscroll_speed(&self) -> f32 {
        let Some(pos) = self.select.pointer else {
            return 0.;
        };
        let bounds = self.scroll.bounds();
        let (top, bottom) = (
            f32::from(bounds.origin.y),
            f32::from(bounds.origin.y + bounds.size.height),
        );
        let y = f32::from(pos.y);
        let past = if y < top {
            y - top
        } else if y > bottom {
            y - bottom
        } else {
            return 0.;
        };
        past.clamp(-AUTOSCROLL_REACH, AUTOSCROLL_REACH) / AUTOSCROLL_REACH * AUTOSCROLL_MAX
    }
}

impl SelectState {
    /// A press on the pages is held.
    pub(crate) fn dragging(&self) -> bool {
        self.dragging
    }

    /// A Copy waits for its pages.
    pub(crate) fn waiting(&self) -> bool {
        self.pending_copy.is_some()
    }

    /// The last press dragged out or extended a selection: no click on what
    /// it began on.
    pub(crate) fn moved(&self) -> bool {
        self.moved
    }
}

/// While a Copy waits, a press anywhere in the window gives it up: the user
/// moved on (called while painting).
pub(crate) fn cancel_on_press(view: WeakEntity<PdfView>, window: &mut Window) {
    window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
        if phase == gpui::DispatchPhase::Capture {
            view.update(cx, |this, _| this.cancel_copy()).ok();
        }
    });
}

/// While a drag runs, follow the pointer anywhere in the window, so a drag
/// past the pane keeps selecting and scrolling (called while painting).
pub(crate) fn follow_drag(view: WeakEntity<PdfView>, window: &mut Window) {
    let moved = view.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase == gpui::DispatchPhase::Bubble {
            moved.update(cx, |this, cx| this.drag(event, cx)).ok();
        }
    });
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase == gpui::DispatchPhase::Bubble && event.button == MouseButton::Left {
            view.update(cx, |this, cx| this.end_press(event, cx)).ok();
        }
    });
}

/// A Copy's text: the part of each page `pages` selects, and every page's
/// whole text, joined by one blank line; uncertain when a page it covers
/// (`covered`) could not be judged or any page could not be read (`None`).
/// `None` when it selects no text.
#[allow(clippy::type_complexity)]
fn join_copy(
    pages: &[Option<(Arc<PageText>, Option<Range<usize>>)>],
    covered: Range<usize>,
) -> Option<SourceCopy> {
    let (mut parts, mut whole) = (Vec::new(), Vec::new());
    let mut uncertain = false;
    for (page, read) in pages.iter().enumerate() {
        let Some((text, range)) = read else {
            uncertain = true;
            continue;
        };
        let all = text.text_in(0..text.len());
        if !all.is_empty() {
            whole.push(all);
        }
        if covered.contains(&page) {
            uncertain |= text.is_uncertain();
            if let Some(range) = range {
                let part = text.text_in(range.clone());
                if !part.is_empty() {
                    parts.push(part);
                }
            }
        }
    }
    (!parts.is_empty()).then(|| SourceCopy {
        text: parts.join("\n\n"),
        document: whole.join("\n\n"),
        uncertain,
    })
}
