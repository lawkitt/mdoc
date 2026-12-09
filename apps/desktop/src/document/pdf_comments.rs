//! A PDF's annotations on the comment rail: pdf-inspector's annotations that
//! carry text become the rail's comments, anchored at their rectangles. Text
//! markup anchors at its quads, one rectangle per line; a note or FreeText box
//! at its rectangle. Replies nest by `in_reply_to`. The PDF's own drawing of
//! them is hidden by the Source's page view ([`gpui_pdf::ViewOptions`]), so
//! mdoc's tint is the only one.
use gpui_pdf::PageFrame;
use mdoc_import::{
    comments::Comment,
    docx_preview::{AnchorRect, CommentAnchor},
};
use pdf_inspector::PdfAnnotation;

/// The rail's comments and anchors for `annotations` on pages drawn in
/// `frames`. An annotation whose page is missing, or whose box lies off the
/// visible page, has no anchor: it sits in "Not on the page". Anchors come
/// in page order, top to bottom.
pub(crate) fn rail_input(
    annotations: &[PdfAnnotation],
    frames: &[PageFrame],
) -> (Vec<Comment>, Vec<CommentAnchor>) {
    let comments = annotations
        .iter()
        .enumerate()
        .map(|(i, annotation)| Comment::from_pdf(i, annotation))
        .collect();
    let mut anchors: Vec<CommentAnchor> = annotations
        .iter()
        .enumerate()
        .filter_map(|(i, annotation)| anchor(i, annotation, frames))
        .collect();
    anchors.sort_by(|a, b| {
        let key = |anchor: &CommentAnchor| (anchor.page, anchor.rects[0].y, anchor.rects[0].x);
        key(a)
            .partial_cmp(&key(b))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    (comments, anchors)
}

fn anchor(index: usize, annotation: &PdfAnnotation, frames: &[PageFrame]) -> Option<CommentAnchor> {
    let page = usize::try_from(annotation.page).ok()?.checked_sub(1)?;
    let frame = frames.get(page)?;
    let boxes = if annotation.quads.is_empty() {
        std::slice::from_ref(&annotation.rect)
    } else {
        &annotation.quads
    };
    let rects: Vec<AnchorRect> = boxes
        .iter()
        .filter_map(|b| {
            let r = frame.norm_rect(b.x, b.y, b.width, b.height);
            // The part on the visible page.
            let (x0, y0) = (r.x.max(0.), r.y.max(0.));
            let (x1, y1) = ((r.x + r.w).min(1.), (r.y + r.h).min(1.));
            (x1 > x0 && y1 > y0).then_some(AnchorRect {
                x: x0,
                y: y0,
                w: x1 - x0,
                h: y1 - y0,
            })
        })
        .collect();
    // Lines top to bottom, whatever order the quads were written in: the
    // first is where the card and marker sit.
    let mut rects = rects;
    rects.sort_by(|a, b| {
        (a.y, a.x)
            .partial_cmp(&(b.y, b.x))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    (!rects.is_empty()).then(|| CommentAnchor {
        id: index.to_string(),
        page,
        rects,
        point: false,
    })
}
