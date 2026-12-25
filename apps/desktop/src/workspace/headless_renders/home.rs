//! Home as the library (#1435): full, narrow, with many Projects, its Add
//! menu, empty and locked; Continue with nothing to review; and the
//! palette searching titles and Project names. They run on a Vault of their
//! own, so earlier scenes' documents don't crowd the strip; the fixture
//! Vault comes back after.
use super::review::restore::replaced;
use super::{Driver, Result, languages};
use mdoc_vault::{
    DocumentOrigin, NewDocument, NewProject, NewReply, ReplyOwner, SourceKind, Vault,
};
use serde_json::json;
use std::{sync::Arc, time::Duration};

pub(super) fn scenes(d: &mut Driver) -> Result<()> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let vault = Vault::open(dir.path().join("vault"), &[7; 32]).map_err(|e| e.to_string())?;
    let project = |name: &str| {
        vault
            .create_project(NewProject {
                name: name.into(),
                colour: None,
                pinned: false,
            })
            .map(|project| project.id)
            .map_err(|e| e.to_string())
    };
    // Oldest first: the newest Project leads the library.
    project("Employment claim")?;
    let smith = project("Smith v Jones")?;
    let lease = project("Lease review")?;
    let document = |title: &str, project: Option<&str>, kind: SourceKind| {
        vault
            .create_document(NewDocument {
                project: project.map(Into::into),
                title: title.into(),
                source_kind: kind,
                origin: DocumentOrigin::Ordinary,
                markdown: format!("# {title}\n"),
            })
            .map(|document| document.id)
            .map_err(|e| e.to_string())
    };
    // Reviewed: it never shows.
    let done = document("Engagement letter", None, SourceKind::Word)?;
    replaced(&vault, &done, &[])?;
    // Oldest to newest, a second apart, so the strip's order is fixed: the
    // oldest is only counted, then the reply, then two documents.
    document("Schedule of works", Some(&lease), SourceKind::Spreadsheet)?;
    std::thread::sleep(Duration::from_millis(1_100));
    vault
        .save_reply(NewReply {
            owner: ReplyOwner::Project(smith.clone()),
            title: "Reply to Witness statement".into(),
            source_app: None,
            markdown: "PERSON_1 confirms the timeline.\n".into(),
        })
        .map_err(|e| e.to_string())?;
    std::thread::sleep(Duration::from_millis(1_100));
    // Same second or not, newest first and by title agree.
    document("Witness statement", Some(&smith), SourceKind::Pdf)?;
    // One title twice: Continue's rows tell them apart by format.
    document("Lease agreement", Some(&lease), SourceKind::Word)?;
    document("Lease agreement", Some(&lease), SourceKind::Pdf)?;
    document(
        "Notes from the first call with the landlord's agent about the deposit",
        None,
        SourceKind::Markdown,
    )?;

    // Earlier scenes' writes land in the fixture Vault before it steps aside.
    flush(d)?;
    let fixture = d.change(move |w, window, cx| {
        let fixture = w.vault.vault().cloned();
        w.restore_vault_for_render(Arc::new(vault));
        w.projects.clear();
        w.load_projects(cx);
        w.show_home(window, cx);
        cx.notify();
        fixture
    })?;
    d.capture("home-strip")?;
    languages::library(d)?;
    // Files over the library: where they go, and files it can't open.
    d.change(|w, _, cx| {
        w.home.hold_drop = true;
        w.home.drop = Some(2);
        cx.notify();
    })?;
    d.capture("home-drop")?;
    d.change(|w, _, cx| {
        w.home.drop = Some(0);
        cx.notify();
    })?;
    d.capture("home-drop-refused")?;
    d.change(|w, _, cx| {
        w.home.hold_drop = false;
        w.home.drop = None;
        cx.notify();
    })?;
    d.resize(720., 480.)?;
    d.capture_with("home-library-narrow", json!({"viewport": [720.0, 480.0]}))?;
    d.resize(super::WIDTH, super::HEIGHT)?;

    d.change(|w, window, cx| {
        w.open_palette(window, cx);
        w.palette_query_for_render("lease", cx);
    })?;
    d.capture_with("palette-search-title", json!({"palette": true}))?;
    d.change(|w, _, cx| w.palette_query_for_render("smith", cx))?;
    d.capture_with("palette-search-project", json!({"palette": true}))?;
    d.change(|w, window, cx| w.close_palette(window, cx))?;

    // Nothing left to review: one reviewed document.
    let empty = Vault::open(dir.path().join("empty"), &[7; 32]).map_err(|e| e.to_string())?;
    let only = empty
        .create_document(NewDocument {
            project: None,
            title: "Engagement letter".into(),
            source_kind: SourceKind::Word,
            origin: DocumentOrigin::Ordinary,
            markdown: "# Engagement letter\n".into(),
        })
        .map_err(|e| e.to_string())?;
    replaced(&empty, &only.id, &[])?;
    d.change(move |w, _, cx| {
        w.restore_vault_for_render(Arc::new(empty));
        w.projects.clear();
        w.load_projects(cx);
        cx.notify();
    })?;
    d.capture("home-strip-empty")?;

    // Nine Projects: two rows, then Show all.
    let many = Vault::open(dir.path().join("many"), &[7; 32]).map_err(|e| e.to_string())?;
    for name in [
        "Probate",
        "Tenancy",
        "Planning appeal",
        "Supplier dispute",
        "Licensing",
        "Employment claim",
        "Smith v Jones",
        "Lease review",
        "Data request",
    ] {
        many.create_project(NewProject {
            name: name.into(),
            colour: None,
            pinned: false,
        })
        .map_err(|e| e.to_string())?;
    }
    d.change(move |w, _, cx| {
        w.restore_vault_for_render(Arc::new(many));
        w.projects.clear();
        w.load_projects(cx);
        cx.notify();
    })?;
    d.capture("home-projects-many")?;
    d.change(|w, window, cx| {
        let at = gpui::point(gpui::px(super::WIDTH - 32.), gpui::px(126.));
        w.open_object_menu(
            crate::workspace::object_menu::MenuOf::HomeAdd,
            at,
            true,
            window,
            cx,
        );
    })?;
    d.capture("home-add-menu")?;
    // Closed as Escape closes it: focus goes back where it was, so the
    // scenes after it start their Tab walk from a control.
    d.change(|w, window, cx| w.close_object_menu(true, window, cx))?;

    // Nothing in the Vault: the drop zone.
    let none = Vault::open(dir.path().join("none"), &[7; 32]).map_err(|e| e.to_string())?;
    d.change(move |w, _, cx| {
        w.restore_vault_for_render(Arc::new(none));
        w.projects.clear();
        w.load_projects(cx);
        cx.notify();
    })?;
    d.capture("home-empty")?;
    languages::empty(d)?;

    // Locked: the title and one line, nothing from the Vault.
    d.change(|w, _, cx| {
        w.vault.opened(crate::workspace::vault::Opening::MayAsk);
        w.projects.clear();
        cx.notify();
    })?;
    d.capture("home-locked")?;

    // The Keychain said no: the same page, with Try again.
    d.change(|w, _, cx| {
        w.vault.opened(crate::workspace::vault::Opening::Key(
            mdoc_store::os_key::KeyError::KeyDenied,
        ));
        cx.notify();
    })?;
    d.capture("home-keychain-denied")?;

    // The first run (#1437): the welcome over a locked Vault, its declined
    // dialog, then its second page and Home with only the sample.
    d.change(|w, window, cx| {
        w.vault.opened(crate::workspace::vault::Opening::MayAsk);
        w.start_welcome(cx);
        window.focus(&w.window.focus, cx);
        // The model not downloaded yet, whatever this machine has.
        if let Some(welcome) = w.welcome.as_mut() {
            welcome.model = 816_000_000;
        }
    })?;
    d.capture("welcome")?;
    // The first-run language group shares its controls with General, but
    // wraps in the narrower welcome column and applies the choice here.
    languages::select(d, "ru")?;
    d.change(|w, window, cx| {
        w.welcome.as_mut().unwrap().languages_open = true;
        window.focus(&w.window.focus, cx);
        cx.notify();
    })?;
    d.capture("welcome-language")?;
    languages::select(d, "en")?;
    d.change(|w, window, cx| {
        window.focus(&w.window.focus, cx);
        // As a declined dialog leaves it: the Vault denied too.
        w.vault.opened(crate::workspace::vault::Opening::Key(
            mdoc_store::os_key::KeyError::KeyDenied,
        ));
        if let Some(welcome) = w.welcome.as_mut() {
            welcome.languages_open = false;
            welcome.denied = true;
        }
        cx.notify();
    })?;
    d.capture("welcome-denied")?;
    let sample = Vault::open(dir.path().join("sample"), &[8; 32]).map_err(|e| e.to_string())?;
    crate::workspace::sample::seed(&sample)?;
    d.change(move |w, window, cx| {
        w.restore_vault_for_render(Arc::new(sample));
        window.focus(&w.window.focus, cx);
        w.projects.clear();
        w.load_projects(cx);
        if let Some(welcome) = w.welcome.as_mut() {
            welcome.page = 2;
            welcome.denied = false;
        }
        cx.notify();
    })?;
    d.capture("welcome-model")?;
    d.change(|w, window, cx| {
        // Leave the welcome just as finish_welcome does. Its controls
        // are no longer in the focus tree on Home.
        w.welcome = None;
        w.show_home(window, cx);
    })?;
    d.capture("home-sample")?;

    // The sample open: its guide in Text, then in For AI.
    d.change(|w, window, cx| {
        let project = w.sample_projects().into_iter().next();
        if let Some(id) = project.and_then(|project| w.sample_document(&project)) {
            w.open_vault_document(id, window, cx)
        }
    })?;
    // Loaded off the main thread: give it real time.
    for _ in 0..600 {
        d.settle()?;
        let ready = d.change(|w, _, cx| {
            (w.active_view()).is_some_and(|view| view.read(cx).lifecycle.ready())
        })?;
        if ready {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let sample = d.change(|w, _, _| w.active_view().unwrap())?;
    let history = d.change(|_, _, cx| sample.read(cx).editor.read(cx).history_id())?;
    d.capture("sample-text")?;
    d.change(|w, window, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.show_replies(window, cx));
    })?;
    d.capture("replies-saved")?;
    super::languages::select(d, "ru")?;
    d.capture("replies-saved-ru")?;
    use mdoc_store::settings::InterfaceSize;
    crate::ui::tokens::set_interface_size(InterfaceSize::Large);
    d.resize(720., 480.)?;
    d.capture_with("replies-saved-large-ru", json!({"viewport":[720.,480.]}))?;
    crate::ui::tokens::set_interface_size(InterfaceSize::Default);
    d.resize(super::WIDTH, super::HEIGHT)?;
    super::languages::select(d, "en")?;
    d.change(|w, window, cx| {
        w.active_view()
            .unwrap()
            .update(cx, |v, cx| v.close_replacements(window, cx));
    })?;
    // Without what the captures' Tab keys typed, it is ready again.
    super::review::undo_to(d, &sample, history)?;
    d.change(|w, window, cx| {
        if let Some(view) = w.active_view() {
            view.update(cx, |v, cx| v.show_for_ai(true, window, cx));
        }
    })?;
    d.capture("sample-for-ai")?;
    // After Copy for AI the guide says what comes next.
    d.change(|w, _, cx| {
        if let Some(view) = w.active_view() {
            view.update(cx, |v, cx| {
                v.copied_for_ai = true;
                v.show_copy_feedback(cx);
            });
        }
    })?;
    d.capture("sample-copied")?;
    // Its guide's last step: the reply, with the real names back.
    d.change(|w, window, cx| {
        let reply = (w.active_view()).and_then(|view| view.read(cx).sample_reply.clone());
        if let Some(reply) = reply {
            w.open_reply(&reply, window, cx);
        }
    })?;
    d.settle()?;
    d.capture("sample-reply")?;
    d.change(|w, window, cx| {
        w.reply_page = None;
        let tab = w.tabs.active();
        w.close_tab(tab, window, cx);
    })?;

    d.change(move |w, _, cx| {
        if let Some(fixture) = fixture {
            w.restore_vault_for_render(fixture);
        }
        w.projects.clear();
        w.load_projects(cx);
        cx.notify();
    })?;
    d.settle()?;
    drop(dir);
    Ok(())
}

/// Write every live view's unsaved text now and wait, for at most ten
/// seconds of real time, until no write is queued or running. No clock is
/// advanced: a write never waits on a timer once queued.
fn flush(d: &mut Driver) -> Result<()> {
    d.change(|w, window, cx| w.autosave_all(window, cx))?;
    let mut pending = Vec::new();
    for _ in 0..100 {
        d.cx.run_until_parked();
        pending = d.change(|w, _, cx| {
            let ids: Vec<u64> = w.tabs.iter().map(|tab| tab.id()).collect();
            ids.into_iter()
                .filter(|id| w.write_pending_for(*id, cx))
                .collect::<Vec<_>>()
        })?;
        if pending.is_empty() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(format!(
        "home scenes: writes of live views {pending:?} still pending after 10 s"
    ))
}
