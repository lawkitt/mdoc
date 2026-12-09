//! Editor transactions: the batch text is built by
//! `mdoc_editor_core::transactions`.
#[cfg(test)]
use mdoc_history::SourceEdit;

pub(crate) use mdoc_editor_core::transactions::build_batch;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EditorState, Redo, Undo};
    use gpui::EntityInputHandler;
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
}
