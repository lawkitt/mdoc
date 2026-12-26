//! The Vault tree: Projects collapsed and expanded, Unfiled with Show all
//! and a multi-select with its delete question, the recency switcher, and
//! Home after Close.
use crate::workspace::headless_renders::{Driver, HEIGHT, Result, WIDTH, languages};
use mdoc_store::settings::InterfaceSize;
use serde_json::json;

const UNFILED: [&str; 9] = [
    "Board minutes",
    "Disclosure letter",
    "Engagement terms",
    "Expert report",
    "Invoice summary",
    "Lease schedule",
    "Hearing notes",
    "Settlement draft",
    "Witness outline",
];

/// Runs with the fixture Project `project` holding the fixture document.
pub(in crate::workspace::headless_renders) fn scenes(d: &mut Driver, project: &str) -> Result<()> {
    let release = super::hold_text(d)?;
    let shown = d.change(|w, _, _| w.tabs.active())?;
    d.change(|w, window, cx| {
        w.tree.set_expanded(project, false);
        w.sidebar.restore(true, Some(true));
        window.focus(&w.window.focus, cx);
        cx.notify();
    })?;
    let empty = d.change(|w, _, cx| {
        let vault = w.vault.vault().expect("fixture Vault");
        let empty = vault
            .create_project(mdoc_vault::NewProject {
                name: "Archive for the upcoming arbitration".into(),
                ..Default::default()
            })
            .expect("empty Project");
        let id = empty.id.clone();
        w.projects.put(empty);
        cx.notify();
        id
    })?;
    d.capture("tree-projects-collapsed")?;
    sharing(d, project, &empty)?;
    // Open the other member for its processing state. Keep the agreement active.
    d.change(|w, window, cx| {
        let vault = w.vault.vault().cloned().expect("the fixture Vault");
        let other = (vault.documents_in(Some(project)).into_iter())
            .find(|summary| summary.title == "Witness statement")
            .and_then(|summary| mdoc_store::document_id::VaultId::parse(&summary.id))
            .expect("the Project's other document");
        w.open_vault_document(other, window, cx);
    })?;
    d.settle()?;
    let witness = d.change(|w, window, cx| {
        let witness = w.active_view().expect("the other member");
        w.activate(shown, window, cx);
        witness
    })?;
    d.settle()?;

    let (notes_tab, notes, copies, width) = d.change(|w, _, cx| {
        let vault = w.vault.vault().expect("fixture Vault");
        let notes_tab = vault
            .documents_in(None)
            .into_iter()
            .find(|d| d.title == "Meeting notes")
            .and_then(|d| mdoc_store::document_id::VaultId::parse(&d.id))
            .and_then(|id| {
                w.find_document(&mdoc_store::document_id::DocumentId::Vault(id), None, cx)
            })
            .expect("live meeting notes");
        let notes = w.tab_view(notes_tab).expect("live meeting notes");
        notes.update(cx, |v, _| {
            v.error = Some("Could not load the preview".into())
        });
        witness.update(cx, |v, _| {
            v.session.ocr_configuration = Some(Default::default())
        });
        let copies =
            [mdoc_vault::SourceKind::Pdf, mdoc_vault::SourceKind::Word].map(|source_kind| {
                let copy = vault
                    .create_document(mdoc_vault::NewDocument {
                        project: None,
                        title: "Hearing schedule and supporting exhibits".into(),
                        source_kind,
                        origin: mdoc_vault::DocumentOrigin::Ordinary,
                        markdown: "PERSON_1".into(),
                    })
                    .expect("temporary fixture document");
                vault
                    .update_document(&copy.id, |d| {
                        d.counts = Some(mdoc_vault::ReviewCounts {
                            replaced: 1,
                            ..Default::default()
                        })
                    })
                    .expect("saved replacements");
                copy.id
            });
        (notes_tab, notes, copies, w.sidebar.width())
    })?;
    d.change(|w, window, cx| {
        // Start the Tab walk outside the editor so it reaches the active child.
        window.focus(&w.window.focus, cx);
        w.tree.set_expanded(project, true);
        w.sidebar.restore_width(Some(200));
        crate::ui::tokens::set_interface_size(mdoc_store::settings::InterfaceSize::Large);
        cx.notify();
    })?;
    d.capture("tree-project-expanded")?;
    d.change(|w, _, cx| {
        crate::ui::tokens::set_interface_size(mdoc_store::settings::InterfaceSize::Default);
        w.sidebar.restore_width(Some(width as u16));
        notes.update(cx, |v, _| v.error = None);
        witness.update(cx, |v, _| v.session.ocr_configuration = None);
        let vault = w.vault.vault().expect("fixture Vault");
        for id in copies {
            vault
                .discard_documents(&[&id], |_| true)
                .expect("temporary fixture document");
        }
        vault
            .discard_project(&empty, mdoc_vault::ProjectDocuments::Delete, None)
            .expect("empty Project");
        w.projects.remove(&empty);
        cx.notify();
    })?;
    // The active Meeting notes falls outside the seven newest Unfiled documents.
    let added = d.change(|w, _, cx| {
        let vault = w.vault.vault().cloned().expect("the fixture Vault");
        let added: Vec<String> = UNFILED
            .iter()
            .map(|title| {
                vault
                    .create_document(mdoc_vault::NewDocument {
                        project: None,
                        title: (*title).into(),
                        source_kind: mdoc_vault::SourceKind::Markdown,
                        origin: mdoc_vault::DocumentOrigin::Ordinary,
                        markdown: format!("# {title}\n"),
                    })
                    .expect("temporary fixture document")
                    .id
            })
            .collect();
        w.tree.set_expanded(project, false);
        w.tree.toggle_show_all();
        cx.notify();
        added
    })?;
    d.change(|w, window, cx| w.activate(notes_tab, window, cx))?;
    d.settle()?;
    let release_notes = super::hold_text(d)?;
    d.change(|w, _, cx| {
        w.tree.toggle_show_all(); // Show fewer
        cx.notify();
    })?;
    d.capture("tree-unfiled-show-all")?;
    release_notes(d)?;
    d.change(|w, window, cx| {
        w.activate(shown, window, cx);
        w.tree.toggle_show_all();
        w.tree.choose(&added[1]);
        w.tree.toggle_chosen(&added[3]);
        w.tree.toggle_chosen(&added[4]);
        cx.notify();
    })?;
    d.capture("tree-unfiled-selected")?;
    d.change(|w, window, cx| {
        let chosen = w.tree.selection().to_vec();
        w.delete_documents(chosen, window, cx);
    })?;
    d.capture("confirm-delete-documents")?;
    d.key("escape")?;
    d.change(|w, _, cx| {
        w.tree.clear_selection();
        w.tree.toggle_show_all();
        let vault = w.vault.vault().cloned().expect("the fixture Vault");
        for id in &added {
            vault
                .discard_documents(&[id], |_| true)
                .expect("temporary fixture document");
        }
        cx.notify();
    })?;
    // The switcher over the live views, with Meeting notes just visited.
    d.change(|w, window, cx| w.switch_document(false, window, cx))?;
    d.capture("recency-switcher")?;
    d.change(|w, window, cx| w.cancel_switcher(window, cx))?;
    release(d)?;
    // Close returns to Home; the document stays live behind it.
    d.change(|_, window, cx| window.dispatch_action(Box::new(crate::workspace::Close), cx))?;
    d.capture("home-after-close")?;
    d.change(|w, window, cx| w.activate(shown, window, cx))?;
    d.settle()
}

/// Share the other Project while reading the fixture document. The headless
/// connector has no listener and the translated titles live only in the view.
fn sharing(d: &mut Driver, open: &str, shared: &str) -> Result<()> {
    use crate::workspace::ai::project::Arrived;
    use crate::workspace::headless_renders::ai::project::preview;
    preview(d, true)?;
    let original = d.change(|w, window, cx| {
        w.tree.set_expanded(open, true);
        window.focus(&w.window.focus, cx);
        cx.notify();
        w.projects.project(shared).unwrap().clone()
    })?;
    d.capture("sidebar-no-share")?;
    d.change(|w, window, cx| {
        w.share_with_ai(shared, cx);
        window.focus(&w.sidebar_controls.shared_focus, cx);
    })?;
    d.capture("sidebar-shared")?;

    let translated = |d: &mut Driver, tag, title: &str| {
        languages::select(d, tag)?;
        d.change(|w, _, cx| {
            let mut project = original.clone();
            project.name = title.into();
            w.projects.put(project);
            crate::ui::tokens::set_interface_size(InterfaceSize::Large);
            cx.notify();
        })
    };
    translated(
        d,
        "ru",
        "Материалы к рассмотрению спора об аренде офисного помещения",
    )?;
    d.resize(720., 480.)?;
    d.change(|w, window, cx| {
        w.sidebar.restore_width(Some(200));
        let now = std::time::Instant::now();
        w.ai.project.arrived(Arrived::Document("lease".into()), now);
        w.ai.project.arrived(Arrived::Document("annex".into()), now);
        w.ai.project.arrived(Arrived::Reply("summary".into()), now);
        if !w.sidebar.visible() {
            w.toggle_sidebar(window, cx);
        }
        window.focus(&w.sidebar_controls.shared_focus, cx);
        cx.notify();
    })?;
    d.capture_with("sidebar-shared-ru", json!({"viewport":[720.,480.]}))?;
    d.change(|w, _, cx| {
        w.ai.project.seen(Some("summary"), Some("annex"));
        w.ai.project.seen(None, Some("lease"));
        w.sidebar.restore_width(None);
        cx.notify();
    })?;
    translated(d, "hi", "कार्यालय के किराये से संबंधित विवाद की सुनवाई के दस्तावेज़")?;
    d.change(|w, window, cx| {
        w.sidebar.restore(false, Some(false));
        window.focus(&w.window.focus, cx);
        cx.notify();
    })?;
    d.settle()?;
    for key in ["tab", "down", "down", "down", "down"] {
        d.key(key)?;
        d.settle()?;
    }
    d.capture_with("sidebar-shared-rail", json!({"viewport":[720.,480.]}))?;
    d.resize(600., 460.)?;
    d.change(|w, window, cx| {
        w.sidebar.restore_width(Some(200));
        w.sidebar
            .reveal(crate::workspace::sidebar::state::Reveal::Navigation);
        window.focus(&w.sidebar_controls.shared_focus, cx);
        cx.notify();
    })?;
    d.settle()?;
    d.key("tab")?;
    d.capture_with(
        "sidebar-shared-temporary-hi",
        json!({"viewport":[600.,460.]}),
    )?;
    translated(
        d,
        "zh-Hans",
        "办公室租赁合同争议仲裁听证会所需的文件和补充证据",
    )?;
    d.change(|w, window, cx| {
        w.sidebar.dismiss();
        w.sidebar.restore_width(None);
        w.toggle_focus(window, cx);
        window.focus(&w.sidebar_controls.toggle_focus, cx);
    })?;
    d.capture_with("sidebar-shared-hidden", json!({"viewport":[600.,460.]}))?;
    d.change(|w, window, cx| w.toggle_sidebar(window, cx))?;
    d.capture_with(
        "sidebar-shared-revealed-zh",
        json!({"viewport":[600.,460.]}),
    )?;

    languages::select(d, "en")?;
    d.change(|w, window, cx| {
        crate::ui::tokens::set_interface_size(InterfaceSize::Default);
        w.sidebar.restore(true, Some(true));
        w.tree.set_expanded(open, false);
        w.projects.put(original);
        window.focus(&w.window.focus, cx);
        cx.notify();
    })?;
    preview(d, false)?;
    d.resize(WIDTH, HEIGHT)
}
