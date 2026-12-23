//! Projects across tabs: a move into a new or existing Project, out to
//! Unfiled and back with Undo, members following each other, deleting a
//! Project, and what the Vault and the session keep (`Projects`).
pub(super) mod export_project;
pub(super) mod folder_sheet;
mod forgotten_redo;
mod forgotten_travel;
mod forgotten_wordings;
mod move_asks;
pub(super) mod move_into;
mod names_at_once;
mod names_elsewhere;
mod names_list;
pub(super) mod project_page;
use super::*;

/// The document a tab shows, as the Vault stores it now.
fn stored(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, tab: u64) -> mdoc_vault::Document {
    let id = cx.update(|_, cx| tabs.read(cx).tab_document(tab, cx).unwrap());
    vault(tabs, cx).document(id.as_str()).unwrap()
}

fn text_of(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| view.read(cx).editor.read(cx).text().to_string())
}

fn view_of(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, tab: u64) -> Entity<DocumentView> {
    cx.update(|_, cx| tabs.read(cx).tabs.get(tab).unwrap().view().unwrap().clone())
}

/// A tab's mapping changes reach its Project once the fold timer fires.
fn settle(cx: &mut VisualTestContext) {
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
}

#[gpui::test]
fn an_unfiled_documents_names_are_kept_with_it_across_a_restart(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    tabs.update_in(cx, |tabs, window, cx| tabs.autosave(tab, window, cx));
    cx.run_until_parked();
    let document = stored(&tabs, cx, tab);
    assert_eq!(document.project, None);
    assert_eq!(document.markdown, "PERSON_1 met ORG_1.");
    let names: Vec<_> = (table_names(
        &vault(&tabs, cx),
        mdoc_vault::Owner::Document(document.id.clone()),
    )
    .into_iter())
    .map(|identity| (identity.alias, identity.originals[0].to_string()))
    .collect();
    assert_eq!(
        names,
        [
            ("PERSON_1".to_string(), "Anna Petrova".to_string()),
            ("ORG_1".to_string(), "Northwind Traders Ltd".to_string())
        ]
    );
    // The session names it by id only.
    let session = cx.update(|_, cx| tabs.read(cx).snapshot(cx));
    let json = serde_json::to_string(&session).unwrap();
    for leak in ["Anna Petrova", "Northwind Traders", "contract"] {
        assert!(!json.contains(leak), "{leak} reached the session");
    }
}

#[gpui::test]
fn move_to_new_project_names_it_after_the_document_and_keeps_its_names(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    cx.update(|_, cx| assert!(tabs.read(cx).can_move(tab, cx)));
    let id = new_project(&tabs, cx, tab);
    let saved = vault(&tabs, cx).project(&id).unwrap();
    assert_eq!(saved.name, "contract");
    let rows = project_rows(&tabs, cx, &id);
    let identity = &rows[0];
    assert_eq!(identity.alias, "PERSON_1");
    assert_eq!(identity.originals, ["Anna Petrova"]);
    assert_eq!(stored(&tabs, cx, tab).project.as_deref(), Some(id.as_str()));
    let view = active(&tabs, cx);
    assert_eq!(text_of(&view, cx), "PERSON_1 met ORG_1.");
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(
            view.pii.review().applied().len(),
            2,
            "its aliases stay applied"
        );
    });
    // The session names no Project.
    let json = cx.update(|_, cx| serde_json::to_string(&tabs.read(cx).snapshot(cx)).unwrap());
    assert!(!json.contains("contract"), "{json}");

    // Renaming an alias in the tab reaches the Project, keeping the old one.
    view.update(cx, |view, cx| {
        let anna = view.pii.review().applied()[0].step.identity;
        view.pii
            .review_mut()
            .rename_identity(anna, "BUYER")
            .unwrap();
        view.review_changed(cx);
    });
    settle(cx);
    let rows = project_rows(&tabs, cx, &id);
    assert_eq!(rows[0].alias, "BUYER");
    assert_eq!(rows[0].previous, ["PERSON_1"]);
}

#[gpui::test]
fn reopening_a_project_document_restores_its_mapping(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let (project, document) = saved_project(&mdoc_vault::Vault::open(&root, &[3; 32]).unwrap());
    let (tabs, cx) = boot_on_vault(cx, session_of(&document), &root);
    let view = active(&tabs, cx);
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(
            view.project.link().map(|l| l.name.as_str()),
            Some("Petrova")
        );
        // It names in its Project's table; an alias in its text is not
        // matched to a name (names-saved.md).
        let names = crate::names::held(view.pii.review());
        assert_eq!(names.len(), 1);
        assert_eq!(names[0].alias, "PERSON_1");
        assert!(view.pii.review().applied().is_empty());
    });
    // Its review saves with it, and the next open restores that instead.
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    view.update(cx, |view, cx| view.review_changed(cx));
    tabs.update_in(cx, |tabs, window, cx| tabs.autosave(tab, window, cx));
    cx.run_until_parked();
    assert!(stored(&tabs, cx, tab).review.is_some());
    assert_eq!(
        stored(&tabs, cx, tab).project.as_deref(),
        Some(project.as_str())
    );
}

#[gpui::test]
fn a_move_keeps_numbers_proposes_follows_renames_and_undoes(cx: &mut TestAppContext) {
    use mdoc_pii::Category::{Organization, Person};
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova met Northwind Ltd.",
        &[("Anna Petrova", Person), ("Northwind Ltd", Organization)],
    );
    let project = new_project(&tabs, cx, first);
    let second = open_applied(
        &tabs,
        cx,
        dir.path(),
        "b.md",
        "Boris Ivanov wrote to Anna Petrova.",
        &[("Boris Ivanov", Person)],
    );
    let second_view = active(&tabs, cx);
    assert_eq!(text_of(&second_view, cx), "PERSON_2 wrote to Anna Petrova.");

    move_tab(&tabs, cx, second, Some(&project));
    let second_view = view_of(&tabs, cx, second);
    assert_eq!(
        text_of(&second_view, cx),
        "PERSON_2 wrote to Anna Petrova.",
        "Boris keeps his number"
    );
    assert_eq!(
        stored(&tabs, cx, second).markdown,
        "PERSON_2 wrote to Anna Petrova.",
        "and so in the Vault"
    );
    cx.update(|_, cx| {
        let view = second_view.read(cx);
        assert_eq!(view.project.link().unwrap().id, project);
        assert_eq!(view.pii.review().remaining(), 1, "Anna is proposed");
        let owner = mdoc_vault::Owner::Project(project.clone());
        let names = table_identities(&tabs.read(cx).opened_vault().unwrap(), owner);
        assert!(names.iter().any(|i| i.alias == "PERSON_2"));
    });
    second_view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&PiiApplyAll, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(text_of(&second_view, cx), "PERSON_2 wrote to PERSON_1.");

    // A rename in the first document reaches the second outside its Undo
    // (names-saved.md): an Undo there takes back its own Apply.
    let first_view = view_of(&tabs, cx, first);
    first_view.update(cx, |view, cx| {
        let anna = crate::names::called(view.pii.review(), "PERSON_1").unwrap();
        view.rename_identity(anna, "BUYER", cx).unwrap();
    });
    settle(cx);
    assert_eq!(text_of(&first_view, cx), "BUYER met ORG_1.");
    assert_eq!(text_of(&second_view, cx), "PERSON_2 wrote to BUYER.");
    cx.update(|window, cx| {
        window.focus(&second_view.read(cx).editor.read(cx).focus_handle(cx), cx)
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    assert_eq!(text_of(&second_view, cx), "PERSON_2 wrote to Anna Petrova.");
}

#[gpui::test]
fn typing_after_dismissing_a_move_reaches_the_document(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (_, document) = saved_project(&mdoc_vault::Vault::open(dir.path(), &[3; 32]).unwrap());
    let (tabs, cx) = boot_on_vault(cx, session_of(&document), dir.path());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    move_tab(&tabs, cx, tab, None);
    draw(cx);
    // From the editor, F6 to Undo, then Tab to Dismiss.
    key(cx, "f6");
    key(cx, "tab");
    cx.simulate_keystrokes("enter");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
    });
    cx.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds("move-toast").is_none());
    cx.simulate_input("Signed");
    assert!(text_of(&active(&tabs, cx), cx).contains("Signed"));
}

#[gpui::test]
fn undo_moves_a_document_back_with_its_own_names_across_a_restart(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova signed.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, first);
    let second = open_applied(
        &tabs,
        cx,
        dir.path(),
        "b.md",
        "Boris Ivanov signed.",
        &[("Boris Ivanov", Person)],
    );
    // Both tables call theirs CLIENT, so Boris takes another alias there.
    rename(&tabs, cx, first, "PERSON_1", "CLIENT");
    rename(&tabs, cx, second, "PERSON_2", "CLIENT");
    move_tab(&tabs, cx, second, Some(&project));
    let moved = stored(&tabs, cx, second).markdown;
    assert_eq!(moved, "PERSON_3 signed.");
    // Undo from the toast: back in Unfiled, with its own alias again.
    draw(cx);
    let undo = cx.debug_bounds("move-toast-undo").unwrap().center();
    cx.simulate_click(undo, Default::default());
    cx.run_until_parked();
    let document = stored(&tabs, cx, second);
    assert_eq!(document.project, None);
    assert_eq!(document.markdown, "CLIENT signed.");
    assert_eq!(
        table_names(
            &vault(&tabs, cx),
            mdoc_vault::Owner::Document(document.id.clone())
        )[0]
        .originals[0]
            .as_ref(),
        "Boris Ivanov"
    );
    let view = view_of(&tabs, cx, second);
    assert_eq!(text_of(&view, cx), "CLIENT signed.");
    cx.update(|_, cx| {
        assert!(view.read(cx).project.link().is_none());
        assert_eq!(view.read(cx).pii.review().applied().len(), 1);
        let owner = mdoc_vault::Owner::Project(project.clone());
        let names = table_identities(&tabs.read(cx).opened_vault().unwrap(), owner);
        // A move changes no table but the destination's: the name it
        // brought stays there, unused (Decisions 34 and 37).
        assert!(
            names.iter().any(|i| i.alias == "PERSON_3"),
            "the name it brought stays"
        );
    });

    // A restart restores it Unfiled, its names applied.
    let session = cx.update(|_, cx| tabs.read(cx).snapshot(cx));
    tabs.update_in(cx, |tabs, window, cx| tabs.quit(window, cx));
    cx.run_until_parked();
    let (tabs, cx) = boot_on_vault(&mut cx.cx, session, &root);
    let restored = cx.update(|_, cx| {
        (tabs.read(cx).tabs.iter())
            .find(|tab| {
                tab.record()
                    .document
                    .as_ref()
                    .is_some_and(|id| id.as_str() == document.id)
            })
            .map(|tab| tab.id())
            .unwrap()
    });
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(restored, window, cx));
    cx.run_until_parked();
    let view = active(&tabs, cx);
    assert_eq!(text_of(&view, cx), "CLIENT signed.");
    cx.update(|_, cx| {
        assert!(view.read(cx).project.link().is_none());
        assert_eq!(view.read(cx).pii.review().applied().len(), 1);
    });
}

#[gpui::test]
fn move_to_unfiled_keeps_the_names_its_text_uses(cx: &mut TestAppContext) {
    use mdoc_pii::Category::{Organization, Person};
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova met Northwind Ltd.",
        &[("Anna Petrova", Person), ("Northwind Ltd", Organization)],
    );
    let project = new_project(&tabs, cx, first);
    move_tab(&tabs, cx, first, None);
    let document = stored(&tabs, cx, first);
    assert_eq!(document.project, None);
    assert_eq!(document.markdown, "PERSON_1 met ORG_1.");
    assert_eq!(
        table_names(
            &vault(&tabs, cx),
            mdoc_vault::Owner::Document(document.id.clone())
        )
        .len(),
        2
    );
    let view = view_of(&tabs, cx, first);
    cx.update(|_, cx| {
        assert!(view.read(cx).project.link().is_none());
        assert_eq!(view.read(cx).pii.review().applied().len(), 2);
    });
    // The Project stays, with the names it had.
    assert_eq!(
        table_names(
            &vault(&tabs, cx),
            mdoc_vault::Owner::Project(project.clone())
        )
        .len(),
        2
    );
    assert!(vault(&tabs, cx).documents_in(Some(&project)).is_empty());
}

#[gpui::test]
fn a_project_write_waiting_behind_a_move_keeps_the_moves_names(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova signed.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, first);
    let second = open_applied(
        &tabs,
        cx,
        dir.path(),
        "b.md",
        "Boris Ivanov signed.",
        &[("Boris Ivanov", Person)],
    );
    // A Project edit and a move queued together: the edit, written after
    // the move, keeps the name the move brought.
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.toggle_project_category(&project, mdoc_pii::Category::Address, cx);
        tabs.move_tab(second, Some(project.clone()), window, cx);
        tabs.add_project_name(&project, "Clara Diaz", cx);
    });
    cx.run_until_parked();
    let saved = vault(&tabs, cx).project(&project).unwrap();
    let mut originals: Vec<_> = (project_rows(&tabs, cx, &project).iter())
        .map(|i| i.originals[0].clone())
        .collect();
    originals.sort();
    assert_eq!(originals, ["Anna Petrova", "Boris Ivanov", "Clara Diaz"]);
    assert_eq!(saved.skip, ["ADDRESS"]);
}

#[gpui::test]
fn deleting_a_project_moves_its_documents_to_unfiled_or_deletes_them(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova signed.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, first);
    let vault = vault(&tabs, cx);
    let reply = vault
        .save_reply(mdoc_vault::NewReply {
            owner: mdoc_vault::ReplyOwner::Project(project.clone()),
            title: "Reply".into(),
            source_app: None,
            markdown: "PERSON_1 agreed.".into(),
        })
        .unwrap();
    // A non-empty Project asks: Move to Unfiled.
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.delete_project(project.clone(), window, cx)
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Move to Unfiled");
    cx.run_until_parked();
    assert!(vault.project(&project).is_err());
    assert!(
        vault.reply(&reply.id).is_err(),
        "its own replies go with it"
    );
    let document = stored(&tabs, cx, first);
    assert_eq!(document.project, None);
    assert_eq!(document.markdown, "PERSON_1 signed.");
    let view = view_of(&tabs, cx, first);
    cx.update(|_, cx| {
        assert!(view.read(cx).project.link().is_none());
        assert_eq!(view.read(cx).pii.review().applied().len(), 1);
        assert!(tabs.read(cx).projects.project(&project).is_none());
    });

    // Delete Documents: the document goes, and its tab closes unwritten.
    let project = new_project(&tabs, cx, first);
    let id = stored(&tabs, cx, first).id;
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.delete_project(project.clone(), window, cx)
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Delete Documents");
    cx.run_until_parked();
    assert!(vault.project(&project).is_err());
    assert!(vault.document(&id).is_err());
    cx.update(|_, cx| assert!(!tabs.read(cx).tabs.contains(first)));

    // An empty Project asks only to confirm.
    let other = open_applied(
        &tabs,
        cx,
        dir.path(),
        "c.md",
        "Boris Ivanov signed.",
        &[("Boris Ivanov", Person)],
    );
    let project = new_project(&tabs, cx, other);
    move_tab(&tabs, cx, other, None);
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.delete_project(project.clone(), window, cx)
    });
    cx.run_until_parked();
    cx.simulate_prompt_answer("Delete");
    cx.run_until_parked();
    assert!(vault.project(&project).is_err());
    assert_eq!(stored(&tabs, cx, other).project, None);
}

#[gpui::test]
fn a_term_added_to_the_project_is_proposed_in_every_member(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova hired Project Bluebird.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, first);
    tabs.update(cx, |tabs, cx| {
        tabs.add_project_term(first, "Project Bluebird", cx)
    });
    cx.run_until_parked();
    let view = active(&tabs, cx);
    cx.update(|_, cx| {
        let owner = mdoc_vault::Owner::Project(project.clone());
        let names = table_identities(&tabs.read(cx).opened_vault().unwrap(), owner);
        assert!((names.iter()).any(|i| i.originals == ["Project Bluebird"]));
        let view = view.read(cx);
        assert_eq!(view.pii.review().remaining(), 1, "the new term is proposed");
        assert_eq!(view.name_groups().len(), 2);
    });
    assert_eq!(project_rows(&tabs, cx, &project).len(), 2);
}

#[gpui::test]
fn clipboard_names_and_project_categories_follow_the_tab(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let view = active(&tabs, cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
        "Call Anna Petrova at Northwind Traders Ltd today.".into(),
    ));
    view.update_in(cx, |view, window, cx| {
        view.pseudonymize_clipboard(&PseudonymizeClipboard, window, cx)
    });
    cx.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("Call PERSON_1 at ORG_1 today.")
        );
        // Aliases only: a normal copy.
        assert!(!crate::review::restored_clipboard::is_restored(
            &cx.read_from_clipboard().unwrap()
        ));
    });

    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let project = new_project(&tabs, cx, tab);
    let view = active(&tabs, cx);
    tabs.update(cx, |tabs, cx| {
        tabs.toggle_project_category(&project, mdoc_pii::Category::Address, cx)
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(
            view.read(cx)
                .project
                .skip()
                .contains(&mdoc_pii::Category::Address)
        );
        assert_eq!(
            tabs.read(cx).projects.project(&project).unwrap().skip,
            ["ADDRESS"]
        );
    });
    assert_eq!(
        vault(&tabs, cx).project(&project).unwrap().skip,
        ["ADDRESS"]
    );
    // Leaving the Project ends its category switches for this tab.
    move_tab(&tabs, cx, tab, None);
    let view = view_of(&tabs, cx, tab);
    cx.update(|_, cx| assert!(view.read(cx).project.skip().is_empty()));
}

/// Edit › Restore Clipboard puts the tab's names back in copied text, as the
/// shelf's Restore does, by the exits that carried them (correction 6):
/// before any, an alias restores no one; ⇧⌘C and ⇧⌘M copy for AI and copy
/// the Markdown (decision 10 of the UI polish grill).
#[gpui::test]
fn restore_clipboard_and_the_copy_keys_work_from_the_document(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    cx.update(|_, cx| crate::bind_app_keys(cx));
    let view = active(&tabs, cx);
    let focus = view.read_with(cx, |view, cx| view.editor.read(cx).focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    let clipboard = |cx: &mut VisualTestContext| {
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default()
    };

    let reply = "PERSON_1 thanks ORG_1 and PERSON_9.";
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(reply.into()));
    cx.dispatch_action(crate::workspace::RestoreClipboard);
    cx.run_until_parked();
    assert_eq!(clipboard(cx), reply, "no exit carried them yet");
    let restored = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            crate::review::restored_clipboard::is_restored(&cx.read_from_clipboard().unwrap())
        })
    };

    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_keystrokes("secondary-shift-c");
    cx.run_until_parked();
    let for_ai = clipboard(cx);
    assert!(
        for_ai.contains("PERSON_1") && !for_ai.contains("Anna Petrova"),
        "{for_ai}"
    );
    assert!(!restored(cx), "Copy for AI stays a normal copy");
    assert_ne!(
        for_ai,
        view.read_with(cx, |view, cx| view.editor.read(cx).text().to_string())
    );

    cx.write_to_clipboard(gpui::ClipboardItem::new_string(reply.into()));
    cx.dispatch_action(crate::workspace::RestoreClipboard);
    cx.run_until_parked();
    assert_eq!(
        clipboard(cx),
        "Anna Petrova thanks Northwind Traders Ltd and PERSON_9."
    );
    assert!(restored(cx));

    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
        "Nothing to restore.".into(),
    ));
    cx.dispatch_action(crate::workspace::RestoreClipboard);
    cx.run_until_parked();
    assert_eq!(clipboard(cx), "Nothing to restore.");

    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_keystrokes("secondary-shift-m");
    cx.run_until_parked();
    assert_eq!(
        clipboard(cx),
        view.read_with(cx, |view, cx| view.editor.read(cx).text().to_string())
    );
}

#[gpui::test]
fn text_typed_while_a_move_waits_moves_with_it(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let tab = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova signed.",
        &[("Anna Petrova", Person)],
    );
    let view = view_of(&tabs, cx, tab);
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.editor.read(cx).focus_handle(cx), cx)
    });
    // The move queues behind the tab's own write, running off the main
    // thread; typing goes on meanwhile, and the move reads it at its head.
    cx.simulate_input(" Sooner.");
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.autosave(tab, window, cx);
        tabs.move_to_new_project(tab, window, cx)
    });
    cx.simulate_input(" Later.");
    cx.run_until_parked();
    let text = text_of(&view, cx);
    assert!(text.contains(" Later."), "{text}");
    assert_eq!(
        stored(&tabs, cx, tab).markdown,
        text,
        "the typed text moved"
    );
    assert!(stored(&tabs, cx, tab).project.is_some());
}

/// Review of #1145 (P1-3): Delete Project › Move to Unfiled writes each
/// open member as it shows at the head of the delete, so text typed while
/// the delete waited is what moves; nothing older reloads over it.
#[gpui::test]
fn text_typed_while_a_project_delete_waits_moves_to_unfiled(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let tab = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova signed.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, tab);
    cx.run_until_parked();
    let view = view_of(&tabs, cx, tab);
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.editor.read(cx).focus_handle(cx), cx)
    });
    cx.simulate_input(" Now.");
    // The delete queues behind the member's write; typing goes on.
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.autosave(tab, window, cx);
        let members = tabs.project_members(&project);
        let unfiled = mdoc_vault::ProjectDocuments::MoveToUnfiled;
        tabs.forget_project(&project, unfiled, members, window, cx);
    });
    view.update(cx, |view, cx| {
        view.editor.update(cx, |editor, cx| {
            let later = format!("{} Later.", editor.text());
            editor.set_text(later, cx);
        })
    });
    cx.run_until_parked();
    let vault = vault(&tabs, cx);
    assert!(vault.project(&project).is_err());
    let text = text_of(&view, cx);
    assert!(
        text.contains(" Now.") && text.ends_with(" Later."),
        "{text}"
    );
    let document = stored(&tabs, cx, tab);
    assert_eq!(document.project, None);
    assert_eq!(document.markdown, text, "the typed text moved");
}

/// Review of #1145 (P1-3): a member that can't be written stops Delete
/// Project › Move to Unfiled before anything moves; its edit stays in its
/// tab and the error shows.
#[gpui::test]
fn a_project_delete_stops_when_a_member_cannot_be_written(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.md");
    std::fs::write(&path, "Anna Petrova signed.").unwrap();
    // The Vault stops at the next Document write, as a full disk would.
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
    tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
    cx.run_until_parked();
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let view = view_of(&tabs, cx, tab);
    view.update_in(cx, |view, window, cx| {
        let text = view.editor.read(cx).text().to_string();
        view.pii.set_reviewing(true);
        view.pii
            .review_mut()
            .add_manual(&text, 0..12, Person)
            .unwrap();
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    cx.run_until_parked();
    let project = new_project(&tabs, cx, tab);
    cx.run_until_parked();
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.editor.read(cx).focus_handle(cx), cx)
    });
    fail.store(true, Ordering::SeqCst);
    cx.simulate_input(" My edit.");
    tabs.update_in(cx, |tabs, window, cx| {
        let members = tabs.project_members(&project);
        let unfiled = mdoc_vault::ProjectDocuments::MoveToUnfiled;
        tabs.forget_project(&project, unfiled, members, window, cx);
    });
    cx.run_until_parked();
    let text = text_of(&view, cx);
    assert!(text.contains(" My edit."), "the edit stays: {text}");
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        assert!(tabs.projects.project(&project).is_some(), "nothing moved");
        assert!(view.read(cx).project.link().is_some());
        let notice = tabs.notices.message().unwrap();
        assert!(
            notice.starts_with("Could not delete the Project"),
            "{notice}"
        );
    });
}

/// Review of #1150 (P1): a name applied while Delete Project › Move to
/// Unfiled waits joins the Project's names before anything moves, so the
/// member takes it to Unfiled and restores it.
#[gpui::test]
fn a_name_applied_while_a_project_delete_waits_moves_with_its_member(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let text = "Anna Petrova met Boris Ivanov.";
    let tab = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        text,
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, tab);
    cx.run_until_parked();
    let view = view_of(&tabs, cx, tab);
    view.update(cx, |view, cx| {
        view.editor.update(cx, |editor, cx| {
            let later = format!("{} Later.", editor.text());
            editor.set_text(later, cx);
        })
    });
    tabs.update_in(cx, |tabs, window, cx| {
        let members = tabs.project_members(&project);
        let unfiled = mdoc_vault::ProjectDocuments::MoveToUnfiled;
        // A write runs first, so the delete waits behind it.
        tabs.autosave_all(window, cx);
        tabs.forget_project(&project, unfiled, members, window, cx);
    });
    view.update_in(cx, |view, window, cx| {
        let shown = view.editor.read(cx).text().to_string();
        let start = shown.find("Boris Ivanov").unwrap();
        view.pii
            .review_mut()
            .add_manual(&shown, start..start + "Boris Ivanov".len(), Person)
            .unwrap();
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    cx.run_until_parked();
    let vault = vault(&tabs, cx);
    assert!(vault.project(&project).is_err());
    let document = stored(&tabs, cx, tab);
    assert_eq!(document.project, None);
    assert!(
        document.markdown.contains("PERSON_2"),
        "{}",
        document.markdown
    );
    let names = table_names(&vault, mdoc_vault::Owner::Document(document.id.clone()));
    assert!(
        names
            .iter()
            .any(|n| n.alias == "PERSON_2" && n.originals.iter().any(|o| &**o == "Boris Ivanov")),
        "{names:?}"
    );
}

/// Review of #1150 (P1): an open member with no edit of its own is not
/// written again at the head of Delete Project, so a newer revision the
/// Vault holds is what moves to Unfiled.
#[gpui::test]
fn a_project_delete_never_writes_an_unchanged_member_over_a_newer_revision(
    cx: &mut TestAppContext,
) {
    use mdoc_pii::Category::Person;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let tab = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova signed.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, tab);
    wait(cx, 1000);
    // Another writer saves a newer revision; the tab shows the older one.
    let id = cx.update(|_, cx| tabs.read(cx).tab_document(tab, cx).unwrap());
    let vault = vault(&tabs, cx);
    vault
        .update_document(id.as_str(), |document| {
            document.markdown = "PERSON_1 signed, newer.".into()
        })
        .unwrap();
    tabs.update_in(cx, |tabs, window, cx| {
        let members = tabs.project_members(&project);
        let unfiled = mdoc_vault::ProjectDocuments::MoveToUnfiled;
        tabs.forget_project(&project, unfiled, members, window, cx);
    });
    cx.run_until_parked();
    let document = stored(&tabs, cx, tab);
    assert_eq!(document.project, None);
    assert_eq!(document.markdown, "PERSON_1 signed, newer.");
}

/// Review of #1145 (P1-2): a document imported into the Project while
/// Delete Project's question is up is never deleted unasked: nothing
/// goes, and the question comes again for the documents it holds now.
#[gpui::test]
fn delete_documents_never_takes_a_document_imported_while_it_asked(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova signed.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, first);
    let vault = vault(&tabs, cx);
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.delete_project(project.clone(), window, cx)
    });
    cx.run_until_parked();
    // A background import into the Project ends while the question shows.
    let late = vault
        .create_document(mdoc_vault::NewDocument {
            project: Some(project.clone()),
            title: "Late".into(),
            source_kind: mdoc_vault::SourceKind::Text,
            origin: mdoc_vault::DocumentOrigin::Ordinary,
            markdown: "Imported meanwhile.".into(),
        })
        .unwrap();
    cx.simulate_prompt_answer("Delete Documents");
    cx.run_until_parked();
    assert!(vault.project(&project).is_ok(), "nothing was deleted");
    assert!(vault.document(&late.id).is_ok(), "the late import stays");
    cx.update(|_, cx| {
        assert!(tabs.read(cx).tabs.contains(first));
        let notice = tabs.read(cx).notices.message().unwrap();
        assert!(notice.contains("Choose again"), "{notice}");
    });
    // Asked again, now about both: they go.
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Delete Documents");
    cx.run_until_parked();
    assert!(vault.project(&project).is_err());
    assert!(vault.document(&late.id).is_err());
}

#[gpui::test]
fn the_project_page_moves_a_document_whose_tab_never_loaded(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let (project, document) = {
        let vault = mdoc_vault::Vault::open(&root, &[3; 32]).unwrap();
        let (project, document) = saved_project(&vault);
        // Saved by the app, it has its review: a move carries the names
        // in it.
        // "PERSON_1" replaced "Anna Petrova".
        use mdoc_pii::names::Names;
        let owner = mdoc_vault::Owner::Project(project.clone());
        let names = vault.names(&owner).unwrap();
        let anna = names.alias_holder("PERSON_1").unwrap();
        let (name, _) = names
            .add_wording(&anna, "Anna Petrova", mdoc_pii::names::How::Found)
            .unwrap();
        let saved = mdoc_pii::saved::SavedReview {
            applied: vec![mdoc_pii::saved::SavedApplied {
                form_of: None,
                id: 1,
                range: 0..8,
                name,
            }],
            next_id: 2,
            ..Default::default()
        };
        vault
            .update_document(&document, |d| d.review = Some(saved))
            .unwrap();
        (project, document)
    };
    // Its tab is restored behind another and never shown.
    let mut session = session_of(&document);
    session.tabs.insert(
        0,
        TabRecord {
            blank: true,
            name: Some("Untitled.md".into()),
            ..TabRecord::default()
        },
    );
    session.active = 0;
    let (tabs, cx) = boot_on_vault(cx, session, &root);
    let lazy = cx.update(|_, cx| tabs.read(cx).tabs.last().unwrap().id());
    cx.update(|_, cx| assert!(tabs.read(cx).tabs.get(lazy).unwrap().view().is_none()));
    let vault_id = mdoc_store::document_id::VaultId::parse(&document).unwrap();
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_project(&project, window, cx);
        tabs.move_document(vault_id, None, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(vault(&tabs, cx).document(&document).unwrap().project, None);
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(lazy, window, cx));
    cx.run_until_parked();
    let view = active(&tabs, cx);
    cx.update(|_, cx| {
        assert!(view.read(cx).project.link().is_none());
        assert_eq!(view.read(cx).pii.review().applied().len(), 1);
    });
}

/// Review of #1145, round 2 (P1): a name applied while a move waits joins
/// the source Project's names before the move reads the document, so it
/// is renumbered clear of the alias the destination gives someone else.
#[gpui::test]
fn a_name_applied_while_a_move_waits_moves_with_its_document(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let other = open_applied(
        &tabs,
        cx,
        dir.path(),
        "b.md",
        "Boris Ivanov signed.",
        &[("Boris Ivanov", Person)],
    );
    let to = new_project(&tabs, cx, other);
    let text = "Anna Petrova wrote.";
    let tab = open_applied(&tabs, cx, dir.path(), "a.md", text, &[]);
    new_project(&tabs, cx, tab);
    settle(cx);
    // Boris's document is edited, so its write runs first and the move
    // waits behind it.
    let other_view = view_of(&tabs, cx, other);
    other_view.update(cx, |view, cx| {
        view.editor.update(cx, |editor, cx| {
            let later = format!("{} Later.", editor.text());
            editor.set_text(later, cx);
        })
    });
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.autosave_all(window, cx);
        tabs.move_tab(tab, Some(to.clone()), window, cx);
    });
    let view = view_of(&tabs, cx, tab);
    view.update_in(cx, |view, window, cx| {
        view.pii.set_reviewing(true);
        view.pii
            .review_mut()
            .add_manual(text, 0.."Anna Petrova".len(), Person)
            .unwrap();
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    cx.run_until_parked();
    let document = stored(&tabs, cx, tab);
    assert_eq!(document.project.as_deref(), Some(to.as_str()));
    assert_eq!(document.markdown, "PERSON_2 wrote.");
    let names = table_names(&vault(&tabs, cx), mdoc_vault::Owner::Project(to.clone()));
    assert!(
        names
            .iter()
            .any(|n| n.alias == "PERSON_2" && n.originals.iter().any(|o| &**o == "Anna Petrova")),
        "{names:?}"
    );
    assert!(
        names
            .iter()
            .any(|n| n.alias == "PERSON_1" && n.originals.iter().any(|o| &**o == "Boris Ivanov")),
        "{names:?}"
    );
}

/// Review of #1145, round 2 (P1): a document moved into a Project while
/// Delete's question for Unfiled documents is up is never deleted: nothing
/// goes, and the question comes again for the ones still Unfiled.
#[gpui::test]
fn an_unfiled_delete_never_takes_a_document_moved_into_a_project_while_it_asked(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let first = open_applied(&tabs, cx, dir.path(), "a.md", "Ann wrote.", &[]);
    let second = open_applied(&tabs, cx, dir.path(), "b.md", "Ben wrote.", &[]);
    let ids: Vec<String> = cx.update(|_, cx| {
        [first, second]
            .iter()
            .map(|tab| {
                tabs.read(cx)
                    .tab_document(*tab, cx)
                    .unwrap()
                    .as_str()
                    .to_string()
            })
            .collect()
    });
    let vault = vault(&tabs, cx);
    let project = vault
        .create_project(mdoc_vault::NewProject {
            name: "Lease".into(),
            colour: None,
            pinned: false,
        })
        .unwrap();
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.delete_documents(ids.clone(), window, cx)
    });
    cx.run_until_parked();
    // A folder sheet's Add to a Project ends while the question shows.
    vault
        .move_document(&ids[1], Some(&project.id), &[])
        .unwrap()
        .done()
        .unwrap();
    cx.simulate_prompt_answer("Delete");
    cx.run_until_parked();
    assert!(vault.document(&ids[0]).is_ok(), "nothing was deleted");
    assert!(vault.document(&ids[1]).is_ok(), "the moved document stays");
    cx.update(|_, cx| {
        let notice = tabs.read(cx).notices.message().unwrap();
        assert!(notice.contains("Choose again"), "{notice}");
    });
    // Asked again, about the one still Unfiled: it goes.
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Delete");
    cx.run_until_parked();
    assert!(vault.document(&ids[0]).is_err());
    assert_eq!(
        vault.document(&ids[1]).unwrap().project.as_deref(),
        Some(project.id.as_str())
    );
}

/// Review of #1152 (P1): a proposal applied while a move waits is
/// numbered by the names the move gives before the document is written,
/// so the moved text restores to its own person.
#[gpui::test]
fn a_proposal_applied_while_a_move_waits_restores_to_its_person(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let other = open_applied(
        &tabs,
        cx,
        dir.path(),
        "c.md",
        "Boris Ivanov signed.",
        &[("Boris Ivanov", Person)],
    );
    let to = new_project(&tabs, cx, other);
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "b.md",
        "Anna Petrova called.",
        &[("Anna Petrova", Person)],
    );
    let from = new_project(&tabs, cx, first);
    let tab = open_applied(&tabs, cx, dir.path(), "a.md", "Anna Petrova wrote.", &[]);
    move_tab(&tabs, cx, tab, Some(&from));
    settle(cx);
    // The move waits behind another write.
    let other_view = view_of(&tabs, cx, other);
    other_view.update(cx, |view, cx| {
        view.editor.update(cx, |editor, cx| {
            let later = format!("{} Later.", editor.text());
            editor.set_text(later, cx);
        })
    });
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.autosave_all(window, cx);
        tabs.move_tab(tab, Some(to.clone()), window, cx);
    });
    // Then the tab applies its proposal.
    let view = view_of(&tabs, cx, tab);
    view.update_in(cx, |view, window, cx| {
        view.pii.set_reviewing(true);
        let text = view.editor.read(cx).text().to_string();
        if view.pii.review().remaining() == 0 {
            view.pii
                .review_mut()
                .add_manual(&text, 0.."Anna Petrova".len(), Person)
                .unwrap();
        }
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    cx.run_until_parked();
    let document = stored(&tabs, cx, tab);
    assert_eq!(document.project.as_deref(), Some(to.as_str()));
    let names = table_views(&vault(&tabs, cx), mdoc_vault::Owner::Project(to.clone()));
    let restored = mdoc_pii::restore::RestoreMap::from_names(names)
        .restore_in_place(&document.markdown)
        .text;
    assert_eq!(restored, "Anna Petrova wrote.", "{}", document.markdown);
}

/// Review of #1152 (P2): an Unfiled delete that fails because a record
/// can't be read for now keeps the document's tab and its edits: only a
/// record known to be gone closes it.
#[cfg(windows)]
#[gpui::test]
fn an_unfiled_delete_that_cannot_read_a_record_keeps_its_tab(cx: &mut TestAppContext) {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let tab = open_applied(&tabs, cx, dir.path(), "a.md", "Ann wrote.", &[]);
    let view = view_of(&tabs, cx, tab);
    view.update(cx, |view, cx| {
        view.editor
            .update(cx, |editor, cx| editor.set_text("Ann wrote, edited.", cx));
        view.cancel_autosave();
    });
    let id = cx.update(|_, cx| tabs.read(cx).tab_document(tab, cx).unwrap());
    let vault = vault(&tabs, cx);
    let record = vault.root().join("docs").join(id.as_str()).join("doc.enc");
    // Another program holds the record with no sharing: it can't be read.
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&record)
        .unwrap();
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.forget_documents(vec![id.clone()], window, cx)
    });
    cx.run_until_parked();
    drop(held);
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        assert!(tabs.tabs.contains(tab), "the tab stays");
        assert!(tabs.notices.message().is_some());
    });
    assert_eq!(text_of(&view, cx), "Ann wrote, edited.");
    assert!(vault.document(id.as_str()).is_ok(), "nothing was deleted");
}

/// Review of #1175 (P2): a Delete Documents that fails keeps a member that
/// is still there, with the edit it showed: it is not loaded again over it.
#[cfg(windows)]
#[gpui::test]
fn a_failed_project_delete_keeps_a_surviving_members_edit(cx: &mut TestAppContext) {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let tab = open_applied(&tabs, cx, dir.path(), "a.md", "Ann wrote.", &[]);
    let project = new_project(&tabs, cx, tab);
    let view = view_of(&tabs, cx, tab);
    view.update(cx, |view, cx| {
        view.editor
            .update(cx, |editor, cx| editor.set_text("Ann wrote, edited.", cx));
        view.cancel_autosave();
    });
    let id = cx.update(|_, cx| tabs.read(cx).tab_document(tab, cx).unwrap());
    let vault = vault(&tabs, cx);
    let record = vault.root().join("docs").join(id.as_str()).join("doc.enc");
    // Another program holds the record with no sharing: the delete fails.
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&record)
        .unwrap();
    tabs.update_in(cx, |tabs, window, cx| {
        let members = tabs.project_members(&project);
        let delete = mdoc_vault::ProjectDocuments::Delete;
        tabs.forget_project(&project, delete, members, window, cx);
    });
    cx.run_until_parked();
    drop(held);
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        assert!(tabs.tabs.contains(tab), "the tab stays");
        assert!(tabs.projects.moving.is_empty());
    });
    assert_eq!(text_of(&view, cx), "Ann wrote, edited.");
    assert!(vault.document(id.as_str()).is_ok());
}

/// Found by the interleaving test (ADR 0130): a document moved into a
/// Project just after another member found a new name is numbered against
/// that name too, so the two never share an alias.
#[gpui::test]
fn a_move_numbers_against_another_members_new_name(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let member = open_applied(
        &tabs,
        cx,
        dir.path(),
        "b.md",
        "Boris Ivanov signed for Clara Novak.",
        &[("Boris Ivanov", Person)],
    );
    let project = new_project(&tabs, cx, member);
    let moved = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova wrote.",
        &[("Anna Petrova", Person)],
    );
    settle(cx);
    let member_view = view_of(&tabs, cx, member);
    tabs.update_in(cx, |tabs, window, cx| {
        // Clara becomes the member's PERSON_2; its fold waits.
        member_view.update(cx, |view, cx| {
            let text = view.editor.read(cx).text().to_string();
            let start = text.find("Clara Novak").unwrap();
            view.pii.set_reviewing(true);
            view.pii
                .review_mut()
                .add_manual(&text, start..start + "Clara Novak".len(), Person)
                .unwrap();
            view.apply_all_pii(&PiiApplyAll, window, cx);
        });
        tabs.move_tab(moved, Some(project.clone()), window, cx);
    });
    settle(cx);
    let names = table_views(
        &vault(&tabs, cx),
        mdoc_vault::Owner::Project(project.clone()),
    );
    let restore = |markdown: &str| {
        mdoc_pii::restore::RestoreMap::from_names(names.clone())
            .restore_in_place(markdown)
            .text
    };
    assert_eq!(
        restore(&stored(&tabs, cx, moved).markdown),
        "Anna Petrova wrote."
    );
    assert_eq!(
        restore(&stored(&tabs, cx, member).markdown),
        "Boris Ivanov signed for Clara Novak."
    );
}

#[gpui::test]
fn a_delete_stops_when_a_move_changed_the_projects_documents(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova signed.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, first);
    let second = open_applied(
        &tabs,
        cx,
        dir.path(),
        "b.md",
        "Boris Ivanov signed.",
        &[("Boris Ivanov", Person)],
    );
    let id = cx.update(|_, cx| tabs.read(cx).tab_document(second, cx).unwrap());
    // Confirmed with one document; a move queued first brings a second.
    tabs.update_in(cx, |tabs, window, cx| {
        let asked = tabs.project_members(&project);
        tabs.move_tab(second, Some(project.clone()), window, cx);
        let delete = mdoc_vault::ProjectDocuments::Delete;
        tabs.forget_project(&project, delete, asked, window, cx);
    });
    cx.run_until_parked();
    // Asked again, about both.
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    let vault = vault(&tabs, cx);
    assert!(vault.project(&project).is_ok(), "nothing was deleted");
    assert!(vault.document(id.as_str()).is_ok());
    cx.update(|_, cx| {
        assert!(tabs.read(cx).tabs.contains(first) && tabs.read(cx).tabs.contains(second));
        let notice = tabs.read(cx).notices.message().unwrap();
        assert_eq!(notice, crate::workspace::projects::text::DELETE_CHANGED);
    });
}

/// Review of #1175: a Project delete that finds other documents than its
/// question named writes nothing, not even its members' edits, and asks
/// again.
#[gpui::test]
fn a_project_delete_that_finds_other_documents_writes_nothing(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let tab = open_applied(&tabs, cx, dir.path(), "a.md", "Ann wrote.", &[]);
    let project = new_project(&tabs, cx, tab);
    let other = open_applied(&tabs, cx, dir.path(), "b.md", "Ben wrote.", &[]);
    let other_id = cx.update(|_, cx| tabs.read(cx).tab_document(other, cx).unwrap());
    let vault = vault(&tabs, cx);
    let view = view_of(&tabs, cx, tab);
    view.update(cx, |view, cx| {
        view.editor
            .update(cx, |editor, cx| editor.set_text("Ann wrote, edited.", cx));
        view.cancel_autosave();
    });
    let members = cx.update(|_, cx| tabs.read(cx).project_members(&project));
    // Another handle moves a document in after the question.
    vault
        .move_document(other_id.as_str(), Some(&project), &[])
        .unwrap()
        .done()
        .unwrap();
    tabs.update_in(cx, |tabs, window, cx| {
        let unfiled = mdoc_vault::ProjectDocuments::MoveToUnfiled;
        tabs.forget_project(&project, unfiled, members, window, cx);
    });
    let document = stored(&tabs, cx, tab);
    assert_eq!(document.markdown, "Ann wrote.", "nothing was written");
    assert!(vault.project(&project).is_ok(), "nothing was deleted");
    assert!(cx.has_pending_prompt(), "asked again");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
}

/// Review of #1927: a reply saved to the Project while its delete question
/// is open is not deleted unasked; the question comes again and counts it.
#[gpui::test]
fn a_reply_saved_while_a_project_delete_asks_is_not_deleted(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let tab = open_applied(&tabs, cx, dir.path(), "a.md", "Ann wrote.", &[]);
    let project = new_project(&tabs, cx, tab);
    let vault = vault(&tabs, cx);
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.delete_project(project.clone(), window, cx)
    });
    cx.run_until_parked();
    // As the AI connector delivers one.
    let reply = vault
        .save_reply(mdoc_vault::NewReply {
            owner: mdoc_vault::ReplyOwner::Project(project.clone()),
            title: "Late answer".into(),
            source_app: None,
            markdown: "An answer.".into(),
        })
        .unwrap();
    cx.simulate_prompt_answer("Move to Unfiled");
    cx.run_until_parked();
    assert!(vault.reply(&reply.id).is_ok(), "the late reply is kept");
    assert!(cx.has_pending_prompt(), "asked again");
    cx.simulate_prompt_answer("Move to Unfiled");
    cx.run_until_parked();
    assert!(vault.project(&project).is_err(), "deleted once confirmed");
}

#[gpui::test]
fn a_move_gives_the_projects_open_members_its_names_at_once(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova signed.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, first);
    let second = open_applied(
        &tabs,
        cx,
        dir.path(),
        "b.md",
        "Boris Ivanov signed.",
        &[("Boris Ivanov", Person)],
    );
    move_tab(&tabs, cx, second, Some(&project));
    // The open member's door knows Boris as PERSON_2 before any fold: it
    // can't give that alias to someone else.
    let first_view = view_of(&tabs, cx, first);
    cx.update(|_, cx| {
        let door = first_view.read(cx).pii.review().names();
        assert!(door.alias_holder("PERSON_2").is_some());
    });
    first_view.update(cx, |view, cx| {
        let id = view.pii.review_mut().new_identity(Person);
        assert_ne!(view.pii.review().identity(id).unwrap().alias, "PERSON_2");
        let _ = cx;
    });
}

/// #1985: Ann Penrow merged into Bob Cox in a Project's list, then a
/// document there found "Penrow" as a form of Ann Penrow. The form hides
/// as the group, and it is Ann Penrow's wording: her name holds it, Bob
/// Cox's never does.
#[gpui::test]
fn a_form_found_while_merged_is_the_name_it_was_matched_to(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    use mdoc_pii::names::Names as _;
    const TEXT: &str = "Ann Penrow met Dee. Then Penrow left Rome.";
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Bob Cox came. Ann Penrow paid.",
        &[("Bob Cox", Person), ("Ann Penrow", Person)],
    );
    let project = new_project(&tabs, cx, first);
    let vault = vault(&tabs, cx);
    let owner = mdoc_vault::Owner::Project(project.clone());
    let names = || vault.names(&owner).unwrap();
    let holder = |wording: &str| {
        (names().names().into_iter())
            .find(|n| n.wordings.iter().any(|(_, w)| &**w == wording))
            .unwrap()
            .id
    };
    let (bob, ann) = (holder("Bob Cox"), holder("Ann Penrow"));
    names().merge(&ann, &bob).unwrap();
    let path = dir.path().join("letter.md");
    std::fs::write(&path, TEXT).unwrap();
    tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
    cx.run_until_parked();
    let id = cx.update(|_, cx| tabs.read(cx).tabs.active());
    move_tab(&tabs, cx, id, Some(&project));
    let view = active(&tabs, cx);
    view.update_in(cx, |view, _, cx| {
        view.pii.set_reviewing(true);
        (view.pii).add_scan(mdoc_store::settings::PiiConfig::default());
        let found = |range: std::ops::Range<usize>| mdoc_pii::Detection {
            range,
            category: Person,
            score: 1.,
            recognizer: mdoc_pii::Recognizer::Model,
        };
        let review = view.pii.review_mut();
        (review.ingest(TEXT, vec![found(0..10), found(15..18)])).unwrap();
        view.review_changed(cx);
    });
    wait(cx, 800);
    view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&PiiApplyAll, window, cx)
    });
    wait(cx, 800);
    wait(cx, 800);
    let stored = vault
        .document(&document_of(&tabs, id, cx))
        .unwrap()
        .markdown;
    assert!(!stored.contains("Penrow"), "{stored}");
    let holds = |id: &str| -> Vec<String> {
        let name = names().name(id).unwrap();
        name.wordings.iter().map(|(_, w)| w.to_string()).collect()
    };
    assert_eq!(holds(&bob), ["Bob Cox"]);
    assert_eq!(holds(&ann), ["Ann Penrow", "Penrow"]);
}
