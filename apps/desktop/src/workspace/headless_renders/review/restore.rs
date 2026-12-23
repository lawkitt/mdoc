//! Restoring an AI reply: the Reply view beside Replies, Replies
//! with a name left after Apply and a saved reply reopened from the
//! public Claude fixture.
use crate::workspace::headless_renders::{Driver, Result};
use crate::{document::DocumentView, review::PiiApplyAll};
use gpui::Entity;
use serde_json::{Value, json};

/// A reply with one invented alias, in the Reply view beside Replies, then
/// the inspector alone.
pub(in crate::workspace::headless_renders) fn reply_view(
    d: &mut Driver,
    view: &Entity<DocumentView>,
) -> Result<()> {
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            v.inspector = crate::document::Inspector::Share;
            if !v.replacements_open() {
                v.toggle_replacements_panel(window, cx);
            }
            cx.notify();
        })
    })?;
    d.settle()?;
    let history = d.change(|_, _, cx| view.read(cx).editor.read(cx).history_id())?;
    d.capture("replies-empty")?;
    super::undo_to(d, view, history)?;
    // Copied first, as a user does before asking an AI: the reply's alias
    // is one that copy carried, so it restores (#1955 decision 10).
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            v.copy_markdown(&crate::document::CopyMarkdown, window, cx)
        })
    })?;
    d.settle()?;
    let alias = d.change(|_, _, cx| {
        let v = view.read(cx);
        let names = v.pii.review().names().names();
        names
            .into_iter()
            .find(|n| !n.forgotten && !n.wordings.is_empty())
            .expect("a name with a wording")
            .alias
    })?;
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            let reply = format!(
                "## Summary\n\n{alias} keeps the deposit. PERSON_99 is not named in \
                 the document, so the reply view leaves it marked.\n"
            );
            v.fill_reply(&reply, window, cx);
        })
    })?;
    // ADR 0078: the Reply view marks the one invented alias.
    d.capture_with(
        "reply-view",
        json!({"reply_view": true, "reply_unresolved": 1}),
    )?;
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            v.close_compare(window, cx);
            // Start this Tab walk in the panel. The document editor's
            // Tab indents text and intentionally stays in its own region.
            window.focus(&v.replacements_focus(), cx);
        })
    })?;
    super::undo_to(d, view, history)?;
    d.capture_with("share-reply", json!({"reply_unresolved": 1}))?;
    super::undo_to(d, view, history)?;
    for (screen, lines) in [("replies-draft", 1), ("replies-long", 16)] {
        d.change(|_, window, cx| {
            view.update(cx, |v, cx| {
                let answer =
                    format!("{alias} keeps the deposit. The notice period is seven days.\n")
                        .repeat(lines);
                v.fill_reply(&answer, window, cx);
                v.close_compare(window, cx);
                v.focus_reply_box(window, cx);
            })
        })?;
        d.capture_with(screen, json!({"reply_unresolved":0}))?;
        super::undo_to(d, view, history)?;
    }
    compact(d, view)?;
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            v.fill_reply("", window, cx);
            v.inspector = crate::document::Inspector::Review;
            cx.notify();
        })
    })?;
    d.capture("inspector-review")?;
    super::undo_to(d, view, history)
}

fn compact(d: &mut Driver, view: &Entity<DocumentView>) -> Result<()> {
    use crate::ui::tokens::set_interface_size;
    use crate::workspace::headless_renders::{HEIGHT, WIDTH, languages};
    use mdoc_store::settings::InterfaceSize;
    let history = d.change(|_, _, cx| view.read(cx).editor.read(cx).history_id())?;
    let title = d.change(|_, _, cx| view.update(cx, |v, cx| {
        cx.notify();
        v.session.name.replace("Services Agreement – Schedule of retained services and payment terms – final draft.md".into())
    }))?;
    set_interface_size(InterfaceSize::Large);
    for (language, width, suffix) in [
        ("ru", 720., "ru"),
        ("hi", 720., "hi"),
        ("ja", 720., "ja"),
        ("ru", 600., "narrow"),
    ] {
        languages::select(d, language)?;
        d.resize(width, 480.)?;
        d.change(|_, window, cx| view.update(cx, |v, cx| v.show_replies(window, cx)))?;
        d.settle()?;
        d.capture_with(
            &format!("replies-large-{suffix}"),
            json!({"viewport":[width,480.],"reply_unresolved":0}),
        )?;
        super::undo_to(d, view, history)?;
        if width == 720. {
            d.change(|_, window, cx| view.update(cx, |v, cx| v.show_notes(window, cx)))?;
            d.capture_with(
                &format!("document-notes-large-{suffix}"),
                json!({"viewport":[width,480.],"reply_unresolved":0}),
            )?;
            super::undo_to(d, view, history)?;
            d.change(|_, window, cx| {
                view.update(cx, |v, cx| {
                    v.inspector = crate::document::Inspector::Review;
                    window.focus(&v.replacements_focus(), cx);
                    cx.notify();
                })
            })?;
            d.capture_with(
                &format!("inspector-review-large-{suffix}"),
                json!({"viewport":[width,480.],"reply_unresolved":0}),
            )?;
            super::undo_to(d, view, history)?;
        }
    }
    set_interface_size(InterfaceSize::Default);
    languages::select(d, "en")?;
    d.change(|_, _, cx| {
        view.update(cx, |v, cx| {
            v.session.name = title;
            cx.notify();
        })
    })?;
    d.resize(WIDTH, HEIGHT)
}

/// #301: after Apply, a lone first name of a replaced full name is left
/// (its proposal kept), and Replies counts it instead of saying the names are
/// aliases now.
pub(in crate::workspace::headless_renders) fn share_leftover(d: &mut Driver) -> Result<()> {
    let text = "Павлова Марина Сергеевна работала аналитиком. Марина обратилась в суд.";
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.editor.update(cx, |e, cx| e.set_text(text, cx));
        });
    })?;
    d.settle()?;
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            let name = "Павлова Марина Сергеевна";
            v.pii
                .review_mut()
                .ingest(
                    text,
                    vec![mdoc_pii::Detection {
                        range: 0..name.len(),
                        category: mdoc_pii::Category::Person,
                        score: 1.,
                        recognizer: mdoc_pii::Recognizer::Model,
                    }],
                )
                .expect("leftover fixture");
            // Propagation proposes "Марина" under her alias; keep it.
            let lone = v
                .pii
                .review()
                .variants()
                .iter()
                .find(|variant| variant.original.as_ref() == "Марина")
                .expect("propagated first name")
                .id;
            v.pii.review_mut().keep(lone, None);
            v.review_changed(cx);
            if !v.replacements_open() {
                v.toggle_replacements_panel(window, cx);
            }
            v.apply_all_pii(&PiiApplyAll, window, cx);
            v.inspector = crate::document::Inspector::Share;
            window.focus(&v.replacements_focus(), cx);
        });
    })?;
    d.settle()?;
    d.change(|w, _, cx| {
        let view = w.active_view().unwrap().read(cx);
        let text = view.editor.read(cx).text();
        assert!(
            text.contains("Марина обратилась") && !text.contains("Павлова"),
            "{text}"
        );
        assert_eq!(view.names_not_replaced(cx), 1, "{text}");
    })?;
    // Replacements without a scan, as with a name marked by hand.
    let view = d.change(|w, _, _| w.active_view().unwrap())?;
    let history = d.change(|_, _, cx| view.read(cx).editor.read(cx).history_id())?;
    d.capture("replies-unchecked")?;
    super::undo_to(d, &view, history)?;
    use crate::workspace::headless_renders::{HEIGHT, WIDTH, languages};
    use mdoc_store::settings::InterfaceSize;
    crate::ui::tokens::set_interface_size(InterfaceSize::Large);
    languages::select(d, "ru")?;
    d.resize(720., 480.)?;
    d.change(|_, window, cx| view.update(cx, |v, cx| v.show_replies(window, cx)))?;
    d.capture_with(
        "replies-unchecked-large-ru",
        json!({"viewport":[720., 480.]}),
    )?;
    super::undo_to(d, &view, history)?;
    crate::ui::tokens::set_interface_size(InterfaceSize::Default);
    languages::select(d, "en")?;
    d.resize(WIDTH, HEIGHT)?;
    // A completed scan clears just the unchecked warning.
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            v.pii.add_scan(Default::default());
            window.focus(&v.replacements_focus(), cx);
            cx.notify();
        })
    })?;
    d.capture("share-leftover")
}

/// A saved reply reopened restored on its page, from the public Claude EN
/// fixture.
pub(in crate::workspace::headless_renders) fn saved_reply(d: &mut Driver) -> Result<()> {
    let mapping: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../../../tests/fixtures/restore/claude-en/identities.json"
    ))
    .map_err(|e| e.to_string())?;
    let names = (mapping.iter())
        .map(|identity| {
            let category = mdoc_pii::Category::ALL
                .into_iter()
                .find(|c| Some(c.token()) == identity["category"].as_str())
                .ok_or("fixture category")?;
            let alias = identity["alias"].as_str().ok_or("fixture alias")?;
            let originals = (identity["originals"].as_array())
                .ok_or("fixture originals")?
                .iter()
                .map(|v| v.as_str().map(str::to_string).ok_or("fixture original"))
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok((category, alias.to_string(), originals))
        })
        .collect::<Result<Vec<_>>>()?;
    let markdown = include_str!("../../../../../../tests/fixtures/restore/claude-en/reply.md");
    d.change(|w, window, cx| -> Result<()> {
        let vault = w.vault.vault().cloned().ok_or("fixture Vault")?;
        let project = vault
            .create_project(mdoc_vault::NewProject {
                name: "Claude public EN fixture".into(),
                colour: Some(mdoc_vault::Colour::Violet),
                pinned: false,
            })
            .map_err(|e| e.to_string())?;
        // Come as a new document's names do, with the aliases a scan gave
        // them there: the user gives no one a generated one.
        let incoming = mdoc_vault::names::Incoming {
            names: (names.iter())
                .map(|(category, alias, originals)| {
                    let words: Vec<&str> = originals.iter().map(String::as_str).collect();
                    mdoc_vault::names::IncomingName::new(alias, *category, &words)
                })
                .collect(),
            ..Default::default()
        };
        let owner = mdoc_vault::Owner::Project(project.id.clone());
        (vault.admit_new(&owner, &incoming)).map_err(|e| e.to_string())?;
        // The text sent, copied by hand: its aliases are the ones a reply
        // restores (#1955 decision 9).
        let sent = include_str!("../../../../../../tests/fixtures/restore/claude-en/sent.md");
        let document = vault
            .create_document(mdoc_vault::NewDocument {
                project: Some(project.id.clone()),
                title: "Settlement agreement".into(),
                source_kind: mdoc_vault::SourceKind::Markdown,
                origin: mdoc_vault::DocumentOrigin::Ordinary,
                markdown: sent.into(),
            })
            .map_err(|e| e.to_string())?;
        let copy = mdoc_vault::Exit::AsIs {
            document: &document.id,
            text: sent,
            placed: &mdoc_pii::restore::aliases_in(sent),
        };
        vault.exit(copy).map_err(|e| e.to_string())?;
        let reply = vault
            .save_reply(mdoc_vault::NewReply {
                owner: mdoc_vault::ReplyOwner::Project(project.id),
                title: "Reply to Claude public EN fixture".into(),
                source_app: Some("Claude".into()),
                markdown: markdown.into(),
            })
            .map_err(|e| e.to_string())?;
        w.open_reply(&reply.id, window, cx);
        w.fix_reply_date(1791763200);
        Ok(())
    })??;
    d.capture("saved-reply")
}
