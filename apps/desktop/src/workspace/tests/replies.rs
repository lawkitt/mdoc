//! Saved AI Replies: saved through the Vault, never lost when a tab closes,
//! reopened restored by identity, and deleted with their Project.
use super::*;
use crate::workspace::PasteAiResponse;
use mdoc_pii::Category::Person;
use mdoc_vault::ReplyOwner;

/// Paste `reply` with Paste AI Reply in the active document; the saved
/// reply's id.
fn paste_reply(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, reply: &str) -> String {
    let view = active(tabs, cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(reply.into()));
    copy_text(&view, cx);
    view.update_in(cx, |view, window, cx| {
        view.paste_ai_response(&PasteAiResponse, window, cx)
    });
    cx.run_until_parked();
    shown_reply(tabs, cx).expect("Paste AI Reply shows the saved reply")
}

/// The id of the reply the Reply page shows.
fn shown_reply(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| Some(tabs.read(cx).reply_page.as_ref()?.id().to_string()))
}

/// The Reply page's restored text.
fn page_text(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        let page = tabs.read(cx).reply_page.as_ref().expect("the Reply page");
        page.restored().text.clone()
    })
}

/// The Done-when: a reply saved to an Unfiled document follows it into a
/// Project whose names give the same people other aliases. Reopened, after
/// a restart too, it restores the same people, though the reply's own
/// tokens and the document's text now say otherwise.
#[gpui::test]
fn a_reply_reopened_after_its_document_moved_restores_the_same_people(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
    cx.simulate_resize(size(px(1400.), px(850.)));
    // The Project calls Anna CLIENT and Boris TENANT.
    let member = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Anna Petrova leased to Boris Ivanov.",
        &[("Anna Petrova", Person), ("Boris Ivanov", Person)],
    );
    let project = new_project(&tabs, cx, member);
    rename(&tabs, cx, member, "PERSON_1", "CLIENT");
    rename(&tabs, cx, member, "PERSON_2", "TENANT");
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    // The Unfiled document calls them the other way round.
    let unfiled = open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        "Boris Ivanov wrote to Anna Petrova.",
        &[("Boris Ivanov", Person), ("Anna Petrova", Person)],
    );
    rename(&tabs, cx, unfiled, "PERSON_3", "CLIENT");
    rename(&tabs, cx, unfiled, "PERSON_4", "TENANT");
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(unfiled, cx).unwrap());
    let reply = "TENANT owes CLIENT the deposit.";
    let id = paste_reply(&tabs, cx, reply);
    let restored = "Anna Petrova owes Boris Ivanov the deposit.";
    assert_eq!(page_text(&tabs, cx), restored);
    let saved = vault(&tabs, cx).reply(&id).unwrap();
    assert_eq!(saved.owner, ReplyOwner::Document(document.as_str().into()));
    assert_eq!(saved.markdown, reply);

    tabs.update_in(cx, |tabs, window, cx| tabs.activate(unfiled, window, cx));
    move_tab(&tabs, cx, unfiled, Some(&project));
    cx.update(|_, cx| {
        let view = tabs
            .read(cx)
            .tabs
            .get(unfiled)
            .unwrap()
            .view()
            .unwrap()
            .clone();
        assert_eq!(
            view.read(cx).editor.read(cx).text(),
            "TENANT wrote to CLIENT.",
            "the move gave both people the Project's aliases"
        );
    });
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    cx.run_until_parked();
    assert_eq!(page_text(&tabs, cx), restored, "the same people");
    assert_eq!(vault(&tabs, cx).reply(&id).unwrap().markdown, reply);
    // The Project lists it now: it followed its document.
    let listed: Vec<_> = vault(&tabs, cx).project_replies(&project);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, id);

    // After a restart.
    let session = cx.update(|_, cx| tabs.read(cx).snapshot(cx));
    tabs.update_in(cx, |tabs, window, cx| tabs.quit(window, cx));
    cx.run_until_parked();
    let (tabs, cx) = boot_on_vault(&mut cx.cx, session, &root);
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    cx.run_until_parked();
    assert_eq!(page_text(&tabs, cx), restored);
}

/// A link in a reply opens as the AI wrote it. One whose address holds a
/// restored name stays shut, or the click would send the name to its site.
#[gpui::test]
fn a_replys_link_never_sends_a_restored_name(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        "Anna wrote.",
        &[("Anna", Person)],
    );
    let (safe, named) = ("https://example.com/law", "https://example.com/?q=");
    paste_reply(
        &tabs,
        cx,
        &format!("See [the law]({safe}) and [PERSON_1]({named}PERSON_1)."),
    );
    let shown = page_text(&tabs, cx);
    let editor = cx.update(|_, cx| {
        let page = tabs.read(cx).reply_page.as_ref().unwrap();
        page.editor().clone()
    });
    let mut click = |url: &str| {
        assert!(shown.contains(url), "{shown}");
        let event = mdoc_editor::EditorEvent::OpenLink(url.to_string().into());
        editor.update(cx, |_, cx| cx.emit(event));
        cx.run_until_parked();
        cx.opened_url()
    };
    assert_eq!(click(&format!("{named}Anna")), None);
    assert_eq!(click(safe).as_deref(), Some(safe));
}

/// A forget in the Project shows at once in a reply open on its page; the
/// saved text never changes.
#[gpui::test]
fn a_forgotten_name_leaves_an_open_reply_at_once(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let project = new_project(&tabs, cx, tab);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let id = paste_reply(&tabs, cx, "PERSON_1 thanks ORG_1.");
    assert_eq!(
        vault(&tabs, cx).reply(&id).unwrap().owner,
        ReplyOwner::Project(project.clone()),
        "a Project's document gives the Project's reply"
    );
    assert_eq!(
        page_text(&tabs, cx),
        "Anna Petrova thanks Northwind Traders Ltd."
    );
    let key = (project_rows(&tabs, cx, &project).into_iter())
        .find(|i| i.alias == "PERSON_1")
        .unwrap()
        .id;
    tabs.update(cx, |tabs, cx| tabs.forget_project_group(&project, &key, cx));
    cx.run_until_parked();
    assert_eq!(
        page_text(&tabs, cx),
        "PERSON_1 thanks Northwind Traders Ltd."
    );
    assert_eq!(
        vault(&tabs, cx).reply(&id).unwrap().markdown,
        "PERSON_1 thanks ORG_1."
    );
}

/// Deleting a Project with Move to Unfiled deletes its own replies, while
/// its documents' replies follow them to Unfiled.
#[gpui::test]
fn a_project_deleted_to_unfiled_keeps_its_documents_replies_only(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let unfiled = open_applied(
        &tabs,
        cx,
        dir.path(),
        "note.md",
        "Anna Petrova called.",
        &[("Anna Petrova", Person)],
    );
    let documents_reply = paste_reply(&tabs, cx, "PERSON_1 called back.");
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(unfiled, window, cx));
    let project = new_project(&tabs, cx, unfiled);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(unfiled, window, cx));
    let projects_reply = paste_reply(&tabs, cx, "PERSON_1 agreed.");
    assert_eq!(vault(&tabs, cx).project_replies(&project).len(), 2);
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.delete_project(project.clone(), window, cx)
    });
    cx.simulate_prompt_answer("Move to Unfiled");
    cx.run_until_parked();
    let vault = vault(&tabs, cx);
    assert!(vault.reply(&projects_reply).is_err());
    assert!(vault.reply(&documents_reply).is_ok());
}

/// A reply in the box is saved when its tab closes before it settles.
#[gpui::test]
fn closing_a_tab_saves_the_reply_in_its_box(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        if !view.replacements_open() {
            view.toggle_replacements_panel(window, cx);
        }
        view.inspector = crate::document::Inspector::Share;
        cx.notify();
    });
    draw(cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_1 wrote back.", window, cx)
    });
    cx.run_until_parked();
    assert!(vault(&tabs, cx).replies().is_empty());
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
    cx.run_until_parked();
    let replies = vault(&tabs, cx).replies();
    assert_eq!(replies.len(), 1);
    assert_eq!(
        vault(&tabs, cx).reply(&replies[0].id).unwrap().markdown,
        "PERSON_1 wrote back."
    );
    cx.update(|_, cx| assert!(!tabs.read(cx).tabs.contains(tab)));
}

/// A reply deleted from its page stays deleted: the box that saved it does
/// not save the same text again on the next autosave or close.
#[gpui::test]
fn a_reply_deleted_from_its_page_is_not_saved_again_by_its_box(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        view.inspector = crate::document::Inspector::Share;
        if !view.replacements_open() {
            view.toggle_replacements_panel(window, cx);
        }
    });
    draw(cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_1 wrote back.", window, cx);
        view.open_saved_reply(cx);
    });
    cx.run_until_parked();
    let id = shown_reply(&tabs, cx).expect("Open reply shows it");
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.delete_saved_reply(&id, window, cx)
    });
    cx.run_until_parked();
    assert!(vault(&tabs, cx).replies().is_empty());
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.autosave(tab, window, cx);
        tabs.close_tab(tab, window, cx);
    });
    cx.run_until_parked();
    assert!(vault(&tabs, cx).replies().is_empty(), "not saved again");
}

/// Paste AI Reply is saved even when its tab closes before the save runs.
#[gpui::test]
fn a_pasted_reply_is_saved_after_its_tab_closes(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let view = active(&tabs, cx);
    // An edit waiting to be written puts the paste behind it in the queue.
    view.update(cx, |view, cx| {
        view.editor.update(cx, |editor, cx| {
            editor.set_text("PERSON_1 met ORG_1 again.", cx)
        })
    });
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("PERSON_1 replied.".into()));
    view.update_in(cx, |view, window, cx| {
        view.paste_ai_response(&PasteAiResponse, window, cx)
    });
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
    cx.run_until_parked();
    let replies = vault(&tabs, cx).replies();
    assert_eq!(replies.len(), 1);
    assert_eq!(
        vault(&tabs, cx).reply(&replies[0].id).unwrap().markdown,
        "PERSON_1 replied."
    );
}

/// A reply pasted while its document is moving is not bound against the
/// mapping it moves into: it is refused.
#[gpui::test]
fn a_reply_pasted_during_a_move_is_refused(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let view = active(&tabs, cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("PERSON_1 replied.".into()));
    tabs.update_in(cx, |tabs, window, cx| {
        // The move waits behind the tab's own write, off the main thread.
        view.update(cx, |view, cx| {
            view.editor.update(cx, |editor, cx| {
                let later = format!("{} Later.", editor.text());
                editor.set_text(later, cx);
            })
        });
        tabs.autosave(tab, window, cx);
        tabs.move_to_new_project(tab, window, cx);
        view.update(cx, |view, cx| {
            view.paste_ai_response(&PasteAiResponse, window, cx)
        });
    });
    cx.run_until_parked();
    assert!(vault(&tabs, cx).replies().is_empty());
}

/// Review of #1705 (P2): a reply its page shows, changed in the Vault
/// since, restores its new text with its new tokens: never the old text
/// with the new tokens' places.
#[gpui::test]
fn a_reply_page_restores_its_reply_as_stored_now(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        view.inspector = crate::document::Inspector::Share;
        if !view.replacements_open() {
            view.toggle_replacements_panel(window, cx);
        }
    });
    draw(cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_1 wrote back.", window, cx);
        view.open_saved_reply(cx);
    });
    cx.run_until_parked();
    let id = shown_reply(&tabs, cx).expect("Open reply shows it");
    let vault = vault(&tabs, cx);
    let reply = vault.reply(&id).unwrap();
    let from = match &reply.owner {
        ReplyOwner::Document(document) => mdoc_vault::SharedFrom::Document(document.clone()),
        ReplyOwner::Project(_) => unreachable!("an Unfiled document's reply"),
    };
    let markdown = "Later that day, PERSON_1 wrote back.".to_string();
    vault
        .update_shared_reply(
            &id,
            &from,
            reply.title,
            markdown,
            mdoc_vault::ReplyChange::Edit,
        )
        .unwrap();
    tabs.update(cx, |tabs, cx| tabs.refresh_reply_page(cx));
    let stored = vault.restore_reply(&id).unwrap();
    assert!(
        stored.text.starts_with("Later that day, "),
        "{}",
        stored.text
    );
    assert_eq!(page_text(&tabs, cx), stored.text);
}
