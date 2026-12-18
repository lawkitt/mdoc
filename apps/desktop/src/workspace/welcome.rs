//! The welcome (#1437, #1357 decision 11): two pages on a fresh profile.
//! The first says what mdoc does and reads the key, which may bring the
//! macOS dialog; the Vault then gets the sample. The second offers the
//! detection model now or later. Then Home.

mod text;
mod view;

use super::Workspace;
use gpui::{Context, Window};

/// Where the welcome stands.
#[derive(Default)]
pub(in crate::workspace) struct Welcome {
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
        if self.vault.needs_key() && self.unlock_vault(window, cx).is_err() {
            if let Some(welcome) = self.welcome.as_mut() {
                welcome.denied = true;
            }
            cx.notify();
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
            welcome.page = 2;
            welcome.denied = false;
        }
        cx.notify();
    }

    /// Page 2's Back.
    pub(in crate::workspace) fn welcome_back(&mut self, cx: &mut Context<Self>) {
        if let Some(welcome) = self.welcome.as_mut() {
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
    }
}
