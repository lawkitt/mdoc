//! Restoring an AI reply: the Reply view beside Replies, Replies
//! with a name left after Apply and a saved reply reopened from the
//! public Claude fixture.
use crate::workspace::headless_renders::{Driver, Result};
use crate::{
    document::DocumentView,
    review::{scan::finds, shown::Kind},
};
use gpui::Entity;
use mdoc_pii::{Category, rules::Way};
use mdoc_session::open::{Choice, Looked, Mention, OpenDocument, Reach};
use mdoc_vault::{SharedFrom, Vault};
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
        let first = v.pii.shown().all(Kind::Replaced).next();
        first.expect("a replaced name").alias.clone()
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
        }
        d.change(|_, window, cx| {
            view.update(cx, |v, cx| {
                v.set_all_identities_expanded(true, cx);
                v.go_to_names(window, cx);
            })
        })?;
        d.settle()?;
        d.key("secondary-up")?;
        d.key("down")?;
        d.capture_with(
            &format!("inspector-review-large-{suffix}"),
            json!({"viewport":[width,480.],"reply_unresolved":0}),
        )?;
        super::undo_to(d, view, history)?;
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

/// #301: Replies of a document nobody looked through for names, and of one
/// whose user kept a lone first name.
pub(in crate::workspace::headless_renders) fn share_leftover(d: &mut Driver) -> Result<()> {
    let text = "Павлова Марина Сергеевна работала аналитиком. Марина обратилась в суд.";
    d.change(|w, window, cx| {
        w.new_tab(window, cx);
        w.active_view().unwrap().update(cx, |v, cx| {
            v.put_text(text.into(), cx);
        });
    })?;
    d.settle()?;
    // Replaced without a scan, as by hand.
    d.change(|w, window, cx| {
        w.active_view().unwrap().update(cx, |v, cx| {
            let name = 0.."Павлова Марина Сергеевна".len();
            v.act(cx, |open, vault| open.hide(vault, name, Category::Person))
                .expect("replaced");
            v.pii.set_reviewing(true);
            if !v.replacements_open() {
                v.toggle_replacements_panel(window, cx);
            }
            v.inspector = crate::document::Inspector::Share;
            window.focus(&v.replacements_focus(), cx);
        });
    })?;
    d.settle()?;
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
    // A scan clears that warning, and the user keeps "Марина", which was
    // replaced with her full name.
    d.change(|_, window, cx| {
        view.update(cx, |v, cx| {
            v.scan_found(Vec::new(), cx);
            let second = v.pii.shown().all(Kind::Replaced).nth(1);
            let (at, reach) = (second.expect("her first name").at, Reach::This);
            v.act(cx, |open, vault| {
                open.leave(vault, Choice { at, reach }, false)
            })
            .expect("kept");
            let text = v.editor.read(cx).text();
            assert!(
                text.contains("Марина обратилась") && !text.contains("Павлова"),
                "{text}"
            );
            window.focus(&v.replacements_focus(), cx);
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
            let category = Category::ALL
                .into_iter()
                .find(|c| Some(c.token()) == identity["category"].as_str())
                .ok_or("fixture category")?;
            let alias = identity["alias"].as_str().ok_or("fixture alias")?;
            let words = (identity["originals"].as_array())
                .ok_or("fixture originals")?
                .iter()
                .map(|v| v.as_str().ok_or("fixture original"))
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok((category, alias, words))
        })
        .collect::<Result<Vec<_>>>()?;
    let markdown = include_str!("../../../../../../tests/fixtures/restore/claude-en/reply.md");
    let agreement = super::super::focus::AGREEMENT;
    d.change(|w, window, cx| -> Result<()> {
        let vault = w.vault.vault().cloned().ok_or("fixture Vault")?;
        let project = vault
            .create_project(mdoc_vault::NewProject {
                name: "Claude public EN fixture".into(),
                colour: Some(mdoc_vault::Colour::Violet),
                pinned: false,
            })
            .map_err(|e| e.to_string())?;
        let document = vault
            .create_document(mdoc_vault::NewDocument {
                project: Some(project.id.clone()),
                title: "Settlement agreement".into(),
                source_kind: mdoc_vault::SourceKind::Markdown,
                origin: mdoc_vault::DocumentOrigin::Ordinary,
                markdown: agreement.into(),
            })
            .map_err(|e| e.to_string())?;
        // The agreement as it was sent, with the aliases it has here.
        let mut open = replaced(&vault, &document.id, &names)?;
        (open.let_out(&vault, &Way::CopyForAi, None)).map_err(|e| format!("{:?}", e.why))?;
        let mut reply = markdown.to_owned();
        let mut aliases: Vec<_> = names
            .iter()
            .map(|(_, alias, words)| (*alias, words))
            .collect();
        aliases.sort_by_key(|(alias, _)| std::cmp::Reverse(alias.len()));
        let mentions = open.mentions();
        for (n, (alias, _)) in aliases.iter().enumerate() {
            reply = reply.replace(alias, &format!("\u{1}{n}\u{1}"));
        }
        for (n, (_, words)) in aliases.iter().enumerate() {
            let theirs = |one: &&Mention| one.words.as_deref().is_some_and(|w| words.contains(&w));
            let alias = mentions.iter().find(theirs).map_or("", |one| &one.alias);
            reply = reply.replace(&format!("\u{1}{n}\u{1}"), alias);
        }
        let from = SharedFrom::Project(project.id);
        let title = "Reply to Claude public EN fixture".to_owned();
        let (reply, _) = (vault.receive_reply(&from, title, Some("Claude".into()), &reply))
            .map_err(|e| e.to_string())?;
        w.open_reply(&reply.id, window, cx);
        w.fix_reply_date(1791763200);
        Ok(())
    })??;
    d.capture("saved-reply")
}

/// Document `id` with `names` replaced in it, as a scan would find them.
pub(in crate::workspace::headless_renders) fn replaced(
    vault: &Vault,
    id: &str,
    names: &[(Category, &str, Vec<&str>)],
) -> Result<OpenDocument> {
    let mut open = OpenDocument::open(vault, id).map_err(|e| e.to_string())?;
    let found: Vec<_> = (names.iter())
        .flat_map(|(category, _, words)| words.iter().map(|words| (*words, *category)))
        .collect();
    let (scan, found) = (open.whole(), finds(open.text(), &found));
    let scanned = (open.look())
        .read(
            &scan,
            found,
            Looked::Through,
            &Default::default(),
            &Default::default(),
        )
        .ok_or("the text is the scanned one")?;
    open.take_scan(scanned);
    (open.replace_all(Some(vault), None)).map_err(|e| format!("{:?}", e.why))?;
    open.save(vault).map_err(|e| format!("{:?}", e.why))?;
    Ok(open)
}
