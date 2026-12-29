//! Scan settings: what the next scans of the Project's documents look for,
//! in a sheet over its page. The categories, and the phrases that scans skip
//! or always suggest, from Settings.
use crate::i18n::t;
use crate::ui::{self, tokens};
use crate::workspace::Workspace;
use crate::workspace::projects::text;
use gpui::{
    AnyElement, Context, Entity, FocusHandle, ScrollHandle, SharedString, Window, div, prelude::*,
    px,
};
use mdoc_pii::Category;
use mdoc_session::projects::ProjectChange;
use mdoc_store::lists::Lists;
use mdoc_vault::Project;
use std::collections::HashSet;

/// The sheet while it is open.
pub(super) struct ScanSettings {
    group: FocusHandle,
    first: FocusHandle,
    done: FocusHandle,
    /// Where focus goes back; none is the page's title.
    back: Option<FocusHandle>,
    pub(super) scroll: ScrollHandle,
    /// What takes the last change back.
    undo: Option<ProjectChange>,
}

/// The phrases that scans skip, and those they always suggest with their
/// category.
fn phrases(user: &Lists) -> [Vec<(String, Option<Category>)>; 2] {
    let skipped = user.never.iter().map(|words| (words.clone(), None));
    let always = (user.always.iter()).map(|one| (one.wording.clone(), Some(one.category())));
    let mut both = [skipped.collect::<Vec<_>>(), always.collect()];
    for list in &mut both {
        list.sort_by_cached_key(|(words, _)| words.to_lowercase());
    }
    both
}

/// The categories that scans can be told to skip.
fn categories() -> impl Iterator<Item = Category> {
    (Category::ALL.into_iter()).filter(|category| *category != Category::Other)
}

/// How many of them are off.
pub(super) fn off(project: &Project) -> usize {
    let skipped: HashSet<Category> = project.skipped();
    categories().filter(|one| skipped.contains(one)).count()
}

/// What takes `change` back.
fn undone(change: &ProjectChange) -> Option<ProjectChange> {
    match change.clone() {
        ProjectChange::Skip { tokens, skipped } => Some(ProjectChange::Skip {
            tokens,
            skipped: !skipped,
        }),
        ProjectChange::Name(_) | ProjectChange::DismissHint(..) => None,
    }
}

impl Workspace {
    pub(in crate::workspace) fn scan_settings_open(&self) -> bool {
        (self.project_ui.page.as_ref()).is_some_and(|page| page.scan_settings.is_some())
    }

    /// Opens the sheet over the page; focus is on its first category, and
    /// afterwards on `back`.
    pub(in crate::workspace) fn open_scan_settings(
        &mut self,
        back: Option<FocusHandle>,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.project_ui.page.as_mut() else {
            return;
        };
        if page.scan_settings.is_none() {
            let focus = || cx.focus_handle().tab_index(0).tab_stop(true);
            let first = focus();
            let person = format!("scan-category-{}", Category::Person.token());
            page.controls.borrow_mut().insert(person, first.clone());
            page.scan_settings = Some(ScanSettings {
                group: cx.focus_handle(),
                first,
                done: focus(),
                back,
                scroll: ScrollHandle::new(),
                undo: None,
            });
        }
        cx.notify();
    }

    fn close_scan_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.project_ui.page.as_mut() else {
            return;
        };
        if let Some(sheet) = page.scan_settings.take() {
            window.focus(&sheet.back.unwrap_or(page.title_focus.clone()), cx);
        }
        cx.notify();
    }

    fn change_scans(&mut self, change: ProjectChange, cx: &mut Context<Self>) {
        let Some(id) = self.project_ui.page.as_ref().map(|page| page.id.clone()) else {
            return;
        };
        if self.change_scan_settings(&id, change.clone(), cx)
            && let Some(sheet) =
                (self.project_ui.page.as_mut()).and_then(|page| page.scan_settings.as_mut())
        {
            sheet.undo = undone(&change);
        }
    }

    /// Project `id`'s settings are others than the last change here left.
    pub(in crate::workspace) fn forget_scan_undo(&mut self, id: &str) {
        if let Some(page) = (self.project_ui.page.as_mut()).filter(|page| page.id == id)
            && let Some(sheet) = page.scan_settings.as_mut()
        {
            sheet.undo = None;
        }
    }

    fn undo_scan_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.project_ui.page.as_mut() else {
            return;
        };
        let id = page.id.clone();
        let Some((change, done)) = (page.scan_settings.as_mut())
            .and_then(|sheet| Some((sheet.undo.take()?, sheet.done.clone())))
        else {
            return;
        };
        self.change_scan_settings(&id, change, cx);
        // Undo can't be pressed any more.
        window.focus(&done, cx);
        cx.notify();
    }

    pub(in crate::workspace) fn scan_settings_view(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let page = self.project_ui.page.as_ref()?;
        let sheet = page.scan_settings.as_ref()?;
        let project = self.projects.project(&page.id)?;
        // The sheet keeps focus while it is the top dialog, also when the
        // control that had it went away.
        if !self.keychain.explainer
            && !window.has_active_prompt()
            && !sheet.group.contains_focused(window, cx)
        {
            window.focus(&sheet.first, cx);
        }
        let theme = self.window.theme.get();
        let p = theme.pdf_style();
        let [skipped, always] = phrases(self.settings.read(cx).user_lists());
        let off = project.skipped();
        let title = text::scan_settings_for(&project.name);
        // As much of a short window as there is.
        let margin: f32 = match window.viewport_size().height < px(600.) {
            true => 16.,
            false => 48.,
        };
        let more = sheet.scroll.max_offset().y > px(1.);
        let body = div()
            .id("scan-settings-body")
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&sheet.scroll)
            // Room for the focus ring of what stands at the edge.
            .px_5()
            .py_2()
            .flex()
            .flex_col()
            .gap_5()
            .child(self.scanned_categories(&off, cx))
            .children(self.phrase_list(t(text::SKIP_DURING_SCANS), skipped, &off))
            .children(self.phrase_list(t(text::ALWAYS_SUGGEST), always, &off));
        let undo = sheet.undo.is_some();
        let footer = div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_end()
            .gap_2()
            .px_5()
            .pt_3()
            .pb(px(margin.min(20.)))
            .border_t_1()
            .border_color(match more {
                true => p.border,
                false => gpui::transparent_black(),
            })
            .child(
                ui::action_control("scan-settings-undo", t(crate::ui::text::UNDO), theme, undo)
                    .when(cfg!(test), |v| {
                        v.debug_selector(|| "scan-settings-undo".into())
                    })
                    .when(undo, |v| {
                        v.on_click(
                            cx.listener(|this, _, window, cx| this.undo_scan_change(window, cx)),
                        )
                    }),
            )
            .child(
                ui::primary_button("scan-settings-done", t(text::DONE), theme, true)
                    .track_focus(&sheet.done)
                    .when(cfg!(test), |v| {
                        v.debug_selector(|| "scan-settings-done".into())
                    })
                    .on_click(
                        cx.listener(|this, _, window, cx| this.close_scan_settings(window, cx)),
                    ),
            );
        let height = (window.viewport_size().height - px(2. * margin)).max(px(240.));
        let workspace: Entity<Self> = cx.entity();
        Some(
            gpui::deferred(
                ui::sheet_scrim("scan-settings-overlay", theme, margin)
                    .absolute()
                    .inset_0()
                    .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                        cx.stop_propagation();
                        workspace.update(cx, |this, cx| this.close_scan_settings(window, cx));
                    })
                    .child(
                        crate::workspace::projects::block_window_commands(ui::sheet_panel(
                            "scan-settings",
                            theme,
                            gpui::Role::Dialog,
                            title.clone(),
                            &sheet.group,
                            None,
                        ))
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                            if e.keystroke.key == "escape" && !e.keystroke.modifiers.modified() {
                                this.close_scan_settings(window, cx);
                                cx.stop_propagation();
                            }
                            let scroll = (this.project_ui.page.as_ref())
                                .and_then(|page| page.scan_settings.as_ref())
                                .map(|sheet| &sheet.scroll);
                            // The phrases have nothing to focus.
                            if scroll.is_some_and(|scroll| ui::scroll_by_key(scroll, e, px(34.))) {
                                cx.stop_propagation();
                                cx.notify();
                            }
                        }))
                        .w(px(520.))
                        .max_w_full()
                        .max_h(height)
                        .flex()
                        .flex_col()
                        .text_size(tokens::text(tokens::TEXT_BODY))
                        .child(
                            div()
                                .flex_shrink_0()
                                .px_5()
                                .pt_5()
                                .pb_2()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(ui::card_title(title))
                                .child(
                                    div()
                                        .text_color(p.header_muted)
                                        .child(t(text::SCAN_SETTINGS_NOTE)),
                                ),
                        )
                        .child(
                            div()
                                .relative()
                                .flex()
                                .flex_col()
                                .min_h_0()
                                .child(body)
                                .child(gpui_pdf::scrollbar::overlay_scrollbar(
                                    "scan-settings-scrollbar",
                                    &sheet.scroll,
                                    false,
                                    p.header_muted,
                                    cx,
                                )),
                        )
                        .child(footer),
                    ),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }

    /// A chip for each category, on or off.
    fn scanned_categories(&self, off: &HashSet<Category>, cx: &mut Context<Self>) -> gpui::Div {
        let theme = self.window.theme.get();
        let skip = |categories: Vec<Category>, skipped| ProjectChange::Skip {
            tokens: categories.iter().map(|one| one.token().into()).collect(),
            skipped,
        };
        let all_on = (!off.is_empty()).then(|| {
            let change = skip(off.iter().copied().collect(), false);
            self.page_control("scan-all-on", t(text::TURN_ALL_ON), cx)
                .on_click(cx.listener(move |this, _, _, cx| this.change_scans(change.clone(), cx)))
        });
        let chips = categories().map(|category| {
            let on = !off.contains(&category);
            let change = skip(vec![category], on);
            let id = SharedString::from(format!("scan-category-{}", category.token()));
            let chip = self.page_control(id, "", cx);
            let label = t(category.detection_label());
            ui::toggle_chip(chip, label, theme.category(category), on, theme)
                .on_click(cx.listener(move |this, _, _, cx| this.change_scans(change.clone(), cx)))
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_h(px(tokens::TOOL_HEIGHT))
                    .child(heading(t(text::WHAT_TO_LOOK_FOR)).flex_1())
                    .children(all_on),
            )
            .child(div().flex().flex_wrap().gap_2().children(chips))
    }

    /// The phrases of one kind; none shows nothing.
    fn phrase_list(
        &self,
        label: &'static str,
        phrases: Vec<(String, Option<Category>)>,
        off: &HashSet<Category>,
    ) -> Option<gpui::Div> {
        if phrases.is_empty() {
            return None;
        }
        let p = self.window.theme.get().pdf_style();
        let quiet = || {
            div()
                .text_size(tokens::text(tokens::TEXT_SMALL))
                .text_color(p.header_muted)
        };
        let rows = phrases.into_iter().map(|(words, category)| {
            let category = category.map(|category| {
                let label = t(category.detection_label());
                quiet().child(match off.contains(&category) {
                    true => text::off_because(label),
                    false => label.to_owned(),
                })
            });
            div()
                .flex()
                .flex_col()
                .justify_center()
                .min_h(px(34.))
                .py_1()
                .child(div().line_clamp(2).child(words))
                .children(category)
        });
        let head = div()
            .flex()
            .items_center()
            .gap_2()
            .pb_1()
            .child(heading(label).flex_1())
            .child(quiet().flex_shrink_0().child(t(text::FROM_SETTINGS)));
        Some(div().flex().flex_col().child(head).children(rows))
    }
}

fn heading(label: &'static str) -> gpui::Div {
    div().font_weight(gpui::FontWeight::SEMIBOLD).child(label)
}
