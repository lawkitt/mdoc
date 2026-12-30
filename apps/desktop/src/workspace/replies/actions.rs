//! Saved replies' actions: saving a reply from Paste AI Reply,
//! showing, refreshing, copying, promoting and deleting it on the Reply page.
use crate::workspace::replies::{ReplyPage, read, text};
use crate::workspace::{
    Workspace,
    sidebar::navigation::{Arrival, Stop},
};
use crate::{review::SavedReplyRow, ui::style};
use gpui::{Context, PromptLevel, Window, prelude::*};
use mdoc_session::text::RestoredReply;
use mdoc_store::document_id::{DocumentId, VaultId};
use mdoc_vault::{Reply, ReplyOwner, SharedFrom, VaultError};

impl Workspace {
    /// Paste AI Reply in tab `tab`: save `markdown`, then show it.
    pub(in crate::workspace) fn paste_reply(
        &mut self,
        tab: u64,
        markdown: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(view), Some(vault)) = (self.tab_view(tab), self.vault.vault().cloned()) else {
            return;
        };
        let made = view.update(cx, |view, cx| view.make_record(cx));
        let (document, title) = view.read_with(cx, |view, _| {
            let document = view.pii.open().id().map(str::to_owned);
            (document, text::reply_title(&view.display_name()))
        });
        let saved = match (made, document) {
            (Err(why), _) => Err(why),
            (Ok(()), None) => {
                self.notices
                    .post(crate::i18n::t(text::NOT_IN_MDOC_PASTE).to_string());
                cx.notify();
                return;
            }
            (Ok(()), Some(document)) => {
                let from = SharedFrom::Document(document);
                self.store_answered(&from, cx).and_then(|()| {
                    (vault.receive_reply(&from, title, None, markdown)).map_err(|e| e.to_string())
                })
            }
        };
        match saved {
            Ok((reply, _)) => {
                self.refresh_saved_replies(cx);
                self.open_reply(&reply.id, window, cx);
            }
            Err(why) => self.notices.post(text::could_not_save(why)),
        }
        cx.notify();
    }

    /// Restore Names in Clipboard in tab `tab`: `text`, which it holds.
    pub(in crate::workspace) fn restore_clipboard(
        &mut self,
        tab: u64,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.tab_view(tab) else {
            return;
        };
        let from = view.read(cx).pii.open().id().map(str::to_owned);
        let stored = from.map_or(Ok(()), |id| {
            self.store_answered(&SharedFrom::Document(id), cx)
        });
        view.update(cx, |view, cx| view.restore_in_clipboard(text, stored, cx));
    }

    /// Stores what waits in the open documents that an answer to `from` is
    /// read with: all of its Project, whose copies say whom an alias means.
    /// Whoever reads an answer calls this first: an Undo of a moment ago may
    /// have parted two who shared an alias, which the Vault doesn't know yet.
    pub(in crate::workspace) fn store_answered(
        &mut self,
        from: &SharedFrom,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let project = match from {
            SharedFrom::Project(id) => Some(id.clone()),
            SharedFrom::Document(id) => self.project_of(id),
        };
        let tabs = match (project, from) {
            (Some(project), _) => self.open_members(&project, cx),
            (None, SharedFrom::Document(id)) => (VaultId::parse(id).into_iter())
                .filter_map(|id| self.find_document(&DocumentId::Vault(id), None, cx))
                .collect(),
            (None, SharedFrom::Project(_)) => Vec::new(),
        };
        (tabs.into_iter()).try_for_each(|tab| self.write_tab_now(tab, cx))
    }

    /// The same for saved reply `id`.
    pub(in crate::workspace) fn store_answered_by(
        &mut self,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(vault) = self.vault.vault() else {
            return Ok(());
        };
        let reply = vault.reply(id).map_err(|error| error.to_string())?;
        // One to a document that has left the Project since is still read there.
        let from = match reply.owner {
            ReplyOwner::Project(id) => SharedFrom::Project(id),
            ReplyOwner::Document(id) => SharedFrom::Document(id),
        };
        self.store_answered(&from, cx)
    }

    /// Tells once what damaged or missing files lost.
    pub(in crate::workspace) fn tell_of_lost_files(&mut self, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.vault() else {
            return;
        };
        let lost = [
            (vault.lost_copies(), text::copies_lost as fn(&[String]) -> _),
            (vault.lost_names(), text::names_lost),
            (vault.missed_by_forget(), text::missed_by_forget),
        ];
        // One notice shows at a time.
        let told: Vec<String> = (lost.into_iter())
            .filter(|(titles, _)| !titles.is_empty())
            .map(|(titles, tell)| tell(&titles))
            .collect();
        if !told.is_empty() {
            self.notices.post(told.join("\n\n"));
            cx.notify();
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
        self.close_menus(window, cx);
        if let Some(view) = self.active_view() {
            view.update(cx, |view, _| {
                view.active = false;
                view.pii.dismiss_popup();
            });
        }
        self.end_rename(true, cx);
        self.project_ui.list_open = false;
        self.leave_project_page(window, cx);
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
        let (copy_focus, next_focus, promote_focus, delete_focus, text_focus) =
            (focus(), focus(), focus(), focus(), focus());
        self.reply_page = Some(ReplyPage {
            id: id.to_string(),
            loaded: vault.reply(id).map_err(|error| error.to_string()),
            editor,
            restored: RestoredReply::default(),
            before_a_copy: false,
            drawn: false,
            next: 0,
            copied: None,
            scroll,
            copy_focus: copy_focus.clone(),
            next_focus,
            promote_focus,
            delete_focus,
            text_focus,
            _clicks: clicks,
        });
        self.refresh_reply_page(cx);
        self.note_destination(arrival, cx);
        window.defer(cx, move |window, cx| window.focus(&copy_focus, cx));
        cx.notify();
    }

    /// A click on the page's annotation `id`: an alias offers the names it may
    /// be given in this reply (#1785), also one that restores the wrong name.
    fn page_alias_clicked(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.reply_page.as_ref() else {
            return;
        };
        let Some(start) = crate::review::mark_start(&page.restored, id) else {
            return;
        };
        let Some(bounds) = page.editor.read(cx).annotation_bounds(id) else {
            return;
        };
        let at = gpui::point(bounds.left(), bounds.bottom() + gpui::px(4.));
        self.open_alias_menu(start, at, window, cx);
    }

    /// A key on the page's text: the arrows go from name to name, and Return
    /// opens the menu of the one they are on.
    pub(super) fn page_text_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.reply_page.as_ref() else {
            return;
        };
        if event.keystroke.modifiers.modified() || !page.text_focus.is_focused(window) {
            return;
        }
        let mut marks: Vec<_> = crate::review::reply_marks(&page.restored, self.window.theme.get())
            .into_iter()
            .map(|mark| (mark.range.start, mark.id))
            .collect();
        marks.sort_unstable();
        let active = page.editor.read(cx).active_annotation();
        let at = marks.iter().position(|(_, id)| Some(*id) == active);
        let next = match event.keystroke.key.as_str() {
            "enter" if !event.is_held => {
                if let Some(at) = at {
                    self.page_alias_clicked(marks[at].1, window, cx);
                }
                return cx.stop_propagation();
            }
            "right" | "down" => at.map_or(0, |at| at + 1),
            "left" | "up" => at.map_or(0, |at| at.saturating_sub(1)),
            _ => return,
        };
        if let Some((start, id)) = marks.get(next).or(marks.last()).copied() {
            page.editor.update(cx, |editor, cx| {
                editor.set_active_annotation(Some(id), cx);
                editor.reveal_offset(start, cx);
            });
        }
        cx.stop_propagation();
    }

    /// Reads the shown reply again, and draws it where it or the names it has
    /// changed.
    pub(in crate::workspace) fn refresh_reply_page(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.reply_page.as_ref().map(|page| page.id.clone()) else {
            return;
        };
        let stored = self.store_answered_by(&id, cx);
        let (Some(page), Some(vault)) = (self.reply_page.as_mut(), self.vault.vault()) else {
            return;
        };
        let shown = stored.and_then(|()| read(vault, &id).map_err(|error| error.to_string()));
        let restored = match shown {
            Ok((reply, restored)) => {
                page.loaded = Ok(reply);
                restored
            }
            Err(error) => {
                page.loaded = Err(error);
                RestoredReply::default()
            }
        };
        let before_a_copy = restored.values == 0
            && (vault.open_reply(&page.id)).is_ok_and(|(_, known)| !known.any_copied());
        if page.drawn && page.restored == restored && page.before_a_copy == before_a_copy {
            return;
        }
        page.drawn = true;
        page.before_a_copy = before_a_copy;
        page.next = page.next.min(restored.unresolved.len());
        page.restored = restored;
        let marks = crate::review::reply_marks(&page.restored, self.window.theme.get());
        let text = page.restored.text.clone();
        page.editor.update(cx, |editor, cx| {
            if editor.text() != text {
                editor.set_text(text, cx);
            }
            let revision = editor.revision();
            editor.set_annotations(revision, marks, cx);
        });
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
        let range = tokens[at].range();
        let id = crate::review::UNRESOLVED_ID | range.start as u64;
        page.editor.update(cx, |editor, cx| {
            editor.set_active_annotation(Some(id), cx);
            editor.reveal_offset(range.start, cx);
        });
        cx.notify();
    }

    /// Promote to Document: the shown reply, restored, becomes a new
    /// document in its place, which opens.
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

    /// Promote to Document for saved reply `id`: the document it makes opens;
    /// the reply stays.
    pub(in crate::workspace) fn promote_reply(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(vault) = self.vault.vault().cloned() else {
            return;
        };
        let id = id.as_str();
        let promoted = (self.store_answered_by(id, cx))
            .and_then(|()| vault.promote_answer(id).map_err(|error| error.to_string()))
            .and_then(|document| {
                VaultId::parse(&document.id).ok_or_else(|| text::INVALID_ID.to_string())
            });
        // The companion's Save as document says how it ended.
        crate::shelf::menu_bar::companion_changed(cx);
        match promoted {
            Ok(document) => {
                self.ai.project.reply_saved(id);
                // A quit waiting on the writer opens nothing more.
                if self.quit_flow.may_quit() {
                    self.open_vault_document(document, window, cx);
                }
            }
            Err(error) => {
                self.ai.project.reply_not_saved(id);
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

    /// Delete saved reply `id`.
    pub(in crate::workspace) fn delete_saved_reply(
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
        // Home takes this stop first, not the one before it.
        if self.reply_page.as_ref().is_some_and(|page| page.id == id) {
            self.reply_page = None;
            self.show_home_as(Arrival::Replace, window, cx);
        }
        self.navigation.forget(&Stop::Reply(id.to_string()));
        self.refresh_saved_replies(cx);
        cx.notify();
    }

    /// Each live document’s saved replies: its Project's while it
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
                    document_title: match &reply.owner {
                        ReplyOwner::Document(id) => titles.get(id).cloned(),
                        ReplyOwner::Project(_) => None,
                    },
                    owner: reply.owner,
                    source_app: reply.source_app,
                    created: reply.created,
                    id: reply.id,
                    title: reply.title,
                    start: None,
                })
                .collect();
            view.update(cx, |view, cx| {
                view.saved_replies = rows;
                cx.notify();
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
