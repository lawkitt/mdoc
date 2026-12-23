//! What a review action does, whatever holds the text: the desktop's editor
//! or the phones' own line of states. An action stages its change here and
//! gets back the edits to make; the app makes them in its text as one Undo
//! step, tells its review of them, and settles the change on the state that
//! step made.
mod doubt;
pub mod follow;
mod mapping;
mod marks;
mod replace;

pub use doubt::{
    answer_doubt, asked_name, doubtful, known_person_name, only_asked, only_asked_of, stands,
};
pub use mapping::{Applying, MappingAction, MappingError, ONLY_ASKED, Reach, Staged, stage};
pub use marks::{mark_category, mark_target, marked_category};
pub use replace::{
    PlanError, Replacing, Reverted, Reverting, apply_all_plans, carried, keep_shifted,
    not_a_name_shifted, occurrences,
};
