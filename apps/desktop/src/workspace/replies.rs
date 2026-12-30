//! Saved AI Replies: a reply pasted by Paste AI Reply is saved through the Vault as received
//! (`receive_reply`: a Project's document gives the Project's reply, an
//! Unfiled one its own), and the Reply page shows a saved reply restored
//! from the names it was read with as they are now. The page is rebuilt
//! from the Vault each time it shows; no restored text is kept.
//!
//! Its actions, its view and its words each have their file.
use gpui::{Entity, FocusHandle};
use mdoc_session::text::RestoredReply;
use mdoc_vault::{Reply, Vault, VaultError};

mod actions;
mod assign;
pub(super) mod text;
mod view;

pub(super) use assign::AliasMenu;

pub(super) use view::reply_detail;

/// View state only: never serialized, cleared on any other destination.
pub(super) struct ReplyPage {
    id: String,
    loaded: Result<Reply, String>,
    editor: Entity<mdoc_editor::EditorState>,
    restored: RestoredReply,
    /// It restores nothing, and no alias left its document or Project yet.
    before_a_copy: bool,
    /// The editor shows `restored`.
    drawn: bool,
    /// The unresolved token Next unrecognized moves to after the last.
    next: usize,
    /// "Copied" shows on Copy reply until this ends; leaving the page
    /// drops it.
    copied: Option<gpui::Task<()>>,
    scroll: gpui::ScrollHandle,
    copy_focus: FocusHandle,
    next_focus: FocusHandle,
    promote_focus: FocusHandle,
    delete_focus: FocusHandle,
    text_focus: FocusHandle,
    /// A click on an alias opens its menu.
    _clicks: gpui::Subscription,
}

impl ReplyPage {
    #[cfg(test)]
    pub(super) fn editor(&self) -> &Entity<mdoc_editor::EditorState> {
        &self.editor
    }
    pub(super) fn id(&self) -> &str {
        &self.id
    }

    /// The restored text as the page shows it.
    #[cfg(test)]
    pub(super) fn restored(&self) -> &RestoredReply {
        &self.restored
    }

    /// Whether it says why it shows no reply.
    #[cfg(test)]
    pub(super) fn failed(&self) -> bool {
        self.loaded.is_err()
    }

    /// Whether it says that nothing was copied for AI yet.
    #[cfg(test)]
    pub(super) fn before_a_copy(&self) -> bool {
        self.before_a_copy
    }

    /// "N values restored · M unrecognized".
    pub(super) fn summary(&self) -> String {
        let restored = &self.restored;
        text::restored(restored.values as usize, restored.unrecognised as usize)
    }
}

/// Reply `id` as stored now, and as the user reads it.
pub(in crate::workspace) fn read(
    vault: &Vault,
    id: &str,
) -> Result<(Reply, RestoredReply), VaultError> {
    let (reply, mut known) = vault.open_reply(id)?;
    let restored = RestoredReply::of(&mut known, &reply.open());
    Ok((reply, restored))
}
