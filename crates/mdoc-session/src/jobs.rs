//! What the apps write into the Vault in one job: a document's text with
//! its review, a move into a new Project, a move taken back. The desktop
//! runs each at the head of its writer's queue (ADR 0130), the phones under
//! their handle's write lock.
use crate::app::App;
use mdoc_pii::{names::NameId, saved::SavedReview};
use mdoc_vault::{
    Document, Move, MoveUndo, Moved, NewProject, ProjectDocuments, ReviewCounts, Vault, VaultError,
};

/// A document's text and review as its session shows them, and where the
/// session read them.
#[derive(Clone, Debug)]
pub struct TextSave {
    pub markdown: String,
    pub review: Option<SavedReview>,
    /// Counted from `review`; none without one.
    pub counts: Option<ReviewCounts>,
    /// All of its text was scanned before: this session scanned it, or it
    /// opened scanned.
    pub scanned: bool,
    /// An edit changed paragraphs not scanned since: saved unscanned, so a
    /// document left mid-edit reopens owing a scan of all of it.
    pub edits_unscanned: bool,
    /// Scanned, and no proposals left: its text is Ready.
    pub ready: bool,
    /// The Project its text was read in (`None`: Unfiled).
    pub place: Option<String>,
    /// The revision its session read or last wrote.
    pub revision: u64,
}

/// Write `save` into document `id`, with what else the app keeps in its
/// record: `also` runs first, on the record as stored. The record written.
/// Refused, and nothing written, once the document is elsewhere or another
/// handle wrote its text (#1706): the edit stays in its session.
pub fn save_text(
    app: App,
    vault: &Vault,
    id: &str,
    save: &TextSave,
    also: impl FnOnce(&mut Document),
) -> Result<Document, VaultError> {
    vault.update_document_at(id, save.place.as_deref(), save.revision, |document| {
        also(document);
        document.markdown.clone_from(&save.markdown);
        document.review.clone_from(&save.review);
        document.counts = save.counts;
        // `scanned`: all of its text was scanned. Only a scan sets it: a
        // Ready save was scanned already (#1821).
        let stored = document.scanned && app.keeps_another_sessions_scan();
        document.scanned = !save.edits_unscanned && (save.scanned || stored);
        document.set_ready(save.ready);
    })
}

/// Document `id` into the new Project `new`, which starts with the
/// categories `skip` switched off and the merge hints `dismissed` hidden:
/// written with the move, so nothing can fail once it is in.
pub fn move_to_new_project(
    vault: &Vault,
    id: &str,
    new: NewProject,
    skip: Vec<String>,
    dismissed: Vec<(NameId, NameId)>,
) -> Result<Moved, VaultError> {
    vault.move_document_to_new_project_with(id, new, |project| {
        project.skip = skip;
        project.dismissed_hint_ids = dismissed;
    })
}

/// Take a move back, as `undo` says. `made`: the Project the move created.
/// The answer, and whether that Project went too.
pub fn undo_move(
    app: App,
    vault: &Vault,
    undo: &MoveUndo,
    made: Option<&str>,
    agreed: &[String],
) -> Result<(Move, bool), VaultError> {
    let answer = vault.undo_move(undo, agreed)?;
    // A Project the move made goes with the undo, once empty (#1337). A
    // delete that failed after its record went counts as done.
    let gone = app.undo_deletes_the_new_project()
        && matches!(answer, Move::Done(_))
        && made.is_some_and(|made| {
            vault.documents_in(Some(made)).is_empty()
                && (vault.delete_project(made, ProjectDocuments::Delete).is_ok()
                    || matches!(vault.project(made), Err(VaultError::NotFound { .. })))
        });
    Ok((answer, gone))
}
