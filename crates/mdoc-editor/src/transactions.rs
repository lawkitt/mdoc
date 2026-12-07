//! History-identity tests for editor transactions; the batch text itself is
//! built by `mdoc_editor_core::transactions`.
#[cfg(test)]
use mdoc_history::{SourceEdit, inverse_edits};

pub(crate) use mdoc_editor_core::transactions::build_batch;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EditorState, Redo, Undo};
    use gpui::EntityInputHandler;
    #[gpui::test]
    fn exact_history_identity_includes_coalesced_typing_and_ime_commit(
        cx: &mut gpui::TestAppContext,
    ) {
        let (editor, cx) = cx.add_window_view(EditorState::new);
        editor.update_in(cx, |e, window, cx| {
            e.set_text("Anna", cx);
            let initial = e.history_id();
            e.set_cursor(0, cx);
            e.replace_text_in_range(None, "x", window, cx);
            let first = e.history_id();
            let first_tx = e.last_transaction().unwrap().clone();
            assert_eq!(
                first_tx.changes[0].edits[0],
                SourceEdit {
                    range: 0..0,
                    new_len: 1
                }
            );
            e.replace_text_in_range(None, "y", window, cx);
            let second = e.history_id();
            assert_ne!(first, second);
            assert!(!e.last_transaction().unwrap().retained.contains(&first));
            e.undo(&Undo, window, cx);
            assert_eq!(e.history_id(), initial);
            assert_eq!(e.text(), "Anna");
            e.redo(&Redo, window, cx);
            assert_eq!(e.history_id(), second);
            assert_eq!(e.text(), "xyAnna");
            e.set_text("Anna", cx);

            e.set_cursor(0, cx);
            e.replace_and_mark_text_in_range(None, "А", None, window, cx);
            e.replace_and_mark_text_in_range(None, "Ан", None, window, cx);
            let composed = e.history_id();
            e.replace_text_in_range(None, "Ан", window, cx);
            e.undo(&Undo, window, cx);
            assert_eq!(e.history_id(), composed);
            assert_eq!(e.text(), "АнAnna");
        });
    }
    #[gpui::test]
    fn an_untracked_replace_keeps_redo_and_undo_stores_it(cx: &mut gpui::TestAppContext) {
        let (editor, cx) = cx.add_window_view(EditorState::new);
        editor.update_in(cx, |e, window, cx| {
            e.set_text("Anna", cx);
            e.set_cursor(0, cx);
            e.replace_text_in_range(None, "x", window, cx);
            let typed = e.history_id();
            e.replace_text_in_range(None, "\n", window, cx);
            let top = e.history_id();
            e.undo(&Undo, window, cx);
            assert_eq!((e.text(), e.history_id()), ("xAnna", typed));
            let revision = e.revision();
            assert!(e.replace_untracked(revision, &[(1..5, "PERSON".into())], cx));
            let corrected = e.history_id();
            assert_ne!(corrected, typed);
            assert_eq!(e.text(), "xPERSON");
            let tx = e.last_transaction().unwrap().clone();
            assert_eq!(
                (tx.changes[0].before, tx.changes[0].after),
                (typed, corrected)
            );
            assert_eq!(
                tx.changes[0].edits,
                vec![SourceEdit {
                    range: 1..5,
                    new_len: 6
                }]
            );
            // A stale revision changes nothing.
            assert!(!e.replace_untracked(revision, &[(0..1, "y".into())], cx));
            assert!(e.can_redo());
            e.redo(&Redo, window, cx);
            assert_eq!(e.history_id(), top);
            e.undo(&Undo, window, cx);
            assert_eq!((e.text(), e.history_id()), ("xPERSON", corrected));
        });
    }
    #[test]
    fn batch_output_and_inverse_geometry_are_derived_in_order() {
        let edits = vec![(0..8, "PERSON".into()), (13..21, "PERSON_1".into())];
        assert_eq!(build_batch("Анна and Анна", &edits), "PERSON and PERSON_1");
        assert_eq!(
            inverse_edits(&[
                SourceEdit {
                    range: 0..8,
                    new_len: 6
                },
                SourceEdit {
                    range: 13..21,
                    new_len: 8
                }
            ]),
            vec![
                SourceEdit {
                    range: 0..6,
                    new_len: 8
                },
                SourceEdit {
                    range: 11..19,
                    new_len: 8
                }
            ]
        );
    }
}
