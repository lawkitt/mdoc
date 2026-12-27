//! The AI project in the window, with "AI connector
//! (preview)" on: the share prompt after an AI app asked, the indicator
//! with the Project shared (the sidebar's foot and the Project page's
//! chip), the badge after a delivery and its Reply page,
//! and the Project page's AI activity. The AI app's calls go
//! through the connector's own handler, with no listener; notifications
//! go to a recorder. It leaves the setting off and the fixture as it found
//! it.
use crate::workspace::headless_renders::{Driver, Result};
use crate::workspace::{
    ai::deliveries::Notifier,
    ai::project::Arrived,
    projects::project_page::{Place, Segment},
};
use mdoc_mcp::wire::{self, Answer, Call, Kind, Request};
use serde_json::{Value, json};

/// AI app `app` makes `call`; the window hears of it as its poll would.
fn call(d: &mut Driver, app: &str, call: Call) -> Result<Answer> {
    d.change(|w, window, cx| {
        let running = w.ai.connector.as_ref().ok_or("the connector runs")?;
        let answer = running.call(&Request {
            v: wire::VERSION,
            app: app.into(),
            call,
        });
        w.poll_ai_connector(window, cx);
        Ok(answer)
    })?
}

/// On the Project page.
fn on_page() -> Value {
    json!({"project_page": true})
}

/// Captured with no control focused, so no focus ring shows.
fn capture(d: &mut Driver, name: &str, expected: Value) -> Result<()> {
    d.change(|w, window, cx| window.focus(&w.window.focus, cx))?;
    d.capture_with(name, expected)
}

pub(in crate::workspace::headless_renders) fn preview(d: &mut Driver, on: bool) -> Result<()> {
    d.change(|w, window, cx| {
        if let Some(preferences) = w.window.preferences.borrow_mut().current.as_mut() {
            preferences.ai_connector.preview = on;
        }
        w.refresh_ai_connector(window, cx);
    })?;
    d.settle()
}

pub(in crate::workspace::headless_renders) fn scenes(d: &mut Driver, project: &str) -> Result<()> {
    // Where the window was, to go back there after.
    let was = d.change(|w, _, cx| (w.project_ui.page.is_some(), w.showing_home(cx)))?;
    let sidebar = d.change(|w, window, cx| {
        let shown = w.sidebar.visible();
        w.sidebar.restore(true, Some(true));
        w.show_project_page(project, Place::Header, window, cx);
        window.focus(&w.window.focus, cx);
        shown
    })?;
    let (notifier, notes) = Notifier::recording();
    let os_notifier =
        d.change(|w, _, _| std::mem::replace(&mut w.ai.deliveries.notifier, notifier))?;
    preview(d, true)?;
    // A Ready member for the AI app to read.
    let witness = d.change(|w, _, _| -> Result<String> {
        let vault = w.vault.vault().cloned().ok_or("fixture Vault")?;
        let witness = (vault.documents_in(Some(project)).into_iter())
            .find(|summary| summary.title == "Witness statement")
            .ok_or("the fixture's witness statement")?;
        crate::workspace::headless_renders::review::restore::replaced(&vault, &witness.id, &[])?;
        Ok(witness.id)
    })??;
    // Claude asks with nothing shared: the prompt, this Project first.
    call(d, "claude-ai", Call::ListDocuments)?;
    capture(d, "ai-share-prompt", on_page())?;
    d.change(|w, _, cx| {
        if let Some(project) = w.ai.project.take_choice() {
            w.share_with_ai(&project, cx);
        }
    })?;
    capture(d, "ai-project-shared", on_page())?;
    // Reads and a delivery, then the page's AI activity.
    let read = || Call::GetDocument {
        doc_id: witness.clone(),
        part: None,
    };
    call(d, "claude-ai", read())?;
    let delivered = call(
        d,
        "claude-ai",
        Call::Deliver {
            kind: Kind::Reply,
            title: Some("Public statement summary".into()),
            read: vec![witness.clone()],
            markdown: "The statement is public.".into(),
        },
    )?;
    // The delivery's badge in the Library, then its Reply page, as its
    // notification's click opens it (without bringing the window forward).
    if notes.borrow().len() != 1 {
        return Err("the delivery's notification".into());
    }
    capture(d, "ai-delivery-badge", on_page())?;
    d.change(|w, _, cx| {
        w.sidebar.restore(false, Some(false));
        cx.notify();
    })?;
    capture(d, "sidebar-delivery-rail", on_page())?;
    d.change(|w, _, cx| {
        w.sidebar.restore(true, Some(true));
        cx.notify();
    })?;
    d.settle()?;
    // Stop elsewhere while the Library's Stop button has keyboard focus.
    d.change(|w, window, cx| window.focus(&w.sidebar_controls.stop_sharing_focus, cx))?;
    d.settle()?;
    d.change(|w, _, cx| w.stop_sharing_with_ai(cx))?;
    d.capture_with("sidebar-delivery-after-stop", on_page())?;
    // The Project's menu offers to share it again.
    d.change(|w, window, cx| {
        let of = crate::workspace::object_menu::MenuOf::Project(project.into());
        let at = gpui::point(gpui::px(520.), gpui::px(200.));
        w.open_object_menu(of, at, false, window, cx);
    })?;
    d.capture_with("ai-project-menu", on_page())?;
    d.change(|w, window, cx| w.close_object_menu(true, window, cx))?;
    d.change(|w, _, cx| w.share_with_ai(project, cx))?;
    let Answer::Ok(wire::Done::Delivered { reply, .. }) = &delivered else {
        return Err("the delivery".into());
    };
    let reply = reply.clone();
    d.change(|w, window, cx| w.open_arrived(&Arrived::Reply(reply), window, cx))?;
    d.settle()?;
    capture(d, "ai-reply-delivered", json!({}))?;
    d.change(|w, window, cx| w.show_project_page(project, Place::Header, window, cx))?;
    call(d, "openai-chatgpt", read())?;
    call(d, "openai-chatgpt", read())?;
    d.change(|w, _, cx| w.show_project_segment(Segment::Activity, cx))?;
    capture(d, "project-page-activity", on_page())?;
    d.change(|w, _, cx| {
        w.sidebar.restore(false, Some(false));
        cx.notify();
    })?;
    capture(d, "ai-project-rail", on_page())?;
    // As it was: the delivered reply gone, the member not Ready, the
    // setting off and the sidebar as it was.
    d.change(|w, _, cx| -> Result<()> {
        let vault = w.vault.vault().cloned().ok_or("fixture Vault")?;
        if let Answer::Ok(wire::Done::Delivered { reply, .. }) = delivered {
            vault.delete_reply(&reply).map_err(|e| e.to_string())?;
        }
        w.show_project_segment(Segment::Documents, cx);
        w.sidebar.restore(sidebar, Some(sidebar));
        Ok(())
    })??;
    d.change(|w, window, cx| match was {
        (true, _) => {}
        (false, true) => w.show_home(window, cx),
        (false, false) => w.activate(w.tabs.active(), window, cx),
    })?;
    preview(d, false)?;
    d.change(|w, _, _| w.ai.deliveries.notifier = os_notifier)
}
