//! The menu bar shelf: the pseudonymized documents it lists and the
//! preview each shows, the popup that shows them, the menu bar item and the
//! tray icon that open it, the files a drag carries, and its words.

mod exports;
pub(crate) mod menu_bar;
mod preview;
pub(crate) mod shelf_ui;
mod state;
#[cfg(test)]
mod tests;
pub(crate) mod text;
pub(crate) mod tray;

pub(crate) use exports::ShelfExports;
pub(crate) use preview::Preview;
#[cfg(test)]
use preview::{PARAGRAPH_BYTES, preview_lines};
pub(crate) use state::{About, MAX_DOCUMENTS, ShelfDocument, ShelfKey, list};
