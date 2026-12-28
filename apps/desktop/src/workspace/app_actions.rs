//! Commands that work wherever focus is: Quit, Settings, About, Check for
//! Updates, New, Open, the Project menu's commands, the shortcuts sheet, the
//! theme, the sidebar and the Window menu's documents, bound app-wide so no
//! focused control can hide them.
use super::Workspace;
use crate::workspace::{
    AddDocumentToProject, CheckForUpdates, DeleteProject, ExportProject, MoveToNewProject,
    MoveToProject, New, NewProject, Open, OpenProject, ProjectCategories, Quit, RenameProject,
    Settings, ToggleFocus, ToggleSidebar, ToggleTheme, palette::PageAction,
    palette::shortcuts_ui::ShowShortcuts,
};
use gpui::{App, Context, Window};

pub(crate) fn bind(cx: &mut App) {
    app_action::<Quit>(cx, |this, window, cx| this.quit(window, cx));
    app_action::<Settings>(cx, |this, window, cx| {
        this.toggle_settings(window, cx);
    });
    app_action::<crate::commands::menus::About>(cx, |this, window, cx| {
        this.show_settings_category(crate::settings::Category::About, window, cx);
    });
    app_action::<CheckForUpdates>(cx, |this, window, cx| {
        this.show_update_settings(window, cx);
        let updates = this
            .window
            .preferences
            .borrow()
            .snapshot()
            .unwrap_or_default()
            .updates;
        crate::app::updater::spawn_check(updates.include_prereleases, false, cx);
    });
    app_action::<New>(cx, |this, window, cx| {
        if this.window.ready && !this.quit_flow.quitting() && !this.intake_refused(window, cx) {
            this.new_tab(window, cx);
        }
    });
    app_action::<OpenProject>(cx, |this, window, cx| this.show_project_list(window, cx));
    app_action::<NewProject>(cx, |this, window, cx| this.ask_new_project(window, cx));
    // The Project menu: the Project shown, or the active document's.
    app_action::<AddDocumentToProject>(cx, |this, window, cx| {
        this.run_page_action(PageAction::AddDocument, window, cx)
    });
    app_action::<RenameProject>(cx, |this, window, cx| {
        this.run_page_action(PageAction::RenameProject, window, cx)
    });
    app_action::<ProjectCategories>(cx, |this, window, cx| {
        this.run_page_action(PageAction::ProjectCategories, window, cx)
    });
    app_action::<ExportProject>(cx, |this, window, cx| {
        this.run_page_action(PageAction::ExportProject, window, cx)
    });
    app_action::<DeleteProject>(cx, |this, window, cx| {
        this.run_page_action(PageAction::DeleteProject, window, cx)
    });
    // The active document's moves (#1312).
    app_action::<MoveToProject>(cx, |this, window, cx| {
        this.move_from_menu_bar(false, window, cx)
    });
    app_action::<MoveToNewProject>(cx, |this, window, cx| {
        this.move_from_menu_bar(true, window, cx)
    });
    // ⌘/ and Help › Keyboard Shortcuts from a comparison window too.
    app_action::<ShowShortcuts>(cx, |this, window, cx| {
        window.activate_window();
        this.toggle_shortcuts(window, cx);
    });
    app_action::<Open>(cx, |this, window, cx| {
        if this.intake_refused(window, cx) {
            return;
        }
        if let Some(view) = this.active_view() {
            view.update(cx, |view, cx| view.open(&Open, window, cx));
        }
    });
    app_action::<ToggleTheme>(cx, |this, window, cx| this.cycle_theme(window, cx));
    app_action_with::<crate::commands::menus::ShowLiveView>(cx, |this, show, window, cx| {
        this.show_live_view(show.0, window, cx)
    });
    app_action::<crate::workspace::RevealInLibrary>(cx, Workspace::reveal_in_library);
    app_action::<ToggleFocus>(cx, Workspace::toggle_focus);
    app_action::<ToggleSidebar>(cx, Workspace::toggle_sidebar);
}

impl Workspace {
    pub(super) fn toggle_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal_open(cx) {
            return;
        }
        if self.focus_regions.sidebar().contains_focused(window, cx)
            || self.active_view().is_some_and(|view| {
                view.read(cx)
                    .replacements_focus()
                    .contains_focused(window, cx)
            })
        {
            self.focus_active(window, cx);
        }
        self.sidebar.toggle_focus();
        // Commands leaving Focus need the restored layout before they
        // choose between a temporary reveal and the mounted sidebar.
        self.fold_panes(window, cx);
        cx.notify();
    }

    pub(super) fn toggle_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.settings.read(cx).open;
        if !settings && self.modal_open(cx) {
            return;
        }
        if self.sidebar.focus() && !settings {
            self.toggle_focus(window, cx);
            if self.sidebar.visible() {
                return;
            }
        }
        if self.sidebar.temporary() {
            if !self.sidebar.can_pin() || self.sidebar.drag_reveal() {
                return;
            }
            self.remember_outline(self.outline_shown(cx), cx);
        } else if !self.sidebar.visible() && !self.sidebar.can_pin() && !settings {
            self.remember_sidebar_return(window, cx);
        }
        let effect = self
            .sidebar
            .toggle(std::time::Instant::now(), !cx.reduce_motion());
        self.carry_out_sidebar(Some(effect), cx);
        if !settings && !self.sidebar.temporary() {
            self.apply_sidebar_choice(window, cx);
        }
        if self.sidebar.temporary()
            || (!self.sidebar.visible()
                && self.focus_regions.sidebar().contains_focused(window, cx))
        {
            window.focus(&self.sidebar_controls.toggle_focus, cx);
        }
        cx.notify();
    }
}

fn app_action<A: gpui::Action + Clone>(
    cx: &mut App,
    handle: fn(&mut Workspace, &mut Window, &mut Context<Workspace>),
) {
    app_action_with::<A>(cx, move |workspace, _, window, cx| {
        handle(workspace, window, cx)
    });
}

/// [`app_action`], for an action that carries what it acts on.
fn app_action_with<A: gpui::Action + Clone>(
    cx: &mut App,
    handle: impl Fn(&mut Workspace, &A, &mut Window, &mut Context<Workspace>) + Copy + 'static,
) {
    cx.on_action(move |action: &A, cx| {
        let action = action.clone();
        // mdoc has one workspace plus optional comparison windows. Always
        // route app commands through that workspace and its normal lifecycle.
        if let Some(workspace) = cx
            .windows()
            .into_iter()
            .find_map(|w| w.downcast::<Workspace>())
        {
            // Keyboard dispatch may already have borrowed the workspace window.
            cx.defer(move |cx| {
                let _ = workspace.update(cx, |workspace, window, cx| {
                    // Confirmations have their own dispatch root. App routing
                    // must not move focus out of that modal surface.
                    // The welcome lets only Quit through (#1925 review).
                    let welcome = workspace.welcome.is_some()
                        && std::any::TypeId::of::<A>() != std::any::TypeId::of::<Quit>();
                    if !window.has_active_prompt() && !welcome {
                        // The menu bar is outside the window: no press of
                        // its closes an open menu.
                        workspace.close_menus(window, cx);
                        handle(workspace, &action, window, cx);
                    }
                });
            });
        }
    });
}
