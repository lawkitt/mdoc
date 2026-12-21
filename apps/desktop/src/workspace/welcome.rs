//! The welcome (#1437, #1357 decision 11): two pages on a fresh profile.
//! The first says what mdoc does and reads the key, which may bring the
//! macOS dialog; the Vault then gets the sample. The second offers the
//! detection model now or later. Then Home.

mod text;
mod view;

use super::Workspace;
use gpui::{Context, InteractiveElement, Window};

/// While the welcome shows, the window's own commands stop at its root:
/// nothing opens, imports or moves behind it (review of #1925, finding 5).
/// Quit and the theme still work.
pub(in crate::workspace) fn guard<E: InteractiveElement>(
    root: E,
    cx: &mut Context<Workspace>,
) -> E {
    macro_rules! stop {
        ($root:expr, $($action:ty),* $(,)?) => {
            $root$(.capture_action(cx.listener(|this: &mut Workspace, _: &$action, _, cx| {
                if this.welcome.is_some() {
                    cx.stop_propagation();
                }
            })))*
        };
    }
    stop!(
        root,
        super::New,
        super::Open,
        super::Import,
        super::Close,
        super::Settings,
        super::SwitchDocument,
        super::SwitchDocumentBack,
        super::ToggleSidebar,
        super::ToggleFocus,
        super::ToggleNotices,
        super::OpenProject,
        super::NewProject,
        super::PasteAiResponse,
        super::PseudonymizeClipboard,
        super::RestoreClipboard,
        super::AddDocumentToProject,
        super::MoveToProject,
        super::MoveToNewProject,
        super::palette::OpenPalette,
        super::home::PasteAsNewTab,
        super::Back,
        super::Forward,
    )
}

/// Where the welcome stands.
pub(in crate::workspace) struct Welcome {
    pub(in crate::workspace) languages_open: bool,
    menu_language: crate::i18n::Language,
    language_button: gpui::FocusHandle,
    continue_button: gpui::FocusHandle,
    scroll: gpui::ScrollHandle,
    /// 1 or 2.
    pub(in crate::workspace) page: u8,
    /// macOS's dialog was declined: page 1 says so, with Try again.
    pub(in crate::workspace) denied: bool,
    /// Bytes the detection model still needs, read once: none, and there is
    /// no second page.
    pub(in crate::workspace) model: u64,
}

fn model_bytes() -> u64 {
    let pending = crate::app::models::pending(mdoc_store::settings::Model::Pii(Default::default()));
    pending.model + pending.runtime
}

impl Workspace {
    /// Show the welcome from its first page.
    pub(in crate::workspace) fn start_welcome(&mut self, cx: &mut Context<Self>) {
        self.welcome = Some(Welcome {
            page: 1,
            denied: false,
            model: model_bytes(),
            languages_open: false,
            menu_language: crate::i18n::Language::active(),
            scroll: gpui::ScrollHandle::new(),
            language_button: cx.focus_handle().tab_stop(true),
            continue_button: cx.focus_handle().tab_stop(true),
        });
        cx.notify();
    }

    /// Page 1's Continue: read the key if it waits, give a new Vault the
    /// sample, and go on. A declined dialog stays here.
    pub(in crate::workspace) fn welcome_continue(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Commit the welcome's language to the native menus once on
        // Continue, rather than rebuilding them for each arrow key.
        if let Some(welcome) = self.welcome.as_mut() {
            welcome.languages_open = false;
            let language = crate::i18n::Language::active();
            if welcome.menu_language != language {
                welcome.menu_language = language;
                let views = self.live_view_items(cx);
                cx.defer(move |cx| crate::commands::menus::set_live_views(&views, cx));
            }
        }
        if self.vault.needs_key() && self.unlock_vault(window, cx).is_err() {
            if let Some(welcome) = self.welcome.as_mut() {
                welcome.denied = true;
            }
            cx.notify();
            return;
        }
        // The Vault didn't open for another reason: Home shows why, and the
        // welcome comes back on the next launch.
        if self.vault.vault().is_none() {
            self.welcome = None;
            self.show_home(window, cx);
            return;
        }
        // The Vault's writer keeps it: an empty Vault only (ADR 0130).
        self.document_writer.next_op += 1;
        let target = super::saving::document_writer::Target::Op(self.document_writer.next_op);
        self.queue_write(target, super::saving::autosave::Write::Sample, window, cx);
        // The model already here: nothing to offer, so Home.
        if self
            .welcome
            .as_ref()
            .is_some_and(|welcome| welcome.model == 0)
        {
            self.finish_welcome(false, window, cx);
            return;
        }
        if let Some(welcome) = self.welcome.as_mut() {
            welcome.scroll.set_offset(Default::default());
            window.focus(&self.window.focus, cx);
            welcome.page = 2;
            welcome.denied = false;
        }
        cx.notify();
    }

    /// Page 2's Back.
    pub(in crate::workspace) fn welcome_back(&mut self, cx: &mut Context<Self>) {
        if let Some(welcome) = self.welcome.as_mut() {
            welcome.scroll.set_offset(Default::default());
            welcome.page = 1;
        }
        cx.notify();
    }

    /// Page 2's Download now or Not now: the welcome is done for good, and
    /// Home shows.
    pub(in crate::workspace) fn finish_welcome(
        &mut self,
        download: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if download {
            let model = mdoc_store::settings::Model::Pii(Default::default());
            self.settings
                .update(cx, |settings, cx| settings.setup(model, false, cx));
        }
        self.welcome = None;
        let _ = self.update_general(|general| general.welcomed = true, cx);
        self.show_home(window, cx);
        // Files mdoc was opened with waited for the welcome.
        for (paths, project) in std::mem::take(&mut self.tabs.pending_open) {
            self.open_paths_into(paths, project, window, cx);
        }
    }
}
