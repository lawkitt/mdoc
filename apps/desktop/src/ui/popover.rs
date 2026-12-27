//! The anchored popover menu: where it floats over the window, and the
//! panel's keys and dismissal. Each menu keeps its own rows, size, offset,
//! and what closing it does with focus.
use gpui::{
    Anchor, Context, Deferred, FocusHandle, MouseDownEvent, Pixels, Point, Stateful, Window,
    prelude::*, px,
};

/// Where a menu floats: hung from a corner, at a point, or both, kept
/// `margin` inside the window (or at its edge when `None`).
pub struct Placement {
    pub corner: Option<Anchor>,
    pub position: Option<Point<Pixels>>,
    pub margin: Option<Pixels>,
}

/// The menu floating over the window on layer `layer`: header menus are 1,
/// page menus 2, and menus over the mention bar's card 3. It fades in.
pub fn popover(
    placement: Placement,
    layer: usize,
    menu: impl IntoElement,
    cx: &gpui::App,
) -> Deferred {
    float(gpui::anchored(), placement, layer, menu, cx)
}

/// [`popover`] from the bottom left of a field `height` high: above the field
/// where the window has no room below, so what is typed stays in sight.
pub fn popover_of_field(
    height: Pixels,
    margin: Option<Pixels>,
    layer: usize,
    menu: impl IntoElement,
    cx: &gpui::App,
) -> Deferred {
    let field = gpui::Bounds::new(gpui::point(px(0.), -height), gpui::size(px(0.), height));
    let anchored = gpui::anchored()
        .position_mode(gpui::AnchoredPositionMode::Local)
        .attach(field, Anchor::BottomLeft);
    let placement = Placement {
        corner: None,
        position: None,
        margin,
    };
    float(anchored, placement, layer, menu, cx)
}

fn float(
    mut anchored: gpui::Anchored,
    placement: Placement,
    layer: usize,
    menu: impl IntoElement,
    cx: &gpui::App,
) -> Deferred {
    if let Some(corner) = placement.corner {
        anchored = anchored.anchor(corner);
    }
    if let Some(position) = placement.position {
        anchored = anchored.position(position);
    }
    let anchored = match placement.margin {
        Some(margin) => anchored.snap_to_window_with_margin(margin),
        None => anchored.snap_to_window(),
    };
    gpui::deferred(anchored.child(super::fade_in("menu-fade", menu, cx))).with_priority(layer)
}

/// The focus the window's anchored menus share: the open menu's focus
/// group, and where focus returns when it closes.
pub struct MenuFocus {
    pub menu_focus: FocusHandle,
    pub menu_return: Option<FocusHandle>,
    /// Its rows, by what each stands for.
    rows: std::cell::RefCell<std::collections::HashMap<String, FocusHandle>>,
    /// When a key opened it, and on what, until a key goes elsewhere in it.
    opened: Option<(std::time::Instant, FocusHandle)>,
}

/// Two presses of Return this close are one, pressed twice.
const DOUBLE_PRESS: std::time::Duration = std::time::Duration::from_millis(500);

impl MenuFocus {
    /// No menu open yet.
    pub fn new(cx: &mut gpui::App) -> Self {
        Self {
            menu_focus: cx.focus_handle(),
            menu_return: None,
            rows: Default::default(),
            opened: None,
        }
    }

    /// The focus of the row that stands for `id`.
    pub fn row(&self, id: &str, cx: &gpui::App) -> FocusHandle {
        (self.rows.borrow_mut())
            .entry(id.to_string())
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    /// The menu opens on its row `first`, which shows it, also by the mouse.
    pub fn open_on(&mut self, first: Option<&str>, window: &mut Window, cx: &mut gpui::App) {
        let focus = first.map_or_else(|| self.menu_focus.clone(), |id| self.row(id, cx));
        window.focus(&focus, cx);
        let by_key = window.last_input_was_keyboard();
        self.opened = by_key.then(|| (cx.background_executor().now(), focus));
    }

    /// A key in the open menu; true for Return. The Return that opened it,
    /// held or pressed twice, chooses nothing.
    pub fn is_return(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &gpui::App,
    ) -> bool {
        if event.keystroke.key != "enter" {
            self.opened = None;
            return false;
        }
        let now = cx.background_executor().now();
        let again = (self.opened.as_ref())
            .is_some_and(|(at, on)| now - *at < DOUBLE_PRESS && on.is_focused(window));
        if event.is_held || again {
            window.prevent_default();
        }
        true
    }
}

/// A menu's row with its focus: shown while it has it, and scrolled to.
pub fn menu_row_focus(
    row: super::Control,
    focus: FocusHandle,
    scroll: &gpui::ScrollHandle,
    window: &Window,
    theme: super::style::Theme,
) -> super::Control {
    let ground = theme.pdf_style().placeholder_bg;
    let row = (row.track_focus(&focus)).when(focus.is_focused(window), |row| row.bg(ground));
    super::reveal_focus(row, focus, scroll.clone())
}

/// A menu panel's keys and dismissal.
pub trait MenuPanel: Sized {
    /// Holds focus in `group` under `context`: Tab and Shift+Tab cycle its
    /// stops, and Esc runs `close`, which decides where focus goes.
    fn menu_focus<V: 'static>(
        self,
        group: &FocusHandle,
        context: &str,
        cx: &mut Context<V>,
        close: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> Self;

    /// A press outside the panel runs `outside`, which decides whether it
    /// closes the menu (a press on its own button is that button's toggle).
    fn menu_dismiss<V: 'static>(
        self,
        cx: &mut Context<V>,
        outside: impl Fn(&mut V, &MouseDownEvent, &mut Window, &mut Context<V>) + 'static,
    ) -> Self;
}

impl MenuPanel for Stateful<gpui::Div> {
    fn menu_focus<V: 'static>(
        self,
        group: &FocusHandle,
        context: &str,
        cx: &mut Context<V>,
        close: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        let (next, previous) = (group.clone(), group.clone());
        self.track_focus(group)
            .key_context(context)
            .on_action(cx.listener(move |_, _: &super::NextControl, window, cx| {
                super::cycle(window, cx, Some(&next), false);
                cx.stop_propagation();
            }))
            .on_action(
                cx.listener(move |_, _: &super::PreviousControl, window, cx| {
                    super::cycle(window, cx, Some(&previous), true);
                    cx.stop_propagation();
                }),
            )
            .on_action(
                cx.listener(move |this, _: &super::CloseMenu, window, cx| close(this, window, cx)),
            )
    }

    fn menu_dismiss<V: 'static>(
        self,
        cx: &mut Context<V>,
        outside: impl Fn(&mut V, &MouseDownEvent, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_mouse_down_out(
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                outside(this, event, window, cx)
            }),
        )
    }
}
