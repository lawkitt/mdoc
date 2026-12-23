//! Ask's actions: remembering the choice, asking from a tab or the Project
//! page, the move an Unfiled document waits for, and opening the app.
use crate::workspace::Workspace;
use crate::workspace::ai::text;
use gpui::{Context, Window};
use mdoc_store::settings::{self, AskWith};

impl Workspace {
    /// Ask's last choice, as Settings holds it.
    pub(in crate::workspace) fn ask_last(&self) -> AskWith {
        self.ai_setting().ask
    }

    /// Remember `with` as Ask's last choice. Kept for this window when the
    /// save fails; the error is logged.
    fn remember_ask(&mut self, with: AskWith, cx: &mut Context<Self>) {
        let (prefs, path) = {
            let store = self.window.preferences.borrow();
            let Some(current) = store.current.clone() else {
                return;
            };
            (current, store.path.clone())
        };
        if prefs.ai_connector.ask == with {
            return;
        }
        let mut changed = prefs;
        changed.ai_connector.ask = with;
        let write = settings::next_write();
        if let Some(path) = path
            && let Err(error) = settings::save_in_order(&path, &changed, write)
        {
            eprintln!("{}", text::ask_choice_not_saved(error));
        }
        self.window.preferences.borrow_mut().current = Some(changed);
        self.settings.update(cx, |panel, cx| {
            panel.ai_connector_changed(|ai| ai.ask = with, cx)
        });
    }

    /// The document header's choice `with` in tab `tab`; `move_to_new`:
    /// the Unfiled card's "Move to a new Project and share"; `into`: its
    /// "Move to “X” and ask", X the shared Project (#1312).
    pub(in crate::workspace) fn ask_from_tab(
        &mut self,
        tab: u64,
        with: AskWith,
        move_to_new: bool,
        into: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A saved Copy choice is readable, but only apps can be asked.
        if crate::ai::ask::app(with).is_none() {
            return;
        }
        self.remember_ask(with, cx);
        if self.ai.connector.is_none() {
            return;
        }
        let Some(document) = self.tab_document(tab, cx) else {
            return;
        };
        if self.excluded_from_ai(document.as_str()) {
            self.notices.post(crate::ai::ask::EXCLUDED);
            cx.notify();
            return;
        }
        // What it shows now is what the app reads.
        self.autosave(tab, window, cx);
        let project = (self.tab_view(tab))
            .and_then(|view| view.read(cx).project.link().map(|link| link.id.clone()));
        match project {
            Some(project) => self.ask_app(&project, Some(document.as_str()), with, cx),
            // Unfiled never leaves: it moves, then asks (`ask_after_move`).
            None if move_to_new => self.move_then_ask(tab, document.as_str(), with, window, cx),
            // Into the shared Project, as the sidebar moves it, then asks.
            None if into.is_some() => {
                // Still the shared Project, or nothing moves.
                let into = into.filter(|into| self.ai_shared().as_ref() == Some(into));
                if let Some(into) = into
                    && self.can_move(tab, cx)
                {
                    self.ai.ask.after_move(document.as_str(), with);
                    self.move_tab(tab, Some(into), window, cx);
                }
            }
            // The card asks first; Stop sharing or turning the preview off
            // meanwhile cancels what waits (`ai_ask_cancelled`).
            None => {
                if let Some(view) = self.tab_view(tab) {
                    // The shared Project is offered first.
                    let shared = (self.ai_shared())
                        .and_then(|id| self.projects.link(&id))
                        .map(|link| (link.id, link.name));
                    view.update(cx, |view, cx| view.offer_move(with, shared, window, cx));
                }
            }
        }
        cx.notify();
    }

    /// "Move to a new Project and share": tab `tab`'s document moves, and
    /// asks once the move has landed.
    fn move_then_ask(
        &mut self,
        tab: u64,
        document: &str,
        with: AskWith,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.can_move(tab, cx) {
            self.ai.ask.after_move(document, with);
            self.move_to_new_project(tab, window, cx);
        }
    }

    /// Sharing stopped, or the connector did: an Ask waiting for a move
    /// shares nothing when the move lands.
    pub(in crate::workspace) fn ai_ask_cancelled(&mut self) {
        self.ai.ask = Default::default();
    }

    /// Document `document` moved into Project `made`, which the move made
    /// for an Ask with `with`, or the shared one it moved into: share that
    /// Project, unless it is already, and ask.
    pub(in crate::workspace) fn ask_after_move(
        &mut self,
        document: &str,
        made: &str,
        with: AskWith,
        cx: &mut Context<Self>,
    ) {
        self.ask_app(made, Some(document), with, cx);
    }

    /// The Project page's choice `with` for Project `project`.
    pub(in crate::workspace) fn ask_about_project(
        &mut self,
        project: &str,
        with: AskWith,
        cx: &mut Context<Self>,
    ) {
        self.project_ui.ask_menu = None;
        // Only the page in view asks: a menu left over a page since left
        // shares nothing.
        let on_page = (self.project_ui.page.as_ref()).is_some_and(|page| page.id() == project);
        if on_page {
            let with = crate::ai::ask::on_project_page(with);
            self.remember_ask(with, cx);
            self.ask_app(project, None, with, cx);
        }
        cx.notify();
    }

    /// Share Project `project` and open `with`'s app with the prompt for
    /// `document`, or for the Project.
    fn ask_app(
        &mut self,
        project: &str,
        document: Option<&str>,
        with: AskWith,
        cx: &mut Context<Self>,
    ) {
        // Already shared: sharing again would forget what each app read,
        // so a reply under way would be refused.
        if self.ai_shared().as_deref() != Some(project) && !self.share_with_ai(project, cx) {
            return;
        }
        let prompt = match document {
            None => crate::ai::ask::PROJECT_PROMPT.to_string(),
            Some(document) => {
                let Some(running) = &self.ai.connector else {
                    return;
                };
                // The label the app will see: from the connector's own
                // list, never a title.
                let label = match running.connector.list_documents() {
                    Ok(listed) => (listed.into_iter())
                        .find(|row| row.doc_id == document)
                        .map(|row| row.label),
                    Err(error) => {
                        self.notices.post(text::could_not_ask(error));
                        return;
                    }
                };
                let Some(label) = label else {
                    self.notices.post(crate::ai::ask::EXCLUDED);
                    return;
                };
                crate::ai::ask::document_prompt(&label, document)
            }
        };
        let Some(link) = crate::ai::ask::link(with, &prompt) else {
            return;
        };
        cx.open_url(&link);
        let name = (self.projects.project(project))
            .map(|project| project.name.clone())
            .unwrap_or_default();
        self.notices.post(crate::ai::ask::opened(with, &name));
    }

    /// Whether document `id` is excluded from AI apps.
    fn excluded_from_ai(&self, id: &str) -> bool {
        (self.vault.vault().into_iter())
            .flat_map(|vault| vault.documents())
            .any(|summary| summary.id == id && summary.exclude_from_ai)
    }

    /// Show Project `project`'s page with its Ask menu open, for renders.
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(in crate::workspace) fn open_project_ask_menu(
        &mut self,
        project: &str,
        position: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_project_page(
            project,
            crate::workspace::projects::project_page::Place::Header,
            window,
            cx,
        );
        self.project_ui.ask_menu = Some((project.to_string(), position));
        window.focus(&self.menus.menu_focus, cx);
        cx.notify();
    }

    /// The page's "More ways to ask": its menu opens at `position` over
    /// Project `project`'s page, focused.
    pub(in crate::workspace) fn show_ask_menu(
        &mut self,
        project: String,
        position: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menus.menu_return = window.focused(cx);
        self.project_ui.ask_menu = Some((project, position));
        window.focus(&self.menus.menu_focus, cx);
        cx.notify();
    }

    /// The Ask menu closes, and focus goes back where it was.
    pub(in crate::workspace) fn close_ask_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.project_ui.ask_menu = None;
        if let Some(focus) = self.menus.menu_return.take() {
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// A click outside the Ask menu closes it.
    pub(in crate::workspace) fn ask_menu_dismissed(&mut self, cx: &mut Context<Self>) {
        self.project_ui.ask_menu = None;
        cx.notify();
    }

    /// The Ask menu's choice `with`, about Project `id`: the menu closes,
    /// then Ask runs.
    pub(in crate::workspace) fn ask_from_menu(
        &mut self,
        id: &str,
        with: AskWith,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_ask_menu(window, cx);
        self.ask_about_project(id, with, cx);
    }
}
