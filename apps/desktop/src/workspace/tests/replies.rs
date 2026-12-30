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

/// A reply saved to an Unfiled document follows it into a Project that knows
/// the same people. Reopened there, after a restart too, it restores them.
#[gpui::test]
fn a_reply_reopened_after_its_document_moved_restores_the_same_people(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
    cx.simulate_resize(size(px(1400.), px(850.)));
    let people = [("Anna Petrova", Person), ("Boris Ivanov", Person)];
    let lease = "Anna Petrova leased to Boris Ivanov.";
    let member = open_applied(&tabs, cx, dir.path(), "lease.md", lease, &people);
    let project = new_project(&tabs, cx, member);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let letter = "Boris Ivanov wrote to Anna Petrova.";
    let unfiled = open_applied(&tabs, cx, dir.path(), "letter.md", letter, &people);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(unfiled, cx).unwrap());
    let reply = "PERSON_3 owes PERSON_4 the deposit.";
    let id = paste_reply(&tabs, cx, reply);
    let restored = "Boris Ivanov owes Anna Petrova the deposit.";
    assert_eq!(page_text(&tabs, cx), restored);
    let saved = vault(&tabs, cx).reply(&id).unwrap();
    assert_eq!(saved.owner, ReplyOwner::Document(document.as_str().into()));

    tabs.update_in(cx, |tabs, window, cx| tabs.activate(unfiled, window, cx));
    move_tab(&tabs, cx, unfiled, Some(&project));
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

/// A forget in another window shows in a reply open on its page as soon as
/// this one is active; the saved text never changes.
#[gpui::test]
fn a_name_forgotten_elsewhere_leaves_an_open_reply(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let project = new_project(&tabs, cx, tab);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let id = paste_reply(&tabs, cx, "PERSON_1 thanks ORG_2.");
    assert_eq!(
        vault(&tabs, cx).reply(&id).unwrap().owner,
        ReplyOwner::Project(project.clone()),
        "a Project's document gives the Project's reply"
    );
    assert_eq!(
        page_text(&tabs, cx),
        "Anna Petrova thanks Northwind Traders Ltd."
    );
    let store = vault(&tabs, cx);
    let owner = mdoc_vault::Owner::Project(project.clone());
    store.forget(&owner, 1, None).unwrap();
    tabs.update(cx, |tabs, cx| tabs.window_activated(cx));
    cx.run_until_parked();
    assert_eq!(
        page_text(&tabs, cx),
        "PERSON_1 thanks Northwind Traders Ltd."
    );
    assert_eq!(
        vault(&tabs, cx).reply(&id).unwrap().markdown,
        "PERSON_1 thanks ORG_2."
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

/// Paste AI Reply is saved even when its tab closes before the save runs.
#[gpui::test]
fn a_pasted_reply_is_saved_after_its_tab_closes(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let view = active(&tabs, cx);
    // An edit waiting to be written puts the paste behind it in the queue.
    view.update(cx, |view, cx| {
        view.editor
            .update(cx, |editor, cx| editor.replace_range(0..0, "Again: ", cx))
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

/// A reply pasted while its document is moving goes with it, and reads the
/// same person.
#[gpui::test]
fn a_reply_pasted_during_a_move_moves_too(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let view = active(&tabs, cx);
    copy_text(&view, cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("PERSON_1 replied.".into()));
    tabs.update_in(cx, |tabs, window, cx| {
        // The move waits behind the tab's own write, off the main thread.
        view.update(cx, |view, cx| {
            view.editor.update(cx, |editor, cx| {
                let end = editor.text().len();
                editor.replace_range(end..end, " Later.", cx);
            })
        });
        tabs.autosave(tab, window, cx);
        tabs.move_to_new_project(tab, window, cx);
        view.update(cx, |view, cx| {
            view.paste_ai_response(&PasteAiResponse, window, cx)
        });
    });
    cx.run_until_parked();
    let vault = vault(&tabs, cx);
    let [reply] = &vault.replies()[..] else {
        panic!("one reply is saved");
    };
    assert!(vault.documents()[0].project.is_some(), "it moved");
    let (_, read) = crate::workspace::replies::read(&vault, &reply.id).unwrap();
    assert_eq!(read.text, "Anna Petrova replied.");
}

/// Review of #1705 (P2): a reply its page shows, changed in the Vault
/// since, restores its new text with its new tokens: never the old text
/// with the new tokens' places.
#[gpui::test]
fn a_reply_page_restores_its_reply_as_stored_now(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let id = paste_reply(&tabs, cx, "PERSON_1 wrote back.");
    let later = |project: &mdoc_pii::rules::Project<'_>, reply: &mut mdoc_pii::rules::Reply| {
        project.edit_reply(reply, 0..0, "Later that day, ");
        Ok(())
    };
    vault(&tabs, cx).act_on_reply(&id, None, later).unwrap();
    tabs.update(cx, |tabs, cx| tabs.refresh_reply_page(cx));
    assert_eq!(
        page_text(&tabs, cx),
        "Later that day, Anna Petrova wrote back."
    );
}

/// An alias that nobody has here gets the name picked in its menu.
#[gpui::test]
fn an_alias_gets_the_name_picked_for_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    paste_reply(&tabs, cx, "PERSON_7 signs.");
    let at = gpui::point(px(300.), px(200.));
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_alias_menu(0, at, window, cx)
    });
    click_toolbar(cx, "reply-alias-choice-0");
    assert_eq!(page_text(&tabs, cx), "Anna Petrova signs.");
}

/// A click on a restored name says who is meant instead, in that reply alone.
#[gpui::test]
fn a_wrong_name_is_corrected_in_its_reply_alone(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    // An AI writes one alias in two ways.
    let answer = "ORG_2 paid. PERSON_1 signs, and Person-01 leaves.";
    let other = paste_reply(&tabs, cx, answer);
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(tab, window, cx));
    let id = paste_reply(&tabs, cx, answer);
    draw(cx);
    cx.update(|_, cx| {
        let editor = tabs.read(cx).reply_page.as_ref().unwrap().editor().clone();
        // The second mark, as a click on it says.
        editor.update(cx, |_, cx| {
            cx.emit(mdoc_editor::EditorEvent::ActivateAnnotation(1))
        });
    });
    cx.run_until_parked();
    click_toolbar(cx, "reply-alias-choice-1");
    let firm = "Northwind Traders Ltd";
    assert_eq!(
        page_text(&tabs, cx),
        format!("{firm} paid. {firm} signs, and {firm} leaves.")
    );
    let vault = vault(&tabs, cx);
    assert_eq!(vault.reply(&id).unwrap().markdown, answer);
    let (_, other) = crate::workspace::replies::read(&vault, &other).unwrap();
    assert!(other.text.contains("Anna Petrova signs"), "{}", other.text);
}

/// The first words that Replies lists of an answer lose a name as soon as it
/// is forgotten.
#[gpui::test]
fn a_forgotten_name_leaves_the_list_of_replies(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let view = active(&tabs, cx);
    paste_reply(&tabs, cx, "PERSON_1 agrees.");
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(tab, window, cx));
    view.update_in(cx, |view, window, cx| view.show_replies(window, cx));
    let listed = |cx: &mut VisualTestContext| {
        draw(cx);
        view.read_with(cx, |view, _| view.saved_replies[0].start.clone().unwrap())
    };
    assert_eq!(listed(cx), "Anna Petrova agrees.");
    let id = view.read_with(cx, |view, _| view.pii.open().id().unwrap().to_owned());
    let owner = mdoc_vault::Owner::Document(id);
    vault(&tabs, cx).forget(&owner, 1, None).unwrap();
    tabs.update(cx, |tabs, cx| tabs.window_activated(cx));
    cx.run_until_parked();
    assert_eq!(listed(cx), "PERSON_1 agrees.");
}

/// Its menu, opened by keyboard, offers nobody who was forgotten meanwhile.
#[gpui::test]
fn a_menu_of_names_forgets_too(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let id = active(&tabs, cx).read_with(cx, |view, _| view.pii.open().id().unwrap().to_owned());
    paste_reply(&tabs, cx, "ORG_2 paid. PERSON_1 signs.");
    draw(cx);
    // Past Promote and Delete to the text, and to its second name.
    cx.simulate_keystrokes("tab tab tab right right enter");
    draw(cx);
    let choice = |cx: &mut VisualTestContext, at: &'static str| cx.debug_bounds(at).is_some();
    assert!(choice(cx, "reply-alias-choice-1"));
    let owner = mdoc_vault::Owner::Document(id);
    vault(&tabs, cx).forget(&owner, 1, None).unwrap();
    tabs.update(cx, |tabs, cx| tabs.window_activated(cx));
    draw(cx);
    assert!(choice(cx, "reply-alias-choice-0"));
    assert!(!choice(cx, "reply-alias-choice-1"), "Anna is offered");
}

/// An answer pasted before anything left for an AI says what to do, and the
/// same one pasted after a copy restores, beside the first.
#[gpui::test]
fn an_answer_pasted_too_early_is_pasted_again(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let view = active(&tabs, cx);
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.paste_reply(tab, "PERSON_1 agrees.", window, cx)
    });
    cx.run_until_parked();
    let early = shown_reply(&tabs, cx).unwrap();
    let says_first = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let page = tabs.read(cx).reply_page.as_ref().unwrap();
            page.before_a_copy()
        })
    };
    assert!(says_first(cx));
    // Copied in another window, while the page shows here.
    copy_text(&view, cx);
    tabs.update(cx, |tabs, cx| tabs.window_activated(cx));
    assert!(!says_first(cx), "something was copied since");
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(tab, window, cx));
    let again = paste_reply(&tabs, cx, "PERSON_1 agrees.");
    assert_eq!(page_text(&tabs, cx), "Anna Petrova agrees.");
    assert_ne!(again, early);
    let vault = vault(&tabs, cx);
    assert_eq!(vault.reply(&early).unwrap().markdown, "PERSON_1 agrees.");
}

/// #2267: "Who is …" stands on its first name; the arrows go on from there and
/// Return takes the name, but not the Return that opened it.
#[gpui::test]
fn who_is_meant_is_chosen_by_keyboard(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    cx.update(|_, cx| crate::bind_app_keys(cx));
    paste_reply(&tabs, cx, "PERSON_7 signs.");
    let at = gpui::point(px(300.), px(200.));
    let up = |cx: &mut VisualTestContext| {
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse("enter").unwrap(),
        });
        draw(cx);
    };
    key(cx, "enter");
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_alias_menu(0, at, window, cx)
    });
    draw(cx);
    key(cx, "enter");
    up(cx);
    assert_eq!(page_text(&tabs, cx), "PERSON_7 signs.");
    key(cx, "down");
    key(cx, "enter");
    up(cx);
    assert_eq!(page_text(&tabs, cx), "Northwind Traders Ltd signs.");
}

/// A letter whose two people were made one there, which its Project knows as
/// two, copied with their one alias; its tab.
fn copied_as_one(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    dir: &std::path::Path,
) -> u64 {
    let (text, names) = (
        "Ann Lee met Bob Hart.",
        [("Ann Lee", Person), ("Bob Hart", Person)],
    );
    let tab = open_applied(tabs, cx, dir, "letter.md", text, &names);
    new_project(tabs, cx, tab);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let view = active(tabs, cx);
    assert!(view.update(cx, |view, cx| view.merge_shown("PERSON_1", "PERSON_2", cx)));
    cx.run_until_parked();
    assert_eq!(shown_text(&view, cx), "PERSON_2 met PERSON_2.");
    copy_text(&view, cx);
    tab
}

fn shown_text(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| view.editor.read(cx).text().to_string())
}

pub(in crate::workspace::tests) fn undo(view: &Entity<DocumentView>, cx: &mut VisualTestContext) {
    view.update_in(cx, |view, window, cx| {
        (view.editor).update(cx, |editor, cx| editor.undo(&mdoc_editor::Undo, window, cx))
    });
    cx.run_until_parked();
}

/// What Restore Names in Clipboard makes of `reply`.
fn restored_in_clipboard(
    view: &Entity<DocumentView>,
    cx: &mut VisualTestContext,
    reply: &str,
) -> String {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(reply.into()));
    view.update_in(cx, |view, window, cx| {
        view.restore_clipboard(&crate::workspace::RestoreClipboard, window, cx)
    });
    cx.run_until_parked();
    (cx.read_from_clipboard().and_then(|item| item.text())).unwrap()
}

const AGREES: &str = "PERSON_2 agrees.";

/// Undo parts two who shared an alias. An answer read in the next moment,
/// before the letter is saved, names neither of them.
#[gpui::test]
fn an_answer_right_after_an_undo_names_nobody_for_two(cx: &mut TestAppContext) {
    type Reads = fn(&Entity<Workspace>, &mut VisualTestContext, &Entity<DocumentView>) -> String;
    let reads: [Reads; 2] = [
        |_, cx, view| restored_in_clipboard(view, cx, AGREES),
        |tabs, cx, view| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(AGREES.into()));
            view.update_in(cx, |view, window, cx| {
                view.paste_ai_response(&PasteAiResponse, window, cx)
            });
            cx.run_until_parked();
            page_text(tabs, cx)
        },
    ];
    for read in reads {
        let dir = tempfile::tempdir().unwrap();
        let (tabs, cx) = boot_on_vault(&mut *cx, Session::default(), &dir.path().join("vault"));
        copied_as_one(&tabs, cx, dir.path());
        let view = active(&tabs, cx);
        undo(&view, cx);
        assert_eq!(read(&tabs, cx, &view), AGREES);
    }
}

/// So does a saved answer that is opened then.
#[gpui::test]
fn an_answer_opened_right_after_an_undo_names_nobody_for_two(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    let tab = copied_as_one(&tabs, cx, dir.path());
    let view = active(&tabs, cx);
    let id = paste_reply(&tabs, cx, AGREES);
    assert_eq!(page_text(&tabs, cx), "Bob Hart agrees.");
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(tab, window, cx));
    cx.run_until_parked();
    undo(&view, cx);
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    assert_eq!(page_text(&tabs, cx), AGREES);
}

/// So does Restore Names in Clipboard in another letter of the Project, which
/// reads the alias by the copy of the first.
#[gpui::test]
fn an_undo_counts_at_once_in_another_letter(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    let letter = copied_as_one(&tabs, cx, dir.path());
    let view = active(&tabs, cx);
    let project = project_of_tab(&tabs, cx, letter).unwrap();
    let names = [("Maya Stone", Person)];
    let other = open_applied(&tabs, cx, dir.path(), "b.md", "Maya Stone left.", &names);
    move_tab(&tabs, cx, other, Some(&project));
    let second = active(&tabs, cx);
    wait(cx, 1000);
    assert_eq!(
        restored_in_clipboard(&second, cx, AGREES),
        "Bob Hart agrees."
    );
    undo(&view, cx);
    assert_eq!(restored_in_clipboard(&second, cx, AGREES), AGREES);
}

/// Typing over a name counts at once, too: with Ann gone from the letter, the
/// alias is Bob's, whom it was when it left.
#[gpui::test]
fn an_answer_right_after_typing_over_a_name_reads_the_letter_as_it_is(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    copied_as_one(&tabs, cx, dir.path());
    let view = active(&tabs, cx);
    undo(&view, cx);
    wait(cx, 1000);
    assert_eq!(restored_in_clipboard(&view, cx, AGREES), AGREES);
    view.update(cx, |view, cx| {
        (view.editor).update(cx, |editor, cx| {
            editor.replace_range(0.."PERSON_1".len(), "We", cx)
        });
    });
    cx.run_until_parked();
    let restored = restored_in_clipboard(&view, cx, AGREES);
    assert_eq!(restored, "Bob Hart agrees.");
}

/// Where the letter can't be saved, no answer is read by its old names: a
/// pasted one is not saved, a saved one says why it doesn't show, and the
/// clipboard stays as it is.
#[gpui::test]
fn no_answer_is_read_by_a_letter_that_could_not_be_saved(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let fail = Arc::new(AtomicBool::new(false));
    let root = dir.path().join("vault");
    let hook: mdoc_vault::FaultHook = {
        let fail = fail.clone();
        Arc::new(move |step| {
            if fail.load(Ordering::SeqCst) && step.kind == mdoc_vault::ObjectKind::Document {
                mdoc_vault::Fault::Crash
            } else {
                mdoc_vault::Fault::Continue
            }
        })
    };
    let (tabs, cx) = boot_home_with(cx, Session::default(), move |tabs, _, _| {
        tabs.use_vault(mdoc_vault::Vault::open_with_hook(root, &[3; 32], hook).unwrap())
    });
    let tab = copied_as_one(&tabs, cx, dir.path());
    let view = active(&tabs, cx);
    let id = paste_reply(&tabs, cx, AGREES);
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(tab, window, cx));
    cx.run_until_parked();
    undo(&view, cx);
    fail.store(true, Ordering::SeqCst);
    assert_eq!(restored_in_clipboard(&view, cx, AGREES), AGREES);
    view.update_in(cx, |view, window, cx| {
        view.paste_ai_response(&PasteAiResponse, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(vault(&tabs, cx).replies().len(), 1);
    assert!(cx.update(|_, cx| tabs.read(cx).notices.message().is_some()));
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    assert_eq!(page_text(&tabs, cx), "");
}
