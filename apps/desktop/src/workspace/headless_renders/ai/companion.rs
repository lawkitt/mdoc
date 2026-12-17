//! The companion window: nothing shared; a
//! Project shared with documents in each state; the latest reply hidden,
//! then shown with the pointer over it; a review request with its
//! proposals hidden, then shown with the pointer over them, Ready after
//! Replace all, and one only mdoc can finish; and empty. Each is
//! drawn on a stage of the usual size at the top right, as it sits under
//! the menu bar item, from content as the window reads it, with public,
//! synthetic names; no status item, panel or blur is involved.
use crate::workspace::headless_renders::{Driver, HEIGHT, Result, WIDTH, shelf};
use crate::{
    ai::companion::{COMPANION_WIDTH, CompanionView},
    ui::style::Theme,
    workspace::{
        CompanionContent, Workspace,
        ai::companion::{
            CompanionDocument, CompanionProject, CompanionProposal, CompanionReply,
            CompanionReview, ReviewStep,
        },
    },
};
use gpui::{App, Entity, Render, Window, div, prelude::*, px, size};
use serde_json::{Value, json};
use std::{cell::Cell, rc::Rc, time::Duration};

/// The companion as it sits on screen, for renders only.
pub(in crate::workspace::headless_renders) struct Stage {
    companion: Entity<CompanionView>,
    theme: Rc<Cell<Theme>>,
    height: f32,
}

impl Stage {
    /// What every companion screen shows unless its scene says otherwise
    /// (ADR 0128): what is shared, named, and nothing restored or proposed.
    pub(in crate::workspace::headless_renders) fn resting(&self) -> Value {
        json!({
            "companion": true,
            "shared": PROJECT,
            "reply_shown": false,
            "review": null,
            "proposals_shown": false,
        })
    }

    pub(in crate::workspace::headless_renders) fn state(&self, cx: &App) -> Value {
        let view = self.companion.read(cx);
        let content = view.content();
        json!({
            "companion": true,
            "shared": content.shared.as_ref().map(|project| project.name.clone()),
            "documents": content.documents.as_ref().ok().map(|documents| {
                documents.iter().map(|d| json!({"label": d.label, "state": d.state})).collect::<Vec<_>>()
            }),
            "reply": content.reply.is_some(),
            "reply_shown": view.reply_shown(),
            "review": content.review.as_ref().map(|review| review.label.clone()),
            "review_step": content.review.as_ref().map(|review| match &review.step {
                ReviewStep::Proposals(_) => "proposals",
                ReviewStep::Replacing(_) => "replacing",
                ReviewStep::Ready => "ready",
                ReviewStep::InMdoc(_) => "in-mdoc",
            }),
            "proposals_shown": view.proposals_shown(),
            "rows": content.rows.len(),
        })
    }
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let theme = self.theme.get();
        let p = theme.pdf_style();
        // The panel's corners and shadow are the system's on screen; an
        // opaque ground stands in for the blur behind it.
        div().size_full().bg(theme.sidebar_bg()).child(
            div()
                .absolute()
                .top(px(6.))
                .right(px(160.))
                .w(px(COMPANION_WIDTH))
                .h(px(self.height))
                .rounded(px(12.))
                .border_1()
                .border_color(p.border)
                .shadow_lg()
                .overflow_hidden()
                .bg(p.bg)
                .child(self.companion.clone()),
        )
    }
}

const PROJECT: &str = "Petrova v Northwind";

fn project() -> CompanionProject {
    CompanionProject {
        id: "c".repeat(32),
        name: PROJECT.into(),
    }
}

fn document(n: usize, label: &str, state: &str) -> CompanionDocument {
    CompanionDocument {
        id: format!("{:032x}", 0xd0 + n),
        label: label.into(),
        ready: state == "Ready",
        state: state.into(),
        only_names: state.contains("not replaced"),
    }
}

/// A shared Project with a document in each state.
fn documents() -> Vec<CompanionDocument> {
    vec![
        document(0, "Services Agreement", "Ready"),
        document(1, "Witness statement", "Ready"),
        document(2, "Document 3", "Needs review · 2 names not replaced"),
        document(3, "Document 4", "Needs review · Changed since review"),
        document(4, "Document 5", "Needs review · Not reviewed"),
    ]
}

fn reply() -> CompanionReply {
    CompanionReply {
        id: "e".repeat(32),
        from: "Claude".into(),
        restored: "Anna Petrova may end the services agreement with Northwind Traders Ltd \
                   on 30 days' written notice under clause 9. Boris Ivanov signs for \
                   Northwind Traders Ltd, so the notice goes to him at \
                   boris.ivanov@example.com.\n\nNothing in the witness statement changes \
                   this."
            .into(),
        saved: false,
        saving: false,
        failed: false,
    }
}

fn content(shared: bool, rows: bool) -> CompanionContent {
    CompanionContent {
        running: true,
        shared: shared.then(project),
        documents: Ok(if shared { documents() } else { Vec::new() }),
        reply: None,
        review: None,
        rows: if rows {
            shelf::documents(false).0
        } else {
            Vec::new()
        },
        drag_hint: false,
    }
}

/// Where the pointer rests while a scene is captured.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hover {
    Nothing,
    Reply,
    Proposals,
}

/// Capture `name` with the companion showing `content` on the stage, the
/// pointer resting on `hover`, as `expected`.
fn stage(
    d: &mut Driver,
    name: &str,
    content: CompanionContent,
    hover: Hover,
    expected: Value,
) -> Result<()> {
    let workspace = d
        .window
        .downcast::<Workspace>()
        .ok_or("the workspace window")?;
    let theme = d.change(|w, _, _| w.theme_cell())?;
    let height = crate::ai::companion::height(&content);
    let window =
        d.cx.open_window(size(px(WIDTH), px(HEIGHT)), |window, cx| {
            let companion = cx.new(|cx| {
                let mut view = CompanionView::new(workspace, content, window, cx);
                view.freeze();
                view
            });
            cx.new(|_| Stage {
                companion,
                theme,
                height,
            })
        })
        .map_err(|e| e.to_string())?;
    let workspace_window = d.window;
    d.window = window.into();
    let result = rest_on(d, window, hover).and_then(|()| d.capture_with(name, expected));
    d.cx.update_window(d.window, |_, window, _| window.remove_window())
        .map_err(|e| e.to_string())?;
    d.window = workspace_window;
    result
}

/// Rest the pointer on `hover` until what it hides shows.
fn rest_on(d: &mut Driver, window: gpui::WindowHandle<Stage>, hover: Hover) -> Result<()> {
    if hover == Hover::Nothing {
        return Ok(());
    }
    // Paint once, so its place is known.
    d.settle()?;
    window
        .update(&mut d.cx, |stage, window, cx| {
            let view = stage.companion.read(cx);
            let center = match hover {
                Hover::Reply => view.reply_center().ok_or("the reply")?,
                _ => view.proposals_center().ok_or("the proposals")?,
            };
            window.simulate_mouse_move(center, cx);
            Ok::<_, String>(())
        })
        .map_err(|e| e.to_string())??;
    d.cx.advance_clock(Duration::from_millis(100));
    let shown = window
        .update(&mut d.cx, |stage, _, cx| {
            let view = stage.companion.read(cx);
            match hover {
                Hover::Reply => view.reply_shown(),
                _ => view.proposals_shown(),
            }
        })
        .map_err(|e| e.to_string())?;
    if !shown {
        return Err("what the pointer rests on did not show".into());
    }
    Ok(())
}

/// "Document 3" asked for by Claude, at `step`.
fn review(step: ReviewStep) -> CompanionContent {
    let mut content = content(true, false);
    content.review = Some(CompanionReview {
        document: format!("{:032x}", 0xd2),
        from: "Claude".into(),
        label: "Document 3".into(),
        step,
        opens: true,
    });
    content
}

/// A review at `step`, its proposals shown or not.
fn reviewing(step: &str, proposals_shown: bool) -> Value {
    json!({"review": "Document 3", "review_step": step, "proposals_shown": proposals_shown})
}

/// What Document 3's review proposes, with public, synthetic names.
fn proposals() -> Vec<CompanionProposal> {
    [
        ("Anna Petrova", "PERSON_1", 3),
        ("Northwind Traders Ltd", "ORG_1", 2),
        ("boris.ivanov@example.com", "EMAIL_1", 1),
    ]
    .into_iter()
    .map(|(original, alias, mentions)| CompanionProposal {
        original: original.into(),
        alias: alias.into(),
        mentions,
    })
    .collect()
}

pub(in crate::workspace::headless_renders) fn scenes(d: &mut Driver) -> Result<()> {
    let mut nothing = content(false, true);
    nothing.reply = Some(reply());
    stage(
        d,
        "companion-nothing-shared",
        nothing,
        Hover::Nothing,
        json!({"shared": null}),
    )?;
    stage(
        d,
        "companion-shared",
        content(true, true),
        Hover::Nothing,
        json!({}),
    )?;
    let mut replied = content(true, false);
    replied.reply = Some(reply());
    // The restored reply, and a review's proposals, which are names, show
    // only with the pointer over them.
    stage(
        d,
        "companion-reply-hidden",
        replied.clone(),
        Hover::Nothing,
        json!({}),
    )?;
    stage(
        d,
        "companion-reply-shown",
        replied,
        Hover::Reply,
        json!({"reply_shown": true}),
    )?;
    let proposed = review(ReviewStep::Proposals(proposals()));
    stage(
        d,
        "companion-review",
        proposed.clone(),
        Hover::Nothing,
        reviewing("proposals", false),
    )?;
    stage(
        d,
        "companion-review-proposals-shown",
        proposed,
        Hover::Proposals,
        reviewing("proposals", true),
    )?;
    let mut ready = review(ReviewStep::Ready);
    if let Ok(documents) = ready.documents.as_mut() {
        documents[2] = document(2, "Document 3", "Ready");
    }
    stage(
        d,
        "companion-review-ready",
        ready,
        Hover::Nothing,
        reviewing("ready", false),
    )?;
    let left = ReviewStep::InMdoc("Needs review · 2 names not replaced".into());
    stage(
        d,
        "companion-review-in-mdoc",
        review(left),
        Hover::Nothing,
        reviewing("in-mdoc", false),
    )?;
    stage(
        d,
        "companion-empty",
        content(false, false),
        Hover::Nothing,
        json!({"shared": null}),
    )
}
