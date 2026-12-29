//! Projects: the Open Project list, the Replies tab, the ⋯ menu, the move
//! menu they open and Ask's Unfiled card with no Project, one and a shared
//! one, a move into a Project with its toast,
//! the Project page's three segments and its ⋯ menu,
//! its names list with an unused name, a duplicate, Separate, the alias
//! refusal and Forget's question,
//! the Project page with its rename and Scan settings, the Keychain
//! explainer, and the delete question.
pub(super) mod five_papers;
pub(super) mod folder_sheet;
pub(super) mod names_list;
pub(super) mod new_project;
use super::{Driver, HEIGHT, Result, WIDTH, expect::ensure, languages};
use crate::workspace::projects::project_page::{Place, Segment};
use mdoc_pii::rules::Way;
use mdoc_store::settings::AskWith;
use mdoc_vault::SharedFrom;
use serde_json::{Value, json};

/// Moves the fixture document into the fixture Project; returns the
/// Project's id.
pub(super) fn scenes(d: &mut Driver) -> Result<String> {
    d.change(|w, window, cx| w.show_project_list(window, cx))?;
    d.capture("open-project")?;
    d.change(|w, window, cx| w.close_project_list(window, cx))?;
    let id = d.change(|w, _, _| {
        (w.projects.summaries().into_iter())
            .find(|summary| summary.name == "Public fixture")
            .map(|summary| summary.id)
    })?;
    let id = id.ok_or("fixture Project")?;
    move_menus(d, &id)?;
    d.change(|w, window, cx| {
        let tab = w.tabs.active();
        w.move_tab(tab, Some(id.clone()), window, cx);
    })?;
    d.settle()?;
    let release = super::sidebar::hold_text(d)?;
    // It says where the fixture went, with Undo.
    let moved = "“Services Agreement” moved to “Public fixture”.";
    d.capture_with("project-move-toast", json!({"move_toast": moved}))?;
    d.change(|w, window, cx| w.show_settings(window, cx))?;
    d.capture_with(
        "notice-settings",
        json!({"settings": true, "move_toast": moved}),
    )?;
    d.key("escape")?;
    d.settle()?;
    notices(d)?;
    release(d)?;
    d.change(|w, window, cx| {
        w.dismiss_toast(cx);
        // A closed member beside the open one, and a fixed creation date.
        let vault = w.vault.vault().cloned().expect("the fixture Vault");
        vault
            .create_document(mdoc_vault::NewDocument {
                project: Some(id.clone()),
                title: "Witness statement".into(),
                source_kind: mdoc_vault::SourceKind::Markdown,
                origin: mdoc_vault::DocumentOrigin::Ordinary,
                markdown: "# Public witness statement\n".into(),
            })
            .expect("temporary fixture document");
        w.projects.edit(&id, |project| {
            project.created = 1791763200;
            Some(())
        });
        w.open_project(&id, window, cx);
    })?;
    // By title: "Services Agreement", the moved fixture, is open; "Witness
    // statement" is not.
    d.capture_checked(
        "project-page",
        json!({
            "project_page": true,
            "project_page_documents": 2,
            "project_page_members": [{"open": true}, {"open": false, "mentions": null}],
        }),
        live_mentions,
    )?;
    documents_layouts(d, &id)?;
    // Its saved replies: one of the Project's, from ChatGPT.
    d.change(|w, _, cx| -> Result<()> {
        let vault = w.vault.vault().cloned().ok_or("fixture Vault")?;
        // Of the member shared by hand, whose aliases a reply restores.
        let member = (vault.documents_in(Some(&id)).into_iter())
            .find(|d| d.counts.is_some_and(|counts| counts.replaced > 0))
            .ok_or("a fixture member with names")?;
        let copy = (vault.let_out(&member.id, Way::ByHand, |_| None)).map_err(|e| e.to_string())?;
        let names = w.project_names(&id).ok_or("the fixture Project's names")?;
        let alias = (names.rows.iter())
            .map(|row| &row.name.alias)
            .find(|alias| copy.contains(*alias))
            .ok_or("an alias in it")?;
        let from = SharedFrom::Project(id.clone());
        let title = "Reply to Public fixture".to_owned();
        let markdown = format!("{alias} keeps the deposit.");
        (vault.receive_reply(&from, title, Some("ChatGPT".into()), &markdown))
            .map_err(|e| e.to_string())?;
        w.show_project_segment(Segment::Replies, cx);
        Ok(())
    })??;
    d.capture_with("project-page-replies", json!({"project_page": true}))?;
    // A reply's menu, from its row's ⋯ (#1431).
    d.change(|w, window, cx| {
        let reply = (w
            .vault
            .vault()
            .map(|vault| vault.replies())
            .unwrap_or_default())
        .into_iter()
        .next()
        .ok_or("a reply")?;
        let width = window.viewport_size().width;
        let at = gpui::point(width / 2. + gpui::px(260.), gpui::px(250.));
        let of = crate::workspace::object_menu::MenuOf::Reply(reply.id);
        w.open_object_menu(of, at, false, window, cx);
        Ok::<_, String>(())
    })??;
    d.capture_with("project-reply-menu", json!({"project_page": true}))?;
    d.key("escape")?;
    d.change(|w, _, cx| w.show_project_segment(Segment::Names, cx))?;
    d.capture_with("project-page-names", json!({"project_page": true}))?;
    names_list::scenes(d, &id)?;
    // The header's ⋯ menu, opened under its button.
    d.change(|w, window, cx| {
        w.show_project_segment(Segment::Documents, cx);
        let width = window.viewport_size().width;
        // The ⋯'s bottom right corner, as its click passes it.
        let at = gpui::point(width / 2. + gpui::px(560.), gpui::px(88.));
        let of = crate::workspace::object_menu::MenuOf::Project(id.clone());
        w.open_object_menu(of, at, true, window, cx);
    })?;
    d.capture_with("project-page-menu", json!({"project_page": true}))?;
    d.key("escape")?;
    d.change(|w, window, cx| w.start_rename_project(id.clone(), window, cx))?;
    d.capture_with("rename-project", json!({"project_page": true}))?;
    d.key("escape")?;
    scan_settings(d, &id)?;
    d.change(|w, window, cx| w.activate(w.tabs.active(), window, cx))?;
    d.change(|w, _, cx| {
        // Preview only. Continue is never invoked and no OS key is read.
        w.keychain.explainer = true;
        w.keychain.explainer_focus_pending = true;
        cx.notify();
    })?;
    d.capture("keychain-explainer")?;
    d.change(|w, window, cx| w.cancel_unlock(window, cx))?;
    Ok(id)
}

/// Keep the move's real Undo while exercising the narrow Inspector and
/// a translated message with a long document title.
fn notices(d: &mut Driver) -> Result<()> {
    use crate::workspace::{projects::text, toasts::Undo};
    use mdoc_store::settings::InterfaceSize;

    let view = d.change(|w, _, _| w.active_view().unwrap())?;
    let undo = d
        .change(|w, _, _| w.toasts.take_move_undo())?
        .ok_or("move Undo")?;
    let title =
        "Services Agreement between North Street Associates and the City of London – revised terms";
    let (name, inspector, open) = d.change(|_, window, cx| {
        crate::ui::tokens::set_interface_size(InterfaceSize::Large);
        view.update(cx, |v, cx| {
            let was = (
                v.session.name.replace(title.into()),
                v.inspector,
                v.replacements_open(),
            );
            v.inspector = crate::document::Inspector::Share;
            if !was.2 {
                v.toggle_replacements_panel(window, cx);
            }
            v.show_replies(window, cx);
            cx.notify();
            was
        })
    })?;
    d.resize(720., 480.)?;
    for (scene, language) in [
        ("notice-reply-ru", "ru"),
        ("notice-reply-hi", "hi"),
        ("notice-reply-zh", "zh-Hans"),
        ("notice-temporary-library", "en"),
    ] {
        super::languages::select(d, language)?;
        let message = text::moved(title, &text::quoted_name("Public fixture"));
        d.change(|w, window, cx| {
            w.dismiss_toast(cx);
            w.show_toast(
                "contract",
                message.clone(),
                Some(Undo::Move(undo.clone())),
                window,
                cx,
            );
            if scene == "notice-temporary-library" {
                w.reveal_in_library(window, cx);
            } else {
                view.update(cx, |v, cx| v.show_replies(window, cx));
            }
        })?;
        d.capture_with(
            scene,
            json!({"viewport": [720., 480.], "move_toast": message}),
        )?;
    }
    d.resize(super::WIDTH, super::HEIGHT)?;
    d.change(|w, window, cx| {
        crate::ui::tokens::set_interface_size(InterfaceSize::Default);
        w.sidebar.dismiss();
        w.dismiss_toast(cx);
        view.update(cx, |v, cx| {
            v.session.name = name;
            v.inspector = inspector;
            if open != v.replacements_open() {
                v.toggle_replacements_panel(window, cx);
            }
            cx.notify();
        });
        w.focus_active(window, cx);
    })?;
    let message = text::moved_back("Witness statement", crate::i18n::t(text::UNFILED));
    d.change(|w, window, cx| w.show_toast("witness", message.clone(), None, window, cx))?;
    d.capture_with("notice-document", json!({"move_toast": message}))?;
    let moved = text::moved("Services Agreement", &text::quoted_name("Public fixture"));
    d.change(|w, window, cx| {
        view.update(cx, |v, cx| {
            v.show_pair(crate::document::comparing::Pair::ForAi, window, cx);
        });
        w.dismiss_toast(cx);
        w.show_toast(
            "contract",
            moved.clone(),
            Some(Undo::Move(undo)),
            window,
            cx,
        );
        w.show_toast("witness", message.clone(), None, window, cx);
        w.show_toast("witness", message.clone(), None, window, cx);
    })?;
    d.capture_with(
        "notice-compare-repeat",
        json!({"move_toast": message, "toasts": [moved, message]}),
    )?;
    d.change(|w, window, cx| {
        w.dismiss_toast(cx);
        view.update(cx, |v, cx| {
            v.show_reading_view(crate::document::ReadingView::Text, window, cx);
            v.copy_for_ai_refused(crate::review::refusal::Refusal::Checking, cx);
        });
        w.show_toast("witness", message.clone(), None, window, cx);
    })?;
    d.capture_with("notice-checking", json!({"move_toast": message}))?;
    d.change(|w, _, cx| {
        w.dismiss_toast(cx);
        view.update(cx, |v, cx| {
            v.copy_refusal = None;
            cx.notify();
        });
    })
}

/// The Project has names, and every one has mentions in its open member,
/// proposed, replaced or kept.
fn live_mentions(state: &Value) -> Result<()> {
    let names = state["project_page_names"].as_u64().unwrap_or(0);
    let mentions = &state["project_page_members"][0]["mentions"];
    let live = mentions.as_array().is_some_and(|counts| {
        counts.len() as u64 == names && counts.iter().all(|count| count.as_u64() > Some(0))
    });
    ensure(
        names > 0 && live,
        format!("not every one of the {names} names has live mentions: {mentions}"),
    )
}

/// The Unfiled fixture document's Replies tab, ⋯ menu, the move menu under ⋯ and
/// Ask's Unfiled card, with no Project (the window's copy only,
/// put back after), with `project` and with it shared (#1312). The Project
/// menu's Move to Project… opens the same menu under ⋯. "AI connector
/// (preview)" is on throughout, for Ask, and off again after.
fn move_menus(d: &mut Driver, project: &str) -> Result<()> {
    let tab = d.change(|w, _, _| w.tabs.active())?;
    let view = d.change(|w, _, _| w.tab_view(tab))?;
    let view = view.ok_or("the fixture document's tab")?;
    let was = d.change(|_, _, cx| {
        let v = view.read(cx);
        (v.inspector, v.replacements_open())
    })?;
    let share = |d: &mut Driver, name: &str| -> Result<()> {
        d.change(|_, window, cx| view.update(cx, |view, cx| view.show_replies(window, cx)))?;
        d.capture(name)
    };
    let menu = |d: &mut Driver, name: &str| -> Result<()> {
        d.change(|w, window, cx| w.open_move_menu_under_more(tab, window, cx))?;
        d.capture(name)?;
        d.change(|w, window, cx| w.close_document_menu(window, cx))
    };
    // Ask, as its button asks: the card, for an Unfiled document.
    let ask = |d: &mut Driver, name: &str| -> Result<()> {
        d.change(|w, window, cx| w.ask_from_tab(tab, AskWith::Claude, false, None, window, cx))?;
        d.capture(name)?;
        d.change(|_, window, cx| view.update(cx, |view, cx| view.close_ask(window, cx)))
    };
    preview(d, true)?;
    // No Project.
    let kept = d.change(|w, _, cx| {
        let kept: Vec<_> = (w.projects.summaries().into_iter())
            .filter_map(|summary| w.projects.project(&summary.id).cloned())
            .collect();
        w.projects.finish_load(Vec::new());
        cx.notify();
        kept
    })?;
    share(d, "share-project-none")?;
    menu(d, "more-move-menu-none")?;
    ask(d, "ask-unfiled-none")?;
    d.change(|w, _, cx| {
        w.projects.finish_load(kept);
        cx.notify();
    })?;
    // One Project.
    share(d, "share-project-one")?;
    d.change(|w, window, cx| {
        let b = view.read(cx).more_bounds.get();
        w.toggle_tab_menu(tab, gpui::point(b.right(), b.bottom()), window, cx);
    })?;
    d.capture("more-menu-move")?;
    d.change(|w, window, cx| w.close_object_menu(true, window, cx))?;
    menu(d, "more-move-menu")?;
    ask(d, "ask-unfiled-one")?;
    // The Project shared with AI apps.
    d.change(|w, _, cx| w.share_with_ai(project, cx))?;
    share(d, "share-project-shared")?;
    menu(d, "more-move-menu-shared")?;
    ask(d, "ask-unfiled-shared")?;
    d.change(|w, _, cx| w.stop_sharing_with_ai(cx))?;
    preview(d, false)?;
    d.change(|_, window, cx| {
        view.update(cx, |view, cx| {
            view.inspector = was.0;
            if view.replacements_open() != was.1 {
                view.toggle_replacements_panel(window, cx);
            }
            cx.notify();
        })
    })?;
    d.settle()
}

fn preview(d: &mut Driver, on: bool) -> Result<()> {
    d.change(|w, window, cx| {
        if let Some(preferences) = w.window.preferences.borrow_mut().current.as_mut() {
            preferences.ai_connector.preview = on;
        }
        w.refresh_ai_connector(window, cx);
    })?;
    d.settle()
}

/// The delete question of a Project with documents, cancelled.
pub(super) fn delete(d: &mut Driver, id: String) -> Result<()> {
    d.change(|w, window, cx| w.delete_project(id, window, cx))?;
    d.capture("confirm-delete-project")?;
    d.key("escape")
}

/// The Documents segment's cards and rows (#1434): a card's menu with Move
/// to Unfiled, the list, seven members with near-identical long titles in
/// both layouts and a narrow window, then the two members again.
fn documents_layouts(d: &mut Driver, id: &str) -> Result<()> {
    d.change(|w, window, cx| {
        let member = (w.member_summaries(id).first())
            .and_then(|summary| mdoc_store::document_id::VaultId::parse(&summary.id))
            .ok_or("a member")?;
        // A right-click inside the first card.
        let _ = window;
        let at = gpui::point(gpui::px(330.), gpui::px(300.));
        let of = crate::workspace::object_menu::MenuOf::Document(member);
        w.open_object_menu(of, at, false, window, cx);
        Ok::<_, String>(())
    })??;
    d.capture_with("project-document-menu", json!({"project_page": true}))?;
    d.key("escape")?;
    d.change(|w, window, cx| w.set_project_layout(true, window, cx))?;
    d.capture_with("project-page-list", json!({"project_page": true}))?;
    d.change(|w, window, cx| w.set_project_layout(false, window, cx))?;
    let added = d.change(|w, _, _| -> Result<Vec<String>> {
        use mdoc_vault::SourceKind;
        let vault = w.vault.vault().cloned().ok_or("fixture Vault")?;
        let mut added = Vec::new();
        for (title, kind, ready) in [
            (
                "Services Agreement — executed version signed by both parties",
                SourceKind::Pdf,
                true,
            ),
            (
                "Services Agreement — draft 3 with comments from counsel",
                SourceKind::Word,
                false,
            ),
            ("Services Agreement — draft 2", SourceKind::Word, true),
            ("Disclosure list", SourceKind::Spreadsheet, false),
            ("Hearing bundle index", SourceKind::Scan, false),
        ] {
            let created = vault
                .create_document(mdoc_vault::NewDocument {
                    project: Some(id.to_string()),
                    title: title.into(),
                    source_kind: kind,
                    origin: mdoc_vault::DocumentOrigin::Ordinary,
                    markdown: "# Public fixture text\n".into(),
                })
                .map_err(|e| e.to_string())?
                .id;
            if ready {
                super::review::restore::replaced(&vault, &created, &[])?;
            }
            added.push(created);
        }
        Ok(added)
    })??;
    d.capture_with("project-page-many", json!({"project_page": true}))?;
    d.change(|w, window, cx| w.set_project_layout(true, window, cx))?;
    d.capture_with("project-page-many-list", json!({"project_page": true}))?;
    d.change(|w, window, cx| w.set_project_layout(false, window, cx))?;
    let (width, height) = d.change(|_, window, _| {
        let size = window.viewport_size();
        (f32::from(size.width), f32::from(size.height))
    })?;
    let choice = d.change(|w, _, cx| {
        let choice = w.sidebar.choice();
        w.sidebar.restore(false, Some(false));
        cx.notify();
        choice
    })?;
    d.resize(720., height)?;
    d.capture_with(
        "project-page-narrow",
        json!({"project_page": true, "viewport": [720., height]}),
    )?;
    // The list at its narrowest: the sidebar at its widest beside it.
    let sidebar = d.change(|w, window, cx| {
        let before = w.sidebar.width();
        // Expanded by hand in the narrow window, at its widest.
        let _ = w
            .sidebar
            .toggle(std::time::Instant::now(), !cx.reduce_motion());
        w.sidebar.begin_resize();
        w.sidebar
            .resize_to(crate::workspace::sidebar::state::MAX_WIDTH);
        let _ = w.sidebar.end_resize();
        w.set_project_layout(true, window, cx);
        before
    })?;
    d.capture_with(
        "project-page-narrow-list",
        json!({"project_page": true, "viewport": [720., height]}),
    )?;
    d.change(|w, window, cx| {
        w.sidebar.begin_resize();
        w.sidebar.resize_to(sidebar);
        let _ = w.sidebar.end_resize();
        w.sidebar.restore(choice.unwrap_or(true), choice);
        w.set_project_layout(false, window, cx);
    })?;
    d.resize(width, height)?;
    d.change(|w, _, cx| -> Result<()> {
        let vault = w.vault.vault().cloned().ok_or("fixture Vault")?;
        for document in &added {
            vault
                .discard_documents(&[document], |_| true)
                .map_err(|e| e.to_string())?;
        }
        cx.notify();
        Ok(())
    })??;
    Ok(())
}

/// The sheet with only its categories; with phrases of the Project and of
/// Settings while Organizations is off; the same in a small window.
fn scan_settings(d: &mut Driver, id: &str) -> Result<()> {
    use mdoc_pii::Category::{Address, Organization, Person};
    let sheet = || json!({"project_page": true, "scan_settings": true});
    d.change(|w, window, cx| w.show_project_page(id, Place::ScanSettings, window, cx))?;
    d.capture_with("scan-settings", sheet())?;
    let user = d.change(|w, _, cx| {
        let mut user = mdoc_store::lists::Lists::default();
        user.add_always("Head Office", Address);
        user.add_always("Riverside Clinic", Organization);
        user.add_never("Supreme Court");
        w.projects.edit(id, |project| {
            project.skip = vec![Organization.token().into()];
            let lists = &mut project.lists;
            lists.add_always("Harrow & Finch Ltd", Organization);
            lists.add_always("Maya Bennett", Person);
            lists.add_never("Head Office");
            lists.add_never("The Landlord and Tenant Act 1985");
            Some(())
        });
        let before = w.settings.read(cx).user_lists().clone();
        (w.settings).update(cx, |settings, cx| settings.set_user_lists(Some(user), cx));
        cx.notify();
        before
    })?;
    d.capture_with("scan-settings-phrases", sheet())?;
    d.resize(720., 480.)?;
    languages::select(d, "de")?;
    let small = json!({"project_page": true, "scan_settings": true, "viewport": [720., 480.]});
    d.capture_with("scan-settings-narrow-de", small)?;
    d.key("escape")?;
    let small = json!({"project_page": true, "scan_settings": false, "viewport": [720., 480.]});
    d.capture_with("project-page-narrow-de", small)?;
    languages::select(d, "en")?;
    d.resize(WIDTH, HEIGHT)?;
    d.change(|w, _, cx| {
        w.projects.edit(id, |project| {
            (project.lists, project.skip) = Default::default();
            Some(())
        });
        (w.settings).update(cx, |settings, cx| settings.set_user_lists(Some(user), cx));
    })
}
