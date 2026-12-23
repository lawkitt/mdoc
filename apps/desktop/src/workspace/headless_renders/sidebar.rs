//! The sidebar's scenes: navigation, the tree and narrow windows.
pub(super) mod narrow;
pub(super) mod navigation;
pub(super) mod tree;

use super::{Driver, Result};

/// Keep the capture's Tab walk from indenting the text across scenes.
pub(super) fn hold_text(d: &mut Driver) -> Result<impl FnOnce(&mut Driver) -> Result<()> + use<>> {
    let (editor, read_only) = d.change(|w, _, cx| {
        let editor = w
            .active_view()
            .expect("fixture document")
            .read(cx)
            .editor
            .clone();
        let read_only = editor.read(cx).is_read_only();
        editor.update(cx, |e, cx| {
            // Trim indentation left by earlier scenes as an edit so the
            // review's name ranges follow the text.
            if let Some(title) = e.text().strip_prefix("# ") {
                let spaces = title.len() - title.trim_start_matches(' ').len();
                if spaces > 0 {
                    e.replace_range(2..2 + spaces, "", cx);
                }
            }
            e.set_read_only(true, cx);
        });
        (editor, read_only)
    })?;
    Ok(move |d: &mut Driver| {
        d.change(|_, _, cx| editor.update(cx, |e, cx| e.set_read_only(read_only, cx)))
    })
}
