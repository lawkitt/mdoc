//! Saved replies as a document lists them, and the marks of a restored one.
use super::restore::UNRESOLVED_ID;
use mdoc_session::{first_line_title, open::OpenReply, text::RestoredReply};

/// The inspector keeps the source facts so language changes reach open tabs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SavedReplyRow {
    pub id: String,
    pub title: String,
    pub owner: mdoc_vault::ReplyOwner,
    pub document_title: Option<String>,
    pub source_app: Option<String>,
    pub created: u64,
    /// Its first words as the user reads them, once Replies has shown it.
    pub start: Option<String>,
}

impl crate::document::DocumentView {
    /// Reads the first words of the replies that Replies lists, once each: the
    /// window drops them where a reply or a name changes.
    pub(crate) fn read_saved_replies(&mut self) {
        let Some(vault) = self.pii.vault().cloned() else {
            return;
        };
        for row in self
            .saved_replies
            .iter_mut()
            .filter(|row| row.start.is_none())
        {
            let read = OpenReply::open(&vault, &row.id);
            let text = read.map(|mut reply| reply.shown()).unwrap_or_default();
            row.start = Some(first_line_title(text).unwrap_or_default());
        }
    }
}

/// A restored reply's marks: a restored name as Text draws one, over a
/// blue double underline; a token that restores no one in red on a quiet
/// red wash, since it still needs a look.
pub(crate) fn reply_marks(
    restored: &RestoredReply,
    theme: crate::ui::style::Theme,
) -> Vec<mdoc_editor::SourceAnnotation> {
    let blue = super::highlights::name_underline(theme);
    let red = crate::ui::style::markdown_style(theme).alert_caution;
    let restored_mark = |id, range| mdoc_editor::SourceAnnotation {
        id,
        range,
        color: gpui::transparent_black(),
        active_color: gpui::Hsla { a: 0.14, ..blue },
        border: gpui::transparent_black(),
        text_color: None,
        underline: Some(blue),
        line: mdoc_editor::UnderlineLine::Double,
    };
    let unknown_mark = |id, range| mdoc_editor::SourceAnnotation {
        id,
        range,
        color: gpui::Hsla { a: 0.12, ..red },
        active_color: gpui::Hsla { a: 0.26, ..red },
        border: gpui::transparent_black(),
        text_color: Some(red),
        underline: None,
        line: mdoc_editor::UnderlineLine::Solid,
    };
    (restored.restored.iter().enumerate())
        .map(|(i, at)| restored_mark(i as u64, at.range()))
        .chain(
            (restored.unresolved.iter())
                .map(|at| unknown_mark(UNRESOLVED_ID | at.start, at.range())),
        )
        .collect()
}

/// Where annotation `id` of [`reply_marks`] starts.
pub(crate) fn mark_start(restored: &RestoredReply, id: u64) -> Option<usize> {
    if id & UNRESOLVED_ID != 0 {
        return Some((id & !UNRESOLVED_ID) as usize);
    }
    Some(restored.restored.get(id as usize)?.range().start)
}
