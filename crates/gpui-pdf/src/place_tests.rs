//! Where the reader is stays through a new fit.
use crate::visibility_tests::{Page, pdf};
use crate::{FitMode, PdfSource, PdfStyle, PdfView, ViewOptions, page_top_y};
use gpui::{point, px, size};
use std::rc::Rc;

/// A pane made narrower or wider fits its pages again: the end of the
/// document stays in view, and so does a place inside a page.
#[gpui::test]
fn a_resized_pane_keeps_its_page_and_place(cx: &mut gpui::TestAppContext) {
    let bytes = pdf((0..8).map(|_| Page::default()).collect());
    let (view, cx) = cx.add_window_view(|_, cx| {
        PdfView::with_options(
            PdfSource::Bytes {
                bytes: bytes.into(),
                password: None,
            },
            Rc::new(PdfStyle::default),
            Rc::new(|| 1.0),
            ViewOptions::default(),
            cx,
        )
    });
    let resize = |width: f32, cx: &mut gpui::VisualTestContext| {
        cx.simulate_resize(size(px(width), px(700.)));
        for _ in 0..3 {
            view.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
        }
    };
    resize(700., cx);
    view.update(cx, |v, cx| {
        if v.fit_mode() != Some(FitMode::Width) {
            v.fit_width(cx);
        }
        v.go_to_page(7, cx);
    });
    for width in [700., 420., 560., 380.] {
        resize(width, cx);
        let page = view.read_with(cx, |v, _| v.counter_page_index());
        assert_eq!(page, 7, "at {width}");
    }

    // A third of the way down the second page.
    let place = |v: &PdfView| {
        let y = f32::from(-v.scroll.offset().y);
        let page = v.current_page_index();
        let share = (y - page_top_y(&v.dims, v.page_width(), page)) / v.page_width();
        (page, (share * 100.).round())
    };
    let was = view.update(cx, |v, _| {
        let y = page_top_y(&v.dims, v.page_width(), 1) + v.page_width() * 0.3;
        v.scroll.set_offset(point(px(0.), px(-y)));
        place(v)
    });
    for width in [700., 420.] {
        resize(width, cx);
        assert_eq!(view.read_with(cx, |v, _| place(v)), was, "at {width}");
    }
}
