//! Settings › Detection's user-wide Always and Never lists,
//! edited by hand: add a typed wording, remove one. They are kept in the
//! Vault under the OS-held key, never in `settings.json`, so the window
//! loads and saves them; while the Vault is locked they wait too.
use super::{Event, Panel, text};
use crate::i18n::t;
use crate::{ui, ui::style::Theme, ui::text_field::SearchInput};
use gpui::{AnyElement, Context, Entity, Focusable, actions, div, prelude::*, px};
use mdoc_store::lists::{ListChanges, Lists};

actions!(model_settings, [AddUserListEntry]);

/// The lists and their two inputs.
pub struct UserListsUi {
    /// `None` until the window has read them, or while Projects are locked.
    lists: Option<Lists>,
    /// The lists as the window last read or saved them.
    saved: Lists,
    always: Entity<SearchInput>,
    never: Entity<SearchInput>,
}

impl UserListsUi {
    pub(super) fn new(theme: std::rc::Rc<std::cell::Cell<Theme>>, cx: &mut Context<Panel>) -> Self {
        let input = |label: &'static str, cx: &mut Context<Panel>| {
            cx.new(|cx| {
                SearchInput::new(cx)
                    .with_theme(theme.clone())
                    .with_key_context("SettingsInput")
                    .with_placeholder(label)
                    .with_label(label)
            })
        };
        Self {
            lists: None,
            saved: Lists::default(),
            always: input(text::ADD_ALWAYS_WORDING, cx),
            never: input(text::ADD_NEVER_WORDING, cx),
        }
    }
}

impl Panel {
    /// The user-wide lists scans use; empty while not read.
    pub fn user_lists(&self) -> &Lists {
        static EMPTY: Lists = Lists {
            always: Vec::new(),
            never: Vec::new(),
        };
        self.user_lists.lists.as_ref().unwrap_or(&EMPTY)
    }
    /// The window read or saved the lists (`None`: Projects are locked).
    pub fn set_user_lists(&mut self, lists: Option<Lists>, cx: &mut Context<Self>) {
        self.user_lists.saved = lists.clone().unwrap_or_default();
        self.user_lists.lists = lists;
        cx.notify();
    }
    /// What the user changed since the lists were last read or saved: a save
    /// that failed leaves its changes for the next one.
    pub fn user_list_changes(&self) -> ListChanges {
        (self.user_lists.lists.as_ref())
            .map(|lists| ListChanges::between(&self.user_lists.saved, lists))
            .unwrap_or_default()
    }
    fn change_user_lists(
        &mut self,
        change: impl FnOnce(&mut Lists) -> bool,
        cx: &mut Context<Self>,
    ) {
        let Some(lists) = self.user_lists.lists.as_mut() else {
            return;
        };
        if change(lists) {
            cx.emit(Event::UserListsChanged);
            cx.notify();
        }
    }
    /// Add the typed wording to Always (in the category a manual mark of it
    /// would guess) or Never.
    pub(crate) fn add_user_list_entry(&mut self, always: bool, cx: &mut Context<Self>) {
        let input = if always {
            self.user_lists.always.clone()
        } else {
            self.user_lists.never.clone()
        };
        let wording = input.read(cx).value().trim().to_string();
        if wording.is_empty() {
            return;
        }
        self.change_user_lists(
            |lists| {
                if always {
                    let category = mdoc_detect::guess_category(&wording, 0..wording.len());
                    lists.add_always(&wording, category)
                } else {
                    lists.add_never(&wording)
                }
            },
            cx,
        );
        input.update(cx, |input, cx| input.reset(cx));
    }
    pub(crate) fn remove_user_list_entry(
        &mut self,
        always: bool,
        wording: &str,
        cx: &mut Context<Self>,
    ) {
        self.change_user_lists(
            |lists| {
                if always {
                    lists.remove_always(wording)
                } else {
                    lists.remove_never(wording)
                }
            },
            cx,
        );
    }
    /// Type `wording` into a list's input, for tests and renders.
    #[cfg(any(
        test,
        all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        )
    ))]
    pub(crate) fn type_user_list_entry(
        &mut self,
        always: bool,
        wording: &str,
        cx: &mut Context<Self>,
    ) {
        let input = if always {
            &self.user_lists.always
        } else {
            &self.user_lists.never
        };
        input.update(cx, |input, cx| input.set_value(wording.into(), cx));
    }

    pub(super) fn user_lists_section(&self, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let p = theme.pdf_style();
        let section = div()
            .id("settings-user-lists")
            .flex()
            .flex_col()
            .gap_2()
            .py_3()
            .border_b_1()
            .border_color(p.border)
            .child(
                div()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
                    .child(t(text::ALWAYS_AND_NEVER)),
            )
            .child(
                div()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                    .text_color(p.header_muted)
                    .child(t(text::LISTS_DESCRIPTION)),
            );
        let Some(lists) = &self.user_lists.lists else {
            return section
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .flex_1()
                                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                                .text_color(p.header_muted)
                                .child(t(text::LISTS_LOCKED)),
                        )
                        .child(
                            self.scrolled_quiet("user-lists-unlock", text::UNLOCK, theme, true, cx)
                                .when(cfg!(test), |v| {
                                    v.debug_selector(|| "user-lists-unlock".into())
                                })
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::UnlockLists))),
                        ),
                )
                .into_any_element();
        };
        let rows = |always: bool,
                    entries: Vec<(String, Option<&'static str>)>,
                    cx: &mut Context<Self>| {
            let list = if always { "always" } else { "never" };
            let input = if always {
                self.user_lists.always.clone()
            } else {
                self.user_lists.never.clone()
            };
            let mut column = div().flex().flex_col().gap_1().child(
                div()
                    .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(if always {
                        t(text::ALWAYS_REPLACE)
                    } else {
                        t(text::NEVER_REPLACE)
                    }),
            );
            if entries.is_empty() {
                column = column.child(
                    div()
                        .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_SMALL))
                        .text_color(p.header_muted)
                        .child(if always {
                            t(text::NO_WORDINGS)
                        } else {
                            t(text::NO_NEVER_WORDINGS)
                        }),
                );
            }
            for (index, (wording, category)) in entries.into_iter().enumerate() {
                let id = format!("user-{list}-remove-{index}");
                let remove = wording.clone();
                column = column.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_BODY))
                                .truncate()
                                .child(wording.clone()),
                        )
                        .children(category.map(|label| {
                            div()
                                .text_size(crate::ui::tokens::text(crate::ui::tokens::TEXT_CAPTION))
                                .text_color(p.header_muted)
                                .child(label)
                        }))
                        .child(
                            self.scrolled_quiet(
                                gpui::SharedString::from(id.clone()),
                                text::REMOVE,
                                theme,
                                true,
                                cx,
                            )
                            .aria_label(text::remove_wording(&wording))
                            .when(cfg!(test), move |v| v.debug_selector(move || id.clone()))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.remove_user_list_entry(always, &remove, cx)
                                },
                            )),
                        ),
                );
            }
            let add_id = format!("user-{list}-add");
            column
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .key_context("UserListInput")
                        .on_action(cx.listener(move |this, _: &AddUserListEntry, _, cx| {
                            this.add_user_list_entry(always, cx);
                            cx.stop_propagation();
                        }))
                        .child(ui::reveal_focus(
                            div()
                                .flex_1()
                                .border_1()
                                .rounded(px(crate::ui::tokens::RADIUS_ROW))
                                .border_color(p.border)
                                .bg(p.bg)
                                .px_2()
                                .py_1()
                                .child(input.clone()),
                            input.read(cx).focus_handle(cx),
                            self.scroll.clone(),
                        ))
                        .child(
                            self.scrolled_quiet(
                                gpui::SharedString::from(add_id.clone()),
                                text::ADD,
                                theme,
                                true,
                                cx,
                            )
                            .aria_label(if always {
                                t(text::ADD_TO_ALWAYS)
                            } else {
                                t(text::ADD_TO_NEVER)
                            })
                            .when(cfg!(test), move |v| {
                                v.debug_selector(move || add_id.clone())
                            })
                            .on_click(cx.listener(
                                move |this, _, _, cx| this.add_user_list_entry(always, cx),
                            )),
                        ),
                )
                .into_any_element()
        };
        let always = lists
            .always
            .iter()
            .map(|e| (e.wording.clone(), Some(t(e.category().label()))))
            .collect();
        let never = lists.never.iter().map(|w| (w.clone(), None)).collect();
        let always = rows(true, always, cx);
        let never = rows(false, never, cx);
        section
            .child(div().pt_1().child(always))
            .child(div().pt_2().child(never))
            .into_any_element()
    }
}
