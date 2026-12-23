//! How the desktop keeps an open document in step with its names table, and
//! with an Undo or Redo (lines 18 to 21 of #1963's list). The phones follow
//! in a procedure of their own, `ReviewText::follow` and what its Undo does:
//! they propose no name added elsewhere, and bring a state's aliases up to
//! date only where no Redo would go.
use mdoc_pii::{
    Review,
    names::NameRef,
    render::{Forgotten, Rendering},
};

/// A document's text and the review of it, as an app holds them.
pub trait Shown {
    fn text(&self) -> String;
    fn review(&mut self) -> &mut Review;
    /// Make `rendering`'s edits as one edit outside Undo, which the review
    /// follows (`Review::on_render`). Whether it changed the text.
    fn render(&mut self, rendering: Rendering) -> bool;
    /// The table could not be read, in its own words.
    fn unread(&mut self, why: String);
}

/// Render the text as the table shows its names now. Whether it changed.
pub fn render_names(shown: &mut impl Shown) -> bool {
    let text = shown.text();
    match shown.review().rendering(&text) {
        Ok(rendering) => shown.render(rendering),
        Err(error) => {
            shown.unread(error);
            false
        }
    }
}

/// Follow the table after an action on it, and at a reopen: render the text,
/// and propose the names it holds that the review lacks where the text has
/// their wordings (#1955, decision 11). Whether it proposed any.
pub fn follow_names(shown: &mut impl Shown) -> bool {
    render_names(shown);
    let text = shown.text();
    shown.review().propose_known(&text) > 0
}

/// After an Undo or Redo: replace again the occurrences of names forgotten
/// since that it took back, then render.
pub fn after_travel(shown: &mut impl Shown, forgotten: Forgotten) {
    let text = shown.text();
    let rendering = shown.review().rendering_forgotten(forgotten, &text);
    shown.render(rendering);
    render_names(shown);
}

/// After a Forget in this window, which the review was told of
/// (`Review::follow_forgotten`): a name merged into the forgotten one shows
/// as itself again, and its occurrences take their own alias at once (#1743
/// item 8). Whether it proposed any name.
pub fn after_forget(shown: &mut impl Shown) -> bool {
    let forgotten = shown.review().forgotten();
    after_travel(shown, forgotten);
    follow_names(shown)
}

/// A transaction the review is about to follow: what an Undo or Redo in it
/// would take back.
pub struct Travel {
    marks: Option<Vec<NameRef>>,
    /// For [`after_travel`], when it travels.
    pub forgotten: Option<Forgotten>,
}

impl Travel {
    /// `travels`: the transaction reaches another state of the history;
    /// `undone`: one its Redo reaches back from.
    pub fn starts(review: &Review, travels: bool, undone: bool) -> Self {
        Self {
            marks: undone.then(|| review.marks()),
            // The occurrences of names forgotten since that it takes back
            // are replaced again (#1698).
            forgotten: travels.then(|| review.forgotten()),
        }
    }

    /// The review followed it to `text`: a known wording whose mark an Undo
    /// took back is a proposal again (#1955, decision 11), and a surname two
    /// people have again is neither's.
    pub fn lands(&mut self, review: &mut Review, text: &str) {
        if let Some(marks) = self.marks.take() {
            review.propose_taken_back(text, marks);
        }
        if self.forgotten.is_some() {
            review.leave_shared(text);
        }
    }
}
