//! A reference model of a Project's names (#1593), written from #1527's
//! Decisions, not from the Vault's code, and aligned with the approved spec
//! (`docs/specs/names*.md`), and the random test that holds a core to it.
//!
//! - [`core::NamesCore`]: the stand-in for the core. [`model::Model`] is one;
//!   the Vault's table and move function (#1594, #1595) plug in from their
//!   own tests and run the same sequences.
//! - [`generate`]: random action sequences, from a seed.
//! - [`check`]: the rules checked after every step (no alias names two
//!   names; every document and reply restores each name where it stood; an
//!   alias never moves to another name; a forgotten name restores nowhere),
//!   [`check::run_against`] to compare a core with the model, and shrinking.
#![forbid(unsafe_code)]

pub mod check;
pub mod core;
pub mod generate;
pub mod model;
