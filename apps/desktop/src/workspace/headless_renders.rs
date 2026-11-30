//! The headless renders, in dev builds only: every screen drawn offscreen,
//! light and dark, with its Tab walk and frame costs. TestPlatform owns
//! every window: no native window, application event loop, activation,
//! clipboard or OS prompt is used.
//!
//! Scenes live in one module per feature; `scenarios` runs them in order, in
//! each theme. Every screen a scene captures is listed in
//! `tests/headless_screens.txt`.
//!
//! `just headless-renders <dir>` (macOS and Windows) builds the dev binary
//! with the `headless-renders` feature and writes light and dark PNGs, Tab
//! walks and frame costs into `<dir>`, which must be new and whose parent
//! must exist. `<glob>[,<glob>...]` after it draws only the screens whose names
//! match (`*`, `?`): the whole story still runs, and every other screen's Tab
//! presses with it, so a picture is the one a full run draws; the focus-ring
//! pairs are a full run's only. `--tab-steps <screen>[,<screen>...]`, last, adds a
//! picture of each Tab step on drawn screens. Release builds have no runner, even with the feature on. It
//! uses `HeadlessAppContext` with native text shaping (Core Text,
//! DirectWrite): the headless Metal renderer on macOS; on Windows a test-only
//! DirectX 11 WARP device with offscreen textures and staging readback, and
//! no `WindowsPlatform`, HWND, swap chain or DirectComposition target. It can
//! run while someone uses the desktop.
//!
//! Each run makes and removes a temporary profile, redirects the app data and
//! cache paths before building app state, injects a temporary Vault and
//! refuses OS key access (no Keychain, no DPAPI). The Vault's new ids
//! follow each scene's name, not chance, so a Project's colour and a
//! tie's order are the same in every run. It reads only public
//! fixtures, never the real profile, clipboard or installed models, and
//! downloads nothing: every app HTTP entry point rejects requests. The
//! integration test (`tests/headless_renders.rs`) checks the files and the
//! profile cleanup; on macOS it runs the child under `sandbox-exec`, denying
//! the real profile, the update cache and the network, and on Windows it
//! fails if the child owns any top-level HWND. On Windows this is application
//! isolation, not an OS boundary: no ACL, AppContainer or firewall policy, so
//! a new unguarded native filesystem or network call would not be denied.
//!
//! Output: `summary.json` (schema version 2) and `light/`, `dark/` with one
//! PNG per screen (2200 × 1520, 1100 × 760 points at 2×), the focus-ring
//! pairs and, for a screen `--tab-steps` names, a folder of Tab-step PNGs.
//! Each record lists the baseline PNG and ordered `tab_order` entries with a
//! run-local `focus_id` (not stable across runs), `key_contexts` and input
//! cost; only a named screen's entries have `png` and `raster_readback_ms`
//! (in version 1 every entry did). `cycle_to` indexes the first repeated focus and `truncated` flags the 128-press limit. These are
//! real Tab keystrokes, so the editor may indent and a panel may keep Tab in
//! its own loop; F6 regions are separate. `focus_rings` pairs check that only
//! the 2 px accent outline changes. `frames` records each settle or Tab
//! frame's CPU `layout_paint_ms`, and `raster_readback_ms` the GPU render and
//! readback, PNG encoding excluded, with no pass or fail budget. PNGs encode
//! on one background thread with a one-image queue (no encoder processes),
//! which must finish before the summary is written.
//!
//! CI sets `MDOC_HEADLESS_ARTIFACTS` to a new folder and uploads it; locally
//! the output stays temporary unless that variable names a new folder. The
//! images establish neither native input, IME, accessibility nor display
//! presentation.
mod ai;
mod document;
mod encoder;
mod home;
mod palette;
mod projects;
mod refusals;
mod review;
mod settings;
mod shelf;
mod sidebar;
mod ui;
mod vault;

use super::{Workspace, app_actions::bind as bind_app_actions};
use crate::{bind_all_keys, review::CompareMode};
use gpui::{Context, HeadlessAppContext, Keystroke, Window, prelude::*, px, size};
use image::ImageEncoder;
use mdoc_store::session_store::{Session, ThemeChoice};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;
const WIDTH: f32 = 1100.;
const HEIGHT: f32 = 760.;
const MAX_TABS: usize = 128;

struct Driver {
    cx: HeadlessAppContext,
    window: gpui::AnyWindowHandle,
    /// This theme's output directory.
    out: PathBuf,
    /// One record per captured screen, in capture order.
    records: Vec<Value>,
    frames: Vec<Value>,
    focus_rings: Vec<Value>,
    /// The screens this run draws, when it names some.
    globs: Option<Globs>,
    /// The screens whose Tab steps are drawn to PNGs too.
    tab_steps: Vec<String>,
    /// PNG encoding overlaps the next frames on a background thread.
    pngs: encoder::Encoder,
}

impl Driver {
    /// Paired images of the same state: only keyboard focus changes. The
    /// contract test checks pixels, including that the control keeps its fill.
    /// A subset run draws no pair: globs name screens.
    fn focus_pair(&mut self, name: &str, target: gpui::FocusHandle) -> Result<()> {
        let out = self.out.clone();
        let rest = format!("focus-{name}-rest.png");
        let focused = format!("focus-{name}.png");
        self.change(|w, window, cx| window.focus(&w.window.focus, cx))?;
        self.settle()?;
        if self.globs.is_none() {
            self.png(&out.join(&rest))?;
        }
        self.change(|_, window, cx| window.focus(&target, cx))?;
        self.settle()?;
        if self.globs.is_none() {
            self.png(&out.join(&focused))?;
            self.focus_rings
                .push(json!({"control": name, "rest": rest, "focused": focused}));
        }
        Ok(())
    }

    fn change<R>(
        &mut self,
        f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> Result<R> {
        self.window
            .downcast::<Workspace>()
            .expect("workspace window")
            .update(&mut self.cx, f)
            .map_err(|e| e.to_string())
    }

    fn draw(&mut self, phase: &str) -> Result<()> {
        let start = Instant::now();
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })
            .map_err(|e| e.to_string())?;
        self.frames.push(
            json!({"phase": phase, "layout_paint_ms": start.elapsed().as_secs_f64() * 1000.}),
        );
        Ok(())
    }

    fn settle(&mut self) -> Result<()> {
        for _ in 0..3 {
            self.tick();
            self.draw("settle")?;
        }
        Ok(())
    }

    /// One step of settling, not drawn.
    fn tick(&mut self) {
        self.cx.run_until_parked();
        self.cx.advance_clock(Duration::from_millis(25));
    }

    /// Resize the window; each capture records the size it was taken at.
    fn resize(&mut self, width: f32, height: f32) -> Result<()> {
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.resize(size(px(width), px(height)));
                window.bounds_changed(cx);
            })
            .map_err(|e| e.to_string())?;
        self.settle()
    }

    fn key(&mut self, key: &str) -> Result<()> {
        self.cx
            .update_window(self.window, |_, window, cx| {
                let keystroke =
                    Keystroke::parse_with_os(key, cx.platform_info().os).expect("valid keystroke");
                window.dispatch_keystroke(keystroke, cx);
            })
            .map_err(|e| e.to_string())?;
        self.cx.run_until_parked();
        Ok(())
    }

    fn png(&mut self, path: &Path) -> Result<f64> {
        let start = Instant::now();
        let image = self
            .cx
            .capture_screenshot(self.window)
            .map_err(|e| e.to_string())?;
        let ms = start.elapsed().as_secs_f64() * 1000.;
        self.pngs.write(path, image)?;
        Ok(ms)
    }

    /// What `capture` leaves for the scenes after it, with nothing recorded:
    /// the same Tab presses and the same time on the clock, since they move
    /// the focus, indent the text and let timed work (saves, toasts) run.
    /// Between presses only the frame the next Tab needs is drawn.
    fn replay(&mut self) -> Result<()> {
        self.settle()?;
        let mut seen = HashSet::new();
        for _ in 0..MAX_TABS {
            self.key("tab")?;
            self.draw("tab")?;
            for _ in 0..3 {
                self.tick();
            }
            let focus = self
                .cx
                .update_window(self.window, |_, window, cx| {
                    window.focused(cx).map(|f| format!("{f:?}"))
                })
                .map_err(|e| e.to_string())?;
            if !seen.insert(focus) {
                break;
            }
        }
        Ok(())
    }

    /// Settles, records the screen's state, its PNG and its Tab walk. A
    /// screen outside a subset run is replayed instead.
    fn capture(&mut self, name: &str) -> Result<()> {
        if self
            .globs
            .as_ref()
            .is_some_and(|globs| !globs.matches(name))
        {
            return self.replay();
        }
        let out = self.out.clone();
        eprintln!(
            "Rendering {}/{name}",
            out.file_name().unwrap().to_string_lossy()
        );
        self.frames.clear();
        self.settle()?;
        let state = if self.window.downcast::<Workspace>().is_some() {
            self.change(|w, _, cx| {
                let project = w.project_ui.page.as_ref().and_then(|page| w.projects.project(page.id()));
                let members = project.map(|project| w.members(&project.id).into_iter().map(|(document, _)| {
                        let tab = w.find_document(&mdoc_store::document_id::DocumentId::Vault(document), None, cx);
                        let mentions = tab.and_then(|tab| w.tabs.get(tab)?.view()).map(|view| {
                            let review = view.read(cx).pii.review();
                            project.mapping.exported().iter().map(|identity| {
                                review.identity_by_alias(&identity.alias)
                                    .map_or(0, |id| review.identity_count(id))
                            }).collect::<Vec<_>>()
                        });
                        json!({"open": tab.is_some(), "mentions": mentions})
                    }).collect::<Vec<_>>());
                let mut state = json!({
                    "home": w.showing_home(cx),
                    "sidebar_expanded": w.sidebar.visible(),
                    "sidebar_width": w.sidebar.width(),
                    "back_enabled": w.navigation_target(true, cx).is_some(),
                    "forward_enabled": w.navigation_target(false, cx).is_some(),
                    "back_label": w.navigation_label(true, cx),
                    "forward_label": w.navigation_label(false, cx),
                    "palette": w.palette.palette.is_some(),
                    "shortcuts": w.palette.shortcuts.is_some(),
                    "settings": w.settings.read(cx).open,
                    "settings_category": w.settings.read(cx).category().label(),
                    "settings_theme_choice": w.settings.read(cx).selected_theme(),
                    "appearance_in_view": w.settings.read(cx).appearance_in_view(),
                    "settings_scroll_cues": w.settings.read(cx).open.then(|| w.settings.read(cx).scroll_cues()),
                    "theme_choice": match w.window.theme_choice {
                        ThemeChoice::System => "system",
                        ThemeChoice::Light => "light",
                        ThemeChoice::Dark => "dark",
                    },
                    "dictionary": w.settings.read(cx).dictionary.is_some(),
                    "project_list": w.project_ui.list_open,
                    "project_page": w.project_ui.page.is_some(),
                    "project_page_documents": members.as_ref().map(Vec::len),
                    "project_page_names": project.map(|project| project.mapping.exported().len()),
                    "move_toast": w.project_ui.toast.as_ref().map(|toast| toast.text.clone()),
                    "project_page_members": members,
                    "project_rename": w.project_ui.renaming.is_some(),
                    "project_categories": w.project_ui.page.as_ref().is_some_and(|page| page.categories()),
                    "keychain_explainer": w.keychain.explainer,
                    "folder_sheet": w.project_ui.folder_sheets.sheet().map(|s| s.primary_label()),
                    "folder_sheet_ticked": w.project_ui.folder_sheets.sheet().map(|s| s.ticked_count()),
                    "find_replace": w.active_view().is_some_and(|v| v.read(cx).search.open()),
                    "reply_view": w.active_view().is_some_and(|v| v.read(cx).compare.as_ref().is_some_and(|c| c.mode == CompareMode::Reply)),
                    "reply_unresolved": w.active_view().map(|v| v.read(cx)).filter(|v| v.reply.exists()).map(|v| v.reply.restored().unresolved.len()),
                    "decision_history": w.active_view().is_some_and(|v| v.read(cx).history.open),
                    // Counts only: labels name originals, which What you
                    // did never writes to disk.
                    "decisions": w.active_view().map(|v| {
                        use mdoc_pii::decisions::EntryState;
                        let v = v.read(cx);
                        let path = v.editor.read(cx).history_path();
                        let count = |wanted: EntryState| {
                            v.pii.decisions().rows(&path).filter(|(_, state)| *state == wanted).count()
                        };
                        json!({
                            "done": count(EntryState::Done),
                            "undone": count(EntryState::Undone),
                            "past_limit": count(EntryState::PastLimit),
                        })
                    }),
                    "merge_hints": w.active_view().map_or(0, |v| v.read(cx).pii.review().merge_hints().len()),
                    "scanning": w.active_view().is_some_and(|v| v.read(cx).pii.scanning()),
                    "import_note": w.active_view().and_then(|v| v.read(cx).session.warning.clone()),
                    "left_out": w.active_view().and_then(|v| v.read(cx).left_out()),
                    // The Source header's toggles, and the rail or markers.
                    "source_toggles": w.active_view().and_then(|v| v.read(cx).preview.pdf().cloned()).map(|pdf| {
                        pdf.read(cx).header_toggles().iter().map(|t| json!({"label": t.label.to_string(), "on": t.on})).collect::<Vec<_>>()
                    }),
                    "comment_rail": w.active_view().and_then(|v| {
                        let v = v.read(cx);
                        let shown = v.preview.comment_rail()?.read(cx).shown();
                        let rail = v.preview.pdf()?.read(cx).layout().rail_width > 0.;
                        Some(json!({"shown": shown, "rail": rail}))
                    }),
                    "ocr_consent": w.active_view().is_some_and(|v| {
                        let v = v.read(cx);
                        v.lifecycle.source_only() && v.import.ocr_required().is_some()
                    }),
                });
                // The "Not copied" notice and its step (#1209).
                state["copy_refusal"] = json!(w.active_view().and_then(|v| v.read(cx).copy_refusal.clone()).map(|refusal| json!({
                    "reason": refusal.reason,
                    "step": refusal.step.map(crate::review::refusal::Step::label),
                })));
                state
            })?
        } else if let Some(stage) = self.window.downcast::<shelf::Stage>() {
            self.cx
                .update(|cx| stage.read(cx).map(|stage| stage.state(cx)))
                .map_err(|e| e.to_string())?
        } else if let Some(stage) = self.window.downcast::<ai::companion::Stage>() {
            self.cx
                .update(|cx| stage.read(cx).map(|stage| stage.state(cx)))
                .map_err(|e| e.to_string())?
        } else {
            json!({"model_comparison": true})
        };
        let viewport = self
            .cx
            .update_window(self.window, |_, window, _| window.viewport_size())
            .map_err(|e| e.to_string())?;
        let raster_ms = self.png(&out.join(format!("{name}.png")))?;
        let pictured = self.tab_steps.iter().any(|screen| screen == name);
        if pictured {
            std::fs::create_dir(out.join(name)).map_err(|e| e.to_string())?;
        }
        let mut seen = HashMap::new();
        let mut sequence = Vec::new();
        let mut cycle = None;
        for step in 0..MAX_TABS {
            let start = Instant::now();
            self.key("tab")?;
            let input_ms = start.elapsed().as_secs_f64() * 1000.;
            self.draw("tab")?;
            // Focus reveal defers the scroll until after prepaint. Let that
            // scroll and its resulting layout settle, pictured or not, so a
            // picture changes no state or timing after it.
            self.settle()?;
            let (focus, contexts) = self
                .cx
                .update_window(self.window, |_, window, cx| {
                    (
                        window.focused(cx).map(|f| format!("{f:?}")),
                        format!("{:?}", window.context_stack()),
                    )
                })
                .map_err(|e| e.to_string())?;
            let first = seen.insert(focus.clone(), step);
            let mut entry =
                json!({"focus_id": focus, "key_contexts": contexts, "input_ms": input_ms});
            if pictured {
                let file = format!("{name}/tab-{step:03}.png");
                entry["raster_readback_ms"] = json!(self.png(&out.join(&file))?);
                entry["png"] = json!(file);
            }
            sequence.push(entry);
            if let Some(first) = first {
                cycle = Some(first);
                break;
            }
        }
        self.records.push(
            json!({"screen": name, "state": state, "png": format!("{name}.png"), "raster_readback_ms": raster_ms,
            "viewport": [f32::from(viewport.width), f32::from(viewport.height)],
            "tab_order": sequence, "cycle_to": cycle, "truncated": cycle.is_none(), "frames": self.frames}),
        );
        Ok(())
    }
}

fn write_png(path: &Path, image: &image::RgbaImage) -> Result<()> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    image::codecs::png::PngEncoder::new_with_quality(
        std::io::BufWriter::new(file),
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Sub,
    )
    .write_image(
        image.as_raw(),
        image.width(),
        image.height(),
        image::ExtendedColorType::Rgba8,
    )
    .map_err(|e| e.to_string())
}

/// Use the existing public annotation corpus directly, without a detector or
/// model download. Offsets are UTF-8 byte ranges in the unmarked document.
fn fixture() -> Result<(String, Vec<mdoc_pii::Detection>)> {
    let corpus: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/pseudonymization/corpus.json"
    ))
    .map_err(|e| e.to_string())?;
    let annotated = corpus[0]["annotated"]
        .as_str()
        .ok_or("missing annotated fixture")?;
    let re = regex::Regex::new(r"⟦([^|]+)\|([^⟧]+)⟧").map_err(|e| e.to_string())?;
    let mut text = String::new();
    let mut detections = Vec::new();
    let mut end = 0;
    for m in re.captures_iter(annotated) {
        let whole = m.get(0).unwrap();
        text.push_str(&annotated[end..whole.start()]);
        let start = text.len();
        text.push_str(&m[2]);
        detections.push(mdoc_pii::Detection {
            range: start..text.len(),
            category: mdoc_pii::Category::ALL
                .into_iter()
                .find(|c| c.token() == &m[1])
                .ok_or("unknown fixture category")?,
            score: 1.,
            recognizer: mdoc_pii::Recognizer::Model,
        });
        end = whole.end();
    }
    text.push_str(&annotated[end..]);
    Ok((text, detections))
}

/// Every scene in order. Later scenes build on earlier state: the fixture
/// document, its review and its Project.
/// Each scene's new Vault ids follow its call, from its start, so a
/// screen added in one scene leaves every other scene's ids, and the
/// colours and order they pick, as they were (#1339).
macro_rules! scene {
    ($call:expr) => {{
        mdoc_vault::seed_ids_for_renders(stringify!($call));
        $call
    }};
}

fn scenarios(d: &mut Driver, path: &Path, detections: &[mdoc_pii::Detection]) -> Result<()> {
    let view = scene!(sidebar::navigation::scenes(d, path))?;
    scene!(review::scenes(d, &view, detections))?;
    scene!(settings::scenes(d))?;
    scene!(settings::ai_connector::scenes(d))?;
    scene!(palette::scenes(d))?;
    scene!(document::search::scenes(d, &view))?;
    scene!(review::before_after(d, &view))?;
    scene!(review::applied_alias(d, &view))?;
    scene!(review::restore::reply_view(d, &view))?;
    scene!(document::notes::scenes(d, &view))?;
    scene!(document::decisions::scenes(d, &view))?;
    let project = scene!(projects::scenes(d))?;
    scene!(sidebar::tree::scenes(d, &project))?;
    scene!(projects::folder_sheet::scenes(d, path, &project))?;
    scene!(ai::project::scenes(d, &project))?;
    scene!(ai::ask::scenes(d, &project))?;
    scene!(projects::delete(d, project))?;
    scene!(projects::new_project::scenes(d))?;
    scene!(ui::scenes(d))?;
    scene!(document::comparison::scenes(d, &view))?;
    scene!(document::import::scenes(d))?;
    scene!(review::restore::saved_reply(d))?;
    scene!(document::notes::promoted(d))?;
    scene!(document::comments::scenes(d))?;
    scene!(document::pdf_source::scenes(d))?;
    scene!(document::pdf_source::encrypted(d))?;
    scene!(document::pdf_source::unlocked(d))?;
    scene!(document::pdf_source::locked(d))?;
    scene!(document::docx_source::scenes(d))?;
    scene!(review::merge_hint(d))?;
    scene!(review::long_counts(d))?;
    scene!(review::restore::share_leftover(d))?;
    scene!(refusals::scenes(d))?;
    scene!(review::scanning(d))?;
    scene!(home::scenes(d))?;
    scene!(sidebar::narrow::scenes(
        d,
        &view,
        path.parent().ok_or("fixture folder")?
    ))?;
    scene!(vault::repeated_import(
        d,
        path.parent().ok_or("fixture folder")?
    ))?;
    scene!(vault::original_missing(d))?;
    scene!(vault::unavailable_home(d))?;
    scene!(vault::recovery_key(d))?;
    scene!(ai::companion::scenes(d))?;
    // Last: it leaves the Vault locked.
    scene!(shelf::scenes(d))
}

/// The file that marks a folder as a render profile: only a folder that
/// carries it is ever swept.
const PROFILE_MARKER: &str = ".mdoc-render-profile";

/// A run's profile folder: the fixed one while this run holds its lock,
/// else a new random one beside it. Dropping it removes the folder, then
/// lets the lock go.
struct Profile {
    path: PathBuf,
    /// The random folder, when this run couldn't take the fixed one.
    random: Option<tempfile::TempDir>,
    /// The fixed name's lock, when this run holds it.
    lock: Option<std::fs::File>,
}

impl Profile {
    /// The lock sits beside `fixed` and is never removed. A run holds it
    /// from before it looks at the folder until the folder is gone. So,
    /// while holding it:
    /// - a folder at `fixed` that carries the marker is a stopped run's,
    ///   and goes; one without the marker isn't a profile, and stays, and
    ///   this run takes a random name;
    /// - a staging folder a stopped run left beside it goes;
    /// - the new profile is made, marked, in a staging folder and renamed
    ///   to `fixed`, so a stop at any point leaves a marked folder or none.
    ///
    /// While another run holds the lock: a random name, and the screens
    /// that show it differ. Any other error with the lock is reported.
    fn claim(fixed: &Path) -> std::io::Result<Self> {
        let parent = fixed
            .parent()
            .ok_or_else(|| std::io::Error::other("no parent"))?;
        let name = fixed
            .file_name()
            .ok_or_else(|| std::io::Error::other("no name"))?
            .to_string_lossy()
            .into_owned();
        let lock_path = fixed.with_extension("lock");
        let at_lock = |e: std::io::Error| {
            std::io::Error::new(e.kind(), format!("{}: {e}", lock_path.display()))
        };
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_path)
            .map_err(at_lock)?;
        let random = |why: &str| -> std::io::Result<Self> {
            eprintln!(
                "{} {why}, so this run's profile has a random name",
                fixed.display()
            );
            let dir = tempfile::tempdir_in(parent)?;
            Ok(Self {
                path: dir.path().to_path_buf(),
                random: Some(dir),
                lock: None,
            })
        };
        match lock.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => return random("is in use"),
            Err(std::fs::TryLockError::Error(e)) => return Err(at_lock(e)),
        }
        let staging_prefix = format!(".{name}-");
        for entry in std::fs::read_dir(parent)?.flatten() {
            let path = entry.path();
            let stale_staging = entry
                .file_name()
                .to_string_lossy()
                .starts_with(&staging_prefix);
            if stale_staging && path.join(PROFILE_MARKER).is_file() {
                let _ = std::fs::remove_dir_all(&path);
            }
        }
        if fixed.exists() {
            if !fixed.join(PROFILE_MARKER).is_file() {
                return random("isn't a render profile");
            }
            std::fs::remove_dir_all(fixed)?;
        }
        let staging = tempfile::Builder::new()
            .prefix(&staging_prefix)
            .tempdir_in(parent)?;
        std::fs::write(staging.path().join(PROFILE_MARKER), "")?;
        std::fs::rename(staging.keep(), fixed)?;
        Ok(Self {
            path: fixed.to_path_buf(),
            random: None,
            lock: Some(lock),
        })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        // The fixed folder goes while the lock is still held; a random one
        // goes with its TempDir.
        if self.lock.is_some() {
            let _ = std::fs::remove_dir_all(&self.path);
        }
        drop(self.random.take());
        drop(self.lock.take());
    }
}

/// What follows `--headless-renders`.
#[derive(Debug)]
struct Arguments {
    /// The new output folder.
    out: PathBuf,
    /// The screens to draw; `None` draws every screen.
    globs: Option<Globs>,
    /// The screens whose Tab steps are drawn too.
    tab_steps: Vec<String>,
}

/// Patterns of screen names: `*` is any run of characters, `?` is one.
#[derive(Clone, Debug)]
struct Globs(Vec<regex::Regex>);

impl Globs {
    /// Comma-separated globs, each of which must match a listed screen.
    fn parse(globs: &str) -> Result<Self> {
        let parsed = globs.split(',').map(|glob| {
            let glob = glob.trim();
            let pattern = regex::escape(glob).replace(r"\*", ".*").replace(r"\?", ".");
            let pattern = regex::Regex::new(&format!("^{pattern}$")).map_err(|e| e.to_string())?;
            if !listed().any(|name| pattern.is_match(name)) {
                return Err(format!(
                    "no screen in tests/headless_screens.txt matches {glob:?}"
                ));
            }
            Ok(pattern)
        });
        Ok(Self(parsed.collect::<Result<_>>()?))
    }

    fn matches(&self, name: &str) -> bool {
        self.0.iter().any(|glob| glob.is_match(name))
    }
}

/// Every screen's name.
fn listed() -> impl Iterator<Item = &'static str> {
    include_str!("../../tests/headless_screens.txt")
        .lines()
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

impl Arguments {
    /// A name or glob that finds no listed screen is refused here, before
    /// anything is drawn. So is a `--tab-steps` screen outside the globs: a
    /// screen that isn't drawn has no steps to draw.
    fn parse(args: &[OsString]) -> Result<Self> {
        let (out, globs, names) = match args {
            [out] => (out, None, None),
            [out, flag, names] if flag == "--tab-steps" => (out, None, Some(names)),
            [out, globs] => (out, Some(globs), None),
            [out, globs, flag, names] if flag == "--tab-steps" => (out, Some(globs), Some(names)),
            _ => return Err(crate::app::text::RENDERS_USAGE.into()),
        };
        let flag = |arg: &OsString| arg.to_string_lossy().starts_with("--");
        if flag(out) || globs.is_some_and(flag) {
            return Err(crate::app::text::RENDERS_USAGE.into());
        }
        let globs = globs
            .map(|globs| Globs::parse(globs.to_str().ok_or("the globs are not UTF-8")?))
            .transpose()?;
        let mut tab_steps = Vec::new();
        if let Some(names) = names {
            let names = names.to_str().ok_or("--tab-steps is not UTF-8")?;
            for name in names.split(',').map(str::trim) {
                if !listed().any(|listed| listed == name) {
                    return Err(format!(
                        "--tab-steps: no screen {name:?} in tests/headless_screens.txt"
                    ));
                }
                if globs.as_ref().is_some_and(|globs| !globs.matches(name)) {
                    return Err(format!("--tab-steps: no glob matches {name:?}"));
                }
                tab_steps.push(name.to_owned());
            }
        }
        Ok(Self {
            out: out.into(),
            globs,
            tab_steps,
        })
    }
}

pub(crate) fn run(args: &[OsString]) -> Result<()> {
    let Arguments {
        out,
        globs,
        tab_steps,
    } = Arguments::parse(args)?;
    let out = out.as_path();
    // One profile name in every run, as scenes show paths inside it (the AI
    // connector's files): a random one changed those screens (#1339). Not
    // #1368's name, which older builds still use without the lock.
    let fixed = std::env::temp_dir().join("mdoc-render-profile");
    // Refuse existing output, so stale pictures cannot masquerade as a successful run.
    std::fs::create_dir(out).map_err(|e| format!("create {}: {e}", out.display()))?;
    // Output inside the profile would be swept with it: compared through
    // the file system, so another case or a link can't slip past.
    let real = |path: &Path| std::fs::canonicalize(path).ok();
    if let (Some(out_real), Some(fixed_real)) = (real(out), real(&fixed))
        && out_real.starts_with(&fixed_real)
    {
        return Err(format!("{} is inside the render profile", out.display()));
    }
    let profile = Profile::claim(&fixed).map_err(|e| e.to_string())?;
    mdoc_store::app_paths::isolate(profile.path().to_path_buf()).map_err(|e| e.to_string())?;
    let data_directory = mdoc_store::app_paths::data_local_dir().ok_or("missing data directory")?;
    let cache_directory = mdoc_store::app_paths::cache_dir().ok_or("missing cache directory")?;
    if !data_directory.starts_with(profile.path()) || !cache_directory.starts_with(profile.path()) {
        return Err("headless profile escaped temporary directory".into());
    }
    // Exercise both OS-key entry points before building app state. Both must
    // refuse without touching the OS key store or any profile file.
    for result in [
        mdoc_store::os_key::vault_key(true).map(|_| ()),
        mdoc_store::os_key::vault_key(false).map(|_| ()),
    ] {
        if !matches!(result, Err(mdoc_store::os_key::KeyError::KeysDisabled)) {
            return Err("OS key guard is not active".into());
        }
    }
    // An earlier build's cases folder, its key and its recents: no path
    // below may touch them (#1091 Decision 2).
    let mdoc = data_directory.join("mdoc");
    vault::old_cases::fill(&mdoc)?;
    let old = vault::old_cases::Snapshot::take(&mdoc)?;
    let network_probe = mdoc_import::model_download::fetch(
        "https://invalid.invalid/headless-network-probe",
        1,
        "",
        &profile.path().join("never-downloaded"),
        &mdoc_import::model_download::Progress::default(),
    );
    if !matches!(
        network_probe,
        Err(mdoc_import::model_download::DownloadError::NetworkDisabled)
    ) {
        return Err("network guard is not active".into());
    }
    #[cfg(target_os = "macos")]
    let text_system = gpui_platform::current_platform(true).text_system();
    #[cfg(target_os = "windows")]
    let text_system = gpui_windows::headless_text_system().map_err(|e| e.to_string())?;
    let (text, detections) = fixture()?;
    let path = profile.path().join("Services Agreement.md");
    let mut screens = Vec::new();
    let mut focus_rings = Vec::new();
    for (theme, tag) in [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")] {
        // The fixture saves itself as scenes edit it: each theme starts
        // from the public text.
        std::fs::write(&path, &text).map_err(|e| e.to_string())?;
        mdoc_vault::seed_ids_for_renders(tag);
        let mut cx = HeadlessAppContext::with_platform(text_system.clone(), Arc::new(()), || {
            #[cfg(target_os = "macos")]
            {
                gpui_platform::current_headless_renderer()
            }
            #[cfg(target_os = "windows")]
            {
                gpui_windows::DirectXHeadlessRenderer::new().map(|renderer| {
                    Some(Box::new(renderer) as Box<dyn gpui::PlatformHeadlessRenderer>)
                })
            }
        });
        cx.update(|cx| {
            cx.set_reduce_motion(true);
            bind_all_keys(cx);
            bind_app_actions(cx);
        });
        let window = cx
            .open_window(size(px(WIDTH), px(HEIGHT)), |window, cx| {
                cx.new(|cx| {
                    let mut workspace = Workspace::empty(window, cx);
                    let vault =
                        mdoc_vault::Vault::open(profile.path().join(tag).join("vault"), &[3; 32])
                            .expect("temporary Vault");
                    vault
                        .create_project(mdoc_vault::NewProject {
                            name: "Public fixture".into(),
                            colour: None,
                            pinned: false,
                        })
                        .expect("temporary fixture Project");
                    workspace.use_vault(vault);
                    workspace.restore(
                        Session {
                            theme_choice: theme,
                            ..Session::default()
                        },
                        window,
                        cx,
                    );
                    workspace.install_prompts(cx);
                    // The first-Project nudge shows only in its own scene.
                    let _ = workspace.update_general(|g| g.recovery_key_nudge_dismissed = true, cx);
                    workspace
                })
            })
            .map_err(|e| e.to_string())?;
        let dir = out.join(tag);
        std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
        let mut d = Driver {
            cx,
            window: window.into(),
            out: dir,
            records: Vec::new(),
            frames: Vec::new(),
            focus_rings: Vec::new(),
            globs: globs.clone(),
            tab_steps: tab_steps.clone(),
            pngs: encoder::Encoder::new()?,
        };
        d.change(|w, window, cx| {
            w.window.theme_choice = theme;
            w.apply_theme(window, cx);
            w.show_home(window, cx);
            window.focus(w.focus_regions.home(), cx);
        })?;
        scenarios(&mut d, &path, &detections)?;
        vault::cut_over::run(
            &mut d,
            &profile.path().join(tag).join("vault"),
            profile.path(),
        )?;
        old.check(&mdoc)?;
        for mut record in d.records.drain(..) {
            record["theme"] = json!(tag);
            screens.push(record);
        }
        for mut record in d.focus_rings.drain(..) {
            record["theme"] = json!(tag);
            focus_rings.push(record);
        }
        // No summary can pass while an encoder is still writing or has failed.
        d.pngs.finish()?;
    }
    // DOCX fixture previews remove their backing directories off-thread.
    // Both TestWindow contexts have dropped before this cleanup barrier.
    mdoc_import::docx_preview::shutdown_workers();
    old.check(&mdoc)?;
    let renderer = if cfg!(target_os = "windows") {
        "headless-directx-warp"
    } else {
        "headless-metal"
    };
    let summary = json!({"schema_version": 2, "platform": std::env::consts::OS, "renderer": renderer, "viewport": [WIDTH, HEIGHT],
        "profile_directory": profile.path(), "screens": screens, "focus_rings": focus_rings,
        "isolation": {"data_directory": data_directory, "cache_directory": cache_directory,
            "os_keys_disabled": true, "network_requests_disabled": true},
        "timing_scope": "CPU layout/paint and synchronous GPU raster/readback measured separately; PNG encoding excluded",
        "tab_scope": "Actual Tab dispatch until first repeated focus handle, or 128 presses. Focus IDs are run-local; a screen --tab-steps names has a PNG of each step. A cycle can be a local panel loop, not whole-window coverage."});
    std::fs::write(
        out.join("summary.json"),
        serde_json::to_vec_pretty(&summary).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    println!("Headless renders: {}", out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Arguments, PROFILE_MARKER, Profile, listed};
    use std::{ffi::OsString, path::Path};

    fn parse(args: &[&str]) -> Result<Arguments, String> {
        let args: Vec<_> = args.iter().map(OsString::from).collect();
        Arguments::parse(&args)
    }

    /// The listed screens a run with `args` draws.
    fn drawn(args: &[&str]) -> Vec<&'static str> {
        let globs = parse(args).unwrap().globs;
        listed()
            .filter(|name| globs.as_ref().is_none_or(|globs| globs.matches(name)))
            .collect()
    }

    /// A glob matches a whole name, every glob must match one, and no glob
    /// draws every screen.
    #[test]
    fn globs_choose_the_listed_screens_a_run_draws() {
        assert_eq!(drawn(&["out"]).len(), listed().count());
        assert_eq!(drawn(&["out", "--tab-steps", "home"]), drawn(&["out"]));
        assert_eq!(drawn(&["out", "home"]), ["home"]);
        assert_eq!(drawn(&["out", "hom?, find-*"]), ["home", "find-replace"]);
        let settings = drawn(&["out", "*settings*"]);
        assert!(settings.contains(&"settings-general") && !settings.contains(&"home"));
        for unmatched in [
            "no-such-*",
            "home,no-such-*",
            "home,",
            "",
            "settings",
            "[h]ome",
        ] {
            let error = parse(&["out", unmatched]).unwrap_err();
            assert!(error.contains("no screen"), "{unmatched}: {error}");
        }
    }

    /// No Tab-step picture unless the flag names a listed screen, which a
    /// subset run must draw.
    #[test]
    fn tab_steps_are_only_for_the_drawn_screens_the_flag_names() {
        let steps = |args: &[&str]| parse(args).map(|args| args.tab_steps);
        assert_eq!(parse(&["out"]).unwrap().out, Path::new("out"));
        assert_eq!(steps(&["out"]), Ok(vec![]));
        assert_eq!(
            steps(&["out", "--tab-steps", "home, settings-general"]),
            Ok(vec!["home".into(), "settings-general".into()])
        );
        assert_eq!(
            steps(&["out", "home,review", "--tab-steps", "home"]),
            Ok(vec!["home".into()])
        );
        let error = steps(&["out", "review", "--tab-steps", "home"]).unwrap_err();
        assert!(error.contains("no glob matches"), "{error}");
        for unlisted in ["no-such-screen", "home,", "", "hom*"] {
            let error = steps(&["out", "--tab-steps", unlisted]).unwrap_err();
            assert!(error.contains("no screen"), "{error}");
        }
        for misuse in [
            &[][..],
            &["out", "--tab-steps"],
            &["out", "home", "review"],
            &["out", "--tab-steps", "home", "home"],
            &["--tab-steps", "home"],
            &["--tab-steps"],
            &["--tab-steps", "--tab-steps", "home"],
            &["out", "--tabs"],
        ] {
            let error = steps(misuse).unwrap_err();
            assert!(error.contains("usage:"), "{misuse:?}: {error}");
        }
    }

    fn marked(dir: &Path) {
        std::fs::create_dir_all(dir.join("light")).unwrap();
        std::fs::write(dir.join(PROFILE_MARKER), "").unwrap();
        std::fs::write(dir.join("light").join("left.txt"), "stale").unwrap();
    }

    /// A stopped run's marked folder goes, and the run takes the fixed
    /// name. While a run holds it, another takes a random name and leaves
    /// the held one as it is. Once the first run ends, the name is free.
    #[test]
    fn a_stale_profile_goes_and_a_held_one_stays() {
        let temp = tempfile::tempdir().unwrap();
        let fixed = temp.path().join("mdoc-render-profile");
        marked(&fixed);
        let first = Profile::claim(&fixed).unwrap();
        assert_eq!(first.path(), fixed);
        assert!(!fixed.join("light").exists(), "the stale folder went");
        assert!(
            fixed.join(PROFILE_MARKER).is_file(),
            "the new one is marked"
        );
        std::fs::write(fixed.join("mine.txt"), "live").unwrap();
        let second = Profile::claim(&fixed).unwrap();
        assert_ne!(second.path(), fixed);
        assert!(fixed.join("mine.txt").exists(), "a held folder stays");
        drop(second);
        drop(first);
        assert!(!fixed.exists(), "the run removed its folder");
        let third = Profile::claim(&fixed).unwrap();
        assert_eq!(third.path(), fixed);
    }

    /// A folder without the marker, such as saved renders, is never swept;
    /// a marked staging folder a stopped run left beside the name is.
    #[test]
    fn only_marked_folders_are_swept() {
        let temp = tempfile::tempdir().unwrap();
        let fixed = temp.path().join("mdoc-render-profile");
        std::fs::create_dir_all(&fixed).unwrap();
        std::fs::write(fixed.join("summary.json"), "{}").unwrap();
        let staging = temp.path().join(".mdoc-render-profile-abc123");
        marked(&staging);
        let profile = Profile::claim(&fixed).unwrap();
        assert_ne!(profile.path(), fixed, "an unmarked folder isn't taken");
        assert!(fixed.join("summary.json").exists(), "nor swept");
        assert!(!staging.exists(), "a stopped run's staging folder went");
    }

    /// The lock can't be opened (a folder stands at its path): an error that
    /// names it, not a quiet random name.
    #[test]
    fn a_lock_that_cant_be_opened_is_an_error() {
        let temp = tempfile::tempdir().unwrap();
        let fixed = temp.path().join("mdoc-render-profile");
        std::fs::create_dir(fixed.with_extension("lock")).unwrap();
        let error = Profile::claim(&fixed).err().expect("an error");
        assert!(
            error.to_string().contains("mdoc-render-profile.lock"),
            "{error}"
        );
    }
}
