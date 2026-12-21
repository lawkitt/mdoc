//! Saved replies' actions: saving a reply from its box or Paste AI Reply,
//! showing, refreshing, copying, promoting and deleting it on the Reply page.
use crate::workspace::replies::{ReplyPage, ReplySave, reply_detail, text, unrestored};
use crate::workspace::{
    Workspace,
    saving::autosave::Write,
    saving::document_writer::Target,
    sidebar::navigation::{Arrival, Stop},
};
use crate::{document::DocumentView, review::SavedReplyRow, ui::style};
use gpui::{Context, Entity, PromptLevel, Window, prelude::*};
use mdoc_pii::restore::RestoredText;
use mdoc_store::document_id::VaultId;
use mdoc_vault::{Reply, ReplyOwner, SharedFrom, TableReplies, Vault, VaultError};

impl Workspace {
    /// The reply in tab `tab`'s box settled, or Open reply asked for it:
    /// save it, and show it when `open`. At the head of the queue its
    /// document is written first, names and text, so its aliases bind to
    /// the names the Vault holds (ADR 0130).
    pub(in crate::workspace) fn queue_box_save(
        &mut self,
        tab: u64,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tab_document(tab, cx).is_none() {
            // A pasted document becomes one at its first write; the box's
            // reply is saved with the next change after that.
            if open {
                self.notices
                    .post(crate::i18n::t(text::NOT_IN_MDOC_OPEN).to_string());
                cx.notify();
            }
            return;
        }
        // What it shows until then reads by the document's latest handoffs.
        if let (Some(view), Some(vault)) = (self.tab_view(tab), self.vault.vault().cloned()) {
            self.read_box_votes(&view, &vault, cx);
        }
        // Only the box's latest save waits; it reads the box when it runs.
        let save = ReplySave::Box { tab, open };
        self.queue_write(Target::Reply(tab), Write::Reply(save), window, cx);
    }

    /// Paste AI Reply in tab `tab`: save `markdown`, its document written
    /// first at the head of the queue, then show it.
    pub(in crate::workspace) fn queue_pasted_reply(
        &mut self,
        tab: u64,
        markdown: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = self.tab_document(tab, cx) else {
            self.notices
                .post(crate::i18n::t(text::NOT_IN_MDOC_PASTE).to_string());
            cx.notify();
            return;
        };
        // Its aliases are the document's as it shows them; a move waiting
        // to run would read them in another mapping.
        if self.projects.moving.contains(&document) {
            self.notices.post(crate::i18n::t(text::MOVING).to_string());
            cx.notify();
            return;
        }
        let title = self.tab_view(tab).map_or_else(String::new, |view| {
            let name = view.read(cx).display_name();
            name.strip_suffix(".md").unwrap_or(&name).to_string()
        });
        let save = ReplySave::Pasted {
            tab,
            document,
            title: text::reply_to(title),
            markdown,
        };
        self.document_writer.next_op += 1;
        let target = Target::Op(self.document_writer.next_op);
        self.queue_write(target, Write::Reply(save), window, cx);
    }

    /// Queue the reply in tab `tab`'s box when it changed since it was last
    /// saved; it is read when its save runs.
    pub(in crate::workspace) fn queue_box_reply(
        &mut self,
        tab: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.tab_view(tab) else {
            return;
        };
        if view.read(cx).reply.unsaved().is_none()
            // One waiting saves whatever the box holds when it runs.
            || self.document_writer.has(&Target::Reply(tab))
            || self.tab_document(tab, cx).is_none()
            || self.vault.vault().is_none()
        {
            return;
        }
        let save = ReplySave::Box { tab, open: false };
        self.queue_write(Target::Reply(tab), Write::Reply(save), window, cx);
    }

    /// Why tab `tab`'s names are not in the Vault as it shows them, when
    /// they are not: a reply bound now would miss them.
    fn names_unsaved(&self, tab: u64, cx: &Context<Self>) -> Option<&'static str> {
        let view = self.tab_view(tab)?;
        let view = view.read(cx);
        view.unsaved(cx)
            .then_some(crate::i18n::t(text::DOCUMENT_NAMES_UNSAVED))
    }

    /// Save a reply at the head of the writer's queue, after what its
    /// document shows: its names, then its text.
    pub(in crate::workspace) fn run_reply_save(
        &mut self,
        save: ReplySave,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(vault) = self.vault.vault().cloned() else {
            return;
        };
        let tab = match &save {
            ReplySave::Box { tab, .. } | ReplySave::Pasted { tab, .. } => *tab,
        };
        let moving =
            (self.tab_document(tab, cx)).is_some_and(|d| self.projects.moving.contains(&d));
        if !moving && let Err(error) = self.write_tab_now(tab, &vault, cx) {
            self.tabs.unsaved.insert(tab);
            let open = match &save {
                ReplySave::Box { open, .. } => *open,
                ReplySave::Pasted { .. } => true,
            };
            let waits =
                open || self.tabs.closing_after_write.contains(&tab) || self.quit_flow.quitting();
            if waits {
                self.reply_failed(Some(tab), text::document_not_saved_first(error), window, cx);
            }
            return;
        }
        let (id, open) = match save {
            ReplySave::Box { tab, open } => {
                // A move of it saved the box first, where it was pasted
                // (`run_op`); it loads again with its new aliases.
                if (self.tab_document(tab, cx)).is_some_and(|d| self.projects.moving.contains(&d)) {
                    return;
                }
                (
                    self.save_box(tab, open, &vault, window, cx).ok().flatten(),
                    open,
                )
            }
            ReplySave::Pasted {
                tab,
                document,
                title,
                markdown,
            } => {
                let from = SharedFrom::Document(document.as_str().to_string());
                let id = match self.names_unsaved(tab, cx) {
                    Some(why) => {
                        self.reply_failed(None, text::paste_it_again(why), window, cx);
                        None
                    }
                    None => match vault.save_shared_reply(&from, title, None, markdown) {
                        Ok(reply) => Some(reply.id),
                        Err(error) => {
                            self.reply_failed(None, error.to_string(), window, cx);
                            None
                        }
                    },
                };
                (id, true)
            }
        };
        self.refresh_saved_replies(cx);
        if let Some(id) = id
            && open
        {
            self.open_reply(&id, window, cx);
        }
        cx.notify();
    }

    /// Save tab `tab`'s box reply, unsaved, as a reply to text shared from
    /// its document where it is now: run as a save comes up, and by a move
    /// of its document before it moves, so a draft is read where it was
    /// pasted, never where the move takes it (#1774, #1781). The reply's
    /// id, saved or kept; why, when a draft the box holds was not saved.
    pub(in crate::workspace) fn save_box(
        &mut self,
        tab: u64,
        open: bool,
        vault: &Vault,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Option<String>, String> {
        let (Some(view), Some(document)) = (self.tab_view(tab), self.tab_document(tab, cx)) else {
            return Ok(None);
        };
        let (saved, unsaved, title) = view.read_with(cx, |view, _| {
            let name = view.display_name();
            let stem = name.strip_suffix(".md").unwrap_or(&name).to_string();
            (
                view.reply.saved_id(),
                view.reply.unsaved(),
                text::reply_to(stem),
            )
        });
        let unready = unsaved.as_ref().and_then(|_| self.names_unsaved(tab, cx));
        match unsaved {
            None => Ok(saved),
            Some(_) if unready.is_some() => {
                // Left unsaved for its next save, unless something
                // waits on it now.
                let why = unready.unwrap_or_default().to_string();
                if open || self.tabs.closing_after_write.contains(&tab) || self.quit_flow.quitting()
                {
                    self.reply_failed(Some(tab), why.clone(), window, cx);
                }
                Err(why)
            }
            Some((markdown, revision)) => {
                let from = SharedFrom::Document(document.as_str().to_string());
                // One fill of the box makes one reply, its id kept
                // across edits: a document promoted from it still
                // finds it. Deleted meanwhile, it is saved anew.
                let change = view.read_with(cx, |view, _| view.reply.change());
                let updated = match &saved {
                    Some(old) => {
                        let (title, markdown) = (title.clone(), markdown.clone());
                        match vault.update_shared_reply(old, &from, title, markdown, change) {
                            Err(VaultError::NotFound { .. }) => None,
                            result => Some(result),
                        }
                    }
                    None => None,
                };
                let result = updated
                    .unwrap_or_else(|| vault.save_shared_reply(&from, title, None, markdown));
                match result {
                    Ok(reply) => {
                        view.update(cx, |view, _| view.reply.mark_saved(&reply, revision));
                        // Edited in place: its page shows it as saved,
                        // which is what Promote takes.
                        if let Some(page) = self.reply_page.as_mut()
                            && page.id == reply.id
                        {
                            page.loaded = Ok(reply.clone());
                            page.made_from = None;
                            self.refresh_reply_page(cx);
                        }
                        Ok(Some(reply.id))
                    }
                    Err(error) => {
                        self.reply_failed(Some(tab), error.to_string(), window, cx);
                        Err(error.to_string())
                    }
                }
            }
        }
    }

    /// The exit records `view`'s document's place reads a reply by, as
    /// the Vault holds them now: its box reads a new token by them (#1955
    /// decision 9). Ones that can't be read restore no new token.
    fn read_box_votes(&self, view: &Entity<DocumentView>, vault: &Vault, cx: &mut Context<Self>) {
        let document = view.read_with(cx, |view, _| view.session.document.vault.clone());
        if let Some(document) = document {
            let from = SharedFrom::Document(document.as_str().to_string());
            let votes = vault.reply_votes(&from).unwrap_or_default();
            view.update(cx, |view, cx| {
                view.reply.set_votes(votes);
                cx.notify();
            });
        }
    }

    /// Every open box reads its document's votes again: a copy for AI or
    /// a move changed what a Project's documents handed out (#1781). An
    /// empty box too: a reply pasted into it reads by those votes until
    /// its save settles.
    pub(crate) fn refresh_box_votes(&mut self, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.vault().cloned() else {
            return;
        };
        let views: Vec<_> = (self.tabs.iter())
            .filter_map(|tab| tab.view().cloned())
            .collect();
        for view in views {
            self.read_box_votes(&view, &vault, cx);
        }
    }

    /// `view`'s box reads its saved reply again, with its owner's table, as
    /// the Vault holds them now: its document moved, a Who is gave a token
    /// its name, or another handle changed the table. One deleted since is
    /// gone from the box as a deletion here takes it.
    pub(in crate::workspace) fn reread_box_reply(
        &mut self,
        view: &Entity<DocumentView>,
        cx: &mut Context<Self>,
    ) {
        let Some(vault) = self.vault.vault().cloned() else {
            return;
        };
        self.read_box_votes(view, &vault, cx);
        let Some(saved) = view.read_with(cx, |view, _| view.reply.saved_id()) else {
            return;
        };
        match vault.reply_names(&saved) {
            Ok((reply, table)) => view.update(cx, |view, cx| {
                view.reread_reply(reply, &table);
                cx.notify();
            }),
            Err(VaultError::NotFound { .. }) => self.reply_gone(view, &saved, cx),
            // Its next save says why.
            Err(_) => {}
        }
    }

    /// Reply `id` is deleted: in `view`'s box its text stays, unsaved, where
    /// its document's table is the one it came from. Any other box empties:
    /// its aliases would read as someone else's there (#1892).
    fn reply_gone(&mut self, view: &Entity<DocumentView>, id: &str, cx: &mut Context<Self>) {
        if !view.read(cx).reply.read_elsewhere(id) {
            view.update(cx, |view, cx| {
                view.reply.forget_saved(id);
                cx.notify();
            });
            return;
        }
        let (view, id, window) = (view.clone(), id.to_owned(), self.window.window_handle);
        cx.defer(move |cx| {
            let _ = cx.update_window(window, |_, window, cx| {
                view.update(cx, |view, cx| {
                    if view.reply.read_elsewhere(&id) {
                        view.empty_reply(window, cx);
                    }
                });
            });
        });
    }

    /// A reply could not be saved: say why. A box keeps its text, and a
    /// close or quit waiting for it stops, as for a document write.
    fn reply_failed(
        &mut self,
        tab: Option<u64>,
        why: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.notices.post(text::could_not_save(why));
        if let Some(tab) = tab {
            self.tabs.closing_after_write.remove(&tab);
        }
        if self.quit_flow.abandon() {
            Self::quit_cancelled(cx);
            crate::shelf::menu_bar::reveal_if_hidden(window, cx);
        }
    }

    /// Show saved reply `id` on the Reply page.
    pub(in crate::workspace) fn open_reply(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_reply_page(id, Arrival::Visit, window, cx);
    }

    pub(in crate::workspace) fn show_reply_page(
        &mut self,
        id: &str,
        arrival: Arrival,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(vault) = self.vault.vault().cloned() else {
            return;
        };
        if let Some(view) = self.active_view() {
            view.update(cx, |view, _| {
                view.active = false;
                view.pii.dismiss_popup();
            });
        }
        self.end_rename(true, cx);
        self.project_ui.list_open = false;
        self.project_ui.page = None;
        let theme = self.window.theme.get();
        let scroll = gpui::ScrollHandle::new();
        let editor = cx.new(|cx| {
            let mut editor = crate::document::new_editor(window, cx);
            editor.set_markdown_style(style::markdown_style(theme), cx);
            editor.set_read_only(true, cx);
            editor.set_autoscroll(scroll.clone());
            // The restored reply holds originals.
            editor.set_copy_metadata(Some(crate::review::restored_clipboard::TAG.into()));
            editor
        });
        let clicks = cx.subscribe_in(&editor, window, |this, _, event, window, cx| {
            match event {
                mdoc_editor::EditorEvent::ActivateAnnotation(id) => {
                    this.page_alias_clicked(*id, window, cx);
                }
                // Only an address the AI wrote as it is: a restored name in
                // one would go to the site.
                mdoc_editor::EditorEvent::OpenLink(src) => {
                    let page = this.reply_page.as_ref();
                    let reply = page.and_then(|page| page.loaded.as_ref().ok());
                    if reply.is_some_and(|reply| reply.markdown.contains(src.as_str())) {
                        crate::document::link_card::open_web_link(src, cx);
                    }
                }
                _ => {}
            }
        });
        let focus = || cx.focus_handle().tab_index(0).tab_stop(true);
        let (copy_focus, next_focus, promote_focus, delete_focus) =
            (focus(), focus(), focus(), focus());
        self.reply_page = Some(ReplyPage {
            id: id.to_string(),
            loaded: vault.reply(id).map_err(|error| error.to_string()),
            editor,
            restored: RestoredText::default(),
            made_from: None,
            next: 0,
            copied: None,
            scroll,
            copy_focus: copy_focus.clone(),
            next_focus,
            promote_focus,
            delete_focus,
            _clicks: clicks,
        });
        self.refresh_reply_page(cx);
        self.note_destination(arrival, cx);
        window.defer(cx, move |window, cx| window.focus(&copy_focus, cx));
        cx.notify();
    }

    /// A click on the page's annotation `id`: an alias that restores no one
    /// offers the names it may be given in this reply (#1785).
    fn page_alias_clicked(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.reply_page.as_ref() else {
            return;
        };
        let Some(alias) = crate::review::unresolved_alias(&page.restored, id) else {
            return;
        };
        let Some(bounds) = page.editor.read(cx).annotation_bounds(id) else {
            return;
        };
        let at = gpui::point(bounds.left(), bounds.bottom() + gpui::px(4.));
        let reply = page.id.clone();
        self.open_alias_menu(reply, alias, at, window, cx);
    }

    /// Reply `reply` as stored now, restored: its tokens read against its
    /// owner's table, its Markdown, its tokens and that table as one
    /// moment's.
    pub(in crate::workspace) fn restored_reply(
        &self,
        reply: &Reply,
    ) -> Result<(Reply, RestoredText), VaultError> {
        let Some(vault) = self.vault.vault() else {
            return Ok((reply.clone(), unrestored(&reply.markdown)));
        };
        let (reply, table) = vault.reply_names(&reply.id)?;
        let restored = table.restore_reply(&reply);
        Ok((reply, restored))
    }

    /// Restore the shown reply again when it or the names it binds changed.
    pub(in crate::workspace) fn refresh_reply_page(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.reply_page.as_ref() else {
            return;
        };
        let Ok(reply) = &page.loaded else {
            return;
        };
        let (reply, restored) = match self.restored_reply(reply) {
            Ok(read) => read,
            // Its owner is gone: nothing restores.
            Err(_) => (reply.clone(), unrestored(&reply.markdown)),
        };
        if page.made_from.as_ref() == Some(&restored) {
            return;
        }
        let theme = self.window.theme.get();
        let marks = crate::review::reply_marks(&restored, theme);
        let page = self.reply_page.as_mut().unwrap();
        let text = restored.text.clone();
        page.editor.update(cx, |editor, cx| {
            if editor.text() != text {
                editor.set_text(text, cx);
            }
            let revision = editor.revision();
            editor.set_annotations(revision, marks, cx);
        });
        page.next = page.next.min(restored.unresolved.len());
        page.made_from = Some(restored.clone());
        page.restored = restored;
        page.loaded = Ok(reply);
        cx.notify();
    }

    /// Copy reply: the restored text, marked as restored.
    pub(in crate::workspace) fn copy_saved_reply(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.reply_page.as_mut() else {
            return;
        };
        if page.loaded.is_err() {
            return;
        }
        crate::app::clipboard::write(
            cx,
            crate::review::restored_clipboard::item(page.restored.text.clone()),
        );
        // A new copy restarts it, as the document's Copied does.
        page.copied = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(crate::document::COPIED_FOR)
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(page) = this.reply_page.as_mut() {
                    page.copied = None;
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Next unrecognized: reveal the next unresolved token, wrapping.
    pub(in crate::workspace) fn next_saved_unrecognised(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.reply_page.as_mut() else {
            return;
        };
        let tokens = &page.restored.unresolved;
        if tokens.is_empty() {
            return;
        }
        let at = page.next % tokens.len();
        page.next = at + 1;
        let range = tokens[at].clone();
        let id = crate::review::UNRESOLVED_ID | range.start as u64;
        page.editor.update(cx, |editor, cx| {
            editor.set_active_annotation(Some(id), cx);
            editor.reveal_offset(range.start, cx);
        });
        cx.notify();
    }

    /// Promote to Document: the shown reply, restored, becomes a new
    /// document in its place once the window's Project names are written,
    /// so it restores with the names the page shows; it then opens.
    pub(in crate::workspace) fn promote_saved_reply(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.reply_page.as_ref() else {
            return;
        };
        if page.loaded.is_err() {
            return;
        }
        let id = page.id.clone();
        self.promote_reply(id, window, cx);
    }

    /// Promote to Document for saved reply `id`, from its menu or its page.
    pub(in crate::workspace) fn promote_reply(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.vault.vault().is_none() {
            return;
        }
        self.document_writer.next_op += 1;
        let target = Target::Op(self.document_writer.next_op);
        self.queue_write(target, Write::Promote(id), window, cx);
    }

    /// A reply's menu (#1431), the same from its row's ⋯ and right-click.
    pub(in crate::workspace) fn reply_menu_list(
        &self,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Vec<crate::ui::MenuItem> {
        use crate::ui::{Icon, MenuItem};
        let workspace = cx.entity().downgrade();
        let act = |f: fn(&mut Self, String, &mut Window, &mut Context<Self>)| {
            let (workspace, id) = (workspace.clone(), id.to_string());
            move |window: &mut Window, cx: &mut gpui::App| {
                workspace
                    .update(cx, |this, cx| f(this, id.clone(), window, cx))
                    .ok();
            }
        };
        vec![
            MenuItem::new(
                "reply-action-open",
                Icon::Reply,
                crate::workspace::text::OPEN,
                0,
                act(|this, id, window, cx| this.open_reply(&id, window, cx)),
            ),
            MenuItem::new(
                "reply-action-promote",
                Icon::FilePlus,
                text::PROMOTE_TO_DOCUMENT,
                0,
                act(Self::promote_reply),
            ),
            MenuItem::new(
                "reply-action-delete",
                Icon::Trash,
                text::DELETE_REPLY,
                9,
                act(|this, id, window, cx| this.confirm_delete_reply(&id, window, cx)),
            )
            .destructive(),
        ]
    }

    /// Promote reply `id` at the head of the writer's queue and open the
    /// document it made; the reply stays.
    pub(in crate::workspace) fn run_promote(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The companion's Save as document says how it ended: not saved,
        // unless the promotion below succeeds.
        self.ai.project.reply_not_saved(id);
        crate::shelf::menu_bar::companion_changed(cx);
        let Some(vault) = self.vault.vault().cloned() else {
            return;
        };
        // The page restores with the window's Project: its open members'
        // names are folded in first, so the document restores the same way
        // there. Each change to it made before ran first, as its own write.
        let project = vault.reply(id).ok().and_then(|reply| match reply.owner {
            ReplyOwner::Project(project) => Some(project),
            ReplyOwner::Document(document) => vault.document(&document).ok()?.project,
        });
        if let Some(project) = project {
            // Its open members' names still being found count too.
            self.find_members_names_now(&[Some(project.clone())], cx);
        }
        let promoted = vault
            .promote_reply(id)
            .map_err(|error| error.to_string())
            .and_then(|document| {
                VaultId::parse(&document.id).ok_or_else(|| text::INVALID_ID.to_string())
            });
        match promoted {
            Ok(document) => {
                self.ai.project.reply_saved(id);
                // A quit waiting on the writer opens nothing more.
                if self.quit_flow.may_quit() {
                    self.open_vault_document(document, window, cx);
                }
            }
            Err(error) => {
                self.notices
                    .post(text::could_not_promote(crate::i18n::message(error)));
            }
        }
        cx.notify();
    }

    /// Delete…: ask, then delete saved reply `id`.
    pub(in crate::workspace) fn confirm_delete_reply(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(vault) = self.vault.vault() else {
            return;
        };
        let title = (vault.replies().into_iter())
            .find(|reply| reply.id == id)
            .map(|r| r.title);
        let answer = crate::ui::confirm_dialog::ask(
            PromptLevel::Critical,
            &text::delete_title(title.as_deref()),
            Some(crate::i18n::t(text::DELETE_DETAIL)),
            &[text::DELETE, crate::ui::text::CANCEL],
            window,
            cx,
        );
        let id = id.to_string();
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Some(0) {
                let _ = this.update_in(cx, |this, window, cx| {
                    this.delete_saved_reply(&id, window, cx)
                });
            }
        })
        .detach();
    }

    /// Delete saved reply `id` once the jobs before it are done.
    pub(in crate::workspace) fn delete_saved_reply(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.vault.vault().is_none() {
            return;
        }
        self.document_writer.next_op += 1;
        let target = Target::Op(self.document_writer.next_op);
        self.queue_write(target, Write::DeleteReply(id.to_string()), window, cx);
    }

    /// Delete saved reply `id` at the head of the writer's queue.
    pub(in crate::workspace) fn run_delete_reply(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(vault) = self.vault.vault().cloned() else {
            return;
        };
        match vault.delete_reply(id) {
            Ok(()) | Err(VaultError::NotFound { .. }) => {}
            Err(error) => {
                self.notices.post(text::could_not_delete(error));
                cx.notify();
                return;
            }
        }
        // A box that saved it starts a new reply with its next change.
        for view in (self.tabs.iter())
            .filter_map(|tab| tab.view().cloned())
            .collect::<Vec<_>>()
        {
            self.reply_gone(&view, id, cx);
        }
        self.navigation.forget(&Stop::Reply(id.to_string()));
        if self.reply_page.as_ref().is_some_and(|page| page.id == id) {
            self.reply_page = None;
            self.show_home_as(Arrival::Replace, window, cx);
        }
        self.refresh_saved_replies(cx);
        cx.notify();
    }

    /// Each live document's "Saved replies" in Share: its Project's while it
    /// is in one, its own while Unfiled, newest first.
    pub(in crate::workspace) fn refresh_saved_replies(&mut self, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.vault().cloned() else {
            return;
        };
        let titles: std::collections::HashMap<String, String> = (vault.documents().into_iter())
            .map(|summary| (summary.id, summary.title))
            .collect();
        let tabs: Vec<_> = (self.tabs.iter())
            .filter_map(|tab| Some((tab.id(), tab.view()?.clone())))
            .collect();
        let saved: std::collections::HashSet<String> = (vault.replies().into_iter())
            .map(|reply| reply.id)
            .collect();
        for (tab, view) in tabs {
            // A promoted document's reply may have been deleted since.
            view.update(cx, |view, cx| {
                if let Some(from) = view.from_reply.as_mut() {
                    let gone = !saved.contains(&from.id);
                    if from.gone != gone {
                        from.gone = gone;
                        cx.notify();
                    }
                }
            });
            let Some(document) = self.tab_document(tab, cx) else {
                continue;
            };
            let project = view.read(cx).project.link().map(|link| link.id.clone());
            let replies = match &project {
                Some(project) => vault.project_replies(project),
                None => vault.document_replies(document.as_str()),
            };
            let rows: Vec<_> = (replies.into_iter())
                .map(|reply| SavedReplyRow {
                    detail: reply_detail(
                        &reply.owner,
                        reply.source_app.as_deref(),
                        reply.created,
                        &titles,
                    ),
                    id: reply.id,
                    title: reply.title,
                })
                .collect();
            view.update(cx, |view, cx| {
                if view.saved_replies != rows {
                    view.saved_replies = rows;
                    cx.notify();
                }
            });
        }
    }

    /// Show the open reply as saved on `seconds` (renders keep one date).
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(in crate::workspace) fn fix_reply_date(&mut self, seconds: u64) {
        if let Some(Ok(reply)) = self.reply_page.as_mut().map(|page| page.loaded.as_mut()) {
            reply.created = seconds;
        }
    }

    /// Focus the shown reply's Promote to Document (renders).
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(in crate::workspace) fn focus_reply_promote(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(page) = self.reply_page.as_ref() {
            window.focus(&page.promote_focus, cx);
        }
    }

    /// The reply page's title for Back and Forward.
    pub(in crate::workspace) fn reply_title(&self, id: &str) -> Option<String> {
        let vault = self.vault.vault()?;
        (vault.replies().into_iter())
            .find(|reply| reply.id == id)
            .map(|reply| reply.title)
    }

    /// Whether saved reply `id` still exists.
    pub(in crate::workspace) fn reply_exists(&self, id: &str) -> bool {
        self.vault
            .vault()
            .is_some_and(|vault| vault.replies().iter().any(|reply| reply.id == id))
    }

    /// The Reply page shows a reply that is gone (its Project was deleted):
    /// show Home in its place, and Back no longer stops there.
    pub(in crate::workspace) fn drop_gone_reply_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.reply_page.as_ref().map(|page| page.id.clone()) else {
            return;
        };
        if self.reply_exists(&id) {
            return;
        }
        self.navigation.forget(&Stop::Reply(id));
        self.reply_page = None;
        self.show_home_as(Arrival::Replace, window, cx);
    }

    /// What the Reply page says of `reply`'s place: every document's title
    /// by id, and its Project's name, or Unfiled.
    pub(in crate::workspace) fn reply_place(
        &self,
        reply: &Reply,
    ) -> (std::collections::HashMap<String, String>, Option<String>) {
        let titles: std::collections::HashMap<String, String> = (self.vault.vault())
            .map(|vault| {
                (vault.documents().into_iter())
                    .map(|summary| (summary.id, summary.title))
                    .collect()
            })
            .unwrap_or_default();
        let place = match &reply.owner {
            ReplyOwner::Project(id) => {
                (self.projects.project(id).map(|p| p.name.clone())).or_else(|| {
                    let vault = self.vault.vault()?;
                    (vault.projects().into_iter())
                        .find(|project| project.id == *id)
                        .map(|project| project.name)
                })
            }
            ReplyOwner::Document(id) => {
                let project = (self.vault.vault())
                    .and_then(|vault| vault.documents().into_iter().find(|s| s.id == *id))
                    .and_then(|summary| summary.project);
                match project.and_then(|id| self.projects.project(&id)) {
                    Some(project) => Some(project.name.clone()),
                    None => Some(text::UNFILED.to_string()),
                }
            }
        };
        (titles, place)
    }
}
