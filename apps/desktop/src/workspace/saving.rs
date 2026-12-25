//! How the window keeps what it holds: autosave, the writers, intake, the
//! DOCX conversion queue, the live views and the quit.
pub(super) mod autosave;
pub(super) mod docx_queue;
pub(super) mod intake;
pub(super) mod live_views;
pub(super) mod quit_flow;
pub(super) mod session_writer;
pub(super) mod text;

pub(crate) use text::DOCUMENTS_UNAVAILABLE;
