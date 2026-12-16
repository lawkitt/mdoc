//! Spike #1420 (not for main): the 200-card grid of `workspace::spike_grid`,
//! headless with Core Text and Metal in the real tab shell.
//!
//! `mdoc --spike-thumbnails <new-profile-folder> plain|thumbnails [<png-folder>]`
//! makes a temporary Vault of 200 fixture documents in the profile, shows
//! the grid, scrolls it top to bottom and prints `SPIKE_GRID` lines: the
//! time to first paint (reading the Vault, layout and paint, GPU raster),
//! the scroll frames' layout and paint, the resident memory and whether the
//! profile changed while the grid showed. One mode per process, so the
//! memory of one does not hide in the other's.
use super::{Result, headless_renderer};
use crate::workspace::{
    Workspace,
    spike_grid::{DOCUMENTS, GridView, SpikeGrid, cards, files, fill, rss_kib, stats},
};
use gpui::{AnyWindowHandle, HeadlessAppContext, UniformListScrollHandle, prelude::*, px, size};
use mdoc_store::session_store::{Session, ThemeChoice};
use mdoc_vault::Vault;
use std::{
    ffi::OsString,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

const WIDTH: f32 = 1100.;
const HEIGHT: f32 = 760.;

fn draw(cx: &mut HeadlessAppContext, window: AnyWindowHandle) -> Result<f64> {
    let start = Instant::now();
    cx.update_window(window, |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    })
    .map_err(|e| e.to_string())?;
    Ok(start.elapsed().as_secs_f64() * 1000.)
}

pub(crate) fn run(args: &[OsString]) -> Result<()> {
    let (Some(profile), Some(mode)) = (args.first(), args.get(1).and_then(|m| m.to_str())) else {
        return Err(
            "usage: --spike-thumbnails <new-profile-folder> plain|thumbnails [<png-folder>]".into(),
        );
    };
    let thumbnails = match mode {
        "plain" => false,
        "thumbnails" => true,
        _ => return Err(format!("unknown mode {mode}")),
    };
    let pngs = args.get(2).map(PathBuf::from);
    let profile = PathBuf::from(profile);
    std::fs::create_dir(&profile).map_err(|e| format!("{}: {e}", profile.display()))?;
    mdoc_store::app_paths::isolate(profile.clone()).map_err(|e| e.to_string())?;
    if !matches!(
        mdoc_store::os_key::vault_key(false),
        Err(mdoc_store::os_key::KeyError::KeysDisabled)
    ) {
        return Err("OS key guard is not active".into());
    }
    let vault_root = profile.join("vault");
    let started = Instant::now();
    fill(&Vault::open(&vault_root, &[3; 32]).map_err(|e| e.to_string())?)?;
    println!(
        "SPIKE_GRID mode={mode} profile={} documents={DOCUMENTS} fixture_ms={:.0}",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        started.elapsed().as_secs_f64() * 1000.
    );
    #[cfg(target_os = "macos")]
    let text_system = gpui_platform::current_platform(true).text_system();
    #[cfg(target_os = "windows")]
    let text_system = gpui_windows::headless_text_system().map_err(|e| e.to_string())?;
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), headless_renderer);
    cx.update(|cx| {
        cx.set_reduce_motion(true);
        crate::bind_all_keys(cx);
        super::bind_app_actions(cx);
    });
    let root = vault_root.clone();
    let window = cx
        .open_window(size(px(WIDTH), px(HEIGHT)), move |window, cx| {
            cx.new(|cx| {
                let mut workspace = Workspace::empty(window, cx);
                workspace.use_vault(Vault::open(&root, &[3; 32]).expect("spike Vault"));
                workspace.restore(
                    Session {
                        theme_choice: ThemeChoice::Light,
                        ..Session::default()
                    },
                    window,
                    cx,
                );
                workspace.show_home(window, cx);
                workspace
            })
        })
        .map_err(|e| e.to_string())?;
    let handle: AnyWindowHandle = window.into();
    for _ in 0..5 {
        cx.run_until_parked();
        cx.advance_clock(Duration::from_millis(500));
        draw(&mut cx, handle)?;
    }
    let before = files(&profile);
    let rss_before = rss_kib();

    // First paint: read the Vault, lay out and paint, raster.
    let started = Instant::now();
    let grid = window
        .update(&mut cx, |w: &mut Workspace, _, cx| {
            let theme = w.window.theme.get();
            let vault = w.vault.vault().cloned().expect("open Vault");
            let documents = vault.documents();
            let cards = cards(&vault, &documents, thumbnails, theme);
            let grid = cx.new(|_| GridView {
                cards: Arc::new(cards),
                theme,
                scroll: UniformListScrollHandle::new(),
            });
            cx.set_global(SpikeGrid(grid.clone()));
            cx.notify();
            grid
        })
        .map_err(|e| e.to_string())?;
    let load_ms = started.elapsed().as_secs_f64() * 1000.;
    let paint_ms = draw(&mut cx, handle)?;
    let raster = Instant::now();
    let first = cx.capture_screenshot(handle).map_err(|e| e.to_string())?;
    let raster_ms = raster.elapsed().as_secs_f64() * 1000.;
    let rss_painted = rss_kib();
    println!(
        "SPIKE_GRID first_paint mode={mode} load_ms={load_ms:.1} layout_paint_ms={paint_ms:.1} raster_readback_ms={raster_ms:.1} total_ms={:.1}",
        load_ms + paint_ms + raster_ms
    );

    // Scroll the whole grid, 40 px a frame, then back to the top.
    let scroll = cx.update(|cx| grid.read(cx).scroll.0.borrow().base_handle.clone());
    let max = f32::from(scroll.max_offset().y.abs());
    let mut frames = Vec::new();
    let mut y = 0.;
    while y < max {
        y = (y + 40.).min(max);
        scroll.set_offset(gpui::point(px(0.), px(-y)));
        frames.push(draw(&mut cx, handle)?);
    }
    let middle = (max / 2.).round();
    scroll.set_offset(gpui::point(px(0.), px(-middle)));
    draw(&mut cx, handle)?;
    let middle_png = cx.capture_screenshot(handle).map_err(|e| e.to_string())?;
    let rss_scrolled = rss_kib();
    println!("SPIKE_GRID scroll_extent_px={max:.0} step_px=40");
    stats(&format!("scroll mode={mode}"), frames);
    println!(
        "SPIKE_GRID rss mode={mode} before_kib={rss_before} painted_kib={rss_painted} scrolled_kib={rss_scrolled} delta_painted_kib={} delta_scrolled_kib={}",
        rss_painted as i64 - rss_before as i64,
        rss_scrolled as i64 - rss_before as i64
    );
    let after = files(&profile);
    let changed: Vec<String> = after
        .iter()
        .filter(|(path, meta)| before.get(*path) != Some(meta))
        .map(|(path, _)| path.display().to_string())
        .chain(
            before
                .keys()
                .filter(|path| !after.contains_key(*path))
                .map(|path| format!("{} (removed)", path.display())),
        )
        .collect();
    println!(
        "SPIKE_GRID disk mode={mode} files_before={} files_after={} changed={}",
        before.len(),
        after.len(),
        changed.len()
    );
    for path in &changed {
        println!("SPIKE_GRID changed {path}");
    }
    if let Some(dir) = pngs {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        first
            .save(dir.join(format!("{mode}-top.png")))
            .map_err(|e| e.to_string())?;
        middle_png
            .save(dir.join(format!("{mode}-middle.png")))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
