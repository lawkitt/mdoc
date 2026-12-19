//! The sidebar's state: expanded or hidden, collapsed by itself in a
//! narrow window, its dragged width and OS files dragged over it. Hidden,
//! it leaves nothing on screen (#1436): the title row's toggle brings it
//! back.
use std::time::{Duration, Instant};

/// How long a collapse or expand slides.
pub(in crate::workspace) const SLIDE: Duration = Duration::from_millis(150);

/// The expanded sidebar's width range and default, in points.
pub(in crate::workspace) const MIN_WIDTH: f32 = 160.;

pub(in crate::workspace) const MAX_WIDTH: f32 = 320.;

pub(in crate::workspace) const DEFAULT_WIDTH: f32 = 240.;

/// Below this window width the sidebar collapses by itself.
const NARROW_WINDOW: f32 = 900.;

/// And where it and an open side panel would leave the text less than this,
/// or each page of a comparison. The first window's 1100 points still fit
/// both beside one text, at the sidebar's widest.
pub(crate) const MIN_TEXT: f32 = 460.;

/// What the workspace view carries out for a sidebar transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum SidebarEffect {
    /// The sidebar looks different now.
    Repaint,
    /// Repaint once the collapse or expand slide has ended.
    EndSlide,
}

/// The front document's open side panel.
pub(in crate::workspace) struct SidePanel {
    /// Its width in a document view this wide, for the width dragged to.
    pub(in crate::workspace) width: fn(f32, Option<f32>) -> f32,
    /// It waits for the sidebar to close.
    pub(in crate::workspace) aside: bool,
    /// It stands beside two pages, not one text.
    pub(in crate::workspace) pair: bool,
}

/// What [`Sidebar::settle`] found.
pub(in crate::workspace) struct Settled {
    /// The sidebar collapsed by itself.
    pub(in crate::workspace) collapsed: bool,
    /// The side panel gives way to the sidebar.
    pub(in crate::workspace) panel_aside: bool,
}

#[derive(Default)]
pub(in crate::workspace) struct Sidebar {
    visible: bool,
    /// The user's pick, saved with the session; none: expanded.
    choice: Option<bool>,
    /// There is no room for the sidebar beside the text and its panel.
    narrow: bool,
    /// The document in front, whose side panel the sidebar shares room with.
    front: Option<gpui::EntityId>,
    /// Focus: hidden until it ends, the user's pick kept.
    focus: bool,
    /// The document whose side panel Focus closed; ending Focus opens that
    /// one again, not whichever document is in front then.
    focus_closed_panel: Option<gpui::WeakEntity<crate::document::DocumentView>>,
    /// Expanded by the user while the window is narrow; the window widening
    /// ends it, so narrowing again collapses it by itself.
    held_open: bool,
    /// The expanded width, within `MIN_WIDTH..=MAX_WIDTH`.
    width: f32,
    /// The most the sidebar may take of a small window.
    most: Option<f32>,
    /// A drag of the edge: the width it started from, and whether it moved.
    resize: Option<(f32, bool)>,
    /// The side panel's width once dragged, and the one a drag started from.
    panel_width: Option<f32>,
    panel_resize: Option<Option<f32>>,
    /// Bumped by explicit toggles so only they animate the sidebar width.
    generation: u64,
    /// When the current toggle's slide ends.
    slide: Option<Instant>,
    /// An OS file drag over the sidebar's list.
    drop_list: bool,
    /// Files over the sidebar, none of which mdoc opens.
    drop_refused: bool,
}

impl Sidebar {
    pub(in crate::workspace) fn new() -> Self {
        Self {
            visible: true,
            width: DEFAULT_WIDTH,
            ..Self::default()
        }
    }
    pub(in crate::workspace) fn visible(&self) -> bool {
        self.visible
    }
    pub(in crate::workspace) fn focus(&self) -> bool {
        self.focus
    }
    /// Start Focus, noting which document's side panel it closed, or end
    /// it, returning that document; `settle` applies it on the next frame.
    pub(in crate::workspace) fn set_focus(
        &mut self,
        focus: bool,
        closed_panel: Option<gpui::WeakEntity<crate::document::DocumentView>>,
    ) -> Option<gpui::WeakEntity<crate::document::DocumentView>> {
        let reopen = (!focus && self.focus)
            .then(|| self.focus_closed_panel.take())
            .flatten();
        self.focus = focus;
        self.focus_closed_panel = closed_panel.filter(|_| focus);
        reopen
    }
    pub(in crate::workspace) fn choice(&self) -> Option<bool> {
        self.choice
    }
    pub(in crate::workspace) fn generation(&self) -> u64 {
        self.generation
    }
    /// The saved pick from the last session.
    pub(in crate::workspace) fn restore(&mut self, visible: bool, choice: Option<bool>) {
        self.visible = visible;
        self.choice = choice;
    }
    /// Each frame, for a window `window_width` wide and the document in
    /// front with its open side panel's width: expanded unless the user
    /// collapsed it, or there is no room and the user has not expanded it
    /// since. Collapsing or expanding by itself does not slide and leaves
    /// the user's pick alone. Returns whether it collapsed now.
    pub(in crate::workspace) fn settle(
        &mut self,
        window_width: f32,
        front: Option<gpui::EntityId>,
        panel: Option<SidePanel>,
    ) -> Settled {
        let beside = |width: f32| {
            width
                - panel
                    .as_ref()
                    .map_or(0., |panel| (panel.width)(width, self.panel_width))
        };
        // A pair that cannot show even without the sidebar is one text.
        let pair = panel.as_ref().is_some_and(|panel| panel.pair)
            && beside(window_width) >= crate::document::SIDE_BY_SIDE_WIDTH;
        let least = if pair { 2. * MIN_TEXT } else { MIN_TEXT };
        self.narrow = window_width < NARROW_WINDOW || beside(window_width - self.width) < least;
        self.most = self.narrow.then_some(window_width - MIN_TEXT);
        // Opened since the sidebar was, the panel takes its place; another
        // document's, open already, waits.
        let opened = panel.is_some_and(|panel| !panel.aside);
        if !self.narrow || (opened && self.front == front) {
            self.held_open = false;
        }
        self.front = front;
        let visible = if self.focus {
            false
        } else if self.narrow {
            self.held_open
        } else {
            self.choice != Some(false)
        };
        let collapsed = self.visible && !visible;
        self.visible = visible;
        Settled {
            collapsed,
            panel_aside: self.narrow && visible,
        }
    }
    /// Expand or collapse at `now`. Without room for it, this holds only
    /// until there is: the saved pick stays.
    pub(in crate::workspace) fn toggle(&mut self, now: Instant) -> SidebarEffect {
        // Showing the sidebar ends Focus.
        self.focus = false;
        self.visible = !self.visible;
        if self.narrow {
            self.held_open = self.visible;
        } else {
            self.choice = Some(self.visible);
        }
        self.generation += 1;
        // Only the sidebar layer animates; one repaint ends it.
        self.slide = Some(now + SLIDE);
        SidebarEffect::EndSlide
    }
    /// No room for the sidebar and the side panel at once.
    pub(in crate::workspace) fn narrow(&self) -> bool {
        self.narrow
    }
    /// The expanded width in points, within what a small window has.
    pub(in crate::workspace) fn width(&self) -> f32 {
        let most = self.most.unwrap_or(MAX_WIDTH).max(MIN_WIDTH);
        self.width.min(most)
    }
    /// The side panel's width, once dragged.
    pub(in crate::workspace) fn panel_width(&self) -> Option<f32> {
        self.panel_width
    }
    pub(in crate::workspace) fn restore_panel_width(&mut self, saved: Option<u16>) {
        self.panel_width = saved.map(f32::from);
    }
    /// The panel's edge moved, for the width `width` as it can be drawn.
    pub(in crate::workspace) fn resize_panel_to(&mut self, width: f32) {
        self.panel_resize.get_or_insert(self.panel_width);
        self.panel_width = Some(width.round());
    }
    /// That drag ended: the width to save, if it changed.
    pub(in crate::workspace) fn end_panel_resize(&mut self) -> Option<u16> {
        let start = self.panel_resize.take()?;
        (self.panel_width != start)
            .then_some(self.panel_width?)
            .map(|width| width as u16)
    }
    /// The width saved in settings; none or out of range is clamped.
    pub(in crate::workspace) fn restore_width(&mut self, saved: Option<u16>) {
        self.width = saved.map_or(DEFAULT_WIDTH, |width| clamp_width(f32::from(width)));
    }
    /// A drag of the expanded sidebar's edge began.
    pub(in crate::workspace) fn begin_resize(&mut self) {
        self.resize = Some((self.width, false));
    }
    pub(in crate::workspace) fn resizing(&self) -> bool {
        self.resize.is_some()
    }
    /// The edge moved to `width` points from the sidebar's left; whether the
    /// sidebar looks different now.
    pub(in crate::workspace) fn resize_to(&mut self, width: f32) -> bool {
        let Some((_, moved)) = &mut self.resize else {
            return false;
        };
        let width = clamp_width(width);
        if width == self.width {
            return false;
        }
        *moved = true;
        self.width = width;
        true
    }
    /// The drag ended: the whole-point width to save, if it changed.
    pub(in crate::workspace) fn end_resize(&mut self) -> Option<u16> {
        let (start, moved) = self.resize.take()?;
        self.width = self.width.round();
        (moved && self.width != start).then_some(self.width as u16)
    }
    /// Whether a toggle's slide is still running at `now`.
    pub(in crate::workspace) fn sliding(&self, now: Instant) -> bool {
        self.slide.is_some_and(|until| now < until)
    }
    /// Whether a toggle's slide is running at `now`: the content beside the
    /// sidebar does not change meanwhile, so the workspace reuses its last
    /// frame.
    pub(in crate::workspace) fn animating(&self, now: Instant) -> bool {
        self.sliding(now)
    }
    /// OS files moved over the list, `refused` when mdoc opens none of them.
    pub(in crate::workspace) fn drag_over_list(
        &mut self,
        over: bool,
        refused: bool,
    ) -> Option<SidebarEffect> {
        if self.drop_list == over && self.drop_refused == refused {
            return None;
        }
        self.drop_list = over;
        self.drop_refused = refused;
        Some(SidebarEffect::Repaint)
    }
    pub(in crate::workspace) fn drop_refused(&self) -> bool {
        self.drop_refused
    }
    /// Whether an OS drag left a refusal.
    pub(in crate::workspace) fn dragging(&self) -> bool {
        self.drop_list || self.drop_refused
    }
    /// The drag ended.
    pub(in crate::workspace) fn clear_drag(&mut self) {
        self.drop_list = false;
        self.drop_refused = false;
    }
}

pub(super) fn clamp_width(width: f32) -> f32 {
    if width.is_finite() {
        width.clamp(MIN_WIDTH, MAX_WIDTH)
    } else {
        DEFAULT_WIDTH
    }
}
