//! Replies saved bound to the wrong alias, found by review rather than by
//! the search: each restores a token as no one, where the box restored it.
use crate::workspace::{PasteAiResponse, tests::*};
use mdoc_pii::Category::Person;

/// Let the box's pause end and its save run.
fn settle(cx: &mut VisualTestContext) {
    for millis in [1600, 800, 800] {
        cx.executor().advance_clock(Duration::from_millis(millis));
        cx.run_until_parked();
    }
}

/// The Reply page's restored text.
fn page_text(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        let page = tabs.read(cx).reply_page.as_ref().expect("the Reply page");
        page.restored().text.clone()
    })
}

/// A reply that names Anna by her alias before a rename restores her in the
/// box, and so on its saved page.
#[gpui::test]
fn a_reply_in_an_earlier_alias_restores_once_saved(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let view = active(&tabs, cx);
    // The mapping panel's Rename rewrites every mention, so the review keeps
    // no earlier alias; one it still gives (text holding it) is set here.
    view.update(cx, |view, cx| {
        let review = view.pii.review_mut();
        let anna = crate::names::called(review, "PERSON_1").unwrap();
        review.rename_identity(anna, "WITNESS").unwrap();
        view.review_changed(cx);
    });
    settle(cx);
    copy_text(&view, cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_1 signed for ORG_1.", window, cx)
    });
    settle(cx);
    let restored = "Anna Petrova signed for Northwind Traders Ltd.";
    let (boxed, id) = view.update(cx, |view, _| {
        view.refresh_reply();
        (view.reply.restored().text.clone(), view.reply.saved_id())
    });
    assert_eq!(boxed, restored);
    let id = id.expect("the box saved its reply");
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    cx.run_until_parked();
    assert_eq!(page_text(&tabs, cx), restored);
}

/// Paste AI Reply in one member restores an alias only another member of
/// its Project uses, as the Project's names give it.
#[gpui::test]
fn a_pasted_reply_restores_another_members_alias(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Anna Petrova signed.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, first);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let second = open_applied(
        &tabs,
        cx,
        dir.path(),
        "receipt.md",
        "Boris Ivanov paid.",
        &[("Boris Ivanov", Person)],
    );
    move_tab(&tabs, cx, second, Some(&project));
    settle(cx);
    let text = |cx: &mut VisualTestContext, tab| {
        cx.update(|_, cx| {
            let view = tabs.read(cx).tabs.get(tab).unwrap().view().unwrap().clone();
            view.read(cx).editor.read(cx).text().to_owned()
        })
    };
    assert_eq!(text(cx, first), "PERSON_1 signed.");
    assert_eq!(text(cx, second), "PERSON_2 paid.");
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(first, window, cx));
    cx.run_until_parked();
    let view = active(&tabs, cx);
    copy_text(&view, cx);
    // The member that uses PERSON_2 was copied too.
    copy_text(&cx_view(&tabs, cx, second), cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
        "PERSON_1 was paid by PERSON_2.".into(),
    ));
    view.update_in(cx, |view, window, cx| {
        view.paste_ai_response(&PasteAiResponse, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(
        page_text(&tabs, cx),
        "Anna Petrova was paid by Boris Ivanov."
    );
}

/// Two members give two names one custom alias: their door, the
/// Project's names, refuses the second before its review or text changes
/// (#1527 Decision 27; rollup #1630, finding 1), so no fold has an alias to
/// give away and a reply names the first's.
#[gpui::test]
fn a_second_member_cannot_give_its_name_an_alias_the_first_took(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Organization;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Northwind Ltd paid.",
        &[("Northwind Ltd", Organization)],
    );
    let project = new_project(&tabs, cx, first);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let second = open_applied(
        &tabs,
        cx,
        dir.path(),
        "receipt.md",
        "Elm Row LLP paid.",
        &[("Elm Row LLP", Organization)],
    );
    move_tab(&tabs, cx, second, Some(&project));
    settle(cx);
    let (first, second) = (cx_view(&tabs, cx, first), cx_view(&tabs, cx, second));
    second.update(cx, |view, cx| {
        let id = crate::names::called(view.pii.review(), "ORG_2").unwrap();
        view.rename_identity(id, "CLIENT", cx).unwrap();
    });
    first.update(cx, |view, cx| {
        let id = crate::names::called(view.pii.review(), "ORG_1").unwrap();
        assert!(view.rename_identity(id, "CLIENT", cx).is_err());
        assert_eq!(view.pii.review().identity(id).unwrap().alias, "ORG_1");
    });
    copy_text(&first, cx);
    first.update_in(cx, |view, window, cx| {
        view.fill_reply("ORG_1 agrees.", window, cx)
    });
    settle(cx);
    let holder = (project_names(&tabs, cx, &project).into_iter())
        .find(|(alias, _)| alias == "CLIENT")
        .map(|(_, originals)| originals);
    assert_eq!(holder, Some(vec!["Elm Row LLP".to_string()]));
    let id = (first.read_with(cx, |view, _| view.reply.saved_id())).expect("the box saved");
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    cx.run_until_parked();
    assert_eq!(page_text(&tabs, cx), "Northwind Ltd agrees.");
}

/// The view of tab `tab`.
fn cx_view(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, tab: u64) -> Entity<DocumentView> {
    cx.update(|_, cx| tabs.read(cx).tabs.get(tab).unwrap().view().unwrap().clone())
}

/// Project `id`'s names: each alias and its wordings.
fn project_names(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    id: &str,
) -> Vec<(String, Vec<String>)> {
    (project_rows(tabs, cx, id).into_iter())
        .map(|identity| (identity.alias, identity.originals))
        .collect()
}

/// An Unfiled document's reply saved while two of its names are merged
/// keeps each token's own person: the merge's Undo unmerges it (#1527
/// Decision 39), and its page then restores both, as the box does.
#[gpui::test]
fn a_reply_saved_during_a_merge_restores_both_after_its_undo(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    open_applied(
        &tabs,
        cx,
        dir.path(),
        "loan.md",
        "Anna Petrova lent to Boris Ivanov.",
        &[("Anna Petrova", Person), ("Boris Ivanov", Person)],
    );
    let view = active(&tabs, cx);
    copy_text(&view, cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_1 owes PERSON_2.", window, cx)
    });
    settle(cx);
    view.update(cx, |view, cx| {
        let review = view.pii.review();
        let anna = crate::names::called(review, "PERSON_1").unwrap();
        let boris = crate::names::called(review, "PERSON_2").unwrap();
        view.merge_identities(anna, boris, cx);
    });
    settle(cx);
    // An edit while merged: the box saves its text as it stands.
    let merged = view.read_with(cx, |view, _| view.reply.text().to_owned());
    copy_text(&view, cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply(&format!("{merged} Today."), window, cx)
    });
    settle(cx);
    let id = (view.read_with(cx, |view, _| view.reply.saved_id())).expect("the box saved");
    view.update_in(cx, |view, window, cx| {
        view.editor
            .update(cx, |editor, cx| editor.undo(&mdoc_editor::Undo, window, cx))
    });
    settle(cx);
    let restored = "Anna Petrova owes Boris Ivanov. Today.";
    let boxed = view.update(cx, |view, _| {
        view.refresh_reply();
        view.reply.restored().text.clone()
    });
    assert_eq!(boxed, restored, "the box");
    // Saved anew: one alias per person again, each bound to its own.
    let saved = vault(&tabs, cx).reply(&id).unwrap();
    assert_eq!(saved.markdown, "PERSON_1 owes PERSON_2. Today.");
    let [anna, boris] = [0, 1].map(|at| saved.tokens[at].name.clone().unwrap());
    assert_ne!(anna, boris);
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    cx.run_until_parked();
    assert_eq!(page_text(&tabs, cx), restored, "the saved reply's page");
}

/// Anna in one member and `second` in another, both in one Project, with
/// the first one active: the two views and the Project.
fn two_members<'a>(
    cx: &'a mut TestAppContext,
    dir: &std::path::Path,
    second: (&str, &[(&str, mdoc_pii::Category)]),
) -> (
    Entity<Workspace>,
    &'a mut VisualTestContext,
    Entity<DocumentView>,
    Entity<DocumentView>,
    String,
) {
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let first = open_applied(
        &tabs,
        cx,
        dir,
        "lease.md",
        "Anna Petrova signed.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, first);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let other = open_applied(&tabs, cx, dir, "receipt.md", second.0, second.1);
    move_tab(&tabs, cx, other, Some(&project));
    settle(cx);
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(first, window, cx));
    cx.run_until_parked();
    let (first, other) = (cx_view(&tabs, cx, first), cx_view(&tabs, cx, other));
    (tabs, cx, first, other, project)
}

/// The box's text and what it restores to, read now.
fn boxed(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> (String, String) {
    view.update(cx, |view, _| {
        view.refresh_reply();
        (
            view.reply.text().to_owned(),
            view.reply.restored().text.clone(),
        )
    })
}

/// The box restores from its door as the table is now: a rename and a
/// merge made in another member show at once, with no fold to wait for,
/// and its text stays as pasted. Saved, it reads its stored tokens as its
/// Reply page does: a token that named no one at its save stays
/// unrecognized, an alias given to that spelling since notwithstanding,
/// and an edit that leaves it alone keeps it so (names-replies.md,
/// Restoring; Codex on #1731, P1 3; #1955 correction 3).
#[gpui::test]
fn the_box_restores_a_rename_and_a_merge_made_elsewhere_at_once(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let names = [("Boris Ivanov", Person), ("Carl Berg", Person)];
    let (tabs, cx, first, second, _) =
        two_members(cx, dir.path(), ("Boris Ivanov paid Carl Berg.", &names));
    let (boris, carl) = second.read_with(cx, |view, _| {
        let names = view.pii.review().names().names();
        let alias = |wording: &str| {
            let name = names
                .iter()
                .find(|n| n.wordings.iter().any(|(_, w)| &**w == wording));
            name.unwrap().alias.clone()
        };
        (alias("Boris Ivanov"), alias("Carl Berg"))
    });
    let reply = format!("PAYER paid {carl}.");
    copy_text(&second, cx);
    first.update_in(cx, |view, window, cx| view.fill_reply(&reply, window, cx));
    settle(cx);
    let id = (first.read_with(cx, |view, _| view.reply.saved_id())).expect("the box saved");
    let page = |cx: &mut VisualTestContext| {
        tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
        cx.run_until_parked();
        page_text(&tabs, cx)
    };
    let restored = "PAYER paid Carl Berg.";
    assert_eq!(boxed(&first, cx), (reply.clone(), restored.into()));
    assert_eq!(page(cx), restored);

    second.update(cx, |view, cx| {
        let boris = crate::names::called(view.pii.review(), &boris).unwrap();
        view.rename_identity(boris, "PAYER", cx).unwrap();
    });
    cx.run_until_parked();
    assert_eq!(boxed(&first, cx), (reply.clone(), restored.into()));
    assert_eq!(page(cx), restored);

    second.update(cx, |view, cx| {
        let review = view.pii.review();
        let carl = crate::names::called(review, &carl).unwrap();
        let boris = crate::names::called(review, "PAYER").unwrap();
        view.merge_identities(carl, boris, cx);
    });
    cx.run_until_parked();
    let merged = "PAYER paid Boris Ivanov.";
    assert_eq!(boxed(&first, cx), (reply.clone(), merged.into()));
    assert_eq!(page(cx), merged);

    // An edit keeps each token it leaves alone: no exit carried `PAYER`.
    let edited = format!("{reply} Done.");
    first.update_in(cx, |view, window, cx| view.fill_reply(&edited, window, cx));
    let read = "PAYER paid Boris Ivanov. Done.";
    assert_eq!(boxed(&first, cx), (edited.clone(), read.into()), "pending");
    settle(cx);
    assert_eq!(boxed(&first, cx), (edited, read.into()), "saved");
    assert_eq!(page(cx), read);
}

/// A letter that left its Project keeps its box's reply, which that Project
/// owns: a merge there shows in the box at once, as in a member's.
#[gpui::test]
fn the_box_of_a_letter_that_left_follows_its_replys_project(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let names = [("Boris Ivanov", Person), ("Carl Berg", Person)];
    let (tabs, cx, first, second, _) =
        two_members(cx, dir.path(), ("Boris Ivanov paid Carl Berg.", &names));
    let alias = |view: &DocumentView, wording: &str| {
        let names = view.pii.review().names().names();
        let held = (names.iter()).find(|n| n.wordings.iter().any(|(_, w)| &**w == wording));
        held.unwrap().alias.clone()
    };
    let carl = second.read_with(cx, |view, _| alias(view, "Carl Berg"));
    let reply = format!("{carl} agreed.");
    copy_text(&second, cx);
    first.update_in(cx, |view, window, cx| view.fill_reply(&reply, window, cx));
    settle(cx);
    let tab = tabs.read_with(cx, |tabs, _| tabs.tabs.active());
    new_project(&tabs, cx, tab);
    settle(cx);
    assert_eq!(boxed(&first, cx).1, "Carl Berg agreed.");
    second.update(cx, |view, cx| {
        let [carl, boris] = ["Carl Berg", "Boris Ivanov"]
            .map(|w| crate::names::called(view.pii.review(), &alias(view, w)).unwrap());
        view.merge_identities(carl, boris, cx);
    });
    cx.run_until_parked();
    assert_eq!(boxed(&first, cx), (reply, "Boris Ivanov agreed.".into()));
}

/// A letter's box keeps the reply of the Project it left, which has no
/// open document now: a name forgotten on that Project's page restores no
/// more in the box (#2010), also while the saved reply can't be read again.
#[gpui::test]
fn a_box_whose_reply_cant_be_read_again_restores_no_forgotten_name(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let names = [("Clara Moss", Person)];
    let tab = open_applied(&tabs, cx, dir.path(), "a.md", "Clara Moss wrote.", &names);
    let project = new_project(&tabs, cx, tab);
    settle(cx);
    let view = active(&tabs, cx);
    copy_text(&view, cx);
    let reply = "PERSON_1 replied.";
    view.update_in(cx, |view, window, cx| view.fill_reply(reply, window, cx));
    settle(cx);
    new_project(&tabs, cx, tab);
    settle(cx);
    let view = active(&tabs, cx);
    assert_eq!(boxed(&view, cx).1, "Clara Moss replied.");
    let id = (view.read_with(cx, |view, _| view.reply.saved_id())).expect("the box saved");
    let file = dir.path().join("vault/replies").join(format!("{id}.enc"));
    assert!(file.exists());
    std::fs::write(file, b"damaged").unwrap();
    tabs.update_in(cx, |tabs, window, cx| {
        let names = tabs.project_names(&project).unwrap();
        let clara = crate::names::Names::alias_holder(&*names, "PERSON_1").unwrap();
        tabs.confirm_forget_project_name(&project, &clara, "PERSON_1", window, cx)
    });
    cx.simulate_prompt_answer("Forget Identity");
    cx.run_until_parked();
    assert_eq!(boxed(&view, cx), (reply.into(), reply.into()));
}

/// A forgotten name's token stays as written, unrecognized, while the
/// others restore.
#[gpui::test]
fn a_forgotten_names_token_stays_as_written(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let names = [("Boris Ivanov", Person)];
    let (tabs, cx, first, _, project) = two_members(cx, dir.path(), ("Boris Ivanov paid.", &names));
    copy_text(&first, cx);
    first.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_2 paid PERSON_1.", window, cx)
    });
    settle(cx);
    tabs.update(cx, |tabs, cx| {
        let names = tabs.project_names(&project).unwrap();
        let boris = crate::names::Names::alias_holder(&*names, "PERSON_2").unwrap();
        crate::names::Names::forget(&*names, &boris).unwrap();
        tabs.project_names_changed(&project, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        boxed(&first, cx),
        (
            "PERSON_2 paid PERSON_1.".into(),
            "PERSON_2 paid Anna Petrova.".into()
        )
    );
}

/// Anna's document, Unfiled, and Boris's Project, where PERSON_1 is
/// Boris and Anna another name, so a move gives hers a new alias; each
/// copied where it is, then the box filled with "PERSON_1 replied." and
/// saved.
fn anna_reply_and_boris_project(
    cx: &mut VisualTestContext,
    tabs: &Entity<Workspace>,
    dir: &std::path::Path,
    fill_first: bool,
) -> (u64, String, Entity<DocumentView>) {
    let other = open_applied(
        tabs,
        cx,
        dir,
        "b.md",
        "Boris Ivanov signed for Anna Petrova.",
        &[("Boris Ivanov", Person), ("Anna Petrova", Person)],
    );
    let project = new_project(tabs, cx, other);
    rename(tabs, cx, other, "PERSON_1", "CLIENT");
    // Copied there, where Boris is CLIENT.
    copy_text(&cx_view(tabs, cx, other), cx);
    let tab = open_applied(
        tabs,
        cx,
        dir,
        "a.md",
        "Anna Petrova wrote.",
        &[("Anna Petrova", Person)],
    );
    rename(tabs, cx, tab, "PERSON_3", "CLIENT");
    settle(cx);
    let view = active(tabs, cx);
    // Copied Unfiled, where Anna is CLIENT.
    copy_text(&view, cx);
    if fill_first {
        view.update_in(cx, |view, window, cx| {
            view.fill_reply("CLIENT replied.", window, cx)
        });
        settle(cx);
    }
    (tab, project, view)
}

/// A reply saved, then its document moved into a Project where its alias
/// is someone else's: it keeps the name its tokens bind, in the box, Copy
/// reply and the Reply page alike (names-replies.md, Restoring; #1527
/// Decision 59; Codex on #1731, P1 3). An edit keeps the binding of a
/// token it leaves alone, as its save does (#1955 correction 3).
#[gpui::test]
fn a_reply_saved_before_a_move_keeps_its_name(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let (tab, project, view) = anna_reply_and_boris_project(cx, &tabs, dir.path(), true);
    let anna = (
        "CLIENT replied.".to_string(),
        "Anna Petrova replied.".to_string(),
    );
    assert_eq!(boxed(&view, cx), anna);
    let id = (view.read_with(cx, |view, _| view.reply.saved_id())).expect("the box saved");
    move_tab(&tabs, cx, tab, Some(&project));
    settle(cx);
    let view = active(&tabs, cx);
    assert_eq!(boxed(&view, cx), anna, "the box");
    view.update(cx, |view, cx| view.copy_reply(cx));
    let copied = cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap());
    assert_eq!(copied, anna.1, "Copy reply");
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    cx.run_until_parked();
    assert_eq!(page_text(&tabs, cx), anna.1, "the Reply page");
    // An edit typed in the box, before and after its save: its token is
    // left alone, so it keeps Anna.
    view.update(cx, |view, cx| {
        let editor = view.reply_box().cloned().expect("the box");
        let at = "CLIENT replied".len();
        editor.update(cx, |editor, cx| editor.replace_range(at..at, " again", cx));
    });
    cx.run_until_parked();
    let again = "Anna Petrova replied again.";
    assert_eq!(boxed(&view, cx).1, again, "the edit, pending");
    settle(cx);
    assert_eq!(boxed(&view, cx).1, again, "the edit, saved");
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    cx.run_until_parked();
    assert_eq!(page_text(&tabs, cx), again, "the edit's page");
}

/// A box filled after its document moved into a Project where its alias
/// is someone else's restores no one for it: the letter's copy carried it
/// for Anna, the Project's member's for Boris, and they disagree (#1955
/// decision 9; #1781, replacing #1527 Decision 57).
#[gpui::test]
fn a_reply_filled_after_a_move_restores_no_one_for_a_colliding_alias(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let (tab, project, _) = anna_reply_and_boris_project(cx, &tabs, dir.path(), false);
    move_tab(&tabs, cx, tab, Some(&project));
    settle(cx);
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("CLIENT replied.", window, cx)
    });
    let nobody = ("CLIENT replied.".to_string(), "CLIENT replied.".to_string());
    assert_eq!(boxed(&view, cx), nobody, "pending");
    settle(cx);
    assert_eq!(boxed(&view, cx), nobody, "saved");
    let id = (view.read_with(cx, |view, _| view.reply.saved_id())).expect("the box saved");
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    cx.run_until_parked();
    assert_eq!(page_text(&tabs, cx), nobody.1, "the Reply page");
}

/// A reply pasted in a member's box, in its Project, names no one by an
/// alias only another member uses there. Its Project deleted with Move to
/// Unfiled, the box is emptied, as the Project's replies are deleted: its
/// draft is never read against the member's own table, where the delete
/// gave that alias to Anna, nor saved there (#1892).
#[gpui::test]
fn a_project_delete_never_reads_a_members_box_against_its_new_table(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let (tab, project, _) = anna_reply_and_boris_project(cx, &tabs, dir.path(), false);
    move_tab(&tabs, cx, tab, Some(&project));
    settle(cx);
    // In the Project, Boris (of the other member) holds the alias Anna's
    // document does not use; the box restores no one for it.
    let view = active(&tabs, cx);
    let anna = cx.update(|_, cx| view.read(cx).editor.read(cx).text().to_string());
    let boris = if anna.starts_with("PERSON_1") {
        "PERSON_2"
    } else {
        "PERSON_1"
    };
    let pasted = format!("{boris} replied.");
    view.update_in(cx, |view, window, cx| view.fill_reply(&pasted, window, cx));
    tabs.update_in(cx, |tabs, window, cx| {
        let members = tabs.project_members(&project);
        let unfiled = mdoc_vault::ProjectDocuments::MoveToUnfiled;
        tabs.forget_project(&project, unfiled, members, window, cx);
    });
    settle(cx);
    let view = active(&tabs, cx);
    let held = view.read_with(cx, |view, _| {
        (view.reply.text().to_owned(), view.reply.saved_id())
    });
    assert_eq!(held, (String::new(), None), "the box is empty");
    assert_eq!(boxed(&view, cx), (String::new(), String::new()));
    let vault = vault(&tabs, cx);
    for reply in vault.replies() {
        let restored = vault.restore_reply(&reply.id).unwrap().text;
        assert!(!restored.contains("Anna"), "{restored:?}");
    }
}

/// The box's reply saved in one Project, its document moved on to
/// another with the box unedited, and that one deleted with Move to
/// Unfiled: the reply is the first Project's, not the document's own, so
/// the box is emptied all the same; an edit would read it in Unfiled
/// (Codex on #1909, P1).
#[gpui::test]
fn a_project_delete_empties_a_box_holding_an_earlier_projects_reply(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let (tab, first, _) = anna_reply_and_boris_project(cx, &tabs, dir.path(), false);
    move_tab(&tabs, cx, tab, Some(&first));
    settle(cx);
    let view = active(&tabs, cx);
    let anna = cx.update(|_, cx| view.read(cx).editor.read(cx).text().to_string());
    let boris = if anna.starts_with("PERSON_1") {
        "PERSON_2"
    } else {
        "PERSON_1"
    };
    let pasted = format!("{boris} replied.");
    view.update_in(cx, |view, window, cx| view.fill_reply(&pasted, window, cx));
    settle(cx);
    let id = (view.read_with(cx, |view, _| view.reply.saved_id())).expect("the box saved");
    let owner = vault(&tabs, cx).reply(&id).unwrap().owner;
    assert_eq!(owner, mdoc_vault::ReplyOwner::Project(first.clone()));
    let second = new_project(&tabs, cx, tab);
    settle(cx);
    tabs.update_in(cx, |tabs, window, cx| {
        let members = tabs.project_members(&second);
        let unfiled = mdoc_vault::ProjectDocuments::MoveToUnfiled;
        tabs.forget_project(&second, unfiled, members, window, cx);
    });
    settle(cx);
    let view = active(&tabs, cx);
    let held = view.read_with(cx, |view, _| {
        (view.reply.text().to_owned(), view.reply.saved_id())
    });
    assert_eq!(held, (String::new(), None), "the box is empty");
    let vault = vault(&tabs, cx);
    assert!(
        vault.reply(&id).is_ok(),
        "the first Project keeps its reply"
    );
    for reply in vault.replies() {
        let restored = vault.restore_reply(&reply.id).unwrap().text;
        assert!(!restored.contains("Anna"), "{restored:?}");
    }
}

/// A Project delete that fails only once its record and replies went,
/// removing its table of names: its members' boxes empty as on success,
/// never saving a draft in Unfiled (Codex on #1909, P2).
#[gpui::test]
fn a_project_delete_failing_after_it_went_empties_the_boxes(cx: &mut TestAppContext) {
    use std::sync::{Arc, Mutex};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    // Armed with a Project's id, the Vault fails removing its table once
    // its record is gone.
    let armed: Arc<Mutex<Option<String>>> = Arc::default();
    let hook: mdoc_vault::FaultHook = {
        let (armed, root) = (armed.clone(), root.clone());
        Arc::new(move |step| {
            let target = armed.lock().unwrap().clone();
            let gone = |id: &str| !root.join("projects").join(format!("{id}.enc")).exists();
            if step.kind == mdoc_vault::ObjectKind::Names
                && step.stage == mdoc_vault::Stage::BeforeRename
                && target.as_deref() == Some(step.id)
                && gone(step.id)
            {
                mdoc_vault::Fault::Crash
            } else {
                mdoc_vault::Fault::Continue
            }
        })
    };
    let (tabs, cx) = boot_home_with(cx, Session::default(), move |tabs, _, _| {
        tabs.use_vault(mdoc_vault::Vault::open_with_hook(root, &[3; 32], hook).unwrap())
    });
    cx.simulate_resize(size(px(1400.), px(850.)));
    let tab = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova wrote.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, tab);
    settle(cx);
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_1 replied.", window, cx)
    });
    settle(cx);
    assert!(
        view.read_with(cx, |view, _| view.reply.saved_id())
            .is_some()
    );
    *armed.lock().unwrap() = Some(project.clone());
    tabs.update_in(cx, |tabs, window, cx| {
        let members = tabs.project_members(&project);
        let unfiled = mdoc_vault::ProjectDocuments::MoveToUnfiled;
        tabs.forget_project(&project, unfiled, members, window, cx);
    });
    settle(cx);
    let vault = vault(&tabs, cx);
    assert!(
        matches!(
            vault.project(&project),
            Err(mdoc_vault::VaultError::NotFound { .. })
        ),
        "the delete went through"
    );
    assert!(vault.replies().is_empty(), "its replies went with it");
    let view = active(&tabs, cx);
    let held = view.read_with(cx, |view, _| {
        (view.reply.text().to_owned(), view.reply.saved_id())
    });
    assert_eq!(held, (String::new(), None), "the box is empty");
}

/// A reply saved in Unfiled, then its document moved into a Project whose
/// user forgot its name meanwhile: the window asks, Cancel leaves the
/// document where it is, Move takes it there, where the box and the Reply
/// page restore no one; moved back, both restore again.
#[gpui::test]
fn a_move_where_a_name_was_forgotten_asks_and_a_move_back_restores_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let tab = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova wrote.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, tab);
    move_tab(&tabs, cx, tab, None);
    settle(cx);
    let view = active(&tabs, cx);
    copy_text(&view, cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_1 replied.", window, cx)
    });
    settle(cx);
    let read = |restored: &str| ("PERSON_1 replied.".to_string(), restored.to_string());
    let anna = read("Anna Petrova replied.");
    assert_eq!(boxed(&view, cx), anna);
    let id = (view.read_with(cx, |view, _| view.reply.saved_id())).expect("the box saved");
    let name = tabs.update(cx, |tabs, cx| {
        let names = tabs.project_names(&project).unwrap();
        let anna = crate::names::Names::alias_holder(&*names, "PERSON_1").unwrap();
        crate::names::Names::forget(&*names, &anna).unwrap();
        tabs.project_names_changed(&project, cx);
        tabs.projects.project(&project).unwrap().name.clone()
    });
    for answer in ["Cancel", "Move"] {
        move_tab(&tabs, cx, tab, Some(&project));
        let (question, detail) = cx.pending_prompt().expect("it asks");
        assert_eq!(question, format!("You forgot Anna Petrova in “{name}”."));
        assert!(detail.starts_with("If you move this document there, mdoc can't restore the name"));
        cx.simulate_prompt_answer(answer);
        settle(cx);
        let there = (answer == "Move").then(|| project.clone());
        assert_eq!(project_of_tab(&tabs, cx, tab), there);
    }
    let view = active(&tabs, cx);
    assert_eq!(boxed(&view, cx), read("PERSON_1 replied."), "the box there");
    move_tab(&tabs, cx, tab, None);
    settle(cx);
    let view = active(&tabs, cx);
    assert_eq!(boxed(&view, cx), anna, "the box");
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    cx.run_until_parked();
    assert_eq!(page_text(&tabs, cx), anna.1, "the Reply page");
    // Its reply deleted, the box keeps the text until the move is made.
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.delete_saved_reply(&id, window, cx);
        tabs.activate(tab, window, cx);
    });
    settle(cx);
    for (answer, text) in [("Cancel", anna), ("Move", (String::new(), String::new()))] {
        move_tab(&tabs, cx, tab, Some(&project));
        cx.simulate_prompt_answer(answer);
        settle(cx);
        let view = active(&tabs, cx);
        assert_eq!(boxed(&view, cx), text, "{answer}, its reply deleted");
    }
}

/// Two people of the same words, both forgotten where their document goes:
/// the question has the words once.
#[gpui::test]
fn a_move_asks_about_the_same_words_once(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    let text = "Anna Petrova wrote. Anna Petrova left.";
    let path = dir.path().join("a.md");
    std::fs::write(&path, text).unwrap();
    tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
    cx.run_until_parked();
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let project = new_project(&tabs, cx, tab);
    settle(cx);
    let view = active(&tabs, cx);
    let last = text.rfind("Anna").unwrap();
    let finds = [0, last].map(|at| mdoc_pii::Detection {
        range: at..at + "Anna Petrova".len(),
        category: Person,
        score: 0.9,
        recognizer: mdoc_pii::Recognizer::Model,
    });
    view.update_in(cx, |view, window, cx| {
        view.scan_finding(finds.to_vec(), cx);
        view.split_mention(last..last + "Anna Petrova".len(), cx);
        view.apply_all_pii(&crate::review::PiiApplyAll, window, cx);
    });
    settle(cx);
    move_tab(&tabs, cx, tab, None);
    settle(cx);
    let name = tabs.update(cx, |tabs, cx| {
        let names = tabs.project_names(&project).unwrap();
        for alias in ["PERSON_1", "PERSON_2"] {
            let holder = crate::names::Names::alias_holder(&*names, alias).unwrap();
            crate::names::Names::forget(&*names, &holder).unwrap();
        }
        tabs.project_names_changed(&project, cx);
        tabs.projects.project(&project).unwrap().name.clone()
    });
    move_tab(&tabs, cx, tab, Some(&project));
    let (question, _) = cx.pending_prompt().expect("it asks");
    assert_eq!(question, format!("You forgot Anna Petrova in “{name}”."));
}

/// A reply its Project owns stays the Project's once its document left
/// it, and restores from the Project's table: the box, Copy reply and the
/// Reply page alike, whatever the document's own table makes of its
/// alias since. An edit makes a new reply where the document is, read
/// there with no binding of the old one's (Codex on #1738, P1).
#[gpui::test]
fn a_projects_reply_restores_from_its_project_after_its_document_left(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let tab = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova met Carl Berg.",
        &[("Anna Petrova", Person), ("Carl Berg", Person)],
    );
    let project = new_project(&tabs, cx, tab);
    settle(cx);
    let view = active(&tabs, cx);
    copy_text(&view, cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_1 replied.", window, cx)
    });
    settle(cx);
    let id = (view.read_with(cx, |view, _| view.reply.saved_id())).expect("the box saved");
    let owner = vault(&tabs, cx).reply(&id).unwrap().owner;
    assert_eq!(owner, mdoc_vault::ReplyOwner::Project(project.clone()));
    move_tab(&tabs, cx, tab, None);
    settle(cx);
    let view = active(&tabs, cx);
    view.update(cx, |view, cx| {
        let review = view.pii.review();
        let anna = crate::names::called(review, "PERSON_1").unwrap();
        let carl = crate::names::called(review, "PERSON_2").unwrap();
        view.merge_identities(anna, carl, cx);
    });
    settle(cx);
    let anna = (
        "PERSON_1 replied.".to_string(),
        "Anna Petrova replied.".to_string(),
    );
    assert_eq!(boxed(&view, cx), anna, "the box");
    view.update(cx, |view, cx| view.copy_reply(cx));
    let copied = cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap());
    assert_eq!(copied, anna.1, "Copy reply");
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    cx.run_until_parked();
    assert_eq!(page_text(&tabs, cx), anna.1, "the Reply page");

    copy_text(&view, cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_1 replied again.", window, cx)
    });
    let carl = "Carl Berg replied again.";
    assert_eq!(boxed(&view, cx).1, carl, "the edit, pending");
    settle(cx);
    assert_eq!(boxed(&view, cx).1, carl, "the edit, saved");
    let new = (view.read_with(cx, |view, _| view.reply.saved_id())).expect("the edit saved");
    assert_ne!(new, id, "a new reply");
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&new, window, cx));
    cx.run_until_parked();
    assert_eq!(page_text(&tabs, cx), carl, "the new reply's page");
}

/// A Project deleted with its documents moved to Unfiled deletes the
/// replies it owns and empties its members' boxes (#1892): the box holds
/// no text and no reply, and its next paste saves a new one (Codex on
/// #1738, P2).
#[gpui::test]
fn a_box_whose_project_was_deleted_saves_a_new_reply(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let tab = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova wrote.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, tab);
    settle(cx);
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_1 replied.", window, cx)
    });
    settle(cx);
    let id = (view.read_with(cx, |view, _| view.reply.saved_id())).expect("the box saved");
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.delete_project(project.clone(), window, cx)
    });
    cx.simulate_prompt_answer("Move to Unfiled");
    cx.run_until_parked();
    settle(cx);
    assert!(vault(&tabs, cx).reply(&id).is_err(), "deleted with it");
    let view = active(&tabs, cx);
    let held = view.read_with(cx, |view, _| {
        (view.reply.text().to_owned(), view.reply.saved_id())
    });
    assert_eq!(held, (String::new(), None));
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_1 replied again.", window, cx)
    });
    settle(cx);
    let new = (view.read_with(cx, |view, _| view.reply.saved_id())).expect("the edit saved");
    assert_ne!(new, id);
    let saved = vault(&tabs, cx).reply(&new).unwrap();
    assert_eq!(saved.markdown, "PERSON_1 replied again.");
}

/// Who is on an alias of a box whose reply was deleted, its text kept,
/// saves the box anew and offers the names (Codex on #1813, P2).
#[gpui::test]
fn who_is_in_a_box_whose_reply_was_deleted_opens_its_menu(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let tab = open_applied(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova wrote.",
        &[("Anna Petrova", Person)],
    );
    new_project(&tabs, cx, tab);
    settle(cx);
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_9 replied.", window, cx)
    });
    settle(cx);
    let id = (view.read_with(cx, |view, _| view.reply.saved_id())).expect("the box saved");
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.delete_saved_reply(&id, window, cx)
    });
    cx.run_until_parked();
    assert!(vault(&tabs, cx).replies().is_empty(), "deleted");

    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.queue_box_alias_menu(tab, "PERSON_9".into(), gpui::Point::default(), window, cx)
    });
    cx.run_until_parked();

    let replies = vault(&tabs, cx).replies();
    assert_eq!(replies.len(), 1, "saved anew");
    assert!(
        cx.update(|_, cx| tabs.read(cx).reply_menu.is_some()),
        "the menu"
    );
}

/// The box cleared after a save during a merge, then the merge undone (an
/// unmerge, Decision 39). Within one reply an alias names one name
/// (Decision 76): the saved reply holds the merged alias twice, so its page
/// restores that alias's holder for both tokens.
#[gpui::test]
fn a_cleared_box_reply_restores_its_alias_holder_twice_after_an_unmerge(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    open_applied(
        &tabs,
        cx,
        dir.path(),
        "loan.md",
        "Anna Petrova lent to Boris Ivanov.",
        &[("Anna Petrova", Person), ("Boris Ivanov", Person)],
    );
    let view = active(&tabs, cx);
    copy_text(&view, cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_1 owes PERSON_2.", window, cx)
    });
    settle(cx);
    view.update(cx, |view, cx| {
        let review = view.pii.review();
        let anna = crate::names::called(review, "PERSON_1").unwrap();
        let boris = crate::names::called(review, "PERSON_2").unwrap();
        view.merge_identities(anna, boris, cx);
    });
    settle(cx);
    // Written while they were one: one alias for both.
    copy_text(&view, cx);
    view.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_2 owes PERSON_2. Today.", window, cx)
    });
    settle(cx);
    let id = (view.read_with(cx, |view, _| view.reply.saved_id())).expect("the box saved");
    copy_text(&view, cx);
    view.update_in(cx, |view, window, cx| view.fill_reply("", window, cx));
    settle(cx);
    view.update_in(cx, |view, window, cx| {
        view.editor
            .update(cx, |editor, cx| editor.undo(&mdoc_editor::Undo, window, cx))
    });
    settle(cx);
    let page_id = id.clone();
    let saved = vault(&tabs, cx).reply(&page_id).unwrap();
    assert_eq!(saved.markdown, "PERSON_2 owes PERSON_2. Today.");
    let [one, other] = [0, 1].map(|at| saved.tokens[at].name.clone().unwrap());
    assert_eq!(one, other, "one alias names one name");
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&id, window, cx));
    cx.run_until_parked();
    assert_eq!(
        page_text(&tabs, cx),
        "Boris Ivanov owes Boris Ivanov. Today.",
        "the alias's holder, for both tokens"
    );
}

/// A merged name's token restores the primary wording of the group it
/// shows in, not its own, and the box keeps the alias it was written in.
#[gpui::test]
fn a_merged_members_token_restores_its_groups_primary_wording(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let names = [("A. Petrova", Person)];
    let (tabs, cx, _, second, project) = two_members(cx, dir.path(), ("A. Petrova paid.", &names));
    copy_text(&second, cx);
    second.update_in(cx, |view, window, cx| {
        view.fill_reply("PERSON_2 paid.", window, cx)
    });
    settle(cx);
    assert_eq!(
        boxed(&second, cx),
        ("PERSON_2 paid.".into(), "A. Petrova paid.".into())
    );
    tabs.update(cx, |tabs, cx| {
        let names = tabs.project_names(&project).unwrap();
        let id = |alias: &str| crate::names::Names::alias_holder(&*names, alias).unwrap();
        crate::names::Names::merge(&*names, &id("PERSON_2"), &id("PERSON_1")).unwrap();
        tabs.project_names_changed(&project, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        boxed(&second, cx),
        ("PERSON_2 paid.".into(), "Anna Petrova paid.".into())
    );
}

/// A letter holds a reply of the Project it left, about someone its own
/// place gives another person's alias to. The reply deleted, with that
/// Project, by itself or before the move, the box names nobody else: it is
/// empty.
#[gpui::test]
fn a_box_whose_reply_is_gone_never_names_someone_else(cx: &mut TestAppContext) {
    for gone in ["with its Project", "there", "before the move"] {
        let dir = tempfile::tempdir().unwrap();
        let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
        cx.simulate_resize(size(px(1400.), px(850.)));
        let open = |cx: &mut VisualTestContext, file: &str, text: &str, names: &[&str]| {
            let names: Vec<_> = names.iter().map(|name| (*name, Person)).collect();
            open_applied(&tabs, cx, dir.path(), file, text, &names)
        };
        let lease = open(cx, "lease.md", "Anna Petrova signed.", &["Anna Petrova"]);
        let left = new_project(&tabs, cx, lease);
        let receipt = open(cx, "receipt.md", "Boris Ivanov paid.", &["Boris Ivanov"]);
        move_tab(&tabs, cx, receipt, Some(&left));
        settle(cx);
        let people = ["Clara Moss", "Dmitry Orlov"];
        let memo = open(cx, "memo.md", "Clara Moss met Dmitry Orlov.", &people);
        let joined = new_project(&tabs, cx, memo);
        settle(cx);
        // The receipt, which uses PERSON_2, was copied.
        copy_text(&cx_view(&tabs, cx, receipt), cx);
        tabs.update_in(cx, |tabs, window, cx| tabs.activate(lease, window, cx));
        let view = active(&tabs, cx);
        view.update_in(cx, |view, window, cx| {
            view.fill_reply("PERSON_2 agreed.", window, cx);
        });
        settle(cx);
        if gone == "before the move" {
            let reply = view.read_with(cx, |view, _| view.reply.saved_id()).unwrap();
            tabs.update_in(cx, |tabs, window, cx| {
                tabs.delete_saved_reply(&reply, window, cx)
            });
            settle(cx);
        }
        move_tab(&tabs, cx, lease, Some(&joined));
        settle(cx);
        let restored = |cx: &mut VisualTestContext| {
            let view = cx.update(|_, cx| tabs.read(cx).tab_view(lease).unwrap());
            view.update(cx, |view, _| {
                view.refresh_reply();
                let saved = view.reply.saved_id();
                (view.reply.restored().text.clone(), saved)
            })
        };
        let (text, reply) = restored(cx);
        if let Some(reply) = reply {
            assert_eq!(text, "Boris Ivanov agreed.");
            tabs.update_in(cx, |tabs, window, cx| {
                if gone == "there" {
                    return tabs.delete_saved_reply(&reply, window, cx);
                }
                let members = tabs.project_members(&left);
                let unfiled = mdoc_vault::ProjectDocuments::MoveToUnfiled;
                tabs.forget_project(&left, unfiled, members, window, cx);
            });
            settle(cx);
        }
        assert_eq!(restored(cx).0, "", "{gone}");
    }
}

/// New alias on one mention, its name forgotten, and the letter opened
/// again names it anew, once: what the user then decides about it stays at
/// every open, and the names list gains no row.
#[gpui::test]
fn a_name_given_at_an_open_is_kept_with_what_is_decided_about_it(cx: &mut TestAppContext) {
    use mdoc_pii::names::Names as _;
    for merge in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
        let path = dir.path().join("letter.md");
        let text = "Anna Petrova met Boris Ivanov. Anna Petrova left.";
        std::fs::write(&path, text).unwrap();
        tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
        cx.run_until_parked();
        let (tab, id) = cx.update(|_, cx| {
            let tabs = tabs.read(cx);
            let tab = tabs.tabs.active();
            (tab, tabs.tab_document(tab, cx).unwrap())
        });
        let project = new_project(&tabs, cx, tab);
        settle(cx);
        let view = active(&tabs, cx);
        let last = text.rfind("Anna").unwrap();
        view.update(cx, |view, cx| {
            let find = |at: usize, name: &str| mdoc_pii::Detection {
                range: at..at + name.len(),
                category: Person,
                score: 0.9,
                recognizer: mdoc_pii::Recognizer::Model,
            };
            let boris = text.find("Boris").unwrap();
            let finds = [
                (0, "Anna Petrova"),
                (boris, "Boris Ivanov"),
                (last, "Anna Petrova"),
            ];
            let finds = finds.map(|(at, name)| find(at, name)).to_vec();
            view.scan_finding(finds, cx);
        });
        settle(cx);
        view.update(cx, |view, cx| view.split_mention(last..last + 12, cx));
        settle(cx);
        let aliases = |view: &Entity<DocumentView>, cx: &mut VisualTestContext| {
            view.read_with(cx, |view, _| {
                let review = view.pii.review();
                (review.candidates().iter())
                    .map(|mention| {
                        let name = review.occurrence_identity(mention.variant, &mention.range);
                        review.identity(name.unwrap()).unwrap().alias.clone()
                    })
                    .collect::<Vec<_>>()
            })
        };
        let names = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| tabs.read(cx).project_names(&project))
                .unwrap()
        };
        let split = aliases(&view, cx).pop().unwrap();
        let name = names(cx).alias_holder(&split).unwrap();
        tabs.update(cx, |tabs, cx| {
            tabs.forget_project_group(&project, &name, cx)
        });
        settle(cx);
        let reopen = |cx: &mut VisualTestContext| {
            let open = |cx: &mut VisualTestContext| {
                tabs.update_in(cx, |tabs, window, cx| {
                    tabs.open_vault_document(id.clone(), window, cx);
                });
                settle(cx);
                cx.update(|_, cx| tabs.read(cx).tabs.active())
            };
            let tab = open(cx);
            tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
            settle(cx);
            open(cx);
            active(&tabs, cx)
        };
        let view = reopen(cx);
        let (given, held) = (aliases(&view, cx), names(cx).names().len());
        let view = reopen(cx);
        assert_eq!(aliases(&view, cx), given);
        view.update(cx, |view, cx| {
            let review = view.pii.review();
            let own = |at: &mdoc_pii::Candidate| {
                review.occurrence_identity(at.variant, &at.range).unwrap()
            };
            let (boris, anna) = (own(&review.candidates()[1]), own(&review.candidates()[2]));
            match merge {
                true => view.merge_identities(anna, boris, cx),
                false => view.rename_identity(anna, "WITNESS", cx).unwrap(),
            }
        });
        settle(cx);
        let decided = aliases(&view, cx);
        assert_eq!(decided[2], if merge { "PERSON_2" } else { "WITNESS" });
        for _ in 0..2 {
            let view = reopen(cx);
            assert_eq!(aliases(&view, cx), decided);
        }
        assert_eq!(names(cx).names().len(), held);
    }
}

/// #1955 decision 10: Paste AI Reply in a member copied for AI restores no
/// one for an alias only a member never copied uses, never by its holder;
/// Who is on the Reply page names it there.
#[gpui::test]
fn a_pasted_alias_no_exit_carried_restores_no_one_until_who_is(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let first = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Anna Petrova signed.",
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, first);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let second = open_applied(
        &tabs,
        cx,
        dir.path(),
        "receipt.md",
        "Boris Ivanov paid.",
        &[("Boris Ivanov", Person)],
    );
    move_tab(&tabs, cx, second, Some(&project));
    settle(cx);
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(first, window, cx));
    cx.run_until_parked();
    let view = active(&tabs, cx);
    copy_text(&view, cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
        "PERSON_1 was paid by PERSON_2.".into(),
    ));
    view.update_in(cx, |view, window, cx| {
        view.paste_ai_response(&PasteAiResponse, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(page_text(&tabs, cx), "Anna Petrova was paid by PERSON_2.");

    let id = id_again(&tabs, cx);
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_alias_menu(id, "PERSON_2".into(), gpui::Point::default(), window, cx)
    });
    cx.run_until_parked();
    assert!(
        cx.update(|_, cx| tabs.read(cx).reply_menu.is_some()),
        "the menu"
    );
    // Boris chosen from it, as the menu offers him.
    let choices = vault(&tabs, cx).reply_choices(&id_again(&tabs, cx), "PERSON_2");
    let boris = (choices.unwrap().into_iter())
        .find(|choice| choice.wording == "Boris Ivanov")
        .unwrap()
        .name;
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.choose_alias_name(boris, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(
        page_text(&tabs, cx),
        "Anna Petrova was paid by Boris Ivanov."
    );
}

/// The id of the reply the Reply page shows.
fn id_again(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| tabs.read(cx).reply_page.as_ref().unwrap().id().to_string())
}

/// Review of #2014, finding 7: a hand copy's record reads its aliases as
/// the tab showed them when it was copied. A move that lands before the
/// record is written, into a Project where its alias is another person's,
/// never makes the record name that one.
#[gpui::test]
fn a_hand_copy_records_its_aliases_as_they_were_copied(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    let receipt = open_applied(
        &tabs,
        cx,
        dir.path(),
        "receipt.md",
        "Boris Ivanov paid.",
        &[("Boris Ivanov", Person)],
    );
    let project = new_project(&tabs, cx, receipt);
    rename(&tabs, cx, receipt, "PERSON_1", "CLIENT");
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    let lease = open_applied(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        "Anna Petrova signed.",
        &[("Anna Petrova", Person)],
    );
    rename(&tabs, cx, lease, "PERSON_2", "CLIENT");
    settle(cx);
    let view = active(&tabs, cx);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(lease, cx).unwrap());
    let vault = vault(&tabs, cx);
    let own = mdoc_vault::Owner::Document(document.as_str().to_string());
    let anna = vault.names(&own).unwrap().table().views()[0].id.clone();
    // Copied; the move into the Brief, where CLIENT is Boris, is asked
    // before its record is written.
    view.update_in(cx, |view, window, cx| {
        view.copy_markdown(&crate::document::CopyMarkdown, window, cx)
    });
    move_tab(&tabs, cx, lease, Some(&project));
    settle(cx);
    let records = vault.records(document.as_str()).unwrap();
    let client: Vec<_> = (records.iter().flat_map(|r| &r.aliases))
        .filter(|handed| handed.alias == "CLIENT")
        .map(|handed| handed.name.clone())
        .collect();
    assert_eq!(client, [Some(anna)]);
}

/// Reader AA on #2027, AA3: Boris's alias, cut and pasted back in a document
/// not saved yet, still means him there. A reply to the copies made on both
/// sides of it reads him once the document is saved.
#[gpui::test]
fn an_alias_cut_and_pasted_before_the_first_save_still_names_its_person(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    tabs.update_in(cx, |tabs, window, cx| tabs.new_tab(window, cx));
    cx.run_until_parked();
    let view = active(&tabs, cx);
    let text = "Boris Ivanov paid. We agreed.";
    let set = |cx: &mut VisualTestContext, range: std::ops::Range<usize>, with: &str| {
        view.update(cx, |view, cx| {
            (view.editor).update(cx, |editor, cx| editor.replace_range(range, with, cx))
        });
        cx.run_until_parked();
    };
    set(cx, 0..0, text);
    view.update_in(cx, |view, window, cx| {
        view.pii.set_reviewing(true);
        (view.pii).add_scan(mdoc_store::settings::PiiConfig::default());
        let review = view.pii.review_mut();
        (review.add_manual(text, 0..12, mdoc_pii::Category::Person)).unwrap();
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    cx.run_until_parked();
    copy_text(&view, cx);
    let cut = "PERSON_1 paid. ";
    set(cx, 0..cut.len(), "");
    let end = "We agreed.".len();
    set(cx, end..end, " PERSON_1 paid.");
    copy_text(&view, cx);
    let vault = vault(&tabs, cx);
    assert!(vault.documents().is_empty(), "not saved yet");
    settle(cx);
    let id = vault.documents()[0].id.clone();
    let from = mdoc_vault::SharedFrom::Document(id);
    let (read, _) = vault.restore_text(&from, "PERSON_1 came.").unwrap();
    assert_eq!(read.text, "Boris Ivanov came.");
}
