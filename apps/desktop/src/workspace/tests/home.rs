//! Home: Pseudonymize clipboard leaves the clipboard with aliases and
//! the Vault as it was but for its exit records; a card acts on its own
//! document only.
use super::*;
use std::time::SystemTime;

/// What the Vault holds: its summaries, and every file under its root with
/// its length and modified time, but its exit records and `manifest.enc`, a
/// cache any write brings up to date once two seconds have passed.
#[derive(Debug, PartialEq)]
struct VaultState {
    documents: Vec<mdoc_vault::DocumentSummary>,
    projects: Vec<mdoc_vault::ProjectSummary>,
    replies: Vec<mdoc_vault::ReplySummary>,
    files: Vec<(PathBuf, u64, SystemTime)>,
}

/// An exit record's file: a document's own or its Project's.
fn is_records(path: &std::path::Path) -> bool {
    path.file_name().is_some_and(|name| name == "records.enc")
        || (path.parent()).is_some_and(|dir| dir.ends_with("records"))
}

/// How many exit record files the Vault holds.
fn records_files(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> usize {
    let root = vault(tabs, cx).root().to_path_buf();
    let in_dir = |dir: PathBuf| {
        (std::fs::read_dir(dir).into_iter().flatten().flatten())
            .filter(|entry| is_records(&entry.path()))
            .count()
    };
    let docs: usize = (std::fs::read_dir(root.join("docs"))
        .into_iter()
        .flatten()
        .flatten())
    .map(|entry| in_dir(entry.path()))
    .sum();
    docs + in_dir(root.join("records"))
}

fn vault_state(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> VaultState {
    fn walk(dir: &std::path::Path, files: &mut Vec<(PathBuf, u64, SystemTime)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let meta = entry.metadata().unwrap();
            if meta.is_dir() {
                walk(&entry.path(), files);
            } else if !is_records(&entry.path()) && entry.file_name() != "manifest.enc" {
                files.push((entry.path(), meta.len(), meta.modified().unwrap()));
            }
        }
    }
    let vault = vault(tabs, cx);
    let mut files = Vec::new();
    walk(vault.root(), &mut files);
    files.sort();
    VaultState {
        documents: vault.documents(),
        projects: vault.projects(),
        replies: vault.replies(),
        files,
    }
}

/// Let every autosave and the manifest's write finish.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        wait(cx, 1_000);
    }
    draw(cx);
}

#[gpui::test]
fn pseudonymize_clipboard_writes_only_its_exit_records(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    new_project(&tabs, cx, tab);
    tabs.update(cx, |tabs, cx| tabs.dismiss_toast(cx));
    settle(cx);
    let live = |tabs: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.update(|_, cx| tabs.read(cx).tabs.iter().count())
    };
    let before = vault_state(&tabs, cx);
    let views = live(&tabs, cx);
    let documents = before.documents.len();

    // From Home: the document's Project names replace the clipboard's.
    click_toolbar(cx, "sidebar-home");
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
        "Call Anna Petrova at Northwind Traders Ltd.".into(),
    ));
    cx.dispatch_action(PseudonymizeClipboard);
    settle(cx);
    cx.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("Call PERSON_1 at ORG_1.")
        );
    });
    assert_eq!(vault_state(&tabs, cx), before);
    // What left is recorded, in the document's file and its Project's.
    assert_eq!(records_files(&tabs, cx), 2);
    assert_eq!(live(&tabs, cx), views);

    // From the document, with names to replace and with none.
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
        "Anna Petrova agreed.".into(),
    ));
    cx.dispatch_action(PseudonymizeClipboard);
    settle(cx);
    cx.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("PERSON_1 agreed.")
        );
    });
    assert_eq!(vault_state(&tabs, cx), before);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("Nobody here.".into()));
    cx.dispatch_action(PseudonymizeClipboard);
    settle(cx);
    assert_eq!(vault_state(&tabs, cx), before);
    assert_eq!(live(&tabs, cx), views);
    assert_eq!(vault(&tabs, cx).documents().len(), documents);
}

#[gpui::test]
fn home_clipboard_actions_use_the_active_documents_mapping(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let source = active(&tabs, cx);
    click_toolbar(cx, "sidebar-home");
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("Call Anna Petrova.".into()));
    cx.dispatch_action(PseudonymizeClipboard);
    cx.update(|_, cx| {
        assert!(!tabs.read(cx).showing_home(cx));
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("Call PERSON_1.")
        );
        assert!(source.read(cx).clipboard_notice.text().is_some());
    });
    copy_text(&source, cx);
    click_toolbar(cx, "sidebar-home");
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
        "PERSON_1 owes ORG_1.".into(),
    ));
    click_toolbar(cx, "home-add");
    click_toolbar(cx, "home-restore");
    cx.update(|_, cx| {
        let w = tabs.read(cx);
        assert!(!w.showing_home(cx));
        let page = w.reply_page.as_ref().expect("the Reply page");
        assert_eq!(
            page.restored().text,
            "Anna Petrova owes Northwind Traders Ltd."
        );
    });
}

/// Review of #1145, round 2 (P2): a document saved Ready once, then left
/// with a proposal, still needs review on Home and its Project page after
/// a restart: its save counted the proposal.
#[gpui::test]
fn a_pending_proposal_needs_review_after_a_restart(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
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
    settle(cx);
    let id = cx.update(|_, cx| tabs.read(cx).tab_document(tab, cx).unwrap());
    let vault = vault(&tabs, cx);
    let stored = vault.document(id.as_str()).unwrap();
    assert!(stored.scanned, "saved Ready once");
    // A new proposal, left as it is, and saved.
    let view = active(&tabs, cx);
    view.update(cx, |view, cx| {
        let shown = view.editor.read(cx).text().to_string();
        let start = shown.find("Boris Ivanov").unwrap();
        view.pii
            .review_mut()
            .add_manual(&shown, start..start + "Boris Ivanov".len(), Person)
            .unwrap();
        view.save_now(cx);
    });
    settle(cx);
    assert_eq!(
        vault
            .document(id.as_str())
            .unwrap()
            .counts
            .map(|c| c.proposed),
        Some(1)
    );
    tabs.update_in(cx, |tabs, window, cx| tabs.quit(window, cx));
    cx.run_until_parked();
    drop(vault);
    // Restarted with no tabs: no live view counts it.
    let (tabs, cx) = boot_on_vault(&mut cx.cx, Session::default(), &root);
    draw(cx);
    assert_eq!(strip_documents(&tabs, cx), [id.as_str().to_string()]);
    cx.update(|_, cx| {
        let (strip, _) = tabs.read(cx).home_strip_now(cx).unwrap();
        assert_eq!(strip.need_review, 1);
        let Some(crate::workspace::home::Card::Document { proposed, .. }) = strip.cards.first()
        else {
            panic!("the document's card");
        };
        assert_eq!(*proposed, Some(1));
    });
    // The Project page's row says so too.
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        let summary = (tabs.opened_vault().unwrap().documents_in(Some(&project)))
            .into_iter()
            .next()
            .unwrap();
        assert!(tabs.member_needs_review(&summary, cx));
    });
}

/// The document ids the Continue strip shows, in order.
fn strip_documents(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| {
        let (strip, _) = tabs.read(cx).home_strip_now(cx).expect("the Vault is open");
        (strip.cards.iter())
            .filter_map(|card| match card {
                crate::workspace::home::Card::Document { summary, .. } => Some(summary.id.clone()),
                crate::workspace::home::Card::Reply(_) => None,
            })
            .collect()
    })
}

/// Review of #1924 (P2): a Home card's right-click menu deletes its own
/// document, never the rest of what the sidebar has chosen.
#[gpui::test]
fn a_home_cards_delete_takes_only_its_document(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let ids: Vec<String> = {
        let vault = mdoc_vault::Vault::open(root.path().to_path_buf(), &[3; 32]).unwrap();
        ["First", "Second"]
            .into_iter()
            .map(|title| {
                (vault.create_document(mdoc_vault::NewDocument {
                    project: None,
                    title: title.into(),
                    source_kind: mdoc_vault::SourceKind::Text,
                    origin: mdoc_vault::DocumentOrigin::Ordinary,
                    markdown: format!("{title} text."),
                }))
                .unwrap()
                .id
            })
            .collect()
    };
    let (tabs, cx) = boot_on_vault(cx, Session::default(), root.path());
    cx.simulate_resize(size(px(1400.), px(850.)));
    // Both are chosen in the sidebar.
    tabs.update(cx, |tabs, _| {
        tabs.tree.choose(&ids[0]);
        tabs.tree.toggle_chosen(&ids[1]);
    });
    draw(cx);
    let card = cx.debug_bounds("home-document-0").expect("a card").center();
    cx.simulate_mouse_down(card, gpui::MouseButton::Right, gpui::Modifiers::none());
    cx.simulate_mouse_up(card, gpui::MouseButton::Right, gpui::Modifiers::none());
    cx.run_until_parked();
    click_toolbar(cx, "context-delete-document");
    cx.simulate_prompt_answer("Delete");
    cx.run_until_parked();
    let left: Vec<String> = (vault(&tabs, cx).documents().into_iter())
        .map(|summary| summary.id)
        .collect();
    assert_eq!(left.len(), 1, "one card, one document: {left:?}");
}
