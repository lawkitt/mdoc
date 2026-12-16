//! The sidebar's state: expanded or collapsed to the rail, collapsed by itself
//! in a narrow window, its dragged width, the rail's reveal of the full tree and
//! OS files dragged over it. It is generic over the focus handle, so its
//! rules run without a window.
use std::time::{Duration, Instant};

/// How long a collapse or expand slides.
pub(in crate::workspace) const SLIDE: Duration = Duration::from_millis(150);

/// How long the rail's hover reveal slides out or back.
pub(in crate::workspace) const REVEAL_SLIDE: Duration = Duration::from_millis(120);

/// The expanded sidebar's width range and default, in points.
pub(in crate::workspace) const MIN_WIDTH: f32 = 160.;

pub(in crate::workspace) const MAX_WIDTH: f32 = 320.;

pub(in crate::workspace) const DEFAULT_WIDTH: f32 = 240.;

/// Below this window width the sidebar collapses by itself.
pub(in crate::workspace) const NARROW_WINDOW: f32 = 900.;

/// Below this window width the collapsed sidebar leaves no rail: the text
/// takes the window, and the header's toggle brings the sidebar back.
pub(in crate::workspace) const RAIL_WINDOW: f32 = 800.;

/// The collapsed rail's hover reveal of the full document list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Reveal {
    Hidden,
    Shown,
    /// Sliding back; unmounted when the animation ends.
    Hiding,
}

/// What the workspace view carries out for a sidebar transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum SidebarEffect {
    /// The sidebar looks different now.
    Repaint,
    /// Repaint once the collapse or expand slide has ended.
    EndSlide,
    /// Open (after hover intent) or close (after the grace period) the
    /// reveal; only the timer with the latest ticket acts (`fire`).
    Schedule { open: bool, ticket: u64 },
    /// Repaint, and unmount the reveal when its slide back ends
    /// (`finish_hiding`).
    FinishHiding(u64),
}

pub(in crate::workspace) struct Sidebar<H> {
    visible: bool,
    /// The user's pick, saved with the session; none: expanded.
    choice: Option<bool>,
    /// The window is narrower than `NARROW_WINDOW`.
    narrow: bool,
    /// The window is narrower than `RAIL_WINDOW`.
    compact: bool,
    /// Focus: collapsed with no rail until it ends, the user's pick kept.
    focus: bool,
    /// The document whose side panel Focus closed; ending Focus opens that
    /// one again, not whichever document is in front then.
    focus_closed_panel: Option<gpui::WeakEntity<crate::document::DocumentView>>,
    /// Expanded by the user while the window is narrow; the window widening
    /// ends it, so narrowing again collapses it by itself.
    held_open: bool,
    /// The expanded width, within `MIN_WIDTH..=MAX_WIDTH`.
    width: f32,
    /// A drag of the edge: the width it started from, and whether it moved.
    resize: Option<(f32, bool)>,
    /// Bumped by explicit toggles so only they animate the sidebar width.
    generation: u64,
    /// When the current toggle's slide ends.
    slide: Option<Instant>,
    reveal: Reveal,
    reveal_generation: u64,
    /// The reveal's running slide out or back: its generation, and whether
    /// the workspace has scheduled its end yet.
    reveal_slide: Option<(u64, bool)>,
    /// Opened by keyboard focus, so focus inside it also keeps it open.
    keyboard: bool,
    /// Pointer over (rail, reveal).
    hover: (bool, bool),
    /// The timer still allowed to open (`true`) or close (`false`) the reveal.
    pending: Option<(bool, u64)>,
    ticket: u64,
    /// The rail control that keyboard focus came from; Escape returns there.
    opener: Option<H>,
    /// A rail control focused by Escape that must not reveal again.
    escaped: Option<H>,
    /// An OS file drag over the sidebar: the list under the pointer, and
    /// the collapsed rail under the pointer.
    drop_list: bool,
    /// Files over the sidebar, none of which mdoc opens.
    drop_refused: bool,
    drag_rail: bool,
}

impl<H> Default for Sidebar<H> {
    fn default() -> Self {
        Self {
            visible: true,
            choice: None,
            narrow: false,
            compact: false,
            focus: false,
            focus_closed_panel: None,
            held_open: false,
            width: DEFAULT_WIDTH,
            resize: None,
            generation: 0,
            slide: None,
            reveal: Reveal::Hidden,
            reveal_generation: 0,
            reveal_slide: None,
            keyboard: false,
            hover: (false, false),
            pending: None,
            ticket: 0,
            opener: None,
            escaped: None,
            drop_list: false,
            drop_refused: false,
            drag_rail: false,
        }
    }
}

impl<H: Clone + PartialEq> Sidebar<H> {
    pub(in crate::workspace) fn visible(&self) -> bool {
        self.visible
    }
    /// The collapsed sidebar's width: a rail, or nothing in Focus or a
    /// small window.
    pub(in crate::workspace) fn rail_width(&self) -> f32 {
        if self.focus || self.compact {
            0.
        } else {
            crate::workspace::RAIL_WIDTH
        }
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
        self.end_reveal();
        reopen
    }
    pub(in crate::workspace) fn choice(&self) -> Option<bool> {
        self.choice
    }
    pub(in crate::workspace) fn generation(&self) -> u64 {
        self.generation
    }
    pub(in crate::workspace) fn reveal(&self) -> Reveal {
        self.reveal
    }
    pub(in crate::workspace) fn reveal_generation(&self) -> u64 {
        self.reveal_generation
    }
    /// The rail control the keyboard reveal was opened from.
    pub(in crate::workspace) fn opener(&self) -> Option<&H> {
        self.opener.as_ref()
    }
    /// The saved pick from the last session.
    pub(in crate::workspace) fn restore(&mut self, visible: bool, choice: Option<bool>) {
        self.visible = visible;
        self.choice = choice;
    }
    /// Each frame, for a window `window_width` wide: expanded unless the
    /// user collapsed it, or the window is narrow and the user has not
    /// expanded it since it narrowed. Collapsing or expanding by itself
    /// does not slide and leaves the user's pick alone. Returns whether it
    /// collapsed now.
    pub(in crate::workspace) fn settle(&mut self, window_width: f32) -> bool {
        self.narrow = window_width < NARROW_WINDOW;
        self.compact = window_width < RAIL_WINDOW;
        if !self.narrow {
            self.held_open = false;
        }
        let visible = match self.choice {
            _ if self.focus => false,
            Some(false) => false,
            _ => !self.narrow || self.held_open,
        };
        if visible && !self.visible {
            self.end_reveal();
        }
        let collapsed = self.visible && !visible;
        self.visible = visible;
        collapsed
    }
    /// Expand or collapse at `now`; any reveal ends at once. Expanding in a
    /// narrow window holds it open until the window widens.
    pub(in crate::workspace) fn toggle(&mut self, now: Instant) -> SidebarEffect {
        // Showing the sidebar ends Focus.
        self.focus = false;
        self.visible = !self.visible;
        self.choice = Some(self.visible);
        self.held_open = self.visible && self.narrow;
        self.generation += 1;
        // Only the sidebar layer animates; one repaint ends it.
        self.slide = Some(now + SLIDE);
        self.end_reveal();
        SidebarEffect::EndSlide
    }
    pub(super) fn end_reveal(&mut self) {
        self.reveal = Reveal::Hidden;
        self.reveal_slide = None;
        self.pending = None;
        self.hover = (false, false);
        self.keyboard = false;
        self.opener = None;
    }
    /// The expanded width in points.
    pub(in crate::workspace) fn width(&self) -> f32 {
        self.width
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
    /// Whether a toggle's slide or the reveal's slide is running at `now`:
    /// the content beside the sidebar does not change meanwhile, so the
    /// workspace reuses its last frame. The reveal's slide runs
    /// until `end_reveal_slide`, which the workspace calls with a repaint.
    pub(in crate::workspace) fn animating(&self, now: Instant) -> bool {
        self.sliding(now) || self.reveal_slide.is_some()
    }
    /// The generation of a reveal slide whose end is not scheduled yet; it
    /// counts as scheduled from now on.
    pub(in crate::workspace) fn reveal_slide_to_schedule(&mut self) -> Option<u64> {
        match &mut self.reveal_slide {
            Some((generation, scheduled)) if !*scheduled => {
                *scheduled = true;
                Some(*generation)
            }
            _ => None,
        }
    }
    /// The reveal's slide of `generation` ended: whether that changes what
    /// the workspace draws.
    pub(in crate::workspace) fn end_reveal_slide(&mut self, generation: u64) -> bool {
        if self
            .reveal_slide
            .is_some_and(|(running, _)| running == generation)
        {
            self.reveal_slide = None;
            return true;
        }
        false
    }
    /// The pointer entered or left the rail (`panel` false) or the reveal.
    pub(in crate::workspace) fn hover(
        &mut self,
        panel: bool,
        hovered: bool,
    ) -> Option<SidebarEffect> {
        if panel {
            self.hover.1 = hovered;
        } else {
            self.hover.0 = hovered;
        }
        self.update_reveal()
    }
    /// Open or close the reveal for the pointer, or for OS files dragged over
    /// the rail, which GPUI does not report as hover.
    pub(in crate::workspace) fn update_reveal(&mut self) -> Option<SidebarEffect> {
        if self.visible {
            return None;
        }
        let pending = self.pending.map(|(open, _)| open);
        let hovered = self.hover.0 || self.hover.1 || self.drag_rail;
        match (hovered, self.reveal) {
            (true, Reveal::Shown) => self.pending = None,
            (true, Reveal::Hiding) => {
                self.show(false);
                return Some(SidebarEffect::Repaint);
            }
            (true, Reveal::Hidden) if pending != Some(true) => return Some(self.schedule(true)),
            (false, Reveal::Shown) if pending != Some(false) => {
                return Some(self.schedule(false));
            }
            (false, Reveal::Hidden) => self.pending = None,
            _ => {}
        }
        None
    }
    /// Open after hover intent, or close after the grace period. Only the
    /// most recently scheduled timer acts.
    pub(in crate::workspace) fn schedule(&mut self, open: bool) -> SidebarEffect {
        self.ticket += 1;
        self.pending = Some((open, self.ticket));
        SidebarEffect::Schedule {
            open,
            ticket: self.ticket,
        }
    }
    /// A scheduled timer ran out: whether it is still the one to act.
    pub(in crate::workspace) fn fire(&mut self, open: bool, ticket: u64) -> bool {
        if self.pending != Some((open, ticket)) {
            return false;
        }
        self.pending = None;
        true
    }
    /// The pointer, or keyboard focus inside a keyboard reveal, keeps the
    /// reveal open; the view adds menus and drags.
    pub(in crate::workspace) fn holds(&self, focus_inside: impl FnOnce() -> bool) -> bool {
        self.hover.0 || self.hover.1 || (self.keyboard && focus_inside())
    }
    pub(in crate::workspace) fn show(&mut self, keyboard: bool) {
        self.pending = None;
        if self.reveal != Reveal::Shown {
            self.reveal_generation += 1;
            self.reveal = Reveal::Shown;
            self.reveal_slide = Some((self.reveal_generation, false));
            self.keyboard = keyboard;
        }
    }
    /// Slide the reveal back; with reduced motion it unmounts at once.
    /// Nothing to do unless it is shown.
    pub(in crate::workspace) fn dismiss(&mut self, reduce_motion: bool) -> Option<SidebarEffect> {
        self.pending = None;
        if self.reveal != Reveal::Shown {
            return None;
        }
        self.keyboard = false;
        self.opener = None;
        self.reveal_generation += 1;
        if reduce_motion {
            self.reveal = Reveal::Hidden;
            self.reveal_slide = None;
            self.hover.1 = false;
            Some(SidebarEffect::Repaint)
        } else {
            self.reveal = Reveal::Hiding;
            self.reveal_slide = Some((self.reveal_generation, false));
            Some(SidebarEffect::FinishHiding(self.reveal_generation))
        }
    }
    /// The slide back ended: unmount unless the reveal reopened since.
    pub(in crate::workspace) fn finish_hiding(&mut self, generation: u64) -> Option<SidebarEffect> {
        if self.reveal == Reveal::Hiding && self.reveal_generation == generation {
            self.reveal = Reveal::Hidden;
            self.reveal_slide = None;
            self.hover.1 = false;
            Some(SidebarEffect::Repaint)
        } else {
            None
        }
    }
    /// Whether keyboard focus on a rail control may open the reveal: the
    /// sidebar is collapsed, the reveal is not shown, and Escape did not just
    /// return focus to a control that is still focused.
    pub(in crate::workspace) fn keyboard_may_open(&mut self, focused: impl Fn(&H) -> bool) -> bool {
        if self.visible {
            return false;
        }
        if self.escaped.as_ref().is_some_and(|focus| !focused(focus)) {
            self.escaped = None;
        }
        self.reveal != Reveal::Shown && self.escaped.is_none()
    }
    /// Keyboard focus on rail control `opener` reveals the full list.
    pub(in crate::workspace) fn open_for_keyboard(&mut self, opener: H) {
        self.show(true);
        self.keyboard = true;
        self.opener = Some(opener);
    }
    /// Whether focus leaving a keyboard reveal closes it.
    pub(in crate::workspace) fn keyboard_reveal(&self) -> bool {
        !self.visible && self.reveal == Reveal::Shown && self.keyboard
    }
    /// Escape returned focus to rail control `focus`; it must not reveal
    /// again while it keeps focus.
    pub(in crate::workspace) fn escape_to(&mut self, focus: H) {
        self.escaped = Some(focus);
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
    /// OS files moved onto or off the collapsed rail: they reveal the list
    /// like the pointer.
    pub(in crate::workspace) fn drag_over_rail(&mut self, over: bool) -> Option<SidebarEffect> {
        if self.drag_rail == over {
            return None;
        }
        self.drag_rail = over;
        self.update_reveal()
    }
    pub(in crate::workspace) fn drop_refused(&self) -> bool {
        self.drop_refused
    }
    /// Whether an OS drag left a refusal or rail hover.
    pub(in crate::workspace) fn dragging(&self) -> bool {
        self.drag_rail || self.drop_list || self.drop_refused
    }
    /// The drag ended; one over the rail may close the reveal.
    pub(in crate::workspace) fn clear_drag(&mut self) -> Option<SidebarEffect> {
        self.drop_list = false;
        self.drop_refused = false;
        if std::mem::take(&mut self.drag_rail) {
            self.update_reveal()
        } else {
            None
        }
    }
}

pub(super) fn clamp_width(width: f32) -> f32 {
    if width.is_finite() {
        width.clamp(MIN_WIDTH, MAX_WIDTH)
    } else {
        DEFAULT_WIDTH
    }
}
