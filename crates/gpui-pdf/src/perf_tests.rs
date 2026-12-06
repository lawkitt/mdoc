//! Public reference + synthetic 64-page PDF by default; PDF_PERF_DIR selects a corpus.
//! Measures CPU work and raster availability, not display presentation latency.
use super::*;

fn blank_document(pages: usize) -> tempfile::NamedTempFile {
    use std::io::Write;
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!(
            "<< /Type /Pages /Count {pages} /Kids [{}] >>",
            (0..pages)
                .map(|p| format!("{} 0 R", p + 3))
                .collect::<Vec<_>>()
                .join(" ")
        ),
    ];
    for _ in 0..pages {
        objects.push(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << >> >>".into(),
        );
    }
    let mut bytes = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![0];
    for (i, object) in objects.iter().enumerate() {
        offsets.push(bytes.len());
        write!(bytes, "{} 0 obj\n{object}\nendobj\n", i + 1).unwrap();
    }
    let xref = bytes.len();
    write!(bytes, "xref\n0 {}\n0000000000 65535 f \n", offsets.len()).unwrap();
    for offset in &offsets[1..] {
        writeln!(bytes, "{offset:010} 00000 n ").unwrap();
    }
    write!(
        bytes,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        offsets.len()
    )
    .unwrap();
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.write_all(&bytes).unwrap();
    file
}

#[gpui::test]
fn fast_scroll_bounds_raster_work(cx: &mut gpui::TestAppContext) {
    let file = blank_document(40);
    let (view, cx) = cx.add_window_view(|_, cx| {
        PdfView::new(
            file.path().to_owned(),
            Rc::new(PdfStyle::default),
            Rc::new(|| 1.0),
            cx,
        )
    });
    cx.simulate_resize(gpui::size(px(550.), px(750.)));
    cx.run_until_parked();
    for page in [8, 16, 24, 32] {
        cx.update(|window, cx| {
            view.update(cx, |v, cx| v.go_to_page(page, cx));
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }
    cx.update(|_, cx| {
        let active = view
            .read(cx)
            .pages
            .iter()
            .filter(|p| p.loading.is_some())
            .count();
        assert!(
            active <= 2,
            "fast scrolling left {active} raster jobs queued/running"
        );
    });
    settle_rasters(&view, cx);
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.current_page_index(), 32);
        assert!(v.pages[32].image.is_some());
        assert_eq!(v.active_renders, 0);
    });
    // Invalidate while replacements are queued, then release before completion.
    cx.update(|window, cx| {
        view.update(cx, |v, cx| v.set_zoom(1.25, cx));
        window.refresh();
        window.draw(cx).clear(cx);
        view.update(cx, |v, cx| v.release(window, cx));
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.active_renders, 0);
        assert!(v.pages.is_empty());
        assert!(v.pending_drops.is_empty());
    });
}

#[gpui::test]
fn fit_width_converges_without_render_storm(cx: &mut gpui::TestAppContext) {
    let file = blank_document(2);
    let (view, cx) = cx.add_window_view(|_, cx| {
        PdfView::new(
            file.path().to_owned(),
            Rc::new(PdfStyle::default),
            Rc::new(|| 1.0),
            cx,
        )
    });
    cx.simulate_resize(gpui::size(px(550.), px(750.)));
    cx.run_until_parked();
    view.update(cx, |v, cx| v.fit_width(cx));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(
            v.generation <= 2,
            "fit needed {} scale generations",
            v.generation
        );
        assert!(f32::from(v.scroll.bounds().size.width) <= 550.);
    });
    view.update_in(cx, |v, w, cx| v.release(w, cx));
}

#[gpui::test]
fn initial_fit_waits_for_measured_viewport(cx: &mut gpui::TestAppContext) {
    let file = blank_document(4);
    let document = prepare(
        Arc::new(std::fs::read(file.path()).unwrap()).into(),
        None,
        ViewOptions::default(),
    )
    .unwrap();
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = PdfView::new(
            file.path().to_owned(),
            Rc::new(PdfStyle::default),
            Rc::new(|| 1.0),
            cx,
        );
        view.install_document(document, cx);
        view.fit_width(cx);
        view.ensure_window(window, cx);
        assert_eq!(
            view.render_requests, 0,
            "raster requested before fit can measure the pane"
        );
        view
    });
    cx.simulate_resize(gpui::size(px(550.), px(750.)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert!(view.render_requests > 0);
        assert!(view.page_width() < PAGE_WIDTH);
    });
    view.update_in(cx, |v, w, cx| v.release(w, cx));
}

fn settle_rasters(view: &gpui::Entity<PdfView>, cx: &mut gpui::VisualTestContext) {
    for _ in 0..64 {
        cx.run_until_parked();
        let ready = cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            let v = view.read(cx);
            let (start, end) = keep_window(
                &v.dims,
                v.page_width(),
                f32::from(-v.scroll.offset().y),
                f32::from(v.scroll.bounds().size.height),
            );
            v.active_renders == 0
                && !v.pages.is_empty()
                && v.pages[start..=end]
                    .iter()
                    .all(|slot| slot.image.is_some() && slot.image_gen == v.generation)
        });
        if ready {
            return;
        }
    }
    panic!("viewport rasters did not settle");
}
