//! A standalone window wiring the editor's spell-check hooks to `mdoc-spell`,
//! without the app's background scheduling.
//!
//! Run with: `cargo run -p mdoc-editor --example demo`.
//!
//! Misspelled words get red squiggles, and right-clicking one offers
//! suggestions computed on a background thread. Type to watch the squiggles
//! update — the editor emits [`EditorEvent::Changed`] on each edit, and we
//! re-run the checker in response.

use gpui::{
    App, AppContext, Bounds, Context, Entity, Focusable, InteractiveElement, IntoElement,
    KeyBinding, ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled,
    Subscription, TaskExt, Window, WindowBounds, WindowOptions, actions, div, font, hsla, px, rgb,
    size,
};
use mdoc_editor::{Diagnostic, EditorEvent, EditorState, SyntaxStyle};
use mdoc_spell::{Exclusions, Options, Speller};

actions!(demo, [Quit]);

struct Demo {
    editor: Entity<EditorState>,
    /// Held so the change subscription keeps firing for the window's lifetime.
    _spell_sub: Subscription,
    /// Lets the seeded content (taller than the window) scroll.
    scroll: ScrollHandle,
}

impl Render for Demo {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(rgb(0x1e1e22))
            .text_color(rgb(0xe6e6e6))
            .text_size(px(16.))
            .child(
                div()
                    .id("demo-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .p(px(28.))
                    .child(
                        div()
                            .bg(rgb(0x111114))
                            .border_1()
                            .border_color(rgb(0x333338))
                            .rounded(px(8.))
                            .p(px(14.))
                            .child(self.editor.clone()),
                    ),
            )
    }
}

/// A dark-theme palette for the live-preview markdown styling.
fn demo_markdown_style() -> SyntaxStyle {
    SyntaxStyle {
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
        popover_text: 13.,
        popover_hover: hsla(0.58, 0.75, 0.66, 0.16), // soft accent tint
        popover_divider: hsla(0., 0., 1., 0.18),     // group divider
        popover_danger: gpui::rgb(0xE5484D).into(),  // destructive rows
        control: hsla(0., 0., 0.9, 1.),              // table "+ / −" pill
        on_control: hsla(0., 0., 0.1, 1.),           // its glyphs: the page
        mono: font("Menlo"),
    }
}

/// Run the spell checker over `text`, skipping non-prose Markdown, and turn
/// the misspellings into editor diagnostics. The app does this off the UI
/// thread; the demo keeps it simple.
fn diagnostics_for(text: &str) -> Vec<Diagnostic> {
    let structural = mdoc_editor::spell_exclusions(text);
    Speller::load(Options::default())
        .check(
            text,
            Exclusions {
                structural: &structural,
                entities: &[],
            },
        )
        .into_iter()
        .map(|range| Diagnostic { range })
        .collect()
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        mdoc_editor::bind_keys(cx);
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.on_action(|_: &Quit, cx: &mut App| cx.quit());

        let bounds = Bounds::centered(None, size(px(760.), px(520.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |window, cx| {
                let text = "# Spell-check demo\n\nThe checker flags mispelled wrds as you \
                            type; right-click one for suggestions.\n";
                let editor = cx.new(|cx| {
                    EditorState::new(window, cx)
                        .with_placeholder("Type here…")
                        .with_text(text)
                });
                window.focus(&editor.read(cx).focus_handle(cx), cx);

                // Lazy suggestion provider (consulted on right-click) + an
                // initial detection pass over the seeded text.
                editor.update(cx, |editor, cx| {
                    editor.on_suggest(|word, cx| {
                        let word = word.to_owned();
                        cx.background_executor()
                            .spawn(async move { Speller::load(Options::default()).suggest(&word) })
                    });
                    editor.set_markdown_style(demo_markdown_style(), cx);
                    editor.set_diagnostics(diagnostics_for(text), cx);
                });

                // Re-check on every edit.
                let editor_handle = editor.clone();
                cx.new(|cx| {
                    let _spell_sub = cx.subscribe(
                        &editor_handle,
                        |_demo: &mut Demo, editor, event: &EditorEvent, cx| {
                            if !matches!(event, EditorEvent::Changed) {
                                return;
                            }
                            let text = editor.read(cx).text().to_string();
                            let diagnostics = diagnostics_for(&text);
                            editor.update(cx, |editor, cx| editor.set_diagnostics(diagnostics, cx));
                        },
                    );
                    Demo {
                        editor,
                        _spell_sub,
                        scroll: ScrollHandle::new(),
                    }
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
