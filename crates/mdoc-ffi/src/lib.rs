//! The mobile apps' bridge to the application core (`mdoc-session`),
//! through UniFFI. This crate holds only the bindings: the core's records as
//! remote types, the objects the platform holds, and the stateless rules
//! edit mode calls.
//!
//! Rust owns document, review, Project and restore state; Swift and Kotlin
//! hold view state only. Coarse objects, one module each:
//! [`vault`] (the encrypted Vault's Projects, Documents, originals and AI
//! Replies), [`document_session`] (import and OCR, scan, review, Copy for
//! AI and Share text, saving into the Vault) and [`setup`] (models that fit
//! the device, verifying and installing downloads). [`editor`] exports the
//! stateless editing rules edit mode calls, and [`original`] renders a DOCX
//! file for the Original pane.
uniffi::setup_scaffolding!();

pub mod document_session;
pub mod editor;
mod error;
pub mod file_names;
pub mod markdown;
#[cfg(not(target_os = "android"))]
pub mod original;
pub mod setup;
pub mod text;
pub mod vault;

pub use document_session::DocumentSession;
pub use error::{CoreError, ReviewError};
pub use setup::Setup;
pub use vault::Vault;
