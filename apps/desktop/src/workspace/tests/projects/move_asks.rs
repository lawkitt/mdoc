//! What the app's own dialog asks, one question at a time, and a name
//! forgotten while the document that proposes it is closed.
use super::*;
use mdoc_pii::Category::Person;

fn settle(cx: &mut VisualTestContext) {
    for _ in 0..4 {
        wait(cx, 800);
    }
}

/// Every name of `project`, forgotten in its names list.
fn forget_all(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, project: &str) {
    for row in project_rows(tabs, cx, project) {
        tabs.update(cx, |tabs, cx| {
            tabs.forget_project_group(project, &row.id, cx)
        });
        settle(cx);
    }
}

/// Two moves that ask, and a question of another kind raised over them:
/// each is asked, one after the other, and none reads as Cancel unseen.
#[gpui::test]
fn every_question_of_the_apps_dialog_is_asked_in_turn(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let anna = [("Anna Petrova", Person)];
    let a = open_applied(&tabs, cx, dir.path(), "a.md", "Anna Petrova wrote.", &anna);
    let project = new_project(&tabs, cx, a);
    settle(cx);
    let b = open_applied(&tabs, cx, dir.path(), "b.md", "Anna Petrova paid.", &anna);
    for (tab, to) in [(b, Some(project.as_str())), (a, None), (b, None)] {
        move_tab(&tabs, cx, tab, to);
        settle(cx);
    }
    forget_all(&tabs, cx, &project);
    tabs.update(cx, |tabs, cx| tabs.install_prompts(cx));
    tabs.update_in(cx, |tabs, window, cx| {
        let [a, b] = [a, b].map(|tab| tabs.tab_document(tab, cx).unwrap());
        tabs.move_document(a, Some(project.clone()), window, cx);
        tabs.move_document(b, Some(project.clone()), window, cx);
    });
    settle(cx);
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.delete_project(project.clone(), window, cx)
    });
    settle(cx);
    let mut asked = Vec::new();
    while cx.update(|window, _| window.has_active_prompt()) {
        draw(cx);
        let moves = cx.debug_bounds("confirm-Move");
        let answer = moves.or_else(|| cx.debug_bounds("confirm-Cancel")).unwrap();
        asked.push(moves.is_some());
        cx.simulate_click(answer.center(), gpui::Modifiers::default());
        settle(cx);
        assert!(asked.len() < 5);
    }
    asked.sort();
    assert_eq!(asked, [false, true, true]);
    for tab in [a, b] {
        assert_eq!(project_of_tab(&tabs, cx, tab).as_ref(), Some(&project));
    }
}

/// #1996: names a closed document only proposed, forgotten in the names
/// list: opened again it proposes them still, and it is not Ready.
#[gpui::test]
fn a_proposed_name_forgotten_while_closed_stays_proposed(cx: &mut TestAppContext) {
    const TEXT: &str = "Ann Ray and Cyd Fox came.";
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let tab = open_applied(&tabs, cx, dir.path(), "a.md", TEXT, &[]);
    let project = new_project(&tabs, cx, tab);
    settle(cx);
    let view = active(&tabs, cx);
    view.update_in(cx, |view, _, cx| {
        view.pii.set_reviewing(true);
        (view.pii).add_scan(mdoc_store::settings::PiiConfig::default());
        let found = [0..7, 12..19].map(|range| mdoc_pii::Detection {
            range,
            category: Person,
            score: 1.,
            recognizer: mdoc_pii::Recognizer::Model,
        });
        (view.pii.review_mut().ingest(TEXT, found.to_vec())).unwrap();
        view.review_changed(cx);
    });
    settle(cx);
    let id = document_of(&tabs, tab, cx);
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
    settle(cx);
    assert_eq!(project_rows(&tabs, cx, &project).len(), 2);
    forget_all(&tabs, cx, &project);
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(
            mdoc_store::document_id::VaultId::parse(&id).unwrap(),
            window,
            cx,
        )
    });
    settle(cx);
    let view = active(&tabs, cx);
    let proposed = view.read_with(cx, |view, _| view.pii.review().candidates().len());
    assert_eq!(proposed, 2);
    let end = TEXT.len();
    view.update(cx, |view, cx| {
        (view.editor).update(cx, |e, cx| e.replace_range(end..end, " Typed.", cx))
    });
    settle(cx);
    let vault = vault(&tabs, cx);
    assert!(vault.document(&id).unwrap().markdown.ends_with(" Typed."));
    assert_ne!(vault.readiness(&id).unwrap(), mdoc_vault::Readiness::Ready);
}
