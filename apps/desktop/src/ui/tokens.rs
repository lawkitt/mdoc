//! The redesign's tokens (#1422, #1357 decisions 3, 17, 18, 32 and 36):
//! neutral greys in light and dark pairs, one radius the others derive
//! from, control heights, type sizes, the floating surface's shadow, the
//! seven colour families of the twelve categories, and the five colours
//! that are not on names. Every pair a screen draws is in the contrast
//! tests below.
use gpui::{BoxShadow, Hsla, Rgba, point, px, rgb};

use super::style::Theme;

/// The one radius the others derive from.
pub const RADIUS: f32 = 12.;
/// Buttons, fields and menus.
pub const RADIUS_CONTROL: f32 = RADIUS - 2.;
/// Rows in lists, menus and the sidebar.
pub const RADIUS_ROW: f32 = RADIUS - 4.;
/// Cards, dialogs and floating panels.
pub const RADIUS_CARD: f32 = RADIUS + 4.;
/// Chips, badges, checkboxes and other small marks.
pub const RADIUS_SMALL: f32 = RADIUS / 3.;

/// A button, field or segmented control.
pub const CONTROL_HEIGHT: f32 = 30.;
/// A row in a menu.
pub const MENU_ROW_HEIGHT: f32 = 28.;
/// A row in the sidebar.
pub const SIDEBAR_ROW_HEIGHT: f32 = 30.;
/// An icon button in a header or a toolbar.
pub const TOOL_HEIGHT: f32 = 28.;
/// A badge or a toggle chip's height.
pub const BADGE_HEIGHT: f32 = 20.;
/// A checkbox's side.
pub const CHECKBOX: f32 = 16.;
/// A switch: its track, and the thumb that travels inside it.
pub const SWITCH_WIDTH: f32 = 32.;
pub const SWITCH_HEIGHT: f32 = 18.;
pub const SWITCH_THUMB: f32 = 12.;
/// A glyph in a control, the small one beside a caption, and the large
/// one that leads an empty card.
pub const ICON: f32 = 16.;
pub const ICON_SMALL: f32 = 12.;
pub const ICON_LARGE: f32 = 24.;
/// A colour dot: a category's, a Project's; and the smaller one that
/// marks a waiting update or notice.
pub const DOT: f32 = 8.;
pub const NOTICE_DOT: f32 = 6.;
/// The collapsed rail's icon buttons, and the small add button beside a
/// section label.
pub const RAIL_BUTTON: f32 = 32.;
pub const ROW_BUTTON: f32 = 22.;
/// A small labelled button in a row (shelf Copy, companion steps): tall
/// enough to hit on Windows, lower than a control.
pub const SMALL_BUTTON: f32 = 26.;
/// A rule between groups, and a progress bar's track.
pub const RULE: f32 = 1.;
pub const PROGRESS_HEIGHT: f32 = 3.;
/// Widths: a menu (Quiet.md's small one), an empty pane's card, a dialog,
/// and a Windows or Linux caption button.
pub const MENU_WIDTH: f32 = 224.;
pub const CARD_WIDTH: f32 = 440.;
pub const DIALOG_WIDTH: f32 = 448.;

/// How long a menu, toast or toggle takes to fade in (decision 16).
pub const FADE: std::time::Duration = std::time::Duration::from_millis(150);
/// The most frames a second any motion draws.
pub const MOTION_FPS: f32 = 30.;
pub const CAPTION_BUTTON_WIDTH: f32 = 40.;
/// The notices popover, and the height a crash report scrolls in.
pub const NOTICES_WIDTH: f32 = 400.;
pub const REPORT_HEIGHT: f32 = 220.;
/// A toast's widest.
pub const TOAST_WIDTH: f32 = 520.;
/// A key hint's edge: mid-grey, faint, so it reads on any button it sits
/// in, filled or not.
pub const HINT_EDGE: Hsla = Hsla {
    h: 0.,
    s: 0.,
    l: 0.5,
    a: 0.45,
};
/// A control that cannot be used now: all of it at this opacity.
pub const DISABLED_OPACITY: f32 = 0.5;

// Interface text at the default interface size (#1879: 13–14 px, with
// document text and zoom kept apart). Small and Large move the whole scale
// by -1 and +2 px (decision 18: body 12, 13, 15); the setting is #1430's.

/// A count inside a badge.
pub const TEXT_BADGE: f32 = 10.;
pub const TEXT_CAPTION: f32 = 11.;
pub const TEXT_SMALL: f32 = 12.;
pub const TEXT_BODY: f32 = 13.;
/// A line that leads a card or an empty state.
pub const TEXT_LEAD: f32 = 14.;
pub const TEXT_TITLE: f32 = 16.;
/// A document's text at 100% (#1879).
pub const TEXT_DOCUMENT: f32 = 16.;
pub const TEXT_HEADING: f32 = 18.;
pub const TEXT_DISPLAY: f32 = 26.;

/// The interface size every window draws at (#1357 decision 18): body
/// text 12, 13 or 15. Read while drawing, so a change shows at the next
/// frame; document text keeps its own zoom.
static INTERFACE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);

/// Whether it changed.
pub fn set_interface_size(size: mdoc_store::settings::InterfaceSize) -> bool {
    use mdoc_store::settings::InterfaceSize::*;
    let index = match size {
        Small => 0,
        Default => 1,
        Large => 2,
    };
    INTERFACE.swap(index, std::sync::atomic::Ordering::Relaxed) != index
}

/// One of the `TEXT_*` sizes at the interface size.
pub fn text(size: f32) -> gpui::Pixels {
    let body = [12., TEXT_BODY, 15.][INTERFACE.load(std::sync::atomic::Ordering::Relaxed) as usize];
    px((size * body / TEXT_BODY).round())
}

/// The greys and the colours that are not on names, for one theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// The window and the sidebar.
    pub ground: Hsla,
    /// The reading page and the content card.
    pub page: Hsla,
    /// Menus, popovers, cards and dialogs that float over the page.
    pub floating: Hsla,
    pub text: Hsla,
    pub secondary: Hsla,
    /// Edges and dividers.
    pub hairline: Hsla,
    /// A row or control under the pointer, and a selected one, as tints
    /// over whatever surface they sit on.
    pub hover: Hsla,
    pub selected: Hsla,
    /// The primary button, and the text on it.
    pub primary: Hsla,
    pub on_primary: Hsla,
    /// Continuing Project access for AI apps.
    pub sharing: Hsla,
    /// A replaced name.
    pub replaced: Hsla,
    /// A find match, and the current one.
    pub find: Hsla,
    pub find_current: Hsla,
    /// The wavy line under a misspelling.
    pub spelling: Hsla,
    /// Needs review: the amber badge and the text on it.
    pub review: Hsla,
    pub on_review: Hsla,
    /// A destructive action's text.
    pub destructive: Hsla,
    /// The keyboard focus ring: neutral, never an accent.
    pub focus_ring: Hsla,
    /// The floating surface's soft drop.
    pub shadow: Hsla,
}

const LIGHT: Palette = Palette {
    ground: grey(0xeff0f1),
    page: grey(0xffffff),
    floating: grey(0xffffff),
    text: grey(0x1f2225),
    secondary: grey(0x5c5e62),
    hairline: tint(0., 0.10),
    hover: tint(0., 0.045),
    selected: tint(0., 0.075),
    primary: grey(0x171717),
    on_primary: grey(0xffffff),
    sharing: grey(0x006b66),
    replaced: grey(0x1d4ed8),
    find: Hsla {
        h: 0.09,
        s: 0.95,
        l: 0.5,
        a: 0.35,
    },
    find_current: Hsla {
        h: 0.09,
        s: 0.95,
        l: 0.5,
        a: 0.6,
    },
    spelling: grey(0xd92d20),
    review: grey(0xb45309),
    on_review: grey(0xffffff),
    destructive: grey(0xb42318),
    focus_ring: grey(0x5c5e62),
    shadow: tint(0., 0.12),
};

const DARK: Palette = Palette {
    ground: grey(0x131313),
    page: grey(0x1c1c1c),
    floating: grey(0x262626),
    text: grey(0xfafafa),
    secondary: grey(0xa6a6a6),
    hairline: tint(1., 0.12),
    hover: tint(1., 0.06),
    selected: tint(1., 0.10),
    primary: grey(0xe8e8e8),
    on_primary: grey(0x171717),
    sharing: grey(0x66ddcf),
    replaced: grey(0x93b8ff),
    find: Hsla {
        h: 0.09,
        s: 0.95,
        l: 0.5,
        a: 0.4,
    },
    find_current: Hsla {
        h: 0.09,
        s: 0.95,
        l: 0.5,
        a: 0.55,
    },
    spelling: grey(0xff6b61),
    review: grey(0xf0b429),
    on_review: grey(0x1c1c1c),
    destructive: grey(0xff8a80),
    focus_ring: grey(0xa6a6a6),
    shadow: tint(0., 0.45),
};

pub fn palette(theme: Theme) -> Palette {
    match theme {
        Theme::Light => LIGHT,
        Theme::Dark => DARK,
    }
}

impl Palette {
    /// A destructive button's fill: its red, faint.
    pub fn destructive_soft(self) -> Hsla {
        let dark = self.ground.l < 0.5;
        Hsla {
            a: if dark { 0.1 } else { 0.08 },
            ..self.destructive
        }
    }

    /// A tint laid over `surface`, as one opaque colour: for the places
    /// that need a solid fill (a selected sidebar row, a tooltip).
    pub fn over(self, surface: Hsla, tint: Hsla) -> Hsla {
        blend(surface, tint)
    }
}

/// A card at rest in a page: the hairline ring and a 1–2 px drop, as
/// Quiet.md's frame edge.
pub fn frame_shadow(theme: Theme) -> Vec<BoxShadow> {
    let p = palette(theme);
    vec![
        BoxShadow {
            color: p.hairline,
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(0.5),
            inset: false,
        },
        BoxShadow {
            color: Hsla {
                a: p.shadow.a / 3.,
                ..p.shadow
            },
            offset: point(px(0.), px(1.)),
            blur_radius: px(2.),
            spread_radius: px(0.),
            inset: false,
        },
    ]
}

/// The floating surface's shadow: a half-point ring and a soft drop,
/// instead of a border and a hard shadow.
pub fn floating_shadow(theme: Theme) -> Vec<BoxShadow> {
    let p = palette(theme);
    vec![
        BoxShadow {
            color: p.hairline,
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(0.5),
            inset: false,
        },
        BoxShadow {
            color: p.shadow,
            offset: point(px(0.), px(8.)),
            blur_radius: px(24.),
            spread_radius: px(0.),
            inset: false,
        },
    ]
}

/// Twelve categories share seven colour families, so each stays distinct
/// in both themes (decision 32).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Person,
    Organization,
    /// E-mail, web address and phone.
    Contact,
    Address,
    Date,
    /// Case number, identity, tax and bank.
    Identifier,
    Other,
}

impl Family {
    #[cfg(any(
        test,
        all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        )
    ))]
    pub const ALL: [Family; 7] = [
        Family::Person,
        Family::Organization,
        Family::Contact,
        Family::Address,
        Family::Date,
        Family::Identifier,
        Family::Other,
    ];

    pub fn of(category: mdoc_pii::Category) -> Family {
        use mdoc_pii::Category::*;
        match category {
            Person => Family::Person,
            Organization => Family::Organization,
            Email | Url | Phone => Family::Contact,
            Address => Family::Address,
            Date => Family::Date,
            CaseNumber | Identity | Tax | Bank => Family::Identifier,
            Other => Family::Other,
        }
    }

    /// The family's colour: a found name's underline and its dot. Text in
    /// it reads at 4.5:1 on the page, the floating surface and the ground,
    /// and no two families differ by hue alone (the tests below).
    pub fn color(self, theme: Theme) -> Hsla {
        let hex = match (theme, self) {
            (Theme::Light, Family::Person) => 0x452b19,
            (Theme::Light, Family::Organization) => 0x194c45,
            (Theme::Light, Family::Contact) => 0x2b5c32,
            (Theme::Light, Family::Address) => 0x62510d,
            (Theme::Light, Family::Date) => 0x532176,
            (Theme::Light, Family::Identifier) => 0x421b30,
            (Theme::Light, Family::Other) => 0x5f5f5f,
            (Theme::Dark, Family::Person) => 0xe5cdbd,
            (Theme::Dark, Family::Organization) => 0xb5f4eb,
            (Theme::Dark, Family::Contact) => 0x97f0a3,
            (Theme::Dark, Family::Address) => 0xe1cd7f,
            (Theme::Dark, Family::Date) => 0xdabfee,
            (Theme::Dark, Family::Identifier) => 0xeab0cf,
            (Theme::Dark, Family::Other) => 0xa8a8a8,
        };
        rgb(hex).into()
    }
}

/// The frosted sidebar on macOS (#1357 decision 19, measured in #1419):
/// the window ground is `tint` over the blur of the desktop, and what sits
/// on it draws in these colours, chosen for the worst case, the blur of a
/// pure black and of a pure white desktop.
#[derive(Clone, Copy, Debug)]
pub struct Frost {
    pub tint: Hsla,
    pub text: Hsla,
    /// Secondary text, section labels and row icons.
    pub secondary: Hsla,
    pub destructive: Hsla,
    /// The review mark on a row (an icon, 3:1).
    pub review: Hsla,
    /// Row states, as tints over the ground.
    pub hover: Hsla,
    pub selected: Hsla,
}

/// How much of the tint covers the blur: more glass fails the worst case.
pub const FROST_COVER: f32 = 0.88;

pub fn frost(theme: Theme) -> Frost {
    let cover = |c: Hsla| Hsla {
        a: FROST_COVER,
        ..c
    };
    match theme {
        Theme::Light => Frost {
            tint: cover(grey(0xf8f8f6)),
            text: grey(0x1a1a1f),
            secondary: grey(0x4a4a52),
            destructive: grey(0x8f1d25),
            review: grey(0x6b4a00),
            hover: tint(0., 0.04),
            selected: tint(0., 0.06),
        },
        Theme::Dark => Frost {
            tint: cover(grey(0x111113)),
            text: grey(0xececee),
            secondary: grey(0xc0c0c8),
            destructive: gpui::hsla(4. / 360., 0.9, 0.75, 1.),
            review: gpui::hsla(43. / 360., 0.75, 0.55, 1.),
            hover: tint(1., 0.04),
            selected: tint(1., 0.06),
        },
    }
}

const fn grey(hex: u32) -> Hsla {
    // `rgb` is not const: an opaque sRGB colour as HSL.
    let r = ((hex >> 16) & 0xff) as f32 / 255.;
    let g = ((hex >> 8) & 0xff) as f32 / 255.;
    let b = (hex & 0xff) as f32 / 255.;
    let max = if r > g {
        if r > b { r } else { b }
    } else if g > b {
        g
    } else {
        b
    };
    let min = if r < g {
        if r < b { r } else { b }
    } else if g < b {
        g
    } else {
        b
    };
    let l = (max + min) / 2.;
    let d = max - min;
    if d == 0. {
        return Hsla {
            h: 0.,
            s: 0.,
            l,
            a: 1.,
        };
    }
    let s = if l > 0.5 {
        d / (2. - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == r {
        ((g - b) / d + if g < b { 6. } else { 0. }) / 6.
    } else if max == g {
        ((b - r) / d + 2.) / 6.
    } else {
        ((r - g) / d + 4.) / 6.
    };
    Hsla { h, s, l, a: 1. }
}

/// White (`l` 1) or black (`l` 0) at `a`.
const fn tint(l: f32, a: f32) -> Hsla {
    Hsla { h: 0., s: 0., l, a }
}

fn blend(under: Hsla, over: Hsla) -> Hsla {
    let (u, o): (Rgba, Rgba) = (under.into(), over.into());
    let a = o.a;
    let mix = |x: f32, y: f32| y * a + x * (1. - a);
    Rgba {
        r: mix(u.r, o.r),
        g: mix(u.g, o.g),
        b: mix(u.b, o.b),
        a: 1.,
    }
    .into()
}

#[cfg(test)]
mod contrast_tests {
    //! Every pair a screen draws, in both themes: text 4.5:1, marks and
    //! the focus ring 3:1 (WCAG 2.2, 1.4.3 and 1.4.11); and the category
    //! families apart under protanopia and deuteranopia, not by hue alone.
    use super::*;

    fn linear(c: f32) -> f32 {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    fn luminance(c: Hsla) -> f32 {
        let c: Rgba = c.into();
        0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
    }
    fn ratio(fg: Hsla, bg: Hsla) -> f32 {
        let fg = if fg.a < 1. { blend(bg, fg) } else { fg };
        let (a, b) = (luminance(fg), luminance(bg));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    fn surfaces(p: Palette) -> Vec<(&'static str, Hsla)> {
        let mut out = vec![];
        for (name, base) in [
            ("ground", p.ground),
            ("page", p.page),
            ("floating", p.floating),
        ] {
            out.push((name, base));
            out.push((name, blend(base, p.hover)));
            out.push((name, blend(base, p.selected)));
        }
        out
    }

    #[test]
    fn every_pair_meets_its_contrast() {
        for theme in [Theme::Light, Theme::Dark] {
            let p = palette(theme);
            let mut failures = vec![];
            let mut check = |what: &str, fg: Hsla, bg: Hsla, need: f32| {
                let got = ratio(fg, bg);
                if got < need {
                    failures.push(format!("{theme:?} {what}: {got:.2} < {need}"));
                }
            };
            for (surface, bg) in surfaces(p) {
                check(&format!("text on {surface}"), p.text, bg, 4.5);
                check(&format!("secondary on {surface}"), p.secondary, bg, 4.5);
                check(&format!("destructive on {surface}"), p.destructive, bg, 4.5);
                check(&format!("sharing on {surface}"), p.sharing, bg, 4.5);
                check(&format!("focus ring on {surface}"), p.focus_ring, bg, 3.);
                for family in Family::ALL {
                    check(
                        &format!("{family:?} on {surface}"),
                        family.color(theme),
                        bg,
                        4.5,
                    );
                }
            }
            for bg in [p.page, p.floating] {
                check("replaced on its surface", p.replaced, bg, 4.5);
            }
            for bg in [p.page, p.floating] {
                let soft = blend(bg, p.destructive_soft());
                check("destructive on its soft fill", p.destructive, soft, 4.5);
                let hovered = blend(soft, p.destructive_soft());
                check(
                    "destructive on its hovered fill",
                    p.destructive,
                    hovered,
                    4.5,
                );
                // An off switch and an empty checkbox: their edge and thumb.
                let track = blend(bg, p.selected);
                check("an off switch's edge", p.focus_ring, track, 3.);
                check("an empty checkbox's edge", p.focus_ring, bg, 3.);
            }
            check("on primary", p.on_primary, p.primary, 4.5);
            check("primary on page", p.primary, p.page, 3.);
            check("on review", p.on_review, p.review, 4.5);
            check("review on page", p.review, p.page, 4.5);
            check("spelling on page", p.spelling, p.page, 3.);
            check("text on a find match", p.text, blend(p.page, p.find), 4.5);
            check(
                "text on the current match",
                p.text,
                blend(p.page, p.find_current),
                4.5,
            );
            assert!(failures.is_empty(), "{failures:#?}");
        }
    }

    // Machado, Oliveira and Fernandes (2009), severity 1.
    const PROTAN: [[f32; 3]; 3] = [
        [0.152286, 1.052583, -0.204868],
        [0.114503, 0.786281, 0.099216],
        [-0.003882, -0.048116, 1.051998],
    ];
    const DEUTAN: [[f32; 3]; 3] = [
        [0.367322, 0.860646, -0.227968],
        [0.280085, 0.672501, 0.047413],
        [-0.011820, 0.042940, 0.968881],
    ];

    fn lab(rgb: [f32; 3]) -> [f32; 3] {
        let [r, g, b] = rgb;
        let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047;
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883;
        let f = |t: f32| {
            if t > 0.008856 {
                t.cbrt()
            } else {
                7.787 * t + 16. / 116.
            }
        };
        let (fx, fy, fz) = (f(x), f(y), f(z));
        [116. * fy - 16., 500. * (fx - fy), 200. * (fy - fz)]
    }
    fn linear_rgb(c: Hsla) -> [f32; 3] {
        let c: Rgba = c.into();
        [linear(c.r), linear(c.g), linear(c.b)]
    }
    fn seen(c: Hsla, m: Option<&[[f32; 3]; 3]>) -> [f32; 3] {
        let l = linear_rgb(c);
        let l = match m {
            None => l,
            Some(m) => std::array::from_fn(|i| {
                (m[i][0] * l[0] + m[i][1] * l[1] + m[i][2] * l[2]).clamp(0., 1.)
            }),
        };
        lab(l)
    }
    fn delta_e(a: [f32; 3], b: [f32; 3]) -> f32 {
        a.iter()
            .zip(b)
            .map(|(x, y)| (x - y).powi(2))
            .sum::<f32>()
            .sqrt()
    }

    /// Two families never differ by hue alone: under protanopia and
    /// deuteranopia, where most hue differences collapse, each pair stays
    /// at least ΔE 10 apart (CIE 1976), as it does in full colour.
    /// The frosted sidebar over the blur of a pure black and a pure white
    /// desktop. Every desktop's blur lies between the two per channel, so a
    /// colour on the same side of the ground for both passes for all.
    #[test]
    fn the_frosted_sidebar_meets_its_contrast_over_any_desktop() {
        let mut failed = Vec::new();
        for theme in [Theme::Light, Theme::Dark] {
            let (f, p) = (frost(theme), palette(theme));
            let rows = vec![
                ("text", f.text, 4.5),
                ("secondary", f.secondary, 4.5),
                ("destructive", f.destructive, 4.5),
                ("review", f.review, 3.),
                ("sharing mark", p.sharing, 3.),
                ("header sharing label", p.sharing, 4.5),
                // Headers sit on the bare ground while the sidebar is
                // collapsed.
                ("header", p.text, 4.5),
                ("header secondary", p.secondary, 4.5),
            ];
            let mut side = std::collections::HashMap::new();
            for (desktop, l) in [("black", 0.), ("white", 1.)] {
                let ground = blend(tint(l, 1.), f.tint);
                for (state, under) in [
                    ("ground", ground),
                    ("hover", blend(ground, f.hover)),
                    ("selected", blend(ground, f.selected)),
                ] {
                    for &(name, colour, minimum) in &rows {
                        if name.starts_with("header") && state != "ground" {
                            continue;
                        }
                        let r = ratio(colour, under);
                        if r < minimum {
                            failed.push(format!(
                                "{theme:?} {name} on {state} over {desktop}: {r:.2}"
                            ));
                        }
                        let lighter = luminance(colour) > luminance(under);
                        if *side.entry((name, state)).or_insert(lighter) != lighter {
                            failed.push(format!("{theme:?} {name} on {state} crosses the ground"));
                        }
                    }
                }
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    #[test]
    fn category_families_stay_apart_without_hue() {
        for theme in [Theme::Light, Theme::Dark] {
            for (i, a) in Family::ALL.iter().enumerate() {
                for b in &Family::ALL[i + 1..] {
                    for (vision, m) in [
                        ("full", None),
                        ("protan", Some(&PROTAN)),
                        ("deutan", Some(&DEUTAN)),
                    ] {
                        let d = delta_e(seen(a.color(theme), m), seen(b.color(theme), m));
                        assert!(d >= 10., "{theme:?} {a:?}/{b:?} {vision}: ΔE {d:.1}");
                    }
                }
            }
        }
    }
}
