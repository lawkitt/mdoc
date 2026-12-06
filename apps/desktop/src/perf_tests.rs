//! Timing tests: the app's own work measured on this computer's CPU, not
//! display latency or visual acceptance.
use crate::document::tests::boot;
use gpui::{TestAppContext, VisualTestContext, px};
use std::{path::PathBuf, time::Instant};

pub(crate) fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

pub(crate) fn report(label: &str, values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    eprintln!(
        "HOST_PERF {label} median_ms={:.3} p95_ms={:.3}",
        values[values.len() / 2],
        values[(values.len() * 95).div_ceil(100).saturating_sub(1)]
    );
    values[values.len() / 2]
}

pub(super) fn rss_kib() -> Option<u64> {
    // Optional observation only: allocators and global text/GPU caches retain
    // memory, so RSS is not an assertion about document-owned resource release.
    #[cfg(unix)]
    {
        let output = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .ok()?;
        String::from_utf8(output.stdout).ok()?.trim().parse().ok()
    }
    #[cfg(not(unix))]
    {
        None
    }
}

#[gpui::test]
#[ignore = "local corpus; set MDOC_PERF_PREVIEW to a PDF or DOCX, run serially"]
fn local_preview_performance(cx: &mut TestAppContext) {
    let path = PathBuf::from(
        std::env::var_os("MDOC_PERF_PREVIEW")
            .expect("set MDOC_PERF_PREVIEW to a local PDF or DOCX"),
    );
    assert!(
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf")
                || extension.eq_ignore_ascii_case("docx"))
    );
    let (app, cx) = boot(cx);
    // Fixed outer window; log the actual reading-column and pane widths below.
    cx.simulate_resize(gpui::size(px(1332.), px(750.)));
    let mut times = Vec::new();
    for cycle in 0..3 {
        let started = Instant::now();
        app.update_in(cx, |app, window, cx| {
            app.open_path(path.clone(), window, cx)
        });
        cx.run_until_parked();
        draw(cx);
        times.push(started.elapsed().as_secs_f64() * 1000.);
        let (pdf, backing) = cx.update(|_, cx| {
            let preview = &app.read(cx).preview;
            assert!(
                !preview.loading() && !preview.retryable(),
                "local preview failed"
            );
            (
                preview.pdf().unwrap().downgrade(),
                preview.docx().map(|docx| docx.pdf.clone()),
            )
        });
        app.update_in(cx, |app, window, cx| app.close_preview(window, cx));
        cx.run_until_parked();
        draw(cx);
        assert!(pdf.upgrade().is_none());
        assert!(backing.is_none_or(|pdf| pdf.holders() == 1));
        eprintln!(
            "HOST_PERF local_preview cycle={cycle} rss_kib={:?}",
            rss_kib()
        );
    }
    report("local_preview open", &mut times);
}
