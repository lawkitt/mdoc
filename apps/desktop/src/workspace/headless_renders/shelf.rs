//! The menu bar shelf: ready and not-ready
//! rows with prose previews, Project labels and the drag hint; the applied
//! demos and their "N replaced" hovered; a row's "Copied"; the
//! first-close note; the empty shelf and the locked shelf; every row that
//! is not ready with its step, and a Copy for AI refused on one.
//! The shelf is drawn on a stage window of the usual size, at the top right
//! as it sits under the menu bar item; no status item or native popup (nor
//! its blur) is involved.
use super::{Driver, HEIGHT, Result, WIDTH, expect::ensure};
use crate::{
    review::{scan::finds, shown::Shown},
    shelf::shelf_ui::{NOTE_HEIGHT, NOTE_WIDTH, NoteView, ShelfContent, ShelfView},
    shelf::{About, ShelfDocument, ShelfKey},
    ui::style::Theme,
    workspace::{ClipboardSource, ProjectLink, Workspace},
};
use gpui::{AnyView, App, Entity, Render, Window, div, prelude::*, px, size};
use mdoc_pii::Category;
use mdoc_session::open::{Choice, Looked, OpenDocument, Reach};
use mdoc_store::document_id::VaultId;
use mdoc_vault::Vault;
use serde_json::{Value, json};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, SystemTime},
};

/// The popup as it sits on screen, for renders only.
pub(super) struct Stage {
    popup: AnyView,
    shelf: Option<Entity<ShelfView>>,
    theme: Rc<Cell<Theme>>,
    width: f32,
    height: f32,
}

impl Stage {
    /// What every shelf shows unless its scene says otherwise: no "Copied",
    /// and the Vault open.
    pub(super) fn resting(&self) -> Value {
        match self.shelf {
            Some(_) => json!({"copied": null, "clipboard_locked": false}),
            None => json!({}),
        }
    }

    pub(super) fn state(&self, cx: &App) -> Value {
        let Some(shelf) = &self.shelf else {
            return json!({
                "shelf_note": true,
                "title": crate::shelf::shelf_ui::NOTE_TITLE,
                "text": crate::shelf::shelf_ui::NOTE_TEXT,
            });
        };
        let shelf = shelf.read(cx);
        let content = shelf.content(cx);
        json!({
            "shelf": true,
            "rows": content.documents.iter().map(|d| json!({
                "title": d.display_title(),
                "state": d.state(),
                "step": d.step().map(crate::review::refusal::Step::label),
                "preview": d.preview.as_ref().map(|p| p.text.clone()),
                "replaced": d.replaced_count(),
                "names": d.names_count(),
            })).collect::<Vec<_>>(),
            "copied": shelf.copied(cx),
            "refused": shelf.refused(cx),
            "drag_hint": content.drag_hint,
            "source_line": shelf.source_line(),
            "clipboard_locked": shelf.clipboard_locked(cx),
        })
    }
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let theme = self.theme.get();
        let p = theme.pdf_style();
        // The window's corners and shadow are the system's on screen; an
        // opaque ground stands in for the blur behind the shelf.
        div().size_full().bg(theme.sidebar_bg()).child(
            div()
                .absolute()
                .top(px(6.))
                .right(px(160.))
                .w(px(self.width))
                .h(px(self.height))
                .rounded(px(12.))
                .border_1()
                .border_color(p.border)
                .shadow_lg()
                .overflow_hidden()
                .bg(p.bg)
                .child(self.popup.clone()),
        )
    }
}

/// 12 October 2026 plus `hours`: a fixed past day, so rows read the same.
fn at(hours: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_791_763_200 + hours * 3600)
}

/// What a shelf's documents are made of: a Vault of their own, which goes with
/// it.
struct Shelf {
    vault: Vault,
    project: ProjectLink,
    _dir: tempfile::TempDir,
}

/// A document of [`Shelf`]: its real words, and the names replaced in it. What
/// `asked` finds is still to decide.
struct Letter<'a> {
    /// The tab it is open in.
    tab: Option<u64>,
    title: &'a str,
    text: &'a str,
    names: &'a [(&'a str, Category)],
    asked: &'a [(&'a str, Category)],
    member: bool,
    edited: SystemTime,
}

impl Shelf {
    fn new() -> Result<Self> {
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let vault = Vault::open(dir.path().join("vault"), &[9; 32]).map_err(|e| e.to_string())?;
        let project = vault
            .create_project(mdoc_vault::NewProject {
                name: "Petrova v Northwind".into(),
                colour: None,
                pinned: false,
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            vault,
            project: ProjectLink {
                id: project.id,
                name: project.name,
            },
            _dir: dir,
        })
    }

    fn source(&self) -> ClipboardSource {
        ClipboardSource::Project {
            id: self.project.id.clone(),
            name: "PERSON_1 v ORG_2".into(),
        }
    }

    /// `letter` with its names replaced, and what the user does then.
    fn open(
        &self,
        letter: &Letter,
        then: impl FnOnce(&mut OpenDocument, &Vault) -> Result<()>,
    ) -> Result<ShelfDocument> {
        let project = letter.member.then(|| self.project.clone());
        let made = self
            .vault
            .create_document(mdoc_vault::NewDocument {
                project: project.as_ref().map(|project| project.id.clone()),
                title: letter.title.into(),
                source_kind: mdoc_vault::SourceKind::Markdown,
                origin: mdoc_vault::DocumentOrigin::Ordinary,
                markdown: letter.text.into(),
            })
            .map_err(|e| e.to_string())?;
        let mut open = OpenDocument::open(&self.vault, &made.id).map_err(|e| e.to_string())?;
        scan(&mut open, letter.names)?;
        (open.replace_all(Some(&self.vault), None)).map_err(|e| format!("{:?}", e.why))?;
        if !letter.asked.is_empty() {
            scan(&mut open, letter.asked)?;
        }
        open.asks();
        then(&mut open, &self.vault)?;
        open.asks();
        let shown = Shown::of(&mut open, 0);
        let id = VaultId::parse(&made.id).ok_or("the document's id")?;
        let about = About {
            key: letter.tab.map_or(ShelfKey::Document(id), ShelfKey::Tab),
            title: letter.title,
            project,
            edited: letter.edited,
            checking: false,
            neutral: &|| "Document".into(),
        };
        let row = ShelfDocument::of(&open, &shown, about);
        row.ok_or_else(|| format!("no row for {}", letter.title))
    }
}

/// As if a scan of all of it had found `names`.
fn scan(open: &mut OpenDocument, names: &[(&str, Category)]) -> Result<()> {
    let (whole, found) = (open.whole(), finds(open.text(), names));
    let (lists, skip) = (Default::default(), Default::default());
    let scanned = (open.look())
        .read(&whole, found, Looked::Through, &lists, &skip)
        .ok_or("the text is the scanned one")?;
    match open.take_scan(scanned) {
        true => Ok(()),
        false => Err("the scan was not taken".into()),
    }
}

fn nothing(_: &mut OpenDocument, _: &Vault) -> Result<()> {
    Ok(())
}

/// Ready and not-ready documents, three of them in one public, synthetic
/// Project. Only their pseudonymized text ever reaches a row.
pub(super) fn documents(locked: bool) -> Result<(Vec<ShelfDocument>, ClipboardSource)> {
    let shelf = Shelf::new()?;
    let anna = ("Anna Petrova", Category::Person);
    let firm = ("Northwind Traders Ltd", Category::Organization);
    let boris = ("Boris Ivanov", Category::Person);
    // Page furniture and a heading come first; the preview starts at the
    // prose, with its Markdown hidden.
    let ready = "— 1 —\n\n# Services Agreement\n\nPage 1 of 5\n\nThis **agreement** between \
                 Anna Petrova and Northwind Traders Ltd sets out the services, fees and term of \
                 the engagement, and the _notice_ either may give.\n\nBoris Ivanov signs for \
                 Northwind Traders Ltd.\n";
    let letters = [
        Letter {
            tab: Some(1),
            title: "Anna Petrova services agreement.md",
            text: ready,
            names: &[anna, firm, boris],
            asked: &[],
            member: true,
            edited: at(14),
        },
        Letter {
            tab: Some(3),
            title: "Meeting notes 12 October.md",
            text: "Minutes of the meeting held with Anna Petrova on the revised payment schedule.\n",
            names: &[anna],
            asked: &[],
            member: false,
            edited: at(13),
        },
        Letter {
            tab: Some(2),
            title: "Draft memo.md",
            text: "Anna Petrova asked Mr Hart and Leeds Audit LLP to review the draft.\n",
            names: &[anna],
            asked: &[
                ("Mr Hart", Category::Person),
                ("Leeds Audit LLP", Category::Organization),
            ],
            member: true,
            edited: at(12),
        },
        // The Vault locked: documents no tab shows are not listed.
        Letter {
            tab: None,
            title: "Anna Petrova notice",
            text: "Anna Petrova gives notice to Northwind Traders Ltd under clause 9 and 10.\n",
            names: &[anna, firm],
            asked: &[("clause 9", Category::Other)],
            member: true,
            edited: at(9),
        },
    ];
    let shown = letters.iter().take(if locked { 3 } else { 4 });
    let rows = shown.map(|letter| shelf.open(letter, nothing));
    Ok((rows.collect::<Result<_>>()?, shelf.source()))
}

/// One row in each state that is not ready, each with its step: names still to
/// decide, one kept in a Project, and one where no alias can stand.
fn refusals() -> Result<(Vec<ShelfDocument>, ClipboardSource)> {
    let shelf = Shelf::new()?;
    let anna = ("Anna Petrova", Category::Person);
    let boris = ("Boris Ivanov", Category::Person);
    let names = [anna];
    let letter = |n: u64, title, asked, text| Letter {
        tab: (n == 0).then_some(2),
        title,
        text,
        names: &names,
        asked,
        member: true,
        edited: at(14 - n),
    };
    let notice = "Anna Petrova gives notice to Boris Ivanov under clause 9.\n";
    let half = "**Anna Petrova of 12 Harbour Street**, Leeds signed the lease.\n";
    let rows = vec![
        shelf.open(&letter(0, "Draft memo.md", &[boris], notice), nothing)?,
        shelf.open(
            &letter(1, "Witness statement", &[boris], notice),
            |open, vault| {
                let asked = open
                    .mentions()
                    .into_iter()
                    .find(|one| one.words.as_deref() == Some(boris.0));
                let (at, reach) = (asked.ok_or("Boris")?.at, Reach::This);
                (open.leave(Some(vault), Choice { at, reach }, false))
                    .map(drop)
                    .map_err(|e| format!("{:?}", e.why))
            },
        )?,
        shelf.open(
            &letter(
                2,
                "Lease schedule",
                &[("12 Harbour Street**, Leeds", Category::Address)],
                half,
            ),
            nothing,
        )?,
    ];
    Ok((rows, shelf.source()))
}

/// The settlement demos as applied.
fn demos() -> Result<Vec<ShelfDocument>> {
    let shelf = Shelf::new()?;
    let demos = [
        (
            "Settlement agreement.md",
            include_str!("../../../../../docs/product-media/Settlement agreement.md"),
            include_str!("../../../../../tests/fixtures/restore/claude-en/identities.json"),
        ),
        (
            "Соглашение об урегулировании.md",
            include_str!("../../../../../docs/product-media/Соглашение об урегулировании.md"),
            include_str!("../../../../../tests/fixtures/restore/claude-ru/identities.json"),
        ),
    ];
    let mut documents = Vec::new();
    for (index, (title, text, names)) in demos.into_iter().enumerate() {
        let names: Vec<Value> = serde_json::from_str(names).map_err(|e| e.to_string())?;
        let mut found: Vec<(&str, Category)> = Vec::new();
        for one in &names {
            let category = Category::ALL
                .into_iter()
                .find(|c| Some(c.token()) == one["category"].as_str())
                .ok_or("demo category")?;
            let words = one["originals"].as_array().ok_or("demo originals")?;
            found.extend(words.iter().filter_map(|w| Some((w.as_str()?, category))));
        }
        let letter = Letter {
            tab: Some(10 + index as u64),
            title,
            text,
            names: &found,
            asked: &[],
            member: false,
            edited: at(14 - index as u64),
        };
        documents.push(shelf.open(&letter, nothing)?);
    }
    Ok(documents)
}

fn content(documents: Vec<ShelfDocument>, source: ClipboardSource) -> ShelfContent {
    ShelfContent {
        documents,
        sources: vec![source.clone()],
        source: Some(source),
        update: None,
        drag_hint: true,
    }
}

/// Only ready rows copy or drag and show a preview, of prose without
/// Markdown syntax or an original (ADR 0084). The first-close note has no
/// rows.
fn rows(state: &Value) -> Result<()> {
    if state["shelf_note"] == true {
        return Ok(());
    }
    for row in state["rows"].as_array().ok_or("the shelf has no rows")? {
        let title = row["title"].as_str().ok_or("a row has no title")?;
        ensure(!title.ends_with(".md"), format!("the title {title}"))?;
        let preview = row["preview"].as_str();
        ensure(
            preview.is_some() == (row["state"] == "ready"),
            format!("{title} is {}, its preview {preview:?}", row["state"]),
        )?;
        for hidden in ["**", "_notice_", "#", "Page 1", "Anna", "Northwind"] {
            ensure(
                !preview.is_some_and(|preview| preview.contains(hidden)),
                format!("{title} shows {hidden}: {preview:?}"),
            )?;
        }
    }
    Ok(())
}

/// Capture `name` with a popup, built in its own window, on the stage, as
/// `expected`.
fn stage(
    d: &mut Driver,
    name: &str,
    (width, height): (f32, f32),
    hover: Option<usize>,
    expected: Value,
    popup: impl FnOnce(
        gpui::WindowHandle<Workspace>,
        Rc<Cell<Theme>>,
        &mut Window,
        &mut App,
    ) -> (AnyView, Option<Entity<ShelfView>>)
    + 'static,
) -> Result<()> {
    let workspace = d
        .window
        .downcast::<Workspace>()
        .ok_or("the workspace window")?;
    let theme = d.change(|w, _, _| w.theme_cell())?;
    let window =
        d.cx.open_window(size(px(WIDTH), px(HEIGHT)), |window, cx| {
            let (popup, shelf) = popup(workspace, theme.clone(), window, cx);
            cx.new(|_| Stage {
                popup,
                shelf,
                theme,
                width,
                height,
            })
        })
        .map_err(|e| e.to_string())?;
    let workspace_window = d.window;
    d.window = window.into();
    let result =
        hover_count(d, window, hover).and_then(|()| d.capture_checked(name, expected, rows));
    d.cx.update_window(d.window, |_, window, _| window.remove_window())
        .map_err(|e| e.to_string())?;
    d.window = workspace_window;
    result
}

/// Rest the pointer on row `row`'s "N replaced" until its breakdown shows.
fn hover_count(
    d: &mut Driver,
    window: gpui::WindowHandle<Stage>,
    row: Option<usize>,
) -> Result<()> {
    let Some(row) = row else {
        return Ok(());
    };
    // Paint once, so the count's place is known.
    d.settle()?;
    window
        .update(&mut d.cx, |stage, window, cx| {
            let center = stage
                .shelf
                .as_ref()
                .and_then(|shelf| shelf.read(cx).count_center(row, cx))
                .ok_or("the row's count")?;
            window.simulate_mouse_move(center, cx);
            Ok::<_, String>(())
        })
        .map_err(|e| e.to_string())??;
    d.cx.advance_clock(Duration::from_millis(600));
    Ok(())
}

fn shelf(
    d: &mut Driver,
    name: &str,
    content: ShelfContent,
    copied: Option<usize>,
    expected: Value,
) -> Result<()> {
    shelf_hovering(d, name, content, copied, None, expected)
}

/// The shelf with Copy for AI refused on row `row`, as ⌘C on it does.
fn shelf_refused(d: &mut Driver, name: &str, content: ShelfContent, row: usize) -> Result<()> {
    let height = content.height();
    stage(
        d,
        name,
        (crate::shelf::menu_bar::SHELF_WIDTH, height),
        None,
        json!({}),
        move |workspace, _, window, cx| {
            let shelf = cx.new(|cx| ShelfView::new(workspace, content, window, cx));
            shelf.update(cx, |view, cx| view.copy(row, window, cx));
            (shelf.clone().into(), Some(shelf))
        },
    )
}

fn shelf_hovering(
    d: &mut Driver,
    name: &str,
    content: ShelfContent,
    copied: Option<usize>,
    hover: Option<usize>,
    expected: Value,
) -> Result<()> {
    let height = content.height();
    stage(
        d,
        name,
        (crate::shelf::menu_bar::SHELF_WIDTH, height),
        hover,
        expected,
        move |workspace, _, window, cx| {
            let shelf = cx.new(|cx| {
                let mut view = ShelfView::new(workspace, content, window, cx);
                if let Some(row) = copied {
                    view.show_copied(row, cx);
                }
                view
            });
            (shelf.clone().into(), Some(shelf))
        },
    )
}

pub(super) fn scenes(d: &mut Driver) -> Result<()> {
    let states = json!([
        {"state": "ready"},
        {"state": "ready"},
        {"state": "2 places left to review"},
        {},
    ]);
    let (rows, source) = documents(false)?;
    shelf(
        d,
        "shelf",
        content(rows, source.clone()),
        None,
        json!({"rows": states}),
    )?;
    let (rows, refusal_source) = refusals()?;
    let mut not_ready = content(rows, refusal_source.clone());
    not_ready.drag_hint = false;
    shelf(d, "shelf-refusals", not_ready, None, json!({}))?;
    let (rows, _) = refusals()?;
    let mut refused = content(rows, refusal_source);
    refused.drag_hint = false;
    shelf_refused(d, "shelf-refused", refused, 0)?;
    for (name, hover) in [("shelf-demos", None), ("shelf-demos-count", Some(0))] {
        let mut demos = content(demos()?, source.clone());
        demos.drag_hint = false;
        shelf_hovering(d, name, demos, None, hover, json!({}))?;
    }
    let (rows, _) = documents(false)?;
    let mut copied = content(rows, source.clone());
    copied.drag_hint = false;
    shelf(
        d,
        "shelf-copied",
        copied,
        Some(0),
        json!({"rows": states, "copied": 0}),
    )?;
    stage(
        d,
        "shelf-note",
        (NOTE_WIDTH, NOTE_HEIGHT),
        None,
        json!({"title": if cfg!(windows) {
            "mdoc is still in the system tray."
        } else {
            "mdoc is still in the menu bar."
        }}),
        |workspace, theme, window, cx| {
            let note = cx.new(|cx| NoteView::new(workspace, theme, window, cx));
            (note.into(), None)
        },
    )?;
    shelf(
        d,
        "shelf-empty",
        content(Vec::new(), source),
        None,
        json!({"rows": []}),
    )?;
    // Locked as on a launch whose quiet probe could not read the key: open
    // tabs still show; the clipboard buttons ask to unlock.
    d.change(|w, _, _| {
        w.vault.opened(crate::workspace::vault::Opening::MayAsk);
        w.projects.clear();
    })?;
    let (rows, source) = documents(true)?;
    // A locked Vault lists open tabs only.
    let expected = json!({"rows": [{}, {}, {}], "clipboard_locked": true});
    shelf(d, "shelf-locked", content(rows, source), None, expected)
}
