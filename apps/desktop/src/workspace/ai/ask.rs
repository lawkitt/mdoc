//! Ask in the window, only while "AI connector (preview)" runs: what the
//! document header's choice does (`TabEvent::Ask`), and the Project page's
//! Ask button. The words and links are `crate::ai::ask`'s.
//!
//! Ask Claude or Ask ChatGPT shares the Project as part of the click, in
//! place of any other, then opens the app with a prompt naming the
//! document by the label the connector gives it. Only app choices update
//! `ai_connector.ask`. The document handles Copy for AI directly.
//!
//! Its actions and its view (the Project page's Ask button and menu) each
//! have their file.
mod actions;
mod view;
