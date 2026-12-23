//! Restore in place: the Share panel's "AI reply" box restores a
//! pasted reply at once, with Restore's matching rules, and the
//! view switcher's read-only Reply segment shows the result, following the
//! mapping live. A reply in the box is saved to the Vault once it settles
//! (the workspace saves it); edits while the box holds it replace that
//! saved reply, and clearing the box keeps it.
mod actions;
use super::restore::UNRESOLVED_ID;
use mdoc_pii::restore::RestoredText;
pub(crate) use mdoc_session::reply_box::{ReplyBox, ReplyEffect};

/// The inspector keeps the source facts so language changes reach open tabs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SavedReplyRow {
    pub id: String,
    pub title: String,
    pub owner: mdoc_vault::ReplyOwner,
    pub document_title: Option<String>,
    pub source_app: Option<String>,
    pub created: u64,
}

/// A restored reply's marks: a restored name as Text draws one, over a
/// blue double underline; a token that restores no one in red on a quiet
/// red wash, since it still needs a look.
pub(crate) fn reply_marks(
    restored: &RestoredText,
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
        .map(|(i, (range, _))| restored_mark(i as u64, range.clone()))
        .chain(
            (restored.unresolved.iter())
                .map(|range| unknown_mark(UNRESOLVED_ID | range.start as u64, range.clone())),
        )
        .collect()
}

/// The alias as written of annotation `id` of [`reply_marks`], when it
/// marks a token that restores no one.
pub(crate) fn unresolved_alias(restored: &RestoredText, id: u64) -> Option<String> {
    if id & UNRESOLVED_ID == 0 {
        return None;
    }
    let start = (id & !UNRESOLVED_ID) as usize;
    let range = (restored.unresolved.iter()).find(|range| range.start == start)?;
    restored.text.get(range.clone()).map(str::to_string)
}

/// "N values restored · M unrecognized": distinct identities restored and
/// distinct unknown tokens, as Anoni counts. Next unrecognised still visits
/// every occurrence.
pub(super) fn summary(reply: &ReplyBox) -> String {
    super::text::reply_summary(reply.restored().values, reply.unrecognised())
}
