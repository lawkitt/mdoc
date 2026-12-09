//! Decisions in the Replacements panel save their names where they say.
use super::*;
use crate::document::DocumentView;
use gpui::Context;
use mdoc_pii::Category;

const SOURCE: &str = "Maya Bennett met Ms Carter. Acme Ltd paid 555-0100. Maya Bennett left.";

fn seed(app: &mut DocumentView, cx: &mut Context<DocumentView>) {
    app.editor.update(cx, |e, cx| e.set_text(SOURCE, cx));
    app.pii.review = Default::default();
    app.pii.reviewing = true;
    let mut detections = Vec::new();
    for (value, category) in [
        ("Maya Bennett", Category::Person),
        ("Ms Carter", Category::Person),
        ("Acme Ltd", Category::Organization),
    ] {
        for (at, _) in SOURCE.match_indices(value) {
            detections.push(mdoc_pii::Detection {
                range: at..at + value.len(),
                category,
                score: 0.9,
                recognizer: mdoc_pii::Recognizer::Model,
            });
        }
    }
    app.pii.review.ingest(SOURCE, detections).unwrap();
    app.pii.mapping.begin_review();
    app.review_changed(cx);
}

fn identity(app: &DocumentView, original: &str) -> u64 {
    let review = &app.pii.review;
    let variant = review
        .variants()
        .iter()
        .find(|v| v.original.as_ref() == original)
        .unwrap();
    review.variant_identity(variant.id).unwrap()
}

/// #1670's review, finding 4: a pending mention given another name and
/// applied in one action is saved under that name.
#[gpui::test]
fn a_mention_assigned_and_applied_at_once_is_saved_under_its_name(cx: &mut gpui::TestAppContext) {
    let (app, cx) = crate::document::tests::boot(cx);
    app.update(cx, seed);
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        let maya = (app.pii.review.variants().iter())
            .find(|v| v.original.as_ref() == "Maya Bennett")
            .unwrap()
            .id;
        let carter = identity(app, "Ms Carter");
        let action = MappingAction::AssignCandidate(maya, 0..12, Some(carter));
        let ranges = Applying::Ranges([(0, 12)].into());
        app.change_mapping_with_apply(action, ranges, cx);
        assert!(app.pii.error.is_none(), "{:?}", app.pii.error);
        let review = &app.pii.review;
        let key = review.identity(carter).unwrap().key.clone();
        let text = app.editor.read(cx).text().to_owned();
        let saved = review.save_names(&text).unwrap();
        let first = saved.applied.iter().find(|a| a.range.start == 0).unwrap();
        assert_eq!(first.name.name, key);
    });
}
