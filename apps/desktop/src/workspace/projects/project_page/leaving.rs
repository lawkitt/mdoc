//! Leaving the Project page and coming back to it: Back and Forward show it
//! as it was. From one of its names' sentences to the place it is about.
use super::{BackTo, Focused, ProjectPage, Segment};
use crate::i18n::t;
use crate::workspace::Workspace;
use crate::workspace::projects::text;
use gpui::{Context, Focusable, Window};
use mdoc_pii::rules::PlaceId;
use mdoc_store::document_id::VaultId;

impl ProjectPage {
    /// What has the keyboard on the page, if anything.
    fn focused(&self, window: &Window, cx: &gpui::App) -> Option<Focused> {
        let control = (self.controls.borrow().iter())
            .find(|(_, focus)| focus.is_focused(window))
            .map(|(id, _)| Focused::Control(id.clone()));
        control.or_else(|| {
            let names = &self.names;
            [
                self.title_focus.clone(),
                self.filter.focus_handle(cx),
                names.among.focus_handle(cx),
                names.list_focus().clone(),
                names.details_focus().clone(),
            ]
            .into_iter()
            .find(|focus| focus.is_focused(window))
            .map(Focused::Fixed)
        })
    }
}

impl Workspace {
    /// Another place takes the page's: Back finds it as it is now. What was
    /// being done on it ends, and no sentence is kept.
    pub(in crate::workspace) fn leave_project_page(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut page) = self.project_ui.page.take() else {
            return;
        };
        // Left again before all of it was back.
        if page.back_to.is_none() {
            page.back_to = Some(BackTo {
                focus: page.focused(window, cx),
                offset: Some(page.scroll.offset()),
                meanwhile: page.title_focus.clone(),
            });
        }
        page.controls.borrow_mut().clear();
        (page.renaming, page.refusal, page.scan_settings) = (None, None, None);
        page.add.update(cx, |input, cx| input.reset(cx));
        page.names.leave();
        self.navigation.keep_page(page);
    }

    /// `page` is the page now.
    pub(super) fn put_project_page(
        &mut self,
        page: ProjectPage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = self.active_view() {
            view.update(cx, |view, _| {
                view.active = false;
                view.pii.dismiss_popup();
            });
        }
        self.leave_project_page(window, cx);
        self.reply_page = None;
        self.project_ui.list_open = false;
        self.project_ui.project_list_return = None;
        self.end_rename(true, cx);
        self.project_ui.page = Some(page);
        self.note_destination(crate::workspace::sidebar::navigation::Arrival::Visit, cx);
        self.drop_if_empty_new(self.tabs.active(), window, cx);
    }

    /// Back or Forward to `page`, which was left there.
    pub(in crate::workspace) fn return_to_project_page(
        &mut self,
        page: ProjectPage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_menus(window, cx);
        let (id, activity) = (page.id.clone(), page.segment == Segment::Activity);
        let focus = page.title_focus.clone();
        // Another window may have changed them meanwhile.
        self.follow_stored_names(&id, cx);
        self.put_project_page(page, window, cx);
        if activity {
            self.load_ai_activity(&id);
        }
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Before the page is drawn: once all of it is there again, it scrolls
    /// to where it was, and the keyboard goes back.
    pub(super) fn bring_page_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ready = self.page_is_whole();
        let shown = self.shown_name_exists();
        let Some(page) = self.project_ui.page.as_mut() else {
            return;
        };
        let Some(back) = page.back_to.take_if(|_| ready) else {
            return;
        };
        if let Some(offset) = back.offset {
            page.scroll.set_offset(offset);
        }
        if !shown {
            page.names.leave_details();
        }
        cx.on_next_frame(window, move |this, window, cx| {
            let Some(page) = &this.project_ui.page else {
                return;
            };
            if !back.meanwhile.is_focused(window) {
                return;
            }
            let focus = match back.focus {
                // It is drawn again, or it went.
                Some(Focused::Control(id)) => page.controls.borrow().get(&id).cloned(),
                Some(Focused::Fixed(focus)) => {
                    Some(focus).filter(|focus| shown || focus != page.names.details_focus())
                }
                None => None,
            };
            let names = page.segment == Segment::Names;
            let focus = focus.or_else(|| match (names, shown) {
                (false, _) => None,
                (true, false) => Some(page.filter.focus_handle(cx)),
                (true, true) if page.names.shows_details() => {
                    Some(page.names.details_focus().clone())
                }
                (true, true) => Some(page.names.list_focus().clone()),
            });
            if let Some(focus) = focus {
                window.focus(&focus, cx);
                cx.notify();
            }
        });
    }

    /// The reader scrolls the details, or is about to: they stay there.
    pub(super) fn keep_scroll(&mut self) {
        let page = self.project_ui.page.as_mut();
        if let Some(back) = page.and_then(|page| page.back_to.as_mut()) {
            back.offset = None;
        }
    }

    /// Nothing on the page is still being read.
    fn page_is_whole(&self) -> bool {
        let Some(page) = &self.project_ui.page else {
            return false;
        };
        page.segment != Segment::Names
            || (self.project_names(&page.id).is_some() && page.names.all_read())
    }

    /// The chosen name is still one of the Project's.
    fn shown_name_exists(&self) -> bool {
        (self.project_ui.page.as_ref()).is_some_and(|page| {
            let names = self.project_names(&page.id);
            names.is_some_and(|names| page.names.chosen(&names).is_some())
        })
    }

    /// Opens `document` with `place` in view and its card open.
    pub(in crate::workspace) fn open_place(
        &mut self,
        document: VaultId,
        place: PlaceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_vault_document(document.clone(), window, cx);
        // After the opening, as going anywhere forgets it.
        self.project_ui.open_at = Some((document, place));
        self.show_place_if_asked(self.tabs.active(), window, cx);
    }

    /// Tab `id`, once it is loaded, shows the place it was opened for.
    pub(in crate::workspace) fn show_place_if_asked(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.tab_view(id) else {
            return;
        };
        let (document, loading, readable) = {
            let view = view.read(cx);
            (
                self.tabs
                    .get(id)
                    .and_then(|tab| self.live_document(tab, cx)),
                view.lifecycle.loading(),
                !view.lifecycle.unavailable(),
            )
        };
        let asked = (self.project_ui.open_at)
            .take_if(|(asked, _)| !loading && Some(&*asked) == document.as_ref());
        // A dialog opened while it loaded keeps the keyboard.
        let free = !self.dialog_up(window)
            && self.switcher.is_none()
            && self.palette.palette.is_none()
            && !self.settings.read(cx).open;
        let Some((_, place)) = asked.filter(|_| readable && free) else {
            return;
        };
        if !view.update(cx, |view, cx| view.show_place(place, window, cx)) {
            self.notices.post(t(text::PLACE_GONE));
            cx.notify();
        }
    }
}
