//! Where the reader is stays through a new fit.
use crate::visibility_tests::{Page, pdf};
use crate::{FitMode, PdfSource, PdfStyle, PdfView, ViewOptions};
use gpui::{px, size};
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
        let (top, height) = v.layout().pages[7];
        v.reveal(top + height, top + height + 1., cx);
    });
    // At the end, the last page's foot stays at the foot of the view.
    for width in [700., 420., 560., 380.] {
        resize(width, cx);
        let layout = view.read_with(cx, |v, _| v.layout());
        let (top, height) = layout.pages[7];
        let foot = layout.visible.0 + layout.visible.1 - (top + height);
        assert!(
            (0. ..40.).contains(&foot),
            "{foot} under the last page at {width}"
        );
    }

    // A third of the way down the second page.
    view.update(cx, |v, cx| {
        let layout = v.layout();
        let top = layout.pages[1].0 + layout.page_width * 0.3 + layout.visible.1 / 4.;
        v.reveal(top, top + 1., cx);
    });
    for width in [380., 700., 420.] {
        resize(width, cx);
        let layout = view.read_with(cx, |v, _| v.layout());
        let into = (layout.visible.0 - layout.pages[1].0) / layout.page_width;
        assert!((into - 0.3).abs() < 0.02, "{into} into the page at {width}");
    }

    // Fit page, asked for there, shows that page whole.
    view.update(cx, |v, cx| v.fit_page(cx));
    resize(420., cx);
    let layout = view.read_with(cx, |v, _| v.layout());
    let (top, height) = layout.pages[1];
    let (shown, view_height) = layout.visible;
    assert!(shown <= top && top + height <= shown + view_height);
}

/// A pane so narrow that a short document nearly fits scrolls it to its
/// end; wide again, it is back where the reader was, unless they went to
/// the end themselves.
#[gpui::test]
fn a_place_survives_a_pane_too_narrow_for_it(cx: &mut gpui::TestAppContext) {
    let bytes = pdf((0..2).map(|_| Page::default()).collect());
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
    let settle = |cx: &mut gpui::VisualTestContext| {
        for _ in 0..3 {
            view.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
        }
    };
    // How far into the first page the view starts, in page widths.
    let into = |width: f32, cx: &mut gpui::VisualTestContext| {
        cx.simulate_resize(size(px(width), px(700.)));
        settle(cx);
        let layout = view.read_with(cx, |v, _| v.layout());
        layout.visible.0 / layout.page_width
    };
    let go = |page: f32, cx: &mut gpui::VisualTestContext| {
        view.update(cx, |v, cx| {
            let layout = v.layout();
            let top = layout.page_width * page + layout.visible.1 / 4.;
            v.reveal(top, top + 1., cx);
        });
        settle(cx);
    };
    into(700., cx);
    view.update(cx, |v, cx| {
        if v.fit_mode() != Some(FitMode::Width) {
            v.fit_width(cx);
        }
    });
    go(0.9, cx);
    let was = into(700., cx);
    let end = into(420., cx);
    assert!(end < was - 0.1, "the narrow pane holds {was}");
    let now = into(700., cx);
    assert!((now - was).abs() < 0.02, "{was} became {now}");

    into(420., cx);
    view.update(cx, |v, cx| v.go_to_page(0, cx));
    settle(cx);
    go(2., cx);
    assert!((into(420., cx) - end).abs() < 0.02, "not at the end");
    let now = into(700., cx);
    assert!(now > was + 0.1, "the end became {now}");
}
