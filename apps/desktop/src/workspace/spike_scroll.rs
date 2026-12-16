//! Spike #1419 (not for main): `MDOC_SPIKE_SCROLL=<px per frame>` scrolls
//! the active document's text up and down on every frame for
//! `MDOC_SPIKE_SECONDS` (10) once it has laid out, then prints the intervals
//! between frames to stderr and quits. `GPUI_MEASUREMENTS=1` adds GPUI's own
//! per-frame draw-and-present time ("frame duration: …").
use crate::document::DocumentView;
use gpui::{Entity, Window, point, px};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Run {
    step: f32,
    seconds: f32,
    settle_until: Option<Instant>,
    until: Option<Instant>,
    last: Option<Instant>,
    intervals: Vec<f64>,
    inactive: usize,
    down: bool,
    travelled: f32,
}

pub(super) fn start(view: Entity<DocumentView>, window: &mut Window) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.load(Ordering::Relaxed) {
        return;
    }
    let Some(step) = std::env::var("MDOC_SPIKE_SCROLL")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
    else {
        return;
    };
    if STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let seconds = std::env::var("MDOC_SPIKE_SECONDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10.);
    let run = Rc::new(RefCell::new(Run {
        step,
        seconds,
        down: true,
        ..Default::default()
    }));
    tick(view, run, window);
}

fn tick(view: Entity<DocumentView>, run: Rc<RefCell<Run>>, window: &mut Window) {
    window.on_next_frame(move |window, cx| {
        let now = Instant::now();
        let max = view.read(cx).scroll.max_offset().y.abs();
        {
            let mut r = run.borrow_mut();
            // Wait for the text to lay out, then a second for it to settle.
            if max < px(100.) {
                drop(r);
                return tick(view, run, window);
            }
            let settle = *r.settle_until.get_or_insert(now + Duration::from_secs(1));
            if now < settle {
                drop(r);
                window.refresh();
                return tick(view, run, window);
            }
            match (r.until, r.last) {
                (Some(until), Some(last)) => {
                    r.intervals.push((now - last).as_secs_f64() * 1000.);
                    r.last = Some(now);
                    if now >= until {
                        report(&r, f32::from(max));
                        // No quit prompts or session save: a scratch profile.
                        std::process::exit(0);
                    }
                }
                _ => {
                    r.until = Some(now + Duration::from_secs_f32(r.seconds));
                    r.last = Some(now);
                }
            }
            if !window.is_window_active() {
                r.inactive += 1;
            }
            let step = r.step;
            let mut down = r.down;
            view.update(cx, |v, cx| {
                let y = f32::from(v.scroll.offset().y);
                let mut next = if down { y - step } else { y + step };
                if next <= -f32::from(max) {
                    next = -f32::from(max);
                    down = false;
                } else if next >= 0. {
                    next = 0.;
                    down = true;
                }
                v.scroll.set_offset(point(px(0.), px(next)));
                cx.notify();
            });
            r.down = down;
            r.travelled += step;
        }
        tick(view, run, window);
    });
}

fn report(r: &Run, max: f32) {
    let mut v = r.intervals.clone();
    v.sort_by(f64::total_cmp);
    let q = |p: f64| v[((v.len() as f64 * p).ceil() as usize).clamp(1, v.len()) - 1];
    eprintln!(
        "SPIKE_SCROLL profile={} frosted={} frames={} p50_ms={:.2} p95_ms={:.2} p99_ms={:.2} max_ms={:.2} over_16_7={} over_25={} inactive_frames={} step_px={} scroll_extent_px={:.0} travelled_px={:.0}",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        crate::ui::style::frosted(),
        v.len(),
        q(0.50),
        q(0.95),
        q(0.99),
        v.last().copied().unwrap_or(0.),
        v.iter().filter(|ms| **ms > 16.7).count(),
        v.iter().filter(|ms| **ms > 25.).count(),
        r.inactive,
        r.step,
        max,
        r.travelled,
    );
}
