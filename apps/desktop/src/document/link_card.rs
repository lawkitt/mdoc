//! The card under a link: its address, with Open, Edit and Remove. Clicking
//! a link's words shows it, the caret in the words; Format › Link… opens it
//! with the address to type, for a link or the selected words (#1436).

use super::{DocumentView, ReadingView, SaveLink, text};
use crate::i18n::t;
use crate::ui::{self, MenuPanel, text_field::SearchInput};
use gpui::{
    AnyElement, Context, Entity, FocusHandle, Focusable, Window, anchored, deferred, div,
    prelude::*, px,
};
use mdoc_editor::{EditorEvent, Link};

pub(crate) struct LinkCard {
    /// The link it is about; none while the selection becomes one.
    link: Option<Link>,
    /// Where the card hangs, in the text.
    at: usize,
    /// The address being typed.
    field: Option<Entity<SearchInput>>,
    focus: FocusHandle,
}

impl DocumentView {
    /// A link's words were clicked: show its address.
    pub(crate) fn show_link(&mut self, link: Link, cx: &mut Context<Self>) {
        self.link_card = Some(LinkCard {
            at: link.text.start,
            link: Some(link),
            field: None,
            focus: cx.focus_handle(),
        });
        cx.notify();
    }

    /// Link…: the address of the link at the caret, or a new one for the
    /// selection.
    pub(crate) fn edit_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.reading_view() != ReadingView::Text
            || self.comparing_texts()
            || !self.can_copy_markdown()
        {
            return;
        }
        self.close_menus(window, cx);
        let editor = self.editor.read(cx);
        let link = editor.selected_link();
        if link.is_none() && !editor.can_link() {
            return;
        }
        let at = (link.as_ref()).map_or(editor.selection().start, |link| link.text.start);
        let address = link
            .as_ref()
            .map_or(String::new(), |link| spaced(&link.url));
        let field = cx.new(|cx| {
            let mut field = SearchInput::new(cx)
                .with_theme(self.theme.clone())
                .with_key_context("LinkAddress")
                .with_placeholder(text::LINK_ADDRESS);
            field.set_value(address, cx);
            field
        });
        window.focus(&field.read(cx).focus_handle(cx), cx);
        self.link_card = Some(LinkCard {
            link,
            at,
            field: Some(field),
            focus: cx.focus_handle(),
        });
        cx.notify();
    }

    /// Close the card, as any edit or caret move does; focus returns to the
    /// text when the card held it.
    pub(super) fn close_link(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(card) = self.link_card.take() else {
            return false;
        };
        if card.focus.contains_focused(window, cx) {
            window.focus(&self.editor.read(cx).focus_handle(cx), cx);
        }
        cx.notify();
        true
    }

    pub(super) fn save_link(&mut self, _: &SaveLink, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = &self.link_card else {
            return;
        };
        let Some(field) = &card.field else {
            return;
        };
        let (link, address) = (card.link.clone(), field.read(cx).value().trim().to_owned());
        self.close_link(window, cx);
        if link
            .as_ref()
            .is_some_and(|link| spaced(&link.url) == address)
        {
            return;
        }
        self.editor.update(cx, |editor, cx| match &link {
            Some(link) if address.is_empty() => editor.remove_link(link, cx),
            _ => editor.set_link(link.as_ref(), &address, cx),
        });
    }

    fn remove_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let link = self.link_card.as_ref().and_then(|card| card.link.clone());
        self.close_link(window, cx);
        if let Some(link) = link {
            self.editor
                .update(cx, |editor, cx| editor.remove_link(&link, cx));
        }
    }

    /// Follow a link of the text: a web or mail address outside, a file in a
    /// tab.
    pub(crate) fn open_link(&mut self, src: &str, cx: &mut Context<Self>) {
        if open_web_link(src, cx) {
        } else if let Some(path) = mdoc_store::document::local_path(src, &self.save_directory()) {
            cx.emit(crate::workspace::TabEvent::Tabs(
                crate::workspace::TabsEvent::Open(vec![path]),
            ));
        }
    }

    pub(super) fn link_event(
        &mut self,
        event: &EditorEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            EditorEvent::OpenLink(src) => self.open_link(src, cx),
            EditorEvent::Link(link) => self.show_link(link.clone(), cx),
            EditorEvent::EditLink => self.edit_link(window, cx),
            _ => {}
        }
    }

    /// The card, on the editor's own box, so it scrolls with its link.
    pub(super) fn link_card(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let card = self.link_card.as_ref()?;
        let editor = self.editor.read(cx);
        let Some(anchor) = editor.local_offset_bounds(card.at) else {
            window.request_animation_frame();
            return None;
        };
        let theme = self.theme.get();
        let action =
            |id: &'static str, label: &'static str| ui::link_button(id, t(label), theme, true);
        let remove =
            || action("link-remove", text::LINK_REMOVE).text_color(theme.palette().secondary);
        let bare = card.link.as_ref().is_some_and(Link::is_bare);
        let row = div().flex().items_center().gap_1();
        let row = match (&card.field, &card.link) {
            (Some(field), link) => row
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(px(ui::tokens::CONTROL_HEIGHT))
                        .px_2()
                        .flex()
                        .items_center()
                        .rounded(px(ui::tokens::RADIUS_CONTROL))
                        .bg(theme.pdf_style().placeholder_bg)
                        // The field's own ring shows only from the keyboard.
                        .border_1()
                        .border_color(if window.last_input_was_keyboard() {
                            gpui::transparent_black()
                        } else {
                            theme.focus_ring()
                        })
                        .child(field.clone()),
                )
                .child(
                    action(
                        "link-save",
                        if link.is_some() {
                            text::LINK_DONE
                        } else {
                            text::LINK_ADD
                        },
                    )
                    .on_click(
                        cx.listener(|this, _, window, cx| this.save_link(&SaveLink, window, cx)),
                    ),
                )
                .children((link.is_some() && !bare).then(|| {
                    remove()
                        .on_click(cx.listener(|this, _, window, cx| this.remove_link(window, cx)))
                })),
            (None, Some(link)) => {
                let url = link.url.clone();
                row.child(
                    div()
                        .id("link-address")
                        .tooltip(ui::style::tooltip(link.url.clone(), theme))
                        .flex_1()
                        .min_w_0()
                        .px_2()
                        .truncate()
                        .text_color(theme.palette().secondary)
                        .child(shown(&link.url)),
                )
                .child(action("link-open", text::LINK_OPEN).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.close_link(window, cx);
                        this.open_link(&url, cx);
                    },
                )))
                .child(
                    action("link-edit", text::LINK_EDIT)
                        .on_click(cx.listener(|this, _, window, cx| this.edit_link(window, cx))),
                )
                .children((!bare).then(|| {
                    remove()
                        .on_click(cx.listener(|this, _, window, cx| this.remove_link(window, cx)))
                }))
            }
            (None, None) => return None,
        };
        let panel = ui::panel("link-card", theme)
            .max_w(px(420.))
            .when(card.field.is_some(), |v| v.w(px(420.)))
            .p_1()
            .bg(theme.palette().floating)
            .rounded(px(ui::tokens::RADIUS_CARD))
            .border_color(theme.popup_border())
            .shadow(ui::tokens::frame_shadow(theme))
            .text_size(ui::tokens::text(ui::tokens::TEXT_BODY))
            .tab_group()
            .tab_stop(false)
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .menu_focus(&card.focus, "UiMenu", cx, |this, window, cx| {
                this.close_link(window, cx);
            })
            .menu_dismiss(cx, |this, _, window, cx| {
                this.close_link(window, cx);
            })
            .child(row);
        // Under the link, or over it where the window ends.
        let bottom = self.scroll.bounds().bottom();
        let room = self.pii.popup_layer.get().is_none_or(|(layer, scrolled)| {
            let origin = layer.y + (self.scroll.offset().y - scrolled.y);
            origin + anchor.bottom() + px(4. + 12. + ui::tokens::CONTROL_HEIGHT + 10.) <= bottom
        });
        let (corner, y) = if room {
            (gpui::Anchor::TopLeft, anchor.bottom() + px(4.))
        } else {
            (gpui::Anchor::BottomLeft, anchor.top() - px(4.))
        };
        Some(
            deferred(
                anchored()
                    .anchor(corner)
                    .position(gpui::point(anchor.left() - px(8.), y))
                    .position_mode(gpui::AnchoredPositionMode::Local)
                    .snap_to_window_with_margin(px(12.))
                    .child(ui::fade_in("menu-fade", div().child(panel), cx)),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }
}

/// Open a web or mail address outside the app. Whether `src` is one.
pub(crate) fn open_web_link(src: &str, cx: &gpui::App) -> bool {
    let web = ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| src.starts_with(scheme));
    if web {
        cx.open_url(src);
    }
    web
}

/// An address as people read one.
fn shown(url: &str) -> String {
    let url = ["https://", "http://", "mailto:"]
        .iter()
        .find_map(|scheme| url.strip_prefix(scheme))
        .unwrap_or(url);
    spaced(url.strip_suffix('/').unwrap_or(url))
}

/// An address with its spaces as typed; saving writes them back.
fn spaced(url: &str) -> String {
    url.replace("%20", " ")
}
