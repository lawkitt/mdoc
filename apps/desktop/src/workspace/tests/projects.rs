//! Projects across tabs: a move into a new or existing Project, out to
//! Unfiled and back with Undo, members following each other, deleting a
//! Project, and what the Vault and the session keep (`Projects`).
pub(super) mod export_project;
pub(super) mod folder_sheet;
pub(super) mod move_into;
mod names_elsewhere;
mod names_list;
pub(super) mod project_page;
mod while_it_opens;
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

/// All that was done is saved.
fn settle(cx: &mut VisualTestContext) {
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
}

fn type_later(view: &Entity<DocumentView>, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        view.put_text(format!("{} Later.", view.editor.read(cx).text()), cx)
    });
}

#[gpui::test]
fn an_unfiled_documents_names_are_kept_with_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    tabs.update_in(cx, |tabs, window, cx| tabs.autosave(tab, window, cx));
    cx.run_until_parked();
    let document = stored(&tabs, cx, tab);
    assert_eq!(document.project, None);
    assert_eq!(document.markdown, "PERSON_1 met ORG_2.");
    let owner = mdoc_vault::Owner::Document(document.id.clone());
    let mut known = vault(&tabs, cx).known(&owner).unwrap();
    assert_eq!(mdoc_session::names::list(&mut known).len(), 2);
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
    let names = project_names(&tabs, cx, &id);
    assert_eq!(names[0].alias, "PERSON_1");
    assert_eq!(names[0].words, ["Anna Petrova"]);
    assert_eq!(stored(&tabs, cx, tab).project.as_deref(), Some(id.as_str()));
    let view = active(&tabs, cx);
    assert_eq!(text_of(&view, cx), "PERSON_1 met ORG_2.");
    // The session names no Project.
    let json = cx.update(|_, cx| serde_json::to_string(&tabs.read(cx).snapshot(cx)).unwrap());
    assert!(!json.contains("contract"), "{json}");

    view.update(cx, |view, cx| {
        assert!(view.rename_shown("PERSON_1", "BUYER", cx))
    });
    assert_eq!(project_names(&tabs, cx, &id)[0].alias, "BUYER_1");
}

#[gpui::test]
fn a_projects_document_opens_with_its_names(cx: &mut TestAppContext) {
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
        let names = &view.pii.shown().names;
        assert_eq!(names.len(), 1);
        assert_eq!(names[0].alias, "PERSON_1");
    });
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    assert_eq!(
        stored(&tabs, cx, tab).project.as_deref(),
        Some(project.as_str())
    );
}

#[gpui::test]
fn a_move_asks_about_the_projects_names_and_a_rename_reaches_each_member(cx: &mut TestAppContext) {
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
    move_tab(&tabs, cx, second, Some(&project));
    let second_view = view_of(&tabs, cx, second);
    let moved = "PERSON_3 wrote to Anna Petrova.";
    assert_eq!(text_of(&second_view, cx), moved);
    assert_eq!(stored(&tabs, cx, second).markdown, moved);
    cx.update(|_, cx| {
        let view = second_view.read(cx);
        assert_eq!(view.project.link().unwrap().id, project);
        assert_eq!(view.pii.shown().asked(), 1, "Anna is known here");
    });
    second_view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&PiiApplyAll, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(text_of(&second_view, cx), "PERSON_3 wrote to PERSON_1.");

    // An Undo there takes back its own Replace all, never the rename.
    let first_view = view_of(&tabs, cx, first);
    first_view.update(cx, |view, cx| {
        assert!(view.rename_shown("PERSON_1", "BUYER", cx))
    });
    settle(cx);
    assert_eq!(text_of(&first_view, cx), "BUYER_1 met ORG_2.");
    assert_eq!(text_of(&second_view, cx), "PERSON_3 wrote to BUYER_1.");
    cx.update(|window, cx| {
        window.focus(&second_view.read(cx).editor.read(cx).focus_handle(cx), cx)
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    assert_eq!(text_of(&second_view, cx), moved);
}

/// New on a Project's page makes a document of that Project, from its first
/// letter; New on Home an Unfiled one.
#[gpui::test]
fn new_on_a_projects_page_makes_a_document_of_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (project, _) = saved_project(&mdoc_vault::Vault::open(dir.path(), &[3; 32]).unwrap());
    let (tabs, cx) = boot_on_vault(cx, Session::default(), dir.path());
    for on_page in [true, false] {
        tabs.update_in(cx, |tabs, window, cx| match on_page {
            true => tabs.show_project_page(
                &project,
                crate::workspace::projects::project_page::Place::Header,
                window,
                cx,
            ),
            false => tabs.show_home(window, cx),
        });
        settle(cx);
        cx.dispatch_action(New);
        cx.run_until_parked();
        cx.simulate_input("Anna Petrova");
        settle(cx);
        let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
        let of = on_page.then(|| project.clone());
        assert_eq!(stored(&tabs, cx, tab).project, of);
        let view = view_of(&tabs, cx, tab);
        let linked = view.read_with(cx, |view, _| {
            view.project.link().map(|link| link.id.clone())
        });
        assert_eq!(linked, of);
        // The Project knows her.
        let asked = view.read_with(cx, |view, _| {
            view.pii.shown().count(crate::review::shown::Kind::Asked)
        });
        assert_eq!(asked, usize::from(on_page));
    }
}

/// The Names page counts the documents that have a name, open or not.
#[gpui::test]
fn a_name_is_counted_in_a_closed_document(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), dir.path());
    let anna = [("Anna Petrova", mdoc_pii::Category::Person)];
    let first = open_applied(&tabs, cx, dir.path(), "a.md", "Anna Petrova called.", &anna);
    let project = new_project(&tabs, cx, first);
    let second = open_applied(&tabs, cx, dir.path(), "b.md", "Anna Petrova wrote.", &anna);
    move_tab(&tabs, cx, second, Some(&project));
    view_of(&tabs, cx, second).update_in(cx, |view, window, cx| {
        view.apply_all_pii(&PiiApplyAll, window, cx)
    });
    settle(cx);
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.close_tab(first, window, cx);
        tabs.close_tab(second, window, cx);
    });
    settle(cx);
    tabs.read_with(cx, |tabs, _| {
        let names = tabs.project_names(&project).unwrap();
        let counts: Vec<_> = names.rows.iter().map(|row| row.documents).collect();
        assert_eq!(counts, [2]);
    });
}

/// A document that goes by its first line is called in the header as that line
/// reads.
#[gpui::test]
fn the_header_says_the_first_line_as_it_shows(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), dir.path());
    cx.dispatch_action(New);
    cx.run_until_parked();
    cx.simulate_input("Paid by Anna Petrova.");
    settle(cx);
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let view = view_of(&tabs, cx, tab);
    view.update_in(cx, |view, window, cx| {
        view.scan_names(&[("Anna Petrova", mdoc_pii::Category::Person)], cx);
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    settle(cx);
    for (of, title) in [
        (crate::document::ReadingView::Text, "Paid by Anna Petrova."),
        (crate::document::ReadingView::ForAi, "Paid by PERSON_1."),
    ] {
        view.update_in(cx, |view, window, cx| {
            view.show_reading_view(of, window, cx)
        });
        cx.run_until_parked();
        view.read_with(cx, |view, _| assert_eq!(view.title_in_view(), title));
    }
}

/// The window opens where it was, and in the middle at its size where that
/// display is gone.
#[gpui::test]
fn the_window_opens_where_it_was(cx: &mut TestAppContext) {
    use gpui::WindowBounds::{Maximized, Windowed};
    cx.update(|cx| {
        let here = cx.displays()[0].uuid().unwrap().to_string();
        let mut place = mdoc_store::session_store::WindowPlace {
            x: 40.,
            y: 60.,
            width: 900.,
            height: 640.,
            maximized: false,
            display: Some(here),
        };
        let was = gpui::Bounds::new(
            gpui::point(gpui::px(40.), gpui::px(60.)),
            gpui::size(gpui::px(900.), gpui::px(640.)),
        );
        let (opens, display) = crate::workspace::opening(Some(place.clone()), cx);
        assert_eq!(opens, Windowed(was));
        assert!(display.is_some());
        // All of it is on the display, also where that is smaller now.
        let room = cx.displays()[0].visible_bounds();
        place.x = f32::from(room.right()) - 500.;
        let (opens, _) = crate::workspace::opening(Some(place.clone()), cx);
        assert_eq!(opens.get_bounds().right(), room.right());
        assert_eq!(opens.get_bounds().size, was.size);
        place.x = 40.;
        place.maximized = true;
        assert_eq!(
            crate::workspace::opening(Some(place.clone()), cx).0,
            Maximized(was)
        );
        place.display = Some("gone".into());
        let (opens, display) = crate::workspace::opening(Some(place), cx);
        assert_eq!(opens.get_bounds().size, was.size);
        assert_ne!(opens.get_bounds().origin, was.origin);
        assert!(display.is_none());
    });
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
fn undo_moves_a_document_back(cx: &mut TestAppContext) {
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
    move_tab(&tabs, cx, second, Some(&project));
    // Undo from the toast: back in Unfiled.
    draw(cx);
    let undo = cx.debug_bounds("move-toast-undo").unwrap().center();
    cx.simulate_click(undo, Default::default());
    cx.run_until_parked();
    let document = stored(&tabs, cx, second);
    assert_eq!(document.project, None);
    assert_eq!(document.markdown, "PERSON_2 signed.");
    let view = view_of(&tabs, cx, second);
    assert_eq!(text_of(&view, cx), "PERSON_2 signed.");
    cx.update(|_, cx| {
        assert!(view.read(cx).project.link().is_none());
        assert_eq!(view.read(cx).pii.shown().names.len(), 1);
    });
    // The Project forgets nobody it met.
    assert_eq!(project_names(&tabs, cx, &project).len(), 2);
}

/// A reply was saved in the new Project meanwhile: only a question may delete
/// that.
#[gpui::test]
fn undo_of_a_move_to_a_new_project_keeps_what_it_holds(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
    let names = [("Anna Petrova", mdoc_pii::Category::Person)];
    let tab = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova signed.",
        &names,
    );
    let project = new_project(&tabs, cx, tab);
    let from = mdoc_vault::SharedFrom::Project(project.clone());
    let vault = vault(&tabs, cx);
    (vault.receive_reply(&from, "Reply".into(), None, "PERSON_1 agreed.")).unwrap();
    draw(cx);
    let undo = cx.debug_bounds("move-toast-undo").unwrap().center();
    cx.simulate_click(undo, Default::default());
    cx.run_until_parked();
    assert_eq!(stored(&tabs, cx, tab).project, None);
    assert_eq!(vault.replies_of_project(&project).len(), 1);
    assert!(vault.project(&project).is_ok());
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
    assert_eq!(document.markdown, "PERSON_1 met ORG_2.");
    let view = view_of(&tabs, cx, first);
    cx.update(|_, cx| {
        assert!(view.read(cx).project.link().is_none());
        assert_eq!(view.read(cx).pii.shown().names.len(), 2);
    });
    // The Project stays, with the names it had.
    assert_eq!(project_names(&tabs, cx, &project).len(), 2);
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
        tabs.change_scan_settings(&project, skip_addresses(), cx);
        tabs.move_tab(second, Some(project.clone()), window, cx);
        tabs.add_project_name(&project, "Clara Diaz", Person, cx);
    });
    cx.run_until_parked();
    let saved = vault(&tabs, cx).project(&project).unwrap();
    let names = project_names(&tabs, cx, &project);
    let mut words: Vec<_> = names.iter().map(|name| name.words[0].clone()).collect();
    words.sort();
    assert_eq!(words, ["Anna Petrova", "Boris Ivanov", "Clara Diaz"]);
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
    let from = mdoc_vault::SharedFrom::Project(project.clone());
    let reply = vault.receive_reply(&from, "Reply".into(), None, "PERSON_1 agreed.");
    let (reply, _) = reply.unwrap();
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
        assert_eq!(view.read(cx).pii.shown().names.len(), 1);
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
        let view = view.read(cx);
        assert_eq!(view.pii.shown().asked(), 1, "the new term is asked about");
        assert_eq!(view.pii.shown().names.len(), 2);
    });
    let names = project_names(&tabs, cx, &project);
    assert!(names.iter().any(|name| name.words == ["Project Bluebird"]));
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
            Some("Call PERSON_1 at ORG_2 today.")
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
        tabs.change_scan_settings(&project, skip_addresses(), cx)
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

    let reply = "PERSON_1 thanks ORG_2 and PERSON_9.";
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

    // "person 1" may be one of something: it stays, and the notice says so.
    for (given, want, says) in [
        (
            "PERSON_1 gives each person 1 key.",
            "Anna Petrova gives each person 1 key.",
            "Restored 1 name from this document in the clipboard; 1 alias unrecognized, left as is.",
        ),
        (
            "Give each person 1 key.",
            "Give each person 1 key.",
            "No names from this document were restored: 1 alias unrecognized. The clipboard is unchanged.",
        ),
    ] {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(given.into()));
        cx.dispatch_action(crate::workspace::RestoreClipboard);
        cx.run_until_parked();
        assert_eq!(clipboard(cx), want);
        assert_eq!(restored(cx), given != want);
        let notice = view.read_with(cx, |view, _| {
            view.clipboard_notice.text().map(str::to_owned)
        });
        assert_eq!(notice.as_deref(), Some(says));
    }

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

/// Delete Project › Move to Unfiled writes each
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
    type_later(&view, cx);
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

/// A member that can't be written stops Delete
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
    replace(&view, cx, &[("Anna Petrova", Person)]);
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

/// A name applied while Delete Project › Move to Unfiled waits goes with the
/// member, which restores it.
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
    type_later(&view, cx);
    tabs.update_in(cx, |tabs, window, cx| {
        let members = tabs.project_members(&project);
        let unfiled = mdoc_vault::ProjectDocuments::MoveToUnfiled;
        // A write runs first, so the delete waits behind it.
        tabs.autosave_all(window, cx);
        tabs.forget_project(&project, unfiled, members, window, cx);
    });
    view.update_in(cx, |view, window, cx| {
        view.scan_names(&[("Boris Ivanov", Person)], cx);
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
}

/// An open member with no edit of its own is not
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

/// A document imported into the Project while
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
    let (project, document) = saved_project(&mdoc_vault::Vault::open(&root, &[3; 32]).unwrap());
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
        assert_eq!(view.read(cx).pii.shown().names.len(), 1);
    });
}

/// A name applied while a move waits is in the document that moves, with
/// a number that nobody has.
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
    type_later(&other_view, cx);
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.autosave_all(window, cx);
        tabs.move_tab(tab, Some(to.clone()), window, cx);
    });
    let view = view_of(&tabs, cx, tab);
    view.update_in(cx, |view, window, cx| {
        view.scan_names(&[("Anna Petrova", mdoc_pii::Category::Person)], cx);
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    cx.run_until_parked();
    let document = stored(&tabs, cx, tab);
    assert_eq!(document.project.as_deref(), Some(to.as_str()));
    assert_eq!(document.markdown, "PERSON_2 wrote.");
    assert_eq!(project_names(&tabs, cx, &to).len(), 2);
}

/// A document moved into a Project while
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
        .file_document(&ids[1], None, Some(&project.id))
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

/// A damaged document whose file is put back from a backup while its delete
/// question is up is never deleted; one still damaged goes, out of its Project.
#[gpui::test]
fn a_damaged_delete_never_takes_a_document_that_opens_again(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let tab = open_applied(&tabs, cx, dir.path(), "a.md", "Ann wrote.", &[]);
    new_project(&tabs, cx, tab);
    let id = cx.update(|_, cx| tabs.read(cx).tab_document(tab, cx).unwrap());
    let vault = vault(&tabs, cx);
    let record = vault.root().join("docs").join(id.as_str()).join("doc.enc");
    let good = std::fs::read(&record).unwrap();
    let ask = |cx: &mut VisualTestContext| {
        std::fs::write(&record, b"damaged").unwrap();
        vault.refresh().unwrap();
        assert!(vault.document(id.as_str()).is_err());
        tabs.update_in(cx, |tabs, window, cx| {
            tabs.ask_delete_damaged(id.as_str(), window, cx)
        });
        cx.run_until_parked();
    };
    ask(cx);
    std::fs::write(&record, &good).unwrap();
    cx.simulate_prompt_answer("Delete");
    cx.run_until_parked();
    vault.refresh().unwrap();
    assert_eq!(vault.document(id.as_str()).unwrap().markdown, "Ann wrote.");
    ask(cx);
    cx.simulate_prompt_answer("Delete");
    cx.run_until_parked();
    assert!(!record.exists());
}

/// An Unfiled delete that fails because a record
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
        view.put_text("Ann wrote, edited.".into(), cx);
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

/// A Delete Documents that fails keeps a member that
/// is still there, with the edit it showed: it is not loaded again over it.
#[gpui::test]
fn a_failed_project_delete_keeps_a_surviving_members_edit(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let tab = open_applied(&tabs, cx, dir.path(), "a.md", "Ann wrote.", &[]);
    let project = new_project(&tabs, cx, tab);
    let view = view_of(&tabs, cx, tab);
    view.update(cx, |view, cx| {
        view.put_text("Ann wrote, edited.".into(), cx);
        view.cancel_autosave();
    });
    let id = cx.update(|_, cx| tabs.read(cx).tab_document(tab, cx).unwrap());
    let vault = vault(&tabs, cx);
    // A folder where a file of the Project goes: the delete fails.
    let activity = vault.root().join("activity").join(format!("{project}.enc"));
    std::fs::create_dir_all(&activity).unwrap();
    tabs.update_in(cx, |tabs, window, cx| {
        let members = tabs.project_members(&project);
        let delete = mdoc_vault::ProjectDocuments::Delete;
        tabs.forget_project(&project, delete, members, window, cx);
    });
    cx.run_until_parked();
    std::fs::remove_dir(&activity).unwrap();
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        assert!(tabs.tabs.contains(tab), "the tab stays");
        assert!(tabs.projects.moving.is_empty());
        assert!(tabs.notices.message().is_some());
    });
    assert_eq!(text_of(&view, cx), "Ann wrote, edited.");
    assert!(vault.document(id.as_str()).is_ok());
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

/// A Project delete that finds other documents than its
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
        view.put_text("Ann wrote, edited.".into(), cx);
        view.cancel_autosave();
    });
    let members = cx.update(|_, cx| tabs.read(cx).project_members(&project));
    // Another handle moves a document in after the question.
    vault
        .file_document(other_id.as_str(), None, Some(&project))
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

/// A reply saved to the Project while its delete question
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
    let from = mdoc_vault::SharedFrom::Project(project.clone());
    let reply = vault.receive_reply(&from, "Late answer".into(), None, "An answer.");
    let (reply, _) = reply.unwrap();
    cx.simulate_prompt_answer("Move to Unfiled");
    cx.run_until_parked();
    assert!(vault.reply(&reply.id).is_ok(), "the late reply is kept");
    assert!(cx.has_pending_prompt(), "asked again");
    cx.simulate_prompt_answer("Move to Unfiled");
    cx.run_until_parked();
    assert!(vault.project(&project).is_err(), "deleted once confirmed");
}

/// A question asked while another is open waits for it: none reads as
/// Cancel unseen.
#[gpui::test]
fn every_question_of_the_apps_dialog_is_asked_in_turn(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let filed = open_applied(&tabs, cx, dir.path(), "a.md", "Ann wrote.", &[]);
    let project = new_project(&tabs, cx, filed);
    let loose = open_applied(&tabs, cx, dir.path(), "b.md", "Ben wrote.", &[]);
    let loose = stored(&tabs, cx, loose).id;
    tabs.update(cx, |tabs, cx| tabs.install_prompts(cx));
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.delete_project(project.clone(), window, cx);
        tabs.delete_documents(vec![loose.clone()], window, cx);
    });
    wait(cx, 800);
    for left in [2, 1] {
        assert!(cx.update(|window, _| window.has_active_prompt()), "{left}");
        draw(cx);
        let delete = ["confirm-Delete", "confirm-Delete Documents"]
            .into_iter()
            .find_map(|answer| cx.debug_bounds(answer));
        cx.simulate_click(delete.unwrap().center(), gpui::Modifiers::default());
        wait(cx, 800);
    }
    let vault = vault(&tabs, cx);
    assert!(vault.project(&project).is_err() && vault.document(&loose).is_err());
}

fn skip_addresses() -> crate::workspace::projects::ProjectChange {
    crate::workspace::projects::ProjectChange::Skip {
        tokens: vec![mdoc_pii::Category::Address.token().into()],
        skipped: true,
    }
}
