//! The app's look: the light and dark themes, the colours of every surface and category,
//! the title bar's sizes, and the styles of the editor and the PDF pages.
use gpui::{Hsla, font, hsla, rgb};
use gpui_pdf::{PageOverlays, PdfStyle, ThemedPages};
use mdoc_editor::SyntaxStyle;
use mdoc_store::session_store::ThemeChoice;
use std::sync::atomic::{AtomicBool, Ordering};

/// The unified title-bar row: the content card's top margin and
/// header height, and the traffic lights centred on that header.
pub const CARD_MARGIN: f32 = 8.;
pub const HEADER_HEIGHT: f32 = 44.;
pub const TRAFFIC_LIGHT_X: f32 = 16.;
pub const TRAFFIC_LIGHT_Y: f32 = CARD_MARGIN + HEADER_HEIGHT / 2. - 7.;
/// Room left of the sidebar's top row for the macOS traffic lights.
pub const TRAFFIC_LIGHT_INSET: f32 = if cfg!(target_os = "macos") { 76. } else { 8. };
/// Toggle, separator, Back and Forward, with three 4 px gaps.
pub const WORKSPACE_NAV_WIDTH: f32 = 3. * super::tokens::RAIL_BUTTON + super::tokens::RULE + 12.;

/// What a document header shares with the window: the left room
/// the traffic lights and a collapsed sidebar's toggle need, and the press
/// state that turns a header drag into a window move.
#[derive(Clone, Default)]
pub struct TitleBar {
    pub outline: std::rc::Rc<std::cell::Cell<bool>>,
    /// Keep toolbar wrapping stable when a temporary panel covers the reader.
    pub toolbar_inset: std::rc::Rc<std::cell::Cell<f32>>,
    pub inset: std::rc::Rc<std::cell::Cell<f32>>,
    pub armed: std::rc::Rc<std::cell::Cell<bool>>,
    /// Sidebar collapsed: headers sit in the window's title row, beside the
    /// traffic lights, and the content gets its own card below.
    pub detached: std::rc::Rc<std::cell::Cell<bool>>,
    /// Workspace notices waiting (locked Projects, a crash report, messages):
    /// headers show a bell with this count.
    pub notices: std::rc::Rc<std::cell::Cell<usize>>,
    /// The notices popover is open.
    pub notices_open: std::rc::Rc<std::cell::Cell<bool>>,
    /// Where the bell painted last, so a press on it is left to its toggle
    /// instead of closing the popover as an outside click.
    pub notices_bell: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

/// The resolved [`Theme`] for the sidebar's pick: System follows
/// the OS appearance.
pub fn resolve(choice: ThemeChoice, appearance: gpui::WindowAppearance) -> Theme {
    match choice {
        ThemeChoice::Light => Theme::Light,
        ThemeChoice::Dark => Theme::Dark,
        ThemeChoice::System => match appearance {
            gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight => Theme::Light,
            _ => Theme::Dark,
        },
    }
}

/// The appearance native panels, alerts and menus draw in (macOS):
/// Light or Dark as chosen; System clears the app's own, so they follow
/// macOS.
#[cfg(target_os = "macos")]
pub fn app_appearance(choice: ThemeChoice) -> Option<gpui::WindowAppearance> {
    match choice {
        ThemeChoice::System => None,
        ThemeChoice::Light => Some(gpui::WindowAppearance::Light),
        ThemeChoice::Dark => Some(gpui::WindowAppearance::Dark),
    }
}

/// A Project's mark beside its name: a folder, in the muted ink (#1435).
/// Colour belongs to names (decision 36).
pub fn project_icon(theme: Theme) -> gpui::Svg {
    use gpui::{Styled, px};
    gpui::svg()
        .data(super::Icon::Folder.data())
        .size(px(14.))
        .flex_shrink_0()
        .text_color(theme.palette().secondary)
}

/// The ink of a Project's name where it stands as a label.
pub fn project_mark(theme: Theme) -> Hsla {
    theme.palette().secondary
}

pub fn theme_label(choice: ThemeChoice) -> &'static str {
    match choice {
        ThemeChoice::System => super::text::THEME_SYSTEM,
        ThemeChoice::Light => super::text::THEME_LIGHT,
        ThemeChoice::Dark => super::text::THEME_DARK,
    }
}

/// The palette row that cycles the theme names the choice it switches to.
pub fn theme_switch_label(next: ThemeChoice) -> &'static str {
    match next {
        ThemeChoice::System => super::text::SWITCH_TO_SYSTEM_THEME,
        ThemeChoice::Light => super::text::SWITCH_TO_LIGHT_THEME,
        ThemeChoice::Dark => super::text::SWITCH_TO_DARK_THEME,
    }
}

impl Theme {
    /// The tokens' greys and colours for this theme (#1422).
    pub fn palette(self) -> super::tokens::Palette {
        super::tokens::palette(self)
    }

    /// The chrome's colours, in the shape the PDF viewer and most views
    /// read: every value is a token.
    pub fn pdf_style(self) -> PdfStyle {
        let p = self.palette();
        let find = PageOverlays {
            search: p.find,
            search_current: p.find_current,
            ..PageOverlays::default()
        };
        PdfStyle {
            bg: p.page,
            border: p.hairline,
            placeholder_bg: p.over(p.page, p.selected),
            placeholder_fg: p.secondary,
            header_fg: p.text,
            focus_accent: p.focus_ring,
            header_muted: p.secondary,
            chrome_text: f32::from(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL)),
            overlays: find,
            // Dark Original pages: paper a step above the page so page
            // edges stay visible; ink short of pure white.
            themed_pages: (self == Self::Dark).then(|| ThemedPages {
                paper: p.floating,
                ink: rgb(0xd8d8d8).into(),
                overlays: PageOverlays {
                    search_border: hsla(0.09, 0.95, 0.62, 0.95),
                    link_hover: hsla(0., 0., 1., 0.12),
                    field_hover: hsla(0., 0., 1., 0.12),
                    ..find
                },
            }),
        }
    }

    /// The dimmed window behind a modal dialog: darker in Dark,
    /// where a light one would barely separate the dialog from the editor.
    pub fn scrim(self) -> Hsla {
        match self {
            Self::Dark => hsla(0., 0., 0., 0.5),
            Self::Light => hsla(0., 0., 0., 0.25),
        }
    }

    /// A floating card's edge over text: the hairline, a step stronger.
    pub fn popup_border(self) -> Hsla {
        let mut edge = self.palette().hairline;
        edge.a *= 1.6;
        edge
    }

    /// The keyboard focus ring: neutral, never an accent (decision 36).
    pub fn focus_ring(self) -> Hsla {
        self.palette().focus_ring
    }

    /// What the retired mint marked: an active control, a count, a link
    /// in the chrome. Now the text colour: the chrome has no accent.
    pub fn accent(self) -> Hsla {
        self.palette().text
    }

    /// Needs review: the amber badge.
    pub fn proposed(self) -> Hsla {
        self.palette().review
    }

    /// A replaced name: the one blue (decision 3).
    pub fn applied(self) -> Hsla {
        self.palette().replaced
    }

    /// The window ground: the sidebar and the margin around the content card.
    pub fn sidebar_bg(self) -> Hsla {
        self.palette().ground
    }

    /// The content card's hairline edge on the ground.
    pub fn card_border(self) -> Hsla {
        self.palette().hairline
    }

    /// A category's colour: its family's (decision 32), the dot on its
    /// header and the underline of its mentions.
    pub fn category(self, category: mdoc_pii::Category) -> Hsla {
        super::tokens::Family::of(category).color(self)
    }

    /// The selected sidebar row: the selected tint over the ground.
    pub fn sidebar_selected(self) -> Hsla {
        let p = self.palette();
        p.over(p.ground, p.selected)
    }
}

/// The comment rail's colours: the tints and underline
/// drawn over a page, which follow its paper, and the cards and markers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CommentColors {
    /// A commented passage, over the page's paper.
    pub tint: Hsla,
    /// The open card's passage: a stronger tint, and underlined.
    pub tint_active: Hsla,
    pub underline: Hsla,
    /// A card's ground and edge, on the viewer's background.
    pub card: Hsla,
    pub card_border: Hsla,
    /// The open card's edge.
    pub card_active: Hsla,
    /// A marker in the page margin and the count on it.
    pub marker: Hsla,
    pub marker_fg: Hsla,
}

impl Theme {
    /// The comment rail's colours over themed paper or the original paper.
    pub fn comments(self, themed_paper: bool) -> CommentColors {
        let (tint, tint_active, underline, marker_fg) = if themed_paper {
            (
                hsla(0.13, 0.85, 0.6, 0.16),
                hsla(0.13, 0.85, 0.6, 0.28),
                hsla(0.12, 0.9, 0.62, 1.),
                rgb(0x1e1e22).into(),
            )
        } else {
            (
                hsla(0.13, 0.95, 0.55, 0.2),
                hsla(0.13, 0.95, 0.55, 0.4),
                hsla(0.1, 0.85, 0.33, 1.),
                gpui::white(),
            )
        };
        let p = self.palette();
        let (card, card_border) = (p.floating, self.popup_border());
        let card_active = match self {
            Self::Dark => hsla(0.12, 0.9, 0.62, 1.),
            Self::Light => hsla(0.1, 0.85, 0.33, 1.),
        };
        CommentColors {
            tint,
            tint_active,
            underline,
            card,
            card_border,
            card_active,
            marker: underline,
            marker_fg,
        }
    }
}

/// Settings › General › Serif text: the document's face. Both ship with
/// their system.
pub const SERIF_FAMILY: &str = if cfg!(target_os = "windows") {
    "Georgia"
} else {
    "Charter"
};

static FROSTED: AtomicBool = AtomicBool::new(false);

/// Whether the main window is frosted: macOS, unless Settings › General ›
/// Opaque window is on. Tests and renders stay opaque: only the window
/// sets it.
pub fn frosted() -> bool {
    FROSTED.load(Ordering::Relaxed)
}

pub fn set_frosted(on: bool) {
    FROSTED.store(on, Ordering::Relaxed);
}

impl Theme {
    pub fn frost(self) -> super::tokens::Frost {
        super::tokens::frost(self)
    }

    /// The window ground: the frosted tint, or the opaque ground.
    pub fn window_ground(self) -> Hsla {
        if frosted() {
            self.frost().tint
        } else {
            self.sidebar_bg()
        }
    }

    /// The sidebar's palette: the frosted text and hover when frosted.
    pub fn sidebar_palette(self) -> PdfStyle {
        let mut p = self.pdf_style();
        if frosted() {
            let f = self.frost();
            p.header_fg = f.text;
            p.header_muted = f.secondary;
            p.placeholder_fg = f.secondary;
            p.placeholder_bg = f.hover;
        }
        p
    }

    pub fn sidebar_row_selected(self) -> Hsla {
        if frosted() {
            self.frost().selected
        } else {
            self.sidebar_selected()
        }
    }

    pub fn sidebar_dot(self) -> Hsla {
        self.sidebar_palette().header_muted
    }

    pub fn sidebar_caution(self) -> Hsla {
        if frosted() {
            self.frost().destructive
        } else {
            markdown_style(self).alert_caution
        }
    }

    pub fn sidebar_warning(self) -> Hsla {
        if frosted() {
            self.frost().review
        } else {
            markdown_style(self).alert_warning
        }
    }
}

pub fn markdown_style(theme: Theme) -> SyntaxStyle {
    let mut style = SyntaxStyle {
        marker: hsla(0., 0., 0.5, 0.55),       // dimmed gray syntax markers
        code: hsla(0.09, 0.6, 0.72, 1.),       // warm inline code text
        code_bg: hsla(0., 0., 1., 0.06),       // faint code chip background
        link: hsla(0.58, 0.75, 0.66, 1.),      // blue links / wiki-links
        quote: hsla(0., 0., 0.6, 1.),          // muted blockquote text/border
        alert_note: hsla(0.58, 0.9, 0.62, 1.), // GitHub alert blues/greens…
        alert_tip: hsla(0.36, 0.5, 0.48, 1.),
        alert_important: hsla(0.74, 0.85, 0.73, 1.),
        alert_warning: hsla(0.12, 0.7, 0.48, 1.),
        alert_caution: hsla(0.01, 0.9, 0.63, 1.),
        rule: hsla(0., 0., 1., 0.18),           // `---` divider
        mark_bg: hsla(0.13, 1., 0.5, 0.4),      // yellow <mark> highlight
        popover_bg: hsla(0., 0., 0.16, 1.),     // dark menu surface
        popover_border: hsla(0., 0., 0.28, 1.), // menu border
        popover_fg: hsla(0., 0., 0.9, 1.),      // menu text
        popover_text: f32::from(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY)),
        popover_hover: hsla(0.58, 0.75, 0.66, 0.16), // soft accent tint
        popover_divider: hsla(0., 0., 1., 0.18),     // group divider
        popover_danger: gpui::rgb(0xF47C7F).into(),  // destructive rows
        // A table's "+ / −" pill: ink with page-coloured glyphs, so it
        // reads in both themes (the page also rings it off the outline).
        control: theme.palette().text,
        on_control: theme.palette().page,
        mono: font("Menlo"),
    };
    if theme == Theme::Light {
        style.marker = hsla(0., 0., 0.35, 0.7);
        style.code = rgb(0x934115).into();
        style.code_bg = hsla(0., 0., 0., 0.05);
        style.quote = rgb(0x666670).into();
        style.alert_note = rgb(0x175bb5).into();
        style.alert_tip = rgb(0x287442).into();
        style.alert_important = rgb(0x7942ad).into();
        style.alert_warning = rgb(0x916400).into();
        style.alert_caution = rgb(0xb52c36).into();
        style.rule = hsla(0., 0., 0., 0.18);
        style.mark_bg = hsla(0.13, 1., 0.5, 0.3);
    }
    let p = theme.palette();
    // Links are the text's colour, underlined: blue means only "replaced"
    // (decision 3); a selection's tint derives from it, neutral too.
    style.link = p.text;
    style.popover_bg = p.floating;
    style.popover_fg = p.text;
    style.popover_border = theme.popup_border();
    style.popover_hover = p.over(p.floating, p.hover);
    style.popover_divider = p.hairline;
    style.popover_danger = p.destructive;
    style
}

/// Lightweight tooltip using the same palette as the host chrome.
struct Tip {
    text: String,
    theme: Theme,
}
impl gpui::Render for Tip {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        tip_body(self.text.clone(), self.theme)
    }
}

/// A tooltip read on every frame, for a control whose click changes what
/// it says while the pointer stays on it.
struct LiveTip(std::rc::Rc<dyn Fn() -> (String, Theme)>);
impl gpui::Render for LiveTip {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        let (text, theme) = (self.0)();
        tip_body(text, theme)
    }
}

pub fn live_tooltip(
    read: impl Fn() -> (String, Theme) + 'static,
) -> impl Fn(&mut gpui::Window, &mut gpui::App) -> gpui::AnyView {
    use gpui::AppContext;
    let read: std::rc::Rc<dyn Fn() -> (String, Theme)> = std::rc::Rc::new(read);
    move |_, cx| cx.new(|_| LiveTip(read.clone())).into()
}

pub(crate) fn tip_body(text: String, theme: Theme) -> impl gpui::IntoElement {
    {
        use super::tokens;
        use gpui::{div, prelude::*, px};
        let p = theme.palette();
        div()
            .when(cfg!(test), |v| {
                let selector = format!("tooltip-{text}");
                v.debug_selector(move || selector.clone())
            })
            .px_2()
            .py_1()
            .rounded(px(tokens::RADIUS_SMALL * 1.5))
            // Long explanations wrap instead of running off the window.
            .max_w(px(320.))
            .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
            .bg(p.floating)
            .text_color(p.text)
            .shadow(tokens::floating_shadow(theme))
            .child(text)
    }
}
pub fn tooltip(
    text: String,
    theme: Theme,
) -> impl Fn(&mut gpui::Window, &mut gpui::App) -> gpui::AnyView {
    use gpui::AppContext;
    move |_, cx| {
        cx.new(|_| Tip {
            text: text.clone(),
            theme,
        })
        .into()
    }
}
