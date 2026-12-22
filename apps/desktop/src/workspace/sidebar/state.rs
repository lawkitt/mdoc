//! The stored choice and the space the sidebar can actually occupy are
//! independent. A temporary panel never participates in document layout.
use std::time::{Duration, Instant};

/// How long a collapse or expand slides.
pub(in crate::workspace) const SLIDE: Duration = Duration::from_millis(150);

/// The expanded sidebar's width range and default, in points.
pub(in crate::workspace) const MIN_WIDTH: f32 = 200.;

pub(in crate::workspace) const MAX_WIDTH: f32 = 320.;

pub(in crate::workspace) const DEFAULT_WIDTH: f32 = 240.;

pub(in crate::workspace) const RAIL: f32 = 48.;
pub(super) const REVEAL: Duration = Duration::from_millis(140);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Layout {
    #[default]
    Expanded,
    Compact,
    Hidden,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::workspace) enum Reveal {
    Navigation,
    Outline,
    FileDrag,
}

/// Keep at least this much for text beside the sidebar and Inspector,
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
}

/// What [`Sidebar::settle`] found.
pub(in crate::workspace) struct Settled {
    /// The sidebar collapsed by itself.
    pub(in crate::workspace) collapsed: bool,
    /// The side panel gives way to the sidebar.
    pub(in crate::workspace) panel_aside: bool,
    pub(in crate::workspace) panel_width: Option<f32>,
}

#[derive(Default)]
pub(in crate::workspace) struct Sidebar {
    layout: Layout,
    reveal: Option<Reveal>,
    /// The Settings page owns its own toggle until Back.
    settings: Option<bool>,
    /// The user's pick, saved with the session; none: expanded.
    choice: Option<bool>,
    constrained: bool,
    rail_fits: bool,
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
    /// The original width and layout, retained across a snap.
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
            width: DEFAULT_WIDTH,
            ..Self::default()
        }
    }
    pub(in crate::workspace) fn visible(&self) -> bool {
        self.layout == Layout::Expanded
    }
    pub(in crate::workspace) fn compact(&self) -> bool {
        self.layout == Layout::Compact
    }
    pub(in crate::workspace) fn reserved(&self) -> f32 {
        match self.layout {
            Layout::Expanded => self.width(),
            Layout::Compact => RAIL,
            Layout::Hidden => 0.,
        }
    }
    pub(in crate::workspace) fn temporary(&self) -> bool {
        self.reveal.is_some()
    }
    pub(super) fn temporary_outline(&self) -> bool {
        self.reveal == Some(Reveal::Outline)
    }
    pub(in crate::workspace) fn drag_reveal(&self) -> bool {
        self.reveal == Some(Reveal::FileDrag)
    }
    pub(in crate::workspace) fn reveal(&mut self, source: Reveal) {
        if !self.visible() && !self.focus && self.settings.is_none() {
            if self.temporary() {
                self.reveal = Some(source);
                return;
            }
            self.reveal = Some(source);
            self.slide = None;
            self.generation += 1;
        }
    }
    pub(in crate::workspace) fn dismiss(&mut self) {
        self.reveal = None;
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
        self.dismiss();
        self.slide = None;
        self.held_open = false;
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
        self.choice = choice;
        self.layout = if choice.unwrap_or(visible) {
            Layout::Expanded
        } else {
            Layout::Compact
        };
        self.held_open = false;
        self.slide = None;
        self.dismiss();
    }
    /// Reserve the text first, including both pages even with no Inspector.
    /// If even the full window cannot fit a pair, the reader shows one page.
    pub(in crate::workspace) fn settle(
        &mut self,
        window_width: f32,
        front: Option<gpui::EntityId>,
        pair: bool,
        panel: Option<SidePanel>,
        settings: bool,
    ) -> Settled {
        let was = self.layout;
        let beside = |width: f32| {
            width
                - panel
                    .as_ref()
                    .map_or(0., |panel| (panel.width)(width, self.panel_width))
        };
        let least = if pair && beside(window_width) >= crate::document::SIDE_BY_SIDE_WIDTH {
            2. * MIN_TEXT
        } else {
            MIN_TEXT
        };
        // One point for the expanded card's leading rule.
        self.most = Some(window_width - least - 1.);
        self.rail_fits = beside(window_width - RAIL) >= least;
        self.constrained = beside(window_width - self.width - 1.) < least;
        if !self.constrained || (self.front == front && panel.as_ref().is_some_and(|p| !p.aside)) {
            self.held_open = false;
        }
        self.front = front;
        if settings {
            let expanded = *self.settings.get_or_insert(self.layout == Layout::Expanded);
            self.layout = if expanded {
                Layout::Expanded
            } else {
                Layout::Hidden
            };
        } else {
            self.settings = None;
            self.layout = if self.focus {
                Layout::Hidden
            } else if self.choice != Some(false)
                && (!self.constrained || (self.held_open && self.can_pin()))
            {
                Layout::Expanded
            } else if self.rail_fits {
                Layout::Compact
            } else {
                Layout::Hidden
            };
        }
        if self.visible() || settings || self.focus {
            self.dismiss();
        }
        if was != self.layout {
            self.slide = None;
        }
        // With no sidebar left to fold, cap the Inspector's effective
        // width before taking space from text. Never persist this cap.
        let panel_width = if let Some(panel) = panel
            && self.layout == Layout::Hidden
            && (panel.width)(window_width, self.panel_width) > window_width - least
        {
            Some(window_width - least)
        } else {
            self.panel_width
        };
        Settled {
            panel_width,
            collapsed: was == Layout::Expanded && !self.visible(),
            panel_aside: !settings && self.constrained && self.visible(),
        }
    }
    pub(in crate::workspace) fn can_pin(&self) -> bool {
        self.most.is_none_or(|room| room >= MIN_WIDTH)
    }
    /// An explicit pin may put the Inspector aside, never a comparison.
    /// In a comparison too narrow even for the rail, use a temporary panel.
    pub(in crate::workspace) fn toggle(&mut self, now: Instant) -> SidebarEffect {
        let expand = !self.visible();
        let temporary = self.temporary();
        if let Some(settings) = &mut self.settings {
            *settings = expand;
            self.layout = if expand {
                Layout::Expanded
            } else {
                Layout::Hidden
            };
            return SidebarEffect::Repaint;
        }
        if expand && !self.can_pin() {
            if !temporary {
                self.reveal(Reveal::Navigation);
            }
            return SidebarEffect::Repaint;
        }
        self.dismiss();
        self.pick(expand);
        if temporary {
            return SidebarEffect::Repaint;
        }
        self.generation += 1;
        self.slide = Some(now + SLIDE);
        SidebarEffect::EndSlide
    }
    fn pick(&mut self, expanded: bool) {
        self.choice = Some(expanded);
        self.held_open = expanded && self.constrained && self.can_pin();
        self.layout = if expanded && self.can_pin() {
            Layout::Expanded
        } else if self.rail_fits {
            Layout::Compact
        } else {
            Layout::Hidden
        };
    }
    pub(in crate::workspace) fn narrow(&self) -> bool {
        self.held_open
    }
    /// The expanded width in points, within what a small window has.
    pub(in crate::workspace) fn width(&self) -> f32 {
        let most = if self.visible() {
            self.most.unwrap_or(MAX_WIDTH).max(MIN_WIDTH)
        } else {
            MAX_WIDTH
        };
        self.width.min(most)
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
    pub(in crate::workspace) fn begin_resize(&mut self) {
        self.slide = None;
        self.resize = Some((self.width, self.visible()));
    }
    pub(in crate::workspace) fn resizing(&self) -> bool {
        self.resize.is_some()
    }
    /// The threshold depends on the starting layout. A short outward
    /// pull restores the previous full width.
    pub(in crate::workspace) fn resize_to(&mut self, width: f32) -> bool {
        let Some((start, expanded)) = self.resize else {
            return false;
        };
        let before = (self.layout, self.width);
        let snap = if expanded {
            MIN_WIDTH * 0.7
        } else {
            RAIL + 24.
        };
        if width < snap {
            if self.visible() {
                self.width = start;
                self.pick(false);
            }
        } else if self.can_pin() {
            self.width = if width < MIN_WIDTH && !expanded {
                start
            } else {
                clamp_width(width.min(self.most.unwrap_or(MAX_WIDTH)))
            };
            self.pick(true);
        }
        before != (self.layout, self.width)
    }
    pub(in crate::workspace) fn reset_width(&mut self) {
        self.begin_resize();
        self.width = DEFAULT_WIDTH;
        self.pick(true);
    }
    pub(in crate::workspace) fn end_resize(&mut self) -> Option<u16> {
        let (start, _) = self.resize.take()?;
        self.width = self.width.round();
        (self.width != start).then_some(self.width as u16)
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
        self.drop_list || self.drop_refused || self.drag_reveal()
    }
    /// The drag ended.
    pub(in crate::workspace) fn clear_drag(&mut self) {
        if self.drag_reveal() {
            self.dismiss();
        }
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
