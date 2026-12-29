//! #1431: a thing's ⋯ menu and its row's right-click menu offer the same
//! actions, in the same order, for a document, a Project and a reply.

use super::*;
use crate::workspace::projects::project_page::Segment;

const DOCUMENT: &[&str] = &[
    "menu-open",
    "more-copy-for-ai",
    "more-paste-reply",
    "more-copy-markdown",
    "more-export",
    "menu-move-to-unfiled",
    "more-move",
    "more-notes",
    "more-history",
    "more-spelling",
    "more-rescan",
    "more-close",
    "context-delete-document",
];
const PROJECT: &[&str] = &[
    "project-action-rename",
    "project-action-scan-settings",
    "project-action-export",
    "project-action-delete",
];
const REPLY: &[&str] = &[
    "reply-action-open",
    "reply-action-promote",
    "reply-action-delete",
];

/// The rows of the open menu among `rows`, top to bottom.
fn shown(cx: &mut VisualTestContext, rows: &[&'static str]) -> Vec<&'static str> {
    draw(cx);
    let mut shown: Vec<_> = (rows.iter())
        .filter_map(|row| Some((cx.debug_bounds(row)?.origin.y, *row)))
        .collect();
    shown.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    shown.into_iter().map(|(_, row)| row).collect()
}

/// Open the menu with a right-click on `row`, read it, and close it.
fn right_click(
    cx: &mut VisualTestContext,
    row: &'static str,
    rows: &[&'static str],
) -> Vec<&'static str> {
    draw(cx);
    let at = (cx.debug_bounds(row))
        .unwrap_or_else(|| panic!("{row} must be rendered"))
        .center();
    cx.simulate_mouse_down(at, gpui::MouseButton::Right, gpui::Modifiers::none());
    cx.simulate_mouse_up(at, gpui::MouseButton::Right, gpui::Modifiers::none());
    cx.run_until_parked();
    let menu = shown(cx, rows);
    key(cx, "escape");
    assert!(shown(cx, rows).is_empty(), "Esc closes the menu");
    menu
}

/// Open the menu from the ⋯ `button`, read it, and close it.
fn more_button(
    cx: &mut VisualTestContext,
    button: &'static str,
    rows: &[&'static str],
) -> Vec<&'static str> {
    click_toolbar(cx, button);
    let menu = shown(cx, rows);
    key(cx, "escape");
    assert!(shown(cx, rows).is_empty(), "Esc closes the menu");
    menu
}

#[gpui::test]
fn a_documents_projects_and_replys_two_menus_match(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let (project, document) = {
        let vault = mdoc_vault::Vault::open(root.path().to_path_buf(), &[3; 32]).unwrap();
        let (project, document) = saved_project(&vault);
        let from = mdoc_vault::SharedFrom::Project(project.clone());
        let reply = vault.receive_reply(&from, "Reply".into(), None, "PERSON_1 agreed.");
        reply.unwrap();
        (project, document)
    };
    let (tabs, cx) = boot_on_vault(cx, session_of(&document), root.path());
    cx.simulate_resize(size(px(1400.), px(850.)));
    expand_sidebar(&tabs, cx);
    tabs.update(cx, |tabs, _| {
        if !tabs.tree.expanded(&project) {
            tabs.tree.toggle(&project);
        }
    });

    // The document shown: its header's ⋯ and its sidebar row.
    let from_more = more_button(cx, "header-more", DOCUMENT);
    assert!(from_more.contains(&"more-copy-for-ai"), "{from_more:?}");
    let row = format!("tree-document-{document}").leak();
    assert_eq!(right_click(cx, row, DOCUMENT), from_more);

    // The Project: its page's ⋯ and its sidebar row.
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_project(&project, window, cx)
    });
    cx.run_until_parked();
    let from_more = more_button(cx, "project-page-menu", PROJECT);
    assert_eq!(from_more, PROJECT, "the destructive row last");
    let row = format!("tree-project-{project}").leak();
    assert_eq!(right_click(cx, row, PROJECT), from_more);

    // The reply: its row's ⋯ and the row itself, on its Project's page.
    tabs.update(cx, |tabs, cx| {
        tabs.show_project_segment(Segment::Replies, cx)
    });
    let from_more = more_button(cx, "project-reply-menu-0", REPLY);
    assert_eq!(from_more, REPLY, "the destructive row last");
    assert_eq!(right_click(cx, "project-reply-row-0", REPLY), from_more);
}

/// #2267: a menu goes with the page it was opened over, also when a file
/// from the Finder brings the next one.
#[gpui::test]
fn an_arriving_file_closes_the_menu(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lease.md");
    std::fs::write(&path, "A lease.").unwrap();
    let vault = mdoc_vault::Vault::open(dir.path().join("vault"), &[3; 32]).unwrap();
    (vault.create_document(mdoc_vault::NewDocument {
        project: None,
        title: "First".into(),
        source_kind: mdoc_vault::SourceKind::Text,
        origin: mdoc_vault::DocumentOrigin::Ordinary,
        markdown: "First text.".into(),
    }))
    .unwrap();
    drop(vault);
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &dir.path().join("vault"));
    cx.simulate_resize(size(px(1400.), px(850.)));
    draw(cx);
    let add = cx.debug_bounds("home-add").expect("Add").center();
    cx.simulate_click(add, gpui::Modifiers::none());
    draw(cx);
    assert!(cx.debug_bounds("object-menu").is_some());
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_paths(vec![path], window, cx)
    });
    cx.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds("object-menu").is_none());
}
