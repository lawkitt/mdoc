//! The window's F6 regions: the sidebar, then Home or the active
//! document's regions, and the control last focused in each when focus left
//! it. Generic over the focus handle, so the order rules run without a
//! window; the workspace view says which region holds focus and carries out
//! the returned effect.
use super::state::Reveal;
use super::tree::{RowKey, Shown};
use crate::ui;
use crate::workspace::{Workspace, sidebar};
use gpui::{App, Context, Window};

/// Where focus goes, for the workspace view to carry out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum FocusEffect<H> {
    /// Focus this target: a single-target region (the editor).
    Focus(H),
    /// Enter `region`: its remembered control while that is still inside it,
    /// else its first control.
    Enter { region: H, last: Option<H> },
}

pub(in crate::workspace) struct FocusRegions<H> {
    sidebar: H,
    home: H,
    /// Each region's last focused control, most recent last.
    last: Vec<(H, H)>,
}

impl<H: Clone + PartialEq> FocusRegions<H> {
    pub(in crate::workspace) fn new(sidebar: H, home: H) -> Self {
        Self {
            sidebar,
            home,
            last: Vec::new(),
        }
    }

    pub(in crate::workspace) fn sidebar(&self) -> &H {
        &self.sidebar
    }

    pub(in crate::workspace) fn home(&self) -> &H {
        &self.home
    }

    /// The regions in F6 order, each with whether it is a single focus
    /// target (the editor) rather than a group of controls: the sidebar,
    /// then Home or the document's own regions.
    pub(in crate::workspace) fn order(
        &self,
        home: bool,
        document: impl IntoIterator<Item = (H, bool)>,
    ) -> Vec<(H, bool)> {
        let mut regions = vec![(self.sidebar.clone(), false)];
        if home {
            regions.push((self.home.clone(), false));
        } else {
            regions.extend(document);
        }
        regions
    }

    /// Remember `focused` as the last control in `region`. The region's own
    /// handle is never remembered: it means "no control yet".
    pub(in crate::workspace) fn note(&mut self, region: &H, focused: &H) {
        if focused != region {
            self.last.retain(|(r, _)| r != region);
            self.last.push((region.clone(), focused.clone()));
        }
    }

    /// F6 / Shift+F6 from region `current` (none: from outside every
    /// region): the next region, wrapping. The sidebar lands on
    /// the active document in the Library,
    /// never on the control last focused there; other regions return to
    /// their remembered control.
    pub(in crate::workspace) fn cycle(
        &self,
        regions: &[(H, bool)],
        current: Option<usize>,
        backwards: bool,
    ) -> Option<FocusEffect<H>> {
        let n = regions.len();
        if n == 0 {
            return None;
        }
        let next = match current {
            Some(i) if backwards => (i + n - 1) % n,
            Some(i) => (i + 1) % n,
            None if backwards => n - 1,
            None => 0,
        };
        let (region, single) = regions[next].clone();
        if single {
            return Some(FocusEffect::Focus(region));
        }
        let last = if region == self.sidebar {
            None
        } else {
            self.last
                .iter()
                .find(|(r, _)| *r == region)
                .map(|(_, focus)| focus.clone())
        }
        .filter(|focus| *focus != region);
        Some(FocusEffect::Enter { region, last })
    }

    /// Tab / Shift+Tab moved focus from region `from` to region `to` in
    /// window order. The editor is no Tab stop, so it is entered rather than
    /// skipped: leaving a region for the editor's place in F6 order, or
    /// tabbing forward from outside every region (the find bar) into the
    /// region right after the editor.
    pub(in crate::workspace) fn tab_into_editor(
        regions: &[(H, bool)],
        from: Option<usize>,
        to: Option<usize>,
        backwards: bool,
    ) -> Option<FocusEffect<H>> {
        if from.is_some_and(|i| regions[i].1) {
            return None;
        }
        let n = regions.len();
        let editor = match (from, to) {
            (Some(i), Some(j)) if i == j => None,
            (Some(i), _) => {
                let next = if backwards {
                    (i + n - 1) % n
                } else {
                    (i + 1) % n
                };
                regions[next].1.then_some(next)
            }
            (None, Some(j)) if !backwards && j > 0 && regions[j - 1].1 => Some(j - 1),
            (None, _) => None,
        };
        editor.map(|i| FocusEffect::Focus(regions[i].0.clone()))
    }
}

impl Workspace {
    /// The window's F6 regions in order, each with whether it is a single
    /// focus target (the editor) rather than a group of controls.
    pub(in crate::workspace) fn regions(&self, cx: &App) -> Vec<(gpui::FocusHandle, bool)> {
        let home = self.showing_overview(cx);
        let document = self
            .active_view()
            .filter(|_| !home)
            .map(|view| view.read(cx).focus_regions(cx))
            .unwrap_or_default();
        self.focus_regions.order(home, document)
    }

    /// Modal surfaces keep focus until closed.
    pub(in crate::workspace) fn modal_open(&self, cx: &App) -> bool {
        self.settings.read(cx).open
            || self.project_ui.list_open
            || self.keychain.explainer
            || self.project_ui.folder_sheets.open()
            || self.project_ui.new_project.is_some()
            || self.palette.palette.is_some()
            || self.palette.shortcuts.is_some()
    }

    /// F6 / Shift+F6: leave the focused region for the next one, landing on
    /// the current document for the Library, the last control elsewhere.
    pub(crate) fn cycle_region(
        &mut self,
        backwards: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modal_open(cx) || self.context_menu_open() {
            return;
        }
        let regions = self.regions(cx);
        let current = self.note_region_focus(window, cx);
        if self.sidebar.temporary() {
            self.sidebar.dismiss();
            cx.notify();
        }
        let effect = self.focus_regions.cycle(&regions, current, backwards);
        match effect {
            None => {}
            Some(sidebar::focus_regions::FocusEffect::Focus(target)) => window.focus(&target, cx),
            Some(sidebar::focus_regions::FocusEffect::Enter { region, last }) => {
                if region == *self.focus_regions.sidebar() {
                    if self.sidebar.focus() {
                        window.focus(&self.sidebar_controls.collapsed_toggle_focus, cx);
                    } else if self.outline_shown(cx) {
                        window.focus(&self.outline_focus.target, cx);
                    } else {
                        self.remember_sidebar_return(window, cx);
                        self.sidebar.reveal(Reveal::Navigation);
                        self.focus_library(window, cx);
                    }
                } else if let Some(last) =
                    last.filter(|focus| self.region_holds(&region, focus, window, cx))
                {
                    window.focus(&last, cx);
                } else {
                    window.focus(&region, cx);
                    ui::cycle(window, cx, Some(&region), false);
                    if !region.contains_focused(window, cx) {
                        window.focus(&region, cx);
                    }
                }
            }
        }
    }

    pub(in crate::workspace) fn remember_sidebar_return(&mut self, window: &Window, cx: &App) {
        if !self.sidebar.temporary() && !self.sidebar.visible() {
            self.sidebar_controls.reveal_return = window.focused(cx);
        }
    }

    /// Resolve the current document before choosing the tree's single Tab
    /// stop. A prior click or arrow step must not win over a newer open.
    pub(in crate::workspace) fn reveal_in_library(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modal_open(cx) || self.welcome.is_some() {
            return;
        }
        if self.sidebar.focus() {
            self.toggle_focus(window, cx);
        }
        if self.sidebar.visible() {
            self.remember_outline(false, cx);
        } else {
            self.remember_sidebar_return(window, cx);
            self.sidebar.reveal(Reveal::Navigation);
        }
        if let Shown::Document(id) = self.tree_shown(cx) {
            let now = self.tree_now();
            if let Some(row) = self
                .tree
                .selected(&now.rows, &Shown::Document(id), &now.documents)
            {
                match row {
                    RowKey::Project(id) => {
                        self.tree.set_expanded(&id, true);
                        self.checkpoint(window, cx);
                    }
                    RowKey::ShowAll => self.tree.toggle_show_all(),
                    RowKey::Document(_) => {}
                }
            }
        }
        self.focus_library(window, cx);
    }

    pub(super) fn focus_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tree.set_cursor(None);
        let landing = if self.showing_home(cx) {
            self.sidebar_controls.panel_home_focus.clone()
        } else {
            self.tree_landing(cx)
                .unwrap_or_else(|| self.sidebar_controls.panel_home_focus.clone())
        };
        window.focus(&landing, cx);
        cx.notify();
    }

    pub(in crate::workspace) fn dismiss_sidebar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sidebar.dismiss();
        if let Some(handle) = self.sidebar_controls.reveal_return.take()
            && (self.sidebar.compact() && self.sidebar_controls.rail.contains(&handle)
                || !self.focus_regions.sidebar().contains(&handle, window)
                    && self.window.focus.contains(&handle, window))
        {
            window.focus(&handle, cx);
        } else {
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    /// The region holding focus. Comments sit inside the preview: the
    /// innermost wins. The document's notices strip and view switcher count
    /// as its toolbar.
    pub(in crate::workspace) fn region_index(
        &self,
        regions: &[(gpui::FocusHandle, bool)],
        window: &Window,
        cx: &App,
    ) -> Option<usize> {
        regions
            .iter()
            .rposition(|(region, _)| region.contains_focused(window, cx))
            .or_else(|| {
                let view = self.active_view().filter(|_| !self.showing_overview(cx))?;
                let view = view.read(cx);
                view.toolbar_members()
                    .iter()
                    .any(|member| member.contains_focused(window, cx))
                    .then(|| {
                        regions
                            .iter()
                            .position(|(region, _)| *region == view.toolbar_region)
                    })
                    .flatten()
            })
    }

    /// Whether `focus` sits in `region`, counting the document's toolbar
    /// members as its toolbar.
    pub(in crate::workspace) fn region_holds(
        &self,
        region: &gpui::FocusHandle,
        focus: &gpui::FocusHandle,
        window: &Window,
        cx: &App,
    ) -> bool {
        region.contains(focus, window)
            || self.active_view().is_some_and(|view| {
                let view = view.read(cx);
                view.toolbar_region == *region
                    && view
                        .toolbar_members()
                        .iter()
                        .any(|member| member.contains(focus, window))
            })
    }

    /// Remember the focused control as its region's last; returns that
    /// region's index. Comments sit inside the preview: the innermost wins.
    pub(in crate::workspace) fn note_region_focus(
        &mut self,
        window: &Window,
        cx: &App,
    ) -> Option<usize> {
        let regions = self.regions(cx);
        let current = self.region_index(&regions, window, cx);
        if let (Some(i), Some(focused)) = (current, window.focused(cx)) {
            self.focus_regions.note(&regions[i].0, &focused);
        }
        current
    }

    /// Esc in the sidebar or toolbar: close the More menu or the notices
    /// first, otherwise return to the editor.
    pub(in crate::workspace) fn escape_to_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.window.title.notices_open.get() {
            self.window.title.notices_open.set(false);
            cx.notify();
            return;
        }
        if self.sidebar.temporary() {
            self.dismiss_sidebar(window, cx);
            return;
        }
        // In the tree, Esc first clears Unfiled's selection.
        if self.focus_regions.sidebar().contains_focused(window, cx)
            && !self.outline_shown(cx)
            && self.clear_tree_selection(cx)
        {
            return;
        }
        self.note_region_focus(window, cx);
        self.focus_active(window, cx);
    }

    /// Tab / Shift+Tab outside the editor, menus and dialogs.
    /// With no control focused on Home it enters Home's controls. Otherwise
    /// focus follows window order, except that the editor, which is no Tab
    /// stop, is entered rather than skipped: Tab past the toolbar's last
    /// control, and Shift+Tab back from the region after it.
    pub(in crate::workspace) fn tab_from_window(
        &mut self,
        backwards: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Home is not mounted during first run. Cycle only the visible
        // controls instead of redirecting focus to its hidden region.
        if self.welcome.is_some() {
            ui::cycle(window, cx, None, backwards);
            return;
        }
        let from = self.note_region_focus(window, cx);
        if self.window.focus.is_focused(window) && self.showing_overview(cx) {
            let home = self.focus_regions.home().clone();
            window.focus(&home, cx);
            ui::cycle(window, cx, Some(&home), backwards);
            if home.contains_focused(window, cx) {
                return;
            }
            window.focus(&self.window.focus, cx);
        }
        let regions = self.regions(cx);
        ui::cycle(window, cx, None, backwards);
        let to = self.region_index(&regions, window, cx);
        if let Some(sidebar::focus_regions::FocusEffect::Focus(editor)) =
            sidebar::focus_regions::FocusRegions::tab_into_editor(&regions, from, to, backwards)
        {
            window.focus(&editor, cx);
        }
        if self.sidebar.temporary() && !self.focus_regions.sidebar().contains_focused(window, cx) {
            self.sidebar.dismiss();
            cx.notify();
        }
    }
}
